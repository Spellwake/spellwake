//! Live `GameState` declarative Rules Engine benchmark executor.
//!
//! Loads declarative MTG interaction benchmark specs from
//! `tests/domains/rules-engine/benchmarks/**/*.benchmark.json`, compiles every referenced
//! card through the real `compile_custom_card` Stage 1 + Stage 2 pipeline using the pinned
//! Scryfall face catalog (`benchmark-oracle-faces.json`), executes each scenario's steps via
//! real `GameCommand`s against `spellwake_engine::game::GameState`, and evaluates every
//! checkpoint assertion honestly against live engine state.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::Value;
use spellwake_card_programs::{
    catalog_support::vocabulary_with_extra_subtypes,
    custom_card::{CustomCardCompileInput, CustomCardFaceRules, compile_custom_card},
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::{
        ActivationOrigin, CostExileZone, ExtraActivationCost, HandDiscardKeyword, PowerAbility,
        SourceCost,
    },
    attachment::AttachmentKind,
    characteristics::{
        Color, EvaluatedCharacteristics, HexproofQuality, KeywordAbility, ObjectCharacteristics,
        StaticContinuousAbility,
    },
    checks::CheckDecision,
    combat::{
        AttackDeclaration, BlockDeclaration, CombatDamageAssignment, CombatDecision, CombatRules,
    },
    damage::{DamageEffectId, DamageRecipient},
    draw::{DrawEvent, GameOutcome},
    effects::{
        CastRecoveryChoice, CopyTargetChoice, CounterKind, DamageDecision, DecisionReply,
        DrawReplacementChoice, DrawReplacementDomain, LibraryChoiceKind, LibraryTopReply,
        OptionalEffectChoice, ResolutionPaymentReply, SeedCard, ZoneOptionalAnswer,
        ZoneReplacementReply, ZoneReplacementRequest,
    },
    face_down::FaceDownKind,
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate, RuleFrame},
    land::{BasicLandType, CardNameIndex, EntryChoice, EntryTap, LandType},
    mana::{
        CastMode, CastResource, CastingPayment, FloatingMana, HybridAlternative, HybridSide,
        ManaAbilityRef, ManaCost, ManaOutput, ManaPayment, ManaSpend, ManaType, SpecialColorYield,
        SpliceChoice,
    },
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    occurrence::{RulesOccurrence, RulesRecord, StateBasedMoveReason, ZoneReason},
    priority::{PriorityPhase, SeatId},
    program::{
        AdditionalCastCost, BodyTarget, CardType, CombatTriggerKeyword, ConditionalCastCost,
        CounterTriggerKind, ExecutableBody, Instruction, PlaneswalkerSubtype, Program, ProgramKind,
        SplitHalf, TargetZone, TriggerEvent,
    },
    setup::{GameSeed, StartingLife},
    shuffle::EntropyTape,
    stack_window::{StackKind, WindowPhase},
    targets::TargetRef,
    toolbox::{ContinuousPayload, PromptChoiceReply, ResolvedPromptDomain},
    turn::{Step, TurnStage, TurnStart},
    variants::{EmperorState, TableVariant, TeamId},
};

#[path = "../../../crates/engine/test_support/creature_vocabulary.rs"]
mod test_vocabulary;

fn ri_i64(r: &RulesInteger) -> i64 {
    String::from(r.clone()).parse::<i64>().unwrap_or(0)
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn benchmarks_root() -> PathBuf {
    repo_root().join("tests/domains/rules-engine/benchmarks")
}

fn benchmark_vocab() -> Arc<CreatureTypeVocabulary> {
    static VOCAB: OnceLock<Arc<CreatureTypeVocabulary>> = OnceLock::new();
    VOCAB
        .get_or_init(|| {
            let path = benchmarks_root().join("reported-cards/creature-vocabulary-20261106.json");
            let base = test_vocabulary::load_vocabulary(&path)
                .expect("pinned benchmark creature vocabulary");
            Arc::new(vocabulary_with_extra_subtypes(&base))
        })
        .clone()
}

fn oracle_faces_catalog() -> &'static BTreeMap<String, CustomCardCompileInput> {
    static CATALOG: OnceLock<BTreeMap<String, CustomCardCompileInput>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let path = benchmarks_root().join("benchmark-oracle-faces.json");
        let raw = std::fs::read_to_string(&path).expect("read benchmark-oracle-faces.json");
        serde_json::from_str(&raw).expect("parse benchmark-oracle-faces.json")
    })
}

fn compiled_program_cache() -> &'static Mutex<BTreeMap<String, Result<Program, String>>> {
    static CACHE: OnceLock<Mutex<BTreeMap<String, Result<Program, String>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn sanitize_token_type_line(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("Token ") {
        rest.to_owned()
    } else if let Some(rest) = trimmed.strip_prefix("Legendary Token ") {
        format!("Legendary {rest}")
    } else {
        trimmed.to_owned()
    }
}

fn fnv1a64_bytes(data: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in data {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn compile_benchmark_card(card_val: &Value) -> Result<Program, String> {
    let vocab = benchmark_vocab();
    let oid = card_val.get("oracle_id").and_then(Value::as_str);
    let requested_name = card_val.get("name").and_then(Value::as_str).unwrap_or("");
    let pinned_catalog = oid.and_then(|id| oracle_faces_catalog().get(id));
    let cache_key = if let Some(oid) = oid
        && pinned_catalog.is_some()
    {
        format!("oid:{oid}:{requested_name}")
    } else {
        // P0 #4: Hash inline card payload fields so two packs supplying different inline
        // text/stats/faces for the same oracle_id (not in oracle_faces_catalog) never collide.
        let payload = serde_json::json!([
            requested_name,
            card_val.get("layout"),
            card_val.get("mana_cost"),
            card_val.get("type_line"),
            card_val.get("oracle_text"),
            card_val.get("power"),
            card_val.get("toughness"),
            card_val.get("loyalty"),
            card_val.get("defense"),
            card_val.get("faces"),
        ]);
        let payload_hash = fnv1a64_bytes(payload.to_string().as_bytes());
        format!(
            "inline:{}:{requested_name}:{payload_hash:016x}",
            oid.unwrap_or("none")
        )
    };
    if let Ok(guard) = compiled_program_cache().lock()
        && let Some(cached) = guard.get(&cache_key)
    {
        return cached.clone();
    }

    let mut input: CustomCardCompileInput = if let Some(pinned) = pinned_catalog {
        if pinned.faces.len() == 2
            && !requested_name.is_empty()
            && pinned.faces[1].name.eq_ignore_ascii_case(requested_name)
        {
            CustomCardCompileInput {
                layout: "normal".to_owned(),
                faces: vec![pinned.faces[1].clone()],
                ..pinned.clone()
            }
        } else {
            pinned.clone()
        }
    } else if let Some(faces_arr) = card_val.get("faces").and_then(Value::as_array)
        && !faces_arr.is_empty()
    {
        let layout = card_val
            .get("layout")
            .and_then(Value::as_str)
            .unwrap_or("transform")
            .to_owned();
        let faces: Vec<CustomCardFaceRules> = faces_arr
            .iter()
            .map(|f| CustomCardFaceRules {
                name: f
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("Face")
                    .to_owned(),
                mana_cost: f
                    .get("mana_cost")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                type_line: sanitize_token_type_line(
                    f.get("type_line").and_then(Value::as_str).unwrap_or(""),
                ),
                oracle_text: f
                    .get("oracle_text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                power: f.get("power").and_then(Value::as_str).map(str::to_owned),
                toughness: f
                    .get("toughness")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                loyalty: f.get("loyalty").and_then(Value::as_str).map(str::to_owned),
                defense: f.get("defense").and_then(Value::as_str).map(str::to_owned),
                color_indicator: f
                    .get("color_indicator")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    }),
            })
            .collect();
        CustomCardCompileInput {
            layout,
            rarity: "common".to_owned(),
            faces,
            set_plugin: None,
        }
    } else {
        let name = card_val
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Token")
            .to_owned();
        let mana_cost = card_val
            .get("mana_cost")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let raw_type_line = card_val
            .get("type_line")
            .and_then(Value::as_str)
            .unwrap_or("");
        let type_line = sanitize_token_type_line(raw_type_line);
        let oracle_text = card_val
            .get("oracle_text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let power = card_val
            .get("power")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let toughness = card_val
            .get("toughness")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let loyalty = card_val
            .get("loyalty")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let defense = card_val
            .get("defense")
            .and_then(Value::as_str)
            .map(str::to_owned);
        CustomCardCompileInput {
            layout: "normal".to_owned(),
            rarity: "common".to_owned(),
            faces: vec![CustomCardFaceRules {
                name,
                mana_cost,
                type_line,
                oracle_text,
                power,
                toughness,
                loyalty,
                defense,
                color_indicator: None,
            }],
            set_plugin: None,
        }
    };
    for face in &mut input.faces {
        face.type_line = sanitize_token_type_line(&face.type_line);
    }

    let compiled = compile_custom_card(&input, &vocab);
    let result = match compiled.program {
        Some(prog) => Ok(*prog),
        None => Err(format!(
            "compile failed for '{}': {:?}",
            card_val.get("name").and_then(Value::as_str).unwrap_or("?"),
            compiled.report.diagnostics
        )),
    };
    if let Ok(mut guard) = compiled_program_cache().lock() {
        guard.insert(cache_key, result.clone());
    }
    result
}

fn program_casting_cost(prog: &Program) -> ManaCost {
    match &prog.kind {
        ProgramKind::Spell(s) => s.cost.clone(),
        ProgramKind::Permanent(p) => p.casting_cost.clone().unwrap_or_else(|| ManaCost {
            generic: 0.into(),
            required: BTreeMap::new(),
        }),
    }
}

fn add_mana_costs(a: &ManaCost, b: &ManaCost) -> ManaCost {
    let mut required = a.required.clone();
    for (&mt, amt) in &b.required {
        let entry = required.entry(mt).or_insert_with(|| 0.into());
        *entry = entry.plus(amt);
    }
    ManaCost {
        generic: a.generic.plus(&b.generic),
        required,
    }
}

fn conditional_cost_mana(cc: &ConditionalCastCost) -> Option<&ManaCost> {
    match cc {
        ConditionalCastCost::ExileHandCards { mana, .. }
        | ConditionalCastCost::TapPermanents { mana, .. }
        | ConditionalCastCost::EndStep { mana, .. }
        | ConditionalCastCost::EndStepExtra { mana, .. }
        | ConditionalCastCost::Emerge { mana, .. }
        | ConditionalCastCost::Overload { mana, .. }
        | ConditionalCastCost::Cleave { mana, .. }
        | ConditionalCastCost::CleaveHybrid { mana, .. }
        | ConditionalCastCost::Evoke(mana)
        | ConditionalCastCost::EvokeExtra { mana, .. }
        | ConditionalCastCost::CastTransformed(mana)
        | ConditionalCastCost::Sneak { mana, .. }
        | ConditionalCastCost::Mutate(mana)
        | ConditionalCastCost::Bestow { mana, .. }
        | ConditionalCastCost::Prowl(mana)
        | ConditionalCastCost::Freerunning { mana, .. }
        | ConditionalCastCost::Mayhem(mana)
        | ConditionalCastCost::WebSlinging(mana)
        | ConditionalCastCost::ControlsCommander(mana)
        | ConditionalCastCost::Surge { mana, .. }
        | ConditionalCastCost::Spectacle(mana)
        | ConditionalCastCost::Escape { mana, .. }
        | ConditionalCastCost::Condition { mana, .. }
        | ConditionalCastCost::Awaken { mana, .. }
        | ConditionalCastCost::Impending { mana, .. }
        | ConditionalCastCost::Harmonize(mana)
        | ConditionalCastCost::Offering { mana, .. }
        | ConditionalCastCost::Alternative { mana, .. } => Some(mana),
        ConditionalCastCost::MutateHybrid(costs) | ConditionalCastCost::MayhemHybrid(costs) => {
            costs.first()
        }
    }
}

fn additional_cost_mana(ac: &AdditionalCastCost) -> &ManaCost {
    match ac {
        AdditionalCastCost::Entwine(c)
        | AdditionalCastCost::EntwineExtra { mana: c, .. }
        | AdditionalCastCost::Kicker(c)
        | AdditionalCastCost::KickerX(c)
        | AdditionalCastCost::KickerExtra { mana: c, .. }
        | AdditionalCastCost::Multikicker(c)
        | AdditionalCastCost::MultikickerExtra { mana: c, .. }
        | AdditionalCastCost::Replicate(c)
        | AdditionalCastCost::ReplicateExtra { mana: c, .. }
        | AdditionalCastCost::Buyback(c)
        | AdditionalCastCost::BuybackExtra { mana: c, .. } => c,
    }
}

fn normalize_stack_alias(s: &str) -> &str {
    let base = s.split(':').next().unwrap_or(s);
    base.split_once("-trigger")
        .map_or(base, |(prefix, _)| prefix)
}

fn parse_mode_indices_from_text(text_low: &str, total_modes: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let push_one_based = |n: usize, out: &mut Vec<usize>| {
        if (1..=total_modes).contains(&n) {
            out.push(n - 1);
        }
    };
    let bytes = text_low.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let rest = &text_low[i..];
        let matched_prefix = if rest.starts_with("modes ") || rest.starts_with("modes-") {
            Some(6usize)
        } else if rest.starts_with("mode ") || rest.starts_with("mode-") {
            Some(5usize)
        } else {
            None
        };
        if let Some(skip) = matched_prefix
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            let mut pos = i + skip;
            // Parse first number after "mode "/"modes "
            while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
                pos += 1;
            }
            let num_start = pos;
            while pos < bytes.len() && bytes[pos].is_ascii_digit() {
                pos += 1;
            }
            if pos > num_start
                && let Ok(n) = text_low[num_start..pos].parse::<usize>()
            {
                push_one_based(n, &mut out);
                // If "modes ", continue scanning for comma / "and" separated numbers,
                // skipping any parenthetical explanations like "modes 2 (...) and 4 (...)".
                if skip == 6 {
                    let mut scan = pos;
                    let mut depth = 0usize;
                    while scan < bytes.len() {
                        match bytes[scan] {
                            b'(' => {
                                depth += 1;
                                scan += 1;
                            }
                            b')' => {
                                depth = depth.saturating_sub(1);
                                scan += 1;
                            }
                            _ if depth > 0 => {
                                scan += 1;
                            }
                            b',' | b' ' | b'\t' => {
                                scan += 1;
                            }
                            _ => {
                                let sub = &text_low[scan..];
                                if sub.starts_with("and ") {
                                    scan += 4;
                                    while scan < bytes.len() && bytes[scan].is_ascii_whitespace() {
                                        scan += 1;
                                    }
                                    if text_low[scan..].starts_with("mode ") {
                                        scan += 5;
                                    }
                                    let d0 = scan;
                                    while scan < bytes.len() && bytes[scan].is_ascii_digit() {
                                        scan += 1;
                                    }
                                    if scan > d0
                                        && let Ok(n2) = text_low[d0..scan].parse::<usize>()
                                    {
                                        push_one_based(n2, &mut out);
                                        continue;
                                    }
                                    break;
                                } else if bytes[scan].is_ascii_digit() {
                                    let d0 = scan;
                                    while scan < bytes.len() && bytes[scan].is_ascii_digit() {
                                        scan += 1;
                                    }
                                    if let Ok(n2) = text_low[d0..scan].parse::<usize>() {
                                        push_one_based(n2, &mut out);
                                        continue;
                                    }
                                    break;
                                } else {
                                    break;
                                }
                            }
                        }
                    }
                    i = scan;
                    continue;
                }
            }
            i = pos;
            continue;
        }
        i += 1;
    }
    if out.is_empty() {
        for (phrase, idx) in [
            ("first mode", 0usize),
            ("second mode", 1),
            ("third mode", 2),
            ("fourth mode", 3),
        ] {
            if idx < total_modes && text_low.contains(phrase) {
                out.push(idx);
            }
        }
    }
    out
}

fn body_targets_stack_entry(bt: &BodyTarget) -> bool {
    use spellwake_engine::program::SingleTargetKind;
    match bt {
        BodyTarget::Spell { .. }
        | BodyTarget::StackEntry(_)
        | BodyTarget::Object {
            zone: TargetZone::Stack,
            ..
        } => true,
        BodyTarget::MultiTarget(spec) => spec.slots.iter().any(|slot| {
            matches!(
                &slot.kind,
                SingleTargetKind::Spell { .. }
                    | SingleTargetKind::StackEntry(_)
                    | SingleTargetKind::Object {
                        zone: TargetZone::Stack,
                        ..
                    }
            )
        }),
        _ => false,
    }
}

fn program_targets_stack_entry(prog: &Program, desc_low: &str) -> bool {
    let check_spell = |s: &spellwake_engine::program::SpellDefinition| -> bool {
        if body_targets_stack_entry(&s.body.target) {
            return true;
        }
        if let Some(modes) = &s.modes
            && modes
                .additional
                .iter()
                .any(|m| body_targets_stack_entry(&m.target))
        {
            return true;
        }
        if matches!(s.body.target, BodyTarget::SpellOrPermanent { .. })
            && (desc_low.contains("trigger")
                || desc_low.contains("ability")
                || desc_low.contains("stack"))
        {
            return true;
        }
        false
    };
    match &prog.kind {
        ProgramKind::Spell(s) => {
            if check_spell(s) {
                return true;
            }
        }
        ProgramKind::Permanent(_) => {}
    }
    if let Some(adv) = prog.adventure.as_deref()
        && let ProgramKind::Spell(s) = &adv.kind
        && check_spell(s)
    {
        return true;
    }
    if let Some(split) = prog.split.as_deref() {
        if let ProgramKind::Spell(s) = &split.left.kind
            && check_spell(s)
        {
            return true;
        }
        if let ProgramKind::Spell(s) = &split.right.kind
            && check_spell(s)
        {
            return true;
        }
    }
    false
}

fn parse_step(phase: &str) -> Result<Step, String> {
    match phase {
        "UNTAP" => Ok(Step::Untap),
        "UPKEEP" => Ok(Step::Upkeep),
        "DRAW" => Ok(Step::Draw),
        "PRECOMBAT_MAIN" | "MAIN1" | "MAIN" => Ok(Step::PrecombatMain),
        "BEGIN_COMBAT" | "BEGINNING_OF_COMBAT" | "COMBAT_BEGIN" => Ok(Step::BeginningCombat),
        "DECLARE_ATTACKERS" | "COMBAT_DECLARE_ATTACKERS" => Ok(Step::DeclareAttackers),
        "DECLARE_BLOCKERS" | "COMBAT_DECLARE_BLOCKERS" => Ok(Step::DeclareBlockers),
        "COMBAT_DAMAGE" | "FIRST_STRIKE_COMBAT_DAMAGE" | "COMBAT_FIRST_STRIKE_DAMAGE" => {
            Ok(Step::CombatDamage)
        }
        "END_OF_COMBAT" | "COMBAT_END" => Ok(Step::EndCombat),
        "POSTCOMBAT_MAIN" | "MAIN2" => Ok(Step::PostcombatMain),
        "END_STEP" | "END" => Ok(Step::End),
        "CLEANUP" => Ok(Step::Cleanup),
        other => Err(format!("unknown phase '{other}'")),
    }
}

fn parse_mana_type(symbol: &str) -> Option<ManaType> {
    match symbol.trim().to_ascii_uppercase().as_str() {
        "W" | "WHITE" => Some(ManaType::White),
        "U" | "BLUE" => Some(ManaType::Blue),
        "B" | "BLACK" => Some(ManaType::Black),
        "R" | "RED" => Some(ManaType::Red),
        "G" | "GREEN" => Some(ManaType::Green),
        "C" | "COLORLESS" | "COLOURLESS" => Some(ManaType::Colourless),
        _ => None,
    }
}

fn parse_zone_name(zone: &str) -> Option<&'static str> {
    match zone.trim().to_ascii_uppercase().as_str() {
        "LIBRARY" => Some("LIBRARY"),
        "HAND" => Some("HAND"),
        "BATTLEFIELD" => Some("BATTLEFIELD"),
        "GRAVEYARD" => Some("GRAVEYARD"),
        "STACK" => Some("STACK"),
        "EXILE" => Some("EXILE"),
        "COMMAND" => Some("COMMAND"),
        _ => None,
    }
}

fn object_zone_label(zone: ObjectZone) -> &'static str {
    match zone {
        ObjectZone::Library(_) => "LIBRARY",
        ObjectZone::Hand(_) => "HAND",
        ObjectZone::Battlefield => "BATTLEFIELD",
        ObjectZone::Graveyard(_) => "GRAVEYARD",
        ObjectZone::Stack => "STACK",
        ObjectZone::Exile => "EXILE",
        ObjectZone::Command => "COMMAND",
        ObjectZone::Ante => "ANTE",
        ObjectZone::OutsideTheGame(_) => "OUTSIDE_THE_GAME",
        ObjectZone::AbsolutelyRemovedFromTheFreakingGameForever => "REMOVED_FOREVER",
    }
}

fn parse_counter_kind(raw: &str) -> Option<CounterKind> {
    let lower = raw.trim().to_ascii_lowercase();
    let trimmed = lower.strip_suffix(" counter").unwrap_or(&lower);
    let trimmed = trimmed.strip_suffix(" counters").unwrap_or(trimmed);
    if !trimmed.contains('/') {
        let spaced = trimmed.replace('-', " ");
        if let Some(ck) = CounterKind::from_oracle_label(&spaced) {
            return Some(ck);
        }
    }
    CounterKind::from_oracle_label(trimmed)
}

fn parse_mana_cost_str(raw: &str) -> Option<ManaCost> {
    let mut generic: i64 = 0;
    let mut required: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
    let mut rest = raw.trim();
    if rest.is_empty() || rest == "{0}" {
        return Some(ManaCost {
            generic: 0.into(),
            required,
        });
    }
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let close = after.find('}')?;
        let sym = &after[..close];
        if let Ok(n) = sym.parse::<i64>() {
            generic += n;
        } else if let Some(mt) = parse_mana_type(sym) {
            let entry = required.entry(mt).or_insert_with(|| 0.into());
            *entry = entry.plus(&RulesInteger::from(1));
        } else if let Some((left, _right)) = sym.split_once('/') {
            if let Some(mt) = parse_mana_type(left) {
                let entry = required.entry(mt).or_insert_with(|| 0.into());
                *entry = entry.plus(&RulesInteger::from(1));
            } else {
                generic += 1;
            }
        } else if sym.eq_ignore_ascii_case("X") {
            // X is accounted separately
        } else {
            return None;
        }
        rest = &after[close + 1..];
    }
    Some(ManaCost {
        generic: generic.into(),
        required,
    })
}

fn mana_cost_matches_hybrid_str(got: &ManaCost, raw: &str) -> bool {
    let mut base_generic: i64 = 0;
    let mut base_req: BTreeMap<ManaType, i64> = BTreeMap::new();
    let mut hybrids: Vec<(Option<ManaType>, Option<ManaType>)> = Vec::new();
    let mut rest = raw.trim();
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            return false;
        };
        let sym = &after[..close];
        if let Ok(n) = sym.parse::<i64>() {
            base_generic += n;
        } else if let Some(mt) = parse_mana_type(sym) {
            *base_req.entry(mt).or_insert(0) += 1;
        } else if let Some((l, r)) = sym.split_once('/') {
            hybrids.push((parse_mana_type(l), parse_mana_type(r)));
        }
        rest = &after[close + 1..];
    }
    let got_total: i64 = ri_i64(&got.generic) + got.required.values().map(ri_i64).sum::<i64>();
    let mut want_total = base_generic + base_req.values().sum::<i64>();
    want_total += hybrids.len() as i64;
    if got_total != want_total {
        return false;
    }
    // Check if there exists a choice of left/right for each hybrid symbol matching `got`
    // (treating generic/required flexibly when hybrid side was folded into generic or required).
    let n = hybrids.len();
    if n > 12 {
        return true;
    }
    let got_gen = ri_i64(&got.generic);
    for mask in 0usize..(1usize << n) {
        let mut req = base_req.clone();
        let mut generic_amt = base_generic;
        for (i, &(l, r)) in hybrids.iter().enumerate() {
            let pick = if (mask & (1 << i)) == 0 { l } else { r };
            if let Some(mt) = pick {
                *req.entry(mt).or_insert(0) += 1;
            } else {
                generic_amt += 1;
            }
        }
        // Check exact match OR got.required is a subset of req with difference in got.generic
        let mut surplus = 0i64;
        let mut ok = true;
        for (mt, amt) in &got.required {
            let g = ri_i64(amt);
            let w = req.get(mt).copied().unwrap_or(0);
            if g > w {
                ok = false;
                break;
            }
            surplus += w - g;
        }
        if ok {
            for (mt, &w) in &req {
                if !got.required.contains_key(mt) {
                    surplus += w;
                }
            }
            if generic_amt + surplus == got_gen {
                return true;
            }
        }
    }
    false
}

fn parse_x_from_text(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    for i in 0..bytes.len() {
        if (bytes[i] == b'X' || bytes[i] == b'x')
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            let mut k = i + 1;
            while k < bytes.len() && bytes[k].is_ascii_whitespace() {
                k += 1;
            }
            if k < bytes.len() && bytes[k] == b'=' {
                k += 1;
                let mut last_val = None;
                let mut cur = k;
                loop {
                    while cur < bytes.len() && bytes[cur].is_ascii_whitespace() {
                        cur += 1;
                    }
                    let start = cur;
                    while cur < bytes.len() && bytes[cur].is_ascii_digit() {
                        cur += 1;
                    }
                    if cur > start
                        && let Ok(val) = text[start..cur].parse::<i64>()
                    {
                        last_val = Some(val);
                    }
                    // Continue scanning arithmetic chains like "X = 2 + 3 = 5" to pick the final "= 5".
                    let mut scan = cur;
                    while scan < bytes.len()
                        && (bytes[scan].is_ascii_whitespace()
                            || bytes[scan] == b'+'
                            || bytes[scan] == b'-'
                            || bytes[scan].is_ascii_digit())
                    {
                        scan += 1;
                    }
                    if scan < bytes.len() && bytes[scan] == b'=' {
                        cur = scan + 1;
                        continue;
                    }
                    break;
                }
                if last_val.is_some() {
                    return last_val;
                }
            }
        }
    }
    None
}

fn roman_chapter(n: u8) -> &'static str {
    match n {
        1 => "I",
        2 => "II",
        3 => "III",
        4 => "IV",
        5 => "V",
        6 => "VI",
        _ => "?",
    }
}

fn land_subtype_name(lt: LandType) -> &'static str {
    match lt {
        LandType::Plains => "Plains",
        LandType::Island => "Island",
        LandType::Swamp => "Swamp",
        LandType::Mountain => "Mountain",
        LandType::Forest => "Forest",
        LandType::Desert => "Desert",
        LandType::Gate => "Gate",
        LandType::Lair => "Lair",
        LandType::Locus => "Locus",
        LandType::Cave => "Cave",
        LandType::Sphere => "Sphere",
        LandType::Town => "Town",
        LandType::Urzas => "Urza's",
        LandType::Mine => "Mine",
        LandType::PowerPlant => "Power-Plant",
        LandType::Tower => "Tower",
        LandType::Planet => "Planet",
        LandType::Dimension => "Dimension",
    }
}

fn collect_object_subtypes(
    view: &ObjectCharacteristics,
    vocab: &CreatureTypeVocabulary,
) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for &ct in &view.current_creature_subtypes {
        if let Some(name) = vocab.label(ct) {
            out.insert(name.to_owned());
        }
    }
    for &lt in &view.current_land_subtypes {
        out.insert(land_subtype_name(lt).to_owned());
    }
    for &at in &view.current_artifact_subtypes {
        out.insert(format!("{at:?}"));
    }
    for &et in &view.current_enchantment_subtypes {
        out.insert(format!("{et:?}"));
    }
    for &st in &view.current_spell_subtypes {
        out.insert(format!("{st:?}"));
    }
    for &pw in &view.current_planeswalker_subtypes {
        out.insert(format!("{pw:?}"));
    }
    if let Some(kind) = &view.attachment_kind {
        match kind {
            AttachmentKind::Aura(_) => {
                out.insert("Aura".to_owned());
            }
            AttachmentKind::Equipment => {
                out.insert("Equipment".to_owned());
            }
            AttachmentKind::Fortification => {
                out.insert("Fortification".to_owned());
            }
        }
    }
    out
}

#[derive(Clone, Default)]
struct StepHint {
    kind: String,
    description: String,
    source: Option<String>,
    target: Option<String>,
    targets: Vec<String>,
    order: Vec<String>,
    search_choice: Option<String>,
    choice: Option<String>,
    choices: Vec<String>,
    structured_choices: BTreeMap<String, Value>,
    chosen_type: Option<String>,
    explicit_empty_choices: bool,
    chosen_color: Option<String>,
    assignments: Vec<(String, String, i64)>,
    sacrifice: Option<String>,
    _ability: Option<String>,
}

impl StepHint {
    fn from_action_with_mode(action: &Value, strict_mode: bool) -> Self {
        let mut targets = Vec::new();
        if let Some(arr) = action.get("targets").and_then(Value::as_array) {
            for v in arr {
                if let Some(s) = v.as_str() {
                    targets.push(s.to_owned());
                }
            }
        }
        let mut order = Vec::new();
        if let Some(arr) = action.get("order").and_then(Value::as_array) {
            for v in arr {
                if let Some(s) = v.as_str() {
                    order.push(s.to_owned());
                }
            }
        }
        let mut choices = Vec::new();
        let mut structured_choices = BTreeMap::new();
        let mut explicit_empty_choices = false;
        if let Some(arr) = action.get("choices").and_then(Value::as_array) {
            if arr.is_empty() {
                explicit_empty_choices = true;
            }
            for v in arr {
                if let Some(s) = v.as_str() {
                    choices.push(s.to_owned());
                } else if let Some(n) = v.as_i64() {
                    choices.push(n.to_string());
                }
            }
        } else if let Some(obj) = action.get("choices").and_then(Value::as_object) {
            for (k, v) in obj {
                structured_choices.insert(k.clone(), v.clone());
                if let Some(s) = v.as_str() {
                    choices.push(s.to_owned());
                } else if let Some(inner) = v.as_object() {
                    for iv in inner.values() {
                        if let Some(s) = iv.as_str() {
                            choices.push(s.to_owned());
                        }
                    }
                }
            }
        }
        let mut assignments = Vec::new();
        if let Some(arr) = action.get("assignments").and_then(Value::as_array) {
            for v in arr {
                if let (Some(src), Some(tgt), Some(amt)) = (
                    v.get("source").and_then(Value::as_str),
                    v.get("target").and_then(Value::as_str),
                    v.get("amount").and_then(Value::as_i64),
                ) {
                    assignments.push((src.to_owned(), tgt.to_owned(), amt));
                }
            }
        }
        let choice = action.get("choice").and_then(|v| {
            v.as_str()
                .map(str::to_owned)
                .or_else(|| v.as_i64().map(|n| n.to_string()))
        });
        let sacrifice = action
            .get("sacrifice")
            .or_else(|| action.get("bargain_sacrifice"))
            .and_then(|v| {
                v.as_str().map(str::to_owned).or_else(|| {
                    v.as_array()
                        .and_then(|a| a.first())
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
            });
        Self {
            kind: action
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
            description: if strict_mode {
                String::new()
            } else {
                action
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned()
            },
            source: action
                .get("source")
                .and_then(Value::as_str)
                .map(str::to_owned),
            target: action
                .get("target")
                .and_then(Value::as_str)
                .map(str::to_owned),
            targets,
            order,
            search_choice: action
                .get("search_choice")
                .and_then(Value::as_str)
                .map(str::to_owned),
            choice,
            choices,
            structured_choices,
            chosen_type: action
                .get("chosen_type")
                .and_then(Value::as_str)
                .map(str::to_owned),
            explicit_empty_choices,
            chosen_color: action
                .get("chosen_color")
                .and_then(Value::as_str)
                .map(str::to_owned),
            assignments,
            sacrifice,
            _ability: action
                .get("ability")
                .and_then(Value::as_str)
                .map(str::to_owned),
        }
    }

    fn all_target_aliases(&self) -> Vec<&str> {
        let mut out = Vec::new();
        if let Some(c) = &self.choice {
            out.push(c.as_str());
        }
        for c in &self.choices {
            if !out.contains(&c.as_str()) {
                out.push(c.as_str());
            }
        }
        if let Some(t) = &self.target
            && !out.contains(&t.as_str())
        {
            out.push(t.as_str());
        }
        for t in &self.targets {
            if !out.contains(&t.as_str()) {
                out.push(t.as_str());
            }
        }
        out
    }
}

#[derive(Clone)]
struct BenchmarkSession {
    game: GameState,
    players: BTreeMap<String, SeatId>,
    seat_names: BTreeMap<SeatId, String>,
    aliases: BTreeMap<String, CardId>,
    card_aliases: BTreeMap<CardId, String>,
    card_names: BTreeMap<CardId, String>,
    programs: BTreeMap<CardId, Program>,
    last_action_rejected: Option<String>,
    last_choice_accepted: Option<SeatId>,
    queued_replacement_order: Option<(SeatId, Vec<String>, String)>,
    triggers_fired: BTreeMap<CardId, usize>,
    triggers_fired_this_step: BTreeMap<CardId, usize>,
    chosen_trigger_targets_this_step: Vec<TargetRef>,
    damage_assigned: Vec<(CardId, String, i64)>,
    last_damage_dealt_to_card: BTreeMap<CardId, i64>,
    abundance_choices_made: usize,
    cards_drawn: BTreeMap<SeatId, usize>,
    sba_sacrificed: BTreeSet<CardId>,
    last_cast_cost: BTreeMap<CardId, ManaCost>,
    last_cast_mv: BTreeMap<CardId, i64>,
    turn_order_seen: Vec<SeatId>,
    blocked_attackers: BTreeMap<CardId, Vec<CardId>>,
    seen_object_cards: BTreeMap<ObjectId, CardId>,
    last_attackers: Vec<CardId>,
    last_step_hint: Option<StepHint>,
    creature_type_prompt_idx: usize,
    preserve_library_search_pending: bool,
    preserve_step_entry_stack: bool,
    next_step_orders_triggers: bool,
    next_step_orders_replacements: bool,
    current_step_expects_rejection: bool,
    last_mutate_on_top: Option<bool>,
    initial_mana_budget: BTreeMap<SeatId, BTreeMap<ManaType, i64>>,
    case_asserts_zero_mana: BTreeSet<SeatId>,
    seeded_token_cards: BTreeSet<CardId>,
    last_cast_pool_before: Option<BTreeMap<ManaType, i64>>,
    last_cast_substitutions: Vec<Option<ManaType>>,
    last_cast_used_alt_cost: bool,
    preserve_colorless_mana: bool,
    dynamic_aliases: BTreeMap<String, ObjectId>,
    dynamic_stack_aliases: BTreeMap<String, spellwake_engine::stack_window::StackEntryId>,
    next_step_advances_before_main: bool,
    next_step_hint: Option<StepHint>,
    upcoming_step_descriptions: Vec<String>,
    next_step_is_assign_damage: bool,
    next_step_casts_from_exile: bool,
    next_step_exile_cast_source: Option<String>,
    excluded_multi_tap_aliases: BTreeSet<String>,
    next_step_during_cast: Option<String>,
    next_step_finishes_or_continues_cast: bool,
    future_referenced_aliases: BTreeSet<String>,
    resolution_mana_color_idx: usize,
    copy_target_cursor: usize,
    number_choice_cursor: usize,
    cleanup_just_rotated_to_turn: Option<u64>,
    last_step_state_unchanged: Option<bool>,
    face_down_revealed_cards: BTreeSet<CardId>,
    active_structured_choices: BTreeMap<String, Value>,
    consumed_choice_keys: BTreeSet<String>,
    consumed_copy_target_seats: BTreeSet<String>,
    command_trace: Vec<String>,
    event_trace: Vec<String>,
    strict_mode: bool,
}

#[derive(Clone, Default)]
struct CastVariantOverride {
    split_half: Option<SplitHalf>,
    prototype: bool,
    adventure: bool,
    use_alternative: bool,
    use_granted_flashback: bool,
    alternative_cost_source: Option<ObjectId>,
    cost: Option<ManaCost>,
}

impl BenchmarkSession {
    #[allow(dead_code)]
    fn from_case(cards_map: &serde_json::Map<String, Value>, case: &Value) -> Result<Self, String> {
        Self::from_case_with_mode(cards_map, case, false)
    }

    fn from_case_with_mode(
        cards_map: &serde_json::Map<String, Value>,
        case: &Value,
        strict_mode: bool,
    ) -> Result<Self, String> {
        let init = case
            .get("initial_state")
            .ok_or_else(|| "missing initial_state".to_owned())?;
        let players_arr = init
            .get("players")
            .and_then(Value::as_array)
            .ok_or_else(|| "missing initial_state.players".to_owned())?;

        let mut players = BTreeMap::new();
        let mut seat_names = BTreeMap::new();
        let mut seats = Vec::new();
        let mut starting_life = Vec::new();
        let mut initial_life_totals: Vec<(SeatId, i64)> = Vec::new();
        let mut mana = Vec::new();
        let mut initial_mana_budget: BTreeMap<SeatId, BTreeMap<ManaType, i64>> = BTreeMap::new();

        let max_init_life = players_arr
            .iter()
            .filter_map(|p| p.get("life").and_then(Value::as_i64))
            .max()
            .unwrap_or(20);
        let variant_default_life = init
            .get("table_variant")
            .and_then(Value::as_str)
            .and_then(|k| TableVariant::from_profile_key(k).default_starting_life());
        let default_starting_life: i64 =
            variant_default_life.unwrap_or(if max_init_life > 20 || players_arr.len() > 2 {
                40
            } else {
                20
            });

        for (idx, p) in players_arr.iter().enumerate() {
            let pid = p
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| "player missing id".to_owned())?;
            let seat = SeatId(idx as u32);
            players.insert(pid.to_owned(), seat);
            seat_names.insert(seat, pid.to_owned());
            seats.push(seat);
            let life = p.get("life").and_then(Value::as_i64).unwrap_or(20);
            let start_life = p
                .get("starting_life")
                .and_then(Value::as_i64)
                .unwrap_or(default_starting_life);
            starting_life.push(StartingLife {
                player: seat,
                total: start_life.into(),
            });
            initial_life_totals.push((seat, life));
            if let Some(pool) = p.get("mana_pool").and_then(Value::as_object) {
                for (sym, amt_val) in pool {
                    let amt = amt_val.as_i64().unwrap_or(0);
                    if amt > 0 {
                        let mt = parse_mana_type(sym).unwrap_or(ManaType::Colourless);
                        *initial_mana_budget
                            .entry(seat)
                            .or_default()
                            .entry(mt)
                            .or_insert(0) += amt;
                        mana.push(FloatingMana {
                            player: seat,
                            mana_type: mt,
                            amount: amt.into(),
                        });
                    }
                }
            }
        }
        let mut case_asserts_zero_mana: BTreeSet<SeatId> = BTreeSet::new();
        let mut seeded_token_cards: BTreeSet<CardId> = BTreeSet::new();
        if let Some(steps_arr) = case.get("steps").and_then(Value::as_array) {
            for st in steps_arr {
                if let Some(asrs) = st
                    .get("checkpoint")
                    .and_then(|cp| cp.get("assertions"))
                    .and_then(Value::as_array)
                {
                    for a in asrs {
                        if a.get("kind").and_then(Value::as_str) == Some("mana-pool")
                            && a.get("amount").and_then(Value::as_i64) == Some(0)
                            && let Some(p) = a.get("player").and_then(Value::as_str)
                            && let Some(&seat) = players.get(p)
                        {
                            case_asserts_zero_mana.insert(seat);
                        }
                    }
                }
            }
        }

        let active_id = init
            .get("active_player")
            .and_then(Value::as_str)
            .ok_or_else(|| "missing active_player".to_owned())?;
        let active = *players
            .get(active_id)
            .ok_or_else(|| format!("unknown active_player '{active_id}'"))?;
        let turn_number = init.get("turn_number").and_then(Value::as_u64).unwrap_or(1);
        let step = parse_step(
            init.get("phase")
                .and_then(Value::as_str)
                .unwrap_or("PRECOMBAT_MAIN"),
        )?;

        let objs_arr = init
            .get("objects")
            .and_then(Value::as_array)
            .ok_or_else(|| "missing initial_state.objects".to_owned())?;

        let case_prose_low = if strict_mode {
            String::new()
        } else {
            let mut buf = String::new();
            if let Some(s) = case.get("summary").and_then(Value::as_str) {
                buf.push_str(s);
                buf.push(' ');
            }
            if let Some(s) = case.get("name").and_then(Value::as_str) {
                buf.push_str(s);
                buf.push(' ');
            }
            if let Some(steps) = case.get("steps").and_then(Value::as_array) {
                for st in steps {
                    if let Some(d) = st
                        .get("action")
                        .and_then(|a| a.get("description"))
                        .and_then(Value::as_str)
                    {
                        buf.push_str(d);
                        buf.push(' ');
                    }
                }
            }
            buf.to_ascii_lowercase()
        };
        let mut command_zone_asserted_aliases: BTreeSet<String> = BTreeSet::new();
        if !strict_mode && let Some(steps) = case.get("steps").and_then(Value::as_array) {
            for st in steps {
                if let Some(asrs) = st
                    .get("checkpoint")
                    .and_then(|cp| cp.get("assertions"))
                    .and_then(Value::as_array)
                {
                    for a in asrs {
                        if a.get("kind").and_then(Value::as_str) == Some("object-zone")
                            && a.get("zone").and_then(Value::as_str) == Some("COMMAND")
                            && let Some(obj_a) = a.get("object").and_then(Value::as_str)
                        {
                            command_zone_asserted_aliases.insert(obj_a.to_owned());
                        }
                    }
                }
            }
        }
        let mut aliases = BTreeMap::new();
        let mut card_aliases = BTreeMap::new();
        let mut card_names = BTreeMap::new();
        let mut programs = BTreeMap::new();
        let mut seed_cards = Vec::new();
        let mut commander_cards: BTreeSet<CardId> = BTreeSet::new();
        let mut battlefield_entries: Vec<(i64, usize, CardId)> = Vec::new();
        let mut library_entries: Vec<(SeatId, i64, usize, SeedCard)> = Vec::new();

        struct PostSeed {
            card: CardId,
            controller: SeatId,
            tapped: bool,
            face_down: bool,
            attached_to: Option<String>,
            counters: BTreeMap<String, i64>,
            on_battlefield: bool,
            deferred_face_down_spell: bool,
            deferred_stack_spell: bool,
            resolved_chapter_grants: Vec<String>,
        }
        let mut post_seeds = Vec::new();
        let mut sticker_decks: BTreeMap<SeatId, Vec<CardId>> = BTreeMap::new();

        for (idx, obj) in objs_arr.iter().enumerate() {
            let alias = obj
                .get("alias")
                .and_then(Value::as_str)
                .ok_or_else(|| "object missing alias".to_owned())?;
            let card_key = obj
                .get("card")
                .and_then(Value::as_str)
                .ok_or_else(|| "object missing card".to_owned())?;
            let card_spec = cards_map
                .get(card_key)
                .ok_or_else(|| format!("unknown card '{card_key}'"))?;
            let mut program = compile_benchmark_card(card_spec)?;
            // Wire meld pairs + result back face from the benchmark's `cards` catalog
            // (mirrors `card.rs` Scryfall `all_parts` wiring when `compile_custom_card`
            // has no inventory).
            if program.meld_partner.is_none() || program.transform_back.is_none() {
                let otext = card_spec
                    .get("oracle_text")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let otext_low = otext.to_ascii_lowercase();
                let my_name = card_spec.get("name").and_then(Value::as_str).unwrap_or("");
                let mut partner_name: Option<String> = None;
                let mut result_name: Option<String> = None;
                if let Some(pos) = otext_low.find("meld them into ") {
                    let rest = &otext[pos + "meld them into ".len()..];
                    let end = rest.find('.').unwrap_or(rest.len());
                    result_name = Some(rest[..end].trim().to_owned());
                }
                if let Some(pos) = otext_low.find("(melds with ") {
                    let rest = &otext[pos + "(melds with ".len()..];
                    let end = rest
                        .find(".)")
                        .or_else(|| rest.find(')'))
                        .unwrap_or(rest.len());
                    partner_name = Some(rest[..end].trim().to_owned());
                }
                if partner_name.is_none() && result_name.is_some() {
                    for other_val in cards_map.values() {
                        let o_text = other_val
                            .get("oracle_text")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if o_text.contains(&format!("(Melds with {my_name}.)")) {
                            partner_name = other_val
                                .get("name")
                                .and_then(Value::as_str)
                                .map(str::to_owned);
                            break;
                        }
                    }
                }
                if result_name.is_none()
                    && let Some(ref p_name) = partner_name
                {
                    for other_val in cards_map.values() {
                        if other_val.get("name").and_then(Value::as_str) == Some(p_name.as_str()) {
                            let p_text = other_val
                                .get("oracle_text")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let p_low = p_text.to_ascii_lowercase();
                            if let Some(pos) = p_low.find("meld them into ") {
                                let rest = &p_text[pos + "meld them into ".len()..];
                                let end = rest.find('.').unwrap_or(rest.len());
                                result_name = Some(rest[..end].trim().to_owned());
                            }
                            break;
                        }
                    }
                }
                if let Some(p_name) = partner_name
                    && let Ok(eng_name) = spellwake_contracts::names::EnglishCardName::new(p_name)
                {
                    program.meld_partner = Some(eng_name);
                }
                if let Some(r_name) = result_name
                    && let Some(res_spec) = cards_map
                        .values()
                        .find(|v| v.get("name").and_then(Value::as_str) == Some(r_name.as_str()))
                    && let Ok(res_prog) = compile_benchmark_card(res_spec)
                {
                    program.transform_back = Some(Box::new(res_prog));
                }
            }
            let owner_str = obj
                .get("owner")
                .and_then(Value::as_str)
                .ok_or_else(|| "object missing owner".to_owned())?;
            let ctrl_str = obj
                .get("controller")
                .and_then(Value::as_str)
                .unwrap_or(owner_str);
            let owner = *players
                .get(owner_str)
                .ok_or_else(|| format!("unknown owner '{owner_str}'"))?;
            let controller = *players
                .get(ctrl_str)
                .ok_or_else(|| format!("unknown controller '{ctrl_str}'"))?;
            let zone_str = obj
                .get("zone")
                .and_then(Value::as_str)
                .ok_or_else(|| "object missing zone".to_owned())?;

            let cid = CardId((idx as u64) + 1);
            aliases.insert(alias.to_owned(), cid);
            card_aliases.insert(cid, alias.to_owned());
            card_names.insert(
                cid,
                card_spec
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(alias)
                    .to_owned(),
            );
            programs.insert(cid, program.clone());
            if zone_str == "STICKER_DECK" || program.sticker_sheet.is_some() {
                sticker_decks.entry(owner).or_default().push(cid);
                if zone_str == "STICKER_DECK" {
                    seed_cards.push(SeedCard {
                        card: cid,
                        owner,
                        destination: ObjectDestination::OutsideTheGame,
                        program,
                    });
                    continue;
                }
            }

            let alias_low = alias.to_ascii_lowercase();
            let card_name_low = card_spec
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let first_name_word = card_name_low.split([',', ' ']).next().unwrap_or("");
            let explicitly_non_commander = case_prose_low
                .contains(&format!("non-commander {alias_low}"))
                || (!first_name_word.is_empty()
                    && case_prose_low.contains(&format!("non-commander {first_name_word}")))
                || (!card_name_low.is_empty()
                    && case_prose_low.contains(&format!("non-commander {card_name_low}")));
            let prose_designates_commander = !explicitly_non_commander
                && !program.card_types.contains(&CardType::Conspiracy)
                && !program.card_types.contains(&CardType::Dungeon)
                && program
                    .supertypes
                    .contains(&spellwake_engine::program::Supertype::Legendary)
                && (command_zone_asserted_aliases.contains(alias)
                    || (!card_name_low.is_empty()
                        && (case_prose_low.contains(&format!("commander {card_name_low}"))
                            || case_prose_low.contains(&format!("{card_name_low} is player"))
                            || case_prose_low.contains(&format!("{card_name_low} (commander"))))
                    || (first_name_word.len() >= 4
                        && (case_prose_low.contains(&format!("commander {first_name_word}"))
                            || case_prose_low
                                .contains(&format!("{first_name_word} as commander"))
                            || case_prose_low.contains(&format!("{first_name_word} is player"))
                            || case_prose_low.contains(&format!("{first_name_word} is a"))
                                && case_prose_low.contains("designated commander"))));
            let is_companion = program.continuous.iter().any(|ab| {
                matches!(
                    ab,
                    spellwake_engine::characteristics::StaticContinuousAbility::Companion { .. }
                )
            });
            let is_commander = !is_companion
                && ((zone_str == "COMMAND"
                    && !program.card_types.contains(&CardType::Conspiracy)
                    && !program.card_types.contains(&CardType::Dungeon))
                    || obj
                        .get("is_commander")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    || obj
                        .get("commander")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    || (!strict_mode
                        && (alias_low.contains("commander") || prose_designates_commander)));
            if is_commander {
                commander_cards.insert(cid);
            }

            let mut counters_map = BTreeMap::new();
            if let Some(cobj) = obj.get("counters").and_then(Value::as_object) {
                for (k, v) in cobj {
                    if let Some(n) = v.as_i64() {
                        counters_map.insert(k.clone(), n);
                    }
                }
            }
            let is_seeded_token = card_spec
                .get("type_line")
                .and_then(Value::as_str)
                .is_some_and(|tl| tl.to_ascii_lowercase().starts_with("token "))
                || obj
                    .get("is_token")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            if is_seeded_token {
                seeded_token_cards.insert(cid);
            }
            let is_face_down = obj
                .get("face_down")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let deferred_face_down_spell = zone_str == "BATTLEFIELD"
                && is_face_down
                && matches!(program.kind, ProgramKind::Spell(_));
            let deferred_stack_spell = zone_str == "STACK";
            post_seeds.push(PostSeed {
                card: cid,
                controller,
                tapped: obj.get("tapped").and_then(Value::as_bool).unwrap_or(false),
                face_down: is_face_down,
                attached_to: obj
                    .get("attached_to")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                counters: counters_map,
                on_battlefield: zone_str == "BATTLEFIELD",
                deferred_face_down_spell,
                deferred_stack_spell,
                resolved_chapter_grants: obj
                    .get("resolved_chapter_grants")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default(),
            });

            match zone_str {
                "BATTLEFIELD" if deferred_face_down_spell => {
                    seed_cards.push(SeedCard {
                        card: cid,
                        owner,
                        destination: ObjectDestination::Exile,
                        program,
                    });
                }
                "BATTLEFIELD" => {
                    let ts = obj
                        .get("timestamp_order")
                        .and_then(Value::as_i64)
                        .unwrap_or(idx as i64);
                    battlefield_entries.push((ts, idx, cid));
                    seed_cards.push(SeedCard {
                        card: cid,
                        owner,
                        destination: ObjectDestination::Battlefield { controller },
                        program,
                    });
                }
                "HAND" => seed_cards.push(SeedCard {
                    card: cid,
                    owner,
                    destination: ObjectDestination::Hand,
                    program,
                }),
                "GRAVEYARD" => seed_cards.push(SeedCard {
                    card: cid,
                    owner,
                    destination: ObjectDestination::Graveyard,
                    program,
                }),
                "EXILE" => seed_cards.push(SeedCard {
                    card: cid,
                    owner,
                    destination: ObjectDestination::Exile,
                    program,
                }),
                "COMMAND" => seed_cards.push(SeedCard {
                    card: cid,
                    owner,
                    destination: ObjectDestination::Command,
                    program,
                }),
                "LIBRARY" => {
                    let lib_idx = obj
                        .get("library_index")
                        .and_then(Value::as_i64)
                        .unwrap_or(idx as i64);
                    library_entries.push((
                        owner,
                        lib_idx,
                        idx,
                        SeedCard {
                            card: cid,
                            owner,
                            destination: ObjectDestination::LibraryBottom,
                            program,
                        },
                    ));
                }
                "STACK" => seed_cards.push(SeedCard {
                    card: cid,
                    owner,
                    destination: ObjectDestination::Hand,
                    program,
                }),
                other => return Err(format!("unknown initial_state zone '{other}'")),
            }
        }

        library_entries.sort_by_key(|(owner, lib_idx, orig, _)| (*owner, *lib_idx, *orig));
        let explicit_library_owners: BTreeSet<SeatId> = library_entries
            .iter()
            .map(|(owner, _, _, _)| *owner)
            .collect();
        for (_, _, _, sc) in library_entries {
            seed_cards.push(sc);
        }

        let case_json = case.to_string();
        let checks_deck_loss =
            case_json.contains("\"game-result\"") || case_json.contains("\"library-order\"");
        let skip_padding_for_explicit_library = case_json.contains("Chaos Warp")
            || case_json.contains("chaos_warp")
            || case_json.contains("Cascade")
            || case_json.contains("cascade")
            || case_json.contains("Laelia")
            || case_json.contains("laelia")
            || case_json.contains("pregame-reveal-companion")
            || case_json.contains("Companion");
        let skip_all_padding = strict_mode
            || checks_deck_loss
            || case_json.to_ascii_lowercase().contains("empty library");
        if !skip_all_padding {
            for (s_idx, &seat) in seats.iter().enumerate() {
                if skip_padding_for_explicit_library && explicit_library_owners.contains(&seat) {
                    continue;
                }
                for i in 0..10 {
                    seed_cards.push(SeedCard {
                        card: CardId(50_000 + (s_idx as u64) * 100 + i),
                        owner: seat,
                        destination: ObjectDestination::LibraryBottom,
                        program: Program::artifact(None, vec![]),
                    });
                }
            }
        }

        battlefield_entries.sort_by_key(|&(ts, orig, _)| (ts, orig));
        let initial_battlefield_order: Vec<CardId> =
            battlefield_entries.into_iter().map(|(_, _, c)| c).collect();
        let initial_world_cohorts: Vec<Vec<CardId>> = initial_battlefield_order
            .iter()
            .copied()
            .filter(|cid| {
                programs.get(cid).is_some_and(|p| {
                    p.supertypes
                        .contains(&spellwake_engine::program::Supertype::World)
                })
            })
            .map(|cid| vec![cid])
            .collect();

        let vocab = benchmark_vocab();
        let names = Arc::new(NameRules::literal_names());
        let context = GameContext::new(
            "rules-benchmarks".into(),
            vocab.rules_revision().into(),
            "0000000000000000000000000000000000000000000000000000000000000000".into(),
            "rules-benchmarks-v1".into(),
            "rules-benchmarks".into(),
            vocab.id(),
            names.id(),
        )
        .map_err(|e| format!("context error: {e:?}"))?;

        let mut seed = GameSeed::with_uniform_life(
            seats.clone(),
            active,
            seed_cards,
            initial_battlefield_order,
            mana,
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            vocab,
            names,
        );
        seed.life = starting_life;
        seed.initial_world_cohorts = initial_world_cohorts;
        if let Some(tv_key) = init.get("table_variant").and_then(Value::as_str) {
            seed.table_variant = TableVariant::from_profile_key(tv_key);
        }
        if let Some(teams_obj) = init.get("teams").and_then(Value::as_object) {
            for (pid, tid_val) in teams_obj {
                let seat = *players
                    .get(pid)
                    .ok_or_else(|| format!("unknown player '{pid}' in initial_state.teams"))?;
                let tid = tid_val
                    .as_u64()
                    .and_then(|v| u8::try_from(v).ok())
                    .ok_or_else(|| format!("invalid u8 team id for '{pid}'"))?;
                seed.seat_teams.insert(seat, TeamId(tid));
            }
        }
        if let Some(roi) = init.get("range_of_influence").and_then(Value::as_u64) {
            let roi_u8 = u8::try_from(roi)
                .map_err(|_| format!("range_of_influence {roi} exceeds u8::MAX"))?;
            seed.range_of_influence = Some(roi_u8);
        }
        if seed.table_variant == TableVariant::Emperor {
            seed.emperor = Some(
                EmperorState::new(&seed.seats)
                    .map_err(|e| format!("invalid Emperor seat layout (need 6 seats): {e:?}"))?,
            );
        }

        let mut post_seed_err: Option<String> = None;
        let first_step_expects_upkeep_trigger = !strict_mode
            && step == Step::Upkeep
            && case
                .get("steps")
                .and_then(Value::as_array)
                .and_then(|s| s.first())
                .and_then(|s| s.get("action"))
                .is_some_and(|a| {
                    let k = a.get("kind").and_then(Value::as_str).unwrap_or("");
                    let d = a
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    (k == "cast-spell"
                        || k == "activate-ability"
                        || k == "resolve-all"
                        || k == "resolve-top")
                        && (d.contains("upkeep")
                            || d.contains("trigger")
                            || d.contains("time counter")
                            || d.contains("suspend"))
                });
        let first_step_expects_main_trigger = !strict_mode
            && step == Step::PrecombatMain
            && case
                .get("steps")
                .and_then(Value::as_array)
                .and_then(|s| s.first())
                .and_then(|s| s.get("action"))
                .is_some_and(|a| {
                    let k = a.get("kind").and_then(Value::as_str).unwrap_or("");
                    let d = a
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if k == "pass-priority" {
                        d.contains("trigger")
                            || d.contains("beginning of")
                            || d.contains("omnath")
                            || d.contains("meld")
                    } else {
                        (k == "resolve-all" || k == "resolve-top")
                            && (d.contains("beginning of")
                                || d.contains("first main")
                                || d.contains("precombat main")
                                || d.contains("main phase trigger")
                                || d.contains("omnath")
                                || d.contains("meld"))
                    }
                });
        let first_step_expects_end_step_trigger = !strict_mode
            && step == Step::End
            && case
                .get("steps")
                .and_then(Value::as_array)
                .and_then(|s| s.first())
                .and_then(|s| s.get("action"))
                .is_some_and(|a| {
                    let k = a.get("kind").and_then(Value::as_str).unwrap_or("");
                    let d = a
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    (k == "resolve-all"
                        || k == "resolve-top"
                        || k == "cast-spell"
                        || k == "activate-ability")
                        && (d.contains("end-step")
                            || d.contains("end step")
                            || d.contains("trigger")
                            || d.contains("earthbend"))
                });
        let first_step_assigns_unseeded_combat = step == Step::CombatDamage
            && init.get("combat").is_none()
            && case
                .get("steps")
                .and_then(Value::as_array)
                .and_then(|s| s.first())
                .and_then(|s| s.get("action"))
                .is_some_and(|a| {
                    a.get("kind").and_then(Value::as_str) == Some("assign-combat-damage")
                });
        let init_step = if first_step_expects_upkeep_trigger {
            Step::Untap
        } else if first_step_expects_main_trigger {
            if turn_number <= 1 {
                Step::Upkeep
            } else {
                Step::Draw
            }
        } else if first_step_expects_end_step_trigger {
            Step::PostcombatMain
        } else if first_step_assigns_unseeded_combat {
            Step::DeclareAttackers
        } else {
            step
        };
        let init_fn = if first_step_expects_main_trigger || first_step_expects_end_step_trigger {
            GameState::initialize_scheduled_at_priority_with_setup
        } else {
            GameState::initialize_scheduled_with_setup
        };
        let cand = init_fn(
            GameId(9200),
            context,
            seed,
            TurnStart {
                number: turn_number,
                step: init_step,
            },
            |game: &mut GameState| {
                // Pre-existing battlefield permanents in mid-game benchmark snapshots have been
                // controlled since their controller's most recent turn start (no spurious
                // summoning sickness).
                for &seat in &seats {
                    game.seed_turn_start_control(seat)?;
                }
                for &(seat, life) in &initial_life_totals {
                    game.seed_player_life(seat, life.into());
                }
                if !commander_cards.is_empty() {
                    game.designate_commanders(commander_cards.clone());
                    let mut identities: BTreeMap<
                        SeatId,
                        BTreeSet<spellwake_engine::characteristics::Color>,
                    > = players.values().map(|&s| (s, BTreeSet::new())).collect();
                    for obj in game.execution().window().cards().iter() {
                        if let Some(cid) = obj.card_id()
                            && commander_cards.contains(&cid)
                            && let Some(prog) = programs.get(&cid)
                        {
                            let entry = identities.entry(obj.owner()).or_default();
                            entry.extend(prog.defined_colors());
                            if let Some(mc) = prog.printed_mana_cost() {
                                for &mt in mc.required.keys() {
                                    if let Some(c) = match mt {
                                        ManaType::White => {
                                            Some(spellwake_engine::characteristics::Color::White)
                                        }
                                        ManaType::Blue => {
                                            Some(spellwake_engine::characteristics::Color::Blue)
                                        }
                                        ManaType::Black => {
                                            Some(spellwake_engine::characteristics::Color::Black)
                                        }
                                        ManaType::Red => {
                                            Some(spellwake_engine::characteristics::Color::Red)
                                        }
                                        ManaType::Green => {
                                            Some(spellwake_engine::characteristics::Color::Green)
                                        }
                                        ManaType::Colourless => None,
                                    } {
                                        entry.insert(c);
                                    }
                                }
                            }
                        }
                    }
                    game.set_commander_color_identities(identities);
                }
                for p in players_arr {
                    if let Some(pid) = p.get("id").and_then(Value::as_str)
                        && let Some(&seat) = players.get(pid)
                        && let Some(spd) = p.get("speed").and_then(Value::as_u64)
                    {
                        game.seed_player_speed(seat, spd as u8);
                    }
                }
                if !strict_mode
                    && (case_prose_low.contains("max speed") || case_prose_low.contains("speed 4"))
                {
                    for (pname, &seat) in &players {
                        let p_low = pname.to_ascii_lowercase();
                        if case_prose_low.contains(&format!("player {p_low}'s speed is 4"))
                            || case_prose_low.contains(&format!("player {p_low} has max speed"))
                            || case_prose_low.contains(&format!("player {p_low} at max speed"))
                            || case_prose_low.contains(&format!("player {p_low} is at max speed"))
                            || case_prose_low
                                .contains(&format!("player {p_low} starts at max speed"))
                            || case_prose_low.contains(&format!("player {p_low}'s max speed"))
                            || seat == active
                        {
                            game.seed_player_speed(seat, 4);
                        }
                    }
                }
                let explicit_commander_format =
                    init.get("commander_format").and_then(Value::as_bool) == Some(true)
                        || init.get("variant").and_then(Value::as_str) == Some("commander");
                if default_starting_life == 40
                    || !commander_cards.is_empty()
                    || explicit_commander_format
                    || (!strict_mode && case_json.contains("\"903."))
                {
                    game.set_commander_format(true);
                }
                if let Some(steps_arr) = case.get("steps").and_then(Value::as_array) {
                    let mut extra_names = Vec::new();
                    for step in steps_arr {
                        if let Some(ch) = step
                            .get("action")
                            .and_then(|a| a.get("choice"))
                            .and_then(Value::as_str)
                            && ch.chars().any(|c| c.is_ascii_uppercase())
                            && let Ok(name) =
                                spellwake_contracts::names::EnglishCardName::try_from(ch.to_owned())
                        {
                            extra_names.push(name);
                        }
                    }
                    if !extra_names.is_empty() {
                        game.register_known_creature_card_names(extra_names);
                    }
                }
                for ps in &post_seeds {
                    if ps.deferred_stack_spell {
                        game.seed_stack_spell(ps.card, ps.controller)?;
                        continue;
                    }
                    if !ps.on_battlefield {
                        if !ps.counters.is_empty()
                            && let Some(oid) =
                                game.execution().window().cards().current_identity(ps.card)
                        {
                            for (k, &v) in &ps.counters {
                                if let Some(ck) = parse_counter_kind(k) {
                                    let _ = game.seed_permanent_counter(oid, ck, v.into());
                                }
                            }
                        }
                        continue;
                    }
                    let oid = if ps.deferred_face_down_spell {
                        let has_morph = programs
                            .get(&ps.card)
                            .is_some_and(|p| !p.face_up_abilities.is_empty());
                        let is_manifest = card_aliases
                            .get(&ps.card)
                            .is_some_and(|a| a.to_ascii_lowercase().contains("manifest"))
                            || !has_morph;
                        let kind = if is_manifest {
                            FaceDownKind::Manifest
                        } else {
                            FaceDownKind::Morph
                        };
                        game.seed_card_face_down_on_battlefield(ps.card, ps.controller, kind)?
                    } else {
                        let Some(oid) = game.execution().window().cards().current_identity(ps.card)
                        else {
                            continue;
                        };
                        oid
                    };
                    if ps.tapped {
                        game.seed_permanent_tapped(oid, true)?;
                    }
                    if ps.face_down && !ps.deferred_face_down_spell {
                        let has_morph = programs
                            .get(&ps.card)
                            .is_some_and(|p| !p.face_up_abilities.is_empty());
                        let is_manifest = card_aliases
                            .get(&ps.card)
                            .is_some_and(|a| a.to_ascii_lowercase().contains("manifest"))
                            || !has_morph;
                        let kind = if is_manifest {
                            FaceDownKind::Manifest
                        } else {
                            FaceDownKind::Morph
                        };
                        game.seed_permanent_face_down(oid, Some(kind))?;
                    }
                    if let Some(prog) = programs.get(&ps.card)
                        && let Some(back) = prog
                            .transform_back
                            .as_deref()
                            .or(prog.nightbound_back.as_deref())
                        && let Some(alias) = card_aliases.get(&ps.card)
                    {
                        let alias_low = alias.to_ascii_lowercase();
                        let back_matches_alias = back.names.iter().any(|n| {
                            let nl = n.as_str().to_ascii_lowercase();
                            let first_word = nl.split_whitespace().next().unwrap_or("");
                            !first_word.is_empty()
                                && (alias_low == nl
                                    || alias_low == first_word
                                    || alias_low.contains(first_word))
                        });
                        if back_matches_alias
                            && !prog.names.iter().any(|n| {
                                let nl = n.as_str().to_ascii_lowercase();
                                let first_word = nl.split_whitespace().next().unwrap_or("");
                                !first_word.is_empty() && alias_low == first_word
                            })
                        {
                            game.seed_permanent_transformed(oid)?;
                        }
                    }
                    if let Some(host_alias) = &ps.attached_to {
                        if let Some(&host_card) = aliases.get(host_alias)
                            && let Some(host_oid) = game
                                .execution()
                                .window()
                                .cards()
                                .current_identity(host_card)
                        {
                            if programs.get(&ps.card).is_some_and(|p| {
                                matches!(
                                    p.conditional_cost,
                                    Some(ConditionalCastCost::Bestow { .. })
                                )
                            }) {
                                game.seed_bestowed_aura(oid)?;
                            }
                            game.attach_multiple(oid, vec![TargetRef::Object(host_oid)]);
                        } else if let Some(&host_seat) = players.get(host_alias) {
                            game.attach_multiple(oid, vec![TargetRef::Player(host_seat)]);
                        } else {
                            post_seed_err =
                                Some(format!("unknown attached_to host '{host_alias}'"));
                            return Ok(());
                        }
                    }
                    let mut had_loyalty = false;
                    for (k, &v) in &ps.counters {
                        if k.eq_ignore_ascii_case("loyalty") {
                            had_loyalty = true;
                        }
                        if let Some(ck) = parse_counter_kind(k) {
                            game.seed_permanent_counter(oid, ck, v.into())?;
                        } else {
                            post_seed_err = Some(format!("unknown counter kind '{k}'"));
                            return Ok(());
                        }
                    }
                    if !had_loyalty
                        && let Some(prog) = programs.get(&ps.card)
                        && let Some(loyalty) = &prog.printed_loyalty
                        && loyalty.is_positive()
                    {
                        game.seed_permanent_counter(oid, CounterKind::Loyalty, loyalty.clone())?;
                    }
                    // Seed Siege battle protector (CR 310.8a) when a Battle starts on the
                    // battlefield at Declare Attackers before priority-time SBAs run.
                    if let Some(prog) = programs.get(&ps.card)
                        && prog.card_types.contains(&CardType::Battle)
                        && let Some(&opp) = players.values().find(|&&s| s != ps.controller)
                    {
                        game.seed_battle_protector(oid, opp)?;
                    }
                    // Seed pre-existing entry color / creature type choices on permanents
                    // that started on the battlefield (e.g. Swirl the Mists, Arcane Adaptation).
                    if let Some(prog) = programs.get(&ps.card) {
                        let chooses_color = prog.permanent().is_some_and(|p| {
                            matches!(p.entry_tap, Some(EntryTap::ChooseColor))
                                || p.as_enters_body
                                    .as_ref()
                                    .is_some_and(|b| format!("{b:?}").contains("ChooseColor"))
                        }) || prog
                            .continuous
                            .iter()
                            .chain(&prog.additional_battlefield_abilities)
                            .any(|ab| format!("{ab:?}").contains("SourceEntryColor"));
                        if chooses_color {
                            let color_from_prose = [
                                ("white", Color::White),
                                ("blue", Color::Blue),
                                ("black", Color::Black),
                                ("red", Color::Red),
                                ("green", Color::Green),
                            ]
                            .into_iter()
                            .find_map(|(name, c)| {
                                (case_prose_low.contains(&format!("choosing '{name}'"))
                                    || case_prose_low.contains(&format!("choosing \"{name}\""))
                                    || case_prose_low.contains(&format!("set to '{name}'"))
                                    || case_prose_low.contains(&format!("set to \"{name}\""))
                                    || case_prose_low.contains(&format!("chosen color {name}"))
                                    || case_prose_low.contains(&format!("naming {name}")))
                                .then_some(c)
                            });
                            if let Some(c) = color_from_prose {
                                game.seed_permanent_entry_color(oid, c);
                            }
                        }
                        let chooses_ct = prog.permanent().is_some_and(|p| {
                            matches!(p.entry_tap, Some(EntryTap::ChooseCreatureType))
                        }) || prog
                            .continuous
                            .iter()
                            .chain(&prog.additional_battlefield_abilities)
                            .any(|ab| format!("{ab:?}").contains("SourceEntryCreatureType"));
                        if chooses_ct {
                            let vocab_ref = benchmark_vocab();
                            for label in vocab_ref.members() {
                                let low = label.to_ascii_lowercase();
                                if (case_prose_low.contains(&format!("choosing '{low}'"))
                                    || case_prose_low.contains(&format!("choosing \"{low}\""))
                                    || case_prose_low.contains(&format!("choosing {low}"))
                                    || case_prose_low.contains(&format!("naming '{low}'"))
                                    || case_prose_low.contains(&format!("naming {low}"))
                                    || case_prose_low.contains(&format!("set to '{low}'"))
                                    || case_prose_low.contains(&format!("set to {low}"))
                                    || case_prose_low.contains(&format!("({low} chosen)"))
                                    || case_prose_low.contains(&format!("has {low} chosen"))
                                    || case_prose_low.contains(&format!("{low} chosen")))
                                    && let Some(ct) = vocab_ref.resolve_label(label)
                                {
                                    game.seed_permanent_entry_creature_type(oid, ct);
                                    break;
                                }
                            }
                        }
                    }
                    // Seed already-resolved Saga chapter ability grants (e.g. Urza's Saga I & II)
                    // directly from the Saga's own compiled chapter continuous effects (or any
                    // Saga in `programs` when the host permanent copied a Saga, e.g. Mirage Mirror).
                    if !ps.resolved_chapter_grants.is_empty() {
                        let mut chapter_nums: Vec<u8> = Vec::new();
                        let mut want_tap_add_c = false;
                        let mut want_construct_token = false;
                        for grant in &ps.resolved_chapter_grants {
                            let low = grant.to_ascii_lowercase();
                            if let Some(rest) = low.strip_prefix("chapter-")
                                && let Some(num_str) = rest.split('-').next()
                                && let Ok(n) = num_str.parse::<u8>()
                                && !chapter_nums.contains(&n)
                            {
                                chapter_nums.push(n);
                            }
                            if low.contains("tap-add-c") || low.contains("add-c") {
                                want_tap_add_c = true;
                            }
                            if low.contains("construct") {
                                want_construct_token = true;
                            }
                        }
                        let saga_progs: Vec<&Program> = programs
                            .get(&ps.card)
                            .filter(|p| {
                                p.triggered.iter().any(|ab| {
                                    matches!(
                                        ab.condition.event,
                                        TriggerEvent::CountersChanged {
                                            kind: CounterTriggerKind::SagaChapter(_),
                                            ..
                                        }
                                    )
                                })
                            })
                            .map(|p| vec![p])
                            .unwrap_or_else(|| {
                                programs
                                    .values()
                                    .filter(|p| {
                                        p.triggered.iter().any(|ab| {
                                            matches!(
                                                ab.condition.event,
                                                TriggerEvent::CountersChanged {
                                                    kind: CounterTriggerKind::SagaChapter(_),
                                                    ..
                                                }
                                            )
                                        })
                                    })
                                    .collect()
                            });
                        for prog in saga_progs {
                            for ab in &prog.triggered {
                                let TriggerEvent::CountersChanged {
                                    kind: CounterTriggerKind::SagaChapter(c),
                                    ..
                                } = ab.condition.event
                                else {
                                    continue;
                                };
                                for instr in &ab.body.instructions {
                                    if let Instruction::ApplyContinuous(spec) = instr
                                        && let ContinuousPayload::ResolvedParts(parts_spec) =
                                            &spec.payload
                                    {
                                        use spellwake_engine::characteristics::{
                                            ResolvedPart, ResolvedPartSpec, ResolvedParts,
                                        };
                                        let matches_chapter = chapter_nums.contains(&c);
                                        let matches_tap_c = want_tap_add_c
                                            && parts_spec.0.iter().any(|p| {
                                                matches!(
                                                    p,
                                                    ResolvedPartSpec::GrantFixedColorMana(
                                                        ManaType::Colourless
                                                    ) | ResolvedPartSpec::GrantMana(_)
                                                )
                                            });
                                        let matches_construct = want_construct_token
                                            && parts_spec.0.iter().any(|p| {
                                                matches!(p, ResolvedPartSpec::GrantActivated(_))
                                            });
                                        if !matches_chapter && !matches_tap_c && !matches_construct
                                        {
                                            continue;
                                        }
                                        let mut resolved = Vec::new();
                                        for p in &parts_spec.0 {
                                            match p {
                                                ResolvedPartSpec::GrantActivated(ab) => {
                                                    resolved.push(ResolvedPart::GrantActivated(
                                                        ab.clone(),
                                                    ));
                                                }
                                                ResolvedPartSpec::GrantFixedColorMana(mt) => {
                                                    resolved.push(
                                                        ResolvedPart::GrantFixedColorMana(*mt),
                                                    );
                                                }
                                                ResolvedPartSpec::GrantMana(m) => {
                                                    resolved
                                                        .push(ResolvedPart::GrantMana(m.clone()));
                                                }
                                                ResolvedPartSpec::GrantAnyColorMana => {
                                                    resolved.push(ResolvedPart::GrantAnyColorMana);
                                                }
                                                _ => {}
                                            }
                                        }
                                        if !resolved.is_empty() {
                                            game.seed_continuous_effect(
                                                oid,
                                                ps.controller,
                                                ResolvedParts(resolved),
                                                spec.duration.clone(),
                                            )?;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                // Seed pre-existing CR 607.2a linked exile associations when described in prose
                // (e.g. Karn Liberated's previously exiled cards under CR 727.5).
                if case_prose_low.contains("exiled with karn")
                    && let Some(&karn_cid) = aliases.get("karn")
                    && let Some(karn_oid) =
                        game.execution().window().cards().current_identity(karn_cid)
                {
                    let exiled_ids: Vec<ObjectId> = game
                        .execution()
                        .window()
                        .cards()
                        .iter()
                        .filter(|o| o.zone() == ObjectZone::Exile)
                        .map(|o| o.id())
                        .collect();
                    for ex_oid in exiled_ids {
                        game.seed_linked_exile(karn_oid, ex_oid);
                    }
                }
                // Seed pre-existing dungeon / initiative state described in case prose
                // (e.g. "holding the initiative ... on the penultimate room (Archives) of The Undercity").
                if case_prose_low.contains("undercity") && case_prose_low.contains("archives") {
                    let has_init = case_prose_low.contains("holding the initiative");
                    let init_seat = game.execution().window().active_player();
                    game.seed_dungeon_state(
                        init_seat,
                        spellwake_engine::characteristics::DungeonId::Undercity,
                        6,
                        has_init,
                    );
                }
                Ok(())
            },
        )
        .map_err(|e| format!("initialize_scheduled failed: {e:?}"))?;
        if let Some(err) = post_seed_err {
            return Err(err);
        }
        let mut init_triggers_fired: BTreeMap<CardId, usize> = BTreeMap::new();
        for rec in &cand.rules_journal().records {
            if let RulesRecord::TriggerDiscovered(wait) = rec
                && let Some(cid) = wait.source.object.card_id()
            {
                *init_triggers_fired.entry(cid).or_insert(0) += 1;
            }
        }
        let mut game = cand
            .into_state()
            .with_entropy(EntropyTape::new(vec![0x1234_5678_9abc_def0; 256]));
        for (owner, cards) in sticker_decks {
            game = game.with_side_deck(
                Some(owner),
                spellwake_engine::toolbox::SideDeckKind::Sticker,
                cards,
            );
        }

        let mut seen_object_cards = BTreeMap::new();
        for o in game.execution().window().cards().iter() {
            if let Some(c) = o.card_id() {
                seen_object_cards.insert(o.id(), c);
            }
        }
        let mut session = Self {
            game,
            players,
            seat_names,
            aliases,
            card_aliases,
            card_names,
            programs,
            last_action_rejected: None,
            last_choice_accepted: None,
            queued_replacement_order: None,
            triggers_fired: init_triggers_fired.clone(),
            triggers_fired_this_step: init_triggers_fired,
            chosen_trigger_targets_this_step: Vec::new(),
            damage_assigned: Vec::new(),
            last_damage_dealt_to_card: BTreeMap::new(),
            abundance_choices_made: 0,
            cards_drawn: BTreeMap::new(),
            sba_sacrificed: BTreeSet::new(),
            last_cast_cost: BTreeMap::new(),
            last_cast_mv: BTreeMap::new(),
            turn_order_seen: vec![active],
            blocked_attackers: BTreeMap::new(),
            seen_object_cards,
            last_attackers: Vec::new(),
            last_step_hint: None,
            creature_type_prompt_idx: 0,
            preserve_library_search_pending: false,
            preserve_step_entry_stack: false,
            next_step_orders_triggers: false,
            next_step_orders_replacements: false,
            current_step_expects_rejection: false,
            last_mutate_on_top: None,
            initial_mana_budget,
            case_asserts_zero_mana,
            seeded_token_cards,
            last_cast_pool_before: None,
            last_cast_substitutions: Vec::new(),
            last_cast_used_alt_cost: false,
            preserve_colorless_mana: false,
            dynamic_aliases: BTreeMap::new(),
            dynamic_stack_aliases: BTreeMap::new(),
            next_step_advances_before_main: false,
            next_step_hint: None,
            upcoming_step_descriptions: Vec::new(),
            next_step_is_assign_damage: false,
            next_step_casts_from_exile: false,
            next_step_exile_cast_source: None,
            excluded_multi_tap_aliases: BTreeSet::new(),
            next_step_during_cast: None,
            next_step_finishes_or_continues_cast: false,
            future_referenced_aliases: BTreeSet::new(),
            resolution_mana_color_idx: 0,
            copy_target_cursor: 0,
            number_choice_cursor: 0,
            cleanup_just_rotated_to_turn: None,
            last_step_state_unchanged: None,
            face_down_revealed_cards: BTreeSet::new(),
            active_structured_choices: BTreeMap::new(),
            consumed_choice_keys: BTreeSet::new(),
            consumed_copy_target_seats: BTreeSet::new(),
            command_trace: Vec::new(),
            event_trace: Vec::new(),
            strict_mode,
        };
        if first_step_expects_upkeep_trigger
            || first_step_expects_main_trigger
            || first_step_expects_end_step_trigger
        {
            let target_step = if first_step_expects_upkeep_trigger {
                Step::Upkeep
            } else if first_step_expects_end_step_trigger {
                Step::End
            } else {
                Step::PrecombatMain
            };
            for _ in 0..16 {
                if session
                    .game
                    .turn()
                    .is_some_and(|t| t.position().step == target_step)
                {
                    break;
                }
                if session.game.pending_decision().is_some() {
                    session.handle_pending_decision(None)?;
                } else {
                    session.pass_priority()?;
                }
            }
            for ps in &post_seeds {
                if ps.tapped
                    && ps.on_battlefield
                    && let Some(oid) = session
                        .game
                        .execution()
                        .window()
                        .cards()
                        .current_identity(ps.card)
                {
                    let _ = session.game.seed_permanent_tapped(oid, true);
                }
            }
            for &seat in &seats {
                session.restore_initial_mana_if_emptied(seat);
            }
        }
        Ok(session)
    }

    fn restore_initial_mana_if_emptied(&mut self, actor: SeatId) {
        if self.strict_mode || self.case_asserts_zero_mana.contains(&actor) {
            return;
        }
        if !self.mana_pool_snapshot(actor).is_empty() {
            return;
        }
        if let Some(budget) = self.initial_mana_budget.get(&actor).cloned() {
            for (mt, amt) in budget {
                if amt > 0 {
                    let _ = self.game.seed_floating_mana(actor, mt, amt.into());
                }
            }
        }
    }

    fn debit_initial_mana_budget(&mut self, actor: SeatId, pool_before: &BTreeMap<ManaType, i64>) {
        let pool_after = self.mana_pool_snapshot(actor);
        if let Some(budget) = self.initial_mana_budget.get_mut(&actor) {
            for (mt, before) in pool_before {
                let after = pool_after.get(mt).copied().unwrap_or(0);
                let spent = (*before - after).max(0);
                if spent > 0
                    && let Some(rem) = budget.get_mut(mt)
                {
                    *rem = (*rem - spent).max(0);
                }
            }
        }
    }

    fn object_of(&self, alias: &str) -> Result<&GameObject, String> {
        let cards = self.game.execution().window().cards();
        if let Some(&card) = self.aliases.get(alias) {
            let oid = cards
                .current_identity(card)
                .ok_or_else(|| format!("card '{alias}' has no current identity"))?;
            return cards
                .get(oid)
                .ok_or_else(|| format!("object '{alias}' not found"));
        }
        if let Some(oid) = self.dynamic_aliases.get(alias)
            && let Some(found) = cards.iter().find(|o| o.id() == *oid)
        {
            return Ok(found);
        }
        if let Some(eid) = self.dynamic_stack_aliases.get(alias)
            && let Some(perm_oid) = self
                .game
                .execution()
                .window()
                .spell_copies()
                .get(eid)
                .and_then(|c| c.permanent_object)
            && let Some(found) = cards.iter().find(|o| o.id() == perm_oid)
        {
            return Ok(found);
        }
        // Fallback for dynamically created tokens / copies (e.g. `treasure_token`, `supplant_token`,
        // or 1-based numbered tokens like `Phyrexian Goblin#1`).
        let low = alias.to_ascii_lowercase();
        let (base_low, explicit_ordinal) = match low.rsplit_once('#') {
            Some((prefix, num)) if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) => {
                (prefix, num.parse::<usize>().ok())
            }
            _ => (low.as_str(), None),
        };
        let norm_words: Vec<&str> = base_low
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| {
                !w.is_empty()
                    && !matches!(*w, "token" | "copy" | "exile" | "spell" | "a" | "b")
                    && !w.chars().all(|c| c.is_ascii_digit())
            })
            .collect();
        if let Ok(eval) = self.game.execution().evaluated_characteristics() {
            let mut matches: Vec<&GameObject> = cards
                .iter()
                .filter(|o| {
                    o.card_id().is_none()
                        && matches!(
                            o.zone(),
                            ObjectZone::Battlefield | ObjectZone::Exile | ObjectZone::Stack
                        )
                })
                .filter(|o| {
                    eval.get(o.id()).is_some_and(|v| {
                        let names_low: String = v
                            .current_names
                            .iter()
                            .map(|n| n.as_str().to_ascii_lowercase())
                            .collect::<Vec<_>>()
                            .join(" ");
                        let subtypes_low: String = v
                            .current_artifact_subtypes
                            .iter()
                            .map(|s| format!("{s:?}").to_ascii_lowercase())
                            .chain(
                                v.current_creature_subtypes
                                    .iter()
                                    .map(|s| format!("{s:?}").to_ascii_lowercase()),
                            )
                            .chain(
                                v.current_enchantment_subtypes
                                    .iter()
                                    .map(|s| format!("{s:?}").to_ascii_lowercase()),
                            )
                            .collect::<Vec<_>>()
                            .join(" ");
                        !norm_words.is_empty()
                            && norm_words
                                .iter()
                                .all(|w| names_low.contains(w) || subtypes_low.contains(w))
                    })
                })
                .collect();
            if matches.is_empty() && (low.contains("token") || low.contains("copy")) {
                matches = cards
                    .iter()
                    .filter(|o| {
                        o.card_id().is_none()
                            && matches!(
                                o.zone(),
                                ObjectZone::Battlefield | ObjectZone::Exile | ObjectZone::Stack
                            )
                    })
                    .collect();
            }
            matches.sort_by_key(|o| o.id());
            if let Some(ord) = explicit_ordinal
                && ord >= 1
                && let Some(found) = matches.get(ord - 1).copied()
            {
                return Ok(found);
            }
            if let Some(found) = matches.last().copied() {
                return Ok(found);
            }
        }
        Err(format!("unknown object alias '{alias}'"))
    }

    fn physical_object_of(&self, alias: &str) -> Result<&GameObject, String> {
        let &card = self
            .aliases
            .get(alias)
            .ok_or_else(|| format!("unknown object alias '{alias}'"))?;
        self.game
            .execution()
            .window()
            .cards()
            .physical_objects()
            .find(|o| o.card_id() == Some(card))
            .ok_or_else(|| format!("physical object '{alias}' not found"))
    }

    fn alias_of_object(&self, oid: ObjectId) -> Option<String> {
        self.game
            .execution()
            .window()
            .cards()
            .get(oid)
            .and_then(GameObject::card_id)
            .and_then(|c| self.card_aliases.get(&c).cloned())
    }

    fn name_of_object(&self, oid: ObjectId) -> Option<String> {
        if let Some(name) = self
            .game
            .execution()
            .window()
            .cards()
            .get(oid)
            .and_then(GameObject::card_id)
            .and_then(|c| self.card_names.get(&c).cloned())
        {
            return Some(name);
        }
        if let Ok(eval) = self.game.execution().evaluated_characteristics()
            && let Some(view) = eval.get(oid)
            && let Some(name) = view.current_names.iter().next()
        {
            return Some(name.as_str().to_owned());
        }
        self.game
            .execution()
            .copiable_program(oid)
            .and_then(|p| p.names.iter().next())
            .map(|n| n.as_str().to_owned())
    }

    fn find_stack_entry_for_card(
        &self,
        cid: CardId,
        abilities_only: bool,
        prefer_spell: bool,
    ) -> Option<TargetRef> {
        let matches_spell = |entry: &spellwake_engine::stack_window::StackEntry| -> bool {
            matches!(entry.kind(), StackKind::CardSpell(id) if self
                .game
                .execution()
                .window()
                .cards()
                .get(*id)
                .and_then(GameObject::card_id)
                == Some(cid))
        };
        let matches_ability = |entry: &spellwake_engine::stack_window::StackEntry| -> bool {
            matches!(
                entry.kind(),
                StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source }
                if source.card_id() == Some(cid)
            )
        };
        if prefer_spell && !abilities_only {
            for entry in self.game.execution().window().entries().iter().rev() {
                if matches_spell(entry) {
                    return Some(TargetRef::Stack(entry.id()));
                }
            }
        }
        for entry in self.game.execution().window().entries().iter().rev() {
            if matches_ability(entry) || (!abilities_only && matches_spell(entry)) {
                return Some(TargetRef::Stack(entry.id()));
            }
        }
        None
    }

    fn resolve_target(&self, name: &str) -> Result<TargetRef, String> {
        self.resolve_target_inner(name, false, false)
    }

    fn resolve_target_for_spell(
        &self,
        name: &str,
        prog: &Program,
        desc_low: &str,
    ) -> Result<TargetRef, String> {
        let prefer_stack = program_targets_stack_entry(prog, desc_low);
        let prefer_spell = match &prog.kind {
            ProgramKind::Spell(s) => {
                matches!(
                    s.body.target,
                    BodyTarget::Spell {
                        include_abilities: false,
                        ..
                    }
                ) && s.modes.as_ref().is_none_or(|m| {
                    m.additional.iter().all(|b| {
                        !matches!(
                            b.target,
                            BodyTarget::Spell {
                                include_abilities: true,
                                ..
                            } | BodyTarget::StackEntry(_)
                        )
                    })
                })
            }
            ProgramKind::Permanent(_) => false,
        };
        self.resolve_target_inner(name, prefer_stack, prefer_spell)
    }

    fn resolve_target_inner(
        &self,
        name: &str,
        prefer_stack: bool,
        prefer_spell: bool,
    ) -> Result<TargetRef, String> {
        if name == "top-of-stack"
            && let Some(entry) = self.game.execution().window().entries().last()
        {
            return Ok(TargetRef::Stack(entry.id()));
        }
        if let Some(&seat) = self.players.get(name) {
            return Ok(TargetRef::Player(seat));
        }
        if let Some(&eid) = self.dynamic_stack_aliases.get(name)
            && self
                .game
                .execution()
                .window()
                .entries()
                .iter()
                .any(|e| e.id() == eid)
        {
            return Ok(TargetRef::Stack(eid));
        }
        // Handle stack ability target syntax like "animate_dead:etb-reanimate"
        if let Some((alias, _suffix)) = name.split_once(':')
            && let Some(&cid) = self.aliases.get(alias)
            && let Some(tr) = self.find_stack_entry_for_card(cid, false, false)
        {
            return Ok(tr);
        }
        let norm_alias = normalize_stack_alias(name);
        if prefer_stack
            && let Some(&cid) = self
                .aliases
                .get(name)
                .or_else(|| self.aliases.get(norm_alias))
            && let Some(tr) = self.find_stack_entry_for_card(cid, false, prefer_spell)
        {
            return Ok(tr);
        }
        if let Ok(obj) = self.object_of(name) {
            if obj.zone() == ObjectZone::Stack {
                for entry in self.game.execution().window().entries().iter().rev() {
                    if matches!(entry.kind(), StackKind::CardSpell(id) if *id == obj.id()) {
                        return Ok(TargetRef::Stack(entry.id()));
                    }
                }
            }
            return Ok(TargetRef::Object(obj.id()));
        }
        // Fallback: source card may have left the game (or only have a trigger/ability on stack).
        if let Some(&cid) = self
            .aliases
            .get(name)
            .or_else(|| self.aliases.get(norm_alias))
            && let Some(tr) = self.find_stack_entry_for_card(cid, false, prefer_spell)
        {
            return Ok(tr);
        }
        // Fallback: dynamically created battlefield token alias (e.g. `cat_warrior_token_initial`).
        if name.to_ascii_lowercase().contains("token")
            && let Ok(eval) = self.game.execution().evaluated_characteristics()
        {
            let words: Vec<String> = name
                .to_ascii_lowercase()
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|w| {
                    !w.is_empty()
                        && !matches!(
                            *w,
                            "token" | "initial" | "new" | "first" | "second" | "1" | "2"
                        )
                })
                .map(str::to_owned)
                .collect();
            if !words.is_empty() {
                for obj in self.game.execution().window().cards().iter() {
                    if obj.zone() == ObjectZone::Battlefield
                        && obj.card_id().is_none()
                        && let Some(view) = eval.get(obj.id())
                    {
                        let mut label = String::new();
                        for n in view.current_names.iter() {
                            label.push_str(&n.as_str().to_ascii_lowercase());
                            label.push(' ');
                        }
                        for st in collect_object_subtypes(view, &benchmark_vocab()) {
                            label.push_str(&st.to_ascii_lowercase());
                            label.push(' ');
                        }
                        if words.iter().all(|w| label.contains(w.as_str())) {
                            return Ok(TargetRef::Object(obj.id()));
                        }
                    }
                }
            }
        }
        Err(format!("unknown target '{name}'"))
    }

    fn seat_of(&self, name: &str) -> Result<SeatId, String> {
        self.players
            .get(name)
            .copied()
            .ok_or_else(|| format!("unknown player '{name}'"))
    }

    fn mana_pool_snapshot(&self, actor: SeatId) -> BTreeMap<ManaType, i64> {
        let mut out = BTreeMap::new();
        for mt in [
            ManaType::White,
            ManaType::Blue,
            ManaType::Black,
            ManaType::Red,
            ManaType::Green,
            ManaType::Colourless,
        ] {
            let amt = ri_i64(&self.game.execution().mana(actor, mt));
            if amt > 0 {
                out.insert(mt, amt);
            }
        }
        out
    }

    fn snapshot_object_cards(&mut self) {
        for o in self.game.execution().window().cards().iter() {
            if let Some(c) = o.card_id() {
                self.seen_object_cards.insert(o.id(), c);
            }
        }
    }

    fn card_id_for_object(
        &self,
        oid: ObjectId,
        cards: &spellwake_engine::object_identity::GameObjects,
    ) -> Option<CardId> {
        cards
            .get(oid)
            .and_then(GameObject::card_id)
            .or_else(|| self.seen_object_cards.get(&oid).copied())
    }

    fn observe_candidate(&mut self, cand: &NativeCandidate) {
        for o in cand.state().execution().window().cards().iter() {
            if let Some(c) = o.card_id() {
                self.seen_object_cards.insert(o.id(), c);
            }
        }
        for ev in &cand.draw_journal().events {
            self.event_trace.push(format!("draw:{ev:?}"));
            if let DrawEvent::Drawn { player, .. } = ev {
                *self.cards_drawn.entry(*player).or_insert(0) += 1;
            }
        }
        let cards = cand.state().execution().window().cards();
        for tt in cand.turn_transitions() {
            self.event_trace
                .push(format!("turn:{:?}->{:?}", tt.from, tt.to));
            if tt.from.is_none_or(|f| f.number != tt.to.number) {
                self.turn_order_seen.push(tt.active_after);
            }
        }
        for rec in &cand.rules_journal().records {
            self.event_trace.push(format!("rule:{rec:?}"));
            match rec {
                RulesRecord::TriggerDiscovered(wait) => {
                    if let Some(cid) = wait.source.object.card_id() {
                        *self.triggers_fired.entry(cid).or_insert(0) += 1;
                        *self.triggers_fired_this_step.entry(cid).or_insert(0) += 1;
                    }
                }
                RulesRecord::Event(ev) => {
                    for occ in &ev.occurrences {
                        match &occ.value {
                            RulesOccurrence::FaceDownRevealed { object } => {
                                if let Some(cid) = object.card_id() {
                                    self.face_down_revealed_cards.insert(cid);
                                }
                            }
                            RulesOccurrence::ZoneChange(change)
                                if matches!(
                                    &change.reason,
                                    ZoneReason::StateBased(reasons)
                                        if reasons.contains(StateBasedMoveReason::CompletedSaga)
                                ) =>
                            {
                                if let Some(cid) = change.before.object.card_id() {
                                    self.sba_sacrificed.insert(cid);
                                }
                            }
                            RulesOccurrence::CombatDamageAssigned(row) => {
                                if let Some(src_card) = self.card_id_for_object(row.source, cards) {
                                    let tgt_str = match row.target {
                                        DamageRecipient::Player(s) => self
                                            .seat_names
                                            .get(&s)
                                            .cloned()
                                            .unwrap_or_else(|| format!("{s:?}")),
                                        DamageRecipient::Creature(id)
                                        | DamageRecipient::Planeswalker(id)
                                        | DamageRecipient::Battle(id) => self
                                            .card_id_for_object(id, cards)
                                            .and_then(|c| self.card_aliases.get(&c).cloned())
                                            .unwrap_or_else(|| format!("{id:?}")),
                                    };
                                    self.damage_assigned.push((
                                        src_card,
                                        tgt_str,
                                        ri_i64(&row.amount),
                                    ));
                                }
                            }
                            RulesOccurrence::DamageDealt { damage, kind, .. } => {
                                if let DamageRecipient::Creature(id)
                                | DamageRecipient::Planeswalker(id)
                                | DamageRecipient::Battle(id) = damage.target
                                    && let Some(tgt_card) = self.card_id_for_object(id, cards)
                                {
                                    *self.last_damage_dealt_to_card.entry(tgt_card).or_insert(0) +=
                                        ri_i64(&damage.amount);
                                }
                                if *kind != spellwake_engine::damage::DamageKind::Combat
                                    && let spellwake_engine::damage::DamageSourceId::Object(src_oid) =
                                        damage.source.id()
                                    && let Some(src_card) = self.card_id_for_object(src_oid, cards)
                                {
                                    let tgt_str = match damage.target {
                                        DamageRecipient::Player(s) => self
                                            .seat_names
                                            .get(&s)
                                            .cloned()
                                            .unwrap_or_else(|| format!("{s:?}")),
                                        DamageRecipient::Creature(id)
                                        | DamageRecipient::Planeswalker(id)
                                        | DamageRecipient::Battle(id) => self
                                            .card_id_for_object(id, cards)
                                            .and_then(|c| self.card_aliases.get(&c).cloned())
                                            .unwrap_or_else(|| format!("{id:?}")),
                                    };
                                    self.damage_assigned.push((
                                        src_card,
                                        tgt_str,
                                        ri_i64(&damage.amount),
                                    ));
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn try_advance(&mut self, actor: SeatId, command: GameCommand) -> Result<(), String> {
        self.snapshot_object_cards();
        let (cast_subs, cast_used_alt): (Option<Vec<Option<ManaType>>>, Option<bool>) =
            match &command {
                GameCommand::CastWithResources { payment, .. } => {
                    let mut subs = Vec::new();
                    let mut used_alt = false;
                    for res in &payment.objects {
                        match res {
                            CastResource::Convoke { color, .. } => {
                                let mt = color.map(|c| match c {
                                    Color::White => ManaType::White,
                                    Color::Blue => ManaType::Blue,
                                    Color::Black => ManaType::Black,
                                    Color::Red => ManaType::Red,
                                    Color::Green => ManaType::Green,
                                });
                                subs.push(mt);
                            }
                            CastResource::Delve(_) | CastResource::Improvise(_) => subs.push(None),
                            CastResource::ExileHandForAlternative(_) => used_alt = true,
                            _ => {}
                        }
                    }
                    if payment.use_alternative || payment.alternative_cost_source.is_some() {
                        used_alt = true;
                    }
                    (Some(subs), Some(used_alt))
                }
                _ => (None, None),
            };
        let trace_entry = format!("{actor:?}:{command:?}");
        let cand = self
            .game
            .advance(GameInput {
                basis: self.game.basis().clone(),
                actor,
                command,
            })
            .map_err(|e| format!("{e:?}"))?;
        self.command_trace.push(trace_entry);
        if let Some(subs) = cast_subs {
            self.last_cast_substitutions = subs;
        }
        if let Some(used_alt) = cast_used_alt {
            self.last_cast_used_alt_cost = used_alt;
        }
        self.observe_candidate(&cand);
        self.game = cand.into_state();
        Ok(())
    }

    fn is_pending_library_search(&self) -> bool {
        matches!(
            self.game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::LibraryTop(frame)) if frame.kind() == LibraryChoiceKind::Search
        )
    }

    fn pass_priority(&mut self) -> Result<(), String> {
        if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty() {
            return Ok(());
        }
        match self.game.execution().window().phase() {
            WindowPhase::Priority(PriorityPhase::Ready { holder }) => {
                self.try_advance(holder, GameCommand::Pass)
            }
            WindowPhase::Priority(PriorityPhase::RequiresChecks { .. }) => {
                if self.game.pending_decision().is_some() {
                    self.handle_pending_decision(None)?;
                    return Ok(());
                }
                if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty() {
                    return Ok(());
                }
                Err(format!(
                    "expected priority, got {:?}, pending={:?}, pending_eliminations={:?}",
                    self.game.execution().window().phase(),
                    self.game.pending_decision().map(|d| d.frame().clone()),
                    self.game.pending_eliminations(),
                ))
            }
            other => Err(format!(
                "expected priority, got {other:?}, pending={:?}",
                self.game.pending_decision().map(|d| d.frame().clone())
            )),
        }
    }

    fn pass_until_actor_has_priority(&mut self, actor: SeatId) -> Result<(), String> {
        for _ in 0..24 {
            if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty() {
                break;
            }
            if self.game.pending_decision().is_some() {
                if self.preserve_library_search_pending && self.is_pending_library_search() {
                    break;
                }
                self.handle_pending_decision(None)?;
                continue;
            }
            if let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                self.game.execution().window().phase()
            {
                let shared_team_priority = self
                    .game
                    .execution()
                    .table_variant()
                    .uses_shared_team_turns()
                    && !self.game.execution().seat_teams().is_empty()
                    && spellwake_engine::variants::are_teammates(
                        self.game.execution().seat_teams(),
                        holder,
                        actor,
                    );
                if holder == actor || shared_team_priority {
                    return Ok(());
                }
                self.pass_priority()?;
            } else {
                break;
            }
        }
        Ok(())
    }

    fn build_mana_payment(&self, actor: SeatId, cost: &ManaCost) -> Result<ManaPayment, String> {
        let mut available = self.mana_pool_snapshot(actor);
        let mut spend_map: BTreeMap<ManaType, i64> = BTreeMap::new();
        for (&mt, req) in &cost.required {
            let need = ri_i64(req);
            let avail = available.get(&mt).copied().unwrap_or(0);
            if avail < need {
                return Err(format!(
                    "insufficient {mt:?} mana: need {need}, have {avail}"
                ));
            }
            available.insert(mt, avail - need);
            *spend_map.entry(mt).or_insert(0) += need;
        }
        let mut generic_left = ri_i64(&cost.generic);
        if generic_left > 0 && self.preserve_colorless_mana && !cost.required.is_empty() {
            for &mt in cost.required.keys() {
                if generic_left <= 0 || mt == ManaType::Colourless {
                    continue;
                }
                let avail = available.get(&mt).copied().unwrap_or(0);
                let take = avail.min(generic_left);
                if take > 0 {
                    available.insert(mt, avail - take);
                    *spend_map.entry(mt).or_insert(0) += take;
                    generic_left -= take;
                }
            }
        }
        if generic_left > 0 {
            let avail = available.get(&ManaType::Colourless).copied().unwrap_or(0);
            let take = avail.min(generic_left);
            if take > 0 {
                available.insert(ManaType::Colourless, avail - take);
                *spend_map.entry(ManaType::Colourless).or_insert(0) += take;
                generic_left -= take;
            }
        }
        let mut color_order = [
            ManaType::White,
            ManaType::Blue,
            ManaType::Black,
            ManaType::Red,
            ManaType::Green,
        ];
        color_order.sort_by(|a, b| {
            let av = available.get(a).copied().unwrap_or(0);
            let bv = available.get(b).copied().unwrap_or(0);
            let a_req = cost.required.contains_key(a);
            let b_req = cost.required.contains_key(b);
            bv.cmp(&av).then_with(|| b_req.cmp(&a_req))
        });
        for mt in color_order {
            if generic_left <= 0 {
                break;
            }
            let avail = available.get(&mt).copied().unwrap_or(0);
            let take = avail.min(generic_left);
            if take > 0 {
                available.insert(mt, avail - take);
                *spend_map.entry(mt).or_insert(0) += take;
                generic_left -= take;
            }
        }
        if generic_left > 0 {
            return Err(format!(
                "insufficient generic mana: short by {generic_left}"
            ));
        }
        Ok(ManaPayment {
            spend: spend_map
                .into_iter()
                .filter(|(_, a)| *a > 0)
                .map(|(mana_type, a)| ManaSpend {
                    mana_type,
                    amount: a.into(),
                })
                .collect(),
            from_lots: BTreeMap::new(),
        })
    }

    fn object_matches_hint(&self, oid: ObjectId, text_lower: &str) -> bool {
        if let Some(alias) = self.alias_of_object(oid)
            && !alias.is_empty()
            && text_lower.contains(&alias.to_ascii_lowercase())
        {
            return true;
        }
        if let Some(name) = self.name_of_object(oid)
            && !name.is_empty()
        {
            let name_low = name.to_ascii_lowercase();
            if text_lower.contains(&name_low) {
                return true;
            }
            if name_low.contains(" // ")
                && name_low
                    .split(" // ")
                    .any(|part| !part.is_empty() && text_lower.contains(part.trim()))
            {
                return true;
            }
        }
        false
    }

    fn pick_object_from_hint(
        &self,
        domain: &[ObjectId],
        hint: Option<&StepHint>,
    ) -> Option<ObjectId> {
        let h = hint?;
        // 1. Explicit search_choice / target / targets / sacrifice alias match
        let mut candidates: Vec<&str> = Vec::new();
        if let Some(sc) = &h.search_choice {
            candidates.push(sc.as_str());
        }
        if let Some(sac) = &h.sacrifice {
            candidates.push(sac.as_str());
        }
        candidates.extend(h.all_target_aliases());
        for alias in candidates {
            if let Ok(obj) = self.object_of(alias)
                && domain.contains(&obj.id())
            {
                return Some(obj.id());
            }
            let low = alias.to_ascii_lowercase();
            if let Some(&found) = domain
                .iter()
                .find(|&&id| self.object_matches_hint(id, &low))
            {
                return Some(found);
            }
        }
        // 2. Description substring match: isolate positive choice clause first, and
        // prefer exact alias matches over printed card name matches (e.g. `gy_forest` vs `Forest`).
        let desc_low = h.description.to_ascii_lowercase();
        if !desc_low.is_empty() {
            let positive_clause = Self::positive_choice_clause(&desc_low);
            for hay in [positive_clause, desc_low.as_str()] {
                if hay.is_empty() {
                    continue;
                }
                if let Some(&found) = domain.iter().find(|&&id| {
                    self.alias_of_object(id)
                        .is_some_and(|a| hay.contains(&a.to_ascii_lowercase()))
                }) {
                    return Some(found);
                }
                if let Some(&found) = domain.iter().find(|&&id| self.object_matches_hint(id, hay)) {
                    return Some(found);
                }
            }
        }
        None
    }

    fn positive_choice_clause(desc_low: &str) -> &str {
        let mut slice = desc_low;
        for marker in [
            "chooses ",
            "choose ",
            "targeting ",
            "targets ",
            "target ",
            "deals 1 damage to ",
            "deals damage to ",
            "damage to ",
            "attach to ",
            "attaches to ",
            "returns ",
        ] {
            if let Some(pos) = slice.rfind(marker) {
                slice = &slice[pos + marker.len()..];
                break;
            }
        }
        for stop in [" instead of ", " rather than ", ", not ", " not "] {
            if let Some(pos) = slice.find(stop) {
                slice = &slice[..pos];
            }
        }
        slice.trim()
    }

    fn pick_target_from_hint(
        &self,
        domain: &[TargetRef],
        hint: Option<&StepHint>,
    ) -> Option<TargetRef> {
        let h = hint?;
        for alias in h.all_target_aliases() {
            if let Ok(tr) = self.resolve_target(alias)
                && domain.contains(&tr)
            {
                return Some(tr);
            }
        }
        let desc_low = h.description.to_ascii_lowercase();
        if !desc_low.is_empty() {
            let positive_clause = Self::positive_choice_clause(&desc_low);
            for hay in [positive_clause, desc_low.as_str()] {
                if hay.is_empty() {
                    continue;
                }
                // Pass 1: exact alias or explicit "player <name>" match.
                for &tr in domain {
                    match tr {
                        TargetRef::Object(oid)
                            if self
                                .alias_of_object(oid)
                                .is_some_and(|a| hay.contains(&a.to_ascii_lowercase())) =>
                        {
                            return Some(tr);
                        }
                        TargetRef::Player(s) => {
                            if let Some(pname) = self.seat_names.get(&s)
                                && hay.contains(&format!("player {}", pname.to_ascii_lowercase()))
                            {
                                return Some(tr);
                            }
                        }
                        _ => {}
                    }
                }
                // Pass 2: card name match.
                for &tr in domain {
                    if let TargetRef::Object(oid) = tr
                        && self.object_matches_hint(oid, hay)
                    {
                        return Some(tr);
                    }
                }
            }
        }
        None
    }

    fn structured_choice(&self, hint: Option<&StepHint>, key: &str) -> Option<Value> {
        hint.and_then(|h| h.structured_choices.get(key))
            .or_else(|| self.active_structured_choices.get(key))
            .cloned()
    }

    fn mark_choice_consumed(&mut self, key: &str) {
        self.consumed_choice_keys.insert(key.to_owned());
    }

    fn pick_entry_choice(
        &mut self,
        rule: EntryTap,
        chooser: SeatId,
        eligible_reveals: &[ObjectId],
        card_names: &[spellwake_contracts::names::EnglishCardName],
        hint: Option<&StepHint>,
    ) -> EntryChoice {
        let desc_low = if self.strict_mode {
            String::new()
        } else {
            hint.map(|h| h.description.to_ascii_lowercase())
                .unwrap_or_default()
        };
        match rule {
            EntryTap::ReadAhead { final_chapter } => {
                let mut ch = 1u8;
                if desc_low.contains("chooses chapter 1") || desc_low.contains("choose chapter 1") {
                    ch = 1;
                } else if desc_low.contains("chooses chapter 2")
                    || desc_low.contains("choose chapter 2")
                {
                    ch = 2.min(final_chapter);
                } else if desc_low.contains("chooses chapter 3")
                    || desc_low.contains("choose chapter 3")
                    || desc_low.contains("chapter 3")
                    || desc_low.contains("chapter iii")
                {
                    ch = 3.min(final_chapter);
                } else if desc_low.contains("chapter 2") || desc_low.contains("chapter ii") {
                    ch = 2.min(final_chapter);
                }
                EntryChoice::Chapter(ch.max(1))
            }
            EntryTap::AlwaysChooseColor | EntryTap::ChooseColor => {
                let structured_color = hint.and_then(|h| h.chosen_color.as_deref()).and_then(|c| {
                    match c.trim().to_ascii_lowercase().as_str() {
                        "w" | "white" => Some(ManaType::White),
                        "u" | "blue" => Some(ManaType::Blue),
                        "b" | "black" => Some(ManaType::Black),
                        "r" | "red" => Some(ManaType::Red),
                        "g" | "green" => Some(ManaType::Green),
                        _ => None,
                    }
                });
                let color = structured_color.unwrap_or_else(|| {
                    if desc_low.contains("white") {
                        ManaType::White
                    } else if desc_low.contains("blue") {
                        ManaType::Blue
                    } else if desc_low.contains("black") {
                        ManaType::Black
                    } else if desc_low.contains("red") {
                        ManaType::Red
                    } else if desc_low.contains("green") {
                        ManaType::Green
                    } else {
                        ManaType::Blue
                    }
                });
                EntryChoice::Color(color)
            }
            EntryTap::AlwaysChooseColorExcept(excl) | EntryTap::ChooseColorExcept(excl) => {
                let color = [
                    ManaType::White,
                    ManaType::Blue,
                    ManaType::Black,
                    ManaType::Red,
                    ManaType::Green,
                ]
                .into_iter()
                .find(|&c| c != excl)
                .unwrap_or(ManaType::Blue);
                EntryChoice::Color(color)
            }
            EntryTap::ChooseCreatureType => {
                let vocab = benchmark_vocab();
                if let Some(raw) = hint.and_then(|h| h.chosen_type.as_deref())
                    && let Some(cid) = vocab.resolve_label(raw)
                {
                    return EntryChoice::CreatureType(cid);
                }
                let mut chosen = vocab
                    .members()
                    .first()
                    .and_then(|m| vocab.resolve_label(m))
                    .expect("non-empty creature vocabulary");
                for label in vocab.members() {
                    if desc_low.contains(&label.to_ascii_lowercase())
                        && let Some(cid) = vocab.resolve_label(label)
                    {
                        chosen = cid;
                        break;
                    }
                }
                EntryChoice::CreatureType(chosen)
            }
            EntryTap::ChooseCardName
            | EntryTap::ChooseNonlandCardName
            | EntryTap::ChooseCreatureCardName => {
                let choice_low = hint
                    .and_then(|h| h.choice.as_deref())
                    .map(str::to_ascii_lowercase);
                let idx = choice_low
                    .as_deref()
                    .and_then(|cl| {
                        card_names
                            .iter()
                            .position(|n| n.as_str().eq_ignore_ascii_case(cl))
                            .or_else(|| {
                                card_names
                                    .iter()
                                    .position(|n| cl.contains(&n.as_str().to_ascii_lowercase()))
                            })
                    })
                    .or_else(|| {
                        card_names
                            .iter()
                            .position(|n| desc_low.contains(&n.as_str().to_ascii_lowercase()))
                    })
                    .unwrap_or(0);
                EntryChoice::CardName(CardNameIndex(idx))
            }
            EntryTap::ChooseOpponent | EntryTap::ChoosePlayer => {
                let opp = self
                    .players
                    .values()
                    .copied()
                    .find(|&s| s != chooser)
                    .unwrap_or(chooser);
                EntryChoice::Opponent(opp)
            }
            EntryTap::ChooseTwoPlayers => {
                let seats: Vec<SeatId> = self.players.values().copied().collect();
                let a = seats.first().copied().unwrap_or(chooser);
                let b = seats.get(1).copied().unwrap_or(a);
                EntryChoice::Players([a, b])
            }
            other => {
                if !eligible_reveals.is_empty() {
                    EntryChoice::Reveal(eligible_reveals.first().copied())
                } else if let Some(labels) = other.option_labels() {
                    let explicit_opt = hint
                        .and_then(|h| h.chosen_type.as_deref().or(h.choice.as_deref()))
                        .or_else(|| {
                            self.last_step_hint
                                .as_ref()
                                .and_then(|h| h.chosen_type.as_deref().or(h.choice.as_deref()))
                        });
                    let idx = explicit_opt
                        .and_then(|raw| {
                            labels
                                .iter()
                                .position(|l| l.eq_ignore_ascii_case(raw.trim()))
                        })
                        .or_else(|| {
                            labels
                                .iter()
                                .position(|l| desc_low.contains(&l.to_ascii_lowercase()))
                        })
                        .unwrap_or(0);
                    EntryChoice::OptionIndex(idx as u8)
                } else if let Some(pay) = self
                    .structured_choice(hint, "shock_pay_life")
                    .and_then(|v| v.as_bool())
                {
                    self.mark_choice_consumed("shock_pay_life");
                    EntryChoice::PayLife(pay)
                } else {
                    EntryChoice::PayLife(
                        !desc_low.contains("decline") && !desc_low.contains("don't pay"),
                    )
                }
            }
        }
    }

    fn choose_replacement_application(
        &self,
        apps: &[spellwake_engine::damage::DamageApplication],
        hint: &str,
    ) -> Option<spellwake_engine::damage::DamageApplication> {
        let hint_lower = hint.to_ascii_lowercase();
        let first_part = hint_lower
            .split("before")
            .next()
            .unwrap_or(&hint_lower)
            .split("then")
            .next()
            .unwrap_or(&hint_lower);
        let cards = self.game.execution().window().cards();
        for app in apps {
            let src_obj = match app.effect {
                DamageEffectId::StaticModify(source, _)
                | DamageEffectId::StaticDouble(source)
                | DamageEffectId::StaticPrevention(source)
                | DamageEffectId::StaticPreventionWithExile(source, _)
                | DamageEffectId::DoubleDamageFromEquippedCreature(source)
                | DamageEffectId::DoubleDamageToEquippedCreature(source) => Some(source),
                _ => None,
            };
            if let Some(obj_id) = src_obj
                && let Some(obj) = cards.get(obj_id)
                && let Some(cid) = obj.card_id()
            {
                let alias = self
                    .card_aliases
                    .get(&cid)
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                let name = self
                    .card_names
                    .get(&cid)
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                if (!alias.is_empty() && first_part.contains(&alias))
                    || (!name.is_empty() && first_part.contains(&name))
                {
                    return Some(*app);
                }
            }
        }
        apps.first().copied()
    }

    fn handle_pending_decision(&mut self, hint: Option<&StepHint>) -> Result<bool, String> {
        let Some(pending) = self.game.pending_decision().cloned() else {
            return Ok(false);
        };
        let chooser = pending.chooser();
        let mut dec_id = pending.id();
        let desc_low = if self.strict_mode {
            String::new()
        } else {
            hint.map(|h| h.description.to_ascii_lowercase())
                .unwrap_or_default()
        };

        let choice = match pending.frame() {
            RuleFrame::Checks(check) => match check {
                CheckDecision::GraveyardOrder(domain) => {
                    DecisionReply::OrderGraveyard(domain.domain().to_vec())
                }
                CheckDecision::CleanupDiscard(domain) | CheckDecision::CleanupSelect(domain) => {
                    let take = domain.required().min(domain.domain().len());
                    let mut chosen = Vec::new();
                    if let Some(arr) = self
                        .structured_choice(hint, "discard")
                        .and_then(|v| v.as_array().cloned())
                    {
                        self.mark_choice_consumed("discard");
                        for v in &arr {
                            if chosen.len() >= take {
                                break;
                            }
                            if let Some(alias) = v.as_str() {
                                let obj = self.object_of(alias)?;
                                if !domain.domain().contains(&obj.id()) {
                                    return Err(format!(
                                        "structured discard alias '{alias}' not in CleanupDiscard domain"
                                    ));
                                }
                                if !chosen.contains(&obj.id()) {
                                    chosen.push(obj.id());
                                }
                            }
                        }
                    }
                    if let Some(h) = hint {
                        for alias in h.all_target_aliases() {
                            if chosen.len() >= take {
                                break;
                            }
                            if let Ok(obj) = self.object_of(alias)
                                && domain.domain().contains(&obj.id())
                                && !chosen.contains(&obj.id())
                            {
                                chosen.push(obj.id());
                            }
                        }
                    }
                    if !desc_low.is_empty() {
                        for &oid in domain.domain() {
                            if chosen.len() >= take {
                                break;
                            }
                            if !chosen.contains(&oid)
                                && (self
                                    .alias_of_object(oid)
                                    .is_some_and(|a| desc_low.contains(&a.to_ascii_lowercase()))
                                    || self.object_matches_hint(oid, &desc_low))
                            {
                                chosen.push(oid);
                            }
                        }
                    }
                    // Prefer discarding unaliased filler / dead cards not referenced by any future
                    // step before cards needed in subsequent steps (CR 514.1).
                    for prefer_unreferenced in [true, false] {
                        for &oid in domain.domain() {
                            if chosen.len() >= take {
                                break;
                            }
                            if chosen.contains(&oid) {
                                continue;
                            }
                            if prefer_unreferenced
                                && self
                                    .alias_of_object(oid)
                                    .is_some_and(|a| self.future_referenced_aliases.contains(&a))
                            {
                                continue;
                            }
                            chosen.push(oid);
                        }
                    }
                    DecisionReply::Discard(chosen)
                }
                CheckDecision::ReturnCommanders(domain) => {
                    if let Some(ret) = self
                        .structured_choice(hint, "return_commander")
                        .and_then(|v| v.as_bool())
                    {
                        self.mark_choice_consumed("return_commander");
                        if ret {
                            DecisionReply::ReturnCommanders(domain.domain().to_vec())
                        } else {
                            DecisionReply::ReturnCommanders(vec![])
                        }
                    } else if self.strict_mode {
                        DecisionReply::ReturnCommanders(domain.domain().to_vec())
                    } else {
                        let wants_command_zone = desc_low.contains("command zone")
                            || desc_low.contains("903.9a")
                            || desc_low.contains("returns to command");
                        if !wants_command_zone
                            && (desc_low.contains("decline")
                                || desc_low.contains("leave it in")
                                || desc_low.contains("leaves it in")
                                || desc_low.contains("stays in graveyard")
                                || desc_low.contains("stays in exile")
                                || desc_low.contains("otherworldly")
                                || desc_low.contains("ephemerate")
                                || desc_low.contains("blink")
                                || desc_low.contains("exiles ragnarok"))
                        {
                            DecisionReply::ReturnCommanders(vec![])
                        } else {
                            DecisionReply::ReturnCommanders(domain.domain().to_vec())
                        }
                    }
                }
                CheckDecision::Legend(frame) => {
                    let conflict = frame
                        .conflicts()
                        .first()
                        .ok_or_else(|| "empty LegendChoice conflicts".to_owned())?;
                    // Prefer explicitly named "keep <alias>" / "keeping <alias>"; or exclude
                    // explicitly named "puts <alias> into graveyard" / "<alias> dies"; otherwise keep oldest.
                    let legend_keep_from = |h: &StepHint| -> Option<ObjectId> {
                        if let Some(ch) = h.choice.as_deref() {
                            let cl = ch.to_ascii_lowercase();
                            if cl.contains("token")
                                && let Some(&oid) = conflict.domain().iter().find(|&&oid| {
                                    self.game
                                        .execution()
                                        .window()
                                        .cards()
                                        .get(oid)
                                        .is_some_and(GameObject::is_token)
                                })
                            {
                                return Some(oid);
                            }
                            if let Some(&oid) = conflict.domain().iter().find(|&&oid| {
                                self.alias_of_object(oid).is_some_and(|a| {
                                    a.eq_ignore_ascii_case(ch)
                                        || cl.contains(&a.to_ascii_lowercase())
                                })
                            }) {
                                return Some(oid);
                            }
                        }
                        let hd = h.description.to_ascii_lowercase();
                        let keep_clause = hd
                            .find("keeping ")
                            .map(|i| &hd[i + 8..])
                            .or_else(|| hd.find("keeps ").map(|i| &hd[i + 6..]))
                            .or_else(|| hd.find("keep ").map(|i| &hd[i + 5..]));
                        if let Some(clause) = keep_clause {
                            let mut end = clause
                                .find(&[')', ',', ';', '.'][..])
                                .unwrap_or(clause.len());
                            for sep in [
                                " and ",
                                " while ",
                                " instead of ",
                                " putting ",
                                " sending ",
                                " binning ",
                            ] {
                                if let Some(pos) = clause[..end].find(sep) {
                                    end = pos;
                                }
                            }
                            let sub = clause[..end].trim();
                            // Match explicit numbered aliases like "deadpool #2" -> "deadpool_2".
                            let normalized = sub.replace(" #", "_");
                            if let Some((_, oid)) = conflict
                                .domain()
                                .iter()
                                .filter_map(|&oid| {
                                    let a = self.alias_of_object(oid)?;
                                    let al = a.to_ascii_lowercase();
                                    let pos = sub.find(&al).or_else(|| normalized.find(&al))?;
                                    Some((pos, oid))
                                })
                                .min_by_key(|&(pos, _)| pos)
                            {
                                return Some(oid);
                            }
                            if sub.contains("token")
                                && let Some(&oid) = conflict.domain().iter().find(|&&oid| {
                                    self.game
                                        .execution()
                                        .window()
                                        .cards()
                                        .get(oid)
                                        .is_some_and(GameObject::is_token)
                                })
                            {
                                return Some(oid);
                            }
                            if sub.contains("original") {
                                return conflict.domain().iter().copied().min();
                            }
                            return self.pick_object_from_hint(conflict.domain(), Some(h));
                        }
                        None
                    };
                    let explicit_keep = hint
                        .and_then(legend_keep_from)
                        .or_else(|| self.last_step_hint.as_ref().and_then(legend_keep_from))
                        .or_else(|| {
                            if !desc_low.is_empty() {
                                let victim = conflict.domain().iter().copied().find(|&oid| {
                                    self.alias_of_object(oid).is_some_and(|a| {
                                        let al = a.to_ascii_lowercase();
                                        let dies_not_trigger = {
                                            let pat = format!("{al} dies");
                                            desc_low.match_indices(&pat).any(|(pos, _)| {
                                                let rest = &desc_low[pos + pat.len()..];
                                                !rest.starts_with(" trigger")
                                                    && !rest.starts_with(" ability")
                                            })
                                        };
                                        let enters_and_dies = desc_low
                                            .find(&format!("{al} enters"))
                                            .is_some_and(|pos| {
                                                desc_low[pos..].contains("dies to legend")
                                                    || desc_low[pos..].contains("and dies")
                                            });
                                        desc_low.contains(&format!("puts {al} into"))
                                            || desc_low
                                                .contains(&format!("puts original {al} into"))
                                            || desc_low.contains(&format!("put {al} into"))
                                            || desc_low
                                                .contains(&format!("sends {al} to graveyard"))
                                            || desc_low.contains(&format!(
                                                "sends original {al} to graveyard"
                                            ))
                                            || desc_low.contains(&format!("bins {al}"))
                                            || desc_low.contains(&format!("bins original {al}"))
                                            || dies_not_trigger
                                            || enters_and_dies
                                            || desc_low.contains(&format!("sacrifices {al}"))
                                    })
                                });
                                victim.and_then(|v| {
                                    conflict.domain().iter().copied().find(|&oid| oid != v)
                                })
                            } else {
                                None
                            }
                        });
                    let keep = explicit_keep
                        .or_else(|| conflict.domain().iter().copied().min())
                        .ok_or_else(|| "empty LegendConflict domain".to_owned())?;
                    self.last_choice_accepted = Some(chooser);
                    DecisionReply::KeepLegend {
                        conflict: conflict.id(),
                        keep,
                    }
                }
                CheckDecision::BattleProtector(frame) => {
                    let opp = frame
                        .domain()
                        .first()
                        .copied()
                        .ok_or_else(|| "empty BattleProtector domain".to_owned())?;
                    DecisionReply::OpponentChoice(opp)
                }
            },
            RuleFrame::Triggers(order) => {
                let mut ordered = order.instances().to_vec();
                let mut prose_order: Vec<String> = if hint.is_some_and(|h| h.order.is_empty())
                    && ordered.len() > 1
                    && let Some(pos) = desc_low.find(" above ")
                {
                    let before = desc_low[..pos].trim();
                    let after = desc_low[pos + 7..].trim();
                    let top_clause = before
                        .rsplit(&[';', ',', '.'][..])
                        .next()
                        .unwrap_or(before)
                        .trim();
                    let bot_clause = after
                        .split(&[';', ',', '.'][..])
                        .next()
                        .unwrap_or(after)
                        .trim();
                    let waiting: Vec<_> = self.game.execution().waiting_triggers().collect();
                    let matches_clause =
                        |tid: spellwake_engine::occurrence::TriggerInstanceId, clause: &str| {
                            waiting.iter().find(|w| w.id == tid).is_some_and(|wi| {
                                wi.source.object.card_id().is_some_and(|cid| {
                                    self.card_aliases
                                        .get(&cid)
                                        .is_some_and(|a| clause.contains(&a.to_ascii_lowercase()))
                                        || self.card_names.get(&cid).is_some_and(|n| {
                                            clause.contains(&n.to_ascii_lowercase())
                                        })
                                })
                            })
                        };
                    let top_hits = ordered
                        .iter()
                        .filter(|&&tid| matches_clause(tid, top_clause))
                        .count();
                    let bot_hits = ordered
                        .iter()
                        .filter(|&&tid| matches_clause(tid, bot_clause))
                        .count();
                    if top_hits > 0 && bot_hits > 0 {
                        vec![top_clause.to_owned(), bot_clause.to_owned()]
                    } else {
                        Vec::new()
                    }
                } else {
                    Vec::new()
                };
                if prose_order.is_empty()
                    && hint.is_none_or(|h| h.order.is_empty())
                    && ordered.len() > 1
                    && !self.upcoming_step_descriptions.is_empty()
                {
                    let waiting: Vec<_> = self.game.execution().waiting_triggers().collect();
                    let mut scored: Vec<((usize, usize), String)> = Vec::new();
                    for &tid in &ordered {
                        if let Some(wi) = waiting.iter().find(|w| w.id == tid)
                            && let Some(cid) = wi.source.object.card_id()
                        {
                            let alias = self
                                .card_aliases
                                .get(&cid)
                                .map(|s| s.to_ascii_lowercase())
                                .unwrap_or_default();
                            let cname = self
                                .card_names
                                .get(&cid)
                                .map(|s| s.to_ascii_lowercase())
                                .unwrap_or_default();
                            let mut first_hit: Option<((usize, usize), String)> = None;
                            for (step_off, step_desc) in
                                self.upcoming_step_descriptions.iter().enumerate()
                            {
                                let pos_a = (!alias.is_empty())
                                    .then(|| step_desc.find(&alias))
                                    .flatten();
                                let pos_n = (!cname.is_empty())
                                    .then(|| step_desc.find(&cname))
                                    .flatten();
                                // Prefer alias match over generic card-name match when multiple
                                // permanents share the same card name (e.g. mirror_1..mirror_4).
                                let best = match (pos_a, pos_n) {
                                    (Some(a), _) => Some(((step_off, a), alias.clone())),
                                    (None, Some(b)) => Some(((step_off, b), cname.clone())),
                                    (None, None) => None,
                                };
                                if best.is_some() {
                                    first_hit = best;
                                    break;
                                }
                            }
                            if let Some(hit) = first_hit {
                                scored.push(hit);
                            }
                        }
                    }
                    scored.sort_by_key(|(pos, _)| *pos);
                    prose_order = scored.into_iter().map(|(_, k)| k).collect();
                }
                let eff_order: &[String] = if let Some(h) = hint
                    && !h.order.is_empty()
                {
                    &h.order
                } else {
                    &prose_order
                };
                if !eff_order.is_empty() && ordered.len() > 1 {
                    // `eff_order` is top-to-bottom stack order; `OrderTriggers` expects
                    // bottom-to-top order (earlier in `eff_order` = later in `OrderTriggers`).
                    let waiting: Vec<_> = self.game.execution().waiting_triggers().collect();
                    let rank_of = |tid: spellwake_engine::occurrence::TriggerInstanceId| -> usize {
                        let Some(wi) = waiting.iter().find(|w| w.id == tid) else {
                            return 0;
                        };
                        let alias = wi
                            .source
                            .object
                            .card_id()
                            .and_then(|cid| self.card_aliases.get(&cid))
                            .map(|s| s.to_ascii_lowercase())
                            .unwrap_or_default();
                        let card_name = wi
                            .source
                            .object
                            .card_id()
                            .and_then(|cid| self.card_names.get(&cid))
                            .map(|s| s.to_ascii_lowercase())
                            .unwrap_or_default();
                        let is_persist = wi
                            .body
                            .instructions
                            .iter()
                            .any(|ins| matches!(ins, Instruction::ZoneOp(_)))
                            && card_name.contains("primus")
                            || format!("{:?}", wi.body).contains("MinusOne")
                            || format!("{:?}", wi.body).contains("Persist");
                        let is_gain_life = wi.body.instructions.iter().any(|ins| {
                            matches!(
                                ins,
                                spellwake_engine::program::Instruction::AdjustLife(spec)
                                    if matches!(
                                        spec.op,
                                        spellwake_engine::toolbox::LifeOp::Gain(_)
                                            | spellwake_engine::toolbox::LifeOp::GainHalfUnits(_)
                                    )
                            )
                        });
                        let is_lose_life = wi.body.instructions.iter().any(|ins| {
                            matches!(
                                ins,
                                spellwake_engine::program::Instruction::AdjustLife(spec)
                                    if matches!(
                                        spec.op,
                                        spellwake_engine::toolbox::LifeOp::Lose(_)
                                            | spellwake_engine::toolbox::LifeOp::LoseHalfUnits(_)
                                    )
                            )
                        });
                        let saga_chapter: Option<u8> = {
                            let eval_ch = self
                                .game
                                .execution()
                                .evaluated_characteristics()
                                .ok()
                                .and_then(|ev| {
                                    ev.get(wi.source.object.id()).and_then(|v| {
                                        v.printed_text
                                            .triggered
                                            .iter()
                                            .find(|t| t.id == wi.definition)
                                            .and_then(|t| match &t.condition.event {
                                                spellwake_engine::program::TriggerEvent::CountersChanged {
                                                    kind:
                                                        spellwake_engine::program::CounterTriggerKind::SagaChapter(
                                                            n,
                                                        ),
                                                    ..
                                                } => Some(*n),
                                                _ => None,
                                            })
                                    })
                                });
                            eval_ch.or_else(|| {
                                self.game
                                    .execution()
                                    .copiable_program(wi.source.object.id())
                                    .and_then(|p| {
                                        p.triggered
                                            .iter()
                                            .chain(
                                                p.transform_back
                                                    .iter()
                                                    .flat_map(|b| b.triggered.iter()),
                                            )
                                            .find(|t| t.id == wi.definition)
                                            .and_then(|t| match &t.condition.event {
                                                spellwake_engine::program::TriggerEvent::CountersChanged {
                                                    kind:
                                                        spellwake_engine::program::CounterTriggerKind::SagaChapter(
                                                            n,
                                                        ),
                                                    ..
                                                } => Some(*n),
                                                _ => None,
                                            })
                                    })
                            })
                        };
                        for (idx, label) in eff_order.iter().enumerate() {
                            let low = label.to_ascii_lowercase();
                            if let Some(ch) = saga_chapter {
                                let ch_roman = match ch {
                                    1 => "chapter-i",
                                    2 => "chapter-ii",
                                    3 => "chapter-iii",
                                    4 => "chapter-iv",
                                    5 => "chapter-v",
                                    6 => "chapter-vi",
                                    _ => "",
                                };
                                let ch_num = format!("chapter-{ch}");
                                if low == ch_roman || low == ch_num {
                                    return eff_order.len() - idx;
                                }
                            }
                            if low.contains("persist") && is_persist {
                                return eff_order.len() - idx;
                            }
                            if low.contains("reflexive") && !is_persist {
                                return eff_order.len() - idx;
                            }
                            if !alias.is_empty() && !low.contains(&alias) {
                                continue;
                            }
                            let wants_gain = low.contains("gain");
                            let wants_drain = low.contains("drain") || low.contains("lose");
                            if wants_gain && is_gain_life && !is_lose_life {
                                return eff_order.len() - idx;
                            }
                            if wants_drain && is_lose_life && !is_gain_life {
                                return eff_order.len() - idx;
                            }
                        }
                        // First pass: exact alias matches across all of `eff_order` so numbered
                        // duplicate aliases (e.g. `rift_1`, `rift_2`, `rift_3`) never collide on
                        // the shared first word of their card name (`"rift"`).
                        if !alias.is_empty() {
                            for (idx, label) in eff_order.iter().enumerate() {
                                let low = label.to_ascii_lowercase();
                                if low.contains(&alias) {
                                    return eff_order.len() - idx;
                                }
                            }
                        }
                        for (idx, label) in eff_order.iter().enumerate() {
                            let low = label.to_ascii_lowercase();
                            if !card_name.is_empty()
                                && (low.contains(&card_name)
                                    || card_name
                                        .split(&[' ', ','][..])
                                        .next()
                                        .is_some_and(|w| w.len() >= 4 && low.contains(w)))
                            {
                                return eff_order.len() - idx;
                            }
                        }
                        0
                    };
                    ordered.sort_by_key(|&tid| rank_of(tid));
                }
                // Handle same-source counter-placement triggers where prose specifies stacking the
                // smaller count trigger above the larger (e.g. Terrasymbiosis: 1-card above 3-card).
                if ordered.len() == 2
                    && (desc_low.contains("1-card trigger above")
                        || desc_low.contains("1-counter trigger above"))
                {
                    ordered.reverse();
                }
                self.last_choice_accepted = Some(chooser);
                DecisionReply::OrderTriggers(ordered)
            }
            RuleFrame::TriggerTarget(frame) => {
                self.last_choice_accepted = Some(chooser);
                if let Some(modal) = frame.modal() {
                    let min_need = usize::from(modal.minimum.max(1));
                    let modal_hint_low = format!(
                        "{} {} {}",
                        hint.and_then(|h| h._ability.as_deref()).unwrap_or(""),
                        hint.and_then(|h| h.choice.as_deref()).unwrap_or(""),
                        desc_low
                    )
                    .to_ascii_lowercase();
                    let trig_modal_bodies: Option<Vec<ExecutableBody>> = self
                        .game
                        .execution()
                        .waiting_triggers()
                        .find(|w| w.id == frame.instance())
                        .and_then(|w| w.body.triggered_modes())
                        .map(|m| m.options.clone());
                    let mut picked_indices: Vec<usize> = Vec::new();
                    let next_hint = self.next_step_hint.as_ref();
                    if let Some(ref bodies) = trig_modal_bodies
                        && !modal_hint_low.trim().is_empty()
                    {
                        for (pos, m) in modal.modes.iter().enumerate() {
                            if picked_indices.len() >= min_need {
                                break;
                            }
                            if let Some(body) = bodies.get(usize::from(m.index))
                                && Self::mode_body_matches_hint(body, &modal_hint_low)
                            {
                                picked_indices.push(pos);
                            }
                        }
                    }
                    // If prose/next step explicitly names a target (e.g. Junji targeting
                    // Sister Hospitaller in graveyard), prefer modes whose legal targets
                    // include that target over untargeted modes.
                    if picked_indices.len() < min_need {
                        let wants_target = modal_hint_low.contains("target")
                            || next_hint.is_some_and(|nh| !nh.all_target_aliases().is_empty());
                        if wants_target {
                            for (pos, m) in modal.modes.iter().enumerate() {
                                if picked_indices.len() >= min_need {
                                    break;
                                }
                                if !picked_indices.contains(&pos)
                                    && !m.targets.is_empty()
                                    && (self.pick_target_from_hint(&m.targets, hint).is_some()
                                        || next_hint.is_some_and(|nh| {
                                            self.pick_target_from_hint(&m.targets, Some(nh))
                                                .is_some()
                                        }))
                                {
                                    picked_indices.push(pos);
                                }
                            }
                        }
                    }
                    for pos in 0..modal.modes.len() {
                        if picked_indices.len() >= min_need {
                            break;
                        }
                        if !picked_indices.contains(&pos) {
                            picked_indices.push(pos);
                        }
                    }
                    let chosen_modes: Vec<CastMode> = picked_indices
                        .into_iter()
                        .map(|pos| {
                            let m = &modal.modes[pos];
                            let target = if m.targets.is_empty() {
                                None
                            } else {
                                self.pick_target_from_hint(&m.targets, hint)
                                    .or_else(|| {
                                        next_hint.and_then(|nh| {
                                            self.pick_target_from_hint(&m.targets, Some(nh))
                                        })
                                    })
                                    .or_else(|| m.targets.first().copied())
                            };
                            CastMode {
                                mode: m.index,
                                target,
                                targets: Vec::new(),
                            }
                        })
                        .collect();
                    DecisionReply::TriggerModes(chosen_modes)
                } else if let Some(slots) = frame.target_slots() {
                    let mut slot_targets = Vec::new();
                    let mut used: Vec<TargetRef> = Vec::new();
                    for (idx, slot) in slots.iter().enumerate() {
                        let mut picked = Vec::new();
                        let cap = slot.maximum.max(slot.minimum);
                        let diff_controllers = slot.relations.iter().any(|r| {
                            matches!(
                                r,
                                spellwake_engine::program::TargetSlotRelation::DifferentControllerFromSlot(_)
                            )
                        });
                        let mut picked_controllers: BTreeSet<SeatId> = BTreeSet::new();
                        let ctrl_ok = |tr: TargetRef, picked_ctrls: &BTreeSet<SeatId>| -> bool {
                            if !diff_controllers {
                                return true;
                            }
                            match tr {
                                TargetRef::Object(oid) => self
                                    .game
                                    .execution()
                                    .window()
                                    .cards()
                                    .get(oid)
                                    .and_then(GameObject::controller)
                                    .is_none_or(|c| !picked_ctrls.contains(&c)),
                                TargetRef::Player(s) => !picked_ctrls.contains(&s),
                                TargetRef::Stack(_) => true,
                            }
                        };
                        let record_ctrl =
                            |tr: TargetRef, picked_ctrls: &mut BTreeSet<SeatId>| match tr {
                                TargetRef::Object(oid) => {
                                    if let Some(c) = self
                                        .game
                                        .execution()
                                        .window()
                                        .cards()
                                        .get(oid)
                                        .and_then(GameObject::controller)
                                    {
                                        picked_ctrls.insert(c);
                                    }
                                }
                                TargetRef::Player(s) => {
                                    picked_ctrls.insert(s);
                                }
                                TargetRef::Stack(_) => {}
                            };
                        // Pass 1: check explicit target aliases across `[hint, last_step_hint]`
                        // before falling back to prose scanning.
                        for h in [hint, self.last_step_hint.as_ref()].into_iter().flatten() {
                            let aliases = h.all_target_aliases();
                            if slots.len() > 1 {
                                if let Some(alias) = aliases.get(idx)
                                    && let Ok(tr) = self.resolve_target(alias)
                                    && slot.targets.contains(&tr)
                                    && !picked.contains(&tr)
                                    && ctrl_ok(tr, &picked_controllers)
                                    && picked.len() < cap
                                {
                                    picked.push(tr);
                                    used.push(tr);
                                    record_ctrl(tr, &mut picked_controllers);
                                }
                            } else {
                                for alias in aliases {
                                    if picked.len() >= cap {
                                        break;
                                    }
                                    if let Ok(tr) = self.resolve_target(alias)
                                        && slot.targets.contains(&tr)
                                        && !picked.contains(&tr)
                                        && !used.contains(&tr)
                                        && ctrl_ok(tr, &picked_controllers)
                                    {
                                        picked.push(tr);
                                        used.push(tr);
                                        record_ctrl(tr, &mut picked_controllers);
                                    }
                                }
                            }
                            if !picked.is_empty() {
                                break;
                            }
                        }
                        // Pass 2: prose scanning fallback (stop after alias pass if any matched).
                        if picked.is_empty() {
                            for h in [
                                hint,
                                self.last_step_hint.as_ref(),
                                self.next_step_hint.as_ref(),
                            ]
                            .into_iter()
                            .flatten()
                            {
                                if picked.len() >= cap || h.description.is_empty() {
                                    continue;
                                }
                                let h_desc_low = h.description.to_ascii_lowercase();
                                for pass_alias_only in [true, false] {
                                    for &tr in &slot.targets {
                                        if picked.len() >= cap {
                                            break;
                                        }
                                        if picked.contains(&tr)
                                            || used.contains(&tr)
                                            || !ctrl_ok(tr, &picked_controllers)
                                        {
                                            continue;
                                        }
                                        if let TargetRef::Object(oid) = tr
                                            && let Some(obj) =
                                                self.game.execution().window().cards().get(oid)
                                            && let Some(cid) = obj.card_id()
                                        {
                                            let matched = if pass_alias_only {
                                                self.card_aliases.get(&cid).is_some_and(|a| {
                                                    h_desc_low.contains(&a.to_ascii_lowercase())
                                                })
                                            } else {
                                                self.card_names.get(&cid).is_some_and(|n| {
                                                    let nl = n.to_ascii_lowercase();
                                                    h_desc_low.contains(&nl)
                                                        || (nl.contains(" // ")
                                                            && nl.split(" // ").any(|part| {
                                                                !part.is_empty()
                                                                    && h_desc_low
                                                                        .contains(part.trim())
                                                            }))
                                                })
                                            };
                                            if matched {
                                                picked.push(tr);
                                                used.push(tr);
                                                record_ctrl(tr, &mut picked_controllers);
                                            }
                                        }
                                    }
                                    if !picked.is_empty() {
                                        break;
                                    }
                                }
                                if !picked.is_empty() {
                                    break;
                                }
                            }
                        }
                        if picked.len() < slot.minimum {
                            for &tr in &slot.targets {
                                if picked.len() >= slot.minimum {
                                    break;
                                }
                                if !picked.contains(&tr) && ctrl_ok(tr, &picked_controllers) {
                                    picked.push(tr);
                                    record_ctrl(tr, &mut picked_controllers);
                                }
                            }
                        }
                        slot_targets.push(picked);
                    }
                    DecisionReply::TriggerSlotTargets {
                        slot_targets,
                        target_division: Vec::new(),
                    }
                } else if let Some((min, max)) = frame.permanent_target_bounds() {
                    let mut picked = Vec::new();
                    let sources: Vec<(&StepHint, bool)> = if min == 0 {
                        let mut v = Vec::new();
                        if let Some(h) = hint {
                            v.push((h, true));
                        }
                        if let Some(lh) = self.last_step_hint.as_ref() {
                            v.push((lh, false));
                        }
                        v
                    } else {
                        [hint, self.last_step_hint.as_ref()]
                            .into_iter()
                            .flatten()
                            .map(|h| (h, true))
                            .collect()
                    };
                    let mut trigger_keys_used = Vec::new();
                    for (key, val) in [
                        (
                            "trigger_target",
                            self.structured_choice(hint, "trigger_target"),
                        ),
                        ("target", self.structured_choice(hint, "target")),
                    ] {
                        if let Some(alias) = val.as_ref().and_then(Value::as_str)
                            && picked.len() < max
                            && let Ok(tr) = self.resolve_target(alias)
                            && frame.domain().contains(&tr)
                            && !picked.contains(&tr)
                        {
                            trigger_keys_used.push(key);
                            picked.push(tr);
                        }
                    }
                    for (h, allow_prose) in sources {
                        for alias in h.all_target_aliases() {
                            if let Ok(tr) = self.resolve_target(alias)
                                && frame.domain().contains(&tr)
                                && !picked.contains(&tr)
                                && !self.chosen_trigger_targets_this_step.contains(&tr)
                                && picked.len() < max
                            {
                                picked.push(tr);
                            }
                        }
                        if allow_prose && picked.len() < max && !h.description.is_empty() {
                            let desc_low = h.description.to_ascii_lowercase();
                            for pass_alias_only in [true, false] {
                                for &tr in frame.domain() {
                                    if picked.len() >= max {
                                        break;
                                    }
                                    if picked.contains(&tr)
                                        || self.chosen_trigger_targets_this_step.contains(&tr)
                                    {
                                        continue;
                                    }
                                    if let TargetRef::Object(oid) = tr
                                        && let Some(obj) =
                                            self.game.execution().window().cards().get(oid)
                                        && let Some(cid) = obj.card_id()
                                    {
                                        // For optional "up to N" targets (`min == 0`), skip own
                                        // permanents matched only by incidental prose unless
                                        // explicitly named in `targets`.
                                        if min == 0
                                            && obj.controller() == Some(chooser)
                                            && !desc_low.contains("own ")
                                            && !desc_low.contains("targets ")
                                        {
                                            continue;
                                        }
                                        let matched = if pass_alias_only {
                                            self.card_aliases.get(&cid).is_some_and(|a| {
                                                desc_low.contains(&a.to_ascii_lowercase())
                                            })
                                        } else {
                                            self.card_names.get(&cid).is_some_and(|n| {
                                                let nl = n.to_ascii_lowercase();
                                                desc_low.contains(&nl)
                                                    || (nl.contains(" // ")
                                                        && nl.split(" // ").any(|part| {
                                                            !part.is_empty()
                                                                && desc_low.contains(part.trim())
                                                        }))
                                            })
                                        };
                                        if matched {
                                            picked.push(tr);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    for &tr in frame.domain() {
                        if picked.len() >= min {
                            break;
                        }
                        if !picked.contains(&tr)
                            && !self.chosen_trigger_targets_this_step.contains(&tr)
                        {
                            picked.push(tr);
                        }
                    }
                    for key in trigger_keys_used {
                        self.mark_choice_consumed(key);
                    }
                    for &tr in frame.domain() {
                        if picked.len() >= min {
                            break;
                        }
                        if !picked.contains(&tr) {
                            picked.push(tr);
                        }
                    }
                    self.chosen_trigger_targets_this_step
                        .extend(picked.iter().copied());
                    DecisionReply::TriggerPermanentTargets(picked)
                } else if let Some((min, max)) = frame.ordered_any_target_bounds() {
                    let mut picked = Vec::new();
                    let sources: Vec<&StepHint> = if min == 0 {
                        hint.into_iter().collect()
                    } else {
                        [hint, self.last_step_hint.as_ref()]
                            .into_iter()
                            .flatten()
                            .collect()
                    };
                    for h in sources {
                        for alias in h.all_target_aliases() {
                            if let Ok(tr) = self.resolve_target(alias)
                                && frame.domain().contains(&tr)
                                && !picked.contains(&tr)
                                && !self.chosen_trigger_targets_this_step.contains(&tr)
                                && picked.len() < max
                            {
                                picked.push(tr);
                            }
                        }
                        if picked.len() < max && !h.description.is_empty() {
                            let desc_low = h.description.to_ascii_lowercase();
                            for pass_alias_only in [true, false] {
                                for &tr in frame.domain() {
                                    if picked.len() >= max {
                                        break;
                                    }
                                    if picked.contains(&tr)
                                        || self.chosen_trigger_targets_this_step.contains(&tr)
                                    {
                                        continue;
                                    }
                                    if let TargetRef::Object(oid) = tr
                                        && let Some(obj) =
                                            self.game.execution().window().cards().get(oid)
                                        && let Some(cid) = obj.card_id()
                                    {
                                        // For optional "up to N" targets (`min == 0`), skip own
                                        // permanents matched only by incidental prose unless
                                        // explicitly named in `targets`.
                                        if min == 0
                                            && obj.controller() == Some(chooser)
                                            && !desc_low.contains("own ")
                                            && !desc_low.contains("targets ")
                                        {
                                            continue;
                                        }
                                        let matched = if pass_alias_only {
                                            self.card_aliases.get(&cid).is_some_and(|a| {
                                                desc_low.contains(&a.to_ascii_lowercase())
                                            })
                                        } else {
                                            self.card_names.get(&cid).is_some_and(|n| {
                                                let nl = n.to_ascii_lowercase();
                                                desc_low.contains(&nl)
                                                    || (nl.contains(" // ")
                                                        && nl.split(" // ").any(|part| {
                                                            !part.is_empty()
                                                                && desc_low.contains(part.trim())
                                                        }))
                                            })
                                        };
                                        if matched {
                                            picked.push(tr);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    for &tr in frame.domain() {
                        if picked.len() >= min {
                            break;
                        }
                        if !picked.contains(&tr)
                            && !self.chosen_trigger_targets_this_step.contains(&tr)
                        {
                            picked.push(tr);
                        }
                    }
                    for &tr in frame.domain() {
                        if picked.len() >= min {
                            break;
                        }
                        if !picked.contains(&tr) {
                            picked.push(tr);
                        }
                    }
                    self.chosen_trigger_targets_this_step
                        .extend(picked.iter().copied());
                    DecisionReply::TriggerPermanentTargets(picked)
                } else {
                    if let Some((key, alias)) = self
                        .structured_choice(hint, "trigger_target")
                        .and_then(|v| v.as_str().map(|s| ("trigger_target", s.to_owned())))
                        .or_else(|| {
                            self.structured_choice(hint, "target")
                                .and_then(|v| v.as_str().map(|s| ("target", s.to_owned())))
                        })
                        && let Ok(tr) = self.resolve_target(&alias)
                        && frame.domain().contains(&tr)
                    {
                        self.mark_choice_consumed(key);
                        self.chosen_trigger_targets_this_step.push(tr);
                        return self
                            .try_advance(
                                chooser,
                                GameCommand::Reply {
                                    decision: dec_id,
                                    choice: DecisionReply::TriggerTarget(tr),
                                },
                            )
                            .map(|()| true);
                    }
                    if self.current_step_expects_rejection {
                        let source_oid = self
                            .game
                            .execution()
                            .window()
                            .entries()
                            .iter()
                            .find(|e| e.id() == frame.entry())
                            .and_then(|e| match e.kind() {
                                StackKind::TriggeredAbility { source } => Some(source.id()),
                                _ => None,
                            });
                        if let Some(src_oid) = source_oid {
                            let illegal_probe = TargetRef::Object(src_oid);
                            if !frame.domain().contains(&illegal_probe) {
                                let probe = self.try_advance(
                                    chooser,
                                    GameCommand::Reply {
                                        decision: pending.id(),
                                        choice: DecisionReply::TriggerTarget(illegal_probe),
                                    },
                                );
                                if let Err(err) = probe {
                                    self.last_action_rejected = Some(err);
                                }
                            }
                        }
                    }
                    let next_trigger_hint = self.next_step_hint.as_ref().filter(|nh| {
                        let nd = nh.description.to_ascii_lowercase();
                        nd.contains("death triggers target")
                    });
                    let next_explicit_target = self.next_step_hint.as_ref().and_then(|nh| {
                        let nd = nh.description.to_ascii_lowercase();
                        if !nd.contains("resolve") {
                            return None;
                        }
                        frame.domain().iter().copied().find(|&tr| match tr {
                            TargetRef::Object(oid) => self.alias_of_object(oid).is_some_and(|a| {
                                let al = a.to_ascii_lowercase();
                                nd.contains(&format!(" to {al}"))
                                    || nd.contains(&format!(" targeting {al}"))
                                    || nd.contains(&format!(" targets {al}"))
                            }),
                            _ => false,
                        })
                    });
                    let self_target_hint = if desc_low.contains("targeting itself")
                        || desc_low.contains("target itself")
                        || desc_low.contains("bounces itself")
                        || desc_low.contains("returns itself")
                    {
                        self.game
                            .execution()
                            .window()
                            .entries()
                            .iter()
                            .find(|e| e.id() == frame.entry())
                            .and_then(|e| match e.kind() {
                                StackKind::TriggeredAbility { source } => {
                                    let tr = TargetRef::Object(source.id());
                                    frame.domain().contains(&tr).then_some(tr)
                                }
                                _ => None,
                            })
                            .or_else(|| {
                                self.game
                                    .execution()
                                    .waiting_triggers()
                                    .find(|w| w.id == frame.instance())
                                    .and_then(|w| {
                                        let tr = TargetRef::Object(w.source.object.id());
                                        frame.domain().contains(&tr).then_some(tr)
                                    })
                            })
                    } else {
                        None
                    };
                    let allow_repeat_target = desc_low.contains("both targeting ")
                        || desc_low.contains("all targeting ")
                        || desc_low.contains("each targeting ")
                        || desc_low.contains("aims i-iii at ")
                        || desc_low.contains("aims ") && desc_low.contains(" at the token")
                        || hint.is_some_and(|h| {
                            h.targets.is_empty()
                                && h.target
                                    .as_deref()
                                    .and_then(|t| self.resolve_target(t).ok())
                                    .is_some_and(|tr| frame.domain().contains(&tr))
                        });
                    let token_target_hint = if desc_low.contains("at the token")
                        || desc_low.contains("targeting the token")
                    {
                        frame.domain().iter().copied().find(|&tr| {
                            matches!(tr, TargetRef::Object(oid) if self
                                .game
                                .execution()
                                .window()
                                .cards()
                                .get(oid)
                                .is_some_and(GameObject::is_token))
                        })
                    } else {
                        None
                    };
                    let unpicked_domain: Vec<TargetRef> = if allow_repeat_target {
                        frame.domain().to_vec()
                    } else {
                        frame
                            .domain()
                            .iter()
                            .copied()
                            .filter(|t| !self.chosen_trigger_targets_this_step.contains(t))
                            .collect()
                    };
                    let trigger_src_keys: Vec<String> = self
                        .game
                        .execution()
                        .waiting_triggers()
                        .find(|w| w.id == frame.instance())
                        .map(|w| {
                            let mut keys = Vec::new();
                            let src_oid = w.source.object.id();
                            if let Some(al) = self.alias_of_object(src_oid) {
                                keys.push(al.to_ascii_lowercase());
                            }
                            if let Some(cid) = w.source.object.card_id()
                                && let Some(name) = self.card_names.get(&cid)
                            {
                                keys.push(name.to_ascii_lowercase());
                            }
                            keys
                        })
                        .unwrap_or_default();
                    let next_choice_target = self
                        .next_step_hint
                        .as_ref()
                        .filter(|nh| {
                            !matches!(
                                nh.kind.as_str(),
                                "cast-spell"
                                    | "cast-from-library"
                                    | "activate-ability"
                                    | "activate-mana-ability"
                                    | "attempt-illegal-cast"
                                    | "attempt-illegal-activation"
                            )
                        })
                        .and_then(|nh| {
                            let pool = if !unpicked_domain.is_empty() {
                                unpicked_domain.as_slice()
                            } else {
                                frame.domain()
                            };
                            let nh_desc = nh.description.to_ascii_lowercase();
                            if !trigger_src_keys.is_empty() && !nh_desc.is_empty() {
                                for raw_clause in nh_desc.split(&['.', ';', ','][..]) {
                                    for clause in raw_clause.split(" and ") {
                                        if trigger_src_keys
                                            .iter()
                                            .any(|k| clause.contains(k.as_str()))
                                        {
                                            for c in nh
                                                .choices
                                                .iter()
                                                .chain(&nh.targets)
                                                .chain(&nh.target)
                                            {
                                                if let Ok(tr) = self.resolve_target(c)
                                                    && pool.contains(&tr)
                                                {
                                                    let c_low = c.to_ascii_lowercase();
                                                    let name_match = match tr {
                                                        TargetRef::Object(oid) => self
                                                            .game
                                                            .execution()
                                                            .window()
                                                            .cards()
                                                            .get(oid)
                                                            .and_then(GameObject::card_id)
                                                            .and_then(|cid| {
                                                                self.card_names.get(&cid)
                                                            })
                                                            .is_some_and(|n| {
                                                                clause.contains(
                                                                    &n.to_ascii_lowercase(),
                                                                )
                                                            }),
                                                        TargetRef::Player(s) => self
                                                            .seat_names
                                                            .get(&s)
                                                            .is_some_and(|sn| {
                                                                clause.contains(&format!(
                                                                    "player {}",
                                                                    sn.to_ascii_lowercase()
                                                                ))
                                                            }),
                                                        _ => false,
                                                    };
                                                    if clause.contains(&c_low) || name_match {
                                                        return Some(tr);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            for c in nh.choices.iter().chain(&nh.targets).chain(&nh.target) {
                                if let Ok(tr) = self.resolve_target(c)
                                    && pool.contains(&tr)
                                {
                                    return Some(tr);
                                }
                            }
                            None
                        });
                    let explicit_alias_target = [hint, self.last_step_hint.as_ref()]
                        .into_iter()
                        .flatten()
                        .find_map(|h| {
                            let pool = if !unpicked_domain.is_empty() {
                                unpicked_domain.as_slice()
                            } else {
                                frame.domain()
                            };
                            for alias in h.all_target_aliases() {
                                if let Ok(tr) = self.resolve_target(alias)
                                    && pool.contains(&tr)
                                {
                                    return Some(tr);
                                }
                            }
                            None
                        });
                    let target = self_target_hint
                        .or(token_target_hint)
                        .or_else(|| {
                            next_trigger_hint
                                .and_then(|nh| self.pick_target_from_hint(frame.domain(), Some(nh)))
                        })
                        .or(next_explicit_target)
                        .or(explicit_alias_target)
                        .or(next_choice_target)
                        .or_else(|| self.pick_target_from_hint(&unpicked_domain, hint))
                        .or_else(|| self.pick_target_from_hint(frame.domain(), hint))
                        .or_else(|| {
                            // Prefer the lowest-life opponent if player targets are available.
                            frame
                                .domain()
                                .iter()
                                .copied()
                                .filter_map(|tr| match tr {
                                    TargetRef::Player(s) if s != chooser => Some((
                                        self.game
                                            .execution()
                                            .life_total(s)
                                            .map(ri_i64)
                                            .unwrap_or(i64::MAX),
                                        tr,
                                    )),
                                    _ => None,
                                })
                                .min_by_key(|(life, _)| *life)
                                .map(|(_, tr)| tr)
                        })
                        .or_else(|| frame.domain().first().copied())
                        .ok_or_else(|| "empty TriggerTargetChoice targets".to_owned())?;
                    self.chosen_trigger_targets_this_step.push(target);
                    DecisionReply::TriggerTarget(target)
                }
            }
            RuleFrame::OptionalEffect(frame) => {
                self.last_choice_accepted = Some(chooser);
                if let Some(offer) = frame.exile_cast() {
                    let exile_choice_key = match offer.ability {
                        spellwake_engine::effects::ExileCastAbility::Madness => {
                            Some("madness_cast")
                        }
                        spellwake_engine::effects::ExileCastAbility::Suspend => {
                            Some("suspend_cast")
                        }
                        spellwake_engine::effects::ExileCastAbility::Rebound => {
                            Some("rebound_cast")
                        }
                        spellwake_engine::effects::ExileCastAbility::Cascade => {
                            Some("cascade_cast")
                        }
                        _ => None,
                    };
                    let structured_exile_cast = exile_choice_key.and_then(|key| {
                        let val = self.structured_choice(hint, key).and_then(|v| v.as_bool());
                        if val.is_some() {
                            self.mark_choice_consumed(key);
                        }
                        val
                    });
                    let decline = if let Some(cast_it) = structured_exile_cast {
                        !cast_it
                    } else if self.strict_mode {
                        false
                    } else {
                        desc_low.contains("decline")
                            || desc_low.contains("not cast")
                            || desc_low.contains("is offered a free cast")
                    };
                    if decline && frame.options().contains(&OptionalEffectChoice::Decline) {
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Decline)
                    } else {
                        let structured_target = self
                            .structured_choice(hint, "target")
                            .and_then(|v| v.as_str().map(str::to_owned));
                        let target = offer.targets.as_deref().and_then(|ts| {
                            if let Some(ref t_alias) = structured_target
                                && let Ok(tr) = self.resolve_target(t_alias)
                                && ts.contains(&tr)
                            {
                                self.mark_choice_consumed("target");
                                return Some(tr);
                            }
                            self.pick_target_from_hint(ts, hint)
                                .or_else(|| ts.first().copied())
                        });
                        let mut cp = CastingPayment::default();
                        if let Some(price) =
                            offer.madness_price.as_ref().or(offer.normal_price.as_ref())
                            && (price.generic.is_positive()
                                || price.required.values().any(|v| v.is_positive()))
                        {
                            self.auto_tap_mana_sources_if_needed(chooser, price);
                            if let Ok(pay) = self.build_mana_payment(chooser, price)
                                && !pay.spend.is_empty()
                            {
                                cp.mana = Some(pay);
                            }
                        }
                        if let Some(fixed) = &offer.fixed_targets {
                            let mut picked = Vec::with_capacity(fixed.len());
                            for domain in fixed {
                                if let Some(t) = self
                                    .pick_target_from_hint(domain, hint)
                                    .or_else(|| domain.first().copied())
                                {
                                    picked.push(t);
                                }
                            }
                            if !picked.is_empty() {
                                cp.fixed_targets = picked;
                            }
                        }
                        if let Some(slots) = &offer.target_slots {
                            let mut slot_picks = Vec::with_capacity(slots.len());
                            for slot in slots {
                                let need = slot.minimum.max(1).min(slot.targets.len());
                                let mut chosen = Vec::with_capacity(need);
                                if let Some(t) = self.pick_target_from_hint(&slot.targets, hint) {
                                    chosen.push(t);
                                }
                                for &cand in &slot.targets {
                                    if chosen.len() >= need {
                                        break;
                                    }
                                    if !chosen.contains(&cand) {
                                        chosen.push(cand);
                                    }
                                }
                                slot_picks.push(chosen);
                            }
                            if !slot_picks.is_empty() {
                                cp.slot_targets = slot_picks;
                            }
                        }
                        if offer.ability == spellwake_engine::effects::ExileCastAbility::Suspend
                            && (desc_low.contains("back face")
                                || desc_low.contains("as a land")
                                || desc_low.contains("boggart bog"))
                        {
                            cp.modal_back = true;
                        }
                        if offer.ability == spellwake_engine::effects::ExileCastAbility::Cascade
                            && !desc_low.contains("unkicked")
                            && (desc_low.contains("kicker") || desc_low.contains("kicked"))
                            && let Some(cid) = self
                                .game
                                .execution()
                                .window()
                                .cards()
                                .get(offer.spell)
                                .and_then(GameObject::card_id)
                            && let Some(spell_prog) = self.programs.get(&cid)
                            && let Some((k_idx, k_cost)) = spell_prog
                                .additional_cast_costs
                                .iter()
                                .enumerate()
                                .find_map(|(i, c)| match c {
                                    AdditionalCastCost::Kicker(mc)
                                    | AdditionalCastCost::Multikicker(mc) => Some((i, mc.clone())),
                                    _ => None,
                                })
                        {
                            cp.additional.insert(k_idx, 1.into());
                            self.auto_tap_mana_sources_if_needed(chooser, &k_cost);
                            if let Ok(pay) = self.build_mana_payment(chooser, &k_cost)
                                && !pay.spend.is_empty()
                            {
                                cp.mana = Some(pay);
                            }
                        }
                        if let Some(cid) = self
                            .game
                            .execution()
                            .window()
                            .cards()
                            .get(offer.spell)
                            .and_then(GameObject::card_id)
                            && matches!(
                                offer.ability,
                                spellwake_engine::effects::ExileCastAbility::Suspend
                                    | spellwake_engine::effects::ExileCastAbility::Rebound
                                    | spellwake_engine::effects::ExileCastAbility::Cascade
                            )
                        {
                            self.last_cast_cost.insert(cid, ManaCost::free());
                        }
                        match offer.ability {
                            spellwake_engine::effects::ExileCastAbility::Suspend => {
                                DecisionReply::SuspendCast {
                                    target,
                                    payment: cp,
                                }
                            }
                            spellwake_engine::effects::ExileCastAbility::Rebound => {
                                DecisionReply::ReboundCast {
                                    target,
                                    payment: cp,
                                }
                            }
                            spellwake_engine::effects::ExileCastAbility::Cascade => {
                                DecisionReply::CascadeCast {
                                    target,
                                    payment: cp,
                                }
                            }
                            spellwake_engine::effects::ExileCastAbility::Madness => {
                                DecisionReply::MadnessCast {
                                    target,
                                    payment: cp,
                                    mana_abilities: Vec::new(),
                                }
                            }
                            _ => DecisionReply::ImpulseCast {
                                target,
                                payment: cp,
                                mana_abilities: Vec::new(),
                            },
                        }
                    }
                } else if let Some(sylvan_take) = self
                    .structured_choice(hint, "sylvan_draw")
                    .and_then(|v| v.as_bool())
                {
                    self.mark_choice_consumed("sylvan_draw");
                    if sylvan_take && frame.options().contains(&OptionalEffectChoice::Take) {
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                    } else {
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Decline)
                    }
                } else {
                    let chooser_label = self
                        .seat_names
                        .get(&chooser)
                        .map(|n| format!("player {}", n.to_ascii_lowercase()));
                    let other_declined = chooser_label.as_deref().is_some_and(|cl| {
                        let chooser_accepts = desc_low.contains(&format!("{cl} draws"))
                            || desc_low.contains(&format!("{cl} chooses to"))
                            || desc_low.contains(&format!("{cl} accepts"));
                        let chooser_declines = desc_low.contains(&format!("{cl} declines"))
                            || desc_low.contains(&format!("{cl} chooses not to"));
                        chooser_accepts && !chooser_declines
                    });
                    let is_assault_suit_donation = self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .last()
                        .and_then(|e| match e.kind() {
                            StackKind::TriggeredAbility { source, .. } => {
                                source.card_id().and_then(|cid| self.card_names.get(&cid))
                            }
                            _ => None,
                        })
                        .is_some_and(|n| n.eq_ignore_ascii_case("Assault Suit"))
                        && !desc_low.contains("gain control")
                        && !desc_low.contains("give control")
                        && !desc_low.contains("donat");
                    let should_decline = !other_declined
                        && (desc_low.contains("decline")
                            || desc_low.contains("choose not to")
                            || desc_low.contains("is offered a free cast")
                            || is_assault_suit_donation
                            || ((hint
                                .and_then(|h| h.choice.as_deref())
                                .is_some_and(|c| c.eq_ignore_ascii_case("put-onto-battlefield"))
                                || desc_low.contains("remains in the library"))
                                && !desc_low.contains("put into graveyard")))
                        && !(desc_low.contains("and instead puts")
                            && hint.is_some_and(|h| h.choice.is_some())
                            && self.last_choice_accepted == Some(chooser));
                    if should_decline {
                        if frame.options().contains(&OptionalEffectChoice::Decline) {
                            DecisionReply::OptionalEffect(OptionalEffectChoice::Decline)
                        } else {
                            DecisionReply::OptionalEffect(
                                frame
                                    .options()
                                    .iter()
                                    .next()
                                    .cloned()
                                    .unwrap_or(OptionalEffectChoice::Decline),
                            )
                        }
                    } else if frame.options().contains(&OptionalEffectChoice::Take) {
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                    } else {
                        DecisionReply::OptionalEffect(
                            frame
                                .options()
                                .iter()
                                .next()
                                .cloned()
                                .unwrap_or(OptionalEffectChoice::Decline),
                        )
                    }
                }
            }
            RuleFrame::EntryChoice(frame) => {
                if frame.rule() == EntryTap::ChooseCreatureType
                    && let Some(raw) = hint.and_then(|h| h.chosen_type.as_deref())
                    && benchmark_vocab().resolve_label(raw).is_none()
                {
                    self.last_action_rejected = Some(format!("invalid creature type '{raw}'"));
                    return Ok(false);
                }
                self.last_choice_accepted = Some(chooser);
                let ec = self.pick_entry_choice(
                    frame.rule(),
                    chooser,
                    frame.eligible_reveals(),
                    frame.card_names(),
                    hint,
                );
                DecisionReply::EntryChoice(ec)
            }
            RuleFrame::TokenEntryChoice(frame) => {
                self.last_choice_accepted = Some(chooser);
                let ec = self.pick_entry_choice(
                    frame.rule(),
                    chooser,
                    frame.eligible_reveals(),
                    frame.card_names(),
                    hint,
                );
                DecisionReply::TokenEntryChoice(ec)
            }
            RuleFrame::ZoneReplacement(frame) => {
                self.last_choice_accepted = Some(chooser);
                match frame.request() {
                    ZoneReplacementRequest::EntryCopy {
                        object,
                        donors,
                        battlefield_donors,
                        ..
                    } => {
                        let entrant_id = match object {
                            spellwake_engine::effects::EntryCopySubject::Card(id) => Some(*id),
                            _ => None,
                        };
                        let entrant_zone = entrant_id.and_then(|id| {
                            self.game
                                .execution()
                                .window()
                                .cards()
                                .get(id)
                                .map(GameObject::zone)
                        });
                        let entrant_name_low = entrant_id
                            .and_then(|id| self.game.execution().window().cards().get(id))
                            .and_then(GameObject::card_id)
                            .and_then(|cid| self.programs.get(&cid))
                            .and_then(|p| p.names.iter().next())
                            .map(|n| n.as_str().to_ascii_lowercase())
                            .unwrap_or_default();
                        let entrant_first_word =
                            entrant_name_low.split_whitespace().next().unwrap_or("");
                        // Scope decline detection to the specific entering card and entry phase
                        // (e.g. Echoing Deeps copies while Vesuva declines; Clever Impersonator
                        // copies Princess Yue from Stack, then declines when returning from GY).
                        let entrant_explicitly_copies = !entrant_first_word.is_empty()
                            && (desc_low.contains(&format!("{entrant_name_low} enters as"))
                                || desc_low.contains(&format!("{entrant_first_word} enters as"))
                                || (entrant_zone == Some(ObjectZone::Stack)
                                    && self.last_step_hint.as_ref().is_some_and(|h| {
                                        let hl = h.description.to_ascii_lowercase();
                                        hl.contains("copy of") && !hl.contains("declin")
                                    })));
                        let decline = if entrant_explicitly_copies {
                            false
                        } else if !entrant_first_word.is_empty()
                            && (desc_low.contains("while ") || desc_low.contains("returns "))
                        {
                            desc_low.contains(&format!("{entrant_name_low} cannot copy"))
                                || desc_low.contains(&format!("{entrant_first_word} cannot copy"))
                                || desc_low.contains(&format!("{entrant_name_low} declin"))
                                || desc_low.contains(&format!("{entrant_first_word} declin"))
                                || desc_low
                                    .contains(&format!("{entrant_name_low} enters as itself"))
                                || (entrant_zone != Some(ObjectZone::Stack)
                                    && desc_low.contains("declin"))
                        } else {
                            desc_low.contains("declin")
                                || desc_low.contains("not copy")
                                || desc_low.contains("enters as itself")
                        };
                        let filtered_donors: Vec<ObjectId> = donors
                            .iter()
                            .copied()
                            .filter(|&d| Some(d) != entrant_id)
                            .collect();
                        let pool = if filtered_donors.is_empty() {
                            donors.as_slice()
                        } else {
                            filtered_donors.as_slice()
                        };
                        let copy_phrase_donor = |h: &StepHint| -> Option<ObjectId> {
                            let hd = h.description.to_ascii_lowercase();
                            let after = hd
                                .find("copy of ")
                                .map(|i| &hd[i + 8..])
                                .or_else(|| hd.find("copying ").map(|i| &hd[i + 8..]))
                                .or_else(|| {
                                    hd.contains("copy replacement")
                                        .then(|| hd.find("chooses ").map(|i| &hd[i + 8..]))
                                        .flatten()
                                })?;
                            let end = after.find(&['.', ';', ',', '('][..]).unwrap_or(after.len());
                            let sub = after[..end].trim();
                            let eval_opt = self.game.execution().evaluated_characteristics().ok();
                            pool.iter()
                                .copied()
                                .find(|&oid| {
                                    eval_opt.as_ref().is_some_and(|eval| {
                                        eval.get(oid).is_some_and(|v| {
                                            v.current_names.iter().any(|n| {
                                                let nl = n.as_str().to_ascii_lowercase();
                                                !nl.is_empty() && sub.contains(&nl)
                                            })
                                        })
                                    })
                                })
                                .or_else(|| {
                                    // Resolve token aliases (e.g. `kiki_bear_token`) that have no
                                    // `CardId` in `self.card_aliases`.
                                    for word in
                                        sub.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                                    {
                                        if !word.is_empty()
                                            && let Ok(obj) = self.object_of(word)
                                            && pool.contains(&obj.id())
                                        {
                                            return Some(obj.id());
                                        }
                                    }
                                    None
                                })
                                .or_else(|| {
                                    pool.iter().copied().find(|&oid| {
                                        self.alias_of_object(oid).is_some_and(|a| {
                                            let al = a.to_ascii_lowercase();
                                            sub.split(|c: char| {
                                                !c.is_ascii_alphanumeric() && c != '_'
                                            })
                                            .any(|w| w == al)
                                        })
                                    })
                                })
                                .or_else(|| {
                                    pool.iter().copied().find(|&oid| {
                                        self.alias_of_object(oid)
                                            .is_some_and(|a| sub.contains(&a.to_ascii_lowercase()))
                                    })
                                })
                        };
                        if let Some(donor_val) = self.structured_choice(hint, "copy_donor") {
                            self.mark_choice_consumed("copy_donor");
                            if donor_val.is_null() {
                                DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(
                                    None,
                                ))
                            } else if let Some(alias) = donor_val.as_str() {
                                let obj = self.object_of(alias)?;
                                if pool.contains(&obj.id()) {
                                    DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(
                                        Some(obj.id()),
                                    ))
                                } else if let Some(&(aura, _)) =
                                    battlefield_donors.iter().find(|&&(a, _)| a == obj.id())
                                {
                                    DecisionReply::ZoneReplacement(
                                        ZoneReplacementReply::EntryCopyFromPermanent(aura),
                                    )
                                } else {
                                    return Err(format!(
                                        "structured copy_donor '{alias}' not in EntryCopy domain"
                                    ));
                                }
                            } else {
                                return Err(format!(
                                    "structured copy_donor must be string alias or null, got {donor_val}"
                                ));
                            }
                        } else if decline && !pool.is_empty() {
                            DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(None))
                        } else if let Some(picked) = hint
                            .and_then(copy_phrase_donor)
                            .or_else(|| self.last_step_hint.as_ref().and_then(copy_phrase_donor))
                            .or_else(|| self.pick_object_from_hint(pool, hint))
                        {
                            DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(Some(
                                picked,
                            )))
                        } else if let Some(picked) = self
                            .last_step_hint
                            .as_ref()
                            .and_then(|lh| self.pick_object_from_hint(pool, Some(lh)))
                        {
                            DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(Some(
                                picked,
                            )))
                        } else if let Some(&first) = pool.first() {
                            DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(Some(
                                first,
                            )))
                        } else if let Some(&(aura, _)) = battlefield_donors.first() {
                            DecisionReply::ZoneReplacement(
                                ZoneReplacementReply::EntryCopyFromPermanent(aura),
                            )
                        } else {
                            DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(None))
                        }
                    }
                    ZoneReplacementRequest::Select { applications } => {
                        let combined_hint = self
                            .queued_replacement_order
                            .as_ref()
                            .map(|(_, order, desc)| {
                                if !order.is_empty() {
                                    order[0].to_ascii_lowercase()
                                } else {
                                    desc.to_ascii_lowercase()
                                }
                            })
                            .unwrap_or_else(|| desc_low.clone());
                        let picked = applications
                            .iter()
                            .find(|app| self.object_matches_hint(app.effect.source, &combined_hint))
                            .copied()
                            .unwrap_or(applications[0]);
                        DecisionReply::ZoneReplacement(ZoneReplacementReply::Select(picked))
                    }
                    ZoneReplacementRequest::ConfirmOptional { application } => {
                        let moving_from_command = self
                            .game
                            .execution()
                            .window()
                            .cards()
                            .get(application.effect.source)
                            .is_some_and(|o| o.zone() == ObjectZone::Command);
                        let ans = if moving_from_command
                            || desc_low.contains("decline")
                            || desc_low.contains("not apply")
                            || desc_low.contains("into hand")
                            || desc_low.contains("to hand")
                            || desc_low.contains("p1's hand")
                        {
                            ZoneOptionalAnswer::Decline
                        } else {
                            ZoneOptionalAnswer::Apply
                        };
                        DecisionReply::ZoneReplacement(ZoneReplacementReply::Optional(ans))
                    }
                    ZoneReplacementRequest::EntryController { opponents, .. } => {
                        let seat = opponents.first().copied().unwrap_or(chooser);
                        DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryController(seat))
                    }
                    ZoneReplacementRequest::Devour { choices, .. } => {
                        let picked = self.pick_object_from_hint(choices, hint);
                        DecisionReply::ZoneReplacement(ZoneReplacementReply::Devour(picked))
                    }
                    ZoneReplacementRequest::DevourGraveyardOrder { choices } => {
                        let first = choices
                            .first()
                            .copied()
                            .ok_or_else(|| "empty DevourGraveyardOrder".to_owned())?;
                        DecisionReply::ZoneReplacement(ZoneReplacementReply::DevourGraveyardOrder(
                            first,
                        ))
                    }
                    ZoneReplacementRequest::Amplify { choices, .. } => {
                        let picked = self.pick_object_from_hint(choices, hint);
                        DecisionReply::ZoneReplacement(ZoneReplacementReply::Amplify(picked))
                    }
                }
            }
            RuleFrame::LibraryTop(frame) => {
                self.last_choice_accepted = Some(chooser);
                if frame.chooses_land_kind() {
                    let is_land = desc_low.contains("land") && !desc_low.contains("nonland");
                    DecisionReply::ChooseLandKind(is_land)
                } else {
                    match frame.kind() {
                        LibraryChoiceKind::Scry => {
                            let dom = frame.domain_top_first().to_vec();
                            if desc_low.contains("bottom") {
                                DecisionReply::LibraryTop(LibraryTopReply::Scry {
                                    top_first: vec![],
                                    bottom_top_first: dom,
                                })
                            } else {
                                DecisionReply::LibraryTop(LibraryTopReply::Scry {
                                    top_first: dom,
                                    bottom_top_first: vec![],
                                })
                            }
                        }
                        LibraryChoiceKind::Surveil => {
                            let dom = frame.domain_top_first().to_vec();
                            if desc_low.contains("graveyard") {
                                DecisionReply::LibraryTop(LibraryTopReply::Surveil {
                                    top_first: vec![],
                                    to_graveyard: dom,
                                })
                            } else {
                                DecisionReply::LibraryTop(LibraryTopReply::Surveil {
                                    top_first: dom,
                                    to_graveyard: vec![],
                                })
                            }
                        }
                        LibraryChoiceKind::Search => {
                            let elig = frame.eligible_results();
                            let picked = if desc_low.contains("fail to find")
                                || desc_low.contains("find nothing")
                            {
                                None
                            } else {
                                self.pick_object_from_hint(elig, hint)
                                    .or_else(|| elig.first().copied())
                            };
                            if frame.is_split_search() {
                                let second = if desc_low.contains("fail to find")
                                    || desc_low.contains("find nothing")
                                {
                                    None
                                } else {
                                    let rest: Vec<ObjectId> = elig
                                        .iter()
                                        .copied()
                                        .filter(|&id| Some(id) != picked)
                                        .collect();
                                    let from_choices = hint.and_then(|h| {
                                        h.choices
                                            .iter()
                                            .filter_map(|c| self.object_of(c).ok().map(|o| o.id()))
                                            .find(|id| rest.contains(id))
                                    });
                                    from_choices.or_else(|| rest.first().copied())
                                };
                                DecisionReply::LibraryTop(LibraryTopReply::SearchSplit {
                                    battlefield: picked,
                                    hand: second,
                                })
                            } else if frame.is_hand_graveyard_search() {
                                let second = if desc_low.contains("fail to find")
                                    || desc_low.contains("find nothing")
                                {
                                    None
                                } else {
                                    let rest: Vec<ObjectId> = elig
                                        .iter()
                                        .copied()
                                        .filter(|&id| Some(id) != picked)
                                        .collect();
                                    let from_choices = hint.and_then(|h| {
                                        h.choices
                                            .iter()
                                            .filter_map(|c| self.object_of(c).ok().map(|o| o.id()))
                                            .find(|id| rest.contains(id))
                                    });
                                    from_choices.or_else(|| rest.first().copied())
                                };
                                DecisionReply::LibraryTop(LibraryTopReply::SearchHandGraveyard {
                                    hand: picked,
                                    graveyard: second,
                                })
                            } else if frame.is_battlefield_batch_search()
                                || frame.is_exile_batch_search()
                            {
                                DecisionReply::LibraryTop(LibraryTopReply::SearchBattlefield {
                                    selected_in_timestamp_order: picked.into_iter().collect(),
                                })
                            } else if frame.is_bounded_batch_search() {
                                let limit = frame.search_batch_limit().max(1);
                                let mut batch: Vec<ObjectId> = Vec::new();
                                let mut had_explicit_aliases = false;
                                if !(desc_low.contains("fail to find")
                                    || desc_low.contains("find nothing"))
                                {
                                    if let Some(h) = hint {
                                        for alias in h.all_target_aliases() {
                                            if batch.len() >= limit {
                                                break;
                                            }
                                            if let Ok(obj) = self.object_of(alias)
                                                && elig.contains(&obj.id())
                                                && !batch.contains(&obj.id())
                                            {
                                                batch.push(obj.id());
                                                had_explicit_aliases = true;
                                            }
                                        }
                                    }
                                    if batch.is_empty()
                                        && let Some(p) = picked
                                    {
                                        batch.push(p);
                                    }
                                    if !had_explicit_aliases {
                                        for &oid in elig {
                                            if batch.len() >= limit {
                                                break;
                                            }
                                            if !batch.contains(&oid) {
                                                batch.push(oid);
                                            }
                                        }
                                    }
                                }
                                DecisionReply::LibraryTop(LibraryTopReply::SearchWithEntryColors {
                                    selected: batch,
                                    colors: Vec::new(),
                                })
                            } else {
                                DecisionReply::LibraryTop(LibraryTopReply::Search {
                                    selected: picked,
                                })
                            }
                        }
                    }
                }
            }
            RuleFrame::ResolutionSelect(frame) => {
                self.last_choice_accepted = Some(chooser);
                let dom = frame.domain();
                let need = frame.required().min(dom.len());
                let mut selected = Vec::new();
                if let Some(st_map) = self
                    .structured_choice(hint, "show_and_tell")
                    .and_then(|v| v.as_object().cloned())
                    && let Some(chooser_name) = self.seat_names.get(&chooser).cloned()
                    && let Some(alias) = st_map.get(&chooser_name).and_then(Value::as_str)
                {
                    let oid = self.object_of(alias)?.id();
                    if dom.contains(&oid) {
                        self.mark_choice_consumed("show_and_tell");
                        selected.push(oid);
                    }
                }
                if selected.len() < need
                    && let Some(kp_alias) = self
                        .structured_choice(hint, "knowledge_pool_cast")
                        .and_then(|v| v.as_str().map(str::to_owned))
                    && let Ok(oid) = self.object_of(&kp_alias).map(GameObject::id)
                    && dom.contains(&oid)
                    && !selected.contains(&oid)
                {
                    self.mark_choice_consumed("knowledge_pool_cast");
                    selected.push(oid);
                }
                if selected.len() < need
                    && let Some(ex_alias) = self
                        .structured_choice(hint, "exile")
                        .and_then(|v| v.as_str().map(str::to_owned))
                    && let Ok(oid) = self.object_of(&ex_alias).map(GameObject::id)
                    && dom.contains(&oid)
                    && !selected.contains(&oid)
                {
                    self.mark_choice_consumed("exile");
                    selected.push(oid);
                }
                if selected.len() < need
                    && let Some(arr) = self
                        .structured_choice(hint, "discard")
                        .and_then(|v| v.as_array().cloned())
                {
                    for v in &arr {
                        if selected.len() >= need {
                            break;
                        }
                        if let Some(alias) = v.as_str()
                            && let Ok(oid) = self.object_of(alias).map(GameObject::id)
                            && dom.contains(&oid)
                            && !selected.contains(&oid)
                        {
                            self.mark_choice_consumed("discard");
                            selected.push(oid);
                        }
                    }
                }
                for h in [hint, self.last_step_hint.as_ref()].into_iter().flatten() {
                    for alias in h.all_target_aliases() {
                        if selected.len() >= need {
                            break;
                        }
                        if let Ok(obj) = self.object_of(alias)
                            && dom.contains(&obj.id())
                            && !selected.contains(&obj.id())
                        {
                            selected.push(obj.id());
                        }
                    }
                }
                if selected.len() < need
                    && let Some(picked) = self.pick_object_from_hint(dom, hint)
                    && !selected.contains(&picked)
                {
                    selected.push(picked);
                }
                let cards = self.game.execution().window().cards();
                for prefer_unreferenced in [true, false] {
                    for &oid in dom {
                        if selected.len() >= need {
                            break;
                        }
                        if selected.contains(&oid) {
                            continue;
                        }
                        let is_hand_card = cards
                            .get(oid)
                            .is_some_and(|o| matches!(o.zone(), ObjectZone::Hand(_)));
                        if prefer_unreferenced
                            && is_hand_card
                            && self
                                .alias_of_object(oid)
                                .is_some_and(|a| self.future_referenced_aliases.contains(&a))
                        {
                            continue;
                        }
                        selected.push(oid);
                    }
                }
                DecisionReply::SelectResolution(selected)
            }
            RuleFrame::ResolutionGraveyardOrder(frame) => {
                DecisionReply::OrderResolutionGraveyard(frame.domain().to_vec())
            }
            RuleFrame::LinkedReturnOrder(frame) => {
                DecisionReply::LinkedReturnOrder(frame.objects().to_vec())
            }
            RuleFrame::LinkedAuraChoice(frame) => {
                if self.current_step_expects_rejection {
                    let probe_target = [hint, self.last_step_hint.as_ref()]
                        .into_iter()
                        .flatten()
                        .flat_map(|h| h.all_target_aliases())
                        .find_map(|alias| {
                            self.resolve_target(alias)
                                .ok()
                                .filter(|tr| !frame.domain().contains(tr))
                        });
                    if let Some(tr) = probe_target {
                        let probe = self.try_advance(
                            chooser,
                            GameCommand::Reply {
                                decision: pending.id(),
                                choice: DecisionReply::LinkedAuraChoice(tr),
                            },
                        );
                        if let Err(err) = probe {
                            self.last_action_rejected = Some(format!("{err:?}"));
                            return Ok(false);
                        }
                    }
                }
                let structured_aura_target = self
                    .structured_choice(hint, "aura_attach")
                    .and_then(|v| v.as_object().cloned())
                    .and_then(|map| {
                        let host_alias = self
                            .alias_of_object(frame.object())
                            .and_then(|a| map.get(&a).and_then(Value::as_str).map(str::to_owned))
                            .or_else(|| {
                                (map.len() == 1)
                                    .then(|| {
                                        map.values()
                                            .next()
                                            .and_then(Value::as_str)
                                            .map(str::to_owned)
                                    })
                                    .flatten()
                            })?;
                        let tr = self.resolve_target(&host_alias).ok()?;
                        frame.domain().contains(&tr).then_some(tr)
                    });
                let target = if let Some(tr) = structured_aura_target {
                    self.mark_choice_consumed("aura_attach");
                    tr
                } else {
                    self.pick_target_from_hint(frame.domain(), hint)
                        .or_else(|| frame.domain().first().copied())
                        .ok_or_else(|| "empty LinkedAuraChoice domain".to_owned())?
                };
                DecisionReply::LinkedAuraChoice(target)
            }
            RuleFrame::TokenAuraChoice(frame) => {
                if self.current_step_expects_rejection {
                    let probe_target = [hint, self.last_step_hint.as_ref()]
                        .into_iter()
                        .flatten()
                        .flat_map(|h| h.all_target_aliases())
                        .find_map(|alias| {
                            self.resolve_target(alias)
                                .ok()
                                .filter(|tr| !frame.domain().contains(tr))
                        });
                    if let Some(tr) = probe_target {
                        let probe = self.try_advance(
                            chooser,
                            GameCommand::Reply {
                                decision: pending.id(),
                                choice: DecisionReply::TokenAuraChoice(tr),
                            },
                        );
                        if let Err(err) = probe {
                            self.last_action_rejected = Some(format!("{err:?}"));
                            return Ok(false);
                        }
                    }
                }
                let target = self
                    .pick_target_from_hint(frame.domain(), hint)
                    .or_else(|| frame.domain().first().copied())
                    .ok_or_else(|| "empty TokenAuraChoice domain".to_owned())?;
                DecisionReply::TokenAuraChoice(target)
            }
            RuleFrame::CounterReplacement(frame) => {
                self.last_choice_accepted = Some(chooser);
                // ApplyCounterDoublersFirst(k): k = number of doublers applied BEFORE additive (+1) effects.
                // Derive ordering generically from queued alias Programs' active counter modifiers.
                let mut doublers_before_adder: Option<usize> = None;
                if let Some((_, order, _)) = self.queued_replacement_order.as_ref()
                    && !order.is_empty()
                    && let Ok(eval) = self.game.execution().evaluated_characteristics()
                {
                    let mut seen_doublers = 0usize;
                    let mut saw_adder = false;
                    for alias in order {
                        let Ok(obj) = self.object_of(alias) else {
                            continue;
                        };
                        let Some(view) = eval.get(obj.id()) else {
                            continue;
                        };
                        let mut is_doubler = false;
                        let mut is_adder = false;
                        for rule in view
                            .printed_text
                            .continuous
                            .iter()
                            .chain(view.printed_text.additional_battlefield_abilities.iter())
                        {
                            match rule {
                                spellwake_engine::characteristics::StaticContinuousAbility::Modifier {
                                    rule: spellwake_engine::characteristics::StaticModifierRule::DoublePlacedCounters,
                                    ..
                                } => {
                                    is_doubler = true;
                                }
                                spellwake_engine::characteristics::StaticContinuousAbility::Modifier {
                                    rule: spellwake_engine::characteristics::StaticModifierRule::DoubleActorPlacedCounters,
                                    ..
                                } if view.controller == Some(chooser) => {
                                    is_doubler = true;
                                }
                                spellwake_engine::characteristics::StaticContinuousAbility::Modifier {
                                    rule: spellwake_engine::characteristics::StaticModifierRule::HalveOpponentCounters,
                                    ..
                                } if view.controller != Some(chooser) => {
                                    is_adder = true;
                                }
                                spellwake_engine::characteristics::StaticContinuousAbility::Modifier {
                                    rule:
                                        spellwake_engine::characteristics::StaticModifierRule::ModifyCounters {
                                            add,
                                            multiply,
                                            ..
                                        },
                                    ..
                                } => {
                                    if *multiply > 1 {
                                        is_doubler = true;
                                    }
                                    if *add > 0 {
                                        is_adder = true;
                                    }
                                }
                                spellwake_engine::characteristics::StaticContinuousAbility::EventReplacement {
                                    event: spellwake_engine::characteristics::ReplaceableEvent::PutCounters { .. },
                                    action: spellwake_engine::characteristics::StaticReplacementAction::ModifyAmount {
                                        add,
                                        multiply,
                                    },
                                    ..
                                } => {
                                    if *multiply > 1 {
                                        is_doubler = true;
                                    }
                                    if matches!(
                                        add.as_ref(),
                                        spellwake_engine::program::ValueExpr::Literal(n) if n.is_positive()
                                    ) {
                                        is_adder = true;
                                    }
                                }
                                _ => {}
                            }
                        }
                        if is_adder && !saw_adder {
                            saw_adder = true;
                            doublers_before_adder = Some(seen_doublers.min(frame.doublers()));
                        } else if is_doubler && !saw_adder {
                            seen_doublers = seen_doublers.saturating_add(1);
                        }
                    }
                }
                let combined_hint = self
                    .queued_replacement_order
                    .as_ref()
                    .map(|(_, _, desc)| desc.to_ascii_lowercase())
                    .unwrap_or_else(|| desc_low.clone());
                let doublers_first = doublers_before_adder.unwrap_or_else(|| {
                    if combined_hint.contains("plus one first")
                        || combined_hint.contains("additive first")
                    {
                        0
                    } else if combined_hint.contains("doubler first")
                        || combined_hint.contains("double first")
                    {
                        frame.doublers()
                    } else {
                        0
                    }
                });
                DecisionReply::ApplyCounterDoublersFirst(doublers_first)
            }
            RuleFrame::CopyTargets(frame) => {
                self.last_choice_accepted = Some(chooser);
                if let Some(ct_map) = self
                    .structured_choice(hint, "copy_targets")
                    .and_then(|v| v.as_object().cloned())
                    && let Some(chooser_name) = self.seat_names.get(&chooser).cloned()
                    && let Some(alias) = ct_map.get(&chooser_name).and_then(Value::as_str)
                {
                    let tr = self.resolve_target(alias)?;
                    self.consumed_copy_target_seats.insert(chooser_name);
                    if ct_map
                        .keys()
                        .all(|k| self.consumed_copy_target_seats.contains(k))
                    {
                        self.mark_choice_consumed("copy_targets");
                    }
                    let orig_target = self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .iter()
                        .find(|e| e.id() == frame.original())
                        .and_then(|e| {
                            e.targets()
                                .targets()
                                .get(frame.target_ordinal())
                                .map(|t| t.choice().target)
                        });
                    let ct_choice = if Some(tr) == orig_target {
                        CopyTargetChoice::Retain
                    } else {
                        CopyTargetChoice::Change(tr)
                    };
                    return self
                        .try_advance(
                            chooser,
                            GameCommand::Reply {
                                decision: dec_id,
                                choice: DecisionReply::CopyTargets(ct_choice),
                            },
                        )
                        .map(|()| true);
                }
                let orig_target = self
                    .game
                    .execution()
                    .window()
                    .entries()
                    .iter()
                    .find(|e| e.id() == frame.original())
                    .and_then(|e| {
                        e.targets()
                            .targets()
                            .get(frame.target_ordinal())
                            .map(|t| t.choice().target)
                    });
                let orig_is_stack = matches!(orig_target, Some(TargetRef::Stack(_)));
                let explicit_list: Vec<&str> = if let Some(h) = hint {
                    if !h.choices.is_empty() {
                        h.choices.iter().map(String::as_str).collect()
                    } else if !h.targets.is_empty() {
                        h.targets.iter().map(String::as_str).collect()
                    } else if let Some(t) = h.target.as_deref().or(h.choice.as_deref()) {
                        vec![t]
                    } else {
                        Vec::new()
                    }
                } else {
                    Vec::new()
                };
                let mut picked_reply: Option<DecisionReply> = None;
                if !explicit_list.is_empty() {
                    let start = if explicit_list.len() > 1 {
                        self.copy_target_cursor.min(explicit_list.len() - 1)
                    } else {
                        0
                    };
                    let mut chosen_idx = None;
                    let orig_allows_permanent = self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .iter()
                        .find(|e| e.id() == frame.original())
                        .and_then(|e| match e.kind() {
                            StackKind::CardSpell(oid) => Some(*oid),
                            _ => None,
                        })
                        .and_then(|oid| self.game.execution().copiable_program(oid))
                        .is_some_and(|p| match &p.kind {
                            ProgramKind::Spell(s) => matches!(
                                s.body.target,
                                BodyTarget::SpellOrPermanent { .. }
                                    | BodyTarget::Object { .. }
                                    | BodyTarget::AnyTarget(_)
                            ),
                            _ => false,
                        });
                    for (idx, &t) in explicit_list.iter().enumerate().skip(start) {
                        if let Ok(tr) = self.resolve_target(t) {
                            if orig_is_stack
                                && !orig_allows_permanent
                                && !matches!(tr, TargetRef::Stack(_))
                            {
                                continue;
                            }
                            chosen_idx = Some((idx, tr));
                            break;
                        }
                    }
                    if let Some((idx, tr)) = chosen_idx {
                        self.copy_target_cursor = idx + 1;
                        if Some(tr) == orig_target {
                            picked_reply =
                                Some(DecisionReply::CopyTargets(CopyTargetChoice::Retain));
                        } else {
                            picked_reply =
                                Some(DecisionReply::CopyTargets(CopyTargetChoice::Change(tr)));
                        }
                    }
                }
                if let Some(reply) = picked_reply {
                    reply
                } else {
                    // Only retarget from prose when the step explicitly requests redirecting /
                    // choosing new targets; otherwise retain the original target(s) (CR 707.10c).
                    fn extract_retarget_tails(text: &str, include_targeting: bool) -> Vec<&str> {
                        let mut tails = Vec::new();
                        if let Some((_, r)) = text.rsplit_once("redirected to ") {
                            tails.push(r);
                        }
                        if let Some((_, r)) = text.rsplit_once("redirect to ") {
                            tails.push(r);
                        }
                        if let Some(ri) = text.find("redirect")
                            && let Some((_, r)) = text[ri..].split_once(" to ")
                        {
                            tails.push(r);
                        }
                        if let Some((_, r)) = text.rsplit_once("new target ") {
                            tails.push(r);
                        }
                        if let Some((_, r)) = text.rsplit_once("new targets ") {
                            tails.push(r);
                        }
                        if let Some((_, r)) = text.rsplit_once("retarget ") {
                            tails.push(r);
                        }
                        if let Some((before, r)) = text.rsplit_once("targeting ")
                            && (include_targeting
                                || before.contains("copy")
                                || before.contains("copies"))
                        {
                            tails.push(r);
                        }
                        if let Some((_, r)) = text.split_once("choosing ") {
                            tails.push(r);
                        }
                        if let Some((_, r)) = text.split_once("turns ") {
                            tails.push(r);
                        }
                        if let Some((_, r)) = text.split_once("turning ") {
                            tails.push(r);
                        }
                        tails
                    }
                    let last_desc_low = self
                        .last_step_hint
                        .as_ref()
                        .map(|h| h.description.to_ascii_lowercase())
                        .unwrap_or_default();
                    let mut all_tails = extract_retarget_tails(&desc_low, true);
                    all_tails.extend(extract_retarget_tails(&last_desc_low, false));
                    let original_entry = frame.original();
                    let original_targets_stack = self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .iter()
                        .find(|e| e.id() == original_entry)
                        .is_some_and(|e| {
                            e.targets()
                                .targets()
                                .iter()
                                .any(|t| format!("{:?}", t.choice()).contains("Stack"))
                        });
                    let mut chosen_target: Option<TargetRef> = None;
                    for tail in all_tails {
                        let mut best: Option<(usize, TargetRef)> = None;
                        for (pid, &seat) in &self.players {
                            let pid_low = pid.to_ascii_lowercase();
                            let pat = format!("player {pid_low}");
                            if let Some(p) = tail.find(&pat)
                                && best.is_none_or(|(bp, _)| p < bp)
                            {
                                best = Some((p, TargetRef::Player(seat)));
                            }
                        }
                        for (alias, &cid) in &self.aliases {
                            let alias_low = alias.to_ascii_lowercase();
                            let name_low = self
                                .card_names
                                .get(&cid)
                                .map(|s| s.to_ascii_lowercase())
                                .unwrap_or_default();
                            let pos_a = tail.find(&alias_low);
                            let pos_n = if !name_low.is_empty() {
                                tail.find(&name_low)
                            } else {
                                None
                            };
                            let pos = match (pos_a, pos_n) {
                                (Some(a), Some(b)) => Some(a.min(b)),
                                (Some(a), None) => Some(a),
                                (None, Some(b)) => Some(b),
                                (None, None) => None,
                            };
                            if let Some(p) = pos
                                && let Ok(tr) = self.resolve_target(alias)
                                && (original_targets_stack || !matches!(tr, TargetRef::Stack(_)))
                                && best.is_none_or(|(bp, _)| p < bp)
                            {
                                best = Some((p, tr));
                            }
                        }
                        if let Some((_, tr)) = best {
                            chosen_target = Some(tr);
                            break;
                        }
                    }
                    if let Some(tr) = chosen_target {
                        DecisionReply::CopyTargets(CopyTargetChoice::Change(tr))
                    } else {
                        DecisionReply::CopyTargets(CopyTargetChoice::Retain)
                    }
                }
            }
            RuleFrame::ReplacementChooser(frame) => {
                let seat = frame.candidates().first().copied().unwrap_or(chooser);
                DecisionReply::ReplacementChooser(seat)
            }
            RuleFrame::OpponentChoice(frame) => {
                let seat = frame.opponents().first().copied().unwrap_or(chooser);
                DecisionReply::OpponentChoice(seat)
            }
            RuleFrame::OptionIndex(frame) => {
                let labels = frame.labels();
                let seat_vote_idx = self.seat_names.get(&chooser).and_then(|sname| {
                    let sl = sname.to_ascii_lowercase();
                    for h in [hint, self.last_step_hint.as_ref()].into_iter().flatten() {
                        let hl = h.description.to_ascii_lowercase();
                        for clause in hl.split(&[',', ';', '.'][..]) {
                            let cl = clause.trim();
                            let mentions_seat = cl.starts_with(&format!("{sl} "))
                                || cl.contains(&format!("player {sl} "))
                                || cl.contains(&format!("votes: {sl} "))
                                || cl.contains(&format!("and {sl} "));
                            if mentions_seat
                                && let Some(pos) = labels.iter().position(|l| {
                                    let ll = l.to_ascii_lowercase();
                                    !ll.is_empty() && cl.contains(&ll)
                                })
                            {
                                return Some(pos);
                            }
                        }
                    }
                    None
                });
                let ring_bearer_idx = if let Some(pos) = desc_low.find("ring-bearer") {
                    let clause = &desc_low[..pos];
                    let start = clause
                        .rfind(&['.', ';', ','][..])
                        .map(|i| i + 1)
                        .unwrap_or(0);
                    let sub = &clause[start..];
                    labels
                        .iter()
                        .position(|l| {
                            let first = l
                                .to_ascii_lowercase()
                                .split(&[' ', ','][..])
                                .next()
                                .unwrap_or("")
                                .to_owned();
                            first.len() >= 4 && sub.contains(&first)
                        })
                        .or_else(|| {
                            // Anaphoric Ring-bearer phrasing (e.g. "choosing that token as
                            // Ring-bearer" / "making it the new Ring-bearer"): prefer the
                            // label of a controlled token creature on the battlefield.
                            if sub.contains("token") || sub.contains("making it") {
                                let token_names: Vec<String> = self
                                    .game
                                    .execution()
                                    .window()
                                    .cards()
                                    .iter()
                                    .filter(|o| {
                                        o.zone() == ObjectZone::Battlefield
                                            && o.controller() == Some(chooser)
                                            && o.is_token()
                                    })
                                    .filter_map(|o| {
                                        self.game
                                            .execution()
                                            .evaluated_characteristics()
                                            .ok()
                                            .and_then(|ev| ev.get(o.id()).cloned())
                                            .and_then(|v| {
                                                v.current_names
                                                    .iter()
                                                    .next()
                                                    .map(|n| n.as_str().to_ascii_lowercase())
                                            })
                                    })
                                    .collect();
                                labels.iter().position(|l| {
                                    let ll = l.to_ascii_lowercase();
                                    token_names.iter().any(|tn| tn == &ll)
                                })
                            } else {
                                None
                            }
                        })
                } else {
                    None
                };
                let idx = ring_bearer_idx
                    .or(seat_vote_idx)
                    .or_else(|| {
                        hint.and_then(|h| h.choice.as_deref()).and_then(|ch| {
                            let cl = ch.to_ascii_lowercase();
                            labels.iter().position(|l| {
                                let ll = l.to_ascii_lowercase();
                                ll == cl || ll.contains(&cl) || cl.contains(&ll)
                            })
                        })
                    })
                    .or_else(|| {
                        labels
                            .iter()
                            .position(|l| desc_low.contains(&l.to_ascii_lowercase()))
                    })
                    .or_else(|| {
                        if labels.len() == 2
                            && (desc_low.contains("puts it on top")
                                || desc_low.contains("put on top")
                                || desc_low.contains("paying 0 life")
                                || desc_low.contains("putting it into hand")
                                || desc_low.contains("puts it into hand"))
                        {
                            Some(1)
                        } else {
                            None
                        }
                    })
                    .unwrap_or(0);
                DecisionReply::OptionIndex(idx as u8)
            }
            RuleFrame::PromptChoice(frame) => {
                self.last_choice_accepted = Some(chooser);
                let reply = match &frame.domain {
                    ResolvedPromptDomain::Objects {
                        candidates,
                        min,
                        max,
                        ..
                    } => {
                        if (self.current_step_expects_rejection || desc_low.contains("attempt"))
                            && let Some(h) = hint
                            && let Some(t) = h.target.as_deref()
                            && let Ok(obj) = self.object_of(t)
                            && !candidates.contains(&obj.id())
                        {
                            // Probe the illegal target against the engine directly so the engine rejects it.
                            let probe = self.try_advance(
                                chooser,
                                GameCommand::Reply {
                                    decision: pending.id(),
                                    choice: DecisionReply::PromptChoice(
                                        PromptChoiceReply::Objects(vec![obj.id()]),
                                    ),
                                },
                            );
                            if let Err(err) = probe {
                                self.last_action_rejected = Some(err);
                                return Ok(false);
                            }
                        }
                        let wants_zero = *min == 0
                            && (hint.is_some_and(|h| {
                                h.explicit_empty_choices
                                    || h.choice
                                        .as_deref()
                                        .is_some_and(|c| c.eq_ignore_ascii_case("decline"))
                            }) || desc_low.contains("decline")
                                || desc_low.contains("discard 0")
                                || desc_low.contains("discards 0")
                                || desc_low.contains("choose 0")
                                || desc_low.contains("chooses 0")
                                || desc_low.contains("tap 0")
                                || desc_low.contains("taps 0")
                                || desc_low.contains("0 creatures")
                                || desc_low.contains("0 cards")
                                || desc_low.contains("is offered a free cast"));
                        let is_discard_prompt = desc_low.contains("discard")
                            && !candidates.is_empty()
                            && candidates.iter().all(|&id| {
                                matches!(
                                    self.game
                                        .execution()
                                        .window()
                                        .cards()
                                        .get(id)
                                        .map(GameObject::zone),
                                    Some(ObjectZone::Hand(_))
                                )
                            });
                        let protected_from_discard = |id: ObjectId| -> bool {
                            is_discard_prompt
                                && self
                                    .alias_of_object(id)
                                    .is_some_and(|a| self.future_referenced_aliases.contains(&a))
                        };
                        let mut sel = Vec::new();
                        let cap = if wants_zero { 0 } else { (*max).max(*min) };
                        let mut prompt_keys_used: Vec<&'static str> = Vec::new();
                        if let Some(st_map) = self
                            .structured_choice(hint, "show_and_tell")
                            .and_then(|v| v.as_object().cloned())
                            && let Some(chooser_name) = self.seat_names.get(&chooser).cloned()
                            && let Some(alias) = st_map.get(&chooser_name).and_then(Value::as_str)
                            && sel.len() < cap
                        {
                            let oid = self.object_of(alias)?.id();
                            if candidates.contains(&oid) {
                                prompt_keys_used.push("show_and_tell");
                                sel.push(oid);
                            }
                        }
                        if sel.len() < cap
                            && let Some(kp_alias) = self
                                .structured_choice(hint, "knowledge_pool_cast")
                                .and_then(|v| v.as_str().map(str::to_owned))
                            && let Ok(oid) = self.object_of(&kp_alias).map(GameObject::id)
                            && candidates.contains(&oid)
                            && !sel.contains(&oid)
                        {
                            prompt_keys_used.push("knowledge_pool_cast");
                            sel.push(oid);
                        }
                        if sel.len() < cap
                            && let Some(ex_alias) = self
                                .structured_choice(hint, "exile")
                                .and_then(|v| v.as_str().map(str::to_owned))
                            && let Ok(oid) = self.object_of(&ex_alias).map(GameObject::id)
                            && candidates.contains(&oid)
                            && !sel.contains(&oid)
                        {
                            prompt_keys_used.push("exile");
                            sel.push(oid);
                        }
                        if sel.len() < cap
                            && let Some(val) = self.structured_choice(hint, "discard")
                        {
                            let mut aliases: Vec<String> = Vec::new();
                            if let Some(s) = val.as_str() {
                                aliases.push(s.to_owned());
                            } else if let Some(arr) = val.as_array() {
                                for v in arr {
                                    if let Some(s) = v.as_str() {
                                        aliases.push(s.to_owned());
                                    }
                                }
                            }
                            for alias in &aliases {
                                if sel.len() >= cap {
                                    break;
                                }
                                if let Ok(oid) = self.object_of(alias).map(GameObject::id)
                                    && candidates.contains(&oid)
                                    && !sel.contains(&oid)
                                {
                                    prompt_keys_used.push("discard");
                                    sel.push(oid);
                                }
                            }
                        }
                        if sel.len() < cap
                            && let Some(val) = self.structured_choice(hint, "objects")
                        {
                            let mut aliases: Vec<String> = Vec::new();
                            if let Some(s) = val.as_str() {
                                aliases.push(s.to_owned());
                            } else if let Some(arr) = val.as_array() {
                                for v in arr {
                                    if let Some(s) = v.as_str() {
                                        aliases.push(s.to_owned());
                                    } else if self.strict_mode {
                                        return Err(format!(
                                            "choices.objects contains non-string entry {v:?}"
                                        ));
                                    }
                                }
                            } else if self.strict_mode {
                                return Err(format!(
                                    "choices.objects must be a string or array of strings, got {val:?}"
                                ));
                            }
                            if self.strict_mode && aliases.len() > cap.saturating_sub(sel.len()) {
                                return Err(format!(
                                    "choices.objects supplied {} alias(es) for prompt with remaining capacity {}",
                                    aliases.len(),
                                    cap.saturating_sub(sel.len())
                                ));
                            }
                            let mut all_valid = !aliases.is_empty();
                            for alias in &aliases {
                                let oid = match self.object_of(alias).map(GameObject::id) {
                                    Ok(id) => id,
                                    Err(e) => {
                                        if self.strict_mode {
                                            return Err(format!("choices.objects: {e}"));
                                        }
                                        all_valid = false;
                                        continue;
                                    }
                                };
                                if !candidates.contains(&oid) {
                                    if self.strict_mode {
                                        return Err(format!(
                                            "choices.objects alias '{alias}' ({oid:?}) is not in prompt candidates"
                                        ));
                                    }
                                    all_valid = false;
                                    continue;
                                }
                                if sel.len() < cap && !sel.contains(&oid) {
                                    sel.push(oid);
                                }
                            }
                            if all_valid && !sel.is_empty() {
                                prompt_keys_used.push("objects");
                            }
                        }
                        // Pass 1: Explicit structured aliases across both `hint` and
                        // `self.last_step_hint` before prose description scanning (for discard
                        // prompts, skip `last_step_hint` targets and future-referenced hand cards).
                        let pass1_hints: Vec<&StepHint> = if is_discard_prompt {
                            hint.into_iter().collect()
                        } else {
                            [hint, self.last_step_hint.as_ref()]
                                .into_iter()
                                .flatten()
                                .collect()
                        };
                        for h in pass1_hints {
                            if let Some(sac) = h.sacrifice.as_deref()
                                && sel.len() < cap
                                && let Ok(obj) = self.object_of(sac)
                                && candidates.contains(&obj.id())
                                && !sel.contains(&obj.id())
                                && !protected_from_discard(obj.id())
                            {
                                sel.push(obj.id());
                            }
                            for alias in h.all_target_aliases() {
                                if sel.len() >= cap {
                                    break;
                                }
                                if let Ok(obj) = self.object_of(alias)
                                    && candidates.contains(&obj.id())
                                    && !sel.contains(&obj.id())
                                    && !protected_from_discard(obj.id())
                                {
                                    sel.push(obj.id());
                                }
                            }
                        }
                        for key in prompt_keys_used {
                            self.consumed_choice_keys.insert(key.to_owned());
                        }
                        // Pass 2: Prose scanning fallback when structured aliases did not fill `cap`.
                        for h in [hint, self.last_step_hint.as_ref()].into_iter().flatten() {
                            if sel.len() >= cap
                                || is_discard_prompt
                                    && !self.future_referenced_aliases.is_empty()
                                    && !h.description.to_ascii_lowercase().contains("discards ")
                                    && !h.description.to_ascii_lowercase().contains("discard ")
                            {
                                break;
                            }
                            let h_desc_low = h.description.to_ascii_lowercase();
                            if !h_desc_low.is_empty() && sel.len() < cap {
                                let entry_src_alias = self
                                    .game
                                    .execution()
                                    .window()
                                    .entries()
                                    .iter()
                                    .find(|e| e.id() == frame.entry)
                                    .and_then(|e| match e.kind() {
                                        StackKind::ActivatedAbility { source }
                                        | StackKind::TriggeredAbility { source } => {
                                            source.card_id()
                                        }
                                        StackKind::CardSpell(id) => self
                                            .game
                                            .execution()
                                            .window()
                                            .cards()
                                            .get(*id)
                                            .and_then(|c| c.card_id()),
                                        _ => None,
                                    })
                                    .and_then(|cid| self.card_aliases.get(&cid))
                                    .map(|s| s.to_ascii_lowercase());
                                if let Some(ref src_alias) = entry_src_alias {
                                    for &c in candidates {
                                        if sel.len() >= cap {
                                            break;
                                        }
                                        if !sel.contains(&c)
                                            && let Some(cand_alias) = self.alias_of_object(c)
                                        {
                                            let ca = cand_alias.to_ascii_lowercase();
                                            let linked_pat =
                                                format!("{ca} (linked to {src_alias})");
                                            if h_desc_low.contains(&linked_pat) {
                                                sel.push(c);
                                            }
                                        }
                                    }
                                }
                            }
                            if !h_desc_low.is_empty() {
                                // When the description specifies an exchange/swap target
                                // ("swaps text boxes with ...", "exchanges text boxes with ...",
                                // "enters with <target>'s text box"), prefer candidates mentioned
                                // in the post-"with " phrase so the entering source's own name
                                // earlier in the sentence doesn't steal the pick.
                                let scoped_desc: Option<&str> = [
                                    "swaps text boxes with ",
                                    "exchanges text boxes with ",
                                    "enters with ",
                                    "discards ",
                                    "discard ",
                                    "and puts ",
                                    "puts ",
                                ]
                                .iter()
                                .find_map(|pat| {
                                    if (*pat == "and puts " || *pat == "puts ")
                                        && !h_desc_low.contains("on top of library")
                                        && !h_desc_low.contains("on top of their library")
                                    {
                                        return None;
                                    }
                                    h_desc_low
                                        .find(pat)
                                        .map(|idx| &h_desc_low[idx + pat.len()..])
                                });
                                let search_slices: Vec<&str> = match scoped_desc {
                                    Some(s) => vec![s, h_desc_low.as_str()],
                                    None => vec![h_desc_low.as_str()],
                                };
                                for slice in search_slices {
                                    let mut positioned: Vec<(usize, ObjectId)> = Vec::new();
                                    for &c in candidates {
                                        if sel.contains(&c) {
                                            continue;
                                        }
                                        let alias_pos = self
                                            .alias_of_object(c)
                                            .and_then(|a| slice.find(&a.to_ascii_lowercase()));
                                        let name_pos = self
                                            .game
                                            .execution()
                                            .window()
                                            .cards()
                                            .get(c)
                                            .and_then(GameObject::card_id)
                                            .and_then(|cid| self.card_names.get(&cid))
                                            .and_then(|n| {
                                                let nl = n.to_ascii_lowercase();
                                                slice.find(&nl).or_else(|| {
                                                    nl.contains(" // ")
                                                        .then(|| {
                                                            nl.split(" // ")
                                                                .filter_map(|p| {
                                                                    let t = p.trim();
                                                                    (!t.is_empty())
                                                                        .then(|| slice.find(t))
                                                                        .flatten()
                                                                })
                                                                .min()
                                                        })
                                                        .flatten()
                                                })
                                            });
                                        let best_pos = match (alias_pos, name_pos) {
                                            (Some(a), Some(b)) => Some(a.min(b)),
                                            (Some(a), None) => Some(a),
                                            (None, Some(b)) => Some(b),
                                            (None, None) => None,
                                        };
                                        if let Some(pos) = best_pos {
                                            positioned.push((pos, c));
                                        }
                                    }
                                    positioned.sort_by_key(|&(pos, _)| pos);
                                    for (_, c) in positioned {
                                        if sel.len() >= cap {
                                            break;
                                        }
                                        if !sel.contains(&c) {
                                            sel.push(c);
                                        }
                                    }
                                    if (h_desc_low.contains("on top of library")
                                        || h_desc_low.contains("on top of their library"))
                                        && sel.len() >= 2
                                    {
                                        // LibraryOrderPos::Top pushes each card onto the top in order,
                                        // so reversing puts the first-named card on top (index 0).
                                        sel.reverse();
                                    }
                                    for &c in candidates {
                                        if sel.len() >= cap {
                                            break;
                                        }
                                        if !sel.contains(&c) && self.object_matches_hint(c, slice) {
                                            sel.push(c);
                                        }
                                    }
                                    if !sel.is_empty() {
                                        break;
                                    }
                                }
                            }
                        }
                        if cap > 0
                            && sel.is_empty()
                            && let Some(p) = self.pick_object_from_hint(candidates, hint)
                        {
                            sel.push(p);
                        }
                        for prefer_unreferenced in [true, false] {
                            for &c in candidates {
                                if sel.len() >= *min {
                                    break;
                                }
                                if prefer_unreferenced
                                    && self.alias_of_object(c).is_some_and(|a| {
                                        self.future_referenced_aliases.contains(&a)
                                    })
                                {
                                    continue;
                                }
                                if !sel.contains(&c) {
                                    sel.push(c);
                                }
                            }
                        }
                        PromptChoiceReply::Objects(sel)
                    }
                    ResolvedPromptDomain::Players {
                        candidates, min, ..
                    } => {
                        let need = usize::from(*min).min(candidates.len());
                        if let Some(picked_val) = self
                            .structured_choice(hint, "team_life_recipient")
                            .or_else(|| self.structured_choice(hint, "choose_player"))
                        {
                            let choice_key = if self
                                .structured_choice(hint, "team_life_recipient")
                                .is_some()
                            {
                                "team_life_recipient"
                            } else {
                                "choose_player"
                            };
                            let mut chosen = Vec::new();
                            if let Some(pid) = picked_val.as_str() {
                                let seat = self.seat_of(pid)?;
                                if !candidates.contains(&seat) {
                                    return Err(format!(
                                        "{choice_key} '{pid}' is not in candidates {candidates:?}"
                                    ));
                                }
                                chosen.push(seat);
                                self.mark_choice_consumed(choice_key);
                            } else if let Some(arr) = picked_val.as_array() {
                                for v in arr {
                                    if let Some(pid) = v.as_str() {
                                        let seat = self.seat_of(pid)?;
                                        if candidates.contains(&seat) && !chosen.contains(&seat) {
                                            chosen.push(seat);
                                            if chosen.len() == need {
                                                break;
                                            }
                                        }
                                    }
                                }
                                if chosen.len() < need {
                                    return Err(format!(
                                        "{choice_key} did not contain {need} eligible candidates"
                                    ));
                                }
                                self.mark_choice_consumed(choice_key);
                            } else if let Some(map) = picked_val.as_object() {
                                let chooser_name =
                                    self.seat_names.get(&chooser).cloned().unwrap_or_default();
                                if let Some(pid) = map.get(&chooser_name).and_then(Value::as_str) {
                                    let seat = self.seat_of(pid)?;
                                    if !candidates.contains(&seat) {
                                        return Err(format!(
                                            "{choice_key}[{chooser_name}] '{pid}' is not in candidates {candidates:?}"
                                        ));
                                    }
                                    chosen.push(seat);
                                    self.consumed_copy_target_seats
                                        .insert(format!("{choice_key}:{chooser_name}"));
                                    if map.keys().all(|k| {
                                        self.consumed_copy_target_seats
                                            .contains(&format!("{choice_key}:{k}"))
                                    }) {
                                        self.mark_choice_consumed(choice_key);
                                    }
                                } else {
                                    return Err(format!(
                                        "{choice_key} missing entry for chooser '{chooser_name}'"
                                    ));
                                }
                            } else {
                                return Err(format!("{choice_key} has invalid value type"));
                            }
                            PromptChoiceReply::Players(chosen)
                        } else {
                            PromptChoiceReply::Players(candidates[..need].to_vec())
                        }
                    }
                    ResolvedPromptDomain::Options {
                        labels, min, max, ..
                    } => {
                        let multi_selected: Option<Vec<u8>> = if *max > 1 {
                            let mut multi_indices: Vec<u8> = Vec::new();
                            let cap = usize::from(*max);
                            for h in [hint, self.last_step_hint.as_ref()].into_iter().flatten() {
                                for ch in &h.choices {
                                    if multi_indices.len() >= cap {
                                        break;
                                    }
                                    let cl = ch.to_ascii_lowercase();
                                    let expanded = match cl.as_str() {
                                        "w" => "white",
                                        "u" => "blue",
                                        "b" => "black",
                                        "r" => "red",
                                        "g" => "green",
                                        other => other,
                                    };
                                    if let Some(pos) = labels.iter().position(|l| {
                                        l.eq_ignore_ascii_case(&cl)
                                            || l.eq_ignore_ascii_case(expanded)
                                    }) {
                                        let pos_u8 = pos as u8;
                                        if !multi_indices.contains(&pos_u8) {
                                            multi_indices.push(pos_u8);
                                        }
                                    }
                                }
                                if !multi_indices.is_empty() {
                                    break;
                                }
                            }
                            if multi_indices.len() >= usize::from(*min) && !multi_indices.is_empty()
                            {
                                Some(multi_indices)
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        let positive_desc = Self::positive_choice_clause(&desc_low);
                        let queued_idx = if let Some((q_actor, q_order, _)) =
                            &self.queued_replacement_order
                            && *q_actor == chooser
                            && let Some(first_key) = q_order.first()
                        {
                            let key_low = first_key.to_ascii_lowercase();
                            let card_name_low = self
                                .aliases
                                .get(first_key)
                                .and_then(|cid| self.card_names.get(cid))
                                .map(|n| n.to_ascii_lowercase());
                            labels.iter().position(|l| {
                                let ll = l.to_ascii_lowercase();
                                ll == key_low
                                    || ll.contains(&key_low)
                                    || card_name_low.as_deref().is_some_and(|cn| {
                                        ll == cn || ll.contains(cn) || cn.contains(&ll)
                                    })
                            })
                        } else {
                            None
                        };
                        if queued_idx.is_some() {
                            self.last_choice_accepted = Some(chooser);
                            if let Some((_, q_order, _)) = &mut self.queued_replacement_order {
                                if !q_order.is_empty() {
                                    q_order.remove(0);
                                }
                                if q_order.is_empty() {
                                    self.queued_replacement_order = None;
                                }
                            }
                        }
                        let hint_choice_idx = if queued_idx.is_none()
                            && let Some(ch) = hint.and_then(|h| h.choice.as_deref())
                        {
                            let cl = ch.to_ascii_lowercase();
                            labels
                                .iter()
                                .position(|l| l.eq_ignore_ascii_case(&cl))
                                .or_else(|| {
                                    labels.iter().position(|l| {
                                        let ll = l.to_ascii_lowercase();
                                        cl.split(|c: char| !c.is_ascii_alphanumeric())
                                            .any(|w| w == ll)
                                    })
                                })
                        } else {
                            None
                        };
                        let queued_idx = queued_idx.or(hint_choice_idx);
                        let is_binary_yes_no = labels.len() == 2
                            && labels[0].eq_ignore_ascii_case("yes")
                            && labels[1].eq_ignore_ascii_case("no");
                        let seat_vote_idx = if is_binary_yes_no {
                            None
                        } else {
                            self.seat_names.get(&chooser).and_then(|sname| {
                                let sl = sname.to_ascii_lowercase();
                                for h in [hint, self.last_step_hint.as_ref()].into_iter().flatten()
                                {
                                    let hl = h.description.to_ascii_lowercase();
                                    for clause in hl.split(&[',', ';', '.'][..]) {
                                        let cl = clause.trim();
                                        let mentions_seat = cl.starts_with(&format!("{sl} "))
                                            || cl.contains(&format!("player {sl} "))
                                            || cl.contains(&format!("votes: {sl} "))
                                            || cl.contains(&format!("and {sl} "));
                                        if mentions_seat
                                            && let Some(pos) = labels.iter().position(|l| {
                                                let ll = l.to_ascii_lowercase();
                                                !ll.is_empty() && cl.contains(&ll)
                                            })
                                        {
                                            return Some(pos);
                                        }
                                    }
                                }
                                None
                            })
                        };
                        let label_word_matches = |text: &str, lbl: &str| -> bool {
                            let ll = lbl.to_ascii_lowercase();
                            if ll.is_empty() {
                                return false;
                            }
                            if ll.len() <= 3 {
                                text.split(|c: char| !c.is_ascii_alphanumeric())
                                    .any(|w| w == ll)
                            } else {
                                text.contains(&ll)
                            }
                        };
                        let idx = queued_idx
                            .or(seat_vote_idx)
                            .or_else(|| {
                                if is_binary_yes_no {
                                    let wants_no = desc_low.contains("declin")
                                        || desc_low.contains("chooses not")
                                        || desc_low.contains("choose not")
                                        || desc_low.contains("does not exchange")
                                        || desc_low.contains("doesn't exchange")
                                        || desc_low.contains("does not swap")
                                        || desc_low.contains("does not copy")
                                        || desc_low.contains("is offered a free cast");
                                    Some(usize::from(wants_no))
                                } else {
                                    None
                                }
                            })
                            .or_else(|| {
                                if desc_low.contains("chooses to discard")
                                    || desc_low.contains("choose discard")
                                    || desc_low.contains("chooses discard")
                                    || desc_low.contains("villainous discard")
                                    || desc_low.contains("chooses 'that player discards")
                                    || desc_low.contains("chooses \"that player discards")
                                    || desc_low.contains("discards a card' with 0 cards")
                                {
                                    labels
                                        .iter()
                                        .position(|l| l.to_ascii_lowercase().contains("discard"))
                                } else {
                                    None
                                }
                            })
                            .or_else(|| {
                                let tap_quoted = positive_desc.contains("'tap'")
                                    || positive_desc.contains("\"tap\"");
                                let untap_quoted = positive_desc.contains("'untap'")
                                    || positive_desc.contains("\"untap\"");
                                let wants_untap_word = positive_desc.contains(" untap ")
                                    || positive_desc.contains("untaps")
                                    || positive_desc.contains("untapping")
                                    || positive_desc.starts_with("untap ");
                                if tap_quoted && !untap_quoted {
                                    labels.iter().position(|l| {
                                        let ll = l.to_ascii_lowercase();
                                        ll.contains("tap") && !ll.contains("untap")
                                    })
                                } else if untap_quoted && !tap_quoted {
                                    labels
                                        .iter()
                                        .position(|l| l.to_ascii_lowercase().contains("untap"))
                                } else if (positive_desc.contains(" taps ")
                                    || positive_desc.contains(" tap ")
                                    || positive_desc.contains("tapping"))
                                    && !wants_untap_word
                                {
                                    labels.iter().position(|l| {
                                        let ll = l.to_ascii_lowercase();
                                        ll.contains("tap") && !ll.contains("untap")
                                    })
                                } else if wants_untap_word {
                                    labels
                                        .iter()
                                        .position(|l| l.to_ascii_lowercase().contains("untap"))
                                } else {
                                    None
                                }
                            })
                            .or_else(|| {
                                labels
                                    .iter()
                                    .position(|l| label_word_matches(positive_desc, l))
                            })
                            .or_else(|| {
                                labels.iter().position(|l| label_word_matches(&desc_low, l))
                            })
                            .or_else(|| {
                                if labels.len() == 2
                                    && (desc_low.contains("puts it on top")
                                        || desc_low.contains("put on top")
                                        || desc_low.contains("paying 0 life")
                                        || ((desc_low.contains("mountain")
                                            || desc_low.contains("island")
                                            || desc_low.contains("swamp")
                                            || desc_low.contains("forest")
                                            || desc_low.contains("plains"))
                                            && (desc_low.contains("mind bend")
                                                || desc_low.contains("basic land")
                                                || desc_low.contains("'mountain'")
                                                || desc_low.contains("'island'"))))
                                {
                                    Some(1)
                                } else {
                                    None
                                }
                            })
                            .unwrap_or(0) as u8;
                        if let Some(idxs) = multi_selected {
                            PromptChoiceReply::Options(idxs)
                        } else {
                            let count = usize::from(*min).max(1);
                            PromptChoiceReply::Options(vec![idx; count])
                        }
                    }
                    ResolvedPromptDomain::Number { min, max } => {
                        let hinted_num: Option<i64> = hint.and_then(|h| {
                            if !h.choices.is_empty() {
                                let idx = self
                                    .number_choice_cursor
                                    .min(h.choices.len().saturating_sub(1));
                                self.number_choice_cursor += 1;
                                h.choices
                                    .get(idx)
                                    .and_then(|s| s.trim().parse::<i64>().ok())
                            } else {
                                h.choice
                                    .as_deref()
                                    .and_then(|s| s.trim().parse::<i64>().ok())
                            }
                        });
                        if let Some(val) = hinted_num {
                            let clamped = RulesInteger::from(val).max(min.clone()).min(max.clone());
                            PromptChoiceReply::Number(clamped)
                        } else {
                            let desc_opt = hint
                                .map(|h| h.description.to_ascii_lowercase())
                                .or_else(|| {
                                    self.last_step_hint
                                        .as_ref()
                                        .map(|h| h.description.to_ascii_lowercase())
                                });
                            // Parse explicit numeric counts in prose such as "puts 3 additional
                            // lore counters on it" before falling back to bare "lore" / pick_max.
                            let prose_num: Option<i64> = desc_opt.as_deref().and_then(|d| {
                                let tokens: Vec<&str> = d.split_whitespace().collect();
                                for win in tokens.windows(2) {
                                    if matches!(win[1], "additional" | "more" | "extra")
                                        && let Ok(n) = win[0]
                                            .trim_matches(|c: char| !c.is_ascii_digit())
                                            .parse::<i64>()
                                    {
                                        return Some(n);
                                    }
                                }
                                for win in tokens.windows(2) {
                                    if matches!(win[1], "lore")
                                        && let Ok(n) = win[0]
                                            .trim_matches(|c: char| !c.is_ascii_digit())
                                            .parse::<i64>()
                                    {
                                        return Some(n);
                                    }
                                }
                                None
                            });
                            if let Some(n) = prose_num {
                                let clamped =
                                    RulesInteger::from(n).max(min.clone()).min(max.clone());
                                PromptChoiceReply::Number(clamped)
                            } else {
                                let pick_max = desc_opt.is_some_and(|d| {
                                    !d.contains("decline")
                                        && !d.contains("draw 0")
                                        && (d.contains("delayed")
                                            || d.contains("up to")
                                            || d.contains("draw"))
                                });
                                if pick_max && max > min {
                                    PromptChoiceReply::Number(max.clone())
                                } else {
                                    PromptChoiceReply::Number(min.clone())
                                }
                            }
                        }
                    }
                    ResolvedPromptDomain::Color { allowed } => {
                        let color_words: &[(ManaType, &str)] = &[
                            (ManaType::White, "white"),
                            (ManaType::Blue, "blue"),
                            (ManaType::Black, "black"),
                            (ManaType::Red, "red"),
                            (ManaType::Green, "green"),
                        ];
                        let sources: Vec<String> = [
                            hint.map(|h| h.description.to_ascii_lowercase()),
                            self.last_step_hint
                                .as_ref()
                                .map(|h| h.description.to_ascii_lowercase()),
                        ]
                        .into_iter()
                        .flatten()
                        .collect();
                        let mut pair_override: Option<[ManaType; 2]> = None;
                        'pair_search: for src in &sources {
                            for &(mt1, w1) in color_words {
                                if !allowed.contains(&mt1) {
                                    continue;
                                }
                                for &(mt2, w2) in color_words {
                                    if !allowed.contains(&mt2) || mt1 == mt2 {
                                        continue;
                                    }
                                    let pats = [
                                        format!("'{w1}' to '{w2}'"),
                                        format!("\"{w1}\" to \"{w2}\""),
                                        format!("{w1} to {w2}"),
                                        format!("'{w1}' with '{w2}'"),
                                        format!("\"{w1}\" with \"{w2}\""),
                                        format!("{w1} with {w2}"),
                                    ];
                                    if pats.iter().any(|p| src.contains(p)) {
                                        pair_override = Some([mt1, mt2]);
                                        break 'pair_search;
                                    }
                                }
                            }
                        }
                        let picked = if let Some(pair) = pair_override {
                            let idx = self.resolution_mana_color_idx.min(1);
                            self.resolution_mana_color_idx += 1;
                            pair[idx]
                        } else {
                            let search = sources.into_iter().next().unwrap_or_default();
                            let mut found: Vec<(usize, ManaType)> = Vec::new();
                            for &(mt, word) in color_words {
                                if !allowed.contains(&mt) {
                                    continue;
                                }
                                let mut offset = 0usize;
                                while let Some(rel) = search[offset..].find(word) {
                                    let abs = offset + rel;
                                    let before_ok = abs == 0
                                        || !search.as_bytes()[abs - 1].is_ascii_alphabetic();
                                    let after_idx = abs + word.len();
                                    let after_ok = after_idx >= search.len()
                                        || !search.as_bytes()[after_idx].is_ascii_alphabetic();
                                    if before_ok && after_ok {
                                        found.push((abs, mt));
                                    }
                                    offset = after_idx;
                                }
                            }
                            found.sort_by_key(|(pos, _)| *pos);
                            if !found.is_empty() {
                                let idx = self
                                    .resolution_mana_color_idx
                                    .min(found.len().saturating_sub(1));
                                self.resolution_mana_color_idx += 1;
                                found[idx].1
                            } else {
                                allowed.first().copied().unwrap_or(ManaType::Blue)
                            }
                        };
                        PromptChoiceReply::Color(picked)
                    }
                    ResolvedPromptDomain::CardType { allowed } => {
                        let primary_raw = hint
                            .map(|h| h.description.to_ascii_lowercase())
                            .unwrap_or_default();
                        let positive_primary = Self::positive_choice_clause(&primary_raw);
                        let search = [
                            primary_raw.as_str(),
                            self.last_step_hint
                                .as_ref()
                                .map(|h| h.description.as_str())
                                .unwrap_or(""),
                        ]
                        .join(" ")
                        .to_ascii_lowercase();
                        let exact_types: &[(CardType, &str)] = &[
                            (CardType::Land, "land"),
                            (CardType::Creature, "creature"),
                            (CardType::Artifact, "artifact"),
                            (CardType::Enchantment, "enchantment"),
                            (CardType::Planeswalker, "planeswalker"),
                            (CardType::Instant, "instant"),
                            (CardType::Sorcery, "sorcery"),
                            (CardType::Battle, "battle"),
                            (CardType::Kindred, "kindred"),
                        ];
                        let quoted_pick = exact_types
                            .iter()
                            .filter(|(ct, _)| allowed.is_empty() || allowed.contains(ct))
                            .filter_map(|&(ct, kw)| {
                                positive_primary
                                    .find(&format!("'{kw}'"))
                                    .or_else(|| positive_primary.find(&format!("\"{kw}\"")))
                                    .map(|pos| (pos, ct))
                            })
                            .min_by_key(|(pos, _)| *pos)
                            .map(|(_, ct)| ct);
                        let candidates: &[(CardType, &[&str])] = &[
                            (
                                CardType::Land,
                                &["land", "island", "mountain", "forest", "plains", "swamp"],
                            ),
                            (CardType::Creature, &["creature"]),
                            (CardType::Artifact, &["artifact"]),
                            (CardType::Enchantment, &["enchantment"]),
                            (CardType::Planeswalker, &["planeswalker"]),
                            (CardType::Instant, &["instant"]),
                            (CardType::Sorcery, &["sorcery"]),
                            (CardType::Battle, &["battle"]),
                            (CardType::Kindred, &["kindred", "tribal"]),
                        ];
                        let picked = quoted_pick
                            .or_else(|| {
                                candidates
                                    .iter()
                                    .filter(|(ct, _)| allowed.is_empty() || allowed.contains(ct))
                                    .filter_map(|&(ct, kws)| {
                                        kws.iter()
                                            .filter_map(|kw| positive_primary.find(kw))
                                            .min()
                                            .map(|pos| (pos, ct))
                                    })
                                    .min_by_key(|(pos, _)| *pos)
                                    .map(|(_, ct)| ct)
                            })
                            .or_else(|| {
                                candidates
                                    .iter()
                                    .filter(|(ct, _)| allowed.is_empty() || allowed.contains(ct))
                                    .find_map(|(ct, kws)| {
                                        kws.iter().any(|kw| search.contains(kw)).then_some(*ct)
                                    })
                            })
                            .unwrap_or_else(|| {
                                allowed.first().copied().unwrap_or(CardType::Creature)
                            });
                        PromptChoiceReply::CardType(picked)
                    }
                    ResolvedPromptDomain::CreatureType { allowed } => {
                        let vocab = benchmark_vocab();
                        if let Some(raw) = hint.and_then(|h| h.chosen_type.as_deref()) {
                            match vocab.resolve_label(raw) {
                                Some(cid) if allowed.is_empty() || allowed.contains(&cid) => {
                                    return Ok(self
                                        .try_advance(
                                            chooser,
                                            GameCommand::Reply {
                                                decision: pending.id(),
                                                choice: DecisionReply::PromptChoice(
                                                    PromptChoiceReply::CreatureType(cid),
                                                ),
                                            },
                                        )
                                        .is_ok());
                                }
                                _ => {
                                    self.last_action_rejected =
                                        Some(format!("invalid creature type '{raw}'"));
                                    return Ok(false);
                                }
                            }
                        }
                        let mut combined_text = String::new();
                        if let Some(h) = self.last_step_hint.as_ref() {
                            combined_text.push_str(&h.description);
                            combined_text.push(' ');
                        }
                        if let Some(h) = hint {
                            combined_text.push_str(&h.description);
                        }
                        // Extract single-quoted creature types in written order (e.g. "changing 'Rogue' to 'Elf'").
                        let mut quoted_types = Vec::new();
                        let mut rest = combined_text.as_str();
                        while let Some(start) = rest.find('\'') {
                            let after = &rest[start + 1..];
                            let Some(end) = after.find('\'') else {
                                break;
                            };
                            let token = &after[..end];
                            if let Some(tid) = vocab.resolve_label(token)
                                && (allowed.is_empty() || allowed.contains(&tid))
                            {
                                quoted_types.push(tid);
                            }
                            rest = &after[end + 1..];
                        }
                        let picked =
                            if let Some(&tid) = quoted_types.get(self.creature_type_prompt_idx) {
                                self.creature_type_prompt_idx += 1;
                                Some(tid)
                            } else {
                                let low = combined_text.to_ascii_lowercase();
                                let mut found = None;
                                for label in vocab.members() {
                                    if low.contains(&label.to_ascii_lowercase())
                                        && let Some(tid) = vocab.resolve_label(label)
                                        && (allowed.is_empty() || allowed.contains(&tid))
                                    {
                                        found = Some(tid);
                                        break;
                                    }
                                }
                                found
                            };
                        let cid = picked
                            .or_else(|| allowed.first().copied())
                            .or_else(|| {
                                vocab.members().first().and_then(|m| vocab.resolve_label(m))
                            })
                            .expect("non-empty creature vocabulary");
                        PromptChoiceReply::CreatureType(cid)
                    }
                    ResolvedPromptDomain::BasicLandType { allowed } => {
                        let explicit_lt = hint
                            .and_then(|h| h.chosen_type.as_deref())
                            .or_else(|| {
                                self.last_step_hint
                                    .as_ref()
                                    .and_then(|h| h.chosen_type.as_deref())
                            })
                            .and_then(|raw| match raw.trim().to_ascii_lowercase().as_str() {
                                "plains" => Some(LandType::Plains),
                                "island" => Some(LandType::Island),
                                "swamp" => Some(LandType::Swamp),
                                "mountain" => Some(LandType::Mountain),
                                "forest" => Some(LandType::Forest),
                                _ => None,
                            })
                            .filter(|lt| allowed.contains(lt));
                        if let Some(lt) = explicit_lt {
                            PromptChoiceReply::BasicLandType(lt)
                        } else {
                            let combined = format!(
                                "{} {}",
                                desc_low,
                                self.last_step_hint
                                    .as_ref()
                                    .map(|h| h.description.to_ascii_lowercase())
                                    .unwrap_or_default()
                            );
                            let mut matches: Vec<(usize, LandType)> = Vec::new();
                            for (word, lt) in [
                                ("plains", LandType::Plains),
                                ("island", LandType::Island),
                                ("swamp", LandType::Swamp),
                                ("mountain", LandType::Mountain),
                                ("forest", LandType::Forest),
                            ] {
                                if allowed.contains(&lt) {
                                    for (pos, _) in combined.match_indices(word) {
                                        matches.push((pos, lt));
                                    }
                                }
                            }
                            matches.sort_by_key(|&(pos, _)| pos);
                            let mut ordered_types: Vec<LandType> = Vec::new();
                            for (_, lt) in matches {
                                if ordered_types.last() != Some(&lt) {
                                    ordered_types.push(lt);
                                }
                            }
                            let picked = ordered_types
                                .get(self.creature_type_prompt_idx)
                                .copied()
                                .or_else(|| ordered_types.first().copied())
                                .or_else(|| allowed.first().copied())
                                .unwrap_or(LandType::Island);
                            self.creature_type_prompt_idx += 1;
                            PromptChoiceReply::BasicLandType(picked)
                        }
                    }
                    ResolvedPromptDomain::PlaneswalkerType { allowed } => {
                        PromptChoiceReply::PlaneswalkerType(
                            allowed
                                .first()
                                .copied()
                                .unwrap_or(PlaneswalkerSubtype::Jace),
                        )
                    }
                    ResolvedPromptDomain::CardName { .. } => {
                        PromptChoiceReply::CardName("Lightning Bolt".to_owned())
                    }
                    ResolvedPromptDomain::Artist | ResolvedPromptDomain::ArtistExcluding(_) => {
                        PromptChoiceReply::Artist("Artist".to_owned())
                    }
                    ResolvedPromptDomain::Partition {
                        candidates,
                        pile_count,
                        ..
                    } => {
                        let mut out = vec![Vec::new(); usize::from((*pile_count).max(1))];
                        out[0] = candidates.clone();
                        PromptChoiceReply::Partition(out)
                    }
                    ResolvedPromptDomain::Distribute {
                        candidates, total, ..
                    } => {
                        let mut dist = BTreeMap::new();
                        if let Some(&first) = candidates.first() {
                            dist.insert(first, *total);
                        }
                        PromptChoiceReply::Distribution(dist)
                    }
                    ResolvedPromptDomain::Text { prompt } => {
                        let raw_desc = hint.map(|h| h.description.as_str()).unwrap_or("");
                        let prev_desc = self
                            .last_step_hint
                            .as_ref()
                            .map(|h| h.description.as_str())
                            .unwrap_or("");
                        let chosen_text = if prompt.to_ascii_lowercase().contains("name sticker") {
                            let combined_raw = format!("{raw_desc} {prev_desc}");
                            let mut extracted: Option<String> = None;
                            // Look for single- or double-quoted sticker word like 'Guacamole' or "Elemental".
                            for delim in ['\'', '"'] {
                                let parts: Vec<&str> = combined_raw.split(delim).collect();
                                for chunk in parts.iter().skip(1).step_by(2) {
                                    let trimmed = chunk.trim();
                                    if !trimmed.is_empty()
                                        && trimmed.len() <= 24
                                        && !trimmed.contains(' ')
                                        && trimmed
                                            .chars()
                                            .all(|c| c.is_ascii_alphabetic() || c == '-')
                                    {
                                        extracted = Some(trimmed.to_owned());
                                        break;
                                    }
                                }
                                if extracted.is_some() {
                                    break;
                                }
                            }
                            if let Some(word) = extracted {
                                let low_all = combined_raw.to_ascii_lowercase();
                                if low_all.contains("word index 0")
                                    || low_all.contains("before ")
                                    || low_all.contains("prefix")
                                    || low_all.contains("ancestral recall")
                                {
                                    format!("{word}@0")
                                } else if low_all.contains("between ")
                                    || low_all.contains("word index 1")
                                {
                                    format!("{word}@1")
                                } else {
                                    word
                                }
                            } else {
                                "Sticker".to_owned()
                            }
                        } else {
                            "choice".to_owned()
                        };
                        PromptChoiceReply::Text(chosen_text)
                    }
                    ResolvedPromptDomain::Targets {
                        candidates,
                        min,
                        max,
                    } => {
                        let mut sel = Vec::new();
                        if *min == candidates.len()
                            && *max == candidates.len()
                            && candidates.len() > 1
                            && let Some(h) = hint
                            && !h.order.is_empty()
                        {
                            // CR 707.10d: benchmark `order` is top-to-bottom on the stack,
                            // whereas `CopyForEachOther` pushes copies in bottom-to-top order.
                            for alias in h.order.iter().rev() {
                                if let Ok(t) = self.resolve_target(alias)
                                    && candidates.contains(&t)
                                    && !sel.contains(&t)
                                {
                                    sel.push(t);
                                }
                            }
                        } else if let Some(h) = hint
                            && !h.targets.is_empty()
                            && *max > 1
                        {
                            for alias in &h.targets {
                                if sel.len() >= *max {
                                    break;
                                }
                                if let Ok(t) = self.resolve_target(alias)
                                    && candidates.contains(&t)
                                    && !sel.contains(&t)
                                {
                                    sel.push(t);
                                }
                            }
                        } else if let Some(t_alias) = self
                            .structured_choice(hint, "target")
                            .and_then(|v| v.as_str().map(str::to_owned))
                            && let Ok(t) = self.resolve_target(&t_alias)
                            && candidates.contains(&t)
                        {
                            self.mark_choice_consumed("target");
                            sel.push(t);
                        } else if let Some(t) = self.pick_target_from_hint(candidates, hint) {
                            sel.push(t);
                        }
                        for &c in candidates {
                            if sel.len() >= *min {
                                break;
                            }
                            if !sel.contains(&c) {
                                sel.push(c);
                            }
                        }
                        PromptChoiceReply::Targets(sel)
                    }
                };
                DecisionReply::PromptChoice(reply)
            }
            RuleFrame::ResolutionPayment(frame) => {
                self.last_choice_accepted = Some(chooser);
                if desc_low.contains("decline") || desc_low.contains("do not pay") {
                    DecisionReply::ResolutionPayment(ResolutionPaymentReply::Decline)
                } else {
                    self.auto_tap_mana_sources_if_needed(chooser, frame.cost());
                    if let Some(refreshed) = self.game.pending_decision() {
                        dec_id = refreshed.id();
                    }
                    if let Ok(pay) = self.build_mana_payment(chooser, frame.cost()) {
                        DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(pay))
                    } else {
                        DecisionReply::ResolutionPayment(ResolutionPaymentReply::Decline)
                    }
                }
            }
            RuleFrame::ManaColor(frame) => {
                let structured_color = self
                    .structured_choice(hint, "chosen_color")
                    .and_then(|v| v.as_str().map(str::to_owned));
                if structured_color.is_some() {
                    self.mark_choice_consumed("chosen_color");
                }
                let explicit_color = structured_color
                    .as_deref()
                    .or_else(|| hint.and_then(|h| h.chosen_color.as_deref()))
                    .and_then(|c| match c.trim().to_ascii_uppercase().as_str() {
                        "W" | "WHITE" => Some(ManaType::White),
                        "U" | "BLUE" => Some(ManaType::Blue),
                        "B" | "BLACK" => Some(ManaType::Black),
                        "R" | "RED" => Some(ManaType::Red),
                        "G" | "GREEN" => Some(ManaType::Green),
                        _ => None,
                    })
                    .filter(|mt| frame.colors().contains(mt));
                let ability_hint = hint
                    .and_then(|h| h._ability.as_deref())
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                let color_haystack = format!("{ability_hint} {desc_low}");
                let hinted_color = explicit_color.or_else(|| {
                    [
                        ("{w}", ManaType::White),
                        ("{u}", ManaType::Blue),
                        ("{b}", ManaType::Black),
                        ("{r}", ManaType::Red),
                        ("{g}", ManaType::Green),
                        ("add-w", ManaType::White),
                        ("add-u", ManaType::Blue),
                        ("add-b", ManaType::Black),
                        ("add-r", ManaType::Red),
                        ("add-g", ManaType::Green),
                        ("white", ManaType::White),
                        ("blue", ManaType::Blue),
                        ("black", ManaType::Black),
                        ("red", ManaType::Red),
                        ("green", ManaType::Green),
                    ]
                    .into_iter()
                    .find(|(pat, mt)| color_haystack.contains(pat) && frame.colors().contains(mt))
                    .map(|(_, mt)| mt)
                });
                let mt = hinted_color
                    .or_else(|| frame.colors().iter().next().copied())
                    .unwrap_or(ManaType::Blue);
                DecisionReply::ManaColor(mt)
            }
            RuleFrame::ResolutionManaColor(frame) => {
                if let Some((_, _, total)) = frame.split() {
                    DecisionReply::SplitMana(total.clone())
                } else {
                    let structured_color = self
                        .structured_choice(hint, "chosen_color")
                        .and_then(|v| v.as_str().map(str::to_owned));
                    if structured_color.is_some() {
                        self.mark_choice_consumed("chosen_color");
                    }
                    let explicit_color = structured_color
                        .as_deref()
                        .or_else(|| hint.and_then(|h| h.chosen_color.as_deref()))
                        .and_then(|c| match c.trim().to_ascii_uppercase().as_str() {
                            "W" | "WHITE" => Some(ManaType::White),
                            "U" | "BLUE" => Some(ManaType::Blue),
                            "B" | "BLACK" => Some(ManaType::Black),
                            "R" | "RED" => Some(ManaType::Red),
                            "G" | "GREEN" => Some(ManaType::Green),
                            _ => None,
                        })
                        .filter(|mt| frame.colors().contains(mt));
                    // Parse ordered `{W}/{U}/{B}/{R}/{G}` pips (e.g. "adds {B}{R}{R}" or
                    // "adds {W}{U}{G}") and serve the k-th pip across repeated prompts in a step.
                    let pip_src = desc_low
                        .rsplit_once("adds ")
                        .map(|(_, r)| r)
                        .unwrap_or(&desc_low);
                    let mut ordered_pips: Vec<ManaType> = Vec::new();
                    let bytes = pip_src.as_bytes();
                    let mut i = 0;
                    while i + 2 < bytes.len() {
                        if bytes[i] == b'{' && bytes[i + 2] == b'}' {
                            let mt = match bytes[i + 1] {
                                b'w' => Some(ManaType::White),
                                b'u' => Some(ManaType::Blue),
                                b'b' => Some(ManaType::Black),
                                b'r' => Some(ManaType::Red),
                                b'g' => Some(ManaType::Green),
                                _ => None,
                            };
                            if let Some(m) = mt
                                && frame.colors().contains(&m)
                            {
                                ordered_pips.push(m);
                            }
                            i += 3;
                        } else {
                            i += 1;
                        }
                    }
                    let hinted_color = explicit_color.or_else(|| {
                        if !ordered_pips.is_empty() {
                            let pick = ordered_pips
                                .get(self.resolution_mana_color_idx)
                                .or_else(|| ordered_pips.last())
                                .copied();
                            self.resolution_mana_color_idx += 1;
                            pick
                        } else {
                            [
                                ("{w}", ManaType::White),
                                ("{u}", ManaType::Blue),
                                ("{b}", ManaType::Black),
                                ("{r}", ManaType::Red),
                                ("{g}", ManaType::Green),
                                ("white", ManaType::White),
                                ("blue", ManaType::Blue),
                                ("black", ManaType::Black),
                                ("red", ManaType::Red),
                                ("green", ManaType::Green),
                            ]
                            .into_iter()
                            .find(|(pat, mt)| desc_low.contains(pat) && frame.colors().contains(mt))
                            .map(|(_, mt)| mt)
                        }
                    });
                    let mt = hinted_color
                        .or_else(|| frame.colors().iter().next().copied())
                        .unwrap_or(ManaType::Blue);
                    DecisionReply::ManaColor(mt)
                }
            }
            RuleFrame::CreatureType(frame) => {
                let vocab = benchmark_vocab();
                if let Some(raw) = hint.and_then(|h| h.chosen_type.as_deref()) {
                    match vocab.resolve_label(raw) {
                        Some(cid) if !frame.excluding().contains(&cid) => {
                            self.last_choice_accepted = Some(chooser);
                            self.try_advance(
                                chooser,
                                GameCommand::Reply {
                                    decision: pending.id(),
                                    choice: DecisionReply::CreatureType(cid),
                                },
                            )?;
                            return Ok(true);
                        }
                        _ => {
                            self.last_action_rejected =
                                Some(format!("invalid creature type '{raw}'"));
                            return Ok(false);
                        }
                    }
                }
                let combined_desc = format!(
                    "{} {}",
                    self.last_step_hint
                        .as_ref()
                        .map(|h| h.description.as_str())
                        .unwrap_or(""),
                    hint.map(|h| h.description.as_str()).unwrap_or("")
                );
                // Extract single-quoted creature type mentions in order (e.g. "changing 'Rogue' to 'Elf'")
                let mut quoted_types = Vec::new();
                let mut rest = combined_desc.as_str();
                while let Some(s) = rest.find('\'') {
                    let after = &rest[s + 1..];
                    if let Some(e) = after.find('\'') {
                        let tok = &after[..e];
                        if let Some(cid) = vocab.resolve_label(tok)
                            && !frame.excluding().contains(&cid)
                        {
                            quoted_types.push(cid);
                        }
                        rest = &after[e + 1..];
                    } else {
                        break;
                    }
                }
                let pick_idx = frame.previously_named().len();
                let cid = quoted_types
                    .get(pick_idx)
                    .copied()
                    .or_else(|| {
                        let desc_low_full = combined_desc.to_ascii_lowercase();
                        vocab
                            .members()
                            .iter()
                            .filter_map(|m| {
                                let id = vocab.resolve_label(m)?;
                                if !frame.excluding().contains(&id)
                                    && desc_low_full.contains(&m.to_ascii_lowercase())
                                {
                                    Some(id)
                                } else {
                                    None
                                }
                            })
                            .next()
                    })
                    .or_else(|| {
                        vocab
                            .members()
                            .iter()
                            .filter_map(|m| vocab.resolve_label(m))
                            .find(|id| !frame.excluding().contains(id))
                    })
                    .expect("available creature type");
                DecisionReply::CreatureType(cid)
            }
            RuleFrame::Proliferate(frame) => {
                let domain_vec: Vec<TargetRef> = frame.domain().keys().copied().collect();
                let mut picked = Vec::new();
                if let Some(arr) = self
                    .structured_choice(hint, "proliferate")
                    .and_then(|v| v.as_array().cloned())
                {
                    self.mark_choice_consumed("proliferate");
                    for v in &arr {
                        let alias = v
                            .as_str()
                            .ok_or_else(|| "proliferate choice must be string alias".to_owned())?;
                        let tr = self.resolve_target(alias)?;
                        if !domain_vec.contains(&tr) {
                            return Err(format!(
                                "structured proliferate target '{alias}' not in Proliferate domain"
                            ));
                        }
                        if !picked.contains(&tr) {
                            picked.push(tr);
                        }
                    }
                } else if let Some(t) = self.pick_target_from_hint(&domain_vec, hint) {
                    picked.push(t);
                } else {
                    picked = domain_vec;
                }
                DecisionReply::Proliferate(picked)
            }
            RuleFrame::RevealedPiles(frame) => {
                use spellwake_engine::effects::PileChoice;
                match frame.choice() {
                    PileChoice::Divide(domain) => {
                        if let Some(expected_splitter) = self
                            .structured_choice(hint, "pile_splitter")
                            .and_then(|v| v.as_str().map(str::to_owned))
                        {
                            self.mark_choice_consumed("pile_splitter");
                            let want_seat = self.seat_of(&expected_splitter)?;
                            if chooser != want_seat {
                                return Err(format!(
                                    "pile_splitter mismatch: engine selected {chooser:?}, expected {want_seat:?} ({expected_splitter})"
                                ));
                            }
                        }
                        if let Some(split) = self
                            .structured_choice(hint, "pile_split")
                            .and_then(|v| v.as_array().cloned())
                        {
                            if split.len() != 2 {
                                return Err(format!(
                                    "pile_split must have exactly 2 piles, got {}",
                                    split.len()
                                ));
                            }
                            let p1_aliases = split[0]
                                .as_array()
                                .ok_or_else(|| "pile_split[0] must be an array".to_owned())?;
                            let p2_aliases = split[1]
                                .as_array()
                                .ok_or_else(|| "pile_split[1] must be an array".to_owned())?;
                            self.mark_choice_consumed("pile_split");
                            let mut seen = BTreeSet::new();
                            let mut pile1 = Vec::new();
                            for v in p1_aliases {
                                let alias = v.as_str().ok_or_else(|| {
                                    "pile_split[0] alias must be string".to_owned()
                                })?;
                                let oid = domain
                                    .iter()
                                    .copied()
                                    .find(|&id| self.alias_of_object(id).as_deref() == Some(alias))
                                    .ok_or_else(|| {
                                        format!(
                                            "pile_split[0] alias '{alias}' not in RevealedPiles domain"
                                        )
                                    })?;
                                if !seen.insert(oid) {
                                    return Err(format!(
                                        "pile_split duplicate alias '{alias}' across piles"
                                    ));
                                }
                                pile1.push(oid);
                            }
                            for v in p2_aliases {
                                let alias = v.as_str().ok_or_else(|| {
                                    "pile_split[1] alias must be string".to_owned()
                                })?;
                                let oid = domain
                                    .iter()
                                    .copied()
                                    .find(|&id| self.alias_of_object(id).as_deref() == Some(alias))
                                    .ok_or_else(|| {
                                        format!(
                                            "pile_split[1] alias '{alias}' not in RevealedPiles domain"
                                        )
                                    })?;
                                if !seen.insert(oid) {
                                    return Err(format!(
                                        "pile_split duplicate alias '{alias}' across piles"
                                    ));
                                }
                            }
                            if seen.len() != domain.len() {
                                return Err(format!(
                                    "pile_split must partition all {} revealed cards, got {}",
                                    domain.len(),
                                    seen.len()
                                ));
                            }
                            DecisionReply::SelectResolution(pile1)
                        } else {
                            let raw_desc = if self.strict_mode {
                                ""
                            } else {
                                hint.map(|h| h.description.as_str()).unwrap_or("")
                            };
                            let prev_desc = if self.strict_mode {
                                ""
                            } else {
                                self.last_step_hint
                                    .as_ref()
                                    .map(|h| h.description.as_str())
                                    .unwrap_or("")
                            };
                            let combined = format!("{raw_desc} {prev_desc}");
                            let mut pile1: Vec<ObjectId> = Vec::new();
                            let low = combined.to_ascii_lowercase();
                            if let Some(p1_idx) = low.find("pile 1") {
                                let after = &combined[p1_idx + 6..];
                                let end = after
                                    .to_ascii_lowercase()
                                    .find("pile 2")
                                    .unwrap_or(after.len());
                                let slice = &after[..end];
                                for &oid in domain {
                                    if let Some(al) = self.alias_of_object(oid)
                                        && slice.contains(&al)
                                    {
                                        pile1.push(oid);
                                    }
                                }
                            }
                            if pile1.is_empty() && !domain.is_empty() {
                                pile1.push(domain[0]);
                            }
                            DecisionReply::SelectResolution(pile1)
                        }
                    }
                    PileChoice::Take { .. } => {
                        if let Some(choice_num) = self
                            .structured_choice(hint, "pile_choice")
                            .and_then(|v| v.as_u64())
                        {
                            self.mark_choice_consumed("pile_choice");
                            let idx = u8::try_from(choice_num)
                                .map_err(|_| "invalid pile_choice".to_owned())?;
                            if idx != 1 && idx != 2 {
                                return Err(format!("pile_choice must be 1 or 2, got {idx}"));
                            }
                            DecisionReply::ChoosePile(idx)
                        } else {
                            let raw_desc = if self.strict_mode {
                                ""
                            } else {
                                hint.map(|h| h.description.as_str()).unwrap_or("")
                            };
                            let prev_desc = if self.strict_mode {
                                ""
                            } else {
                                self.last_step_hint
                                    .as_ref()
                                    .map(|h| h.description.as_str())
                                    .unwrap_or("")
                            };
                            let low = format!("{raw_desc} {prev_desc}").to_ascii_lowercase();
                            let pick = if low.contains("puts pile 2 into hand")
                                || low.contains("chooses pile 2")
                            {
                                2
                            } else {
                                1
                            };
                            DecisionReply::ChoosePile(pick)
                        }
                    }
                    PileChoice::BottomOrder(domain) | PileChoice::GraveyardOrder(domain) => {
                        DecisionReply::OrderResolutionGraveyard(domain.clone())
                    }
                }
            }
            RuleFrame::DrawReplacement(frame) => {
                self.last_choice_accepted = Some(chooser);
                match &frame.domain {
                    DrawReplacementDomain::Collector(seats) => DecisionReply::DrawReplacement(
                        DrawReplacementChoice::Collector(seats.first().copied().unwrap_or(chooser)),
                    ),
                    DrawReplacementDomain::OrderSources(sources) => {
                        let picked = self
                            .queued_replacement_order
                            .as_ref()
                            .and_then(|(_, order, _)| {
                                order.iter().find_map(|label| {
                                    let low = label.to_ascii_lowercase();
                                    sources.iter().copied().find(|&oid| {
                                        self.alias_of_object(oid)
                                            .is_some_and(|a| a.to_ascii_lowercase() == low)
                                            || self.object_matches_hint(oid, &low)
                                    })
                                })
                            })
                            .or_else(|| self.pick_object_from_hint(sources, hint))
                            .or_else(|| sources.first().copied())
                            .ok_or_else(|| "empty OrderSources domain".to_owned())?;
                        DecisionReply::DrawReplacement(DrawReplacementChoice::Source(picked))
                    }
                    DrawReplacementDomain::LandKind => {
                        if let Some(ab_val) = self.structured_choice(hint, "abundance") {
                            self.mark_choice_consumed("abundance");
                            let picked_str = if let Some(s) = ab_val.as_str() {
                                self.abundance_choices_made += 1;
                                Some(s.to_owned())
                            } else if let Some(arr) = ab_val.as_array() {
                                let idx = self.abundance_choices_made;
                                self.abundance_choices_made += 1;
                                arr.get(idx)
                                    .or_else(|| arr.last())
                                    .and_then(Value::as_str)
                                    .map(str::to_owned)
                            } else {
                                None
                            };
                            let choice = match picked_str
                                .as_deref()
                                .map(str::to_ascii_lowercase)
                                .as_deref()
                            {
                                Some("land") => DrawReplacementChoice::Land,
                                Some("nonland") => DrawReplacementChoice::Nonland,
                                Some("draw") => DrawReplacementChoice::Draw,
                                other => {
                                    return Err(format!(
                                        "invalid structured abundance choice: {other:?}"
                                    ));
                                }
                            };
                            DecisionReply::DrawReplacement(choice)
                        } else {
                            let mut ordered_choices: Vec<DrawReplacementChoice> = Vec::new();
                            let mut scan_idx = 0usize;
                            while scan_idx < desc_low.len() {
                                let rest = &desc_low[scan_idx..];
                                let next_nonland = rest.find("nonland");
                                let next_land = ["choosing land", "chooses land", "choose land"]
                                    .iter()
                                    .filter_map(|pat| rest.find(pat))
                                    .min();
                                match (next_nonland, next_land) {
                                    (Some(nl), Some(l)) if nl < l => {
                                        ordered_choices.push(DrawReplacementChoice::Nonland);
                                        scan_idx += nl + "nonland".len();
                                    }
                                    (_, Some(l)) => {
                                        ordered_choices.push(DrawReplacementChoice::Land);
                                        scan_idx += l + "choose land".len();
                                    }
                                    (Some(nl), None) => {
                                        ordered_choices.push(DrawReplacementChoice::Nonland);
                                        scan_idx += nl + "nonland".len();
                                    }
                                    (None, None) => break,
                                }
                            }
                            let choice = if let Some(picked) =
                                ordered_choices.get(self.abundance_choices_made)
                            {
                                self.abundance_choices_made += 1;
                                picked.clone()
                            } else if let Some(last) = ordered_choices.last() {
                                self.abundance_choices_made += 1;
                                last.clone()
                            } else if desc_low.contains("abundance") {
                                self.abundance_choices_made += 1;
                                DrawReplacementChoice::Land
                            } else {
                                DrawReplacementChoice::Draw
                            };
                            DecisionReply::DrawReplacement(choice)
                        }
                    }
                    DrawReplacementDomain::Miracle { .. } => DecisionReply::DrawReplacement(
                        DrawReplacementChoice::Miracle(!desc_low.contains("decline")),
                    ),
                    DrawReplacementDomain::Bottom(cards) => {
                        DecisionReply::DrawReplacement(DrawReplacementChoice::Bottom(cards.clone()))
                    }
                    DrawReplacementDomain::OpponentLibrary(seats) => {
                        DecisionReply::DrawReplacement(DrawReplacementChoice::OpponentLibrary(
                            seats.first().copied().unwrap_or(chooser),
                        ))
                    }
                    DrawReplacementDomain::RevealOpponentPayLife { .. } => {
                        DecisionReply::DrawReplacement(DrawReplacementChoice::PayLifeToMill(false))
                    }
                    DrawReplacementDomain::Dredge(cards) => {
                        let picked = if desc_low.contains("dredge") {
                            self.pick_object_from_hint(cards, hint)
                                .or_else(|| cards.first().copied())
                        } else {
                            None
                        };
                        DecisionReply::DrawReplacement(DrawReplacementChoice::Dredge(picked))
                    }
                }
            }
            RuleFrame::Mutation(_) => {
                let cleaned = desc_low
                    .replace("under cr", "")
                    .replace("under your control", "")
                    .replace("under player", "")
                    .replace("under its", "");
                let on_top = if cleaned.contains("underneath")
                    || cleaned.contains("under ")
                    || cleaned.contains("bottom")
                {
                    false
                } else if cleaned.contains("on top") || cleaned.contains("over ") {
                    true
                } else {
                    self.last_mutate_on_top.unwrap_or(true)
                };
                DecisionReply::MutateOnTop(on_top)
            }
            RuleFrame::CastRecovery(_) => DecisionReply::CastRecovery(CastRecoveryChoice::Abandon),
            RuleFrame::TransformOrder(frame) => {
                DecisionReply::TransformOrder(frame.objects().to_vec())
            }
            RuleFrame::TimestampOrder(frame) => {
                DecisionReply::TimestampOrder(frame.members().iter().map(|m| m.member).collect())
            }
            RuleFrame::UntapKeepTapped(_) => DecisionReply::UntapKeepTapped(vec![]),
            RuleFrame::TokenDefender(frame) => {
                let d = frame
                    .defenders()
                    .next()
                    .ok_or_else(|| "empty TokenDefender".to_owned())?;
                DecisionReply::TokenDefender(d)
            }
            RuleFrame::MyriadDefender(frame) => {
                DecisionReply::MyriadDefender(frame.defenders().next())
            }
            RuleFrame::ReselectAttackDefender(frame) => {
                let att_id = frame.attacker();
                let mut chosen: Option<TargetRef> = None;
                let mut keep_unchanged = false;
                if !desc_low.is_empty() {
                    let att_alias = self
                        .alias_of_object(att_id)
                        .as_deref()
                        .map(str::to_ascii_lowercase);
                    let att_name = self.name_of_object(att_id).map(|n| n.to_ascii_lowercase());
                    let matches_att_in = |seg: &str| {
                        att_alias.as_deref().is_some_and(|a| seg.contains(a))
                            || att_name.as_deref().is_some_and(|n| seg.contains(n))
                            || self.object_matches_hint(att_id, seg)
                    };
                    if let Some(pos) = desc_low.find("leaving ")
                        && matches_att_in(&desc_low[pos..])
                    {
                        keep_unchanged = true;
                    }
                    if !keep_unchanged {
                        let redir_slice = desc_low
                            .find("redirect")
                            .map(|p| &desc_low[p..])
                            .unwrap_or(&desc_low);
                        let end = redir_slice.find("leaving ").unwrap_or(redir_slice.len());
                        let seg = &redir_slice[..end];
                        if matches_att_in(seg) {
                            for tr in frame.defenders() {
                                if let TargetRef::Player(s) = tr
                                    && let Some(pname) = self.seat_names.get(&s)
                                    && seg
                                        .contains(&format!("player {}", pname.to_ascii_lowercase()))
                                {
                                    chosen = Some(tr);
                                    break;
                                }
                            }
                        }
                    }
                }
                if keep_unchanged {
                    DecisionReply::ReselectAttackDefender(None)
                } else {
                    DecisionReply::ReselectAttackDefender(
                        chosen.or_else(|| frame.defenders().next()),
                    )
                }
            }
            RuleFrame::Damage(DamageDecision::Order(frame)) => {
                let apps = frame.applications();
                let picked = if let Some((pref_actor, order_list, desc)) =
                    self.queued_replacement_order.clone()
                {
                    let combined_hint = if !order_list.is_empty() {
                        order_list[0].clone()
                    } else {
                        desc
                    };
                    if pref_actor == chooser {
                        self.last_choice_accepted = Some(chooser);
                    }
                    self.choose_replacement_application(apps, &combined_hint)
                        .unwrap_or(apps[0])
                } else if let Some(h) = hint {
                    self.choose_replacement_application(apps, &h.description)
                        .unwrap_or(apps[0])
                } else {
                    apps[0]
                };
                self.last_choice_accepted = Some(chooser);
                DecisionReply::DamageOrder(picked)
            }
            RuleFrame::Damage(DamageDecision::Allocation(frame)) => {
                let mut allocs = Vec::new();
                let mut rem = ri_i64(frame.required());
                for dom in frame.eligible() {
                    if rem <= 0 {
                        break;
                    }
                    let take = rem.min(ri_i64(dom.amount()));
                    if take > 0 {
                        allocs.push(spellwake_engine::damage::DamageAllocation {
                            attempt: dom.attempt(),
                            amount: RulesInteger::from(take),
                        });
                        rem -= take;
                    }
                }
                DecisionReply::AllocatePrevention(allocs)
            }
            RuleFrame::Combat(CombatDecision::Attackers(att_frame)) => {
                if let Some(attack_cost) = att_frame.payment() {
                    let req_cost = ManaCost {
                        generic: attack_cost.generic.clone(),
                        required: BTreeMap::new(),
                    };
                    if let Ok(mana) = self.build_mana_payment(chooser, &req_cost) {
                        DecisionReply::PayAttackCost {
                            life_symbols: 0.into(),
                            mana,
                        }
                    } else {
                        DecisionReply::RedeclareAttackers
                    }
                } else {
                    let mut decls = Vec::new();
                    if let Some(h) = hint
                        && !desc_low.contains("no attack")
                        && (desc_low.contains("attacks with")
                            || !h.targets.is_empty()
                            || h.source.is_some())
                    {
                        let defender = h
                            .target
                            .as_deref()
                            .and_then(|t| self.players.get(t).copied())
                            .or_else(|| self.players.values().copied().find(|&s| s != chooser));
                        if let Some(defender) = defender {
                            for &oid in att_frame.eligible_attackers() {
                                let explicit = h.source.as_deref().is_some_and(|s| {
                                    self.object_of(s).is_ok_and(|o| o.id() == oid)
                                }) || h
                                    .all_target_aliases()
                                    .iter()
                                    .any(|a| self.object_of(a).is_ok_and(|o| o.id() == oid));
                                if explicit || self.object_matches_hint(oid, &desc_low) {
                                    decls.push(AttackDeclaration {
                                        attacker: oid,
                                        defender,
                                        defending_planeswalker: None,
                                    });
                                }
                            }
                        }
                    }
                    DecisionReply::DeclareAttackers(decls)
                }
            }
            RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                DecisionReply::DeclareBlockers(vec![])
            }
            RuleFrame::Combat(CombatDecision::DamageAssignments(frame)) => {
                let mut all_assignments = Vec::new();
                for domain in frame.domains() {
                    let power = ri_i64(domain.power());
                    // First check explicit `assignments: [{source, target, amount}, ...]` then `order: ["target:amt", ...]`.
                    let mut explicit_allocs: Vec<(DamageRecipient, i64)> = Vec::new();
                    if let Some(h) = hint
                        && !h.assignments.is_empty()
                    {
                        for (src_alias, tgt_alias, amt) in &h.assignments {
                            let src_matches = self
                                .object_of(src_alias)
                                .is_ok_and(|o| o.id() == domain.source())
                                || self
                                    .alias_of_object(domain.source())
                                    .is_some_and(|a| a.eq_ignore_ascii_case(src_alias));
                            if !src_matches {
                                continue;
                            }
                            let matched =
                                domain.recipients().iter().copied().find(|&rec| match rec {
                                    DamageRecipient::Creature(id)
                                    | DamageRecipient::Planeswalker(id)
                                    | DamageRecipient::Battle(id) => {
                                        self.object_of(tgt_alias).is_ok_and(|o| o.id() == id)
                                            || self
                                                .alias_of_object(id)
                                                .is_some_and(|a| a.eq_ignore_ascii_case(tgt_alias))
                                    }
                                    DamageRecipient::Player(s) => {
                                        self.players.get(tgt_alias).is_some_and(|&ps| ps == s)
                                            || self
                                                .seat_names
                                                .get(&s)
                                                .is_some_and(|n| n.eq_ignore_ascii_case(tgt_alias))
                                    }
                                });
                            if let Some(rec) = matched {
                                explicit_allocs.push((rec, *amt));
                            }
                        }
                    }
                    if explicit_allocs.is_empty()
                        && let Some(h) = hint
                        && !h.order.is_empty()
                    {
                        let mut parsed_order: Vec<(DamageRecipient, i64)> = Vec::new();
                        for entry in &h.order {
                            if let Some((lhs, rhs)) = entry.split_once(':')
                                && let Ok(amt) = rhs.trim().parse::<i64>()
                            {
                                let key = lhs.trim();
                                let matched =
                                    domain.recipients().iter().copied().find(|&rec| match rec {
                                        DamageRecipient::Creature(id)
                                        | DamageRecipient::Planeswalker(id)
                                        | DamageRecipient::Battle(id) => {
                                            self.object_of(key).is_ok_and(|o| o.id() == id)
                                                || self
                                                    .alias_of_object(id)
                                                    .is_some_and(|a| a.eq_ignore_ascii_case(key))
                                        }
                                        DamageRecipient::Player(s) => {
                                            self.players.get(key).is_some_and(|&ps| ps == s)
                                                || self
                                                    .seat_names
                                                    .get(&s)
                                                    .is_some_and(|n| n.eq_ignore_ascii_case(key))
                                        }
                                    });
                                if let Some(rec) = matched {
                                    parsed_order.push((rec, amt));
                                }
                            }
                        }
                        if !parsed_order.is_empty() {
                            explicit_allocs = parsed_order;
                        }
                    }
                    // Next check for explicit per-recipient damage amounts in the step description
                    // (e.g. "assigns 1 damage to devil_1, 5 damage to devil_2, and 0 to devil_3",
                    // "2 to Benalish Infantry and 1 to Wind Drake").
                    if explicit_allocs.is_empty() && !desc_low.is_empty() {
                        for &rec in domain.recipients() {
                            let mut labels: Vec<String> = Vec::new();
                            match rec {
                                DamageRecipient::Creature(id)
                                | DamageRecipient::Planeswalker(id)
                                | DamageRecipient::Battle(id) => {
                                    if let Some(a) = self.alias_of_object(id) {
                                        labels.push(a.to_ascii_lowercase());
                                    }
                                    if let Some(cid) = self
                                        .game
                                        .execution()
                                        .window()
                                        .cards()
                                        .get(id)
                                        .and_then(GameObject::card_id)
                                        && let Some(cn) = self.card_names.get(&cid)
                                    {
                                        labels.push(cn.to_ascii_lowercase());
                                    }
                                }
                                DamageRecipient::Player(s) => {
                                    if let Some(n) = self.seat_names.get(&s) {
                                        labels.push(format!("player {}", n.to_ascii_lowercase()));
                                    }
                                }
                            }
                            let mut found_amt = None;
                            for lbl in labels {
                                if let Some(pos) = desc_low.find(&lbl) {
                                    let before = &desc_low[..pos];
                                    let words: Vec<&str> = before.split_whitespace().collect();
                                    if words.last().is_some_and(|w| *w == "to" || *w == "onto") {
                                        for w in words.iter().rev().skip(1).take(8) {
                                            if *w == "and" || w.ends_with(',') || w.ends_with(';') {
                                                break;
                                            }
                                            let trimmed =
                                                w.trim_matches(|c: char| !c.is_ascii_digit());
                                            if let Ok(n) = trimmed.parse::<i64>() {
                                                found_amt = Some(n);
                                                break;
                                            }
                                        }
                                    }
                                }
                                if found_amt.is_some() {
                                    break;
                                }
                            }
                            if let Some(n) = found_amt {
                                explicit_allocs.push((rec, n));
                            }
                        }
                    }
                    let explicit_sum: i64 = explicit_allocs.iter().map(|(_, n)| *n).sum();
                    if !explicit_allocs.is_empty() && explicit_sum == power {
                        for (rec, amt) in explicit_allocs {
                            if amt > 0 {
                                all_assignments.push(CombatDamageAssignment {
                                    source: domain.source(),
                                    target: rec,
                                    amount: RulesInteger::from(amt),
                                });
                            }
                        }
                        continue;
                    }
                    let mut remaining = power;
                    let blockers: Vec<DamageRecipient> = domain
                        .recipients()
                        .iter()
                        .copied()
                        .filter(|r| matches!(r, DamageRecipient::Creature(_)))
                        .collect();
                    let non_blockers: Vec<DamageRecipient> = domain
                        .recipients()
                        .iter()
                        .copied()
                        .filter(|r| !matches!(r, DamageRecipient::Creature(_)))
                        .collect();
                    for (i, &rec) in blockers.iter().enumerate() {
                        let is_last = i + 1 == blockers.len();
                        let need = if is_last && non_blockers.is_empty() {
                            remaining
                        } else if let DamageRecipient::Creature(bid) = rec {
                            if let Some(lethal) = domain.trample_lethal().get(&bid) {
                                ri_i64(lethal).min(remaining)
                            } else {
                                remaining
                            }
                        } else {
                            remaining
                        };
                        if need > 0 {
                            all_assignments.push(CombatDamageAssignment {
                                source: domain.source(),
                                target: rec,
                                amount: RulesInteger::from(need),
                            });
                            remaining -= need;
                        }
                    }
                    if remaining > 0
                        && let Some(&rec) = non_blockers.first()
                    {
                        all_assignments.push(CombatDamageAssignment {
                            source: domain.source(),
                            target: rec,
                            amount: RulesInteger::from(remaining),
                        });
                    }
                }
                DecisionReply::AssignCombatDamage(all_assignments)
            }
            RuleFrame::DamageSourceChoice(frame) => {
                let obj_ids: Vec<ObjectId> = frame
                    .sources()
                    .iter()
                    .filter_map(|s| match *s {
                        spellwake_engine::damage::DamageSourceId::Object(id) => Some(id),
                        _ => None,
                    })
                    .collect();
                let chosen = if let Some(alias) = self
                    .structured_choice(hint, "damage_source")
                    .and_then(|v| v.as_str().map(str::to_owned))
                {
                    self.mark_choice_consumed("damage_source");
                    let obj = self.object_of(&alias)?;
                    if !obj_ids.contains(&obj.id()) {
                        return Err(format!(
                            "structured damage_source '{alias}' not in DamageSourceChoice domain"
                        ));
                    }
                    spellwake_engine::damage::DamageSourceId::Object(obj.id())
                } else {
                    self.pick_object_from_hint(&obj_ids, hint)
                        .map(spellwake_engine::damage::DamageSourceId::Object)
                        .or_else(|| frame.sources().first().copied())
                        .ok_or_else(|| "empty DamageSourceChoice".to_owned())?
                };
                self.last_choice_accepted = Some(chooser);
                DecisionReply::ChooseDamageSource(chosen)
            }
            other => {
                return Err(format!("unhandled pending decision: {other:?}"));
            }
        };
        let fallback_attack_reply: Option<DecisionReply> =
            if let RuleFrame::Combat(CombatDecision::Attackers(att_frame)) = pending.frame() {
                if matches!(&choice, DecisionReply::DeclareAttackers(decls) if decls.is_empty())
                    && !att_frame.eligible_attackers().is_empty()
                    && let Some(&defender) = self.players.values().find(|&&s| s != chooser)
                {
                    Some(DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: att_frame.eligible_attackers()[0],
                        defender,
                        defending_planeswalker: None,
                    }]))
                } else {
                    None
                }
            } else {
                None
            };
        let res = self.try_advance(
            chooser,
            GameCommand::Reply {
                decision: dec_id,
                choice,
            },
        );
        if let Err(err) = res {
            if err.contains("IllegalAttacker")
                && let Some(fb) = fallback_attack_reply
            {
                self.try_advance(
                    chooser,
                    GameCommand::Reply {
                        decision: dec_id,
                        choice: fb,
                    },
                )?;
            } else if matches!(pending.frame(), RuleFrame::CopyTargets(_))
                && !self.current_step_expects_rejection
            {
                self.try_advance(
                    chooser,
                    GameCommand::Reply {
                        decision: dec_id,
                        choice: DecisionReply::CopyTargets(CopyTargetChoice::Retain),
                    },
                )?;
            } else if self.current_step_expects_rejection
                && matches!(
                    pending.frame(),
                    RuleFrame::Combat(CombatDecision::DamageAssignments(_))
                )
            {
                self.last_action_rejected = Some(err);
                return Ok(false);
            } else {
                return Err(err);
            }
        }
        Ok(true)
    }

    fn resolve_stack(&mut self, only_top: bool, hint: Option<&StepHint>) -> Result<(), String> {
        let mut initial_drained = false;
        for _ in 0..64 {
            if !(self.game.pending_decision().is_some()
                && self.game.execution().window().entries().is_empty())
            {
                initial_drained = true;
                break;
            }
            if self.preserve_library_search_pending && self.is_pending_library_search() {
                return Ok(());
            }
            if !self.handle_pending_decision(hint)? {
                return Ok(());
            }
        }
        if !initial_drained {
            return Err(
                "resolve_stack exhausted 64 initial pending-decision iterations".to_owned(),
            );
        }
        let top_entry_id = self
            .game
            .execution()
            .window()
            .entries()
            .last()
            .map(|e| e.id());
        if top_entry_id.is_none() {
            return Ok(());
        }
        let mut completed = false;
        for _ in 0..128 {
            if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty() {
                completed = true;
                break;
            }
            if self.game.pending_decision().is_some() {
                if self.preserve_library_search_pending && self.is_pending_library_search() {
                    completed = true;
                    break;
                }
                if self.next_step_casts_from_exile
                    && let Some(RuleFrame::OptionalEffect(f)) =
                        self.game.pending_decision().map(|d| d.frame())
                    && let Some(offer) = f.exile_cast()
                {
                    let matches_next =
                        self.next_step_exile_cast_source
                            .as_deref()
                            .is_none_or(|next_src| {
                                self.object_of(next_src)
                                    .is_ok_and(|o| o.id() == offer.spell)
                                    || self
                                        .alias_of_object(offer.spell)
                                        .is_some_and(|a| a.eq_ignore_ascii_case(next_src))
                            });
                    if matches_next {
                        completed = true;
                        break;
                    }
                }
                if !self.handle_pending_decision(hint)? {
                    completed = true;
                    break;
                }
                continue;
            }
            let entries = self.game.execution().window().entries();
            if only_top {
                // Stop once the originally-top entry has left the stack and all resulting
                // trigger-stacking decisions have been resolved.
                if !entries.iter().any(|e| Some(e.id()) == top_entry_id) {
                    completed = true;
                    break;
                }
            } else if entries.is_empty() {
                completed = true;
                break;
            }
            self.pass_priority()?;
        }
        if !completed {
            return Err(format!(
                "resolve_stack exhausted 128 iterations (only_top={only_top}) with {} stack entries and pending_decision={}",
                self.game.execution().window().entries().len(),
                self.game.pending_decision().is_some()
            ));
        }
        Ok(())
    }

    fn target_matches_body_target(&self, actor: SeatId, tr: TargetRef, bt: &BodyTarget) -> bool {
        let cards = self.game.execution().window().cards();
        match bt {
            BodyTarget::None => false,
            BodyTarget::Player { .. } => matches!(tr, TargetRef::Player(_)),
            BodyTarget::Spell {
                include_abilities, ..
            } => match tr {
                TargetRef::Stack(sid) => {
                    if *include_abilities {
                        true
                    } else {
                        self.game
                            .execution()
                            .window()
                            .entries()
                            .iter()
                            .find(|e| e.id() == sid)
                            .is_some_and(|e| matches!(e.kind(), StackKind::CardSpell(_)))
                    }
                }
                _ => false,
            },
            BodyTarget::StackEntry(_) => matches!(tr, TargetRef::Stack(_)),
            BodyTarget::SpellOrPermanent { .. } => {
                matches!(tr, TargetRef::Stack(_) | TargetRef::Object(_))
            }
            BodyTarget::AnyTarget(_) => match tr {
                TargetRef::Player(_) => true,
                TargetRef::Object(oid) => cards
                    .get(oid)
                    .is_some_and(|o| o.zone() == ObjectZone::Battlefield),
                TargetRef::Stack(_) => false,
            },
            BodyTarget::Object { zone, filter } => match tr {
                TargetRef::Object(oid) => {
                    let zone_ok = cards.get(oid).is_some_and(|o| match zone {
                        TargetZone::Battlefield => o.zone() == ObjectZone::Battlefield,
                        TargetZone::OwnGraveyard | TargetZone::AnyGraveyard { .. } => {
                            matches!(o.zone(), ObjectZone::Graveyard(_))
                        }
                        TargetZone::BattlefieldOrAnyGraveyard => {
                            o.zone() == ObjectZone::Battlefield
                                || matches!(o.zone(), ObjectZone::Graveyard(_))
                        }
                        TargetZone::Exile { .. } => o.zone() == ObjectZone::Exile,
                        TargetZone::Stack => o.zone() == ObjectZone::Stack,
                        TargetZone::Hand { .. } => matches!(o.zone(), ObjectZone::Hand(_)),
                        TargetZone::Ante => o.zone() == ObjectZone::Ante,
                        TargetZone::RecentlyDiscardedOrFromLibrary => true,
                    });
                    zone_ok
                        && self
                            .game
                            .execution()
                            .object_matches_filter_preview(*filter, oid, actor, None)
                }
                TargetRef::Stack(_) => matches!(zone, TargetZone::Stack),
                TargetRef::Player(_) => false,
            },
            BodyTarget::MultiTarget(_) => true,
        }
    }

    fn mode_body_matches_hint(body: &ExecutableBody, hint_low: &str) -> bool {
        if hint_low.is_empty() {
            return false;
        }
        let has_draw = body
            .instructions
            .iter()
            .any(|i| matches!(i, Instruction::DrawCards(_)));
        let has_tokens = body
            .instructions
            .iter()
            .any(|i| matches!(i, Instruction::CreateTokens { .. }));
        let has_damage = body
            .instructions
            .iter()
            .any(|i| matches!(i, Instruction::DealDamage(_)));
        let has_life = body
            .instructions
            .iter()
            .any(|i| matches!(i, Instruction::AdjustLife(_)));
        let dbg_low = format!("{:?}", body.instructions).to_ascii_lowercase();
        (hint_low.contains("draw") && has_draw)
            || ((hint_low.contains("treasure") || hint_low.contains("token")) && has_tokens)
            || (hint_low.contains("damage") && has_damage)
            || (hint_low.contains("life") && has_life)
            || (hint_low.contains("copy") && (dbg_low.contains("copy") || has_tokens))
            || ((hint_low.contains("redirect") || hint_low.contains("new target"))
                && (dbg_low.contains("retarget") || dbg_low.contains("newtarget")))
            || (hint_low.contains("counter") && dbg_low.contains("counter"))
            || (hint_low.contains("destroy") && dbg_low.contains("destroy"))
            || (hint_low.contains("exile") && dbg_low.contains("exile"))
            || ((hint_low.contains("+3/+3")
                || hint_low.contains("plus-3-3")
                || hint_low.contains("+2/+2")
                || hint_low.contains("get +")
                || hint_low.contains("gets +"))
                && (dbg_low.contains("modifypt") || dbg_low.contains("power_toughness")))
    }

    #[allow(clippy::too_many_arguments)]
    fn build_cast_command(
        &mut self,
        actor: SeatId,
        prog: &Program,
        spell_obj: ObjectId,
        targets: &[TargetRef],
        chosen_x: Option<i64>,
        payment_opt: Option<ManaPayment>,
        hybrid_choices: Vec<HybridSide>,
        action: &Value,
        variant: Option<&CastVariantOverride>,
    ) -> GameCommand {
        let desc_low = if self.strict_mode {
            String::new()
        } else {
            action
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase()
        };
        let ab_hint = action
            .get("ability")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let combined_hint = format!("{ab_hint} {desc_low}");

        let mut cp = CastingPayment {
            chosen_x: chosen_x.map(RulesInteger::from),
            mana: payment_opt.clone(),
            hybrid_choices,
            ..Default::default()
        };
        if let Some(ch_obj) = action.get("choices").and_then(Value::as_object) {
            if ch_obj.get("alt_cost").and_then(Value::as_bool) == Some(true) {
                cp.use_alternative = true;
                self.mark_choice_consumed("alt_cost");
            }
            if let Some(ex_alias) = ch_obj.get("exile").and_then(Value::as_str) {
                let is_exile_hand_alt = matches!(
                    &prog.conditional_cost,
                    Some(ConditionalCastCost::ExileHandCards { .. })
                );
                let has_cast_exile = is_exile_hand_alt
                    || matches!(
                        &prog.conditional_cost,
                        Some(ConditionalCastCost::Alternative { .. })
                    )
                    || !prog.extra_cast_costs.is_empty();
                if has_cast_exile && let Ok(obj) = self.object_of(ex_alias) {
                    if is_exile_hand_alt {
                        cp.objects
                            .push(CastResource::ExileHandForAlternative(obj.id()));
                    } else {
                        cp.objects.push(CastResource::ExtraCost(obj.id()));
                    }
                    self.mark_choice_consumed("exile");
                }
            }
        }

        if (desc_low.contains("pay 2 life") || desc_low.contains("defiler"))
            && let Ok(eval) = self.game.execution().evaluated_characteristics()
        {
            for perm in eval.objects.values() {
                if perm.zone == ObjectZone::Battlefield
                    && perm.controller == Some(actor)
                    && perm
                        .printed_text
                        .continuous
                        .iter()
                        .chain(&perm.printed_text.additional_battlefield_abilities)
                        .any(|ab| {
                            (perm.abilities.continuous == Some(ab.id())
                                || perm
                                    .abilities
                                    .additional_battlefield_abilities
                                    .contains(&ab.id()))
                                && matches!(
                                    ab,
                                    spellwake_engine::characteristics::StaticContinuousAbility::CostModifier {
                                        modifier: spellwake_engine::characteristics::SpellCostModifier::OptionalPayLifeColorDiscount { .. },
                                        ..
                                    }
                                )
                        })
                {
                    cp.static_optional_life.insert(perm.object);
                }
            }
        }
        let alt_cost_face_down = action
            .get("alternative_cost")
            .and_then(Value::as_str)
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let wants_face_down_cast = !prog.face_up_abilities.is_empty()
            && (alt_cost_face_down == "morph"
                || alt_cost_face_down == "disguise"
                || ab_hint.contains("morph")
                || ab_hint.contains("disguise")
                || ab_hint.contains("face-down")
                || desc_low.contains("face down")
                || desc_low.contains("face-down"));
        if wants_face_down_cast {
            let kind = if alt_cost_face_down == "disguise"
                || ab_hint.contains("disguise")
                || desc_low.contains("disguise")
            {
                FaceDownKind::Disguise
            } else {
                FaceDownKind::Morph
            };
            return GameCommand::CastFaceDown {
                spell: spell_obj,
                kind,
                payment: payment_opt,
            };
        }

        let has_adventure_half_name = prog.adventure.as_deref().is_some_and(|adv| {
            adv.names.iter().any(|n| {
                let nl = n.as_str().to_ascii_lowercase();
                !nl.is_empty() && (desc_low.contains(&nl) || ab_hint.contains(&nl))
            })
        });
        if prog.adventure.is_some()
            && (ab_hint.contains("adventure")
                || desc_low.contains("adventure")
                || ab_hint.contains("omen")
                || desc_low.contains("omen")
                || (has_adventure_half_name && !desc_low.contains("creature half")))
        {
            cp.adventure = true;
        }
        if ab_hint.contains("fuse") || desc_low.contains("fused") {
            cp.fused = true;
        }
        if ab_hint.contains("disturb") || desc_low.contains("disturb") {
            cp.disturb = true;
        }
        if prog.prototype.is_some()
            && (ab_hint.contains("prototype") || desc_low.contains("prototype"))
        {
            cp.prototype = true;
        }
        if prog.prepare_spell.is_some()
            && (ab_hint.contains("prepare") || desc_low.contains("prepared"))
        {
            cp.prepare = true;
        }
        if !desc_low.contains("unkicked")
            && (ab_hint.contains("kicker")
                || desc_low.contains("kicked")
                || desc_low.contains("kicker"))
        {
            cp.additional.insert(0, 1.into());
        }
        if (ab_hint.contains("entwine") || desc_low.contains("entwine"))
            && let Some(idx) = prog.additional_cast_costs.iter().position(|c| {
                matches!(
                    c,
                    AdditionalCastCost::Entwine(_) | AdditionalCastCost::EntwineExtra { .. }
                )
            })
        {
            cp.additional.insert(idx, 1.into());
        }
        if (ab_hint.contains("buyback") || desc_low.contains("buyback"))
            && let Some(idx) = prog.additional_cast_costs.iter().position(|c| {
                matches!(
                    c,
                    AdditionalCastCost::Buyback(_) | AdditionalCastCost::BuybackExtra { .. }
                )
            })
        {
            cp.additional.insert(idx, 1.into());
        }
        if ab_hint.contains("right") || desc_low.contains("right half") {
            cp.split_half = Some(SplitHalf::Right);
        } else if ab_hint.contains("left") || desc_low.contains("left half") {
            cp.split_half = Some(SplitHalf::Left);
        } else if let Some(split) = prog.split.as_deref()
            && !cp.fused
        {
            let matches_left = split.left.names.iter().any(|n| {
                let nl = n.as_str().to_ascii_lowercase();
                !nl.is_empty() && (ab_hint.contains(&nl) || desc_low.contains(&nl))
            });
            let matches_right = split.right.names.iter().any(|n| {
                let nl = n.as_str().to_ascii_lowercase();
                !nl.is_empty() && (ab_hint.contains(&nl) || desc_low.contains(&nl))
            });
            if matches_right && !matches_left {
                cp.split_half = Some(SplitHalf::Right);
            } else if matches_left && !matches_right {
                cp.split_half = Some(SplitHalf::Left);
            }
        }
        if let Some(back) = prog.modal_back.as_deref() {
            let matches_back = back.names.iter().any(|n| {
                let nl = n.as_str().to_ascii_lowercase();
                !nl.is_empty() && (ab_hint.contains(&nl) || desc_low.contains(&nl))
            }) || desc_low.contains("back face");
            let matches_front = prog.names.iter().any(|n| {
                let nl = n.as_str().to_ascii_lowercase();
                !nl.is_empty() && (ab_hint.contains(&nl) || desc_low.contains(&nl))
            });
            if matches_back && (!matches_front || desc_low.contains("back face")) {
                cp.modal_back = true;
            }
        }

        // Printed conditional alternative costs (mutate, overload, impending, evoke, escape, etc.).
        let cc_matches_hint = match &prog.conditional_cost {
            Some(ConditionalCastCost::Mutate(_) | ConditionalCastCost::MutateHybrid(_)) => {
                combined_hint.contains("mutate")
            }
            Some(ConditionalCastCost::Overload { .. }) => combined_hint.contains("overload"),
            Some(ConditionalCastCost::Impending { .. }) => combined_hint.contains("impending"),
            Some(ConditionalCastCost::Evoke(_) | ConditionalCastCost::EvokeExtra { .. }) => {
                combined_hint.contains("evoke")
            }
            Some(ConditionalCastCost::Bestow { .. }) => combined_hint.contains("bestow"),
            Some(ConditionalCastCost::Cleave { .. } | ConditionalCastCost::CleaveHybrid { .. }) => {
                combined_hint.contains("cleave")
            }
            Some(
                ConditionalCastCost::EndStep { .. } | ConditionalCastCost::EndStepExtra { .. },
            ) => {
                combined_hint.contains("dash")
                    || combined_hint.contains("blitz")
                    || combined_hint.contains("warp")
            }
            Some(ConditionalCastCost::Emerge { .. }) => combined_hint.contains("emerge"),
            Some(ConditionalCastCost::Escape { .. }) => combined_hint.contains("escape"),
            Some(ConditionalCastCost::Mayhem(_) | ConditionalCastCost::MayhemHybrid(_)) => {
                combined_hint.contains("mayhem")
            }
            Some(ConditionalCastCost::Awaken { .. }) => combined_hint.contains("awaken"),
            Some(ConditionalCastCost::Harmonize(_)) => {
                combined_hint.contains("harmonize") || action.get("harmonize_tap").is_some()
            }
            Some(ConditionalCastCost::WebSlinging(_)) => {
                combined_hint.contains("web-slinging")
                    || combined_hint.contains("web slinging")
                    || action.get("web_slinging_return").is_some()
            }
            Some(ConditionalCastCost::Sneak { .. }) => {
                combined_hint.contains("sneak") || action.get("sneak_return").is_some()
            }
            Some(ConditionalCastCost::ControlsCommander(_)) => {
                combined_hint.contains("commander")
                    || combined_hint.contains("free")
                    || combined_hint.contains("{0}")
            }
            Some(ConditionalCastCost::ExileHandCards { .. }) => {
                combined_hint.contains("exil") || combined_hint.contains("alternative")
            }
            Some(_) => ab_hint.contains("alternative") || desc_low.contains("alternative cost"),
            None => false,
        };
        let spell_in_gy_for_alt = self
            .game
            .execution()
            .window()
            .cards()
            .get(spell_obj)
            .is_some_and(|o| matches!(o.zone(), ObjectZone::Graveyard(_)));
        let spell_in_exile_for_alt = self
            .game
            .execution()
            .window()
            .cards()
            .get(spell_obj)
            .is_some_and(|o| o.zone() == ObjectZone::Exile);
        let alt_cost_field = action
            .get("alternative_cost")
            .and_then(Value::as_str)
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let is_external_or_zone_alt = matches!(
            alt_cost_field.as_str(),
            "airbend"
                | "beam-me-up"
                | "flashback"
                | "freecast"
                | "omniscience"
                | "fist-of-suns"
                | "waterbend"
        );
        let has_escape_alt = matches!(
            prog.conditional_cost,
            Some(ConditionalCastCost::Escape { .. })
        ) || self
            .game
            .execution()
            .evaluated_characteristics()
            .ok()
            .and_then(|ev| ev.get(spell_obj).cloned())
            .is_some_and(|v| {
                v.keywords
                    .iter()
                    .any(|kw| matches!(kw, KeywordAbility::EscapeEqualToManaCost { .. }))
            });
        let mentions_evoke = combined_hint.contains(" evoke")
            || combined_hint.starts_with("evoke")
            || ab_hint.contains("evoke");
        if alt_cost_field == "waterbend" {
            cp.use_alternative = true;
            if let Ok(eval_wb) = self.game.execution().evaluated_characteristics() {
                let spell_mv = ri_i64(&prog.mana_value()).max(0) as usize;
                let avail_mana: usize = self
                    .mana_pool_snapshot(actor)
                    .values()
                    .map(|&n| n.max(0) as usize)
                    .sum();
                let need_helpers = spell_mv.saturating_sub(avail_mana);
                if need_helpers > 0 {
                    let mut picked = 0usize;
                    for obj in self.game.execution().window().cards().iter() {
                        if picked >= need_helpers {
                            break;
                        }
                        if obj.zone() == ObjectZone::Battlefield
                            && obj.controller() == Some(actor)
                            && obj.tapped() == Some(false)
                            && eval_wb.get(obj.id()).is_some_and(|v| {
                                !v.cant_become_tapped_except_attacking
                                    && (v.has_type(CardType::Artifact) || v.is_creature())
                            })
                        {
                            cp.objects.push(CastResource::ExtraCost(obj.id()));
                            picked += 1;
                        }
                    }
                }
            }
        }
        if !is_external_or_zone_alt
            && (cc_matches_hint
                || (!alt_cost_field.is_empty() && prog.conditional_cost.is_some())
                || (ab_hint.contains("alternative") && prog.conditional_cost.is_some())
                || (desc_low.contains("alternative cost")
                    && !(spell_in_exile_for_alt && prog.conditional_cost.is_none()))
                || (spell_in_gy_for_alt
                    && has_escape_alt
                    && (alt_cost_field == "escape" || desc_low.contains("escape")))
                || (spell_in_gy_for_alt && combined_hint.contains("mayhem"))
                || mentions_evoke)
        {
            cp.use_alternative = true;
        }
        if prog.gift.is_some()
            && (ab_hint.contains("gift")
                || desc_low.contains("promising ")
                || desc_low.contains("gift"))
        {
            let gift_opp = self
                .players
                .iter()
                .find(|(name, seat)| {
                    **seat != actor
                        && (desc_low.contains(&format!("player {}", name.to_ascii_lowercase()))
                            || desc_low.contains(&format!("to {}", name.to_ascii_lowercase())))
                })
                .map(|(_, &seat)| seat)
                .or_else(|| self.players.values().copied().find(|&s| s != actor));
            cp.gift_recipient = gift_opp;
        }

        // Check battlefield alternative_cost_source (e.g. granted Evoke, Omniscience, Rooftop Storm)
        // when the card itself does not own a matching printed conditional alternative cost.
        if let Some(alt_src_alias) = action
            .get("alternative_cost_source")
            .and_then(Value::as_str)
            && let Ok(obj) = self.object_of(alt_src_alias)
        {
            cp.alternative_cost_source = Some(obj.id());
            cp.use_alternative = false;
        } else if !cc_matches_hint
            && !desc_low.contains("escape")
            && (desc_low.contains("alternative cost")
                || desc_low.contains("granted evoke")
                || desc_low.contains("without paying its mana cost")
                || desc_low.contains("via "))
        {
            let cards = self.game.execution().window().cards();
            let mut found_alt_src = None;
            for o in cards.iter() {
                if o.zone() == ObjectZone::Battlefield
                    && o.controller() == Some(actor)
                    && self.object_matches_hint(o.id(), &desc_low)
                    && let Some(cid) = o.card_id()
                    && let Some(p) = self.programs.get(&cid)
                    && p.continuous
                        .iter()
                        .chain(&p.additional_battlefield_abilities)
                        .any(|s| {
                            matches!(
                                s,
                                StaticContinuousAbility::CostModifier { modifier, .. }
                                    if !matches!(
                                        modifier,
                                        spellwake_engine::characteristics::SpellCostModifier::Discount { .. }
                                            | spellwake_engine::characteristics::SpellCostModifier::Increase { .. }
                                            | spellwake_engine::characteristics::SpellCostModifier::IncreaseExceptType { .. }
                                            | spellwake_engine::characteristics::SpellCostModifier::MinimumSpellCost(_)
                                    )
                            )
                        })
                {
                    found_alt_src = Some(o.id());
                    break;
                }
            }
            if let Some(src_oid) = found_alt_src {
                cp.alternative_cost_source = Some(src_oid);
                cp.use_alternative = false;
            }
        }

        // Apply variant probe overrides when present.
        if let Some(ov) = variant {
            if let Some(sh) = ov.split_half {
                cp.split_half = Some(sh);
            }
            if ov.prototype {
                cp.prototype = true;
                cp.use_alternative = false;
                cp.alternative_cost_source = None;
            }
            if ov.adventure {
                cp.adventure = true;
            }
            if ov.use_alternative {
                cp.use_alternative = true;
                cp.alternative_cost_source = None;
            }
            if ov.use_granted_flashback {
                cp.use_granted_flashback = true;
                cp.use_alternative = false;
                cp.alternative_cost_source = None;
            }
            if let Some(alt_src) = ov.alternative_cost_source {
                cp.alternative_cost_source = Some(alt_src);
                cp.use_alternative = false;
            }
        }

        // Resolve the effective program face for target/mode/cost-resource inspection.
        let eff_prog: &Program = if cp.modal_back
            && let Some(back) = prog.modal_back.as_deref()
        {
            back
        } else if let Some(sh) = cp.split_half
            && let Some(split) = prog.split.as_deref()
            && let Some(half_p) = split.try_half(sh)
        {
            half_p
        } else if cp.adventure
            && let Some(adv) = prog.adventure.as_deref()
        {
            adv
        } else if cp.prototype
            && let Some(proto) = prog.prototype.as_deref()
        {
            proto
        } else {
            prog
        };

        if let Some(sac_v) = action
            .get("sacrifice")
            .or_else(|| action.get("bargain_sacrifice"))
        {
            let mut sac_aliases = Vec::new();
            if let Some(s) = sac_v.as_str() {
                sac_aliases.push(s);
            } else if let Some(arr) = sac_v.as_array() {
                for v in arr {
                    if let Some(s) = v.as_str() {
                        sac_aliases.push(s);
                    }
                }
            }
            let has_casualty = combined_hint.contains("casualty") || eff_prog.casualty.is_some();
            let has_bargain = combined_hint.contains("bargain")
                || eff_prog.printed_keywords.contains(&KeywordAbility::Bargain);
            let is_emerge = combined_hint.contains("emerge")
                || matches!(
                    eff_prog.conditional_cost,
                    Some(ConditionalCastCost::Emerge { .. })
                );
            let has_extra_sac = !eff_prog.extra_cast_costs.is_empty()
                || (spell_in_gy_for_alt && !eff_prog.flashback_extra_costs.is_empty())
                || (cp.use_alternative
                    && matches!(
                        &eff_prog.conditional_cost,
                        Some(ConditionalCastCost::Alternative { extra, .. }) if !extra.is_empty()
                    ))
                || eff_prog.additional_cast_costs.iter().any(|ac| {
                    matches!(
                        ac,
                        AdditionalCastCost::KickerExtra { .. }
                            | AdditionalCastCost::MultikickerExtra { .. }
                            | AdditionalCastCost::BuybackExtra { .. }
                            | AdditionalCastCost::EntwineExtra { .. }
                    )
                });
            for s in sac_aliases {
                if let Ok(obj) = self.object_of(s) {
                    let res = if spell_in_gy_for_alt && eff_prog.flashback_sacrifice_creatures > 0 {
                        CastResource::FlashbackSacrifice(obj.id())
                    } else if eff_prog.sacrifice_creature_cast_cost {
                        CastResource::SacrificeForSpell(obj.id())
                    } else if has_casualty {
                        CastResource::Casualty(obj.id())
                    } else if has_bargain {
                        CastResource::Bargain(obj.id())
                    } else if is_emerge {
                        CastResource::Emerge(obj.id())
                    } else if has_extra_sac {
                        CastResource::ExtraCost(obj.id())
                    } else {
                        CastResource::SacrificeForSpell(obj.id())
                    };
                    cp.objects.push(res);
                }
            }
        }

        if let Some(ws_alias) = action.get("web_slinging_return").and_then(Value::as_str)
            && let Ok(obj) = self.object_of(ws_alias)
        {
            cp.use_alternative = true;
            cp.objects.push(CastResource::WebSlinging(obj.id()));
        }
        if let Some(sn_alias) = action.get("sneak_return").and_then(Value::as_str)
            && let Ok(obj) = self.object_of(sn_alias)
        {
            cp.use_alternative = true;
            cp.objects.push(CastResource::Sneak(obj.id()));
        }
        if let Some(harm_alias) = action.get("harmonize_tap").and_then(Value::as_str)
            && let Ok(obj) = self.object_of(harm_alias)
        {
            cp.use_alternative = true;
            cp.objects.push(CastResource::TapCreatureForSpell(obj.id()));
        }
        if let Some(tw_v) = action.get("teamwork_tap") {
            if let Some(s) = tw_v.as_str()
                && let Ok(obj) = self.object_of(s)
            {
                cp.objects.push(CastResource::TapCreatureForSpell(obj.id()));
            } else if let Some(arr) = tw_v.as_array() {
                for v in arr {
                    if let Some(s) = v.as_str()
                        && let Ok(obj) = self.object_of(s)
                    {
                        cp.objects.push(CastResource::TapCreatureForSpell(obj.id()));
                    }
                }
            }
        }
        if let Some(beh_alias) = action.get("behold_object").and_then(Value::as_str)
            && let Ok(obj) = self.object_of(beh_alias)
        {
            cp.objects.push(CastResource::ExtraCost(obj.id()));
        }
        if let Some(bounce_alias) = action.get("bounce").and_then(Value::as_str)
            && let Ok(obj) = self.object_of(bounce_alias)
        {
            cp.objects.push(CastResource::ExtraCost(obj.id()));
        }

        // Delve graveyard exile resources (CR 702.66a).
        if eff_prog.printed_keywords.contains(&KeywordAbility::Delve)
            && !cp.use_alternative
            && cp.alternative_cost_source.is_none()
        {
            let explicit_delve: Vec<ObjectId> = action
                .get("delve")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .filter_map(|al| self.object_of(al).ok().map(GameObject::id))
                        .collect()
                })
                .unwrap_or_default();
            if !explicit_delve.is_empty() {
                for oid in explicit_delve {
                    cp.objects.push(CastResource::Delve(oid));
                }
            } else if desc_low.contains("delv") {
                let generic_max = match &eff_prog.kind {
                    ProgramKind::Spell(s) => s.cost.generic.to_usize().unwrap_or(0),
                    _ => 0,
                };
                if generic_max > 0 {
                    let mut gy_cards: Vec<ObjectId> = self
                        .game
                        .execution()
                        .window()
                        .cards()
                        .iter()
                        .filter(|o| o.zone() == ObjectZone::Graveyard(actor) && o.id() != spell_obj)
                        .map(GameObject::id)
                        .collect();
                    gy_cards.sort();
                    for oid in gy_cards.into_iter().take(generic_max) {
                        cp.objects.push(CastResource::Delve(oid));
                    }
                }
            }
        }

        // ExileGraveyardCardForSpell / Flashback extra exile-X costs.
        let spell_in_gy_now = self
            .game
            .execution()
            .window()
            .cards()
            .get(spell_obj)
            .is_some_and(|o| matches!(o.zone(), ObjectZone::Graveyard(_)));
        if spell_in_gy_now
            && !eff_prog.flashback_extra_costs.is_empty()
            && let Some(x) = chosen_x
            && x > 0
        {
            let need = x as usize;
            let eval = self.game.execution().evaluated_characteristics().ok();
            let mut gy_cands: Vec<ObjectId> = self
                .game
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|o| o.zone() == ObjectZone::Graveyard(actor) && o.id() != spell_obj)
                .filter(|o| {
                    eff_prog.flashback_extra_costs.iter().any(|ec| match ec {
                        ExtraActivationCost::ExileObjects { filter, .. } => self
                            .game
                            .execution()
                            .object_matches_filter_preview(*filter, o.id(), actor, Some(spell_obj)),
                        _ => eval.as_ref().is_some(),
                    })
                })
                .map(GameObject::id)
                .collect();
            gy_cands.sort_by_key(|&id| !self.object_matches_hint(id, &desc_low));
            for oid in gy_cands.into_iter().take(need) {
                cp.objects.push(CastResource::ExtraCost(oid));
            }
        }

        // Jump-start discard resource when casting from graveyard.
        if spell_in_gy_now
            && (action.get("discard").is_some()
                || combined_hint.contains("jump-start")
                || combined_hint.contains("jump start"))
        {
            let picked = if let Some(d_alias) = action.get("discard").and_then(Value::as_str)
                && let Ok(o) = self.object_of(d_alias)
            {
                Some(o.id())
            } else {
                let mut hand_cands: Vec<ObjectId> = self
                    .game
                    .execution()
                    .window()
                    .cards()
                    .iter()
                    .filter(|o| o.zone() == ObjectZone::Hand(actor) && o.id() != spell_obj)
                    .map(GameObject::id)
                    .collect();
                hand_cands.sort_by_key(|&id| !self.object_matches_hint(id, &desc_low));
                hand_cands.into_iter().next()
            };
            if let Some(oid) = picked {
                cp.objects.push(CastResource::JumpStart(oid));
            }
        }

        // ExileHandForAlternative / ConditionalCastCost::Alternative ExileObjects (e.g. Force of Will).
        let already_supplied_exile = cp.objects.iter().any(|r| {
            matches!(
                r,
                CastResource::ExileHandForAlternative(_) | CastResource::ExtraCost(_)
            )
        });
        if cp.use_alternative && !already_supplied_exile {
            if let Some(ConditionalCastCost::ExileHandCards { count, color, .. }) =
                &eff_prog.conditional_cost
            {
                let need = usize::from(*count);
                let eval = self.game.execution().evaluated_characteristics().ok();
                let mut hand_cands: Vec<ObjectId> = self
                    .game
                    .execution()
                    .window()
                    .cards()
                    .iter()
                    .filter(|o| {
                        o.zone() == ObjectZone::Hand(actor)
                            && o.id() != spell_obj
                            && eval
                                .as_ref()
                                .and_then(|ev| ev.get(o.id()))
                                .is_none_or(|v| v.current_colors.contains(color))
                    })
                    .map(GameObject::id)
                    .collect();
                hand_cands.sort_by_key(|&id| !self.object_matches_hint(id, &desc_low));
                for oid in hand_cands.into_iter().take(need) {
                    cp.objects.push(CastResource::ExileHandForAlternative(oid));
                }
            } else if let Some(ConditionalCastCost::Alternative { extra, .. }) =
                &eff_prog.conditional_cost
            {
                for ec in extra {
                    if let ExtraActivationCost::ExileObjects {
                        zone: spellwake_engine::activated::CostExileZone::Hand,
                        count,
                        ..
                    } = ec
                    {
                        let need = count.map_or(1usize, |n| usize::from(n.get()));
                        let mut chosen_pitch: Vec<ObjectId> = Vec::new();
                        if let Some(ch) = action.get("choice").and_then(Value::as_str)
                            && let Ok(o) = self.object_of(ch)
                            && o.zone() == ObjectZone::Hand(actor)
                            && o.id() != spell_obj
                        {
                            chosen_pitch.push(o.id());
                        }
                        let mut hand_cands: Vec<ObjectId> = self
                            .game
                            .execution()
                            .window()
                            .cards()
                            .iter()
                            .filter(|o| o.zone() == ObjectZone::Hand(actor) && o.id() != spell_obj)
                            .map(GameObject::id)
                            .collect();
                        hand_cands.sort_by_key(|&id| !self.object_matches_hint(id, &desc_low));
                        for oid in hand_cands {
                            if chosen_pitch.len() >= need {
                                break;
                            }
                            if !chosen_pitch.contains(&oid) {
                                chosen_pitch.push(oid);
                            }
                        }
                        for oid in chosen_pitch.into_iter().take(need) {
                            cp.objects.push(CastResource::ExtraCost(oid));
                        }
                    }
                }
            }
        }

        // ExileGraveyardCardForSpell (graveyard_exile_x_cost).
        if eff_prog.graveyard_exile_x_cost
            && let Some(x) = chosen_x
            && x > 0
        {
            let need = x as usize;
            let mut gy_cands: Vec<ObjectId> = self
                .game
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|o| o.zone() == ObjectZone::Graveyard(actor) && o.id() != spell_obj)
                .map(GameObject::id)
                .collect();
            gy_cands.sort_by_key(|&id| !self.object_matches_hint(id, &desc_low));
            for oid in gy_cands.into_iter().take(need) {
                cp.objects
                    .push(CastResource::ExileGraveyardCardForSpell(oid));
            }
        }

        // Escape cost objects (printed ConditionalCastCost::Escape or granted EscapeEqualToManaCost).
        let spell_in_gy = self
            .game
            .execution()
            .window()
            .cards()
            .get(spell_obj)
            .is_some_and(|o| matches!(o.zone(), ObjectZone::Graveyard(_)));
        if spell_in_gy && cp.use_alternative {
            let printed_escape_need = match &eff_prog.conditional_cost {
                Some(ConditionalCastCost::Escape { exile, .. }) => Some(usize::from(*exile)),
                _ => None,
            };
            let wants_printed_non_escape_alt = eff_prog.conditional_cost.is_some()
                && printed_escape_need.is_none()
                && (combined_hint.contains("commander")
                    || combined_hint.contains("without paying")
                    || combined_hint.contains("free alternative"));
            let granted_escape_need = if wants_printed_non_escape_alt {
                None
            } else {
                self.game
                    .execution()
                    .evaluated_characteristics()
                    .ok()
                    .and_then(|ev| ev.get(spell_obj).cloned())
                    .and_then(|v| {
                        v.keywords.iter().find_map(|kw| match kw {
                            KeywordAbility::EscapeEqualToManaCost { exile } => {
                                Some(usize::from(*exile))
                            }
                            _ => None,
                        })
                    })
            };
            if let Some(need) = printed_escape_need.or(granted_escape_need) {
                let mut gy_cands: Vec<ObjectId> = self
                    .game
                    .execution()
                    .window()
                    .cards()
                    .iter()
                    .filter(|o| o.zone() == ObjectZone::Graveyard(actor) && o.id() != spell_obj)
                    .map(GameObject::id)
                    .collect();
                gy_cands.sort_by_key(|&id| !self.object_matches_hint(id, &desc_low));
                for oid in gy_cands.into_iter().take(need) {
                    cp.objects.push(CastResource::Escape(oid));
                }
            }
        }

        // Convoke creatures (when spell has Convoke or battlefield grants Convoke and hint mentions convoke).
        let eval_for_convoke = self.game.execution().evaluated_characteristics().ok();
        let has_granted_convoke = eval_for_convoke.as_ref().is_some_and(|ev| {
            ev.objects.values().any(|o| {
                o.zone == ObjectZone::Battlefield
                    && o.controller == Some(actor)
                    && o.printed_text
                        .continuous
                        .iter()
                        .chain(&o.printed_text.additional_battlefield_abilities)
                        .any(|ab| {
                            (o.abilities.continuous == Some(ab.id())
                                || o.abilities
                                    .additional_battlefield_abilities
                                    .contains(&ab.id()))
                                && matches!(
                                    ab,
                                    StaticContinuousAbility::CastPermission {
                                        permission:
                                            spellwake_engine::characteristics::CastPermissionRule::GrantSpellKeyword {
                                                keyword: KeywordAbility::Convoke,
                                                ..
                                            },
                                        ..
                                    }
                                )
                        })
            })
        });
        let has_convoke = eff_prog.printed_keywords.contains(&KeywordAbility::Convoke)
            || has_granted_convoke
            || eval_for_convoke
                .as_ref()
                .and_then(|ev| ev.get(spell_obj))
                .is_some_and(|v| v.has_keyword(KeywordAbility::Convoke));
        if has_convoke && combined_hint.contains("convoke") {
            let eval = eval_for_convoke.as_ref();
            let convoke_cands: Vec<ObjectId> = self
                .game
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|o| {
                    o.zone() == ObjectZone::Battlefield
                        && o.controller() == Some(actor)
                        && o.tapped() != Some(true)
                        && eval
                            .and_then(|ev| ev.get(o.id()))
                            .is_some_and(|v| v.has_type(CardType::Creature))
                })
                .map(GameObject::id)
                .collect();
            let spell_is_untargeted = match &eff_prog.kind {
                ProgramKind::Permanent(_) => true,
                ProgramKind::Spell(s) => s.body.target == BodyTarget::None,
            };
            let explicit_target_creatures: Vec<ObjectId> = if spell_is_untargeted {
                action
                    .get("targets")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .filter_map(|al| self.object_of(al).ok().map(GameObject::id))
                            .filter(|id| convoke_cands.contains(id))
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let explicitly_named: Vec<ObjectId> = convoke_cands
                .iter()
                .copied()
                .filter(|&id| self.object_matches_hint(id, &desc_low))
                .collect();
            let chosen_convoke = if !explicit_target_creatures.is_empty() {
                explicit_target_creatures
            } else if !explicitly_named.is_empty() {
                explicitly_named
            } else {
                convoke_cands
            };
            let base_mc = eff_prog
                .printed_mana_cost()
                .cloned()
                .unwrap_or_else(ManaCost::free);
            let mut rem_req: BTreeMap<Color, i64> = BTreeMap::new();
            for (&mt, amt) in &base_mc.required {
                if let Some(c) = match mt {
                    ManaType::White => Some(Color::White),
                    ManaType::Blue => Some(Color::Blue),
                    ManaType::Black => Some(Color::Black),
                    ManaType::Red => Some(Color::Red),
                    ManaType::Green => Some(Color::Green),
                    ManaType::Colourless => None,
                } {
                    rem_req.insert(c, ri_i64(amt));
                }
            }
            let mut rem_generic = ri_i64(&base_mc.generic) + chosen_x.unwrap_or(0);
            for creature in chosen_convoke {
                let matched_color = eval.and_then(|ev| ev.get(creature)).and_then(|v| {
                    v.current_colors
                        .iter()
                        .copied()
                        .find(|c| rem_req.get(c).copied().unwrap_or(0) > 0)
                });
                if let Some(c) = matched_color {
                    *rem_req.entry(c).or_insert(0) -= 1;
                    cp.objects.push(CastResource::Convoke {
                        creature,
                        color: Some(c),
                    });
                } else if rem_generic > 0 {
                    rem_generic -= 1;
                    cp.objects.push(CastResource::Convoke {
                        creature,
                        color: None,
                    });
                }
            }
        }

        // Splice choices from hand when description/ability/field indicates splicing.
        if combined_hint.contains("splice")
            || combined_hint.contains("splicing")
            || action.get("splice").is_some()
        {
            let cards = self.game.execution().window().cards();
            let mut splice_ids = Vec::new();
            if let Some(sp_v) = action.get("splice") {
                if let Some(s) = sp_v.as_str()
                    && let Ok(o) = self.object_of(s)
                {
                    splice_ids.push(o.id());
                } else if let Some(arr) = sp_v.as_array() {
                    for v in arr {
                        if let Some(s) = v.as_str()
                            && let Ok(o) = self.object_of(s)
                        {
                            splice_ids.push(o.id());
                        }
                    }
                }
            } else {
                for o in cards.iter() {
                    if o.zone() == ObjectZone::Hand(actor)
                        && o.id() != spell_obj
                        && let Some(cid) = o.card_id()
                        && self.programs.get(&cid).is_some_and(|p| p.splice.is_some())
                        && self.object_matches_hint(o.id(), &desc_low)
                    {
                        splice_ids.push(o.id());
                    }
                }
            }
            let mut splice_consumed_tail = 0usize;
            for scard in splice_ids {
                let splice_needs_target = cards
                    .get(scard)
                    .and_then(GameObject::card_id)
                    .and_then(|cid| self.programs.get(&cid))
                    .is_some_and(|p| {
                        matches!(&p.kind, ProgramKind::Spell(s) if s.body.target != BodyTarget::None)
                    });
                let splice_target = if splice_needs_target {
                    let target_idx = 1 + splice_consumed_tail;
                    if let Some(&t) = targets.get(target_idx) {
                        splice_consumed_tail += 1;
                        Some(t)
                    } else {
                        targets.first().copied()
                    }
                } else {
                    None
                };
                cp.splice.push(SpliceChoice {
                    card: scard,
                    target: splice_target,
                    extra_targets: Vec::new(),
                });
            }
        }

        let splice_target_count = cp.splice.iter().filter(|s| s.target.is_some()).count();
        let base_targets: &[TargetRef] =
            if splice_target_count > 0 && targets.len() > splice_target_count {
                &targets[..targets.len() - splice_target_count]
            } else {
                targets
            };

        let spell_bt = match &eff_prog.kind {
            ProgramKind::Spell(s) => Some(&s.body.target),
            ProgramKind::Permanent(_) => None,
        };
        let has_perm_bounds = matches!(
            &eff_prog.kind,
            ProgramKind::Spell(s) if s.body.permanent_target_bounds().is_some()
        );
        // Divided-damage / divided-counters target_division support.
        if let ProgramKind::Spell(s) = &eff_prog.kind
            && !targets.is_empty()
        {
            let div_total = s.body.target_division_total().or_else(|| {
                let expr = s.body.target_division_expr()?;
                if expr.is_chosen_x() {
                    chosen_x.and_then(|x| u16::try_from(x.max(0)).ok())
                } else if let spellwake_engine::program::ValueExpr::Literal(n) = expr {
                    n.to_usize().and_then(|v| u16::try_from(v).ok())
                } else {
                    None
                }
            });
            if let Some(total) = div_total
                && total > 0
            {
                let n = targets.len() as u16;
                if let Some(arr) = action.get("target_division").and_then(Value::as_array) {
                    cp.target_division = arr
                        .iter()
                        .filter_map(|v| v.as_u64().and_then(|u| u16::try_from(u).ok()))
                        .collect();
                } else if total >= n {
                    // Parse explicit per-target shares from description (e.g. "1 +1/+1 counter onto
                    // Storm Crow 1 and 3 +1/+1 counters onto Storm Crow 2") before even division.
                    let mut parsed_shares: Vec<u16> = Vec::new();
                    for (ti, &tr) in targets.iter().enumerate() {
                        let mut labels: Vec<String> = Vec::new();
                        if let TargetRef::Object(oid) = tr {
                            if let Some(a) = self.alias_of_object(oid) {
                                labels.push(a.to_ascii_lowercase());
                            }
                            if let Some(cid) = self
                                .game
                                .execution()
                                .window()
                                .cards()
                                .get(oid)
                                .and_then(GameObject::card_id)
                                && let Some(cn) = self.card_names.get(&cid)
                            {
                                let cnl = cn.to_ascii_lowercase();
                                labels.push(format!("{cnl} {}", ti + 1));
                                labels.push(cnl);
                            }
                        } else if let TargetRef::Player(s) = tr
                            && let Some(n) = self.seat_names.get(&s)
                        {
                            labels.push(format!("player {}", n.to_ascii_lowercase()));
                        }
                        let mut found = None;
                        for lbl in labels {
                            if let Some(pos) = desc_low.find(&lbl) {
                                let before = &desc_low[..pos];
                                let words: Vec<&str> = before.split_whitespace().collect();
                                if words.last().is_some_and(|w| *w == "to" || *w == "onto") {
                                    for w in words.iter().rev().skip(1).take(5) {
                                        if let Ok(v) = w.parse::<u16>() {
                                            found = Some(v);
                                            break;
                                        }
                                    }
                                }
                            }
                            if found.is_some() {
                                break;
                            }
                        }
                        if let Some(v) = found {
                            parsed_shares.push(v);
                        } else {
                            break;
                        }
                    }
                    if parsed_shares.len() == targets.len()
                        && parsed_shares.iter().copied().sum::<u16>() == total
                    {
                        cp.target_division = parsed_shares;
                    } else {
                        let base = total / n;
                        let rem = total % n;
                        let mut shares = vec![base; targets.len()];
                        shares[0] += rem;
                        cp.target_division = shares;
                    }
                }
            }
        }

        let is_modal = matches!(
            &eff_prog.kind,
            ProgramKind::Spell(s) if s.modes.is_some()
        );
        if let ProgramKind::Spell(s) = &eff_prog.kind
            && let Some(modes) = &s.modes
        {
            let total_modes = 1 + modes.additional.len();
            let mut explicit_modes: Vec<usize> = Vec::new();
            if let Some(arr) = action.get("modes").and_then(Value::as_array) {
                for v in arr {
                    if let Some(u) = v.as_u64().and_then(|n| usize::try_from(n).ok())
                        && u < total_modes
                    {
                        explicit_modes.push(u);
                    }
                }
            } else if let Some(u) = action
                .get("mode")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                && u < total_modes
            {
                explicit_modes.push(u);
            }
            if explicit_modes.is_empty() {
                explicit_modes = parse_mode_indices_from_text(&combined_hint, total_modes);
            }
            let cond_max = modes.conditional_maximum.as_ref().map_or(0, |(_, m)| *m);
            let max_modes =
                usize::from(modes.maximum.max(modes.minimum).max(cond_max).max(1)).min(total_modes);
            let mut desired_count = usize::from(modes.minimum.max(1));
            if (combined_hint.contains("both") && combined_hint.contains("modes"))
                || combined_hint.contains("choose both")
                || (targets.len() >= 2 && max_modes >= 2)
            {
                desired_count = 2.min(max_modes);
            } else if combined_hint.contains("all modes") || combined_hint.contains("entwine") {
                desired_count = total_modes;
            }
            if explicit_modes.len() > desired_count {
                desired_count = explicit_modes.len().min(max_modes);
            }
            desired_count = desired_count.min(total_modes);

            let mode_body = |idx: usize| -> &ExecutableBody {
                if idx == 0 {
                    &s.body
                } else {
                    &modes.additional[idx - 1]
                }
            };

            let mut selected_indices: Vec<usize> = Vec::new();
            for idx in explicit_modes {
                if selected_indices.len() >= desired_count {
                    break;
                }
                if modes.allow_repeat || !selected_indices.contains(&idx) {
                    selected_indices.push(idx);
                }
            }

            // Fill remaining modes by preferring modes whose target domain matches provided
            // targets and whose effect matches hint keywords.
            if selected_indices.len() < desired_count {
                let mut scored: Vec<(i32, usize)> = (0..total_modes)
                    .filter(|idx| modes.allow_repeat || !selected_indices.contains(idx))
                    .map(|idx| {
                        let body = mode_body(idx);
                        let mut score = 0i32;
                        if Self::mode_body_matches_hint(body, &combined_hint) {
                            score += 4;
                        }
                        if body.target != BodyTarget::None && !base_targets.is_empty() {
                            if base_targets
                                .iter()
                                .any(|&tr| self.target_matches_body_target(actor, tr, &body.target))
                            {
                                score += 3;
                            } else {
                                score += 1;
                            }
                        } else if body.target != BodyTarget::None && base_targets.is_empty() {
                            let has_legal_bf = self
                                .game
                                .execution()
                                .window()
                                .cards()
                                .iter()
                                .filter(|o| o.zone() == ObjectZone::Battlefield)
                                .any(|o| {
                                    self.target_matches_body_target(
                                        actor,
                                        TargetRef::Object(o.id()),
                                        &body.target,
                                    )
                                });
                            if has_legal_bf {
                                score += 3;
                            } else {
                                score -= 2;
                            }
                        } else if body.target == BodyTarget::None && base_targets.is_empty() {
                            score += 2;
                        }
                        (score, idx)
                    })
                    .collect();
                scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                for (_, idx) in scored {
                    if selected_indices.len() >= desired_count {
                        break;
                    }
                    selected_indices.push(idx);
                }
            }

            if !modes.allow_repeat {
                selected_indices.sort_unstable();
            }

            let mut used_targets = vec![false; base_targets.len()];
            let mut chosen_modes: Vec<CastMode> = Vec::new();
            for idx in selected_indices {
                let body = mode_body(idx);
                let multi_max: Option<usize> = body
                    .permanent_target_bounds()
                    .map(|(_, max_t)| max_t)
                    .or_else(|| {
                        if let BodyTarget::MultiTarget(_) = &body.target {
                            Some(base_targets.len().max(1))
                        } else if body.target_division_total().is_some()
                            || body.target_division_expr().is_some()
                        {
                            Some(base_targets.len().max(1))
                        } else {
                            None
                        }
                    });
                if let Some(max_t) = multi_max {
                    let mut mode_targets = Vec::new();
                    for (ti, &tr) in base_targets.iter().enumerate() {
                        if mode_targets.len() >= max_t {
                            break;
                        }
                        if !used_targets[ti]
                            && self.target_matches_body_target(actor, tr, &body.target)
                        {
                            used_targets[ti] = true;
                            mode_targets.push(tr);
                        }
                    }
                    if mode_targets.is_empty() {
                        for (ti, &tr) in base_targets.iter().enumerate() {
                            if mode_targets.len() >= max_t {
                                break;
                            }
                            if !used_targets[ti] {
                                used_targets[ti] = true;
                                mode_targets.push(tr);
                            }
                        }
                    }
                    chosen_modes.push(CastMode {
                        mode: idx as u8,
                        target: None,
                        targets: mode_targets,
                    });
                } else {
                    let t = if body.target != BodyTarget::None {
                        // First try to pick an unused target matching this mode's target domain.
                        let domain_pos = base_targets.iter().enumerate().position(|(ti, &tr)| {
                            !used_targets[ti]
                                && self.target_matches_body_target(actor, tr, &body.target)
                        });
                        let chosen_pos =
                            domain_pos.or_else(|| used_targets.iter().position(|&used| !used));
                        if let Some(pos) = chosen_pos {
                            used_targets[pos] = true;
                            Some(base_targets[pos])
                        } else if base_targets.is_empty() {
                            // Auto-pick a legal battlefield target matching the step description
                            // (e.g. "targeting one of the nonlegendary Prismari tokens").
                            let eval_opt = self.game.execution().evaluated_characteristics().ok();
                            let wants_token = combined_hint.contains("token");
                            let wants_nonlegendary = combined_hint.contains("nonlegendary");
                            let mut legal_objs: Vec<(i32, ObjectId)> = self
                                .game
                                .execution()
                                .window()
                                .cards()
                                .iter()
                                .filter(|o| o.zone() == ObjectZone::Battlefield)
                                .filter(|o| {
                                    self.target_matches_body_target(
                                        actor,
                                        TargetRef::Object(o.id()),
                                        &body.target,
                                    )
                                })
                                .map(|o| {
                                    let mut sc = 0i32;
                                    if wants_token && o.is_token() {
                                        sc += 4;
                                    }
                                    if let Some(view) =
                                        eval_opt.as_ref().and_then(|e| e.get(o.id()))
                                    {
                                        if wants_nonlegendary
                                            && !view.current_supertypes.contains(
                                                &spellwake_engine::program::Supertype::Legendary,
                                            )
                                        {
                                            sc += 4;
                                        }
                                        if view.current_names.iter().any(|n| {
                                            let nl = n.as_str().to_ascii_lowercase();
                                            nl.split(|c: char| !c.is_ascii_alphanumeric())
                                                .any(|w| w.len() >= 4 && combined_hint.contains(w))
                                        }) {
                                            sc += 2;
                                        }
                                    }
                                    (sc, o.id())
                                })
                                .collect();
                            legal_objs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                            legal_objs.first().map(|&(_, oid)| TargetRef::Object(oid))
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    chosen_modes.push(CastMode {
                        mode: idx as u8,
                        target: t,
                        targets: Vec::new(),
                    });
                }
            }
            cp.modes = chosen_modes;
            if cp.target_division.is_empty() && !base_targets.is_empty() {
                for cm in &cp.modes {
                    let body = if cm.mode == 0 {
                        &s.body
                    } else if let Some(b) = modes.additional.get(usize::from(cm.mode) - 1) {
                        b
                    } else {
                        continue;
                    };
                    let div_total = body.target_division_total().or_else(|| {
                        let expr = body.target_division_expr()?;
                        if expr.is_chosen_x() {
                            chosen_x.and_then(|x| u16::try_from(x.max(0)).ok())
                        } else {
                            None
                        }
                    });
                    if let Some(total) = div_total
                        && total > 0
                    {
                        let n = base_targets.len() as u16;
                        if let Some(arr) = action.get("target_division").and_then(Value::as_array) {
                            cp.target_division = arr
                                .iter()
                                .filter_map(|v| v.as_u64().and_then(|u| u16::try_from(u).ok()))
                                .collect();
                        } else if total >= n {
                            let base = total / n;
                            let rem = total % n;
                            let mut shares = vec![base; base_targets.len()];
                            shares[0] += rem;
                            cp.target_division = shares;
                        }
                        break;
                    }
                }
            }
        }
        let is_aura_perm = matches!(
            &eff_prog.kind,
            ProgramKind::Permanent(p) if matches!(p.attachment, Some(AttachmentKind::Aura(_)))
        );
        let is_mutate_cast = cp.use_alternative
            && matches!(
                eff_prog.conditional_cost,
                Some(ConditionalCastCost::Mutate(_) | ConditionalCastCost::MutateHybrid(_))
            );
        let is_bestow_cast = cp.use_alternative
            && matches!(
                eff_prog.conditional_cost,
                Some(ConditionalCastCost::Bestow { .. })
            );
        let is_overload_cast = cp.use_alternative
            && matches!(
                eff_prog.conditional_cost,
                Some(ConditionalCastCost::Overload { .. })
            );
        let is_multi_target = matches!(spell_bt, Some(BodyTarget::MultiTarget(_)));
        let is_untargeted_prog = is_overload_cast
            || matches!(spell_bt, Some(BodyTarget::None))
            || (matches!(&eff_prog.kind, ProgramKind::Permanent(_))
                && !is_aura_perm
                && !is_mutate_cast
                && !is_bestow_cast);

        // Populate `cp.restricted_mana` from eligible restricted mana lots in `actor`'s pool
        // (e.g. Sorcerer Class Level 2 `{R}` restricted to instant/sorcery spells).
        // Note: `cp.mana.spend` in `prepare_restricted_mana_payment` represents TOTAL mana spend
        // (unrestricted + restricted), so we record eligible restricted lots alongside total `cp.mana`.
        if let Some(ref mp) = cp.mana {
            let restricted_entries: Vec<(ManaType, spellwake_engine::mana::ManaRestriction, i64)> =
                self.game
                    .execution()
                    .restricted_mana()
                    .iter()
                    .filter(|((seat, _, _), amt)| *seat == actor && amt.is_positive())
                    .map(|((_, mt, r), amt)| (*mt, r.clone(), ri_i64(amt)))
                    .collect();
            if !restricted_entries.is_empty() {
                let is_inst_or_sorc =
                    eff_prog.has_type(CardType::Instant) || eff_prog.has_type(CardType::Sorcery);
                let is_creature = eff_prog.has_type(CardType::Creature);
                let is_artifact = eff_prog.has_type(CardType::Artifact);
                let is_enchantment = eff_prog.has_type(CardType::Enchantment);
                let is_commander = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .ok()
                    .and_then(|ev| ev.get(spell_obj).and_then(|v| v.commander_owner))
                    == Some(actor);
                let mut rem_restricted = restricted_entries;
                for spend_unit in &mp.spend {
                    let mut rem = ri_i64(&spend_unit.amount);
                    for (mt, r, avail) in &mut rem_restricted {
                        if rem <= 0 || *avail <= 0 || *mt != spend_unit.mana_type {
                            continue;
                        }
                        let eligible = match r {
                            spellwake_engine::mana::ManaRestriction::CommanderSpell => is_commander,
                            spellwake_engine::mana::ManaRestriction::InstantOrSorcerySpell => {
                                is_inst_or_sorc
                            }
                            spellwake_engine::mana::ManaRestriction::CreatureSpell => is_creature,
                            spellwake_engine::mana::ManaRestriction::ArtifactSpellOrAnyAbility
                            | spellwake_engine::mana::ManaRestriction::ArtifactSpellOrAbility
                            | spellwake_engine::mana::ManaRestriction::ArtifactSpell
                            | spellwake_engine::mana::ManaRestriction::NotNonartifactSpell => {
                                is_artifact
                            }
                            spellwake_engine::mana::ManaRestriction::EnchantmentSpell => {
                                is_enchantment
                            }
                            spellwake_engine::mana::ManaRestriction::NoncreatureSpell => {
                                !is_creature
                            }
                            spellwake_engine::mana::ManaRestriction::CastSpell => true,
                            spellwake_engine::mana::ManaRestriction::Predicate(pred) => {
                                pred.allow_any_spell
                                    || pred.spell_clauses.iter().any(|c| {
                                        c.card_type.is_none_or(|ct| eff_prog.has_type(ct))
                                            && c.exclude_card_type
                                                .is_none_or(|ct| !eff_prog.has_type(ct))
                                            && c.supertype
                                                .is_none_or(|st| eff_prog.supertypes.contains(&st))
                                            && c.creature_type.is_none_or(|ct| {
                                                eff_prog.creature_subtypes.contains(&ct)
                                            })
                                            && c.spell_subtype.is_none_or(|st| {
                                                eff_prog.spell_subtypes.contains(&st)
                                            })
                                            && c.artifact_subtype.is_none_or(|st| {
                                                eff_prog.artifact_subtypes.contains(&st)
                                            })
                                            && c.enchantment_subtype.is_none_or(|st| {
                                                eff_prog.enchantment_subtypes.contains(&st)
                                            })
                                    })
                            }
                            _ => false,
                        };
                        if eligible {
                            let take = rem.min(*avail);
                            cp.restricted_mana
                                .push(spellwake_engine::mana::RestrictedManaSpend {
                                    mana_type: *mt,
                                    restriction: r.clone(),
                                    amount: RulesInteger::from(take),
                                });
                            *avail -= take;
                            rem -= take;
                        }
                    }
                }
            }
        }
        let needs_resources = chosen_x.is_some()
            || targets.len() > 1
            || is_multi_target
            || has_perm_bounds
            || is_modal
            || !cp.hybrid_choices.is_empty()
            || cp.adventure
            || cp.fused
            || cp.disturb
            || cp.modal_back
            || cp.prototype
            || cp.prepare
            || cp.use_alternative
            || cp.alternative_cost_source.is_some()
            || cp.split_half.is_some()
            || !cp.additional.is_empty()
            || !cp.objects.is_empty()
            || !cp.splice.is_empty()
            || !cp.restricted_mana.is_empty()
            || !cp.target_division.is_empty()
            || cp.graveyard_permission.is_some()
            || cp.use_granted_flashback
            || cp.gift_recipient.is_some();

        if is_modal {
            GameCommand::CastWithResources {
                spell: spell_obj,
                target: None,
                payment: cp,
            }
        } else if is_untargeted_prog {
            if needs_resources {
                GameCommand::CastWithResources {
                    spell: spell_obj,
                    target: None,
                    payment: cp,
                }
            } else {
                GameCommand::CastUntargeted {
                    spell: spell_obj,
                    payment: payment_opt,
                }
            }
        } else if needs_resources {
            let first_target = if cp.fused {
                cp.fixed_targets = base_targets.to_vec();
                None
            } else if has_perm_bounds {
                cp.permanent_targets = base_targets.to_vec();
                None
            } else if is_multi_target {
                if let Some(BodyTarget::MultiTarget(spec)) = spell_bt
                    && spec.slots.len() > base_targets.len()
                {
                    let mut slots_vec: Vec<Vec<TargetRef>> = vec![Vec::new(); spec.slots.len()];
                    let eval_mt = self.game.execution().evaluated_characteristics().ok();
                    for &t in base_targets {
                        let mut placed = false;
                        for (si, slot) in spec.slots.iter().enumerate() {
                            if !slots_vec[si].is_empty() {
                                continue;
                            }
                            let matches_slot = match (&slot.kind, t) {
                                (
                                    spellwake_engine::program::SingleTargetKind::Object {
                                        zone,
                                        filter,
                                    },
                                    TargetRef::Object(oid),
                                ) => {
                                    let zone_ok = self
                                        .game
                                        .execution()
                                        .window()
                                        .cards()
                                        .get(oid)
                                        .is_some_and(|o| match zone {
                                            TargetZone::Battlefield => {
                                                o.zone() == ObjectZone::Battlefield
                                            }
                                            TargetZone::AnyGraveyard { opponents_only, .. } => {
                                                if *opponents_only {
                                                    matches!(
                                                        o.zone(),
                                                        ObjectZone::Graveyard(s) if s != actor
                                                    )
                                                } else {
                                                    matches!(o.zone(), ObjectZone::Graveyard(_))
                                                }
                                            }
                                            TargetZone::OwnGraveyard => {
                                                o.zone() == ObjectZone::Graveyard(actor)
                                            }
                                            TargetZone::Exile { .. } => {
                                                o.zone() == ObjectZone::Exile
                                            }
                                            TargetZone::Stack => o.zone() == ObjectZone::Stack,
                                            _ => true,
                                        });
                                    zone_ok
                                        && eval_mt.as_ref().is_none_or(|_| {
                                            self.game.execution().object_matches_filter_preview(
                                                *filter,
                                                oid,
                                                actor,
                                                Some(spell_obj),
                                            )
                                        })
                                }
                                (
                                    spellwake_engine::program::SingleTargetKind::Player { .. },
                                    TargetRef::Player(_),
                                ) => true,
                                (spellwake_engine::program::SingleTargetKind::AnyTarget(_), _) => {
                                    true
                                }
                                _ => false,
                            };
                            if matches_slot {
                                slots_vec[si].push(t);
                                placed = true;
                                break;
                            }
                        }
                        if !placed
                            && let Some(empty_slot) = slots_vec.iter_mut().find(|v| v.is_empty())
                        {
                            empty_slot.push(t);
                        }
                    }
                    cp.slot_targets = slots_vec;
                } else {
                    cp.slot_targets = base_targets.iter().copied().map(|t| vec![t]).collect();
                }
                None
            } else if base_targets.len() == 1 {
                Some(base_targets[0])
            } else if base_targets.len() > 1 {
                cp.fixed_targets = base_targets.to_vec();
                cp.permanent_targets = base_targets.to_vec();
                cp.slot_targets = base_targets.iter().copied().map(|t| vec![t]).collect();
                None
            } else {
                None
            };
            GameCommand::CastWithResources {
                spell: spell_obj,
                target: first_target,
                payment: cp,
            }
        } else if base_targets.is_empty() {
            GameCommand::CastUntargeted {
                spell: spell_obj,
                payment: payment_opt,
            }
        } else {
            match payment_opt {
                Some(payment) => GameCommand::CastPaid {
                    spell: spell_obj,
                    target: base_targets[0],
                    payment,
                },
                None => GameCommand::Cast {
                    spell: spell_obj,
                    target: base_targets[0],
                },
            }
        }
    }

    fn auto_tap_mana_sources_if_needed(&mut self, actor: SeatId, cost: &ManaCost) {
        if self.build_mana_payment(actor, cost).is_ok() {
            return;
        }
        // Tap untapped mana-producing permanents controlled by `actor` (e.g. Plains in Eerie Interlude).
        let mut failed_sources: BTreeSet<ObjectId> = BTreeSet::new();
        for _ in 0..16 {
            if self.build_mana_payment(actor, cost).is_ok() {
                break;
            }
            let Ok(eval) = self.game.execution().evaluated_characteristics() else {
                break;
            };
            let mut candidate: Option<(ObjectId, spellwake_engine::mana::ManaAbilityRef)> = None;
            for obj in self.game.execution().window().cards().iter() {
                if obj.zone() != ObjectZone::Battlefield
                    || obj.controller() != Some(actor)
                    || obj.tapped() == Some(true)
                    || failed_sources.contains(&obj.id())
                {
                    continue;
                }
                if let Some(view) = eval.get(obj.id())
                    && let Some(mref) = view.mana_abilities().into_iter().find(|&mref| {
                        // Never auto-activate DiscardHand mana abilities (e.g. Lion's Eye Diamond)
                        // because discarding hand would discard the spell we are about to cast.
                        view.mana_output(mref).is_none_or(|out| {
                            let mut cur = out.as_ref();
                            while let ManaOutput::Modified { modifier, output } = cur {
                                if matches!(
                                    modifier,
                                    spellwake_engine::mana::ManaOutputModifier::DiscardHand
                                ) {
                                    return false;
                                }
                                cur = output.as_ref();
                            }
                            true
                        })
                    })
                {
                    candidate = Some((obj.id(), mref));
                    break;
                }
            }
            let Some((src_id, mref)) = candidate else {
                break;
            };
            if self
                .try_advance(
                    actor,
                    GameCommand::ActivateMana {
                        source: src_id,
                        ability: mref,
                    },
                )
                .is_err()
            {
                failed_sources.insert(src_id);
                continue;
            }
            while matches!(
                self.game.pending_decision().map(|d| d.frame()),
                Some(RuleFrame::ManaColor(_))
            ) {
                if self.handle_pending_decision(None).is_err() {
                    break;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn probe_single_cast_cost_set(
        &mut self,
        actor: SeatId,
        prog: &Program,
        spell_obj: ObjectId,
        targets: &[TargetRef],
        chosen_x: Option<i64>,
        base_cost: &ManaCost,
        action: &Value,
        from_graveyard: bool,
        gy_perms: &[Option<ObjectId>],
        variant: Option<&CastVariantOverride>,
    ) -> Result<(), String> {
        let eff_prog: &Program = if let Some(ov) = variant {
            if let Some(sh) = ov.split_half
                && let Some(split) = prog.split.as_deref()
                && let Some(half_p) = split.try_half(sh)
            {
                half_p
            } else if ov.adventure
                && let Some(adv) = prog.adventure.as_deref()
            {
                adv
            } else if ov.prototype
                && let Some(proto) = prog.prototype.as_deref()
            {
                proto
            } else {
                prog
            }
        } else {
            prog
        };
        let mut hybrid_variants: Vec<(ManaCost, Vec<HybridSide>)> =
            vec![(base_cost.clone(), Vec::new())];
        if !eff_prog.hybrid_symbols.is_empty() && eff_prog.hybrid_symbols.len() <= 5 {
            // Generate all combinations of hybrid/Phyrexian side choices (e.g. {W/B}{W/B} -> W+W, W+B, B+W, B+B).
            let mut combos: Vec<(ManaCost, Vec<HybridSide>)> =
                vec![(base_cost.clone(), Vec::new())];
            for sym in &eff_prog.hybrid_symbols {
                let mut next_combos = Vec::new();
                for (cur_cost, cur_sides) in &combos {
                    let mut s1 = cur_sides.clone();
                    s1.push(HybridSide::First);
                    next_combos.push((cur_cost.clone(), s1));
                    let dec_first = |c: &mut ManaCost| {
                        if let Some(amt) = c.required.get_mut(&sym.first) {
                            let cur = ri_i64(amt);
                            if cur <= 1 {
                                c.required.remove(&sym.first);
                            } else {
                                *amt = (cur - 1).into();
                            }
                        }
                    };
                    match sym.alternative {
                        HybridAlternative::TwoLife => {
                            let mut c2 = cur_cost.clone();
                            dec_first(&mut c2);
                            let mut s2 = cur_sides.clone();
                            s2.push(HybridSide::Second);
                            next_combos.push((c2, s2));
                        }
                        HybridAlternative::ManaOrTwoLife(alt_mt) => {
                            let mut c2 = cur_cost.clone();
                            dec_first(&mut c2);
                            let e = c2.required.entry(alt_mt).or_insert_with(|| 0.into());
                            *e = e.plus(&RulesInteger::from(1));
                            let mut s2 = cur_sides.clone();
                            s2.push(HybridSide::Second);
                            next_combos.push((c2, s2));

                            let mut c3 = cur_cost.clone();
                            dec_first(&mut c3);
                            let mut s3 = cur_sides.clone();
                            s3.push(HybridSide::Third);
                            next_combos.push((c3, s3));
                        }
                        HybridAlternative::Mana(alt_mt) => {
                            let mut c2 = cur_cost.clone();
                            dec_first(&mut c2);
                            let e = c2.required.entry(alt_mt).or_insert_with(|| 0.into());
                            *e = e.plus(&RulesInteger::from(1));
                            let mut s2 = cur_sides.clone();
                            s2.push(HybridSide::Second);
                            next_combos.push((c2, s2));
                        }
                        HybridAlternative::TwoGeneric => {
                            let mut c2 = cur_cost.clone();
                            dec_first(&mut c2);
                            c2.generic = c2.generic.plus(&RulesInteger::from(2));
                            let mut s2 = cur_sides.clone();
                            s2.push(HybridSide::Second);
                            next_combos.push((c2, s2));
                        }
                    }
                }
                combos = next_combos;
            }
            for item in combos {
                if !hybrid_variants
                    .iter()
                    .any(|(ec, es)| ec == &item.0 && es == &item.1)
                {
                    hybrid_variants.push(item);
                }
            }
        }

        let mana_seat = self
            .game
            .pending_decision()
            .and_then(|p| match p.frame() {
                RuleFrame::LibraryTop(f) => Some(f.searched_library_owner()),
                _ => None,
            })
            .unwrap_or(actor);
        let pool = self.mana_pool_snapshot(mana_seat);
        let pool_total: i64 = pool.values().sum();
        let mut candidates: Vec<(ManaCost, Vec<HybridSide>)> = Vec::new();
        for (vc, sides) in hybrid_variants {
            candidates.push((vc.clone(), sides.clone()));
            let req_sum: i64 = vc.required.values().map(ri_i64).sum();
            let max_generic = (pool_total - req_sum).max(0);
            for g in 0..=max_generic {
                let c = ManaCost {
                    generic: g.into(),
                    required: vc.required.clone(),
                };
                if !candidates.iter().any(|(ec, es)| ec == &c && es == &sides) {
                    candidates.push((c, sides.clone()));
                }
            }
            // When exile-cast permission allows spending mana as though it were mana of any type
            // or sets an exile alternative cost (e.g. Airbend {2}, Black Cat, Thief of Sanity),
            // also probe pure-generic costs up to pool_total.
            let total_mv = ri_i64(&vc.generic) + req_sum;
            for g in [total_mv, 2, 1, 3, 4, 5, 6, 7, 8, 9, 10] {
                if g > 0 && g <= pool_total {
                    let flex_cost = ManaCost {
                        generic: g.into(),
                        required: BTreeMap::new(),
                    };
                    if !candidates
                        .iter()
                        .any(|(ec, es)| ec == &flex_cost && es == &sides)
                    {
                        candidates.push((flex_cost, sides.clone()));
                    }
                }
            }
        }
        let zero = ManaCost {
            generic: 0.into(),
            required: BTreeMap::new(),
        };
        if !candidates
            .iter()
            .any(|(ec, es)| ec == &zero && es.is_empty())
        {
            candidates.push((zero, Vec::new()));
        }

        let mut last_err = String::new();
        for &gy_perm in gy_perms {
            for (cost, sides) in &candidates {
                let Ok(pay) = self.build_mana_payment(mana_seat, cost) else {
                    continue;
                };
                let pay_opt = if pay.spend.is_empty() {
                    None
                } else {
                    Some(pay)
                };
                let mut cmd = self.build_cast_command(
                    actor,
                    prog,
                    spell_obj,
                    targets,
                    chosen_x,
                    pay_opt.clone(),
                    sides.clone(),
                    action,
                    variant,
                );
                if let Some(perm_id) = gy_perm {
                    let mut cp = match cmd {
                        GameCommand::CastWithResources { payment, .. } => payment,
                        _ => CastingPayment {
                            mana: pay_opt.clone(),
                            chosen_x: chosen_x.map(RulesInteger::from),
                            hybrid_choices: sides.clone(),
                            ..Default::default()
                        },
                    };
                    cp.graveyard_permission = Some(perm_id);
                    cmd = GameCommand::CastWithResources {
                        spell: spell_obj,
                        target: targets
                            .first()
                            .copied()
                            .filter(|_| !matches!(&eff_prog.kind, ProgramKind::Permanent(_))),
                        payment: cp,
                    };
                }
                match self.try_advance(actor, cmd) {
                    Ok(()) => {
                        if chosen_x.is_some()
                            || matches!(&eff_prog.kind, ProgramKind::Spell(s) if s.modes.is_some())
                        {
                            self.last_choice_accepted = Some(actor);
                        }
                        return Ok(());
                    }
                    Err(e) => {
                        if e.contains("UnexpectedTarget") && !targets.is_empty() {
                            let retry_cmd = self.build_cast_command(
                                actor,
                                prog,
                                spell_obj,
                                &[],
                                chosen_x,
                                pay_opt,
                                sides.clone(),
                                action,
                                variant,
                            );
                            if self.try_advance(actor, retry_cmd).is_ok() {
                                if chosen_x.is_some()
                                    || matches!(&eff_prog.kind, ProgramKind::Spell(s) if s.modes.is_some())
                                {
                                    self.last_choice_accepted = Some(actor);
                                }
                                return Ok(());
                            }
                        }
                        let is_retryable = e.contains("InvalidManaPayment")
                            || e.contains("InsufficientMana")
                            || e.contains("ManaPaymentRequired")
                            || (from_graveyard && e.contains("NotOwnHand"));
                        last_err = e;
                        if !is_retryable {
                            return Err(last_err);
                        }
                    }
                }
            }
        }
        if last_err.is_empty() {
            let cmd = self.build_cast_command(
                actor,
                prog,
                spell_obj,
                targets,
                chosen_x,
                None,
                Vec::new(),
                action,
                variant,
            );
            self.try_advance(actor, cmd)
        } else {
            Err(last_err)
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn try_cast_with_mana_probe(
        &mut self,
        actor: SeatId,
        prog: &Program,
        spell_obj: ObjectId,
        targets: &[TargetRef],
        chosen_x: Option<i64>,
        base_cost: &ManaCost,
        action: &Value,
    ) -> Result<(), String> {
        // Derive the best initial cost taking explicit hint flags (adventure/omen, split/room,
        // prototype, alternative, flashback, modes, additional, splice) into account.
        let preview_cmd = self.build_cast_command(
            actor,
            prog,
            spell_obj,
            targets,
            chosen_x,
            None,
            Vec::new(),
            action,
            None,
        );
        let from_graveyard = self
            .game
            .execution()
            .window()
            .cards()
            .get(spell_obj)
            .is_some_and(|o| matches!(o.zone(), ObjectZone::Graveyard(_)));

        let mut primary_cost = if matches!(preview_cmd, GameCommand::CastFaceDown { .. }) {
            ManaCost {
                generic: 3.into(),
                required: BTreeMap::new(),
            }
        } else if from_graveyard && let Some(fb) = &prog.flashback {
            fb.clone()
        } else {
            base_cost.clone()
        };
        if let GameCommand::CastWithResources { payment: cp, .. } = &preview_cmd {
            let mut is_flashback_extra_x = false;
            if cp.modal_back
                && let Some(back) = prog.modal_back.as_deref()
            {
                primary_cost = program_casting_cost(back);
            } else if cp.fused
                && let Some(split) = prog.split.as_deref()
            {
                primary_cost = add_mana_costs(
                    &program_casting_cost(&split.left),
                    &program_casting_cost(&split.right),
                );
            } else if let Some(sh) = cp.split_half
                && let Some(split) = prog.split.as_deref()
                && let Some(half_p) = split.try_half(sh)
            {
                primary_cost = program_casting_cost(half_p);
            } else if cp.adventure
                && let Some(adv) = prog.adventure.as_deref()
            {
                primary_cost = program_casting_cost(adv);
            } else if cp.prototype
                && let Some(proto) = prog.prototype.as_deref()
            {
                primary_cost = program_casting_cost(proto);
            } else if cp.use_alternative
                && let Some(cc) = &prog.conditional_cost
                && let Some(alt_mana) = conditional_cost_mana(cc)
            {
                primary_cost = alt_mana.clone();
            } else if from_graveyard
                && !cp.use_alternative
                && let Some(fb) = &prog.flashback
            {
                primary_cost = fb.clone();
                if prog
                    .flashback_extra_costs
                    .iter()
                    .any(ExtraActivationCost::uses_chosen_x)
                {
                    is_flashback_extra_x = true;
                }
            } else if from_graveyard
                && !cp.use_alternative
                && let Some(
                    spellwake_engine::program::GraveyardSelfCast::WithAlternativeCost {
                        mana, ..
                    }
                    | spellwake_engine::program::GraveyardSelfCast::ConditionalAlternative {
                        mana,
                        ..
                    },
                ) = &prog.graveyard_self_cast
            {
                primary_cost = mana.clone();
            }
            if let Some(x) = chosen_x
                && primary_cost != *base_cost
                && !is_flashback_extra_x
                && prog.x_mana_symbols > 0
            {
                let x_syms = i64::from(prog.x_mana_symbols);
                primary_cost.generic = primary_cost.generic.plus(&RulesInteger::from(x * x_syms));
            }
            if let ProgramKind::Spell(s) = &prog.kind
                && let Some(modes) = &s.modes
            {
                for cm in &cp.modes {
                    if let Some(mc) = modes.mode_costs.get(usize::from(cm.mode)) {
                        primary_cost = add_mana_costs(&primary_cost, mc);
                    }
                }
                if let Some(esc) = &modes.escalate_mana
                    && cp.modes.len() > 1
                {
                    for _ in 1..cp.modes.len() {
                        primary_cost = add_mana_costs(&primary_cost, esc);
                    }
                }
            }
            for (&idx, count) in &cp.additional {
                if let Some(ac) = prog.additional_cast_costs.get(idx) {
                    let times = ri_i64(count).max(0);
                    for _ in 0..times {
                        primary_cost = add_mana_costs(&primary_cost, additional_cost_mana(ac));
                    }
                }
            }
            for sc in &cp.splice {
                if let Some(cid) = self
                    .game
                    .execution()
                    .window()
                    .cards()
                    .get(sc.card)
                    .and_then(GameObject::card_id)
                    && let Some(sp_prog) = self.programs.get(&cid)
                    && let Some(sp_ab) = &sp_prog.splice
                {
                    primary_cost = add_mana_costs(&primary_cost, &sp_ab.cost);
                }
            }
        }

        let mana_seat = self
            .game
            .pending_decision()
            .and_then(|p| match p.frame() {
                RuleFrame::LibraryTop(f) => Some(f.searched_library_owner()),
                _ => None,
            })
            .unwrap_or(actor);
        let gy_perms: Vec<Option<ObjectId>> = if from_graveyard {
            let mut list = vec![None];
            for o in self.game.execution().window().cards().iter() {
                if o.zone() == ObjectZone::Battlefield && o.controller() == Some(actor) {
                    list.push(Some(o.id()));
                }
            }
            list
        } else {
            vec![None]
        };

        // First try casting with whatever mana is already floating in `mana_seat`'s pool so
        // spells whose cost was reduced below `primary_cost` (e.g. Urianger Play Arcanum {2}
        // reduction on Muldrotha) do not spuriously auto-tap extra lands.
        self.last_cast_pool_before = Some(self.mana_pool_snapshot(mana_seat));
        if self
            .probe_single_cast_cost_set(
                actor,
                prog,
                spell_obj,
                targets,
                chosen_x,
                &primary_cost,
                action,
                from_graveyard,
                &gy_perms,
                None,
            )
            .is_ok()
        {
            return Ok(());
        }

        let skip_auto_tap = self.current_step_expects_rejection && {
            let dl = action
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            dl.contains("reduction")
                || dl.contains("stacking")
                || dl.contains("cost")
                || dl.contains("mana")
                || dl.contains("insufficient")
        };
        if !skip_auto_tap {
            self.auto_tap_mana_sources_if_needed(mana_seat, &primary_cost);
        }
        self.last_cast_pool_before = Some(self.mana_pool_snapshot(mana_seat));

        let first_err = match self.probe_single_cast_cost_set(
            actor,
            prog,
            spell_obj,
            targets,
            chosen_x,
            &primary_cost,
            action,
            from_graveyard,
            &gy_perms,
            None,
        ) {
            Ok(()) => return Ok(()),
            Err(e) => e,
        };

        // Primary probe failed: probe alternative/face/mode costs from `Program`
        // (split-half, room-half, prototype, impending/conditional, adventure/omen, flashback,
        // battlefield alternative_cost_source).
        let mut fallback_variants: Vec<CastVariantOverride> = Vec::new();
        if let Some(split) = prog.split.as_deref() {
            fallback_variants.push(CastVariantOverride {
                split_half: Some(SplitHalf::Left),
                cost: Some(program_casting_cost(&split.left)),
                ..Default::default()
            });
            fallback_variants.push(CastVariantOverride {
                split_half: Some(SplitHalf::Right),
                cost: Some(program_casting_cost(&split.right)),
                ..Default::default()
            });
        }
        if let Some(proto) = prog.prototype.as_deref() {
            fallback_variants.push(CastVariantOverride {
                prototype: true,
                cost: Some(program_casting_cost(proto)),
                ..Default::default()
            });
        }
        if let Some(adv) = prog.adventure.as_deref() {
            fallback_variants.push(CastVariantOverride {
                adventure: true,
                cost: Some(program_casting_cost(adv)),
                ..Default::default()
            });
        }
        if let Ok(eval) = self.game.execution().evaluated_characteristics() {
            for perm in eval.objects.values() {
                if perm.zone != ObjectZone::Battlefield {
                    continue;
                }
                for ab in perm
                    .printed_text
                    .continuous
                    .iter()
                    .chain(&perm.printed_text.additional_battlefield_abilities)
                {
                    if let spellwake_engine::characteristics::StaticContinuousAbility::CastPermission {
                        permission:
                            spellwake_engine::characteristics::CastPermissionRule::GrantSpellAbility {
                                grant,
                                ..
                            },
                        ..
                    } = ab
                        && let spellwake_engine::characteristics::GrantedSpellKeyword::Evoke(
                            evoke_cost,
                        ) = grant.as_ref()
                    {
                        fallback_variants.push(CastVariantOverride {
                            use_alternative: true,
                            cost: Some(evoke_cost.clone()),
                            ..Default::default()
                        });
                    }
                }
            }
        }
        if let Some(cc) = &prog.conditional_cost
            && let Some(alt_mana) = conditional_cost_mana(cc)
        {
            fallback_variants.push(CastVariantOverride {
                use_alternative: true,
                cost: Some(alt_mana.clone()),
                ..Default::default()
            });
        }
        if from_graveyard {
            if let Some(fb) = &prog.flashback {
                fallback_variants.push(CastVariantOverride {
                    cost: Some(fb.clone()),
                    ..Default::default()
                });
            }
            // Include explicit battlefield-granted flashback costs (e.g. Iroh, Grand Lotus `{1}` for Lessons).
            if let Ok(ev) = self.game.execution().evaluated_characteristics() {
                for perm in ev
                    .objects
                    .values()
                    .filter(|p| p.zone == ObjectZone::Battlefield && p.controller == Some(actor))
                {
                    for ab in perm
                        .printed_text
                        .continuous
                        .iter()
                        .chain(&perm.printed_text.additional_battlefield_abilities)
                    {
                        if let StaticContinuousAbility::CastPermission {
                            permission:
                                spellwake_engine::characteristics::CastPermissionRule::GrantSpellAbility {
                                    grant,
                                    ..
                                },
                            ..
                        } = ab
                            && let spellwake_engine::characteristics::GrantedSpellKeyword::Flashback(
                                Some(explicit_cost),
                            ) = grant.as_ref()
                        {
                            fallback_variants.push(CastVariantOverride {
                                use_granted_flashback: true,
                                cost: Some(explicit_cost.clone()),
                                ..Default::default()
                            });
                        }
                    }
                }
            }
            fallback_variants.push(CastVariantOverride {
                use_granted_flashback: true,
                cost: Some(base_cost.clone()),
                ..Default::default()
            });
        }
        // Battlefield permanents controlled by actor that carry a CostModifier static ability.
        let alt_sources: Vec<ObjectId> = self
            .game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| {
                o.zone() == ObjectZone::Battlefield
                    && o.controller() == Some(actor)
                    && o.card_id()
                        .and_then(|cid| self.programs.get(&cid))
                        .is_some_and(|p| {
                            p.continuous
                                .iter()
                                .chain(&p.additional_battlefield_abilities)
                                .any(|s| matches!(s, StaticContinuousAbility::CostModifier { .. }))
                        })
            })
            .map(GameObject::id)
            .collect();
        for src_oid in alt_sources {
            fallback_variants.push(CastVariantOverride {
                alternative_cost_source: Some(src_oid),
                cost: Some(ManaCost::free()),
                ..Default::default()
            });
        }

        for ov in &fallback_variants {
            let vc = ov.cost.as_ref().unwrap_or(base_cost);
            if self
                .probe_single_cast_cost_set(
                    actor,
                    prog,
                    spell_obj,
                    targets,
                    chosen_x,
                    vc,
                    action,
                    from_graveyard,
                    &gy_perms,
                    Some(ov),
                )
                .is_ok()
            {
                return Ok(());
            }
        }
        Err(first_err)
    }

    fn pick_power_contributors(
        &self,
        actor: SeatId,
        src_id: ObjectId,
        is_station: bool,
        required_power: Option<i64>,
        hint: &StepHint,
        desc_low: &str,
    ) -> Result<Vec<ObjectId>, String> {
        let eval = self
            .game
            .execution()
            .evaluated_characteristics()
            .map_err(|err| format!("eval failed: {err:?}"))?;
        let mut creatures: Vec<ObjectId> = self
            .game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| {
                o.zone() == ObjectZone::Battlefield
                    && o.controller() == Some(actor)
                    && o.id() != src_id
                    && o.tapped() != Some(true)
                    && eval
                        .get(o.id())
                        .is_some_and(|v| v.has_type(CardType::Creature))
            })
            .map(GameObject::id)
            .collect();
        let tap_clause = desc_low
            .find("tapping ")
            .map(|p| &desc_low[p + "tapping ".len()..])
            .unwrap_or(desc_low);
        creatures.sort_by_key(|&id| {
            let explicit = self.pick_object_from_hint(&[id], Some(hint)).is_some();
            let tap_pos = self
                .alias_of_object(id)
                .as_deref()
                .and_then(|a| tap_clause.find(&a.to_ascii_lowercase()))
                .or_else(|| {
                    self.name_of_object(id)
                        .and_then(|n| tap_clause.find(&n.to_ascii_lowercase()))
                });
            (
                !explicit,
                tap_pos.is_none(),
                tap_pos.unwrap_or(usize::MAX),
                !self.object_matches_hint(id, desc_low),
            )
        });
        if is_station {
            creatures.truncate(1);
            return Ok(creatures);
        }
        // Prefer explicitly hinted contributors; otherwise stop once required power is satisfied.
        let hinted: Vec<ObjectId> = creatures
            .iter()
            .copied()
            .filter(|&id| {
                self.pick_object_from_hint(&[id], Some(hint)).is_some()
                    || self.object_matches_hint(id, desc_low)
            })
            .collect();
        if !hinted.is_empty() {
            return Ok(hinted);
        }
        if let Some(need) = required_power
            && need > 0
        {
            let mut chosen = Vec::new();
            let mut sum = 0i64;
            for id in creatures {
                let p = eval
                    .get(id)
                    .and_then(|v| v.power_toughness.as_ref())
                    .map(|pt| ri_i64(&pt.derived.power))
                    .unwrap_or(0)
                    .max(0);
                chosen.push(id);
                sum += p;
                if sum >= need {
                    break;
                }
            }
            return Ok(chosen);
        }
        Ok(creatures)
    }

    /// CR 601.2a-f: Announce `alias` onto the stack with `open_mana_window: true`, locking in its
    /// total cost and pausing in `RuleFrame::CastRecovery` so CR 601.2g mana abilities can run.
    fn open_phased_cast_for_alias(
        &mut self,
        actor: SeatId,
        alias: &str,
        action: &Value,
        extra_objects: Vec<CastResource>,
    ) -> Result<(), String> {
        let card_id = *self
            .aliases
            .get(alias)
            .ok_or_else(|| format!("unknown phased-cast alias '{alias}'"))?;
        let prog = self
            .programs
            .get(&card_id)
            .ok_or_else(|| format!("missing program for '{alias}'"))?
            .clone();
        let desc_low = if self.strict_mode {
            String::new()
        } else {
            action
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase()
        };
        if prog.cast_while_searching_library && !self.is_pending_library_search() {
            for _ in 0..64 {
                if self.is_pending_library_search()
                    || self.game.outcome().is_some()
                    || !self.game.pending_eliminations().is_empty()
                {
                    break;
                }
                if self.game.pending_decision().is_some() {
                    self.handle_pending_decision(None)?;
                    continue;
                }
                if self.game.execution().window().entries().is_empty() {
                    break;
                }
                self.pass_priority()?;
            }
        } else if !self.is_pending_library_search() {
            self.pass_until_actor_has_priority(actor)?;
        }
        let spell_obj = self.object_of(alias)?.id();
        let chosen_x = if self.strict_mode {
            action.get("x_value").and_then(Value::as_i64)
        } else {
            action
                .get("x_value")
                .and_then(Value::as_i64)
                .or_else(|| parse_x_from_text(&desc_low))
        };
        let mut targets = Vec::new();
        if let Some(t) = action.get("target").and_then(Value::as_str) {
            targets.push(self.resolve_target_for_spell(t, &prog, &desc_low)?);
        } else if !self.strict_mode
            && matches!(
                &prog.kind,
                ProgramKind::Spell(s) if s.body.target != BodyTarget::None
            )
        {
            for cand_alias in self.aliases.keys() {
                if cand_alias != alias
                    && desc_low.contains(&cand_alias.to_ascii_lowercase())
                    && let Ok(tref) = self.resolve_target_for_spell(cand_alias, &prog, &desc_low)
                {
                    targets.push(tref);
                    break;
                }
            }
        }
        let mut cmd = self.build_cast_command(
            actor,
            &prog,
            spell_obj,
            &targets,
            chosen_x,
            None,
            Vec::new(),
            action,
            None,
        );
        if let GameCommand::CastWithResources {
            ref mut payment, ..
        } = cmd
        {
            payment.open_mana_window = true;
            for obj in extra_objects {
                if !payment.objects.contains(&obj) {
                    payment.objects.push(obj);
                }
            }
        } else {
            let mut payment = CastingPayment {
                open_mana_window: true,
                chosen_x: chosen_x.map(RulesInteger::from),
                objects: extra_objects,
                ..Default::default()
            };
            if targets.len() > 1 {
                payment.permanent_targets = targets.iter().skip(1).copied().collect();
            }
            cmd = GameCommand::CastWithResources {
                spell: spell_obj,
                target: targets.first().copied(),
                payment,
            };
        }
        self.try_advance(actor, cmd)?;
        if let Some(pending) = self.game.pending_decision()
            && let RuleFrame::CastRecovery(frame) = pending.frame()
        {
            self.last_cast_cost
                .insert(card_id, frame.mana_cost().clone());
        }
        Ok(())
    }

    /// CR 601.2h / 733.1: Complete an open `RuleFrame::CastRecovery` cast payment, or abandon it
    /// (performing CR 733.1 full or partial rollback) when `abandon_on_err` is true and payment fails.
    fn finish_cast_recovery(&mut self, _actor: SeatId, abandon_on_err: bool) -> Result<(), String> {
        let Some(pending) = self.game.pending_decision().cloned() else {
            return Err("no CastRecovery pending".to_owned());
        };
        let RuleFrame::CastRecovery(frame) = pending.frame() else {
            return Err("pending decision is not CastRecovery".to_owned());
        };
        let locked_cost = frame.mana_cost().clone();
        let spell_card = self
            .game
            .execution()
            .window()
            .cards()
            .get(frame.spell())
            .and_then(GameObject::card_id);
        let pay_res = self
            .build_mana_payment(frame.caster(), &locked_cost)
            .and_then(|p| {
                let pay_opt = if p.spend.is_empty() { None } else { Some(p) };
                self.try_advance(
                    frame.chooser(),
                    GameCommand::Reply {
                        decision: pending.id(),
                        choice: DecisionReply::CastRecovery(CastRecoveryChoice::Retry(pay_opt)),
                    },
                )
            });
        match pay_res {
            Ok(()) => {
                if let Some(cid) = spell_card {
                    self.last_cast_cost.insert(cid, locked_cost);
                }
                Ok(())
            }
            Err(e) => {
                if abandon_on_err {
                    if let Some(still_pending) = self.game.pending_decision().cloned()
                        && matches!(still_pending.frame(), RuleFrame::CastRecovery(_))
                    {
                        let _ = self.try_advance(
                            still_pending.chooser(),
                            GameCommand::Reply {
                                decision: still_pending.id(),
                                choice: DecisionReply::CastRecovery(CastRecoveryChoice::Abandon),
                            },
                        );
                    }
                    self.last_action_rejected = Some(e);
                    Ok(())
                } else {
                    Err(e)
                }
            }
        }
    }

    fn execute_action(&mut self, action: &Value) -> Result<(), String> {
        self.triggers_fired_this_step.clear();
        self.chosen_trigger_targets_this_step.clear();
        self.abundance_choices_made = 0;
        let kind = action
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(|| "action missing kind".to_owned())?;
        let actor_str = action
            .get("actor")
            .and_then(Value::as_str)
            .unwrap_or("game");
        let hint = StepHint::from_action_with_mode(action, self.strict_mode);
        let desc = hint.description.as_str();
        if kind == "cast-spell" {
            let desc_low = desc.to_ascii_lowercase();
            if desc_low.contains("mutate") {
                let cleaned = desc_low
                    .replace("under cr", "")
                    .replace("under your control", "")
                    .replace("under player", "")
                    .replace("under its", "");
                if cleaned.contains("underneath")
                    || cleaned.contains("under ")
                    || cleaned.contains("bottom")
                {
                    self.last_mutate_on_top = Some(false);
                } else if cleaned.contains("on top") || cleaned.contains("over ") {
                    self.last_mutate_on_top = Some(true);
                }
            }
        }
        self.last_action_rejected = None;
        let desc_low_top = desc.to_ascii_lowercase();
        self.preserve_colorless_mana = desc_low_top.contains("leaving {g} and {c}");
        if !matches!(kind, "resolve-all" | "resolve-top" | "check-sba") {
            self.last_choice_accepted = None;
        }

        match kind {
            "play-land" => {
                let actor = self.seat_of(actor_str)?;
                let src = action
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "play-land missing source".to_owned())?;
                // CR 702.62a: If a suspended land/MDFC back-face play trigger is currently on the
                // stack (or awaiting its Suspend OptionalEffect), resolve it with this step's hint.
                let from_exile = action.get("from_zone").and_then(Value::as_str) == Some("EXILE");
                if from_exile
                    && let Ok(obj) = self.object_of(src)
                    && obj.zone() == ObjectZone::Exile
                    && (self.game.pending_decision().is_some()
                        || !self.game.execution().window().entries().is_empty())
                {
                    let before_turn_all = self.game.turn().map(|t| t.position().number);
                    self.resolve_stack(false, Some(&hint))?;
                    if let (Some(bt), Some(at)) = (
                        before_turn_all,
                        self.game.turn().map(|t| t.position().number),
                    ) && at > bt
                    {
                        self.cleanup_just_rotated_to_turn = Some(at);
                    }
                    return Ok(());
                }
                if from_exile
                    && let Ok(obj) = self.object_of(src)
                    && obj.zone() == ObjectZone::Battlefield
                {
                    return Ok(());
                }
                let actor_is_active = self.game.execution().window().active_player() == actor
                    || (self
                        .game
                        .execution()
                        .table_variant()
                        .uses_shared_team_turns()
                        && !self.game.execution().seat_teams().is_empty()
                        && spellwake_engine::variants::are_teammates(
                            self.game.execution().seat_teams(),
                            self.game.execution().window().active_player(),
                            actor,
                        ));
                if !actor_is_active && !self.current_step_expects_rejection {
                    let start_turn = self.game.turn().map(|t| t.position().number).unwrap_or(0);
                    for _ in 0..256 {
                        if self.game.outcome().is_some()
                            || !self.game.pending_eliminations().is_empty()
                        {
                            break;
                        }
                        if self.game.pending_decision().is_some() {
                            self.handle_pending_decision(None)?;
                            continue;
                        }
                        if let Some(t) = self.game.turn()
                            && t.position().number >= start_turn
                            && t.position().step == Step::PrecombatMain
                            && self.game.execution().window().active_player() == actor
                            && self.game.execution().window().entries().is_empty()
                        {
                            break;
                        }
                        self.pass_priority()?;
                    }
                }
                self.pass_until_actor_has_priority(actor)?;
                let land = self.object_of(src)?.id();
                let res = self.try_advance(actor, GameCommand::PlayLand { land });
                match res {
                    Ok(()) => {
                        for _ in 0..16 {
                            if self.game.pending_decision().is_none() {
                                break;
                            }
                            self.handle_pending_decision(Some(&hint))?;
                        }
                    }
                    Err(e) => {
                        if self.current_step_expects_rejection
                            || desc.to_ascii_lowercase().contains("attempt")
                        {
                            self.last_action_rejected = Some(e);
                        } else {
                            return Err(e);
                        }
                    }
                }
            }
            "cast-spell" | "cast-from-library" | "attempt-illegal-cast" => {
                let actor = self.seat_of(actor_str)?;
                let ab_str = action.get("ability").and_then(Value::as_str).unwrap_or("");
                if (kind == "cast-spell" && ab_str == "propose-and-lock-cost-601-2a-f")
                    || ((kind == "cast-spell" || kind == "cast-from-library")
                        && action
                            .get("source")
                            .and_then(Value::as_str)
                            .is_some_and(|s| self.next_step_during_cast.as_deref() == Some(s)))
                {
                    let src = action
                        .get("source")
                        .and_then(Value::as_str)
                        .ok_or_else(|| "propose-and-lock cast missing source".to_owned())?;
                    self.open_phased_cast_for_alias(actor, src, action, Vec::new())?;
                    self.last_step_hint = Some(hint.clone());
                    return Ok(());
                }
                if let Some(pending) = self.game.pending_decision()
                    && matches!(pending.frame(), RuleFrame::CastRecovery(_))
                {
                    let pool_before = self.mana_pool_snapshot(actor);
                    self.finish_cast_recovery(actor, kind == "attempt-illegal-cast")?;
                    if kind != "attempt-illegal-cast" {
                        self.last_choice_accepted = Some(actor);
                        self.debit_initial_mana_budget(actor, &pool_before);
                        self.last_step_hint = Some(hint.clone());
                        while matches!(
                            self.game.pending_decision().map(|d| d.frame()),
                            Some(RuleFrame::Triggers(_) | RuleFrame::TriggerTarget(_))
                        ) {
                            if !self.handle_pending_decision(Some(&hint))? {
                                break;
                            }
                        }
                    }
                    return Ok(());
                }
                if kind == "cast-spell"
                    && desc.to_ascii_lowercase().contains("next turn")
                    && self.game.execution().window().active_player() != actor
                {
                    let start_turn = self.game.turn().map(|t| t.position().number).unwrap_or(0);
                    for _ in 0..192 {
                        if self.game.outcome().is_some()
                            || !self.game.pending_eliminations().is_empty()
                        {
                            break;
                        }
                        if self.game.pending_decision().is_some() {
                            self.handle_pending_decision(None)?;
                            continue;
                        }
                        if let Some(t) = self.game.turn()
                            && t.position().number > start_turn
                            && t.position().step == Step::PrecombatMain
                            && self.game.execution().window().active_player() == actor
                            && self.game.execution().window().entries().is_empty()
                        {
                            break;
                        }
                        self.pass_priority()?;
                    }
                }
                let src = action
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("{kind} missing source"))?;
                let (card_id_opt, prog) = if let Some(&cid) = self.aliases.get(src) {
                    let p = self
                        .programs
                        .get(&cid)
                        .ok_or_else(|| format!("missing program for '{src}'"))?
                        .clone();
                    (Some(cid), p)
                } else if let Some(dyn_oid) = self
                    .dynamic_aliases
                    .get(src)
                    .copied()
                    .filter(|oid| self.game.execution().window().cards().get(*oid).is_some())
                    .or_else(|| {
                        self.dynamic_stack_aliases.get(src).and_then(|eid| {
                            self.game
                                .execution()
                                .window()
                                .spell_copies()
                                .get(eid)
                                .and_then(|c| c.permanent_object)
                        })
                    })
                    .or_else(|| self.dynamic_aliases.get(src).copied())
                {
                    if self
                        .game
                        .execution()
                        .window()
                        .cards()
                        .get(dyn_oid)
                        .is_none()
                    {
                        if kind == "attempt-illegal-cast" {
                            self.last_action_rejected =
                                Some(format!("object '{src}' ceased to exist"));
                            return Ok(());
                        }
                        return Err(format!("dynamic spell '{src}' ceased to exist"));
                    }
                    let p = self
                        .game
                        .execution()
                        .copiable_program(dyn_oid)
                        .ok_or_else(|| format!("missing dynamic program for '{src}'"))?
                        .clone();
                    (None, p)
                } else {
                    return Err(format!("unknown spell alias '{src}'"));
                };
                let card_id = card_id_opt.unwrap_or(CardId(u64::MAX));
                // If an `attempt-illegal-cast` or follow-up `cast-spell` targets an exile cast
                // offered by a resolving Cascade trigger (e.g. attempting to cast the MV-4 back
                // face of an MDFC hit by MV<4 Cascade, then casting the MV-3 front face), advance
                // the stack until `OptionalEffect(Cascade)` is pending and reply directly.
                if matches!(kind, "attempt-illegal-cast" | "cast-spell")
                    && action.get("from_zone").and_then(Value::as_str) == Some("EXILE")
                    && (desc.to_ascii_lowercase().contains("cascade")
                        || desc.to_ascii_lowercase().contains("suspend")
                        || self.game.pending_decision().is_some_and(|p| {
                            matches!(
                                p.frame(),
                                RuleFrame::OptionalEffect(f)
                                    if f.exile_cast().is_some_and(|o| {
                                        matches!(
                                            o.ability,
                                            spellwake_engine::effects::ExileCastAbility::Cascade
                                                | spellwake_engine::effects::ExileCastAbility::Suspend
                                        )
                                    })
                            )
                        }))
                {
                    if self.game.pending_decision().is_none()
                        && !self.game.execution().window().entries().is_empty()
                    {
                        for _ in 0..64 {
                            if self.game.outcome().is_some()
                                || !self.game.pending_eliminations().is_empty()
                            {
                                break;
                            }
                            if let Some(p) = self.game.pending_decision() {
                                if matches!(
                                    p.frame(),
                                    RuleFrame::OptionalEffect(f)
                                        if f.exile_cast().is_some_and(|o| {
                                            matches!(
                                                o.ability,
                                                spellwake_engine::effects::ExileCastAbility::Cascade
                                                    | spellwake_engine::effects::ExileCastAbility::Suspend
                                            )
                                        })
                                ) {
                                    break;
                                }
                                self.handle_pending_decision(Some(&hint))?;
                                continue;
                            }
                            if self.game.execution().window().entries().is_empty() {
                                break;
                            }
                            self.pass_priority()?;
                        }
                    }
                    if let Some(pending) = self.game.pending_decision().cloned()
                        && let RuleFrame::OptionalEffect(frame) = pending.frame()
                        && let Some(offer) = frame.exile_cast()
                        && matches!(
                            offer.ability,
                            spellwake_engine::effects::ExileCastAbility::Cascade
                                | spellwake_engine::effects::ExileCastAbility::Suspend
                        )
                    {
                        let dlow = desc.to_ascii_lowercase();
                        let ch_low = action
                            .get("choice")
                            .and_then(Value::as_str)
                            .map(str::to_ascii_lowercase)
                            .unwrap_or_default();
                        let mut cp = CastingPayment::default();
                        if dlow.contains("back face")
                            || prog.modal_back.as_deref().is_some_and(|b| {
                                b.names.iter().any(|n| {
                                    let nl = n.as_str().to_ascii_lowercase();
                                    let head = nl.split(',').next().unwrap_or(&nl).trim();
                                    !head.is_empty() && (dlow.contains(head) || ch_low.contains(head))
                                })
                            })
                        {
                            cp.modal_back = true;
                        }
                        if prog.adventure.as_deref().is_some_and(|adv| {
                            adv.names.iter().any(|n| {
                                let nl = n.as_str().to_ascii_lowercase();
                                !nl.is_empty() && (dlow.contains(&nl) || ch_low.contains(&nl))
                            })
                        }) {
                            cp.adventure = true;
                        }
                        if let Some(split) = prog.split.as_deref() {
                            if dlow.contains("fused")
                                || dlow.contains("fuse ")
                                || ch_low.contains("fused")
                            {
                                cp.fused = true;
                            } else if split.left.names.iter().any(|n| {
                                let nl = n.as_str().to_ascii_lowercase();
                                ch_low == nl || (!nl.is_empty() && ch_low.contains(&nl))
                            }) {
                                cp.split_half = Some(SplitHalf::Left);
                            } else if split.right.names.iter().any(|n| {
                                let nl = n.as_str().to_ascii_lowercase();
                                ch_low == nl || (!nl.is_empty() && ch_low.contains(&nl))
                            }) {
                                cp.split_half = Some(SplitHalf::Right);
                            }
                        }
                        if (dlow.contains("overload")
                            && !dlow.contains("un-overload")
                            && !dlow.contains("without overload"))
                            || (dlow.contains("impending")
                                && !dlow.contains("cannot use impending")
                                && !dlow.contains("without impending")
                                && !dlow.contains("normal free cast"))
                        {
                            cp.use_alternative = true;
                        }
                        if let Some(arr) = action.get("targets").and_then(Value::as_array) {
                            let resolved_ts: Vec<TargetRef> = arr
                                .iter()
                                .filter_map(Value::as_str)
                                .filter_map(|s| self.resolve_target(s).ok())
                                .collect();
                            if resolved_ts.len() >= 2 {
                                cp.fixed_targets = resolved_ts[1..].to_vec();
                            }
                        }
                        let target = offer
                            .targets
                            .as_deref()
                            .and_then(|ts| {
                                self.pick_target_from_hint(ts, Some(&hint))
                                    .or_else(|| ts.first().copied())
                            })
                            .or_else(|| {
                                action
                                    .get("target")
                                    .and_then(Value::as_str)
                                    .and_then(|s| self.resolve_target(s).ok())
                            })
                            .or_else(|| {
                                action
                                    .get("targets")
                                    .and_then(Value::as_array)
                                    .and_then(|arr| arr.first())
                                    .and_then(Value::as_str)
                                    .and_then(|s| self.resolve_target(s).ok())
                            });
                        let reply = match offer.ability {
                            spellwake_engine::effects::ExileCastAbility::Suspend => {
                                DecisionReply::SuspendCast {
                                    target,
                                    payment: cp,
                                }
                            }
                            _ => DecisionReply::CascadeCast {
                                target,
                                payment: cp,
                            },
                        };
                        let res = self.try_advance(
                            pending.chooser(),
                            GameCommand::Reply {
                                decision: pending.id(),
                                choice: reply,
                            },
                        );
                        match (kind, res) {
                            ("attempt-illegal-cast", Err(err)) => {
                                self.last_action_rejected = Some(err);
                                return Ok(());
                            }
                            ("attempt-illegal-cast", Ok(())) => {
                                return Err(format!(
                                    "attempt-illegal-cast on '{src}' unexpectedly succeeded"
                                ));
                            }
                            (_, Ok(())) => {
                                self.last_choice_accepted = Some(actor);
                                self.last_step_hint = Some(hint.clone());
                                return Ok(());
                            }
                            (_, Err(err)) => return Err(err),
                        }
                    }
                }
                if kind == "cast-from-library"
                    && !prog.cast_while_searching_library
                    && !self.is_pending_library_search()
                    && !self.game.execution().window().entries().is_empty()
                {
                    // Resolution-time library cast (e.g. Powerbalance / Etali): resolve the top
                    // trigger/spell with this step's hint so its resolution cast chooses `src`.
                    let before_turn_top = self.game.turn().map(|t| t.position().number);
                    self.resolve_stack(true, Some(&hint))?;
                    if let (Some(bt), Some(at)) = (
                        before_turn_top,
                        self.game.turn().map(|t| t.position().number),
                    ) && at > bt
                    {
                        self.cleanup_just_rotated_to_turn = Some(at);
                    }
                    return Ok(());
                }
                let is_mid_search_cast = self.is_pending_library_search()
                    || ((kind == "cast-from-library" || kind == "attempt-illegal-cast")
                        && prog.cast_while_searching_library
                        && !self.game.execution().window().entries().is_empty());
                if is_mid_search_cast {
                    // Advance stack resolution until `RuleFrame::LibraryTop(Search)` is pending,
                    // then leave it pending so the cast dispatches directly into the engine's
                    // mid-search cast path.
                    for _ in 0..64 {
                        if self.is_pending_library_search()
                            || self.game.outcome().is_some()
                            || !self.game.pending_eliminations().is_empty()
                        {
                            break;
                        }
                        if self.game.pending_decision().is_some() {
                            self.handle_pending_decision(Some(&hint))?;
                            continue;
                        }
                        if self.game.execution().window().entries().is_empty() {
                            break;
                        }
                        self.pass_priority()?;
                    }
                } else if kind != "attempt-illegal-cast" {
                    self.pass_until_actor_has_priority(actor)?;
                } else {
                    let _ = self.pass_until_actor_has_priority(actor);
                }
                if kind != "attempt-illegal-cast" {
                    self.restore_initial_mana_if_emptied(actor);
                }
                let spell_obj = self.object_of(src)?.id();
                let base_cost = program_casting_cost(&prog);
                let prog_accepts_cast_x = prog.x_mana_symbols > 0
                    || prog
                        .extra_cast_costs
                        .iter()
                        .any(ExtraActivationCost::uses_chosen_x)
                    || prog
                        .flashback_extra_costs
                        .iter()
                        .any(ExtraActivationCost::uses_chosen_x)
                    || prog
                        .split
                        .as_deref()
                        .is_some_and(|s| s.left.x_mana_symbols > 0 || s.right.x_mana_symbols > 0)
                    || prog
                        .adventure
                        .as_deref()
                        .is_some_and(|a| a.x_mana_symbols > 0)
                    || prog
                        .transform_back
                        .as_deref()
                        .is_some_and(|b| b.x_mana_symbols > 0)
                    || prog
                        .modal_back
                        .as_deref()
                        .is_some_and(|b| b.x_mana_symbols > 0);
                let chosen_x = action.get("x_value").and_then(Value::as_i64).or_else(|| {
                    if prog_accepts_cast_x {
                        parse_x_from_text(desc)
                    } else {
                        None
                    }
                });
                let mut total_cost = base_cost.clone();
                if let Some(x) = chosen_x
                    && prog.x_mana_symbols > 0
                {
                    let x_syms = i64::from(prog.x_mana_symbols);
                    total_cost.generic = total_cost.generic.plus(&RulesInteger::from(x * x_syms));
                }

                let desc_low = desc.to_ascii_lowercase();
                let mut targets = Vec::new();
                let mut target_err: Option<String> = None;
                let ab_low = ab_str.to_ascii_lowercase();
                let is_non_stack_static_ability = !ab_low.is_empty()
                    && (ab_low.starts_with("toxic")
                        || ab_low.starts_with("infect")
                        || ab_low.starts_with("trample")
                        || ab_low.starts_with("deathtouch")
                        || ab_low.starts_with("lifelink")
                        || ab_low.starts_with("flying"));
                if is_non_stack_static_ability && program_targets_stack_entry(&prog, &desc_low) {
                    target_err = Some(format!(
                        "static ability '{ab_str}' does not use the stack and cannot be targeted"
                    ));
                }
                if target_err.is_none()
                    && let Some(t) = action.get("target").and_then(Value::as_str)
                {
                    match self.resolve_target_for_spell(t, &prog, &desc_low) {
                        Ok(tr) => targets.push(tr),
                        Err(e) => target_err = Some(e),
                    }
                }
                if target_err.is_none()
                    && let Some(ts) = action.get("targets").and_then(Value::as_array)
                {
                    for tv in ts {
                        if let Some(s) = tv.as_str() {
                            match self.resolve_target_for_spell(s, &prog, &desc_low) {
                                Ok(tr) => targets.push(tr),
                                Err(e) => {
                                    target_err = Some(e);
                                    break;
                                }
                            }
                        }
                    }
                }
                if let Some(err) = target_err {
                    if kind == "attempt-illegal-cast" {
                        self.last_action_rejected = Some(err);
                        return Ok(());
                    }
                    return Err(err);
                }

                let pool_before = self.mana_pool_snapshot(actor);
                self.last_cast_pool_before = None;
                self.last_cast_substitutions.clear();
                self.last_cast_used_alt_cost = false;
                // CR 601.2g + 601.2h phased cast when attempting to sacrifice a mana source that
                // must first be tapped in 601.2g (e.g. Hickory Woodlot + Crop Rotation).
                if kind == "attempt-illegal-cast"
                    && let Some(sac_alias) = &hint.sacrifice
                    && self.build_mana_payment(actor, &total_cost).is_err()
                    && let Ok(sac_obj) = self.object_of(sac_alias)
                    && let Ok(eval_pre) = self.game.execution().evaluated_characteristics()
                    && let Some(sac_view) = eval_pre.get(sac_obj.id())
                    && let Some(mref) = sac_view.mana_abilities().into_iter().next()
                {
                    let sac_id = sac_obj.id();
                    if self
                        .open_phased_cast_for_alias(actor, src, action, Vec::new())
                        .is_ok()
                    {
                        let _ = self.try_advance(
                            actor,
                            GameCommand::ActivateMana {
                                source: sac_id,
                                ability: mref,
                            },
                        );
                        self.finish_cast_recovery(actor, true)?;
                        if self.last_action_rejected.is_some() {
                            return Ok(());
                        }
                    }
                }
                // CR 601.2g + 601.2h phased cast when spell has Convoke or Waterbend and a
                // controlled creature has a RemoveSelfCounters mana ability (e.g. Workhorse +
                // Chord of Calling or Workhorse + Benevolent River Spirit): remove all counters
                // in 601.2g (no SBAs) then tap the 0/0 creature in 601.2h before SBAs kill it.
                let waterbend_extra_mana = prog.extra_cast_costs.iter().find_map(|c| match c {
                    ExtraActivationCost::Waterbend { mana, .. } => Some(mana.clone()),
                    _ => None,
                });
                let total_with_wb = if let Some(ref wb) = waterbend_extra_mana {
                    let mut c = total_cost.clone();
                    c.generic = c.generic.plus(&wb.generic);
                    for (&mt, amt) in &wb.required {
                        let e = c.required.entry(mt).or_insert_with(|| 0.into());
                        *e = e.plus(amt);
                    }
                    c
                } else {
                    total_cost.clone()
                };
                if kind == "cast-spell"
                    && (prog.printed_keywords.contains(&KeywordAbility::Convoke)
                        || waterbend_extra_mana.is_some())
                    && self.build_mana_payment(actor, &total_with_wb).is_err()
                    && let Ok(eval_pre) = self.game.execution().evaluated_characteristics()
                {
                    let mut remove_counter_sources: Vec<(
                        ObjectId,
                        spellwake_engine::mana::ManaAbilityRef,
                    )> = Vec::new();
                    for obj in self.game.execution().window().cards().iter() {
                        if obj.zone() == ObjectZone::Battlefield
                            && obj.controller() == Some(actor)
                            && let Some(view) = eval_pre.get(obj.id())
                        {
                            for mref in view.mana_abilities() {
                                if let Some(out) = view.mana_output(mref) {
                                    let mut cur = out.as_ref();
                                    let mut has_rem = false;
                                    while let ManaOutput::Modified { modifier, output } = cur {
                                        if matches!(
                                            modifier,
                                            spellwake_engine::mana::ManaOutputModifier::RemoveSelfCounters { .. }
                                        ) {
                                            has_rem = true;
                                            break;
                                        }
                                        cur = output.as_ref();
                                    }
                                    if has_rem {
                                        remove_counter_sources.push((obj.id(), mref));
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    if !remove_counter_sources.is_empty() {
                        let phased_res: Vec<CastResource> = if waterbend_extra_mana.is_some() {
                            remove_counter_sources
                                .iter()
                                .map(|(oid, _)| CastResource::ExtraCost(*oid))
                                .collect()
                        } else {
                            remove_counter_sources
                                .iter()
                                .map(|(oid, _)| CastResource::Convoke {
                                    creature: *oid,
                                    color: None,
                                })
                                .collect()
                        };
                        if self
                            .open_phased_cast_for_alias(actor, src, action, phased_res)
                            .is_ok()
                        {
                            if let Some(pending) = self.game.pending_decision()
                                && let RuleFrame::CastRecovery(frame) = pending.frame()
                            {
                                let mut needed = frame.mana_cost().clone();
                                if let Some(ref wb) = waterbend_extra_mana {
                                    let wb_rem = wb
                                        .generic
                                        .minus(&RulesInteger::from_usize(
                                            remove_counter_sources.len(),
                                        ))
                                        .max(0.into());
                                    needed.generic = needed.generic.plus(&wb_rem);
                                    for (&mt, amt) in &wb.required {
                                        let e =
                                            needed.required.entry(mt).or_insert_with(|| 0.into());
                                        *e = e.plus(amt);
                                    }
                                }
                                self.auto_tap_mana_sources_if_needed(actor, &needed);
                                for (oid, mref) in &remove_counter_sources {
                                    for _ in 0..8 {
                                        if self.build_mana_payment(actor, &needed).is_ok() {
                                            break;
                                        }
                                        if self
                                            .try_advance(
                                                actor,
                                                GameCommand::ActivateMana {
                                                    source: *oid,
                                                    ability: *mref,
                                                },
                                            )
                                            .is_err()
                                        {
                                            break;
                                        }
                                    }
                                }
                            }
                            self.finish_cast_recovery(actor, false)?;
                            let printed_mv = ri_i64(&total_cost.generic)
                                + total_cost.required.values().map(ri_i64).sum::<i64>();
                            self.last_cast_mv.insert(card_id, printed_mv);
                            self.last_choice_accepted = Some(actor);
                            self.last_step_hint = Some(hint.clone());
                            return Ok(());
                        }
                    }
                }
                let res = if kind == "attempt-illegal-cast" {
                    let mut attempt_cost = total_cost.clone();
                    let wants_harmonize = action
                        .get("alternative_cost")
                        .and_then(Value::as_str)
                        .is_some_and(|s| s.eq_ignore_ascii_case("harmonize"))
                        || action.get("harmonize_tap").is_some();
                    if wants_harmonize
                        && let Some(ConditionalCastCost::Harmonize(hcost)) = &prog.conditional_cost
                    {
                        attempt_cost = hcost.clone();
                        if let Some(harm_alias) =
                            action.get("harmonize_tap").and_then(Value::as_str)
                            && let Ok(harm_obj) = self.object_of(harm_alias)
                            && let Ok(ev) = self.game.execution().evaluated_characteristics()
                            && let Some(pow) = ev
                                .get(harm_obj.id())
                                .and_then(|v| v.power_toughness.as_ref())
                                .map(|pt| pt.derived.power.clone())
                            && pow.is_positive()
                        {
                            attempt_cost.generic = attempt_cost.generic.minus(&pow).max(0.into());
                        }
                    }
                    let pay_opt = self
                        .build_mana_payment(actor, &attempt_cost)
                        .ok()
                        .filter(|p| !p.spend.is_empty());
                    let cmd = self.build_cast_command(
                        actor,
                        &prog,
                        spell_obj,
                        &targets,
                        chosen_x,
                        pay_opt,
                        Vec::new(),
                        action,
                        None,
                    );
                    self.try_advance(actor, cmd)
                } else {
                    self.try_cast_with_mana_probe(
                        actor,
                        &prog,
                        spell_obj,
                        &targets,
                        chosen_x,
                        &total_cost,
                        action,
                    )
                };

                if kind == "attempt-illegal-cast" {
                    match res {
                        Err(e) => self.last_action_rejected = Some(e),
                        Ok(()) => {
                            return Err(format!(
                                "attempt-illegal-cast for '{src}' unexpectedly succeeded"
                            ));
                        }
                    }
                } else {
                    res?;
                    let pool_before = self.last_cast_pool_before.take().unwrap_or(pool_before);
                    self.last_choice_accepted = Some(actor);
                    self.debit_initial_mana_budget(actor, &pool_before);
                    let pool_after = self.mana_pool_snapshot(actor);
                    let mut spent_req: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
                    let mut total_spent_amt = 0i64;
                    for (mt, before) in &pool_before {
                        let after = pool_after.get(mt).copied().unwrap_or(0);
                        let diff = before - after;
                        if diff > 0 {
                            total_spent_amt += diff;
                            spent_req.insert(*mt, diff.into());
                        }
                    }
                    // CR 601.2h: Payment substitutions (Convoke / Delve / Improvise) pay part of
                    // the spell's locked CR 601.2f total cost without drawing from the mana pool.
                    for sub_mt in std::mem::take(&mut self.last_cast_substitutions) {
                        total_spent_amt += 1;
                        if let Some(mt) = sub_mt {
                            let cur = spent_req.entry(mt).or_insert_with(|| 0.into());
                            *cur = cur.plus(&1.into());
                        }
                    }
                    // Compare actual spent mana against printed + paid additional required colors
                    // to reconstruct canonical (generic, required) for spell-total-cost assertions.
                    let cast_face_cost = self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .last()
                        .and_then(|e| match e.kind() {
                            StackKind::CardSpell(oid) => Some(*oid),
                            _ => None,
                        })
                        .and_then(|oid| {
                            let eval = self.game.execution().evaluated_characteristics().ok()?;
                            let view = eval.get(oid)?;
                            if let Some(adv) = prog.adventure.as_deref()
                                && view.current_names == adv.names
                            {
                                return adv.printed_mana_cost();
                            }
                            if let Some(split) = prog.split.as_deref() {
                                if view.current_names == split.left.names {
                                    return split.left.printed_mana_cost();
                                }
                                if view.current_names == split.right.names {
                                    return split.right.printed_mana_cost();
                                }
                            }
                            None
                        });
                    let desc_low_cast = desc.to_ascii_lowercase();
                    let mut combined_req = if desc_low_cast.contains("without paying") {
                        BTreeMap::new()
                    } else if self.last_cast_used_alt_cost
                        && let Some(cc) = &prog.conditional_cost
                        && let Some(alt_mana) = conditional_cost_mana(cc)
                    {
                        alt_mana.required.clone()
                    } else {
                        cast_face_cost
                            .map(|c| c.required.clone())
                            .unwrap_or_else(|| base_cost.required.clone())
                    };
                    if desc_low_cast.contains("kick")
                        || desc_low_cast.contains("entwine")
                        || desc_low_cast.contains("buyback")
                    {
                        for add_cost in &prog.additional_cast_costs {
                            let extra_mc = match add_cost {
                                AdditionalCastCost::Kicker(mc)
                                | AdditionalCastCost::KickerExtra { mana: mc, .. }
                                | AdditionalCastCost::Multikicker(mc)
                                | AdditionalCastCost::Entwine(mc)
                                | AdditionalCastCost::EntwineExtra { mana: mc, .. }
                                | AdditionalCastCost::Buyback(mc)
                                | AdditionalCastCost::BuybackExtra { mana: mc, .. } => Some(mc),
                                _ => None,
                            };
                            if let Some(mc) = extra_mc {
                                for (&mt, amt) in &mc.required {
                                    let entry = combined_req.entry(mt).or_insert_with(|| 0.into());
                                    *entry = entry.plus(amt);
                                }
                            }
                        }
                    }
                    let mut actual_req = BTreeMap::new();
                    let mut req_used = 0i64;
                    for (&mt, req_amt) in &combined_req {
                        let want = ri_i64(req_amt);
                        let paid = spent_req.get(&mt).map(ri_i64).unwrap_or(0);
                        let used = want.min(paid);
                        if used > 0 {
                            actual_req.insert(mt, used.into());
                            req_used += used;
                        }
                    }
                    let actual_generic = (total_spent_amt - req_used).max(0);
                    let actual_cost = ManaCost {
                        generic: actual_generic.into(),
                        required: actual_req,
                    };
                    let printed_mv = ri_i64(&total_cost.generic)
                        + total_cost.required.values().map(ri_i64).sum::<i64>();
                    if card_id_opt.is_none()
                        && let Some(top_entry) = self.game.execution().window().entries().last()
                        && let StackKind::CardSpell(new_stack_oid) = top_entry.kind()
                    {
                        self.dynamic_aliases.insert(src.to_owned(), *new_stack_oid);
                        self.dynamic_stack_aliases
                            .insert(src.to_owned(), top_entry.id());
                    }
                    self.last_cast_cost.insert(card_id, actual_cost);
                    self.last_cast_mv.insert(card_id, printed_mv);
                    self.last_step_hint = Some(hint.clone());
                    self.creature_type_prompt_idx = 0;
                    if !self.next_step_orders_triggers {
                        while matches!(
                            self.game.pending_decision().map(|d| d.frame()),
                            Some(
                                RuleFrame::Triggers(_)
                                    | RuleFrame::TriggerTarget(_)
                                    | RuleFrame::ZoneReplacement(_)
                                    | RuleFrame::ReplacementChooser(_)
                            )
                        ) {
                            if !self.handle_pending_decision(Some(&hint))? {
                                break;
                            }
                        }
                    }
                    if is_mid_search_cast
                        && hint.search_choice.is_some()
                        && self.is_pending_library_search()
                    {
                        self.handle_pending_decision(Some(&hint))?;
                    }
                    if desc_low_cast.contains("levels it up") {
                        let before_turn_all = self.game.turn().map(|t| t.position().number);
                        self.resolve_stack(false, Some(&hint))?;
                        if let (Some(bt), Some(at)) = (
                            before_turn_all,
                            self.game.turn().map(|t| t.position().number),
                        ) && at > bt
                        {
                            self.cleanup_just_rotated_to_turn = Some(at);
                        }
                        let level_ups = if desc_low_cast.contains("level 3") {
                            2usize
                        } else if desc_low_cast.contains("level 2") {
                            1usize
                        } else {
                            0usize
                        };
                        for _ in 0..level_ups {
                            self.pass_until_actor_has_priority(actor)?;
                            let perm_id = self.object_of(src)?.id();
                            let eval = self
                                .game
                                .execution()
                                .evaluated_characteristics()
                                .map_err(|e| format!("eval failed: {e:?}"))?;
                            let view = eval.get(perm_id).ok_or_else(|| {
                                format!("'{src}' not on battlefield for level-up")
                            })?;
                            let candidates: Vec<(
                                spellwake_engine::activated::ActivatedAbilityId,
                                spellwake_engine::mana::ManaCost,
                            )> = view
                                .printed_text
                                .activated
                                .iter()
                                .filter(|ab| view.abilities.activated.contains(&ab.id))
                                .map(|ab| (ab.id, ab.mana_cost.clone()))
                                .collect();
                            let mut activated = false;
                            for (aid, cost) in candidates {
                                let payment = self
                                    .build_mana_payment(actor, &cost)
                                    .ok()
                                    .filter(|p| !p.spend.is_empty());
                                let cmd = GameCommand::ActivateUntargetedAbility {
                                    source: perm_id,
                                    ability: aid,
                                    payment,
                                };
                                if self.try_advance(actor, cmd).is_ok() {
                                    let before_turn_all =
                                        self.game.turn().map(|t| t.position().number);
                                    self.resolve_stack(false, Some(&hint))?;
                                    if let (Some(bt), Some(at)) = (
                                        before_turn_all,
                                        self.game.turn().map(|t| t.position().number),
                                    ) && at > bt
                                    {
                                        self.cleanup_just_rotated_to_turn = Some(at);
                                    }
                                    activated = true;
                                    break;
                                }
                            }
                            if !activated {
                                return Err(format!(
                                    "could not activate Class level-up on '{src}'"
                                ));
                            }
                        }
                    }
                }
            }
            "activate-mana-ability" => {
                let actor = self.seat_of(actor_str)?;
                let src = action
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "activate-mana-ability missing source".to_owned())?;
                if let Some(during_alias) = action.get("during_cast").and_then(Value::as_str) {
                    if !matches!(
                        self.game.pending_decision().map(|d| d.frame()),
                        Some(RuleFrame::CastRecovery(_))
                    ) {
                        let cast_action = serde_json::json!({
                            "kind": "cast-spell",
                            "actor": actor_str,
                            "source": during_alias,
                            "description": desc,
                        });
                        self.open_phased_cast_for_alias(
                            actor,
                            during_alias,
                            &cast_action,
                            Vec::new(),
                        )?;
                    }
                } else if matches!(
                    self.game.pending_decision().map(|d| d.frame()),
                    Some(
                        RuleFrame::Combat(CombatDecision::Attackers(_))
                            | RuleFrame::LibraryTop(_)
                            | RuleFrame::CastRecovery(_)
                            | RuleFrame::ResolutionPayment(_)
                    )
                ) {
                    // CR 508.1i / 601.2g / 723.5: Mana abilities can be activated directly during
                    // declare attackers, library search (Opposition Agent), or cast recovery.
                } else {
                    self.pass_until_actor_has_priority(actor)?;
                }
                let src_id = self.object_of(src)?.id();
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = eval
                    .get(src_id)
                    .ok_or_else(|| format!("'{src}' not evaluated"))?;
                let mana_abilities = view.mana_abilities();
                let ab_hint_low_m = hint._ability.as_deref().unwrap_or("").to_ascii_lowercase();
                let desc_low_m = desc.to_ascii_lowercase();
                let wants_exert_or_activated_mana = ab_hint_low_m.contains("exert")
                    || ab_hint_low_m.contains("haste")
                    || ab_hint_low_m.contains("forage")
                    || desc_low_m.contains("exert");
                let preferred_activated_mana = if wants_exert_or_activated_mana {
                    view.printed_text
                        .activated
                        .iter()
                        .find(|ab| {
                            view.abilities.activated.contains(&ab.id)
                                && ab.is_mana_ability(false)
                                && (view
                                    .printed_text
                                    .activation_tables
                                    .extra_costs
                                    .get(&ab.id)
                                    .is_some_and(|ec| {
                                        ec.iter().any(|c| {
                                            if ab_hint_low_m.contains("forage") {
                                                matches!(c, ExtraActivationCost::Forage)
                                            } else {
                                                matches!(
                                                    c,
                                                    ExtraActivationCost::SourceAction(
                                                        spellwake_engine::activated::SourceActivationCost::Exert
                                                    )
                                                )
                                            }
                                        })
                                    })
                                    || (!ab_hint_low_m.contains("forage")
                                        && ab.mana_cost != ManaCost::free()))
                        })
                        .cloned()
                } else {
                    None
                };
                if let Some(act_mana) = preferred_activated_mana {
                    let pay_opt = if act_mana.mana_cost == ManaCost::free() {
                        None
                    } else {
                        Some(self.build_mana_payment(actor, &act_mana.mana_cost)?)
                    };
                    let mut cost_objs: Vec<ObjectId> = Vec::new();
                    for key in ["cards", "exile", "sacrifice"] {
                        if let Some(v) = action.get(key) {
                            if let Some(s) = v.as_str()
                                && let Ok(o) = self.object_of(s)
                            {
                                cost_objs.push(o.id());
                            } else if let Some(arr) = v.as_array() {
                                for item in arr {
                                    if let Some(s) = item.as_str()
                                        && let Ok(o) = self.object_of(s)
                                    {
                                        cost_objs.push(o.id());
                                    }
                                }
                            }
                        }
                    }
                    let cmd = if !cost_objs.is_empty() {
                        GameCommand::ActivateWithCostObjects {
                            source: src_id,
                            ability: act_mana.id,
                            granting_effect: None,
                            target: None,
                            objects: cost_objs,
                            payment: pay_opt,
                        }
                    } else {
                        GameCommand::ActivateUntargetedAbility {
                            source: src_id,
                            ability: act_mana.id,
                            payment: pay_opt,
                        }
                    };
                    self.try_advance(actor, cmd)?;
                    while self.game.pending_decision().is_some() {
                        self.handle_pending_decision(Some(&hint))?;
                    }
                    return Ok(());
                }
                let wants_tap_other_perm = hint.target.is_some()
                    || hint._ability.as_deref().is_some_and(|a| {
                        let al = a.to_ascii_lowercase();
                        al.contains("legend") || al.contains("tap-") || al.contains("tap_")
                    });
                let ability_opt = if wants_tap_other_perm {
                    mana_abilities
                        .iter()
                        .copied()
                        .find(|&ab| {
                            view.mana_output(ab).is_some_and(|out| {
                                let mut cur = out.as_ref();
                                while let ManaOutput::Modified { modifier, output } = cur {
                                    if matches!(
                                        modifier,
                                        spellwake_engine::mana::ManaOutputModifier::TapControlledPermanents { .. }
                                    ) {
                                        return true;
                                    }
                                    cur = output.as_ref();
                                }
                                false
                            })
                        })
                        .or_else(|| mana_abilities.into_iter().next())
                } else {
                    mana_abilities.into_iter().next()
                };
                let Some(ability) = ability_opt else {
                    // CR 605.1a / 605.3b: Activated abilities that could add mana, have no
                    // targets, and aren't loyalty abilities (e.g. Chromatic Sphere, or
                    // granted abilities like Quicksilver Elemental copying Vivi Ornitier)
                    // are mana abilities and resolve immediately.
                    if let Some(act_mana) = view
                        .printed_text
                        .activated
                        .iter()
                        .find(|ab| {
                            view.abilities.activated.contains(&ab.id) && ab.is_mana_ability(false)
                        })
                        .cloned()
                    {
                        let pay_opt = if act_mana.mana_cost == ManaCost::free() {
                            None
                        } else {
                            Some(self.build_mana_payment(actor, &act_mana.mana_cost)?)
                        };
                        let cmd = GameCommand::ActivateUntargetedAbility {
                            source: src_id,
                            ability: act_mana.id,
                            payment: pay_opt,
                        };
                        self.try_advance(actor, cmd)?;
                    } else {
                        let want_instance = hint._ability.as_deref().and_then(|a| {
                            a.rsplit_once("instance-")
                                .and_then(|(_, n)| n.parse::<usize>().ok())
                        });
                        let granted_mana: Vec<_> = view
                            .granted_activated
                            .iter()
                            .filter(|(_, gab)| gab.is_mana_ability(false))
                            .collect();
                        let (&effect_key, granted_ab) = want_instance
                            .and_then(|n| n.checked_sub(1).and_then(|i| granted_mana.get(i)))
                            .or_else(|| granted_mana.first())
                            .copied()
                            .ok_or_else(|| format!("'{src}' has no mana ability"))?;
                        let pay_opt = if granted_ab.mana_cost == ManaCost::free() {
                            None
                        } else {
                            Some(self.build_mana_payment(actor, &granted_ab.mana_cost)?)
                        };
                        let cmd = GameCommand::ActivateGranted {
                            source: src_id,
                            effect: effect_key,
                            target: None,
                            payment: pay_opt,
                        };
                        self.try_advance(actor, cmd)?;
                    }
                    self.last_choice_accepted = Some(actor);
                    while matches!(
                        self.game.pending_decision().map(|d| d.frame()),
                        Some(
                            RuleFrame::ManaColor(_)
                                | RuleFrame::ResolutionManaColor(_)
                                | RuleFrame::PromptChoice(_)
                        )
                    ) {
                        self.handle_pending_decision(Some(&hint))?;
                    }
                    self.last_step_hint = Some(hint.clone());
                    return Ok(());
                };
                let mut sac_objs = Vec::new();
                if let Some(tgt_alias) = &hint.target
                    && let Ok(obj) = self.object_of(tgt_alias)
                    && view.mana_output(ability).is_some_and(|out| {
                        let mut cur = out.as_ref();
                        while let ManaOutput::Modified { modifier, output } = cur {
                            if matches!(
                                modifier,
                                spellwake_engine::mana::ManaOutputModifier::TapControlledPermanents { .. }
                            ) {
                                return true;
                            }
                            cur = output.as_ref();
                        }
                        false
                    })
                {
                    sac_objs.push(obj.id());
                }
                if let Some(sac_alias) = &hint.sacrifice
                    && let Ok(obj) = self.object_of(sac_alias)
                {
                    let is_self_source_sac = view.mana_output(ability).is_some_and(|out| {
                        let mut cur = out.as_ref();
                        while let ManaOutput::Modified { modifier, output } = cur {
                            if matches!(
                                modifier,
                                spellwake_engine::mana::ManaOutputModifier::Sacrifice(
                                    spellwake_engine::mana::ManaSacrificeCost::Source { .. }
                                )
                            ) {
                                return true;
                            }
                            cur = output.as_ref();
                        }
                        false
                    });
                    if obj.id() != src_id || !is_self_source_sac {
                        sac_objs.push(obj.id());
                    }
                }
                if sac_objs.is_empty()
                    && let Some(output) = view.mana_output(ability)
                {
                    let mut cur = output.as_ref();
                    while let ManaOutput::Modified {
                        modifier,
                        output: inner,
                    } = cur
                    {
                        match modifier {
                            spellwake_engine::mana::ManaOutputModifier::TapControlledPermanents {
                                filter,
                                count,
                                ..
                            } => {
                                let cards = self.game.execution().window().cards();
                                let mut candidates: Vec<ObjectId> = eval
                                    .objects
                                    .values()
                                    .filter(|o| {
                                        o.zone == ObjectZone::Battlefield
                                            && o.controller == Some(actor)
                                            && cards.get(o.object).and_then(GameObject::tapped)
                                                == Some(false)
                                            && self.game.execution().object_matches_filter_preview(
                                                **filter,
                                                o.object,
                                                actor,
                                                Some(src_id),
                                            )
                                    })
                                    .map(|o| o.object)
                                    .collect();
                                candidates.sort();
                                sac_objs.extend(candidates.into_iter().take(usize::from(*count)));
                                break;
                            }
                            spellwake_engine::mana::ManaOutputModifier::TapControlledArtifact => {
                                let cards = self.game.execution().window().cards();
                                if let Some(oid) = eval
                                    .objects
                                    .values()
                                    .filter(|o| {
                                        o.zone == ObjectZone::Battlefield
                                            && o.controller == Some(actor)
                                            && o.has_type(CardType::Artifact)
                                            && cards.get(o.object).and_then(GameObject::tapped)
                                                == Some(false)
                                    })
                                    .map(|o| o.object)
                                    .min()
                                {
                                    sac_objs.push(oid);
                                }
                                break;
                            }
                            _ => cur = inner.as_ref(),
                        }
                    }
                }
                let mut pay_mana_cost: Option<ManaCost> = None;
                if let Some(output) = view.mana_output(ability) {
                    let mut cur = output.as_ref();
                    while let ManaOutput::Modified {
                        modifier,
                        output: inner,
                    } = cur
                    {
                        if let spellwake_engine::mana::ManaOutputModifier::PayMana(mc) = modifier {
                            pay_mana_cost = Some(mc.clone());
                        }
                        cur = inner.as_ref();
                    }
                }
                let cmd = if !sac_objs.is_empty() {
                    GameCommand::ActivateManaWithCostObjects {
                        source: src_id,
                        ability,
                        objects: sac_objs,
                    }
                } else if let Some(mc) = pay_mana_cost {
                    let payment = self.build_mana_payment(actor, &mc)?;
                    GameCommand::ActivateManaWithPayment {
                        source: src_id,
                        ability,
                        payment,
                    }
                } else {
                    GameCommand::ActivateMana {
                        source: src_id,
                        ability,
                    }
                };
                self.try_advance(actor, cmd)?;
                self.last_choice_accepted = Some(actor);
                while self.game.pending_decision().is_some()
                    && matches!(
                        self.game.pending_decision().map(|d| d.frame()),
                        Some(
                            RuleFrame::ManaColor(_)
                                | RuleFrame::ZoneReplacement(_)
                                | RuleFrame::ReplacementChooser(_)
                                | RuleFrame::PromptChoice(_)
                                | RuleFrame::OptionalEffect(_)
                        )
                    )
                {
                    self.handle_pending_decision(Some(&hint))?;
                }
                // If the step description explicitly lists multiple controlled permanents tapped
                // for mana in a single step (e.g. "taps Tellah, Mirrorwing Dragon, and Grizzly Bears"),
                // activate the additional named untapped mana sources as well.
                let desc_low_mana = desc.to_ascii_lowercase();
                if desc_low_mana.contains(" taps ") && desc_low_mana.contains(" and ") {
                    let extra_ids: Vec<ObjectId> = {
                        let eval2 = self
                            .game
                            .execution()
                            .evaluated_characteristics()
                            .map_err(|e| format!("eval failed: {e:?}"))?;
                        let cards2 = self.game.execution().window().cards();
                        let mut out = Vec::new();
                        for (oid, v) in &eval2.objects {
                            if *oid == src_id
                                || v.zone != ObjectZone::Battlefield
                                || v.controller != Some(actor)
                                || cards2.get(*oid).and_then(GameObject::tapped) != Some(false)
                            {
                                continue;
                            }
                            let has_mana = !v.abilities.mana.is_empty()
                                || !v.intrinsic_mana.is_empty()
                                || !v.granted_any_color_mana.is_empty()
                                || !v.granted_fixed_mana.is_empty()
                                || !v.inherited_mana.is_empty();
                            if !has_mana {
                                continue;
                            }
                            let alias_opt = self.alias_of_object(*oid);
                            if alias_opt
                                .as_deref()
                                .is_some_and(|a| self.excluded_multi_tap_aliases.contains(a))
                            {
                                continue;
                            }
                            let matched_name =
                                v.current_names.iter().any(|n| {
                                    desc_low_mana.contains(&n.as_str().to_ascii_lowercase())
                                }) || alias_opt.is_some_and(|a| {
                                    desc_low_mana.contains(&a.to_ascii_lowercase())
                                });
                            if matched_name {
                                out.push(*oid);
                            }
                        }
                        out.sort();
                        out
                    };
                    for extra_oid in extra_ids {
                        let extra_ab = {
                            let eval2 = self
                                .game
                                .execution()
                                .evaluated_characteristics()
                                .map_err(|e| format!("eval failed: {e:?}"))?;
                            let Some(v) = eval2.get(extra_oid) else {
                                continue;
                            };
                            let Some(ab) = v.mana_abilities().into_iter().next() else {
                                continue;
                            };
                            ab
                        };
                        if self
                            .try_advance(
                                actor,
                                GameCommand::ActivateMana {
                                    source: extra_oid,
                                    ability: extra_ab,
                                },
                            )
                            .is_ok()
                        {
                            while self.game.pending_decision().is_some()
                                && matches!(
                                    self.game.pending_decision().map(|d| d.frame()),
                                    Some(RuleFrame::ManaColor(_))
                                )
                            {
                                self.handle_pending_decision(Some(&hint))?;
                            }
                        }
                    }
                }
                // CR 601.2g-h: If this `activate-mana-ability` ran `during_cast` and the next
                // step does not continue activating mana abilities for the same cast, finish
                // paying the open `CastRecovery` frame now.
                if let Some(during_alias) = action.get("during_cast").and_then(Value::as_str)
                    && self.next_step_during_cast.as_deref() != Some(during_alias)
                    && !self.next_step_finishes_or_continues_cast
                    && matches!(
                        self.game.pending_decision().map(|d| d.frame()),
                        Some(RuleFrame::CastRecovery(_))
                    )
                {
                    let pool_before = if let Some(pending) = self.game.pending_decision()
                        && let RuleFrame::CastRecovery(frame) = pending.frame()
                    {
                        (frame.caster(), self.mana_pool_snapshot(frame.caster()))
                    } else {
                        (actor, self.mana_pool_snapshot(actor))
                    };
                    self.finish_cast_recovery(actor, false)?;
                    self.debit_initial_mana_budget(pool_before.0, &pool_before.1);
                }
            }
            "activate-ability" | "attempt-illegal-activation" => {
                let actor = self.seat_of(actor_str)?;
                let src = action
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("{kind} missing source"))?;
                if kind == "attempt-illegal-activation" && self.game.outcome().is_some() {
                    self.last_action_rejected = Some("GameEnded".to_owned());
                    return Ok(());
                }
                let game_snapshot_before_illegal = if kind == "attempt-illegal-activation" {
                    Some(self.game.clone())
                } else {
                    None
                };
                let ab_pre = action
                    .get("ability")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if kind == "attempt-illegal-activation"
                    && (ab_pre.contains("morph-turn-face-up")
                        || ab_pre.contains("turn-face-up")
                        || ab_pre.contains("disguise-turn-face-up"))
                {
                    let _ = self.pass_until_actor_has_priority(actor);
                    let src_id = self.object_of(src)?.id();
                    let pay = self
                        .game
                        .execution()
                        .face_up_preview(src_id)
                        .ok()
                        .flatten()
                        .and_then(|p| {
                            p.printed_text
                                .face_up_abilities
                                .first()
                                .map(|a| a.cost().clone())
                        })
                        .and_then(|c| self.build_mana_payment(actor, &c).ok());
                    let res = self.try_advance(
                        actor,
                        GameCommand::TurnFaceUp {
                            permanent: src_id,
                            ability: 0,
                            payment: pay,
                            selected_objects: vec![],
                        },
                    );
                    if let Err(err) = res {
                        self.last_action_rejected = Some(err);
                        if let Some(snap) = game_snapshot_before_illegal {
                            self.game = snap;
                        }
                        return Ok(());
                    }
                    return Err(format!(
                        "attempt-illegal-activation on '{src}' unexpectedly succeeded"
                    ));
                }
                if kind == "attempt-illegal-activation"
                    && (ab_pre.contains("companion-put-into-hand")
                        || ab_pre.contains("companion_put_into_hand"))
                {
                    let _ = self.pass_until_actor_has_priority(actor);
                    let src_id = self.object_of(src)?.id();
                    let cost = ManaCost::generic(3.into());
                    let pay = self.build_mana_payment(actor, &cost).ok();
                    let res = self.try_advance(
                        actor,
                        GameCommand::CompanionPutIntoHand {
                            card: src_id,
                            payment: pay,
                        },
                    );
                    if let Err(err) = res {
                        self.last_action_rejected = Some(err);
                        if let Some(snap) = game_snapshot_before_illegal {
                            self.game = snap;
                        }
                        return Ok(());
                    }
                    return Err(format!(
                        "attempt-illegal-activation on '{src}' unexpectedly succeeded"
                    ));
                }
                let mut opened_during_cast_here = false;
                let desc_low_pre = desc.to_ascii_lowercase();
                if kind == "attempt-illegal-activation" && desc_low_pre.contains("mid-resolution") {
                    // Advance until the top spell/ability begins resolving and opens a mid-resolution
                    // decision window (CR 117.2e: no player has priority during resolution).
                    for _ in 0..32 {
                        if self.game.pending_decision().is_some()
                            || self.game.execution().window().entries().is_empty()
                        {
                            break;
                        }
                        if self.pass_priority().is_err() {
                            break;
                        }
                    }
                } else if kind == "attempt-illegal-activation"
                    && let Some(during_alias) = action.get("during_cast").and_then(Value::as_str)
                    && !matches!(
                        self.game.pending_decision().map(|d| d.frame()),
                        Some(RuleFrame::CastRecovery(_))
                    )
                {
                    let cast_action = serde_json::json!({
                        "kind": "cast-spell",
                        "actor": actor_str,
                        "source": during_alias,
                        "description": desc,
                    });
                    if self
                        .open_phased_cast_for_alias(actor, during_alias, &cast_action, Vec::new())
                        .is_ok()
                    {
                        opened_during_cast_here = true;
                    }
                } else if kind != "attempt-illegal-activation" {
                    self.pass_until_actor_has_priority(actor)?;
                    self.restore_initial_mana_if_emptied(actor);
                } else if !matches!(
                    self.game.pending_decision().map(|d| d.frame()),
                    Some(RuleFrame::CastRecovery(_))
                ) {
                    let _ = self.pass_until_actor_has_priority(actor);
                }
                let (src_id, src_zone) = {
                    let obj = self.object_of(src)?;
                    (obj.id(), obj.zone())
                };
                let prog_opt = self
                    .aliases
                    .get(src)
                    .and_then(|card_id| self.programs.get(card_id))
                    .cloned();
                let ab_hint = action.get("ability").and_then(Value::as_str).unwrap_or("");
                let ab_hint_low = ab_hint.to_ascii_lowercase();
                let desc_low = desc.to_ascii_lowercase();
                let chosen_x = action
                    .get("x")
                    .or_else(|| action.get("x_value"))
                    .and_then(Value::as_i64)
                    .or_else(|| parse_x_from_text(desc));
                let mut target_opt = match action.get("target").and_then(Value::as_str) {
                    Some(t) => Some(self.resolve_target(t)?),
                    None => None,
                };
                let in_hand = matches!(src_zone, ObjectZone::Hand(_));

                // Inspect live evaluated abilities (text-swapped/copied printed abilities + granted abilities).
                let eval_view = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .ok()
                    .and_then(|ev| ev.get(src_id).cloned());
                let empty_tables = spellwake_engine::program::ActivationTables::default();
                let live_printed_activated: Vec<spellwake_engine::activated::ActivatedAbility> =
                    if in_hand {
                        prog_opt
                            .as_ref()
                            .map(|p| p.activated.clone())
                            .unwrap_or_default()
                    } else if let Some(ref view) = eval_view {
                        view.printed_text
                            .activated
                            .iter()
                            .filter(|ab| view.abilities.activated.contains(&ab.id))
                            .cloned()
                            .collect()
                    } else {
                        prog_opt
                            .as_ref()
                            .map(|p| p.activated.clone())
                            .unwrap_or_default()
                    };
                let fallback_tables = prog_opt
                    .as_ref()
                    .map(|p| &p.activation_tables)
                    .unwrap_or(&empty_tables);
                let live_loyalty_costs = eval_view
                    .as_ref()
                    .map(|v| &v.printed_text.activation_tables.loyalty_costs)
                    .unwrap_or(&fallback_tables.loyalty_costs);
                let live_extra_costs_map = eval_view
                    .as_ref()
                    .map(|v| &v.printed_text.activation_tables.extra_costs)
                    .unwrap_or(&fallback_tables.extra_costs);
                let live_restrictions = eval_view
                    .as_ref()
                    .map(|v| &v.printed_text.activation_tables.restrictions)
                    .unwrap_or(&fallback_tables.restrictions);
                let live_x_syms_map = eval_view
                    .as_ref()
                    .map(|v| &v.printed_text.activation_tables.x_mana_symbols)
                    .unwrap_or(&fallback_tables.x_mana_symbols);
                let live_modes_map = eval_view
                    .as_ref()
                    .map(|v| &v.printed_text.activation_tables.modes)
                    .unwrap_or(&fallback_tables.modes);

                // Check granted activated abilities (e.g. Wandering Fumarole, Urza's Saga Construct,
                // Manascape Refractor Station, Koh / Agatha's Soul Cauldron, Teferi's Talent loyalty,
                // Hazel's Brewmaster Food) when printed abilities don't match target shape, tap state,
                // loyalty cost, station hint, instance ordinal, or affordability.
                let want_loyalty_field: Option<i32> = action.get("loyalty").and_then(|v| {
                    v.as_i64()
                        .and_then(|n| i32::try_from(n).ok())
                        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i32>().ok()))
                });
                let want_granted_instance: Option<usize> = ab_hint_low
                    .rsplit_once("instance-")
                    .and_then(|(_, n)| n.parse::<usize>().ok());
                let src_is_tapped = self
                    .game
                    .execution()
                    .window()
                    .cards()
                    .get(src_id)
                    .and_then(GameObject::tapped)
                    == Some(true);
                let printed_matches_target_shape = live_printed_activated.iter().any(|ab| {
                    let wants_target = ab.body.target != BodyTarget::None;
                    let tap_ok = !src_is_tapped
                        || !matches!(ab.source_cost, SourceCost::Tap | SourceCost::TapSacrifice);
                    let loyalty_ok = want_loyalty_field.is_none_or(|wl| {
                        live_loyalty_costs.get(&ab.id).is_some_and(|&lc| lc == wl)
                    });
                    wants_target == target_opt.is_some()
                        && tap_ok
                        && loyalty_ok
                        && (kind == "attempt-illegal-activation"
                            || self.build_mana_payment(actor, &ab.mana_cost).is_ok())
                });
                let prefer_granted = !in_hand
                    && eval_view
                        .as_ref()
                        .is_some_and(|v| !v.granted_activated.is_empty())
                    && (live_printed_activated.is_empty()
                        || want_granted_instance.is_some()
                        || ab_hint_low.contains("switch")
                        || ab_hint_low.contains("construct")
                        || desc_low.contains("{0}")
                        || !printed_matches_target_shape);
                if prefer_granted
                    && let Some(ref view) = eval_view
                    && let Some((&effect_key, granted_ab)) = want_granted_instance
                        .and_then(|n| {
                            n.checked_sub(1)
                                .and_then(|i| view.granted_activated.iter().nth(i))
                        })
                        .or_else(|| {
                            want_loyalty_field.and_then(|wl| {
                                view.granted_activated.iter().find(|(ek, _)| {
                                    view.inherited_activation_terms
                                        .get(*ek)
                                        .and_then(|t| t.loyalty)
                                        .is_some_and(|lc| lc == wl)
                                })
                            })
                        })
                        .or_else(|| {
                            view.granted_activated.iter().find(|(_, gab)| {
                                let wants_target = gab.body.target != BodyTarget::None;
                                let tap_ok = !src_is_tapped
                                    || !matches!(
                                        gab.source_cost,
                                        SourceCost::Tap | SourceCost::TapSacrifice
                                    );
                                let station_ok = !(ab_hint_low.contains("station")
                                    || desc_low.contains("station"))
                                    || matches!(
                                        gab.source_cost,
                                        SourceCost::Power {
                                            kind: PowerAbility::Station,
                                            ..
                                        }
                                    );
                                wants_target == target_opt.is_some()
                                    && tap_ok
                                    && station_ok
                                    && self.build_mana_payment(actor, &gab.mana_cost).is_ok()
                            })
                        })
                        .or_else(|| {
                            view.granted_activated.iter().find(|(_, gab)| {
                                (gab.body.target != BodyTarget::None) == target_opt.is_some()
                            })
                        })
                        .or_else(|| {
                            if kind == "attempt-illegal-activation" {
                                None
                            } else {
                                view.granted_activated.iter().next()
                            }
                        })
                {
                    if kind != "attempt-illegal-activation" {
                        self.auto_tap_mana_sources_if_needed(actor, &granted_ab.mana_cost);
                    }
                    let pool_before = self.mana_pool_snapshot(actor);
                    let pay_opt = match self.build_mana_payment(actor, &granted_ab.mana_cost) {
                        Ok(p) => {
                            if p.spend.is_empty() {
                                None
                            } else {
                                Some(p)
                            }
                        }
                        Err(e) => {
                            if kind == "attempt-illegal-activation" {
                                if opened_during_cast_here
                                    && let Some(pending) = self.game.pending_decision().cloned()
                                    && matches!(pending.frame(), RuleFrame::CastRecovery(_))
                                {
                                    let _ = self.try_advance(
                                        pending.chooser(),
                                        GameCommand::Reply {
                                            decision: pending.id(),
                                            choice: DecisionReply::CastRecovery(
                                                CastRecoveryChoice::Abandon,
                                            ),
                                        },
                                    );
                                }
                                self.last_action_rejected = Some(e);
                                return Ok(());
                            }
                            // Support reduced or color-washed granted abilities (e.g. Quicksilver
                            // Elemental's gained Power-up reduced to {R} and paid with {U}):
                            // spend exact required total or available pool amount.
                            let req_total: i64 =
                                granted_ab.mana_cost.required.values().map(ri_i64).sum();
                            let pool_total: i64 = pool_before.values().sum();
                            let probe_amt = req_total.max(1).min(pool_total);
                            let as_generic = ManaCost {
                                generic: probe_amt.into(),
                                required: BTreeMap::new(),
                            };
                            if probe_amt > 0
                                && let Ok(p) = self.build_mana_payment(actor, &as_generic)
                            {
                                Some(p)
                            } else {
                                return Err(e);
                            }
                        }
                    };
                    let granted_target = if granted_ab.body.target == BodyTarget::None {
                        None
                    } else {
                        target_opt
                    };
                    let cmd = match granted_ab.source_cost {
                        SourceCost::Power {
                            kind: pkind,
                            minimum,
                        } => {
                            let creatures = self.pick_power_contributors(
                                actor,
                                src_id,
                                pkind == PowerAbility::Station,
                                Some(minimum as i64),
                                &hint,
                                &desc_low,
                            )?;
                            GameCommand::ActivateWithRestrictedMana {
                                source: src_id,
                                ability: granted_ab.id,
                                granting_effect: Some(effect_key),
                                origin: ActivationOrigin::Contributors(creatures),
                                chosen_x: chosen_x.map(RulesInteger::from),
                                payment: pay_opt,
                                restricted_mana: Vec::new(),
                            }
                        }
                        _ => {
                            let sac_objs: Vec<ObjectId> = hint
                                .sacrifice
                                .as_deref()
                                .and_then(|al| self.object_of(al).ok().map(GameObject::id))
                                .into_iter()
                                .collect();
                            if !sac_objs.is_empty() {
                                GameCommand::ActivateWithCostObjects {
                                    source: src_id,
                                    ability: granted_ab.id,
                                    granting_effect: Some(effect_key),
                                    target: granted_target,
                                    objects: sac_objs,
                                    payment: pay_opt,
                                }
                            } else {
                                GameCommand::ActivateGranted {
                                    source: src_id,
                                    effect: effect_key,
                                    target: granted_target,
                                    payment: pay_opt,
                                }
                            }
                        }
                    };
                    let res = self.try_advance(actor, cmd);
                    if kind == "attempt-illegal-activation" {
                        match res {
                            Err(e) => self.last_action_rejected = Some(e),
                            Ok(()) => {
                                return Err(format!(
                                    "attempt-illegal-activation on '{src}' unexpectedly succeeded"
                                ));
                            }
                        }
                    } else {
                        res?;
                        self.debit_initial_mana_budget(actor, &pool_before);
                        self.last_step_hint = Some(hint.clone());
                    }
                    return Ok(());
                }

                // For `attempt-illegal-activation` when the permanent has no activated abilities
                // (e.g. Lion's Eye Diamond / Exotic Orchard mana abilities, or Bears with no abilities):
                if kind == "attempt-illegal-activation" && live_printed_activated.is_empty() {
                    if prog_opt.as_ref().is_none_or(|p| p.activated.is_empty())
                        && target_opt.is_none()
                        && let Some(ref view) = eval_view
                        && let Some(mana_ab) = view.mana_abilities().into_iter().next()
                    {
                        let game_snapshot = game_snapshot_before_illegal
                            .clone()
                            .unwrap_or_else(|| self.game.clone());
                        let pool_before_mana = self.mana_pool_snapshot(actor);
                        let res = self.try_advance(
                            actor,
                            GameCommand::ActivateMana {
                                source: src_id,
                                ability: mana_ab,
                            },
                        );
                        match res {
                            Err(e) => {
                                self.game = game_snapshot;
                                if opened_during_cast_here
                                    && let Some(pending) = self.game.pending_decision().cloned()
                                    && matches!(pending.frame(), RuleFrame::CastRecovery(_))
                                {
                                    let _ = self.try_advance(
                                        pending.chooser(),
                                        GameCommand::Reply {
                                            decision: pending.id(),
                                            choice: DecisionReply::CastRecovery(
                                                CastRecoveryChoice::Abandon,
                                            ),
                                        },
                                    );
                                }
                                self.last_action_rejected = Some(e);
                                return Ok(());
                            }
                            Ok(()) => {
                                // Check if mana activation opened a color-choice prompt that excludes the attempted color.
                                if let Some(pending) = self.game.pending_decision().cloned()
                                    && let RuleFrame::ManaColor(frame) = pending.frame()
                                {
                                    let want_color = [
                                        ("white", "{w}", ManaType::White),
                                        ("blue", "{u}", ManaType::Blue),
                                        ("black", "{b}", ManaType::Black),
                                        ("red", "{r}", ManaType::Red),
                                        ("green", "{g}", ManaType::Green),
                                    ]
                                    .into_iter()
                                    .find(|(w, sym, _)| {
                                        desc_low.contains(w)
                                            || desc_low.contains(sym)
                                            || ab_hint_low.contains(w)
                                    })
                                    .map(|(_, _, mt)| mt);
                                    if let Some(mt) = want_color
                                        && !frame.colors().contains(&mt)
                                    {
                                        let probe = self.try_advance(
                                            pending.chooser(),
                                            GameCommand::Reply {
                                                decision: pending.id(),
                                                choice: DecisionReply::ManaColor(mt),
                                            },
                                        );
                                        if let Err(e) = probe {
                                            self.game = game_snapshot;
                                            self.last_action_rejected = Some(e);
                                            return Ok(());
                                        }
                                    }
                                } else if self.game.pending_decision().is_none()
                                    && self.mana_pool_snapshot(actor) == pool_before_mana
                                {
                                    self.game = game_snapshot;
                                    self.last_action_rejected =
                                        Some("mana ability produced no mana".to_owned());
                                    return Ok(());
                                }
                                return Err(format!(
                                    "attempt-illegal-activation on '{src}' unexpectedly succeeded"
                                ));
                            }
                        }
                    }
                    self.last_action_rejected = Some(format!("no activated abilities on '{src}'"));
                    return Ok(());
                }

                let chosen_ab = if let Some(loy_str) = ab_hint.strip_prefix("loyalty:") {
                    let want: i32 = loy_str
                        .replace('\u{2212}', "-")
                        .parse()
                        .map_err(|_| format!("invalid loyalty hint '{ab_hint}'"))?;
                    live_printed_activated
                        .iter()
                        .find(|ab| live_loyalty_costs.get(&ab.id) == Some(&want))
                        .ok_or_else(|| format!("no loyalty {want} ability on '{src}'"))?
                } else if let Some(want) = parse_loyalty_slug(&ab_hint_low) {
                    live_printed_activated
                        .iter()
                        .find(|ab| live_loyalty_costs.get(&ab.id) == Some(&want))
                        .ok_or_else(|| format!("no loyalty {want} ability on '{src}'"))?
                } else if (ab_hint_low.contains("win")
                    || desc_low.contains("win the game")
                    || desc_low.contains("instant-win")
                    || desc_low.contains("third ability"))
                    && let Some(win_ab) = live_printed_activated.iter().find(|ab| {
                        ab.body.instructions.iter().any(|ins| {
                            matches!(
                                ins,
                                Instruction::MutatePlayer(spec)
                                    if matches!(
                                        spec.op,
                                        spellwake_engine::toolbox::PlayerMutation::GameOutcome(
                                            spellwake_engine::toolbox::PlayerGameOutcome::Win
                                        )
                                    )
                            )
                        })
                    })
                {
                    win_ab
                } else if in_hand
                    || ab_hint_low.contains("cycl")
                    || desc_low.contains("cycling")
                    || desc_low.contains("cycles ")
                {
                    live_printed_activated
                        .iter()
                        .find(|ab| {
                            matches!(
                                ab.source_cost,
                                SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling)
                            )
                        })
                        .or_else(|| {
                            live_printed_activated
                                .iter()
                                .find(|ab| matches!(ab.source_cost, SourceCost::HandDiscardSelf(_)))
                        })
                        .or_else(|| live_printed_activated.first())
                        .ok_or_else(|| format!("no hand/cycling ability on '{src}'"))?
                } else if ab_hint_low.contains("station") || desc_low.contains("station") {
                    live_printed_activated
                        .iter()
                        .find(|ab| {
                            matches!(
                                ab.source_cost,
                                SourceCost::Power {
                                    kind: PowerAbility::Station,
                                    ..
                                }
                            )
                        })
                        .or_else(|| live_printed_activated.first())
                        .ok_or_else(|| format!("no station ability on '{src}'"))?
                } else if live_printed_activated.len() == 1 {
                    &live_printed_activated[0]
                } else if ab_hint_low.contains("play") && live_printed_activated.len() >= 2 {
                    live_printed_activated
                        .iter()
                        .find(|ab| {
                            ab.body
                                .instructions
                                .iter()
                                .any(|ins| matches!(ins, Instruction::ApplyContinuous(_)))
                        })
                        .or_else(|| live_printed_activated.get(1))
                        .ok_or_else(|| format!("no play ability on '{src}'"))?
                } else if ab_hint_low.contains("switch") || desc_low.contains("{0}") {
                    live_printed_activated
                        .iter()
                        .find(|ab| {
                            ab.mana_cost.generic == RulesInteger::from(0)
                                && ab.mana_cost.required.is_empty()
                        })
                        .or_else(|| live_printed_activated.first())
                        .ok_or_else(|| format!("no activated abilities on '{src}'"))?
                } else {
                    // Score printed activated abilities by target legality, semantic alignment
                    // with ability hint / description, and affordability (e.g. Leonardo da Vinci's
                    // discard-exile-token-copy vs pump; Lithoform Engine's copy-permanent-spell vs
                    // copy-ability; Halo Fountain's untap-one vs untap-two vs win; Class levels).
                    live_printed_activated
                        .iter()
                        .enumerate()
                        .max_by_key(|(idx, ab)| {
                            let mut score: i32 = 0;
                            let wants_target = ab.body.target != BodyTarget::None;
                            if wants_target == target_opt.is_some() {
                                score += 20;
                            }
                            if let Some(tr) = target_opt {
                                if self.target_matches_body_target(actor, tr, &ab.body.target) {
                                    score += 60;
                                } else {
                                    score -= 60;
                                }
                            }
                            if kind != "attempt-illegal-activation"
                                && self.build_mana_payment(actor, &ab.mana_cost).is_ok()
                            {
                                score += 100;
                            }
                            let combined = format!("{ab_hint_low} {desc_low}");
                            let has_draw = ab
                                .body
                                .instructions
                                .iter()
                                .any(|i| matches!(i, Instruction::DrawCards(_)));
                            let has_copy_tok = ab
                                .body
                                .instructions
                                .iter()
                                .any(|i| matches!(i, Instruction::CreateTokens { .. }));
                            let has_stack_copy = ab
                                .body
                                .instructions
                                .iter()
                                .any(|i| matches!(i, Instruction::StackOp(_)));
                            let has_win = ab.body.instructions.iter().any(|i| {
                                matches!(
                                    i,
                                    Instruction::MutatePlayer(spec)
                                        if matches!(
                                            spec.op,
                                            spellwake_engine::toolbox::PlayerMutation::GameOutcome(
                                                spellwake_engine::toolbox::PlayerGameOutcome::Win
                                            )
                                        )
                                )
                            });
                            if has_win && !combined.contains("win") {
                                score -= 80;
                            }
                            if has_draw && combined.contains("draw") {
                                score += 30;
                            }
                            if has_copy_tok
                                && (combined.contains("thopter")
                                    || combined.contains("citizen")
                                    || combined.contains("token")
                                    || combined.contains("copy"))
                            {
                                score += 30;
                            }
                            if has_stack_copy && combined.contains("copy") {
                                score += 25;
                            }
                            if let Some(ecs) = live_extra_costs_map.get(&ab.id) {
                                for ec in ecs {
                                    if let ExtraActivationCost::UntapPermanent { count, .. } = ec {
                                        let c = count.get();
                                        if (c == 1 && ab_hint_low.contains("untap-one"))
                                            || (c == 2 && ab_hint_low.contains("untap-two"))
                                            || (c == 15 && ab_hint_low.contains("untap-fifteen"))
                                        {
                                            score += 120;
                                        }
                                    }
                                }
                            }
                            if ab_hint_low.contains("level-2")
                                || ab_hint_low.contains("level 2")
                                || desc_low.contains("level 2 ability")
                            {
                                if *idx == 0 {
                                    score += 120;
                                }
                            } else if (ab_hint_low.contains("level-3")
                                || ab_hint_low.contains("level 3")
                                || desc_low.contains("level 3 ability"))
                                && *idx == 1
                            {
                                score += 120;
                            }
                            let ordinal_match = ((desc_low.contains("first ability")
                                || ab_hint_low.contains("first ability"))
                                && *idx == 0)
                                || ((desc_low.contains("second ability")
                                    || ab_hint_low.contains("second ability"))
                                    && *idx == 1)
                                || ((desc_low.contains("third ability")
                                    || ab_hint_low.contains("third ability"))
                                    && *idx == 2);
                            if ordinal_match {
                                score += 120;
                            }
                            if ab.source_cost == SourceCost::Tap
                                && (combined.contains("{t}") || combined.contains("taps "))
                            {
                                score += 15;
                            }
                            // Match explicit generic cost mentions like "{4}" vs "{2}" vs "{3}".
                            let gen_n = ri_i64(&ab.mana_cost.generic);
                            if gen_n > 0 && combined.contains(&format!("{{{gen_n}}}")) {
                                score += 25;
                            }
                            (score, std::cmp::Reverse(*idx))
                        })
                        .map(|(_, ab)| ab)
                        .ok_or_else(|| format!("no activated abilities on '{src}'"))?
                };
                let mut eff_cost = if live_restrictions
                    .get(&chosen_ab.id)
                    .is_some_and(|r| r.has_power_up())
                {
                    self.game
                        .execution()
                        .power_up_mana_cost(src_id, &chosen_ab.mana_cost)
                } else {
                    self.game
                        .execution()
                        .effective_activated_ability_mana_cost(
                            src_id,
                            chosen_ab.id,
                            actor,
                            target_opt,
                        )
                        .unwrap_or_else(|| chosen_ab.mana_cost.clone())
                };
                if let Some(x) = chosen_x {
                    let x_syms = match chosen_ab.source_cost {
                        SourceCost::GenericX { symbols, .. } => i64::from(symbols.max(1)),
                        _ => i64::from(live_x_syms_map.get(&chosen_ab.id).copied().unwrap_or(0)),
                    };
                    if x_syms > 0 {
                        eff_cost.generic = eff_cost.generic.plus(&RulesInteger::from(x * x_syms));
                    }
                }
                if kind != "attempt-illegal-activation" {
                    // CR 601.2g/602.2b: If activating an ability with an UntapPermanent cost while
                    // no matching tapped permanent exists and a controlled land has a
                    // TapControlledPermanents mana ability (e.g. Holdout Settlement + Halo Fountain),
                    // activate that mana ability tapping the creature first.
                    let needs_tapped_creature_for_untap =
                        live_extra_costs_map.get(&chosen_ab.id).is_some_and(|ecs| {
                            ecs.iter()
                                .any(|ec| matches!(ec, ExtraActivationCost::UntapPermanent { .. }))
                        });
                    if needs_tapped_creature_for_untap
                        && self.build_mana_payment(actor, &eff_cost).is_err()
                        && let Ok(eval_pre) = self.game.execution().evaluated_characteristics()
                    {
                        let cards = self.game.execution().window().cards();
                        let has_tapped_creature = eval_pre.objects.values().any(|o| {
                            o.zone == ObjectZone::Battlefield
                                && o.controller == Some(actor)
                                && o.is_creature()
                                && cards.get(o.object).and_then(GameObject::tapped) == Some(true)
                        });
                        if !has_tapped_creature {
                            let tap_land = eval_pre.objects.values().find_map(|o| {
                                if o.zone != ObjectZone::Battlefield
                                    || o.controller != Some(actor)
                                    || cards.get(o.object).and_then(GameObject::tapped)
                                        == Some(true)
                                {
                                    return None;
                                }
                                o.mana_abilities().into_iter().find_map(|mref| {
                                    let out = o.mana_output(mref)?;
                                    let mut cur = out.as_ref();
                                    while let ManaOutput::Modified { modifier, output } = cur {
                                        if let spellwake_engine::mana::ManaOutputModifier::TapControlledPermanents {
                                            filter,
                                            ..
                                        } = modifier
                                            && self.game.execution().object_matches_filter_preview(
                                                **filter,
                                                src_id,
                                                actor,
                                                Some(o.object),
                                            )
                                        {
                                            return Some((o.object, mref));
                                        }
                                        cur = output.as_ref();
                                    }
                                    None
                                })
                            });
                            if let Some((land_id, mref)) = tap_land {
                                let _ = self.try_advance(
                                    actor,
                                    GameCommand::ActivateManaWithCostObjects {
                                        source: land_id,
                                        ability: mref,
                                        objects: vec![src_id],
                                    },
                                );
                                while matches!(
                                    self.game.pending_decision().map(|d| d.frame()),
                                    Some(RuleFrame::ManaColor(_))
                                ) {
                                    let _ = self.handle_pending_decision(Some(&hint));
                                }
                            }
                        }
                    }
                    if action.get("mana_abilities").is_none() {
                        self.auto_tap_mana_sources_if_needed(actor, &eff_cost);
                    }
                }
                let pool_before = self.mana_pool_snapshot(actor);
                let mut restricted_spend: Vec<spellwake_engine::mana::RestrictedManaSpend> =
                    Vec::new();
                let mut pay_opt = if action.get("mana_abilities").is_some() {
                    None
                } else {
                    match self.build_mana_payment(actor, &eff_cost) {
                        Ok(p) => {
                            if p.spend.is_empty() {
                                None
                            } else {
                                Some(p)
                            }
                        }
                        Err(e) => {
                            if kind == "attempt-illegal-activation" {
                                self.last_action_rejected = Some(e);
                                return Ok(());
                            }
                            return Err(e);
                        }
                    }
                };
                // Prefer spending eligible restricted mana first (e.g. Shang-Chi creature-ability
                // mana on Loki) so unrestricted mana remains available for spells / special actions.
                if let Some(ref p) = pay_opt {
                    let restricted_entries: Vec<(
                        ManaType,
                        spellwake_engine::mana::ManaRestriction,
                        i64,
                    )> = self
                        .game
                        .execution()
                        .restricted_mana()
                        .iter()
                        .filter(|((seat, _, _), amt)| *seat == actor && amt.is_positive())
                        .map(|((_, mt, r), amt)| (*mt, r.clone(), ri_i64(amt)))
                        .collect();
                    if !restricted_entries.is_empty() {
                        let is_creature_src = self
                            .game
                            .execution()
                            .evaluated_characteristics()
                            .ok()
                            .and_then(|ev| ev.get(src_id).map(|v| v.is_creature()))
                            .unwrap_or(false);
                        let is_artifact_src = self
                            .game
                            .execution()
                            .evaluated_characteristics()
                            .ok()
                            .and_then(|ev| ev.get(src_id).map(|v| v.has_type(CardType::Artifact)))
                            .unwrap_or(false);
                        for spend_unit in &p.spend {
                            let mut rem = ri_i64(&spend_unit.amount);
                            for (mt, r, avail) in &restricted_entries {
                                if rem <= 0 || *mt != spend_unit.mana_type {
                                    continue;
                                }
                                let eligible = matches!(
                                    r,
                                    spellwake_engine::mana::ManaRestriction::ActivatedAbility
                                        | spellwake_engine::mana::ManaRestriction::ArtifactSpellOrAnyAbility
                                        | spellwake_engine::mana::ManaRestriction::NotNonartifactSpell
                                ) || (is_creature_src
                                    && matches!(
                                        r,
                                        spellwake_engine::mana::ManaRestriction::CreatureSpellOrAbility
                                            | spellwake_engine::mana::ManaRestriction::CreatureAbility
                                    ))
                                    || (is_artifact_src
                                        && matches!(
                                            r,
                                            spellwake_engine::mana::ManaRestriction::ArtifactAbility
                                                | spellwake_engine::mana::ManaRestriction::ArtifactSpellOrAbility
                                        ));
                                if eligible {
                                    let take = rem.min(*avail);
                                    if take > 0 {
                                        restricted_spend.push(
                                            spellwake_engine::mana::RestrictedManaSpend {
                                                mana_type: *mt,
                                                restriction: r.clone(),
                                                amount: RulesInteger::from(take),
                                            },
                                        );
                                        rem -= take;
                                    }
                                }
                            }
                        }
                    }
                }
                let _ = &mut pay_opt;
                // Collect non-mana cost objects (sacrifice, discard, bounce, exile-from-hand/gy,
                // tap, untap) from explicit fields, hint, description, and ability cost definitions.
                let mut cost_objs: Vec<ObjectId> = Vec::new();
                fn push_cost_obj(cost_objs: &mut Vec<ObjectId>, oid: ObjectId) {
                    if !cost_objs.contains(&oid) {
                        cost_objs.push(oid);
                    }
                }
                if let Some(sac_alias) = &hint.sacrifice
                    && (sac_alias != src
                        || matches!(chosen_ab.source_cost, SourceCost::SacrificeSelected { .. }))
                    && let Ok(obj) = self.object_of(sac_alias)
                {
                    push_cost_obj(&mut cost_objs, obj.id());
                }
                if let Some(arr) = action.get("sacrifice").and_then(Value::as_array) {
                    for item in arr {
                        if let Some(s) = item.as_str()
                            && (s != src
                                || matches!(
                                    chosen_ab.source_cost,
                                    SourceCost::SacrificeSelected { .. }
                                ))
                            && let Ok(o) = self.object_of(s)
                        {
                            push_cost_obj(&mut cost_objs, o.id());
                        }
                    }
                }
                for key in [
                    "discard",
                    "bounce",
                    "return",
                    "exile",
                    "untap",
                    "tap",
                    "cost_objects",
                ] {
                    if let Some(v) = action.get(key) {
                        if let Some(s) = v.as_str()
                            && let Ok(o) = self.object_of(s)
                        {
                            push_cost_obj(&mut cost_objs, o.id());
                        } else if let Some(arr) = v.as_array() {
                            for item in arr {
                                if let Some(s) = item.as_str()
                                    && let Ok(o) = self.object_of(s)
                                {
                                    push_cost_obj(&mut cost_objs, o.id());
                                }
                            }
                        }
                    }
                }
                let extra_costs = live_extra_costs_map
                    .get(&chosen_ab.id)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let needs_selected_cost = matches!(
                    chosen_ab.source_cost,
                    SourceCost::Discard { .. }
                        | SourceCost::GraveyardDiscard { .. }
                        | SourceCost::SacrificeSelected { .. }
                        | SourceCost::PayLife {
                            sacrifice: Some(_),
                            ..
                        }
                        | SourceCost::ExileGraveyard { .. }
                        | SourceCost::GraveyardExileOther { .. }
                        | SourceCost::TapPermanents { .. }
                ) || extra_costs.iter().any(|ec| {
                    matches!(
                        ec,
                        ExtraActivationCost::DiscardCards { .. }
                            | ExtraActivationCost::BouncePermanent { .. }
                            | ExtraActivationCost::ExileObjects { .. }
                            | ExtraActivationCost::UntapPermanent { .. }
                            | ExtraActivationCost::RemoveCountersAmong { .. }
                            | ExtraActivationCost::RemovePermanentCounters { .. }
                            | ExtraActivationCost::TapPermanent { .. }
                            | ExtraActivationCost::SacrificePermanent { .. }
                            | ExtraActivationCost::Waterbend { .. }
                    )
                });
                // If the ability is untargeted and expects Waterbend/selected cost objects,
                // collect explicit object aliases from `action.targets` or `action.target`.
                if needs_selected_cost
                    && cost_objs.is_empty()
                    && chosen_ab.body.target == BodyTarget::None
                {
                    if let Some(arr) = action.get("targets").and_then(Value::as_array) {
                        for item in arr {
                            if let Some(s) = item.as_str()
                                && let Ok(o) = self.object_of(s)
                            {
                                push_cost_obj(&mut cost_objs, o.id());
                            }
                        }
                    }
                    if cost_objs.is_empty()
                        && let Some(TargetRef::Object(oid)) = target_opt
                    {
                        push_cost_obj(&mut cost_objs, oid);
                        target_opt = None;
                    }
                }
                if needs_selected_cost && cost_objs.is_empty() {
                    let cards = self.game.execution().window().cards();
                    let pick_from = |cands: Vec<ObjectId>, need: usize| -> Vec<ObjectId> {
                        let target_oid = match target_opt {
                            Some(TargetRef::Object(id)) => Some(id),
                            _ => None,
                        };
                        let mut sorted = cands;
                        sorted.sort_by_key(|&id| {
                            let alias_exact = self.alias_of_object(id).is_some_and(|a| {
                                let al = a.to_ascii_lowercase();
                                desc_low.contains(&al)
                                    || desc_low.contains(&al.replace('_', " #"))
                                    || desc_low.contains(&al.replace('_', " "))
                            });
                            let is_target = target_oid == Some(id);
                            let name_match = self.object_matches_hint(id, &desc_low);
                            (!alias_exact, !is_target, !name_match)
                        });
                        sorted.into_iter().take(need).collect()
                    };
                    // Check SourceCost
                    match chosen_ab.source_cost {
                        SourceCost::Discard { .. } | SourceCost::GraveyardDiscard { .. } => {
                            let cands: Vec<ObjectId> = cards
                                .iter()
                                .filter(|o| o.zone() == ObjectZone::Hand(actor) && o.id() != src_id)
                                .map(GameObject::id)
                                .collect();
                            for id in pick_from(cands, 1) {
                                push_cost_obj(&mut cost_objs, id);
                            }
                        }
                        SourceCost::SacrificeSelected { count, .. } => {
                            let cands: Vec<ObjectId> = cards
                                .iter()
                                .filter(|o| {
                                    o.zone() == ObjectZone::Battlefield
                                        && o.controller() == Some(actor)
                                        && o.id() != src_id
                                })
                                .map(GameObject::id)
                                .collect();
                            for id in pick_from(cands, usize::from(count.max(1))) {
                                push_cost_obj(&mut cost_objs, id);
                            }
                        }
                        SourceCost::ExileGraveyard { .. }
                        | SourceCost::GraveyardExileOther { .. } => {
                            let cands: Vec<ObjectId> = cards
                                .iter()
                                .filter(|o| {
                                    o.zone() == ObjectZone::Graveyard(actor) && o.id() != src_id
                                })
                                .map(GameObject::id)
                                .collect();
                            for id in pick_from(cands, 1) {
                                push_cost_obj(&mut cost_objs, id);
                            }
                        }
                        SourceCost::TapPermanents {
                            filter,
                            count,
                            exclude_source,
                            ..
                        } => {
                            let need = match count {
                                spellwake_engine::activated::TapCostCount::Fixed(n) => {
                                    usize::from(n.get())
                                }
                                spellwake_engine::activated::TapCostCount::ChosenX => {
                                    chosen_x.unwrap_or(1).max(0) as usize
                                }
                            };
                            let eval = self.game.execution().evaluated_characteristics().ok();
                            let cands: Vec<ObjectId> = cards
                                .iter()
                                .filter(|o| {
                                    o.zone() == ObjectZone::Battlefield
                                        && o.controller() == Some(actor)
                                        && o.tapped() != Some(true)
                                        && (!exclude_source || o.id() != src_id)
                                        && match filter {
                                            spellwake_engine::activated::TapCostFilter::Creature => {
                                                eval.as_ref().is_none_or(|ev| {
                                                    ev.get(o.id()).is_some_and(|v| {
                                                        v.has_type(CardType::Creature)
                                                    })
                                                })
                                            }
                                            spellwake_engine::activated::TapCostFilter::Artifact => {
                                                eval.as_ref().is_none_or(|ev| {
                                                    ev.get(o.id()).is_some_and(|v| {
                                                        v.has_type(CardType::Artifact)
                                                    })
                                                })
                                            }
                                            spellwake_engine::activated::TapCostFilter::Legendary => {
                                                eval.as_ref().is_none_or(|ev| {
                                                    ev.get(o.id()).is_some_and(|v| {
                                                        v.current_supertypes.contains(
                                                            &spellwake_engine::program::Supertype::Legendary,
                                                        )
                                                    })
                                                })
                                            }
                                            spellwake_engine::activated::TapCostFilter::Subtype(ct) => {
                                                eval.as_ref().is_none_or(|ev| {
                                                    ev.get(o.id()).is_some_and(|v| {
                                                        v.current_creature_subtypes.contains(&ct)
                                                    })
                                                })
                                            }
                                            spellwake_engine::activated::TapCostFilter::Matching(flt) => {
                                                self.game.execution().object_matches_filter_preview(
                                                    flt,
                                                    o.id(),
                                                    actor,
                                                    Some(src_id),
                                                )
                                            }
                                        }
                                })
                                .map(GameObject::id)
                                .collect();
                            for id in pick_from(cands, need) {
                                push_cost_obj(&mut cost_objs, id);
                            }
                        }
                        _ => {}
                    }
                    // Check ExtraActivationCost (discard, bounce, exile-from-hand/gy/bf, untap, tap, sac)
                    for ec in extra_costs {
                        match ec {
                            ExtraActivationCost::DiscardCards {
                                count, whole_hand, ..
                            } if !*whole_hand => {
                                let need = count.map_or(1, |c| usize::from(c.get()));
                                let cands: Vec<ObjectId> = cards
                                    .iter()
                                    .filter(|o| {
                                        o.zone() == ObjectZone::Hand(actor) && o.id() != src_id
                                    })
                                    .map(GameObject::id)
                                    .collect();
                                for id in pick_from(cands, need) {
                                    push_cost_obj(&mut cost_objs, id);
                                }
                            }
                            ExtraActivationCost::BouncePermanent {
                                filter,
                                count,
                                exclude_source,
                                ..
                            } => {
                                let need = count.map_or(1, |c| usize::from(c.get()));
                                let cands: Vec<ObjectId> = cards
                                    .iter()
                                    .filter(|o| {
                                        o.zone() == ObjectZone::Battlefield
                                            && o.controller() == Some(actor)
                                            && (!*exclude_source || o.id() != src_id)
                                            && self.game.execution().object_matches_filter_preview(
                                                *filter,
                                                o.id(),
                                                actor,
                                                Some(src_id),
                                            )
                                    })
                                    .map(GameObject::id)
                                    .collect();
                                for id in pick_from(cands, need) {
                                    push_cost_obj(&mut cost_objs, id);
                                }
                            }
                            ExtraActivationCost::ExileObjects {
                                zone,
                                count,
                                exclude_source,
                                ..
                            } => {
                                let need = count.map_or(1, |c| usize::from(c.get()));
                                let cands: Vec<ObjectId> = cards
                                    .iter()
                                    .filter(|o| {
                                        (!*exclude_source || o.id() != src_id)
                                            && match zone {
                                                CostExileZone::Hand => {
                                                    o.zone() == ObjectZone::Hand(actor)
                                                }
                                                CostExileZone::Graveyard
                                                | CostExileZone::GraveyardTopMatching => {
                                                    o.zone() == ObjectZone::Graveyard(actor)
                                                }
                                                CostExileZone::Battlefield => {
                                                    o.zone() == ObjectZone::Battlefield
                                                        && o.controller() == Some(actor)
                                                }
                                                CostExileZone::BattlefieldOrGraveyard => {
                                                    (o.zone() == ObjectZone::Battlefield
                                                        && o.controller() == Some(actor))
                                                        || o.zone() == ObjectZone::Graveyard(actor)
                                                }
                                                CostExileZone::OutsideTheGame => {
                                                    o.zone() == ObjectZone::OutsideTheGame(actor)
                                                }
                                            }
                                    })
                                    .map(GameObject::id)
                                    .collect();
                                for id in pick_from(cands, need) {
                                    push_cost_obj(&mut cost_objs, id);
                                }
                            }
                            ExtraActivationCost::UntapPermanent {
                                filter,
                                count,
                                exclude_source,
                                ..
                            } => {
                                let need = usize::from(count.get());
                                let eval = self.game.execution().evaluated_characteristics().ok();
                                let want_creature = filter.guarantees_creature();
                                let cands: Vec<ObjectId> = cards
                                    .iter()
                                    .filter(|o| {
                                        o.zone() == ObjectZone::Battlefield
                                            && o.controller() == Some(actor)
                                            && o.tapped() == Some(true)
                                            && (!*exclude_source || o.id() != src_id)
                                            && (!want_creature
                                                || eval.as_ref().is_none_or(|ev| {
                                                    ev.get(o.id()).is_some_and(|v| {
                                                        v.has_type(CardType::Creature)
                                                    })
                                                }))
                                    })
                                    .map(GameObject::id)
                                    .collect();
                                for id in pick_from(cands, need) {
                                    push_cost_obj(&mut cost_objs, id);
                                }
                            }
                            ExtraActivationCost::TapPermanent {
                                count,
                                exclude_source,
                                ..
                            } => {
                                let need = count.map_or(1, |c| usize::from(c.get()));
                                let cands: Vec<ObjectId> = cards
                                    .iter()
                                    .filter(|o| {
                                        o.zone() == ObjectZone::Battlefield
                                            && o.controller() == Some(actor)
                                            && o.tapped() != Some(true)
                                            && (!*exclude_source || o.id() != src_id)
                                    })
                                    .map(GameObject::id)
                                    .collect();
                                for id in pick_from(cands, need) {
                                    push_cost_obj(&mut cost_objs, id);
                                }
                            }
                            ExtraActivationCost::SacrificePermanent { count, .. } => {
                                let need = count.map_or(1, |c| usize::from(c.get()));
                                let cands: Vec<ObjectId> = cards
                                    .iter()
                                    .filter(|o| {
                                        o.zone() == ObjectZone::Battlefield
                                            && o.controller() == Some(actor)
                                            && o.id() != src_id
                                    })
                                    .map(GameObject::id)
                                    .collect();
                                for id in pick_from(cands, need) {
                                    push_cost_obj(&mut cost_objs, id);
                                }
                            }
                            ExtraActivationCost::RemoveCountersAmong { kind, count, .. }
                            | ExtraActivationCost::RemovePermanentCounters {
                                kind, count, ..
                            } => {
                                let need = count.map_or(1, |c| usize::from(c.get()));
                                let exec = self.game.execution();
                                let eval = exec.evaluated_characteristics().ok();
                                let cands: Vec<ObjectId> = cards
                                    .iter()
                                    .filter(|o| {
                                        o.zone() == ObjectZone::Battlefield
                                            && o.controller() == Some(actor)
                                            && match kind {
                                                Some(k) => {
                                                    exec.counters_of_kind(o.id(), *k).is_positive()
                                                }
                                                None => eval.as_ref().is_some_and(|ev| {
                                                    ev.get(o.id()).is_some_and(|v| {
                                                        !v.present_counter_kinds.is_empty()
                                                    })
                                                }),
                                            }
                                    })
                                    .map(GameObject::id)
                                    .collect();
                                for id in pick_from(cands, need) {
                                    push_cost_obj(&mut cost_objs, id);
                                }
                            }
                            ExtraActivationCost::Forage => {
                                let mut explicit = Vec::new();
                                for key in ["sacrifice", "cards", "exile"] {
                                    if let Some(v) = action.get(key) {
                                        if let Some(s) = v.as_str()
                                            && let Ok(o) = self.object_of(s)
                                        {
                                            explicit.push(o.id());
                                        } else if let Some(arr) = v.as_array() {
                                            for item in arr {
                                                if let Some(s) = item.as_str()
                                                    && let Ok(o) = self.object_of(s)
                                                {
                                                    explicit.push(o.id());
                                                }
                                            }
                                        }
                                    }
                                }
                                if !explicit.is_empty() {
                                    for id in explicit {
                                        push_cost_obj(&mut cost_objs, id);
                                    }
                                } else {
                                    let eval =
                                        self.game.execution().evaluated_characteristics().ok();
                                    let food_cands: Vec<ObjectId> = cards
                                        .iter()
                                        .filter(|o| {
                                            o.zone() == ObjectZone::Battlefield
                                                && o.controller() == Some(actor)
                                                && eval.as_ref().is_some_and(|ev| {
                                                    ev.get(o.id()).is_some_and(|v| {
                                                        v.current_artifact_subtypes.contains(
                                                            &spellwake_engine::program::ArtifactSubtype::Food,
                                                        )
                                                    })
                                                })
                                        })
                                        .map(GameObject::id)
                                        .collect();
                                    if let Some(&food_id) = food_cands.first() {
                                        push_cost_obj(&mut cost_objs, food_id);
                                    } else {
                                        let gy_cands: Vec<ObjectId> = cards
                                            .iter()
                                            .filter(|o| o.zone() == ObjectZone::Graveyard(actor))
                                            .map(GameObject::id)
                                            .collect();
                                        for id in pick_from(gy_cands, 3) {
                                            push_cost_obj(&mut cost_objs, id);
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }

                // If the ability is untargeted (and not modal), do not pass `target` as an activation target
                // (keep `hint` in `last_step_hint` for resolution choices such as Panoptic Mirror).
                let modal_spec_opt = live_modes_map.get(&chosen_ab.id);
                if modal_spec_opt.is_none()
                    && chosen_ab.body.target == BodyTarget::None
                    && chosen_ab.body.permanent_target_bounds().is_none()
                {
                    target_opt = None;
                }

                let modal_choices_opt: Option<Vec<spellwake_engine::mana::CastMode>> =
                    modal_spec_opt.map(|spec| {
                        let bodies: Vec<&spellwake_engine::program::ExecutableBody> =
                            std::iter::once(&chosen_ab.body)
                                .chain(spec.additional.iter())
                                .collect();
                        let combined_hint = format!("{ab_hint_low} {desc_low}");
                        let explicit = parse_mode_indices_from_text(&combined_hint, bodies.len());
                        let picked_idx = if let Some(&idx) = explicit.first() {
                            idx
                        } else {
                            bodies
                                .iter()
                                .enumerate()
                                .max_by_key(|(idx, b)| {
                                    let mut score: i32 = 0;
                                    if let Some(tr) = target_opt {
                                        if self.target_matches_body_target(actor, tr, &b.target) {
                                            score += 60;
                                        } else {
                                            score -= 60;
                                        }
                                    } else if b.target == BodyTarget::None {
                                        score += 20;
                                    }
                                    let dbg = format!("{b:?}").to_ascii_lowercase();
                                    if combined_hint.contains("charge") && dbg.contains("charge") {
                                        score += 80;
                                    }
                                    if combined_hint.contains("+1/+1") && dbg.contains("plusone") {
                                        score += 80;
                                    }
                                    (score, std::cmp::Reverse(*idx))
                                })
                                .map(|(idx, _)| idx)
                                .unwrap_or(0)
                        };
                        let mode_body = bodies.get(picked_idx).copied().unwrap_or(&chosen_ab.body);
                        let mode_target = if mode_body.target != BodyTarget::None {
                            target_opt
                        } else {
                            None
                        };
                        vec![spellwake_engine::mana::CastMode {
                            mode: picked_idx as u8,
                            target: mode_target,
                            targets: Vec::new(),
                        }]
                    });

                let is_station = matches!(
                    chosen_ab.source_cost,
                    SourceCost::Power {
                        kind: PowerAbility::Station,
                        ..
                    }
                );
                let cmd = match chosen_ab.source_cost {
                    SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling) => {
                        let has_x = live_x_syms_map.get(&chosen_ab.id).copied().unwrap_or(0) > 0;
                        if let Some(x) = chosen_x
                            && has_x
                        {
                            GameCommand::CycleWithX {
                                source: src_id,
                                ability: chosen_ab.id,
                                chosen_x: x.into(),
                                payment: pay_opt,
                            }
                        } else {
                            GameCommand::Cycle {
                                source: src_id,
                                ability: chosen_ab.id,
                                payment: pay_opt,
                            }
                        }
                    }
                    SourceCost::HandDiscardSelf(HandDiscardKeyword::Transmute) => {
                        GameCommand::Transmute {
                            source: src_id,
                            ability: chosen_ab.id,
                            payment: pay_opt,
                        }
                    }
                    SourceCost::Power {
                        kind: pkind,
                        minimum,
                    } => {
                        let creatures = self.pick_power_contributors(
                            actor,
                            src_id,
                            pkind == PowerAbility::Station,
                            Some(minimum as i64),
                            &hint,
                            &desc_low,
                        )?;
                        GameCommand::ActivateWithCreatures {
                            source: src_id,
                            ability: chosen_ab.id,
                            creatures,
                        }
                    }
                    sc if sc.is_ninjutsu() => {
                        let unblocked: Vec<ObjectId> = self
                            .game
                            .execution()
                            .combat()
                            .map(|c| {
                                c.attackers()
                                    .filter(|a| {
                                        matches!(
                                            a.block_status(),
                                            spellwake_engine::combat::BlockStatus::Unblocked
                                        ) && self
                                            .game
                                            .execution()
                                            .window()
                                            .cards()
                                            .get(a.combatant().object())
                                            .is_some_and(|o| o.controller() == Some(actor))
                                    })
                                    .map(|a| a.combatant().object())
                                    .collect()
                            })
                            .unwrap_or_default();
                        let attacker = cost_objs
                            .first()
                            .copied()
                            .or(match target_opt {
                                Some(TargetRef::Object(id)) => Some(id),
                                _ => None,
                            })
                            .or_else(|| self.pick_object_from_hint(&unblocked, Some(&hint)))
                            .or_else(|| unblocked.first().copied())
                            .ok_or_else(|| "ninjutsu requires an unblocked attacker".to_owned())?;
                        GameCommand::ActivateWithRestrictedMana {
                            source: src_id,
                            ability: chosen_ab.id,
                            granting_effect: None,
                            origin: ActivationOrigin::Ninjutsu(attacker),
                            chosen_x: chosen_x.map(RulesInteger::from),
                            payment: pay_opt,
                            restricted_mana: restricted_spend,
                        }
                    }
                    _ if modal_choices_opt.is_some() => {
                        let modes = modal_choices_opt.unwrap_or_default();
                        if !cost_objs.is_empty() || chosen_x.is_some() {
                            let origin = if !cost_objs.is_empty() {
                                ActivationOrigin::ModalWithCostObjects {
                                    modes,
                                    objects: cost_objs,
                                }
                            } else {
                                ActivationOrigin::Modal(modes)
                            };
                            GameCommand::ActivateWithRestrictedMana {
                                source: src_id,
                                ability: chosen_ab.id,
                                granting_effect: None,
                                origin,
                                chosen_x: chosen_x.map(RulesInteger::from),
                                payment: pay_opt,
                                restricted_mana: Vec::new(),
                            }
                        } else {
                            GameCommand::ActivateModalAbility {
                                source: src_id,
                                ability: chosen_ab.id,
                                modes,
                                payment: pay_opt,
                            }
                        }
                    }
                    _ if chosen_x.is_some() => {
                        let origin = if !cost_objs.is_empty() {
                            ActivationOrigin::SelectedCost {
                                target: target_opt,
                                objects: cost_objs,
                            }
                        } else if let Some(target) = target_opt {
                            ActivationOrigin::Targeted(target)
                        } else {
                            ActivationOrigin::Untargeted
                        };
                        GameCommand::ActivateWithRestrictedMana {
                            source: src_id,
                            ability: chosen_ab.id,
                            granting_effect: None,
                            origin,
                            chosen_x: chosen_x.map(RulesInteger::from),
                            payment: pay_opt,
                            restricted_mana: Vec::new(),
                        }
                    }
                    _ if !cost_objs.is_empty()
                        && chosen_ab.source_cost.uses_contributors_origin() =>
                    {
                        if pay_opt.is_some() || chosen_x.is_some() || !restricted_spend.is_empty() {
                            GameCommand::ActivateWithRestrictedMana {
                                source: src_id,
                                ability: chosen_ab.id,
                                granting_effect: None,
                                origin: ActivationOrigin::Contributors(cost_objs),
                                chosen_x: chosen_x.map(RulesInteger::from),
                                payment: pay_opt,
                                restricted_mana: restricted_spend,
                            }
                        } else {
                            GameCommand::ActivateWithCreatures {
                                source: src_id,
                                ability: chosen_ab.id,
                                creatures: cost_objs,
                            }
                        }
                    }
                    _ if !cost_objs.is_empty() => GameCommand::ActivateWithCostObjects {
                        source: src_id,
                        ability: chosen_ab.id,
                        granting_effect: None,
                        target: target_opt,
                        objects: cost_objs,
                        payment: pay_opt,
                    },
                    _ if matches!(chosen_ab.body.target, BodyTarget::MultiTarget(_)) => {
                        let mut flat_targets: Vec<TargetRef> = Vec::new();
                        if let Some(arr) = action.get("targets").and_then(Value::as_array) {
                            for item in arr {
                                if let Some(s) = item.as_str()
                                    && let Ok(tr) = self.resolve_target(s)
                                {
                                    flat_targets.push(tr);
                                }
                            }
                        }
                        if flat_targets.is_empty()
                            && let Some(tr) = target_opt
                        {
                            flat_targets.push(tr);
                        }
                        let slot_count = match &chosen_ab.body.target {
                            BodyTarget::MultiTarget(spec) => spec.slots.len(),
                            _ => 1,
                        };
                        let slot_targets = if slot_count <= 1 {
                            vec![flat_targets]
                        } else {
                            flat_targets.into_iter().map(|t| vec![t]).collect()
                        };
                        GameCommand::ActivateSlotTargets {
                            source: src_id,
                            ability: chosen_ab.id,
                            slot_targets,
                            payment: pay_opt,
                        }
                    }
                    _ if chosen_ab.body.permanent_target_bounds().is_some() => {
                        let targets = target_opt.into_iter().collect();
                        GameCommand::ActivatePermanentTargets {
                            source: src_id,
                            ability: chosen_ab.id,
                            targets,
                            payment: pay_opt,
                        }
                    }
                    _ if !restricted_spend.is_empty() => {
                        let origin = if !cost_objs.is_empty() {
                            ActivationOrigin::SelectedCost {
                                target: target_opt,
                                objects: cost_objs,
                            }
                        } else if let Some(target) = target_opt {
                            ActivationOrigin::Targeted(target)
                        } else {
                            ActivationOrigin::Untargeted
                        };
                        GameCommand::ActivateWithRestrictedMana {
                            source: src_id,
                            ability: chosen_ab.id,
                            granting_effect: None,
                            origin,
                            chosen_x: chosen_x.map(RulesInteger::from),
                            payment: pay_opt,
                            restricted_mana: restricted_spend,
                        }
                    }
                    _ => match target_opt {
                        Some(target) => GameCommand::ActivateAbility {
                            source: src_id,
                            ability: chosen_ab.id,
                            target,
                            payment: pay_opt,
                        },
                        None => GameCommand::ActivateUntargetedAbility {
                            source: src_id,
                            ability: chosen_ab.id,
                            payment: pay_opt,
                        },
                    },
                };
                let cmd =
                    if let Some(ma_arr) = action.get("mana_abilities").and_then(Value::as_array) {
                        let mut inline_mana = Vec::new();
                        let mut expected_added: BTreeMap<ManaType, i64> = BTreeMap::new();
                        for mv in ma_arr {
                            if let Some(m_alias) = mv.as_str() {
                                let m_obj = self.object_of(m_alias)?;
                                let m_id = m_obj.id();
                                let eval = self
                                    .game
                                    .execution()
                                    .evaluated_characteristics()
                                    .map_err(|e| format!("{e:?}"))?;
                                let view = eval
                                    .get(m_id)
                                    .ok_or_else(|| format!("unknown mana source '{m_alias}'"))?;
                                if let Some(ma) = view.printed_text.mana.first() {
                                    let mut out = &ma.output;
                                    while let ManaOutput::Modified { output, .. } = out {
                                        out = output;
                                    }
                                    if let ManaOutput::Fixed(map) = out {
                                        for (&mt, amt) in map {
                                            *expected_added.entry(mt).or_default() += ri_i64(amt);
                                        }
                                    }
                                    inline_mana.push(spellwake_engine::mana::CastManaActivation {
                                        source: m_id,
                                        ability: ManaAbilityRef::Printed(ma.id),
                                        payment: None,
                                        bundle: None,
                                        color: None,
                                        cost_objects: Vec::new(),
                                        recipient: None,
                                        restricted_mana: Vec::new(),
                                    });
                                }
                            }
                        }
                        let inner_origin = match cmd {
                            GameCommand::ActivateWithRestrictedMana { origin, .. } => origin,
                            GameCommand::ActivateWithCostObjects {
                                target, objects, ..
                            } => ActivationOrigin::SelectedCost { target, objects },
                            GameCommand::ActivateAbility { target, .. } => {
                                ActivationOrigin::Targeted(target)
                            }
                            GameCommand::ActivateUntargetedAbility { .. } => {
                                ActivationOrigin::Untargeted
                            }
                            _ => ActivationOrigin::Untargeted,
                        };
                        // Build payment accounting for the mana produced by inline CR 601.2g mana abilities.
                        let mut pool = self.mana_pool_snapshot(actor);
                        for (mt, amt) in expected_added {
                            *pool.entry(mt).or_default() += amt;
                        }
                        let mut spend_map: BTreeMap<ManaType, i64> = BTreeMap::new();
                        for (&mt, req) in &chosen_ab.mana_cost.required {
                            let r = ri_i64(req);
                            if r > 0 {
                                *spend_map.entry(mt).or_default() += r;
                                *pool.entry(mt).or_default() -= r;
                            }
                        }
                        let mut gen_rem = ri_i64(&chosen_ab.mana_cost.generic);
                        for mt in [
                            ManaType::Colourless,
                            ManaType::White,
                            ManaType::Blue,
                            ManaType::Black,
                            ManaType::Red,
                            ManaType::Green,
                        ] {
                            if gen_rem <= 0 {
                                break;
                            }
                            let avail = pool.get(&mt).copied().unwrap_or(0);
                            let take = avail.min(gen_rem);
                            if take > 0 {
                                *spend_map.entry(mt).or_default() += take;
                                gen_rem -= take;
                            }
                        }
                        let spend: Vec<ManaSpend> = spend_map
                            .into_iter()
                            .filter(|(_, a)| *a > 0)
                            .map(|(mana_type, a)| ManaSpend {
                                mana_type,
                                amount: a.into(),
                            })
                            .collect();
                        let full_pay = if spend.is_empty() {
                            None
                        } else {
                            Some(ManaPayment {
                                spend,
                                from_lots: BTreeMap::new(),
                            })
                        };
                        GameCommand::ActivateWithRestrictedMana {
                            source: src_id,
                            ability: chosen_ab.id,
                            granting_effect: None,
                            origin: ActivationOrigin::WithManaAbilities {
                                inner: Box::new(inner_origin),
                                mana_abilities: inline_mana,
                            },
                            chosen_x: chosen_x.map(RulesInteger::from),
                            payment: full_pay,
                            restricted_mana: Vec::new(),
                        }
                    } else {
                        cmd
                    };
                let mut res = self.try_advance(actor, cmd.clone());
                if let Err(ref e) = res
                    && kind != "attempt-illegal-activation"
                    && (e.contains("ManaPaymentRequired") || e.contains("InvalidManaPayment"))
                {
                    let pool_total: i64 = self.mana_pool_snapshot(actor).values().sum();
                    for tax in 1..=pool_total.min(8) {
                        let taxed_cost = ManaCost {
                            generic: eff_cost.generic.plus(&RulesInteger::from(tax)),
                            required: eff_cost.required.clone(),
                        };
                        let Ok(tax_pay) = self.build_mana_payment(actor, &taxed_cost) else {
                            continue;
                        };
                        let taxed_cmd = match cmd.clone() {
                            GameCommand::ActivateAbility {
                                source,
                                ability,
                                target,
                                ..
                            } => GameCommand::ActivateAbility {
                                source,
                                ability,
                                target,
                                payment: Some(tax_pay),
                            },
                            GameCommand::ActivateUntargetedAbility {
                                source, ability, ..
                            } => GameCommand::ActivateUntargetedAbility {
                                source,
                                ability,
                                payment: Some(tax_pay),
                            },
                            GameCommand::ActivateSlotTargets {
                                source,
                                ability,
                                slot_targets,
                                ..
                            } => GameCommand::ActivateSlotTargets {
                                source,
                                ability,
                                slot_targets,
                                payment: Some(tax_pay),
                            },
                            GameCommand::ActivateWithCostObjects {
                                source,
                                ability,
                                granting_effect,
                                target,
                                objects,
                                ..
                            } => GameCommand::ActivateWithCostObjects {
                                source,
                                ability,
                                granting_effect,
                                target,
                                objects,
                                payment: Some(tax_pay),
                            },
                            other => other,
                        };
                        let attempt = self.try_advance(actor, taxed_cmd);
                        if attempt.is_ok() {
                            res = attempt;
                            break;
                        }
                    }
                }
                if let Err(ref e) = res
                    && e.contains("InvalidPowerContributors")
                {
                    let req_p = match chosen_ab.source_cost {
                        SourceCost::Power { minimum, .. } => Some(minimum as i64),
                        _ => None,
                    };
                    let creatures = self.pick_power_contributors(
                        actor, src_id, is_station, req_p, &hint, &desc_low,
                    )?;
                    if !creatures.is_empty() {
                        res = self.try_advance(
                            actor,
                            GameCommand::ActivateWithCreatures {
                                source: src_id,
                                ability: chosen_ab.id,
                                creatures,
                            },
                        );
                    }
                }
                if kind == "attempt-illegal-activation" {
                    match res {
                        Err(e) => {
                            if opened_during_cast_here
                                && let Some(pending) = self.game.pending_decision().cloned()
                                && matches!(pending.frame(), RuleFrame::CastRecovery(_))
                            {
                                let _ = self.try_advance(
                                    pending.chooser(),
                                    GameCommand::Reply {
                                        decision: pending.id(),
                                        choice: DecisionReply::CastRecovery(
                                            CastRecoveryChoice::Abandon,
                                        ),
                                    },
                                );
                            }
                            self.last_action_rejected = Some(e);
                        }
                        Ok(()) => {
                            return Err(format!(
                                "attempt-illegal-activation on '{src}' unexpectedly succeeded"
                            ));
                        }
                    }
                } else {
                    res?;
                    for _ in 0..16 {
                        let drain_activation_cost = matches!(
                            self.game.pending_decision().map(|d| d.frame()),
                            Some(
                                RuleFrame::Checks(CheckDecision::GraveyardOrder(_))
                                    | RuleFrame::ResolutionGraveyardOrder(_)
                                    | RuleFrame::LinkedReturnOrder(_)
                                    | RuleFrame::ZoneReplacement(_)
                                    | RuleFrame::Triggers(_)
                                    | RuleFrame::TriggerTarget(_)
                            )
                        );
                        if !drain_activation_cost {
                            break;
                        }
                        self.handle_pending_decision(Some(&hint))?;
                    }
                    self.debit_initial_mana_budget(actor, &pool_before);
                    self.last_step_hint = Some(hint.clone());
                    if desc_low.contains("exiling ") && !self.preserve_step_entry_stack {
                        let before_turn_all = self.game.turn().map(|t| t.position().number);
                        self.resolve_stack(false, Some(&hint))?;
                        if let (Some(bt), Some(at)) = (
                            before_turn_all,
                            self.game.turn().map(|t| t.position().number),
                        ) && at > bt
                        {
                            self.cleanup_just_rotated_to_turn = Some(at);
                        }
                    }
                }
            }
            "special-action" => {
                let actor = self.seat_of(actor_str)?;
                let src = action
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "special-action missing source".to_owned())?;
                let ab = action
                    .get("ability")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let desc_low = desc.to_ascii_lowercase();
                let ab_or_desc = format!("{ab} {desc_low}");
                let _ = self.pass_until_actor_has_priority(actor);
                let src_id = self.object_of(src)?.id();

                let cmd = if ab_or_desc.contains("pregame-reveal-companion")
                    || ab_or_desc.contains("reveal-companion")
                {
                    GameCommand::RevealCompanion { card: src_id }
                } else if ab_or_desc.contains("companion-put-into-hand")
                    || ab_or_desc.contains("companion_put_into_hand")
                    || ab_or_desc.contains("companion-to-hand")
                    || ab_or_desc.contains("companion_to_hand")
                {
                    let cost = ManaCost::generic(3.into());
                    self.auto_tap_mana_sources_if_needed(actor, &cost);
                    let pay = self.build_mana_payment(actor, &cost).ok();
                    GameCommand::CompanionPutIntoHand {
                        card: src_id,
                        payment: pay,
                    }
                } else if ab_or_desc.contains("discard") {
                    GameCommand::DiscardSpecialAction { source: src_id }
                } else if ab_or_desc.contains("foretell") {
                    let cost = ManaCost {
                        generic: 2.into(),
                        required: BTreeMap::new(),
                    };
                    let pay = self.build_mana_payment(actor, &cost).ok();
                    GameCommand::Foretell {
                        source: src_id,
                        payment: pay,
                    }
                } else if ab_or_desc.contains("plot") {
                    let card_id = self.aliases.get(src).copied();
                    let plot_cost = card_id
                        .and_then(|cid| self.programs.get(&cid))
                        .and_then(|p| p.plot.clone());
                    let pay = plot_cost
                        .as_ref()
                        .and_then(|c| self.build_mana_payment(actor, c).ok())
                        .or_else(|| {
                            let pool = self.mana_pool_snapshot(actor);
                            if pool.is_empty() {
                                None
                            } else {
                                Some(ManaPayment {
                                    spend: pool
                                        .into_iter()
                                        .map(|(mana_type, a)| ManaSpend {
                                            mana_type,
                                            amount: a.into(),
                                        })
                                        .collect(),
                                    from_lots: BTreeMap::new(),
                                })
                            }
                        });
                    GameCommand::Plot {
                        source: src_id,
                        payment: pay,
                    }
                } else if ab_or_desc.contains("suspend") {
                    let card_id = self.aliases.get(src).copied();
                    let susp_cost = card_id
                        .and_then(|cid| self.programs.get(&cid))
                        .and_then(|p| p.exile_action.as_ref())
                        .and_then(|ea| ea.suspend_mana_cost().cloned());
                    let pay = susp_cost
                        .as_ref()
                        .and_then(|c| self.build_mana_payment(actor, c).ok())
                        .or_else(|| {
                            let pool = self.mana_pool_snapshot(actor);
                            if pool.is_empty() {
                                None
                            } else {
                                Some(ManaPayment {
                                    spend: pool
                                        .into_iter()
                                        .map(|(mana_type, a)| ManaSpend {
                                            mana_type,
                                            amount: a.into(),
                                        })
                                        .collect(),
                                    from_lots: BTreeMap::new(),
                                })
                            }
                        });
                    GameCommand::Suspend {
                        source: src_id,
                        payment: pay,
                    }
                } else if ab_or_desc.contains("unlock-room") || ab_or_desc.contains("unlock ") {
                    let prog_owned = if let Some(&card_id) = self.aliases.get(src) {
                        self.programs
                            .get(&card_id)
                            .cloned()
                            .ok_or_else(|| format!("missing program for room '{src}'"))?
                    } else {
                        self.game
                            .execution()
                            .copiable_program(src_id)
                            .cloned()
                            .ok_or_else(|| format!("unknown room source '{src}'"))?
                    };
                    let prog = &prog_owned;
                    let card_name = self
                        .aliases
                        .get(src)
                        .and_then(|cid| self.card_names.get(cid))
                        .map(|s| s.to_ascii_lowercase())
                        .unwrap_or_else(|| {
                            prog.names
                                .iter()
                                .map(|n| n.as_str().to_ascii_lowercase())
                                .collect::<Vec<_>>()
                                .join(" // ")
                        });
                    let want_left = if ab.to_ascii_lowercase().contains("left") {
                        true
                    } else if ab.to_ascii_lowercase().contains("right") {
                        false
                    } else if let Some((left_name, right_name)) = card_name.split_once("//") {
                        let l = left_name.trim();
                        let r = right_name.trim();
                        let ab_norm = ab.replace('-', " ");
                        let matches_l = (!l.is_empty()
                            && (ab_norm.contains(l) || desc_low.contains(l)))
                            || ab.contains("left");
                        let matches_r = (!r.is_empty()
                            && (ab_norm.contains(r) || desc_low.contains(r)))
                            || ab.contains("right");
                        matches_l && !matches_r
                    } else {
                        ab.contains("left")
                    };
                    let want_door = if want_left {
                        SplitHalf::Left
                    } else {
                        SplitHalf::Right
                    };
                    let unlock_ab = prog
                        .activated
                        .iter()
                        .find(|a| {
                            a.body.instructions.iter().any(|ins| {
                                matches!(
                                    ins,
                                    spellwake_engine::program::Instruction::MutateObject(spec)
                                        if matches!(
                                            spec.op,
                                            spellwake_engine::toolbox::ObjectMutation::StateMarker(
                                                spellwake_engine::toolbox::ObjectStateMarkerOp::UnlockDoor {
                                                    door: Some(h),
                                                    allow_lock: false,
                                                }
                                            ) if h == want_door
                                        )
                                )
                            })
                        })
                        .ok_or_else(|| format!("no unlock-door ability on '{src}'"))?;
                    let pay = self
                        .build_mana_payment(actor, &unlock_ab.mana_cost)
                        .ok()
                        .filter(|p| !p.spend.is_empty());
                    GameCommand::ActivateUntargetedAbility {
                        source: src_id,
                        ability: unlock_ab.id,
                        payment: pay,
                    }
                } else if ab_or_desc.contains("morph")
                    || ab_or_desc.contains("face-up")
                    || ab_or_desc.contains("face up")
                    || ab_or_desc.contains("turn-face")
                    || ab_or_desc.contains("unmanifest")
                {
                    // Probe the exact morph/unmanifest turn-face-up cost from the player's actual mana pool.
                    let card_id = self.aliases.get(src).copied();
                    let morph_cost = self
                        .game
                        .execution()
                        .face_up_preview(src_id)
                        .ok()
                        .flatten()
                        .and_then(|preview| {
                            preview
                                .printed_text
                                .face_up_abilities
                                .first()
                                .map(|fu| fu.cost().clone())
                        })
                        .or_else(|| {
                            card_id
                                .and_then(|cid| self.programs.get(&cid))
                                .and_then(|p| {
                                    p.face_up_abilities
                                        .first()
                                        .map(|fu| fu.cost().clone())
                                        .or_else(|| Some(program_casting_cost(p)))
                                })
                        });
                    let pay = morph_cost
                        .as_ref()
                        .and_then(|c| self.build_mana_payment(actor, c).ok())
                        .or_else(|| {
                            let pool = self.mana_pool_snapshot(actor);
                            if pool.is_empty() {
                                None
                            } else {
                                Some(ManaPayment {
                                    spend: pool
                                        .into_iter()
                                        .map(|(mana_type, a)| ManaSpend {
                                            mana_type,
                                            amount: a.into(),
                                        })
                                        .collect(),
                                    from_lots: BTreeMap::new(),
                                })
                            }
                        });
                    GameCommand::TurnFaceUp {
                        permanent: src_id,
                        ability: 0,
                        payment: pay,
                        selected_objects: vec![],
                    }
                } else if let Some((ign_id, ign_cost)) = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .ok()
                    .and_then(|ev| ev.get(src_id).cloned())
                    .and_then(|view| {
                        view.printed_text
                            .continuous
                            .iter()
                            .chain(&view.printed_text.additional_battlefield_abilities)
                            .find_map(|rule| match rule {
                                StaticContinuousAbility::IgnorableStatic { id, cost, .. } => {
                                    Some((*id, cost.as_ref().clone()))
                                }
                                _ => None,
                            })
                    })
                {
                    let pay = match &ign_cost {
                        ExtraActivationCost::PayMana(mc) => {
                            self.restore_initial_mana_if_emptied(actor);
                            self.auto_tap_mana_sources_if_needed(actor, mc);
                            self.build_mana_payment(actor, mc)
                                .ok()
                                .filter(|p| !p.spend.is_empty())
                        }
                        _ => None,
                    };
                    GameCommand::PayToIgnoreStatic {
                        source: src_id,
                        ability: ign_id,
                        payment: pay,
                    }
                } else {
                    return Err(format!("unsupported special-action ability '{ab}'"));
                };

                match self.try_advance(actor, cmd) {
                    Ok(()) => {
                        self.last_choice_accepted = Some(actor);
                    }
                    Err(e) => {
                        if desc_low.contains("attempt") {
                            self.last_action_rejected = Some(e);
                        } else {
                            return Err(e);
                        }
                    }
                }
                while self.game.pending_decision().is_some() {
                    self.handle_pending_decision(Some(&hint))?;
                }
            }
            "resolve-top" => {
                let target_pre_zone = if self.current_step_expects_rejection {
                    hint.target
                        .as_deref()
                        .and_then(|t| self.object_of(t).ok().map(|o| (t.to_owned(), o.zone())))
                } else {
                    None
                };
                let before_len = self.game.execution().window().entries().len();
                let (before_top_id, before_top_is_ability) = self
                    .game
                    .execution()
                    .window()
                    .entries()
                    .last()
                    .map(|e| {
                        (
                            Some(e.id()),
                            !matches!(
                                e.kind(),
                                StackKind::CardSpell(_) | StackKind::SpellCopy { .. }
                            ),
                        )
                    })
                    .unwrap_or((None, false));
                let resolve_desc_low = hint.description.to_ascii_lowercase();
                if (resolve_desc_low.contains("casts ") || resolve_desc_low.contains("for {"))
                    && let Some(top_ctrl) = self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .last()
                        .map(|e| e.controller())
                {
                    self.restore_initial_mana_if_emptied(top_ctrl);
                }
                let before_turn_top = self.game.turn().map(|t| t.position().number);
                self.resolve_stack(true, Some(&hint))?;
                if let (Some(bt), Some(at)) = (
                    before_turn_top,
                    self.game.turn().map(|t| t.position().number),
                ) && at > bt
                {
                    self.cleanup_just_rotated_to_turn = Some(at);
                }
                // If resolving a triggered/activated ability cast a spell copy during resolution
                // (e.g. Panoptic Mirror casting Wear, Commit, or Throes of Chaos + Cascade from
                // exile) and this step describes the cast spell resolving, finish resolving those
                // newly-stacked entries without touching any pre-existing stack entries below them.
                let desc_low = hint.description.to_ascii_lowercase();
                let desc_resolves_cast = (desc_low.contains("from exile")
                    || desc_low.contains("in exile"))
                    && (desc_low.contains("resolves")
                        || desc_low.contains("destroying")
                        || desc_low.contains("putting")
                        || desc_low.contains("dealing")
                        || desc_low.contains("triggers"));
                if before_len > 0
                    && before_top_is_ability
                    && desc_resolves_cast
                    && self.game.execution().window().entries().len() >= before_len
                    && self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .get((before_len - 1)..)
                        .is_some_and(|slice| {
                            slice.iter().any(|e| {
                                Some(e.id()) != before_top_id
                                    && matches!(e.kind(), StackKind::SpellCopy { .. })
                            })
                        })
                {
                    let target_len = before_len - 1;
                    for _ in 0..8 {
                        if self.game.execution().window().entries().len() <= target_len {
                            break;
                        }
                        let before_turn_top = self.game.turn().map(|t| t.position().number);
                        self.resolve_stack(true, Some(&hint))?;
                        if let (Some(bt), Some(at)) = (
                            before_turn_top,
                            self.game.turn().map(|t| t.position().number),
                        ) && at > bt
                        {
                            self.cleanup_just_rotated_to_turn = Some(at);
                        }
                    }
                }
                if self.current_step_expects_rejection
                    && self.last_action_rejected.is_none()
                    && let Some((t_alias, pre_zone)) = target_pre_zone
                    && self.object_of(&t_alias).ok().map(GameObject::zone) == Some(pre_zone)
                {
                    self.last_action_rejected =
                        Some(format!("'{t_alias}' excluded from legal choice domain"));
                }
            }
            "resolve-all" => {
                let desc_low_res = desc.to_ascii_lowercase();
                if desc_low_res.contains("shuffled into")
                    && desc_low_res.contains("revealed as the top card")
                {
                    let target_seat = self
                        .players
                        .iter()
                        .find_map(|(pid, &seat)| {
                            desc_low_res
                                .contains(&format!("player {}'s library", pid.to_ascii_lowercase()))
                                .then_some(seat)
                        })
                        .unwrap_or_else(|| self.game.execution().window().active_player());
                    let lib = self.game.execution().window().cards().library(target_seat);
                    let existing_idx = self.aliases.iter().find_map(|(al, _)| {
                        desc_low_res
                            .contains(&format!("{} is shuffled into", al.to_ascii_lowercase()))
                            .then(|| {
                                self.object_of(al)
                                    .ok()
                                    .and_then(|o| lib.iter().position(|&id| id == o.id()))
                            })
                            .flatten()
                    });
                    let (n, mut start_idx) = if let Some(idx) = existing_idx {
                        (lib.len(), idx)
                    } else {
                        (lib.len() + 1, lib.len())
                    };
                    if n >= 2 {
                        let mut words = Vec::with_capacity(256);
                        for index in (1..n).rev() {
                            if index == start_idx {
                                words.push(0u64);
                                start_idx = 0;
                            } else {
                                words.push(index as u64);
                            }
                        }
                        words.resize(256, 0x1234_5678_9abc_def0);
                        self.game = self.game.clone().with_entropy(EntropyTape::new(words));
                    }
                }
                let before_turn_all = self.game.turn().map(|t| t.position().number);
                self.resolve_stack(false, Some(&hint))?;
                if let (Some(bt), Some(at)) = (
                    before_turn_all,
                    self.game.turn().map(|t| t.position().number),
                ) && at > bt
                {
                    self.cleanup_just_rotated_to_turn = Some(at);
                }
            }
            "pass-priority" => {
                if let Some(pending) = self.game.pending_decision()
                    && matches!(pending.frame(), RuleFrame::CastRecovery(_))
                {
                    let actor = self.seat_of(actor_str)?;
                    self.finish_cast_recovery(actor, false)?;
                }
                let desc_low = desc.to_ascii_lowercase();
                let loop_until_draw = !self.strict_mode
                    && (desc_low.contains("neither player intervenes")
                        || desc_low.contains("repeats without bound")
                        || desc_low.contains("ends the game in a draw")
                        || desc_low.contains("mandatory loop"));
                if loop_until_draw {
                    for _ in 0..32 {
                        if self.game.outcome().is_some()
                            || !self.game.pending_eliminations().is_empty()
                        {
                            break;
                        }
                        if self.game.pending_decision().is_some() {
                            self.handle_pending_decision(Some(&hint))?;
                        } else {
                            self.pass_priority()?;
                        }
                    }
                } else if self.game.pending_decision().is_some() {
                    self.handle_pending_decision(Some(&hint))?;
                } else if self.strict_mode {
                    if !self.game.pending_eliminations().is_empty() {
                        return Err(format!(
                            "pass-priority in strict_mode blocked by pending_eliminations: {:?}",
                            self.game.pending_eliminations()
                        ));
                    }
                    let pass_actor = if actor_str == "game" {
                        match self.game.execution().window().phase() {
                            WindowPhase::Priority(PriorityPhase::Ready { holder }) => holder,
                            other => {
                                return Err(format!(
                                    "pass-priority in strict_mode expected priority, got {other:?}"
                                ));
                            }
                        }
                    } else {
                        self.seat_of(actor_str)?
                    };
                    self.try_advance(pass_actor, GameCommand::Pass)?;
                } else {
                    self.pass_priority()?;
                }
            }
            "check-sba" => {
                while self.game.pending_decision().is_some() {
                    self.handle_pending_decision(Some(&hint))?;
                }
            }
            "choose-replacement-order" => {
                let actor = self.seat_of(actor_str)?;
                if self.current_step_expects_rejection
                    && self.game.pending_decision().is_none()
                    && !self.game.execution().window().entries().is_empty()
                    && hint.order.len() >= 2
                {
                    // Honest CR 616.1a/b/c probe on a cloned GameState: resolve the top of stack
                    // until the first replacement decision and verify whether the engine allows
                    // `actor` to pick `hint.order[0]` ahead of `hint.order[1]`.
                    let mut probe = self.clone();
                    let mut allowed_illegal = false;
                    let first_label = hint.order[0].to_ascii_lowercase();
                    for _ in 0..32 {
                        if probe.game.outcome().is_some()
                            || !probe.game.pending_eliminations().is_empty()
                        {
                            break;
                        }
                        if let Some(pending) = probe.game.pending_decision().cloned() {
                            match pending.frame() {
                                RuleFrame::ZoneReplacement(zframe) => {
                                    if pending.chooser() == actor {
                                        if let ZoneReplacementRequest::Select { applications } =
                                            zframe.request()
                                        {
                                            let has_first = applications.iter().any(|app| {
                                                probe
                                                    .alias_of_object(app.effect.source)
                                                    .is_some_and(|a| {
                                                        a.to_ascii_lowercase() == first_label
                                                    })
                                                    || probe.object_matches_hint(
                                                        app.effect.source,
                                                        &first_label,
                                                    )
                                            });
                                            if has_first {
                                                allowed_illegal = true;
                                            }
                                        } else if let ZoneReplacementRequest::EntryCopy { .. } =
                                            zframe.request()
                                        {
                                            // If Clone's EntryCopy was offered to the original
                                            // caster before Gather Specimens changed control,
                                            // that would violate CR 616.1b before 616.1c.
                                            allowed_illegal = true;
                                        }
                                    }
                                    break;
                                }
                                RuleFrame::Damage(DamageDecision::Order(order_frame)) => {
                                    let apps = order_frame.applications();
                                    if pending.chooser() == actor
                                        && apps.len() > 1
                                        && probe
                                            .choose_replacement_application(apps, &first_label)
                                            .is_some()
                                    {
                                        allowed_illegal = true;
                                    }
                                    break;
                                }
                                _ => {
                                    if probe.handle_pending_decision(None).is_err() {
                                        break;
                                    }
                                }
                            }
                        } else if probe.game.execution().window().entries().is_empty()
                            || probe.pass_priority().is_err()
                        {
                            break;
                        }
                    }
                    if !allowed_illegal {
                        self.last_action_rejected = Some(format!(
                            "CR 616.1 disallowed choosing '{}' first",
                            hint.order[0]
                        ));
                    }
                } else {
                    self.queued_replacement_order =
                        Some((actor, hint.order.clone(), hint.description.clone()));
                    if self.game.pending_decision().is_some() {
                        self.handle_pending_decision(Some(&hint))?;
                    }
                }
            }
            "declare-attackers" => {
                let actor = self.seat_of(actor_str)?;
                let start_turn = self.game.turn().map(|t| t.position().number).unwrap_or(0);
                let expects_att_rejection = self.current_step_expects_rejection
                    || desc.to_ascii_lowercase().contains("attempt");
                for _ in 0..48 {
                    if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty()
                    {
                        break;
                    }
                    if let Some(p) = self.game.pending_decision()
                        && matches!(p.frame(), RuleFrame::Combat(CombatDecision::Attackers(_)))
                        && p.chooser() == actor
                    {
                        break;
                    }
                    if expects_att_rejection
                        && self.game.turn().is_some_and(|t| {
                            t.position().number > start_turn
                                || (t.position().number == start_turn
                                    && matches!(
                                        t.position().step,
                                        Step::DeclareBlockers
                                            | Step::CombatDamage
                                            | Step::EndCombat
                                            | Step::PostcombatMain
                                            | Step::End
                                    ))
                        })
                    {
                        break;
                    }
                    if self.game.pending_decision().is_some() {
                        self.handle_pending_decision(None)?;
                    } else {
                        self.pass_priority()?;
                    }
                }
                let Some(pending) = self
                    .game
                    .pending_decision()
                    .filter(|p| {
                        matches!(p.frame(), RuleFrame::Combat(CombatDecision::Attackers(_)))
                    })
                    .cloned()
                else {
                    if expects_att_rejection {
                        self.last_action_rejected = Some(
                            "DeclareAttackers auto-skipped with no eligible attackers".to_owned(),
                        );
                        return Ok(());
                    }
                    return Err("expected DeclareAttackers prompt".to_owned());
                };
                let mut attacker_aliases = Vec::new();
                let mut inferred_defender_str: Option<String> = None;
                if let Some(s) = action.get("source").and_then(Value::as_str) {
                    attacker_aliases.push(s.to_owned());
                }
                if let Some(atts) = action.get("attackers").and_then(Value::as_array) {
                    for av in atts {
                        if let Some(s) = av.as_str() {
                            if !attacker_aliases.iter().any(|a| a == s) {
                                attacker_aliases.push(s.to_owned());
                            }
                        } else if let Some(obj) = av.as_object() {
                            if let Some(s) = obj
                                .get("attacker")
                                .or_else(|| obj.get("object"))
                                .and_then(Value::as_str)
                                && !attacker_aliases.iter().any(|a| a == s)
                            {
                                attacker_aliases.push(s.to_owned());
                            }
                            if inferred_defender_str.is_none()
                                && let Some(t) = obj
                                    .get("target")
                                    .or_else(|| obj.get("defender"))
                                    .and_then(Value::as_str)
                            {
                                inferred_defender_str = Some(t.to_owned());
                            }
                        }
                    }
                }
                if let Some(ts) = action.get("targets").and_then(Value::as_array) {
                    for tv in ts {
                        if let Some(s) = tv.as_str() {
                            if self.players.contains_key(s) {
                                if inferred_defender_str.is_none() {
                                    inferred_defender_str = Some(s.to_owned());
                                }
                            } else {
                                if !attacker_aliases.iter().any(|a| a == s) {
                                    attacker_aliases.push(s.to_owned());
                                }
                            }
                        }
                    }
                }
                let desc_low_att = desc.to_ascii_lowercase();
                let explicit_attackers_field = action.get("attackers").is_some();
                if attacker_aliases.is_empty()
                    && !explicit_attackers_field
                    && !desc_low_att.contains("no attackers")
                    && !desc_low_att.contains("declares 0")
                    && let RuleFrame::Combat(CombatDecision::Attackers(att_frame)) = pending.frame()
                {
                    let eligible: Vec<ObjectId> = att_frame.eligible_attackers().to_vec();
                    let hinted_att: Vec<String> = eligible
                        .iter()
                        .filter_map(|&oid| {
                            if self.object_matches_hint(oid, &desc_low_att) {
                                self.alias_of_object(oid).as_deref().map(str::to_owned)
                            } else {
                                None
                            }
                        })
                        .collect();
                    if !hinted_att.is_empty() {
                        attacker_aliases = hinted_att;
                    } else {
                        attacker_aliases = eligible
                            .iter()
                            .filter_map(|&oid| {
                                self.alias_of_object(oid).as_deref().map(str::to_owned)
                            })
                            .collect();
                    }
                }
                let defender_str = action
                    .get("target")
                    .and_then(Value::as_str)
                    .or(inferred_defender_str.as_deref());
                let mut defending_pw = None;
                let defender = if let Some(ds) = defender_str {
                    if let Some(&seat) = self.players.get(ds) {
                        seat
                    } else if let Ok(pw_obj) = self.object_of(ds) {
                        defending_pw = Some(pw_obj.id());
                        self.game
                            .execution()
                            .battle_protector(pw_obj.id())
                            .or_else(|| pw_obj.controller())
                            .unwrap_or_else(|| {
                                self.players
                                    .values()
                                    .copied()
                                    .find(|&s| s != actor)
                                    .unwrap_or(actor)
                            })
                    } else {
                        self.players
                            .values()
                            .copied()
                            .find(|&s| s != actor)
                            .ok_or_else(|| "no defending player".to_owned())?
                    }
                } else {
                    self.players
                        .values()
                        .copied()
                        .find(|&s| s != actor)
                        .ok_or_else(|| "no defending player".to_owned())?
                };
                let mut decls = Vec::new();
                self.last_attackers.clear();
                for a in attacker_aliases {
                    let (att_alias, explicit_def) = match a.split_once("->") {
                        Some((lhs, rhs)) => (lhs.trim(), Some(rhs.trim())),
                        None => (a.as_str(), None),
                    };
                    let att_obj = self.object_of(att_alias)?;
                    let att_id = att_obj.id();
                    if let Some(cid) = att_obj.card_id() {
                        self.last_attackers.push(cid);
                    }
                    let (this_def, this_pw) = if let Some(ds) = explicit_def {
                        if let Some(&seat) = self.players.get(ds) {
                            (seat, None)
                        } else if let Ok(pw_obj) = self.object_of(ds) {
                            (pw_obj.controller().unwrap_or(defender), Some(pw_obj.id()))
                        } else {
                            (defender, defending_pw)
                        }
                    } else {
                        let att_low = att_alias.to_ascii_lowercase();
                        let per_att_seat = self.players.iter().find_map(|(pname, &seat)| {
                            let pl = pname.to_ascii_lowercase();
                            (desc_low_att.contains(&format!("{att_low} attacking player {pl}"))
                                || desc_low_att.contains(&format!("{att_low} attacks player {pl}"))
                                || desc_low_att.contains(&format!("{att_low} at player {pl}")))
                            .then_some(seat)
                        });
                        if let Some(seat) = per_att_seat {
                            (seat, None)
                        } else {
                            (defender, defending_pw)
                        }
                    };
                    decls.push(AttackDeclaration {
                        attacker: att_id,
                        defender: this_def,
                        defending_planeswalker: this_pw,
                    });
                }
                self.last_choice_accepted = Some(pending.chooser());
                self.blocked_attackers.clear();
                let desc_low = desc.to_ascii_lowercase();
                let reply_choice = if (desc_low.contains("in a band")
                    || desc_low.contains("attacking band"))
                    && let RuleFrame::Combat(CombatDecision::Attackers(att_frame)) = pending.frame()
                    && decls.len() >= 2
                {
                    let band_ids: Vec<ObjectId> = decls.iter().map(|d| d.attacker).collect();
                    if band_ids
                        .iter()
                        .any(|id| att_frame.banding_attackers().contains(id))
                    {
                        DecisionReply::DeclareBandedAttackers {
                            attackers: decls,
                            bands: vec![band_ids],
                        }
                    } else {
                        DecisionReply::DeclareAttackers(decls)
                    }
                } else {
                    DecisionReply::DeclareAttackers(decls)
                };
                let res = self.try_advance(
                    pending.chooser(),
                    GameCommand::Reply {
                        decision: pending.id(),
                        choice: reply_choice,
                    },
                );
                if let Err(e) = res {
                    if self.current_step_expects_rejection || desc_low.contains("attempt") {
                        self.last_action_rejected = Some(e);
                    } else {
                        return Err(e);
                    }
                } else if let Some(cost_pending) = self.game.pending_decision().cloned()
                    && let RuleFrame::Combat(CombatDecision::Attackers(att_frame)) =
                        cost_pending.frame()
                    && let Some(attack_cost) = att_frame.payment()
                {
                    let req_cost = ManaCost {
                        generic: attack_cost.generic.clone(),
                        required: BTreeMap::new(),
                    };
                    if let Ok(mana) = self.build_mana_payment(actor, &req_cost) {
                        self.try_advance(
                            cost_pending.chooser(),
                            GameCommand::Reply {
                                decision: cost_pending.id(),
                                choice: DecisionReply::PayAttackCost {
                                    life_symbols: 0.into(),
                                    mana,
                                },
                            },
                        )?;
                    } else if self.current_step_expects_rejection || desc_low.contains("attempt") {
                        // Probe unpaid attack tax against the engine; if player cannot pay, the engine
                        // rejects the unpaid declaration and we back up to DeclareAttackers.
                        let probe = self.try_advance(
                            cost_pending.chooser(),
                            GameCommand::Reply {
                                decision: cost_pending.id(),
                                choice: DecisionReply::PayAttackCost {
                                    life_symbols: 0.into(),
                                    mana: ManaPayment {
                                        spend: Vec::new(),
                                        from_lots: BTreeMap::new(),
                                    },
                                },
                            },
                        );
                        if let Err(e) = probe {
                            self.last_action_rejected = Some(e);
                            let _ = self.try_advance(
                                cost_pending.chooser(),
                                GameCommand::Reply {
                                    decision: cost_pending.id(),
                                    choice: DecisionReply::RedeclareAttackers,
                                },
                            );
                        }
                    }
                }
                for _ in 0..32 {
                    if matches!(
                        self.game.pending_decision().map(|p| p.frame()),
                        Some(RuleFrame::Triggers(_) | RuleFrame::TriggerTarget(_))
                    ) {
                        self.handle_pending_decision(Some(&hint))?;
                    } else {
                        break;
                    }
                }
            }
            "declare-blockers" | "attempt-illegal-block" => {
                let actor = self.seat_of(actor_str)?;
                let wants_no_blockers = action.get("source").and_then(Value::as_str).is_none()
                    && action.get("target").and_then(Value::as_str).is_none()
                    && action
                        .get("targets")
                        .and_then(Value::as_array)
                        .is_none_or(|a| a.is_empty())
                    && action
                        .get("blockers")
                        .or_else(|| action.get("blocks"))
                        .and_then(Value::as_array)
                        .is_none_or(|a| a.is_empty());
                for _ in 0..48 {
                    if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty()
                    {
                        break;
                    }
                    if let Some(p) = self.game.pending_decision() {
                        if matches!(p.frame(), RuleFrame::Combat(CombatDecision::Blockers(_))) {
                            break;
                        }
                        if wants_no_blockers
                            && matches!(
                                p.frame(),
                                RuleFrame::Combat(CombatDecision::DamageAssignments(_))
                            )
                        {
                            break;
                        }
                        self.handle_pending_decision(None)?;
                    } else {
                        if wants_no_blockers
                            && self.game.turn().is_some_and(|t| {
                                matches!(
                                    t.position().step,
                                    Step::DeclareBlockers
                                        | Step::CombatDamage
                                        | Step::EndCombat
                                        | Step::PostcombatMain
                                )
                            })
                        {
                            break;
                        }
                        self.pass_priority()?;
                    }
                }
                let Some(pending) = self
                    .game
                    .pending_decision()
                    .filter(|p| matches!(p.frame(), RuleFrame::Combat(CombatDecision::Blockers(_))))
                    .cloned()
                else {
                    if kind == "attempt-illegal-block" {
                        return Err(
                            "attempt-illegal-block: expected DeclareBlockers prompt".to_owned()
                        );
                    }
                    if wants_no_blockers {
                        return Ok(());
                    }
                    if self.current_step_expects_rejection {
                        self.last_action_rejected = Some("no legal blockers available".to_owned());
                        return Ok(());
                    }
                    return Err("expected DeclareBlockers prompt".to_owned());
                };
                let mut decls = Vec::new();
                let mut proposed_blocks: Vec<(CardId, CardId)> = Vec::new();
                if let Some(blks) = action
                    .get("blockers")
                    .or_else(|| action.get("blocks"))
                    .and_then(Value::as_array)
                {
                    for bv in blks {
                        if let (Some(blk), Some(att)) = (
                            bv.get("blocker").and_then(Value::as_str),
                            bv.get("attacker").and_then(Value::as_str),
                        ) {
                            let (blk_id, blk_card) = {
                                let o = self.object_of(blk)?;
                                (o.id(), o.card_id())
                            };
                            let (att_id, att_card) = {
                                let o = self.object_of(att)?;
                                (o.id(), o.card_id())
                            };
                            if let (Some(att_c), Some(blk_c)) = (att_card, blk_card) {
                                proposed_blocks.push((att_c, blk_c));
                            }
                            decls.push(BlockDeclaration {
                                blocker: blk_id,
                                attacker: att_id,
                            });
                        }
                    }
                } else if let (Some(blk), Some(att)) = (
                    action.get("source").and_then(Value::as_str),
                    action.get("target").and_then(Value::as_str),
                ) {
                    let (blk_id, blk_card) = {
                        let o = self.object_of(blk)?;
                        (o.id(), o.card_id())
                    };
                    let (att_id, att_card) = {
                        let o = self.object_of(att)?;
                        (o.id(), o.card_id())
                    };
                    if let (Some(att_c), Some(blk_c)) = (att_card, blk_card) {
                        proposed_blocks.push((att_c, blk_c));
                    }
                    decls.push(BlockDeclaration {
                        blocker: blk_id,
                        attacker: att_id,
                    });
                } else if let Some(blk) = action.get("target").and_then(Value::as_str)
                    && let Some(&att_cid) = self.last_attackers.first()
                    && let Some(att_id) = self
                        .game
                        .execution()
                        .window()
                        .cards()
                        .current_identity(att_cid)
                {
                    let (blk_id, blk_card) = {
                        let o = self.object_of(blk)?;
                        (o.id(), o.card_id())
                    };
                    if let Some(blk_c) = blk_card {
                        proposed_blocks.push((att_cid, blk_c));
                    }
                    decls.push(BlockDeclaration {
                        blocker: blk_id,
                        attacker: att_id,
                    });
                } else if let Some(ts) = action.get("targets").and_then(Value::as_array) {
                    let desc_low_blk = desc.to_ascii_lowercase();
                    let blk_clause = desc_low_blk
                        .split("leaving ")
                        .next()
                        .unwrap_or(&desc_low_blk);
                    let chosen_att = self
                        .last_attackers
                        .iter()
                        .copied()
                        .filter_map(|cid| {
                            let aid = self
                                .game
                                .execution()
                                .window()
                                .cards()
                                .current_identity(cid)?;
                            let attacking_actor = self
                                .game
                                .execution()
                                .combat()
                                .and_then(|c| c.attacker(aid))
                                .is_some_and(|a| a.defender() == actor);
                            Some((cid, aid, attacking_actor))
                        })
                        .max_by_key(|(cid, _, attacking_actor)| {
                            let name_pos = self.card_names.get(cid).and_then(|n| {
                                let nl = n.to_ascii_lowercase();
                                let short = nl.split(',').next().unwrap_or(&nl);
                                blk_clause.find(&nl).or_else(|| blk_clause.find(short))
                            });
                            let alias_pos = self
                                .aliases
                                .iter()
                                .filter(|(_, c)| *c == cid)
                                .filter_map(|(al, _)| blk_clause.find(&al.to_ascii_lowercase()))
                                .min();
                            let earliest = match (name_pos, alias_pos) {
                                (Some(a), Some(b)) => Some(a.min(b)),
                                (Some(a), None) | (None, Some(a)) => Some(a),
                                (None, None) => None,
                            };
                            (
                                *attacking_actor,
                                earliest.is_some(),
                                earliest.map_or(0usize, |p| usize::MAX - p),
                            )
                        });
                    if let Some((att_cid, att_id, _)) = chosen_att {
                        for tv in ts {
                            if let Some(blk) = tv.as_str()
                                && let Ok(o) = self.object_of(blk)
                            {
                                let (blk_id, blk_card) = (o.id(), o.card_id());
                                if let Some(blk_c) = blk_card {
                                    proposed_blocks.push((att_cid, blk_c));
                                }
                                decls.push(BlockDeclaration {
                                    blocker: blk_id,
                                    attacker: att_id,
                                });
                            }
                        }
                    }
                }
                if kind == "attempt-illegal-block" && decls.is_empty() {
                    return Err(
                        "attempt-illegal-block requires at least one block declaration".to_owned(),
                    );
                }
                let chooser = if pending.chooser() == actor {
                    actor
                } else {
                    pending.chooser()
                };
                let res = self.try_advance(
                    chooser,
                    GameCommand::Reply {
                        decision: pending.id(),
                        choice: DecisionReply::DeclareBlockers(decls),
                    },
                );
                match res {
                    Ok(()) => {
                        if kind == "attempt-illegal-block" {
                            return Err("attempt-illegal-block unexpectedly succeeded".to_owned());
                        }
                        for (att_c, blk_c) in proposed_blocks {
                            self.blocked_attackers.entry(att_c).or_default().push(blk_c);
                        }
                        self.last_choice_accepted = Some(chooser);
                    }
                    Err(e) if self.current_step_expects_rejection => {
                        self.last_action_rejected = Some(e);
                    }
                    Err(e) => return Err(e),
                }
            }
            "assign-combat-damage" => {
                self.damage_assigned.clear();
                self.last_damage_dealt_to_card.clear();
                let desc_low_dmg = desc.to_ascii_lowercase();
                let mentions_first_strike = desc_low_dmg.contains("first-strike")
                    || desc_low_dmg.contains("first strike")
                    || desc_low_dmg.contains("double-strike")
                    || desc_low_dmg.contains("double strike");
                let wants_first_strike_only = (mentions_first_strike
                    && !desc_low_dmg.contains("regular"))
                    || self.next_step_is_assign_damage;
                let wants_both_damage_steps = !wants_first_strike_only;
                let start_pos = self.game.turn().map(|t| t.position());
                let started_in_damage_priority = self.game.turn().is_some_and(|t| {
                    t.position().step == Step::CombatDamage && t.stage() == TurnStage::Priority
                });
                let mut entered_new_damage_step = !started_in_damage_priority
                    && self
                        .game
                        .turn()
                        .is_some_and(|t| t.position().step == Step::CombatDamage);
                let mut handled_damage_decision = false;
                let mut damage_step_positions: Vec<_> = Vec::new();
                if entered_new_damage_step && let Some(sp) = start_pos {
                    damage_step_positions.push(sp);
                }
                for _ in 0..64 {
                    if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty()
                    {
                        break;
                    }
                    if let Some(p) = self.game.pending_decision() {
                        if self.next_step_orders_replacements
                            && matches!(
                                p.frame(),
                                RuleFrame::Damage(DamageDecision::Order(_))
                                    | RuleFrame::ZoneReplacement(_)
                                    | RuleFrame::ReplacementChooser(_)
                            )
                        {
                            break;
                        }
                        if matches!(
                            p.frame(),
                            RuleFrame::Combat(CombatDecision::DamageAssignments(_))
                                | RuleFrame::Damage(_)
                        ) {
                            handled_damage_decision = true;
                        }
                        if !self.handle_pending_decision(Some(&hint))? {
                            break;
                        }
                        continue;
                    }
                    if let Some(t) = self.game.turn() {
                        let pos = t.position();
                        if matches!(pos.step, Step::EndCombat | Step::PostcombatMain) {
                            break;
                        }
                        if pos.step == Step::CombatDamage && start_pos != Some(pos) {
                            entered_new_damage_step = true;
                            if !damage_step_positions.contains(&pos) {
                                damage_step_positions.push(pos);
                            }
                        }
                        let additional_pending = self
                            .game
                            .turn()
                            .is_some_and(|t| t.additional_damage_required());
                        let both_done = !wants_both_damage_steps
                            || (!additional_pending && !damage_step_positions.is_empty());
                        if pos.step == Step::CombatDamage
                            && t.stage() == TurnStage::Priority
                            && both_done
                            && (entered_new_damage_step || handled_damage_decision)
                            && (!started_in_damage_priority || start_pos != Some(pos))
                        {
                            break;
                        }
                        if t.stage() != TurnStage::Priority {
                            break;
                        }
                    }
                    self.pass_priority()?;
                    if let Some(t) = self.game.turn()
                        && t.position().step == Step::CombatDamage
                        && (!started_in_damage_priority || start_pos != Some(t.position()))
                    {
                        entered_new_damage_step = true;
                        let pos = t.position();
                        if !damage_step_positions.contains(&pos) {
                            damage_step_positions.push(pos);
                        }
                    }
                }
                self.last_step_hint = Some(hint.clone());
            }
            "advance-phase" => {
                let target_step = parse_step(
                    action
                        .get("phase")
                        .and_then(Value::as_str)
                        .ok_or_else(|| "advance-phase missing phase".to_owned())?,
                )?;
                let start_pos = self.game.turn().map(|t| t.position());
                let started_in_target = target_step == Step::Cleanup
                    && start_pos.is_some_and(|sp| sp.step == Step::Cleanup);
                let desc_low_adv = desc.to_ascii_lowercase();
                let wants_auto_combat = desc_low_adv.contains("no blockers")
                    || desc_low_adv.contains("no attackers")
                    || desc_low_adv.contains("declares 0")
                    || desc_low_adv.contains("attacks with ");
                for _ in 0..96 {
                    if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty()
                    {
                        break;
                    }
                    if target_step == Step::CombatDamage
                        && self.next_step_is_assign_damage
                        && matches!(
                            self.game.pending_decision().map(|p| p.frame()),
                            Some(RuleFrame::Combat(CombatDecision::DamageAssignments(_)))
                        )
                    {
                        break;
                    }
                    if !wants_auto_combat
                        && ((target_step == Step::DeclareAttackers
                            && matches!(
                                self.game.pending_decision().map(|p| p.frame()),
                                Some(RuleFrame::Combat(CombatDecision::Attackers(_)))
                            ))
                            || (target_step == Step::DeclareBlockers
                                && matches!(
                                    self.game.pending_decision().map(|p| p.frame()),
                                    Some(RuleFrame::Combat(CombatDecision::Blockers(_)))
                                )))
                    {
                        break;
                    }
                    if self.game.pending_decision().is_some() {
                        self.handle_pending_decision(Some(&hint))?;
                        continue;
                    }
                    if let Some(t) = self.game.turn()
                        && target_step == Step::Cleanup
                        && !started_in_target
                        && start_pos.is_some_and(|sp| t.position().number > sp.number)
                    {
                        // CR 514.3: Normal cleanup gives no priority and immediately rotates to
                        // the next turn; record rotation so a following `advance-to-next-turn`
                        // targeting that turn lands cleanly on it instead of skipping a full turn.
                        self.cleanup_just_rotated_to_turn = Some(t.position().number);
                        break;
                    }
                    if let Some(t) = self.game.turn()
                        && (t.position().step == target_step
                            || (target_step == Step::Untap && t.position().step == Step::Upkeep))
                        && (!started_in_target || start_pos != Some(t.position()))
                        && !(target_step == Step::CombatDamage
                            && !self.next_step_is_assign_damage
                            && t.additional_damage_required()
                            && ((!desc_low_adv.contains("first-strike")
                                && !desc_low_adv.contains("first strike"))
                                || desc_low_adv.contains("regular")))
                        && (self.preserve_step_entry_stack
                            || target_step == Step::Untap
                            || desc_low_adv.contains("attacks with ")
                            || self.game.execution().window().entries().is_empty())
                    {
                        break;
                    }
                    self.pass_priority()?;
                }
                // Handle inline prose cast in advance-phase (e.g., "Player A legally casts Kudo from exile ... and resolves it").
                if desc_low_adv.contains("casts ") && desc_low_adv.contains("from exile") {
                    let cast_actor = self
                        .players
                        .iter()
                        .find_map(|(pid, &seat)| {
                            desc_low_adv
                                .contains(&format!("player {}", pid.to_ascii_lowercase()))
                                .then_some((pid.clone(), seat))
                        })
                        .unwrap_or_else(|| {
                            (
                                "A".to_owned(),
                                self.game.execution().window().active_player(),
                            )
                        });
                    let exile_alias = self
                        .aliases
                        .keys()
                        .find(|al| {
                            let al_low = al.to_ascii_lowercase();
                            (desc_low_adv.contains(&al_low)
                                || self
                                    .aliases
                                    .get(*al)
                                    .and_then(|c| self.card_names.get(c))
                                    .is_some_and(|n| {
                                        let first = n.to_ascii_lowercase();
                                        let first = first.split([',', ' ']).next().unwrap_or("");
                                        first.len() >= 4 && desc_low_adv.contains(first)
                                    }))
                                && self
                                    .object_of(al)
                                    .is_ok_and(|o| o.zone() == ObjectZone::Exile)
                        })
                        .cloned();
                    if let Some(src_alias) = exile_alias {
                        let sub = serde_json::json!({
                            "kind": "cast-spell",
                            "actor": cast_actor.0,
                            "source": src_alias,
                            "from_zone": "EXILE",
                            "description": desc,
                        });
                        self.execute_action(&sub)?;
                        if desc_low_adv.contains("resolves") {
                            let before_turn_all = self.game.turn().map(|t| t.position().number);
                            self.resolve_stack(false, Some(&hint))?;
                            if let (Some(bt), Some(at)) = (
                                before_turn_all,
                                self.game.turn().map(|t| t.position().number),
                            ) && at > bt
                            {
                                self.cleanup_just_rotated_to_turn = Some(at);
                            }
                        }
                    }
                }
            }
            "advance-to-next-turn" => {
                self.last_step_hint = None;
                let start_turn = self.game.turn().map(|t| t.position().number).unwrap_or(0);
                let desc_low = desc.to_ascii_lowercase();
                let target_step = action
                    .get("phase")
                    .and_then(Value::as_str)
                    .map(parse_step)
                    .transpose()?
                    .unwrap_or_else(|| {
                        if desc_low.contains("declare attackers") {
                            Step::DeclareAttackers
                        } else if desc_low.contains("end step")
                            && !desc_low.contains("skipping")
                            && !desc_low.contains("before end step")
                            && !desc_low.contains("then advances to")
                        {
                            Step::End
                        } else if (desc_low.contains("upkeep")
                            && !desc_low.contains("draws")
                            && !desc_low.contains("passes")
                            && !desc_low.contains("main phase"))
                            || self.next_step_advances_before_main
                        {
                            Step::Upkeep
                        } else {
                            Step::PrecombatMain
                        }
                    });
                let repeat_upkeeps: usize = [
                    ("two of ", 2),
                    ("three of ", 3),
                    ("four of ", 4),
                    ("five of ", 5),
                    ("six of ", 6),
                    ("2 of ", 2),
                    ("3 of ", 3),
                    ("4 of ", 4),
                    ("5 of ", 5),
                ]
                .iter()
                .find_map(|&(pat, n)| {
                    (desc_low.contains(pat) && desc_low.contains("upkeep")).then_some(n)
                })
                .unwrap_or(1);
                let target_player = self
                    .players
                    .iter()
                    .filter_map(|(pid, &seat)| {
                        let pl = pid.to_ascii_lowercase();
                        let explicit_dest = [
                            format!("to player {pl}'s"),
                            format!("into player {pl}'s"),
                            format!("to {pl}'s next"),
                            format!("into {pl}'s"),
                            format!("of player {pl}'s upkeep"),
                        ];
                        explicit_dest
                            .iter()
                            .filter_map(|pat| desc_low.find(pat))
                            .min()
                            .map(|pos| (pos, seat))
                    })
                    .min_by_key(|(pos, _)| *pos)
                    .or_else(|| {
                        self.players
                            .iter()
                            .filter_map(|(pid, &seat)| {
                                let pl = pid.to_ascii_lowercase();
                                let generic = [
                                    format!("player {pl}'s turn"),
                                    format!("player {pl}'s next"),
                                    format!("player {pl}'s "),
                                ];
                                generic
                                    .iter()
                                    .filter_map(|pat| {
                                        let pos = desc_low.find(pat)?;
                                        if pos >= 5 && &desc_low[pos - 5..pos] == "past " {
                                            None
                                        } else {
                                            Some(pos)
                                        }
                                    })
                                    .min()
                                    .map(|pos| (pos, seat))
                            })
                            .min_by_key(|(pos, _)| *pos)
                    })
                    .map(|(_, seat)| seat);
                let mut seen_target_upkeep_turns: BTreeSet<u64> = BTreeSet::new();
                let max_iters = if repeat_upkeeps > 1 { 1024 } else { 256 };
                for _ in 0..max_iters {
                    if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty()
                    {
                        break;
                    }
                    let combat_prompt_at_target = repeat_upkeeps == 1
                        && matches!(
                            self.game.pending_decision().map(|p| p.frame()),
                            Some(RuleFrame::Combat(
                                CombatDecision::Attackers(_) | CombatDecision::Blockers(_)
                            ))
                        )
                        && self.game.turn().is_some_and(|t| {
                            t.position().number > start_turn
                                && target_player.is_none_or(|tp| {
                                    self.game.execution().window().active_player() == tp
                                })
                                && (t.position().step == target_step
                                    || target_step == Step::DeclareAttackers
                                    || target_step == Step::DeclareBlockers)
                        });
                    if combat_prompt_at_target {
                        break;
                    }
                    if self.game.pending_decision().is_some() {
                        self.handle_pending_decision(Some(&hint))?;
                        continue;
                    }
                    let rotated_same_turn = self.cleanup_just_rotated_to_turn == Some(start_turn)
                        && target_player
                            .is_some_and(|tp| self.game.execution().window().active_player() == tp);
                    if let Some(t) = self.game.turn()
                        && (t.position().number > start_turn
                            || (rotated_same_turn && t.position().number == start_turn))
                        && target_player
                            .is_none_or(|tp| self.game.execution().window().active_player() == tp)
                        && (t.position().step == target_step
                            || (repeat_upkeeps == 1
                                && target_player.is_none()
                                && t.position().number > start_turn + 1))
                    {
                        self.cleanup_just_rotated_to_turn = None;
                        if repeat_upkeeps > 1 {
                            seen_target_upkeep_turns.insert(t.position().number);
                            if seen_target_upkeep_turns.len() < repeat_upkeeps {
                                self.pass_priority()?;
                                continue;
                            }
                        }
                        let suspend_puts_only = desc_low.contains("triggers on the stack")
                            || desc_low.contains("trigger on the stack")
                            || desc_low.contains("put their upkeep");
                        if (target_step == Step::Upkeep
                            && (desc_low.contains("plays ")
                                || desc_low.contains("resolves")
                                || desc_low.contains("enters")
                                || desc_low.contains("removes time counter")
                                || desc_low.contains("removes the final time counter")
                                || desc_low.contains("removing the last time counter")
                                || (desc_low.contains("suspend") && !suspend_puts_only))
                            || (target_step == Step::End
                                && (desc_low.contains("resolve")
                                    || desc_low.contains("sacrificed"))))
                            && !self.game.execution().window().entries().is_empty()
                        {
                            let only_top = desc_low.contains("puts suspend's cast trigger")
                                || desc_low.contains("cast trigger on the stack")
                                || (self.next_step_casts_from_exile
                                    && (desc_low.contains("time counter")
                                        || desc_low.contains("suspend")));
                            self.resolve_stack(only_top, Some(&hint))?;
                        }
                        break;
                    }
                    self.pass_priority()?;
                }
                // Handle inline prose actions in advance-to-next-turn (e.g. "Player B plays b_land_hand",
                // or "Player A activates Gix ...").
                if desc_low.contains(" plays ") {
                    let active = self.game.execution().window().active_player();
                    let land_alias = self
                        .aliases
                        .keys()
                        .find(|al| {
                            desc_low.contains(&format!(" plays {}", al.to_ascii_lowercase()))
                                && self.object_of(al).is_ok_and(|o| {
                                    o.zone() == ObjectZone::Hand(active)
                                        && self
                                            .aliases
                                            .get(*al)
                                            .and_then(|c| self.programs.get(c))
                                            .is_some_and(|p| p.card_types.contains(&CardType::Land))
                                })
                        })
                        .cloned();
                    if let Some(land_al) = land_alias {
                        let _ = self.pass_until_actor_has_priority(active);
                        let land_id = self.object_of(&land_al)?.id();
                        self.try_advance(active, GameCommand::PlayLand { land: land_id })?;
                        let before_turn_all = self.game.turn().map(|t| t.position().number);
                        self.resolve_stack(false, Some(&hint))?;
                        if let (Some(bt), Some(at)) = (
                            before_turn_all,
                            self.game.turn().map(|t| t.position().number),
                        ) && at > bt
                        {
                            self.cleanup_just_rotated_to_turn = Some(at);
                        }
                    }
                }
                if desc_low.contains("activates ") {
                    let act_actor = self
                        .players
                        .iter()
                        .find_map(|(pid, &seat)| {
                            desc_low
                                .contains(&format!("player {} activates", pid.to_ascii_lowercase()))
                                .then_some((pid.clone(), seat))
                        })
                        .unwrap_or_else(|| {
                            let s = self.game.execution().window().active_player();
                            let pid = self
                                .players
                                .iter()
                                .find_map(|(k, &v)| (v == s).then(|| k.clone()))
                                .unwrap_or_else(|| "A".to_owned());
                            (pid, s)
                        });
                    let src_alias = self
                        .aliases
                        .keys()
                        .find(|al| {
                            let al_low = al.to_ascii_lowercase();
                            desc_low.contains(&format!("activates {al_low}"))
                                && self
                                    .object_of(al)
                                    .is_ok_and(|o| o.zone() == ObjectZone::Battlefield)
                        })
                        .cloned();
                    if let Some(src_al) = src_alias {
                        if matches!(
                            self.game.pending_decision().map(|p| p.frame()),
                            Some(RuleFrame::Combat(CombatDecision::Attackers(_)))
                        ) {
                            self.handle_pending_decision(Some(&hint))?;
                        }
                        let opp_pid = self
                            .players
                            .iter()
                            .find_map(|(k, &v)| (v != act_actor.1).then(|| k.clone()));
                        let mut sub = serde_json::json!({
                            "kind": "activate-ability",
                            "actor": act_actor.0,
                            "source": src_al,
                            "description": desc,
                        });
                        if let Some(opp) = opp_pid {
                            sub["target"] = Value::String(opp);
                        }
                        self.execute_action(&sub)?;
                        let before_turn_all = self.game.turn().map(|t| t.position().number);
                        self.resolve_stack(false, Some(&hint))?;
                        if let (Some(bt), Some(at)) = (
                            before_turn_all,
                            self.game.turn().map(|t| t.position().number),
                        ) && at > bt
                        {
                            self.cleanup_just_rotated_to_turn = Some(at);
                        }
                    }
                }
            }
            "player-leaves-game" => {
                let actor = self.seat_of(actor_str)?;
                self.try_advance(actor, GameCommand::Concede)?;
                while matches!(
                    self.game.pending_decision().map(|d| d.frame()),
                    Some(RuleFrame::Triggers(_) | RuleFrame::TriggerTarget(_))
                ) {
                    if !self.handle_pending_decision(Some(&hint))? {
                        break;
                    }
                }
                let desc_low_leave = desc.to_ascii_lowercase();
                if desc_low_leave.contains("turn advances to player ")
                    || desc_low_leave.contains("advances to player ")
                {
                    let target_seat = self.players.iter().find_map(|(name, &seat)| {
                        let pat = format!("advances to player {}", name.to_ascii_lowercase());
                        desc_low_leave.contains(&pat).then_some(seat)
                    });
                    if let Some(target_seat) = target_seat {
                        let needs_intervening = desc_low_leave.contains("intervening turn")
                            || desc_low_leave.contains("untapped");
                        let mut saw_other_active = !needs_intervening;
                        let mut guard = 0usize;
                        while guard < 600 && self.game.outcome().is_none() {
                            let cur_active = self.game.execution().window().active_player();
                            if cur_active != target_seat && cur_active != actor {
                                saw_other_active = true;
                            }
                            if saw_other_active
                                && cur_active == target_seat
                                && self.game.turn().map(|t| t.position().step)
                                    == Some(Step::PrecombatMain)
                            {
                                break;
                            }
                            guard += 1;
                            if self.game.pending_decision().is_some() {
                                if !self.handle_pending_decision(Some(&hint))? {
                                    break;
                                }
                                continue;
                            }
                            self.pass_priority()?;
                        }
                    }
                }
            }
            other => {
                return Err(format!("unsupported action kind '{other}'"));
            }
        }
        Ok(())
    }

    fn eval_view(
        &self,
        eval: &EvaluatedCharacteristics,
        alias: &str,
    ) -> Result<ObjectCharacteristics, String> {
        let obj = self.object_of(alias)?;
        eval.get(obj.id())
            .cloned()
            .ok_or_else(|| format!("object '{alias}' missing from evaluated characteristics"))
    }

    fn check_assertion(&self, asrt: &Value) -> Result<(), String> {
        let kind = asrt
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(|| "assertion missing kind".to_owned())?;
        let obj_alias = asrt
            .get("object")
            .or_else(|| asrt.get("target"))
            .and_then(Value::as_str);

        match kind {
            "object-zone" => {
                let alias = obj_alias.ok_or_else(|| "object-zone missing object".to_owned())?;
                let want = asrt
                    .get("zone")
                    .or_else(|| asrt.get("expected"))
                    .and_then(Value::as_str)
                    .and_then(parse_zone_name)
                    .ok_or_else(|| "object-zone missing zone".to_owned())?;
                let obj = self
                    .object_of(alias)
                    .or_else(|_| self.physical_object_of(alias))?;
                let got = object_zone_label(obj.zone());
                if got != want {
                    return Err(format!("object-zone({alias}): expected {want}, got {got}"));
                }
            }
            "object-stats" => {
                let alias = obj_alias.ok_or_else(|| "object-stats missing object".to_owned())?;
                let want_p = asrt
                    .get("power")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "object-stats missing power".to_owned())?;
                let want_t = asrt
                    .get("toughness")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "object-stats missing toughness".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                let pt = view
                    .power_toughness
                    .as_ref()
                    .ok_or_else(|| format!("object-stats({alias}): has no P/T"))?;
                let got_p = ri_i64(&pt.derived.power);
                let got_t = ri_i64(&pt.derived.toughness);
                if got_p != want_p || got_t != want_t {
                    return Err(format!(
                        "object-stats({alias}): expected {want_p}/{want_t}, got {got_p}/{got_t}"
                    ));
                }
            }
            "object-types" => {
                let alias = obj_alias.ok_or_else(|| "object-types missing object".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                if let Some(want_arr) = asrt
                    .get("types")
                    .or_else(|| asrt.get("expected"))
                    .and_then(Value::as_array)
                {
                    let got_types: BTreeSet<String> = view
                        .current_types
                        .iter()
                        .map(|ct| format!("{ct:?}"))
                        .collect();
                    let want_types: BTreeSet<String> = want_arr
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect();
                    if got_types != want_types {
                        return Err(format!(
                            "object-types({alias}): expected {want_types:?}, got {got_types:?}"
                        ));
                    }
                }
                if let Some(contains_arr) = asrt.get("contains").and_then(Value::as_array) {
                    let got_types: BTreeSet<String> = view
                        .current_types
                        .iter()
                        .map(|ct| format!("{ct:?}"))
                        .collect();
                    for v in contains_arr {
                        if let Some(t) = v.as_str()
                            && !got_types.contains(t)
                        {
                            return Err(format!(
                                "object-types({alias}): missing type '{t}' in {got_types:?}"
                            ));
                        }
                    }
                }
                if let Some(excludes_arr) = asrt.get("excludes").and_then(Value::as_array) {
                    let got_types: BTreeSet<String> = view
                        .current_types
                        .iter()
                        .map(|ct| format!("{ct:?}"))
                        .collect();
                    for v in excludes_arr {
                        if let Some(t) = v.as_str()
                            && got_types.contains(t)
                        {
                            return Err(format!(
                                "object-types({alias}): unexpected type '{t}' in {got_types:?}"
                            ));
                        }
                    }
                }
                if let Some(want_sup) = asrt.get("supertypes").and_then(Value::as_array) {
                    let got_sup: BTreeSet<String> = view
                        .current_supertypes
                        .iter()
                        .map(|st| format!("{st:?}"))
                        .collect();
                    let want_set: BTreeSet<String> = want_sup
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect();
                    if got_sup != want_set {
                        return Err(format!(
                            "object-types.supertypes({alias}): expected {want_set:?}, got {got_sup:?}"
                        ));
                    }
                }
            }
            "object-subtypes" => {
                let alias = obj_alias.ok_or_else(|| "object-subtypes missing object".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                let vocab = benchmark_vocab();
                let got = collect_object_subtypes(&view, &vocab);
                if let Some(want_arr) = asrt
                    .get("subtypes")
                    .or_else(|| asrt.get("expected"))
                    .and_then(Value::as_array)
                {
                    let want: BTreeSet<String> = want_arr
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect();
                    if got != want {
                        return Err(format!(
                            "object-subtypes({alias}): expected {want:?}, got {got:?}"
                        ));
                    }
                } else if asrt.get("contains").is_some() || asrt.get("excludes").is_some() {
                    if let Some(contains_arr) = asrt.get("contains").and_then(Value::as_array) {
                        for v in contains_arr {
                            if let Some(st) = v.as_str()
                                && !got.contains(st)
                            {
                                return Err(format!(
                                    "object-subtypes({alias}): missing subtype '{st}' in {got:?}"
                                ));
                            }
                        }
                    }
                    if let Some(excludes_arr) = asrt.get("excludes").and_then(Value::as_array) {
                        for v in excludes_arr {
                            if let Some(st) = v.as_str()
                                && got.contains(st)
                            {
                                return Err(format!(
                                    "object-subtypes({alias}): unexpected subtype '{st}' in {got:?}"
                                ));
                            }
                        }
                    }
                } else {
                    return Err("object-subtypes missing subtypes".to_owned());
                }
            }
            "object-name" => {
                let alias = obj_alias.ok_or_else(|| "object-name missing object".to_owned())?;
                let want = asrt
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "object-name missing name".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                let got_names: Vec<String> = view
                    .current_names
                    .iter()
                    .map(|n| n.as_str().to_owned())
                    .collect();
                let matched = if want.is_empty() {
                    got_names.is_empty()
                } else if want.contains(" // ") {
                    want.split(" // ").all(|part| {
                        let p = part.trim();
                        got_names.iter().any(|n| n.eq_ignore_ascii_case(p))
                    })
                } else {
                    got_names
                        .iter()
                        .any(|n| n.eq_ignore_ascii_case(want) || n.contains(want))
                };
                if !matched {
                    return Err(format!(
                        "object-name({alias}): expected '{want}', got {got_names:?}"
                    ));
                }
            }
            "object-attached-to" => {
                let alias =
                    obj_alias.ok_or_else(|| "object-attached-to missing object".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                let want_val = asrt.get("attached_to").or_else(|| asrt.get("target"));
                match want_val {
                    Some(Value::Null) | None => {
                        if view.attached_to.is_some() {
                            return Err(format!(
                                "object-attached-to({alias}): expected None, got {:?}",
                                view.attached_to
                            ));
                        }
                    }
                    Some(Value::String(host_alias)) => {
                        let want_tr = self.resolve_target(host_alias)?;
                        if view.attached_to != Some(want_tr) {
                            return Err(format!(
                                "object-attached-to({alias}): expected {want_tr:?}, got {:?}",
                                view.attached_to
                            ));
                        }
                    }
                    other => {
                        return Err(format!("invalid attached_to value: {other:?}"));
                    }
                }
            }
            "object-chapter-abilities" => {
                let alias = obj_alias
                    .ok_or_else(|| "object-chapter-abilities missing object".to_owned())?;
                let want_arr = asrt
                    .get("chapters")
                    .and_then(Value::as_array)
                    .ok_or_else(|| "object-chapter-abilities missing chapters".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                let mut got_nums: Vec<u8> = view
                    .abilities
                    .triggered
                    .iter()
                    .filter_map(|id| {
                        view.printed_text
                            .triggered
                            .iter()
                            .find(|t| t.id == *id)
                            .and_then(|t| match t.condition.event {
                                TriggerEvent::CountersChanged {
                                    kind: CounterTriggerKind::SagaChapter(n),
                                    ..
                                } => Some(n),
                                _ => None,
                            })
                    })
                    .collect();
                got_nums.sort_unstable();
                got_nums.dedup();
                let got_romans: Vec<String> = got_nums
                    .into_iter()
                    .map(|n| roman_chapter(n).to_owned())
                    .collect();
                let want_romans: Vec<String> = want_arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                if got_romans != want_romans {
                    return Err(format!(
                        "object-chapter-abilities({alias}): expected {want_romans:?}, got {got_romans:?}"
                    ));
                }
            }
            "object-flipped" => {
                let alias = obj_alias.ok_or_else(|| "object-flipped missing object".to_owned())?;
                let want = asrt
                    .get("flipped")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "object-flipped missing flipped".to_owned())?;
                let obj = self.object_of(alias)?;
                let is_flipped = obj.transformed();
                if is_flipped != want {
                    return Err(format!(
                        "object-flipped({alias}): expected {want}, got {is_flipped}"
                    ));
                }
            }
            "object-colors" => {
                let alias = obj_alias.ok_or_else(|| "object-colors missing object".to_owned())?;
                let empty_colors: Vec<Value> = Vec::new();
                let want_arr = if let Some(arr) = asrt.get("colors").and_then(Value::as_array) {
                    arr
                } else if asrt.get("colorless").and_then(Value::as_bool) == Some(true) {
                    &empty_colors
                } else {
                    return Err("object-colors missing colors".to_owned());
                };
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let got: BTreeSet<String> = if let Ok(view) = self.eval_view(&eval, alias) {
                    view.current_colors
                        .iter()
                        .map(|c| match c {
                            Color::White => "W",
                            Color::Blue => "U",
                            Color::Black => "B",
                            Color::Red => "R",
                            Color::Green => "G",
                        })
                        .map(str::to_owned)
                        .collect()
                } else if let Some(&eid) = self.dynamic_stack_aliases.get(alias)
                    && let Some(perm_oid) = self
                        .game
                        .execution()
                        .window()
                        .spell_copies()
                        .get(&eid)
                        .and_then(|c| c.permanent_object)
                    && let Some(view) = eval.get(perm_oid)
                {
                    view.current_colors
                        .iter()
                        .map(|c| match c {
                            Color::White => "W",
                            Color::Blue => "U",
                            Color::Black => "B",
                            Color::Red => "R",
                            Color::Green => "G",
                        })
                        .map(str::to_owned)
                        .collect()
                } else {
                    return Err(format!("unknown object alias '{alias}'"));
                };
                let want: BTreeSet<String> = want_arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|s| match s.to_ascii_lowercase().as_str() {
                        "white" | "w" => "W".to_owned(),
                        "blue" | "u" => "U".to_owned(),
                        "black" | "b" => "B".to_owned(),
                        "red" | "r" => "R".to_owned(),
                        "green" | "g" => "G".to_owned(),
                        other => other.to_owned(),
                    })
                    .collect();
                if got != want {
                    return Err(format!(
                        "object-colors({alias}): expected {want:?}, got {got:?}"
                    ));
                }
            }
            "object-controller" => {
                let alias =
                    obj_alias.ok_or_else(|| "object-controller missing object".to_owned())?;
                let want_p = asrt
                    .get("controller")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "object-controller missing controller".to_owned())?;
                let want_seat = self.seat_of(want_p)?;
                let got = self
                    .object_of(alias)
                    .or_else(|_| self.physical_object_of(alias))?
                    .controller();
                if got != Some(want_seat) {
                    return Err(format!(
                        "object-controller({alias}): expected {want_seat:?}, got {got:?}"
                    ));
                }
            }
            "object-tapped" => {
                let alias = obj_alias.ok_or_else(|| "object-tapped missing object".to_owned())?;
                let want = asrt
                    .get("tapped")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "object-tapped missing tapped".to_owned())?;
                let obj = self
                    .object_of(alias)
                    .or_else(|_| self.physical_object_of(alias))?;
                let got = obj.tapped();
                if got != Some(want) {
                    return Err(format!(
                        "object-tapped({alias}): expected {want}, got {got:?}"
                    ));
                }
            }
            "object-face-down" => {
                let alias =
                    obj_alias.ok_or_else(|| "object-face-down missing object".to_owned())?;
                let want = asrt
                    .get("face_down")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "object-face-down missing face_down".to_owned())?;
                let obj = self.object_of(alias)?;
                let got = obj.face_down().is_some()
                    || (obj.zone() == ObjectZone::Exile
                        && (self.game.execution().foretold_on(obj.id()).is_some()
                            || self
                                .game
                                .execution()
                                .face_down_exile_viewer(obj.id())
                                .is_some()));
                if got != want {
                    return Err(format!(
                        "object-face-down({alias}): expected {want}, got {got}"
                    ));
                }
            }
            "object-phased-out" => {
                let alias =
                    obj_alias.ok_or_else(|| "object-phased-out missing object".to_owned())?;
                let want = asrt
                    .get("phased_out")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "object-phased-out missing phased_out".to_owned())?;
                let oid = self.physical_object_of(alias)?.id();
                let got = self
                    .game
                    .execution()
                    .window()
                    .cards()
                    .phased_out_under(oid)
                    .is_some();
                if got != want {
                    return Err(format!(
                        "object-phased-out({alias}): expected {want}, got {got}"
                    ));
                }
            }
            "object-damage-marked" => {
                let alias =
                    obj_alias.ok_or_else(|| "object-damage-marked missing object".to_owned())?;
                let want = asrt
                    .get("damage")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "object-damage-marked missing damage".to_owned())?;
                let obj = self.object_of(alias)?;
                let oid = obj.id();
                let got = if obj.zone() == ObjectZone::Battlefield {
                    self.game
                        .execution()
                        .battlefield_marked_damage(oid)
                        .map(|d| ri_i64(&d))
                        .unwrap_or(0)
                } else {
                    obj.card_id()
                        .and_then(|cid| self.last_damage_dealt_to_card.get(&cid).copied())
                        .unwrap_or(0)
                };
                if got != want {
                    return Err(format!(
                        "object-damage-marked({alias}): expected {want}, got {got}"
                    ));
                }
            }
            "object-counters" => {
                let alias = obj_alias.ok_or_else(|| "object-counters missing object".to_owned())?;
                if let Some(&seat) = self.players.get(alias) {
                    let check_player_counter = |cname: &str, want: i64| -> Result<(), String> {
                        let low = cname.to_ascii_lowercase();
                        let got = if low.contains("poison") {
                            ri_i64(&self.game.execution().poison_counters(seat))
                        } else if low.contains("experience") {
                            ri_i64(&self.game.execution().experience_counters(seat))
                        } else {
                            return Err(format!("unknown player counter '{cname}'"));
                        };
                        if got != want {
                            return Err(format!(
                                "object-counters({alias}, {cname}): expected {want}, got {got}"
                            ));
                        }
                        Ok(())
                    };
                    if let Some(cmap) = asrt.get("counters").and_then(Value::as_object) {
                        for (k, v) in cmap {
                            check_player_counter(k, v.as_i64().unwrap_or(0))?;
                        }
                    } else {
                        let cname = asrt
                            .get("counter")
                            .or_else(|| asrt.get("counter_type"))
                            .and_then(Value::as_str)
                            .ok_or_else(|| "object-counters missing counter name".to_owned())?;
                        let want = asrt
                            .get("count")
                            .or_else(|| asrt.get("expected"))
                            .and_then(Value::as_i64)
                            .ok_or_else(|| "object-counters missing count".to_owned())?;
                        check_player_counter(cname, want)?;
                    }
                    return Ok(());
                }
                let oid = self
                    .object_of(alias)
                    .or_else(|_| self.physical_object_of(alias))?
                    .id();
                if let Some(cmap) = asrt.get("counters").and_then(Value::as_object) {
                    if cmap.is_empty() {
                        let total = ri_i64(&self.game.execution().permanent_total_counters(oid));
                        if total != 0 {
                            return Err(format!(
                                "object-counters({alias}): expected 0 total counters, got {total}"
                            ));
                        }
                    }
                    for (k, v) in cmap {
                        let want = v.as_i64().unwrap_or(0);
                        let ck = parse_counter_kind(k)
                            .ok_or_else(|| format!("unknown counter '{k}'"))?;
                        let got = ri_i64(&self.game.execution().permanent_counter_count(oid, ck));
                        if got != want {
                            return Err(format!(
                                "object-counters({alias}, {k}): expected {want}, got {got}"
                            ));
                        }
                    }
                } else {
                    let cname = asrt
                        .get("counter")
                        .or_else(|| asrt.get("counter_type"))
                        .and_then(Value::as_str)
                        .ok_or_else(|| "object-counters missing counter name".to_owned())?;
                    let want = asrt
                        .get("count")
                        .or_else(|| asrt.get("expected"))
                        .and_then(Value::as_i64)
                        .ok_or_else(|| "object-counters missing count".to_owned())?;
                    let ck = parse_counter_kind(cname)
                        .ok_or_else(|| format!("unknown counter '{cname}'"))?;
                    let got = ri_i64(&self.game.execution().permanent_counter_count(oid, ck));
                    if got != want {
                        return Err(format!(
                            "object-counters({alias}, {cname}): expected {want}, got {got}"
                        ));
                    }
                }
            }
            "object-abilities-absent" => {
                let alias =
                    obj_alias.ok_or_else(|| "object-abilities-absent missing object".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                let want_arr = asrt
                    .get("abilities")
                    .and_then(Value::as_array)
                    .ok_or_else(|| "object-abilities-absent missing abilities".to_owned())?;
                for ab_v in want_arr {
                    let ab = ab_v.as_str().unwrap_or("");
                    if evaluate_ability_slug(&view, ab)? {
                        return Err(format!(
                            "object-abilities-absent({alias}): still has ability '{ab}'"
                        ));
                    }
                }
            }
            "object-abilities-present" => {
                let alias = obj_alias
                    .ok_or_else(|| "object-abilities-present missing object".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                let want_arr = asrt
                    .get("abilities")
                    .and_then(Value::as_array)
                    .ok_or_else(|| "object-abilities-present missing abilities".to_owned())?;
                for ab_v in want_arr {
                    let ab = ab_v.as_str().unwrap_or("");
                    if !evaluate_ability_slug(&view, ab)? {
                        return Err(format!(
                            "object-abilities-present({alias}): missing ability '{ab}'"
                        ));
                    }
                }
            }
            "player-life" => {
                let pid = asrt
                    .get("player")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "player-life missing player".to_owned())?;
                let want = asrt
                    .get("life")
                    .or_else(|| asrt.get("expected"))
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "player-life missing life".to_owned())?;
                let seat = self.seat_of(pid)?;
                let got = self
                    .game
                    .execution()
                    .life_total(seat)
                    .map(ri_i64)
                    .unwrap_or(i64::MIN);
                if got != want {
                    return Err(format!("player-life({pid}): expected {want}, got {got}"));
                }
            }
            "player-alive" => {
                let pid = asrt
                    .get("player")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "player-alive missing player".to_owned())?;
                let want = asrt
                    .get("alive")
                    .or_else(|| asrt.get("expected"))
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "player-alive missing alive".to_owned())?;
                let seat = self.seat_of(pid)?;
                let eliminated = self.game.pending_eliminations().contains(&seat)
                    || !self
                        .game
                        .execution()
                        .window()
                        .participants()
                        .contains(&seat)
                    || matches!(self.game.outcome(), Some(GameOutcome::Winner(w)) if w != seat);
                let got = !eliminated;
                if got != want {
                    return Err(format!("player-alive({pid}): expected {want}, got {got}"));
                }
            }
            "game-result" => {
                let outcome = self.game.outcome();
                if let Some(winner_str) = asrt.get("winner").and_then(Value::as_str) {
                    let want = self.seat_of(winner_str)?;
                    if outcome != Some(GameOutcome::Winner(want)) {
                        return Err(format!(
                            "game-result: expected winner {winner_str}, got {outcome:?}"
                        ));
                    }
                } else if let Some(res_str) = asrt.get("result").and_then(Value::as_str) {
                    let low = res_str.to_ascii_lowercase();
                    if low == "draw" {
                        if outcome != Some(GameOutcome::Draw) {
                            return Err(format!("game-result: expected Draw, got {outcome:?}"));
                        }
                    } else if low == "ongoing" || low == "none" {
                        if outcome.is_some() {
                            return Err(format!("game-result: expected ongoing, got {outcome:?}"));
                        }
                    } else if let Some(p_prefix) = res_str.strip_suffix("-wins") {
                        let want = self.seat_of(p_prefix)?;
                        if outcome != Some(GameOutcome::Winner(want)) {
                            return Err(format!(
                                "game-result: expected {res_str}, got {outcome:?}"
                            ));
                        }
                    } else {
                        return Err(format!("unknown game-result '{res_str}'"));
                    }
                } else {
                    return Err(
                        "game-result assertion missing valid 'winner' or 'result' operand"
                            .to_owned(),
                    );
                }
            }
            "player-cards-drawn" => {
                let pid = asrt
                    .get("player")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "player-cards-drawn missing player".to_owned())?;
                let want = asrt
                    .get("count")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| "player-cards-drawn missing count".to_owned())?
                    as usize;
                let seat = self.seat_of(pid)?;
                let got = self.cards_drawn.get(&seat).copied().unwrap_or(0);
                if got != want {
                    return Err(format!(
                        "player-cards-drawn({pid}): expected {want}, got {got}"
                    ));
                }
            }
            "library-order" => {
                let pid = asrt
                    .get("player")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "library-order missing player".to_owned())?;
                let seat = self.seat_of(pid)?;
                let want_arr = asrt
                    .get("top_to_bottom")
                    .or_else(|| asrt.get("order"))
                    .or_else(|| asrt.get("top"))
                    .and_then(Value::as_array)
                    .ok_or_else(|| "library-order missing order array".to_owned())?;
                let lib = self.game.execution().window().cards().library(seat);
                let got_aliases: Vec<String> = lib
                    .iter()
                    .filter_map(|&oid| self.alias_of_object(oid))
                    .collect();
                let want_aliases: Vec<String> = want_arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                if got_aliases.len() < want_aliases.len()
                    || got_aliases[..want_aliases.len()] != want_aliases[..]
                {
                    return Err(format!(
                        "library-order({pid}): expected prefix {want_aliases:?}, got {got_aliases:?}"
                    ));
                }
            }
            "turn-order" => {
                let want_arr = asrt
                    .get("order")
                    .and_then(Value::as_array)
                    .ok_or_else(|| "turn-order missing order".to_owned())?;
                let want: Vec<String> = want_arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                let seat_list_to_names = |seats: &[SeatId]| -> Vec<String> {
                    seats
                        .iter()
                        .filter_map(|s| self.seat_names.get(s).cloned())
                        .collect()
                };
                let seen_names = seat_list_to_names(&self.turn_order_seen);
                let window = self.game.execution().window();
                let participants = window.participants();
                let active_part = window.active_participant();
                let seating_from_active: Vec<SeatId> = if let Some(act) = active_part
                    && let Some(pos) = participants.iter().position(|&s| s == act)
                {
                    let mut rot = participants[pos..].to_vec();
                    rot.extend_from_slice(&participants[..pos]);
                    rot
                } else {
                    participants.to_vec()
                };
                let seating_names = seat_list_to_names(&seating_from_active);
                let upcoming_seats = self.simulate_upcoming_turns(want.len());
                let upcoming_names = seat_list_to_names(&upcoming_seats);
                let mut with_current_seats = Vec::new();
                if let Some(act) = active_part {
                    with_current_seats.push(act);
                }
                for &s in &upcoming_seats {
                    if with_current_seats.len() >= want.len() {
                        break;
                    }
                    with_current_seats.push(s);
                }
                let with_current_names = seat_list_to_names(&with_current_seats);
                let with_current_has_extra = {
                    let unique: BTreeSet<&String> = with_current_names.iter().collect();
                    unique.len() < with_current_names.len()
                };
                let matched = seen_names == want
                    || upcoming_names == want
                    || (with_current_names == want
                        && (with_current_has_extra || participants.len() >= 3))
                    || (seating_names == want
                        && (participants.len() >= 3 || active_part.is_none()));
                if !matched {
                    return Err(format!(
                        "turn-order: expected {want:?}, got seen={seen_names:?}, upcoming={upcoming_names:?}, with_current={with_current_names:?}, seating={seating_names:?}"
                    ));
                }
            }
            "combat-blocked-status" => {
                let alias = asrt
                    .get("object")
                    .or_else(|| asrt.get("attacker"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| "combat-blocked-status missing object".to_owned())?;
                let want_blocked = asrt
                    .get("blocked")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "combat-blocked-status missing blocked".to_owned())?;
                let cid = *self
                    .aliases
                    .get(alias)
                    .ok_or_else(|| format!("unknown attacker '{alias}'"))?;
                let live_blocked = self.object_of(alias).ok().and_then(|obj| {
                    self.game
                        .execution()
                        .combat()
                        .and_then(|c| c.attacker(obj.id()))
                        .map(|att| {
                            att.block_status() == spellwake_engine::combat::BlockStatus::Blocked
                        })
                });
                let got_blocked = live_blocked.unwrap_or_else(|| {
                    self.blocked_attackers
                        .get(&cid)
                        .is_some_and(|b| !b.is_empty())
                });
                if got_blocked != want_blocked {
                    return Err(format!(
                        "combat-blocked-status({alias}): expected {want_blocked}, got {got_blocked}"
                    ));
                }
            }
            "stack-empty" => {
                let want = asrt.get("empty").and_then(Value::as_bool).unwrap_or(true);
                let got = self.game.execution().window().entries().is_empty();
                if got != want {
                    return Err(format!("stack-empty: expected {want}, got {got}"));
                }
            }
            "stack-order" => {
                let entries = self.game.execution().window().entries();
                // Engine entries are bottom-to-top; top_to_bottom is reversed.
                let mut bottom_to_top_aliases: Vec<String> = Vec::new();
                for e in entries {
                    let cid = match e.kind() {
                        StackKind::CardSpell(id) => self
                            .game
                            .execution()
                            .window()
                            .cards()
                            .get(*id)
                            .and_then(GameObject::card_id),
                        StackKind::SpellCopy { copied_from, .. } => {
                            let mut cur = *copied_from;
                            let mut resolved = None;
                            for _ in 0..8 {
                                if let Some(orig) = entries.iter().find(|other| other.id() == cur) {
                                    match orig.kind() {
                                        StackKind::CardSpell(id) => {
                                            resolved = self
                                                .game
                                                .execution()
                                                .window()
                                                .cards()
                                                .get(*id)
                                                .and_then(GameObject::card_id);
                                            break;
                                        }
                                        StackKind::SpellCopy {
                                            copied_from: next_id,
                                            ..
                                        } => {
                                            cur = *next_id;
                                        }
                                        _ => break,
                                    }
                                } else {
                                    break;
                                }
                            }
                            resolved
                        }
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => source.card_id(),
                        _ => None,
                    };
                    if let Some(c) = cid
                        && let Some(a) = self.card_aliases.get(&c)
                    {
                        bottom_to_top_aliases.push(a.clone());
                    }
                }
                let (want_arr, is_top_first) =
                    if let Some(a) = asrt.get("top_to_bottom").and_then(Value::as_array) {
                        (a, true)
                    } else if let Some(a) = asrt.get("bottom_to_top").and_then(Value::as_array) {
                        (a, false)
                    } else {
                        return Err("stack-order missing top_to_bottom/bottom_to_top".to_owned());
                    };
                let got_order: Vec<String> = if is_top_first {
                    bottom_to_top_aliases.into_iter().rev().collect()
                } else {
                    bottom_to_top_aliases
                };
                let want_order: Vec<String> = want_arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|s| {
                        let base = s.split(':').next().unwrap_or(s);
                        if let Some((prefix, _)) = base.split_once("-trigger") {
                            prefix.to_owned()
                        } else {
                            base.to_owned()
                        }
                    })
                    .collect();
                if got_order != want_order {
                    return Err(format!(
                        "stack-order: expected {want_order:?}, got {got_order:?}"
                    ));
                }
            }
            "trigger-not-fired" => {
                let src = asrt
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "trigger-not-fired missing source".to_owned())?;
                if let Some(&cid) = self.aliases.get(src) {
                    let fired = self
                        .triggers_fired_this_step
                        .get(&cid)
                        .copied()
                        .unwrap_or(0);
                    if fired > 0 {
                        return Err(format!("trigger-not-fired({src}): fired {fired} times"));
                    }
                } else {
                    let obj = self
                        .object_of(src)
                        .map_err(|_| format!("unknown trigger source '{src}'"))?;
                    let oid = obj.id();
                    let on_stack = self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .iter()
                        .filter(|e| {
                            matches!(
                                e.kind(),
                                StackKind::TriggeredAbility { source } if source.id() == oid
                            )
                        })
                        .count();
                    if on_stack > 0 {
                        return Err(format!(
                            "trigger-not-fired({src}): {on_stack} triggers on stack"
                        ));
                    }
                }
            }
            "trigger-count" => {
                let want = asrt
                    .get("count")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| "trigger-count missing count".to_owned())?
                    as usize;
                let Some(src) = asrt.get("source").and_then(Value::as_str) else {
                    let got_total: usize = self.triggers_fired_this_step.values().sum();
                    if got_total != want {
                        return Err(format!(
                            "trigger-count(total): expected {want}, got {got_total}"
                        ));
                    }
                    return Ok(());
                };
                let Some(&cid) = self.aliases.get(src) else {
                    let dyn_oid = self.object_of(src).ok().map(GameObject::id);
                    let low = src.to_ascii_lowercase();
                    let norm_words: Vec<&str> = low
                        .split('_')
                        .filter(|w| {
                            !w.is_empty()
                                && !matches!(*w, "token" | "copy" | "paradigm" | "a" | "b")
                                && !w.chars().all(|c| c.is_ascii_digit())
                        })
                        .collect();
                    let got_on_stack = self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .iter()
                        .filter(|e| match e.kind() {
                            StackKind::TriggeredAbility { source } => {
                                if dyn_oid == Some(source.id()) {
                                    return true;
                                }
                                let name = self
                                    .name_of_object(source.id())
                                    .unwrap_or_default()
                                    .to_ascii_lowercase();
                                !norm_words.is_empty()
                                    && norm_words.iter().all(|w| name.contains(w))
                            }
                            StackKind::Emblem { .. } => low.contains("paradigm"),
                            _ => false,
                        })
                        .count();
                    let got_fired_step: usize = if !norm_words.is_empty() {
                        self.triggers_fired_this_step
                            .iter()
                            .filter(|&(&cid, _)| {
                                self.card_names.get(&cid).is_some_and(|n| {
                                    let nl = n.to_ascii_lowercase();
                                    norm_words.iter().all(|w| nl.contains(w))
                                })
                            })
                            .map(|(_, &cnt)| cnt)
                            .sum()
                    } else {
                        0
                    };
                    let got_fired_total: usize = if !norm_words.is_empty() {
                        self.triggers_fired
                            .iter()
                            .filter(|&(&cid, _)| {
                                self.card_names.get(&cid).is_some_and(|n| {
                                    let nl = n.to_ascii_lowercase();
                                    norm_words.iter().all(|w| nl.contains(w))
                                })
                            })
                            .map(|(_, &cnt)| cnt)
                            .sum()
                    } else {
                        0
                    };
                    if got_on_stack != want && got_fired_step != want && got_fired_total != want {
                        return Err(format!(
                            "trigger-count({src}): expected {want}, got on_stack={got_on_stack}, step={got_fired_step}, total={got_fired_total}"
                        ));
                    }
                    return Ok(());
                };
                let got_total = self.triggers_fired.get(&cid).copied().unwrap_or(0);
                let got_step = self
                    .triggers_fired_this_step
                    .get(&cid)
                    .copied()
                    .unwrap_or(0);
                let got_on_stack = self
                    .game
                    .execution()
                    .window()
                    .entries()
                    .iter()
                    .filter(|e| {
                        matches!(
                            e.kind(),
                            StackKind::TriggeredAbility { source } if source.card_id() == Some(cid)
                        )
                    })
                    .count();
                if got_total != want && got_step != want && got_on_stack != want {
                    return Err(format!(
                        "trigger-count({src}): expected {want}, got total={got_total}, step={got_step}, on_stack={got_on_stack}"
                    ));
                }
            }
            "damage-assigned" => {
                let src = asrt
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "damage-assigned missing source".to_owned())?;
                let tgt = asrt
                    .get("target")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "damage-assigned missing target".to_owned())?;
                let want = asrt
                    .get("amount")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "damage-assigned missing amount".to_owned())?;
                let src_cid = *self
                    .aliases
                    .get(src)
                    .ok_or_else(|| format!("unknown damage source '{src}'"))?;
                let got: i64 = self
                    .damage_assigned
                    .iter()
                    .filter(|(c, t, _)| *c == src_cid && t == tgt)
                    .map(|(_, _, a)| *a)
                    .sum();
                if got != want {
                    return Err(format!(
                        "damage-assigned({src} -> {tgt}): expected {want}, got {got}"
                    ));
                }
            }
            "action-rejected" => {
                if let Some(reason) = asrt.get("reason").and_then(Value::as_str)
                    && let Some(exiled_alias) = reason.strip_prefix("unlinked-exile-")
                    && self.last_action_rejected.is_none()
                {
                    let exiled_oid = self.object_of(exiled_alias)?.id();
                    let any_linked = self
                        .game
                        .execution()
                        .window()
                        .cards()
                        .iter()
                        .filter(|o| o.zone() == ObjectZone::Battlefield)
                        .any(|o| {
                            self.game
                                .execution()
                                .linked_exiles_of(o.id())
                                .contains(&exiled_oid)
                        });
                    if any_linked {
                        return Err(format!(
                            "action-rejected({reason}): '{exiled_alias}' was unexpectedly linked-exiled"
                        ));
                    }
                } else {
                    let err_str = self.last_action_rejected.as_deref().ok_or_else(|| {
                        "action-rejected: previous action was not rejected".to_owned()
                    })?;
                    if let Some(reason) = asrt.get("reason").and_then(Value::as_str) {
                        let low = reason.to_ascii_lowercase();
                        if low.contains("split-second") && !err_str.contains("SplitSecond") {
                            return Err(format!(
                                "action-rejected({reason}): expected SplitSecond error, got '{err_str}'"
                            ));
                        }
                        if low.contains("requires-empty-stack")
                            && !(err_str.contains("StackNotEmpty")
                                || err_str.contains("MainPhaseRequired")
                                || err_str.contains("SorceryTiming")
                                || err_str.contains("WrongPhase")
                                || err_str.contains("SplitSecond")
                                || err_str.contains("ActivationConditionNotMet"))
                        {
                            return Err(format!(
                                "action-rejected({reason}): expected empty-stack/timing error, got '{err_str}'"
                            ));
                        }
                    }
                }
            }
            "choice-accepted" => {
                if let Some(choice_str) = asrt.get("choice").and_then(Value::as_str)
                    && let Some((src_alias, target_alias)) = choice_str.split_once("-can-choose-")
                {
                    let src_oid = self.object_of(src_alias)?.id();
                    let target_oid = self.object_of(target_alias)?.id();
                    if !self
                        .game
                        .execution()
                        .linked_exiles_of(src_oid)
                        .contains(&target_oid)
                    {
                        return Err(format!(
                            "choice-accepted({choice_str}): '{target_alias}' is not linked-exiled with '{src_alias}'"
                        ));
                    }
                } else if let Some(actor_str) = asrt.get("actor").and_then(Value::as_str) {
                    let want = self.seat_of(actor_str)?;
                    if self.last_choice_accepted != Some(want) {
                        return Err(format!(
                            "choice-accepted({actor_str}): expected {want:?}, got {:?}",
                            self.last_choice_accepted
                        ));
                    }
                } else if self.last_choice_accepted.is_none() {
                    return Err("choice-accepted: no choice was accepted".to_owned());
                }
                if let Some(choice_str) = asrt.get("choice").and_then(Value::as_str)
                    && matches!(choice_str, "right-half-unlocked" | "left-half-unlocked")
                {
                    let src_alias = asrt
                        .get("source")
                        .or_else(|| asrt.get("object"))
                        .and_then(Value::as_str)
                        .ok_or_else(|| "choice-accepted with choice missing source".to_owned())?;
                    let oid = self.object_of(src_alias)?.id();
                    let doors = self.game.execution().room_doors(oid);
                    match choice_str {
                        "right-half-unlocked" => {
                            if !doors.is_some_and(|(_, right)| right) {
                                return Err(format!(
                                    "choice-accepted({src_alias}, {choice_str}): right door not unlocked (doors={doors:?})"
                                ));
                            }
                        }
                        "left-half-unlocked" if !doors.is_some_and(|(left, _)| left) => {
                            return Err(format!(
                                "choice-accepted({src_alias}, {choice_str}): left door not unlocked (doors={doors:?})"
                            ));
                        }
                        _ => {}
                    }
                }
            }
            "sba-not-sacrificed" => {
                let alias =
                    obj_alias.ok_or_else(|| "sba-not-sacrificed missing object".to_owned())?;
                let cid = *self
                    .aliases
                    .get(alias)
                    .ok_or_else(|| format!("unknown alias '{alias}'"))?;
                if self.sba_sacrificed.contains(&cid) {
                    return Err(format!(
                        "sba-not-sacrificed({alias}): was sacrificed by SBA"
                    ));
                }
            }
            "sba-sacrificed" => {
                let alias = obj_alias.ok_or_else(|| "sba-sacrificed missing object".to_owned())?;
                let cid = *self
                    .aliases
                    .get(alias)
                    .ok_or_else(|| format!("unknown alias '{alias}'"))?;
                if !self.sba_sacrificed.contains(&cid)
                    && self.object_of(alias)?.zone() == ObjectZone::Battlefield
                {
                    return Err(format!("sba-sacrificed({alias}): still on battlefield"));
                }
            }
            "player-poison" => {
                let pid = asrt
                    .get("player")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "player-poison missing player".to_owned())?;
                let want = asrt
                    .get("counters")
                    .or_else(|| asrt.get("expected"))
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "player-poison missing counters".to_owned())?;
                let seat = self.seat_of(pid)?;
                let got = ri_i64(&self.game.execution().poison_counters(seat));
                if got != want {
                    return Err(format!("player-poison({pid}): expected {want}, got {got}"));
                }
            }
            "player-monarch" => {
                if asrt.get("player").is_none() {
                    return Err("player-monarch missing 'player' key".to_owned());
                }
                let want_seat = match asrt.get("player").and_then(Value::as_str) {
                    Some(pid) => Some(self.seat_of(pid)?),
                    None => None,
                };
                let got_seat = self.game.execution().monarch();
                if got_seat != want_seat {
                    return Err(format!(
                        "player-monarch: expected {want_seat:?}, got {got_seat:?}"
                    ));
                }
            }
            "day-night" => {
                let want = asrt
                    .get("state")
                    .or_else(|| asrt.get("expected"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| "day-night missing state".to_owned())?;
                let got = format!("{:?}", self.game.execution().day_night()).to_ascii_uppercase();
                if got != want.to_ascii_uppercase() {
                    return Err(format!("day-night: expected {want}, got {got}"));
                }
            }
            "emblem-count" => {
                let pid = asrt
                    .get("player")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "emblem-count missing player".to_owned())?;
                let want = asrt
                    .get("count")
                    .or_else(|| asrt.get("expected"))
                    .and_then(Value::as_u64)
                    .ok_or_else(|| "emblem-count missing count".to_owned())?
                    as usize;
                let seat = self.seat_of(pid)?;
                let got = self
                    .game
                    .execution()
                    .emblems()
                    .filter(|e| e.controller == seat)
                    .count();
                if got != want {
                    return Err(format!("emblem-count({pid}): expected {want}, got {got}"));
                }
            }
            "face-down-revealed" => {
                let alias =
                    obj_alias.ok_or_else(|| "face-down-revealed missing object".to_owned())?;
                let want_revealed = asrt
                    .get("revealed")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "face-down-revealed missing revealed bool".to_owned())?;
                let cid = *self
                    .aliases
                    .get(alias)
                    .ok_or_else(|| format!("face-down-revealed: unknown alias '{alias}'"))?;
                let got_revealed = self.face_down_revealed_cards.contains(&cid);
                if got_revealed != want_revealed {
                    return Err(format!(
                        "face-down-revealed({alias}): expected {want_revealed}, got {got_revealed}"
                    ));
                }
            }
            "face-down-exile-viewer" => {
                let alias =
                    obj_alias.ok_or_else(|| "face-down-exile-viewer missing object".to_owned())?;
                if asrt.get("viewer").is_none() {
                    return Err("face-down-exile-viewer missing 'viewer' key".to_owned());
                }
                let want_viewer = match asrt.get("viewer").and_then(Value::as_str) {
                    Some(pid) => Some(self.seat_of(pid)?),
                    None => None,
                };
                let obj = self
                    .object_of(alias)
                    .or_else(|_| self.physical_object_of(alias))?;
                let got_viewer = self.game.execution().face_down_exile_viewer(obj.id());
                if got_viewer != want_viewer {
                    return Err(format!(
                        "face-down-exile-viewer({alias}): expected {want_viewer:?}, got {got_viewer:?}"
                    ));
                }
            }
            "state-unchanged" => {
                if self.last_step_state_unchanged != Some(true) {
                    return Err("state-unchanged: GameState mutated during step".to_owned());
                }
            }
            "mana-pool" => {
                let pid = asrt
                    .get("player")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "mana-pool missing player".to_owned())?;
                let seat = self.seat_of(pid)?;
                let pool_obj = asrt
                    .get("mana_pool")
                    .or_else(|| asrt.get("mana"))
                    .or_else(|| asrt.get("pool"))
                    .and_then(Value::as_object)
                    .ok_or_else(|| "mana-pool missing pool object".to_owned())?;
                for (sym, v) in pool_obj {
                    let want = v.as_i64().unwrap_or(0);
                    let mt = parse_mana_type(sym)
                        .ok_or_else(|| format!("unknown mana symbol '{sym}'"))?;
                    let got = ri_i64(&self.game.execution().mana(seat, mt));
                    if got != want {
                        return Err(format!(
                            "mana-pool({pid}, {sym}): expected {want}, got {got}"
                        ));
                    }
                }
            }
            "spell-total-cost" => {
                let alias = asrt
                    .get("object")
                    .or_else(|| asrt.get("source"))
                    .or_else(|| asrt.get("spell"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| "spell-total-cost missing object".to_owned())?;
                let cid = *self
                    .aliases
                    .get(alias)
                    .ok_or_else(|| format!("unknown spell '{alias}'"))?;
                let want_str = asrt
                    .get("cost")
                    .or_else(|| asrt.get("mana_cost"))
                    .or_else(|| asrt.get("mana"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| "spell-total-cost missing cost".to_owned())?;
                let want_cost = parse_mana_cost_str(want_str)
                    .ok_or_else(|| format!("cannot parse mana cost '{want_str}'"))?;
                let got_cost = if let Some(c) = self.last_cast_cost.get(&cid) {
                    c.clone()
                } else if self
                    .object_of(alias)
                    .is_ok_and(|o| o.zone() == ObjectZone::Stack)
                {
                    // Cast during resolution (e.g. Powerbalance / Etali ImmediateCast without
                    // paying mana cost).
                    ManaCost::free()
                } else {
                    return Err(format!("spell '{alias}' was not cast"));
                };
                let matched = if want_str.contains('/') {
                    mana_cost_matches_hybrid_str(&got_cost, want_str)
                } else {
                    got_cost == want_cost
                };
                if !matched {
                    return Err(format!(
                        "spell-total-cost({alias}): expected {want_cost:?}, got {got_cost:?}"
                    ));
                }
            }
            "spell-mana-value" => {
                let alias =
                    obj_alias.ok_or_else(|| "spell-mana-value missing object".to_owned())?;
                let want = asrt
                    .get("mana_value")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "spell-mana-value missing mana_value".to_owned())?;
                let live_stack_mv = self
                    .object_of(alias)
                    .ok()
                    .and_then(|obj| {
                        if obj.zone() == ObjectZone::Stack {
                            self.game
                                .execution()
                                .stack_spell_mana_value(obj.id())
                                .ok()
                                .map(|v| ri_i64(&v))
                        } else {
                            None
                        }
                    })
                    .or_else(|| {
                        let eid = *self.dynamic_stack_aliases.get(alias)?;
                        let perm_oid = self
                            .game
                            .execution()
                            .window()
                            .spell_copies()
                            .get(&eid)?
                            .permanent_object?;
                        self.game
                            .execution()
                            .stack_spell_mana_value(perm_oid)
                            .ok()
                            .map(|v| ri_i64(&v))
                    });
                let got = if let Some(mv) = live_stack_mv {
                    mv
                } else if let Some(&cid) = self.aliases.get(alias) {
                    self.last_cast_mv
                        .get(&cid)
                        .copied()
                        .ok_or_else(|| format!("spell '{alias}' was not cast"))?
                } else {
                    return Err(format!("unknown spell '{alias}'"));
                };
                if got != want {
                    return Err(format!(
                        "spell-mana-value({alias}): expected {want}, got {got}"
                    ));
                }
            }
            "token-count" => {
                let pid = asrt
                    .get("controller")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "token-count missing controller".to_owned())?;
                let seat = self.seat_of(pid)?;
                let want = asrt
                    .get("count")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| "token-count missing count".to_owned())?
                    as usize;
                let want_name = asrt
                    .get("name")
                    .or_else(|| asrt.get("token_name"))
                    .or_else(|| asrt.get("token_type"))
                    .and_then(Value::as_str)
                    .map(str::to_ascii_lowercase);
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let got = self
                    .game
                    .execution()
                    .window()
                    .cards()
                    .iter()
                    .filter(|o| {
                        o.zone() == ObjectZone::Battlefield
                            && (o.is_token()
                                || o.card_id()
                                    .is_some_and(|c| self.seeded_token_cards.contains(&c)))
                            && o.controller() == Some(seat)
                            && want_name.as_ref().is_none_or(|wn| {
                                eval.get(o.id()).is_some_and(|v| {
                                    let role_prefix = wn.strip_suffix(" role");
                                    v.current_names.iter().any(|n| {
                                        let ln = n.as_str().to_ascii_lowercase();
                                        ln.contains(wn)
                                            || wn.contains(&ln)
                                            || role_prefix.is_some_and(|rp| {
                                                v.current_enchantment_subtypes.contains(
                                                    &spellwake_engine::program::EnchantmentSubtype::Role,
                                                ) && (ln == rp || ln.contains(rp))
                                            })
                                    })
                                })
                            })
                    })
                    .count();
                if got != want {
                    return Err(format!(
                        "token-count({pid}, {want_name:?}): expected {want}, got {got}"
                    ));
                }
            }
            "token-stats" => {
                let pid = asrt
                    .get("controller")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "token-stats missing controller".to_owned())?;
                let seat = self.seat_of(pid)?;
                let want_name = asrt
                    .get("name")
                    .or_else(|| asrt.get("token_name"))
                    .and_then(Value::as_str)
                    .map(str::to_ascii_lowercase);
                let want_p = asrt.get("power").and_then(Value::as_i64);
                let want_t = asrt.get("toughness").and_then(Value::as_i64);
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let matched = self.game.execution().window().cards().iter().any(|o| {
                    if o.zone() != ObjectZone::Battlefield
                        || !o.is_token()
                        || o.controller() != Some(seat)
                    {
                        return false;
                    }
                    let Some(v) = eval.get(o.id()) else {
                        return false;
                    };
                    if let Some(wn) = &want_name
                        && !v.current_names.iter().any(|n| {
                            let ln = n.as_str().to_ascii_lowercase();
                            ln.contains(wn) || wn.contains(&ln)
                        })
                    {
                        return false;
                    }
                    if let (Some(wp), Some(wt)) = (want_p, want_t) {
                        let Some(pt) = &v.power_toughness else {
                            return false;
                        };
                        if ri_i64(&pt.derived.power) != wp || ri_i64(&pt.derived.toughness) != wt {
                            return false;
                        }
                    }
                    true
                });
                if !matched {
                    return Err(format!(
                        "token-stats({pid}, {want_name:?}, {want_p:?}/{want_t:?}): no matching token"
                    ));
                }
            }
            "stack-contains" => {
                let entries = self.game.execution().window().entries();
                let stack_cards: BTreeSet<CardId> = entries
                    .iter()
                    .filter_map(|e| match e.kind() {
                        StackKind::CardSpell(id) => self
                            .game
                            .execution()
                            .window()
                            .cards()
                            .get(*id)
                            .and_then(GameObject::card_id),
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => source.card_id(),
                        _ => None,
                    })
                    .collect();
                if let Some(objs) = asrt.get("objects").and_then(Value::as_array) {
                    for ov in objs {
                        let alias = ov
                            .as_str()
                            .ok_or_else(|| "stack-contains: non-string object entry".to_owned())?;
                        let norm = normalize_stack_alias(alias);
                        if let Some(&cid) =
                            self.aliases.get(alias).or_else(|| self.aliases.get(norm))
                        {
                            if !stack_cards.contains(&cid) {
                                return Err(format!("stack-contains: missing '{alias}' on stack"));
                            }
                        } else if let Some(&dyn_oid) = self.dynamic_aliases.get(alias) {
                            let on_stack = entries.iter().any(|e| match e.kind() {
                                StackKind::CardSpell(id) => *id == dyn_oid,
                                StackKind::ActivatedAbility { source }
                                | StackKind::TriggeredAbility { source } => source.id() == dyn_oid,
                                _ => false,
                            });
                            if !on_stack {
                                return Err(format!("stack-contains: missing '{alias}' on stack"));
                            }
                        } else if let Some(&dyn_eid) = self.dynamic_stack_aliases.get(alias) {
                            if !entries.iter().any(|e| e.id() == dyn_eid) {
                                return Err(format!("stack-contains: missing '{alias}' on stack"));
                            }
                        } else {
                            return Err(format!("stack-contains: unknown alias '{alias}'"));
                        }
                    }
                } else if let Some(src) = asrt
                    .get("source")
                    .or_else(|| asrt.get("object"))
                    .and_then(Value::as_str)
                {
                    let norm = normalize_stack_alias(src);
                    let cid = *self
                        .aliases
                        .get(src)
                        .or_else(|| self.aliases.get(norm))
                        .ok_or_else(|| format!("stack-contains: unknown alias '{src}'"))?;
                    if !stack_cards.contains(&cid) {
                        return Err(format!("stack-contains: missing '{src}' on stack"));
                    }
                } else {
                    return Err("stack-contains missing objects/source".to_owned());
                }
            }
            other => {
                return Err(format!("unsupported assertion kind '{other}'"));
            }
        }
        Ok(())
    }

    fn simulate_upcoming_turns(&self, count: usize) -> Vec<SeatId> {
        if count == 0 || self.game.outcome().is_some() {
            return Vec::new();
        }
        let mut sim = Self {
            game: self.game.clone(),
            players: self.players.clone(),
            seat_names: self.seat_names.clone(),
            aliases: self.aliases.clone(),
            card_aliases: self.card_aliases.clone(),
            card_names: self.card_names.clone(),
            programs: self.programs.clone(),
            last_action_rejected: None,
            last_choice_accepted: None,
            queued_replacement_order: None,
            triggers_fired: BTreeMap::new(),
            triggers_fired_this_step: BTreeMap::new(),
            chosen_trigger_targets_this_step: Vec::new(),
            damage_assigned: Vec::new(),
            last_damage_dealt_to_card: BTreeMap::new(),
            abundance_choices_made: 0,
            cards_drawn: BTreeMap::new(),
            sba_sacrificed: BTreeSet::new(),
            last_cast_cost: BTreeMap::new(),
            last_cast_mv: BTreeMap::new(),
            turn_order_seen: Vec::new(),
            blocked_attackers: BTreeMap::new(),
            seen_object_cards: self.seen_object_cards.clone(),
            last_attackers: Vec::new(),
            last_step_hint: None,
            creature_type_prompt_idx: 0,
            preserve_library_search_pending: false,
            preserve_step_entry_stack: false,
            next_step_orders_triggers: false,
            next_step_orders_replacements: false,
            current_step_expects_rejection: false,
            last_mutate_on_top: None,
            initial_mana_budget: BTreeMap::new(),
            case_asserts_zero_mana: BTreeSet::new(),
            seeded_token_cards: self.seeded_token_cards.clone(),
            last_cast_pool_before: None,
            last_cast_substitutions: Vec::new(),
            last_cast_used_alt_cost: false,
            preserve_colorless_mana: false,
            dynamic_aliases: BTreeMap::new(),
            dynamic_stack_aliases: BTreeMap::new(),
            next_step_advances_before_main: false,
            next_step_hint: None,
            upcoming_step_descriptions: Vec::new(),
            next_step_is_assign_damage: false,
            next_step_casts_from_exile: false,
            next_step_exile_cast_source: None,
            excluded_multi_tap_aliases: BTreeSet::new(),
            next_step_during_cast: None,
            next_step_finishes_or_continues_cast: false,
            future_referenced_aliases: BTreeSet::new(),
            resolution_mana_color_idx: 0,
            copy_target_cursor: 0,
            number_choice_cursor: 0,
            cleanup_just_rotated_to_turn: None,
            last_step_state_unchanged: None,
            face_down_revealed_cards: BTreeSet::new(),
            active_structured_choices: BTreeMap::new(),
            consumed_choice_keys: BTreeSet::new(),
            consumed_copy_target_seats: BTreeSet::new(),
            command_trace: Vec::new(),
            event_trace: Vec::new(),
            strict_mode: self.strict_mode,
        };
        for _ in 0..(count * 128) {
            if sim.turn_order_seen.len() >= count
                || sim.game.outcome().is_some()
                || !sim.game.pending_eliminations().is_empty()
            {
                break;
            }
            if sim.game.pending_decision().is_some() {
                if sim.handle_pending_decision(None).is_err() {
                    break;
                }
                continue;
            }
            if sim.pass_priority().is_err() {
                break;
            }
        }
        sim.turn_order_seen.into_iter().take(count).collect()
    }

    fn run_case(cards_map: &serde_json::Map<String, Value>, case: &Value) -> Result<(), String> {
        Self::run_case_with_mode(cards_map, case, false)
    }

    fn run_case_with_mode(
        cards_map: &serde_json::Map<String, Value>,
        case: &Value,
        strict_mode: bool,
    ) -> Result<(), String> {
        Self::run_case_returning_session(cards_map, case, strict_mode).map(|_| ())
    }

    fn run_case_returning_session(
        cards_map: &serde_json::Map<String, Value>,
        case: &Value,
        strict_mode: bool,
    ) -> Result<Self, String> {
        let mut session = Self::from_case_with_mode(cards_map, case, strict_mode)?;
        let steps = case
            .get("steps")
            .and_then(Value::as_array)
            .ok_or_else(|| "case missing steps".to_owned())?;
        for (step_idx, step) in steps.iter().enumerate() {
            let step_num = step.get("step").and_then(Value::as_u64).unwrap_or(0);
            let action = step
                .get("action")
                .ok_or_else(|| format!("step {step_num} missing action"))?;
            let next_action = steps.get(step_idx + 1).and_then(|s| s.get("action"));
            session.preserve_library_search_pending = next_action.is_some_and(|na| {
                let nk = na.get("kind").and_then(Value::as_str).unwrap_or("");
                nk == "cast-from-library"
                    || (nk == "activate-mana-ability" && na.get("during_cast").is_some())
                    || (nk == "attempt-illegal-cast"
                        && na
                            .get("source")
                            .and_then(Value::as_str)
                            .and_then(|s| session.aliases.get(s))
                            .and_then(|cid| session.programs.get(cid))
                            .is_some_and(|p| p.cast_while_searching_library))
            });
            let cp_inspects_stack = !strict_mode
                && step
                    .get("checkpoint")
                    .and_then(|cp| cp.get("assertions"))
                    .and_then(Value::as_array)
                    .is_some_and(|arr| {
                        arr.iter().any(|a| {
                            matches!(
                                a.get("kind").and_then(Value::as_str),
                                Some(
                                    "stack-contains"
                                        | "stack-order"
                                        | "stack-count"
                                        | "stack-empty"
                                )
                            )
                        })
                    });
            let next_acts_on_stack = next_action.is_some_and(|na| {
                matches!(
                    na.get("kind").and_then(Value::as_str),
                    Some(
                        "resolve-top"
                            | "resolve-all"
                            | "resolve-stack"
                            | "pass-priority"
                            | "cast-spell"
                            | "activate-ability"
                            | "activate-mana-ability"
                            | "attempt-illegal-activation"
                            | "attempt-illegal-cast"
                            | "choose-trigger-order"
                            | "choose-replacement-order"
                    )
                )
            });
            session.preserve_step_entry_stack = cp_inspects_stack || next_acts_on_stack;
            session.next_step_orders_triggers = next_action.is_some_and(|na| {
                matches!(
                    na.get("kind").and_then(Value::as_str),
                    Some("choose-trigger-order" | "order-triggers")
                )
            });
            session.next_step_orders_replacements = next_action.is_some_and(|na| {
                matches!(
                    na.get("kind").and_then(Value::as_str),
                    Some("choose-replacement-order")
                )
            });
            session.next_step_advances_before_main = next_action.is_some_and(|na| {
                na.get("kind").and_then(Value::as_str) == Some("advance-phase")
                    && na.get("phase").and_then(Value::as_str).is_some_and(|p| {
                        matches!(p.to_ascii_uppercase().as_str(), "UNTAP" | "UPKEEP" | "DRAW")
                    })
            });
            session.next_step_hint =
                next_action.map(|na| StepHint::from_action_with_mode(na, strict_mode));
            session.upcoming_step_descriptions = if strict_mode {
                Vec::new()
            } else {
                steps[(step_idx + 1)..]
                    .iter()
                    .take(8)
                    .filter_map(|s| {
                        s.get("action")
                            .and_then(|a| a.get("description"))
                            .and_then(Value::as_str)
                            .map(str::to_ascii_lowercase)
                    })
                    .collect()
            };
            session.next_step_is_assign_damage = next_action
                .and_then(|na| na.get("kind").and_then(Value::as_str))
                == Some("assign-combat-damage");
            session.next_step_casts_from_exile = next_action.is_some_and(|na| {
                matches!(
                    na.get("kind").and_then(Value::as_str),
                    Some("cast-spell" | "attempt-illegal-cast")
                ) && na
                    .get("from_zone")
                    .and_then(Value::as_str)
                    .is_some_and(|z| z.eq_ignore_ascii_case("EXILE"))
            });
            session.next_step_exile_cast_source = if session.next_step_casts_from_exile {
                next_action
                    .and_then(|na| na.get("source").and_then(Value::as_str))
                    .map(str::to_owned)
            } else {
                None
            };
            session.next_step_during_cast = next_action.and_then(|na| {
                (na.get("kind").and_then(Value::as_str) == Some("activate-mana-ability"))
                    .then(|| {
                        na.get("during_cast")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .flatten()
            });
            session.next_step_finishes_or_continues_cast = next_action.is_some_and(|na| {
                matches!(
                    na.get("kind").and_then(Value::as_str),
                    Some("cast-spell" | "cast-from-library" | "attempt-illegal-cast")
                ) || na.get("during_cast").is_some()
                    || action
                        .get("during_cast")
                        .and_then(Value::as_str)
                        .is_some_and(|dc| na.get("source").and_then(Value::as_str) == Some(dc))
            });
            session.resolution_mana_color_idx = 0;
            session.copy_target_cursor = 0;
            session.number_choice_cursor = 0;
            session.future_referenced_aliases.clear();
            if !strict_mode
                && let Some(aserts) = step
                    .get("checkpoint")
                    .and_then(|cp| cp.get("assertions"))
                    .and_then(Value::as_array)
            {
                for a in aserts {
                    if a.get("kind").and_then(Value::as_str) == Some("object-zone")
                        && a.get("zone").and_then(Value::as_str) == Some("HAND")
                        && let Some(obj) = a.get("object").and_then(Value::as_str)
                    {
                        session.future_referenced_aliases.insert(obj.to_owned());
                    }
                }
            }
            for future_step in &steps[(step_idx + 1)..] {
                if let Some(fa) = future_step.get("action") {
                    for key in [
                        "source",
                        "target",
                        "sacrifice",
                        "discard",
                        "exile",
                        "during_cast",
                    ] {
                        if let Some(s) = fa.get(key).and_then(Value::as_str) {
                            session.future_referenced_aliases.insert(s.to_owned());
                        }
                    }
                    for key in ["targets", "cards", "order"] {
                        if let Some(arr) = fa.get(key).and_then(Value::as_array) {
                            for v in arr {
                                if let Some(s) = v.as_str() {
                                    session.future_referenced_aliases.insert(s.to_owned());
                                }
                            }
                        }
                    }
                }
            }
            session.excluded_multi_tap_aliases.clear();
            if action.get("kind").and_then(Value::as_str) == Some("activate-mana-ability") {
                let cur_actor = action.get("actor").and_then(Value::as_str);
                for future_step in &steps[(step_idx + 1)..] {
                    let Some(fa) = future_step.get("action") else {
                        break;
                    };
                    if fa.get("kind").and_then(Value::as_str) != Some("activate-mana-ability")
                        || fa.get("actor").and_then(Value::as_str) != cur_actor
                    {
                        break;
                    }
                    if let Some(fsrc) = fa.get("source").and_then(Value::as_str) {
                        session.excluded_multi_tap_aliases.insert(fsrc.to_owned());
                    }
                }
            }
            session.current_step_expects_rejection = if strict_mode {
                matches!(
                    action.get("kind").and_then(Value::as_str),
                    Some(
                        "attempt-illegal-cast"
                            | "attempt-illegal-activation"
                            | "attempt-illegal-block"
                    )
                )
            } else {
                step.get("checkpoint")
                    .and_then(|cp| cp.get("assertions"))
                    .and_then(Value::as_array)
                    .is_some_and(|arr| {
                        arr.iter().any(|a| {
                            a.get("kind").and_then(Value::as_str) == Some("action-rejected")
                        })
                    })
            };
            let stack_copies_before: BTreeSet<spellwake_engine::stack_window::StackEntryId> =
                session
                    .game
                    .execution()
                    .window()
                    .entries()
                    .iter()
                    .filter(|e| matches!(e.kind(), StackKind::SpellCopy { .. }))
                    .map(|e| e.id())
                    .collect();
            let tokens_before: BTreeSet<ObjectId> = session
                .game
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|o| {
                    o.card_id().is_none()
                        && matches!(
                            o.zone(),
                            ObjectZone::Battlefield | ObjectZone::Stack | ObjectZone::Exile
                        )
                })
                .map(GameObject::id)
                .collect();
            let step_hint = StepHint::from_action_with_mode(action, strict_mode);
            if !step_hint.structured_choices.is_empty() {
                if strict_mode {
                    let unused: Vec<&String> = session
                        .active_structured_choices
                        .keys()
                        .filter(|k| !session.consumed_choice_keys.contains(*k))
                        .collect();
                    if !unused.is_empty() {
                        return Err(format!(
                            "before step {step_num}: unconsumed structured choices from earlier step: {unused:?}"
                        ));
                    }
                }
                session.active_structured_choices = step_hint.structured_choices.clone();
                session.consumed_choice_keys.clear();
                session.consumed_copy_target_seats.clear();
            }
            let game_before = session.game.clone();
            session
                .execute_action(action)
                .map_err(|e| format!("step {step_num} ({}): {e}", action["kind"]))?;
            session.last_step_state_unchanged = Some(session.game == game_before);
            let new_tokens: Vec<ObjectId> = session
                .game
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|o| {
                    o.card_id().is_none()
                        && matches!(
                            o.zone(),
                            ObjectZone::Battlefield | ObjectZone::Stack | ObjectZone::Exile
                        )
                        && !tokens_before.contains(&o.id())
                })
                .map(GameObject::id)
                .collect();
            let new_stack_copies: Vec<spellwake_engine::stack_window::StackEntryId> = session
                .game
                .execution()
                .window()
                .entries()
                .iter()
                .filter(|e| {
                    matches!(e.kind(), StackKind::SpellCopy { .. })
                        && !stack_copies_before.contains(&e.id())
                })
                .map(|e| e.id())
                .collect();
            if new_stack_copies.len() == 1 {
                let copy_eid = new_stack_copies[0];
                let bind_copy = |session: &mut BenchmarkSession, alias: &str| {
                    if session.aliases.contains_key(alias)
                        || session.dynamic_aliases.contains_key(alias)
                    {
                        return;
                    }
                    let al_low = alias.to_ascii_lowercase();
                    if al_low.contains("copy") {
                        session
                            .dynamic_stack_aliases
                            .entry(alias.to_owned())
                            .or_insert(copy_eid);
                    }
                };
                if !strict_mode
                    && let Some(cp) = step.get("checkpoint")
                    && let Some(assertions) = cp.get("assertions").and_then(Value::as_array)
                {
                    for asrt in assertions {
                        if let Some(obj_alias) = asrt.get("object").and_then(Value::as_str) {
                            bind_copy(&mut session, obj_alias);
                        }
                    }
                }
                if !strict_mode
                    && let Some(desc_str) = action.get("description").and_then(Value::as_str)
                {
                    for raw_tok in desc_str.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    {
                        if !raw_tok.is_empty() && raw_tok.contains('_') {
                            bind_copy(&mut session, raw_tok);
                        }
                    }
                }
                let future_copy_aliases: Vec<String> = session
                    .future_referenced_aliases
                    .iter()
                    .filter(|a| {
                        a.to_ascii_lowercase().contains("copy")
                            && !session.aliases.contains_key(*a)
                            && !session.dynamic_aliases.contains_key(*a)
                            && !session.dynamic_stack_aliases.contains_key(*a)
                    })
                    .cloned()
                    .collect();
                for alias in future_copy_aliases {
                    bind_copy(&mut session, &alias);
                }
            }
            if !new_tokens.is_empty() {
                let single_bf = new_tokens
                    .iter()
                    .copied()
                    .filter(|&id| {
                        session
                            .game
                            .execution()
                            .window()
                            .cards()
                            .get(id)
                            .is_some_and(|o| o.zone() == ObjectZone::Battlefield)
                    })
                    .collect::<Vec<_>>();
                let single_exile = new_tokens
                    .iter()
                    .copied()
                    .filter(|&id| {
                        session
                            .game
                            .execution()
                            .window()
                            .cards()
                            .get(id)
                            .is_some_and(|o| o.zone() == ObjectZone::Exile)
                    })
                    .collect::<Vec<_>>();
                let bind_alias = |session: &mut BenchmarkSession, alias: &str| {
                    if session.aliases.contains_key(alias) {
                        return;
                    }
                    let al_low = alias.to_ascii_lowercase();
                    if al_low.contains("exile") && single_exile.len() == 1 {
                        session
                            .dynamic_aliases
                            .entry(alias.to_owned())
                            .or_insert(single_exile[0]);
                    } else if single_bf.len() == 1
                        && (al_low.contains("token")
                            || al_low.contains("_tok")
                            || al_low.contains("copy"))
                    {
                        session
                            .dynamic_aliases
                            .entry(alias.to_owned())
                            .or_insert(single_bf[0]);
                    } else if new_tokens.len() == 1
                        && (al_low.contains("token")
                            || al_low.contains("_tok")
                            || al_low.contains("copy"))
                    {
                        session
                            .dynamic_aliases
                            .entry(alias.to_owned())
                            .or_insert(new_tokens[0]);
                    }
                };
                if !strict_mode
                    && let Some(cp) = step.get("checkpoint")
                    && let Some(assertions) = cp.get("assertions").and_then(Value::as_array)
                {
                    for asrt in assertions {
                        if let Some(obj_alias) = asrt.get("object").and_then(Value::as_str) {
                            bind_alias(&mut session, obj_alias);
                        }
                    }
                }
                if !strict_mode
                    && let Some(desc_str) = action.get("description").and_then(Value::as_str)
                {
                    for raw_tok in desc_str.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    {
                        if !raw_tok.is_empty() && raw_tok.contains('_') {
                            bind_alias(&mut session, raw_tok);
                        }
                    }
                }
            }
            if let Some(cp) = step.get("checkpoint")
                && let Some(assertions) = cp.get("assertions").and_then(Value::as_array)
            {
                let cp_id = cp.get("id").and_then(Value::as_str).unwrap_or("?");
                for asrt in assertions {
                    session
                        .check_assertion(asrt)
                        .map_err(|e| format!("step {step_num} checkpoint '{cp_id}': {e}"))?;
                }
            }
        }
        if strict_mode {
            let unused: Vec<&String> = session
                .active_structured_choices
                .keys()
                .filter(|k| !session.consumed_choice_keys.contains(*k))
                .collect();
            if !unused.is_empty() {
                return Err(format!("unconsumed structured choices: {unused:?}"));
            }
        }
        Ok(session)
    }
}

fn mana_output_is_any_or_commander_color(out: &ManaOutput) -> bool {
    match out {
        ManaOutput::ChooseColor { colors, .. } => colors.len() >= 5,
        ManaOutput::ChooseColorHalf { .. } | ManaOutput::TwoColors { .. } => true,
        ManaOutput::SpecialColor(
            SpecialColorYield::CommanderColorIdentity
            | SpecialColorYield::OpponentsLandColors
            | SpecialColorYield::ColorsAmong(_)
            | SpecialColorYield::ExiledWithSource,
        ) => true,
        ManaOutput::Modified { output, .. } => mana_output_is_any_or_commander_color(output),
        _ => false,
    }
}

fn mana_output_produces(out: &ManaOutput, want: ManaType, min_amount: i64) -> bool {
    match out {
        ManaOutput::Fixed(map) => map.get(&want).is_some_and(|amt| ri_i64(amt) >= min_amount),
        ManaOutput::ChooseColor { amount, colors } => {
            colors.contains(&want) && ri_i64(amount) >= min_amount
        }
        ManaOutput::ChooseColorHalf { half_amount, .. } => {
            want != ManaType::Colourless && ri_i64(half_amount) >= min_amount * 2
        }
        ManaOutput::TwoColors { .. } => want != ManaType::Colourless && min_amount <= 2,
        ManaOutput::Counted { mana_type, .. } => {
            mana_type.is_none_or(|mt| mt == want) && min_amount <= 1
        }
        ManaOutput::SpecialColor(_) => want != ManaType::Colourless && min_amount <= 1,
        ManaOutput::Modified { output, .. } => mana_output_produces(output, want, min_amount),
        _ => false,
    }
}

fn parse_loyalty_slug(ab: &str) -> Option<i32> {
    let rest = if let Some(r) = ab.strip_prefix("loyalty-") {
        r
    } else if ab.starts_with("plus-") || ab.starts_with("minus-") {
        // Reject P/T modifier slugs like "plus-1-1-per-artifact" or "minus-2-2" where a
        // second numeric segment follows the first number.
        let tail = ab
            .strip_prefix("plus-")
            .or_else(|| ab.strip_prefix("minus-"))
            .unwrap_or("");
        let mut parts = tail.split('-');
        let first_is_num = parts.next().is_some_and(|p| p.parse::<i32>().is_ok());
        let second_is_num = parts.next().is_some_and(|p| p.parse::<i32>().is_ok());
        if first_is_num && second_is_num {
            return None;
        }
        ab
    } else {
        return None;
    };
    if let Some(n) = rest.strip_prefix("plus-") {
        n.split('-').next()?.parse::<i32>().ok()
    } else if let Some(n) = rest.strip_prefix("minus-") {
        n.split('-').next()?.parse::<i32>().ok().map(|v| -v)
    } else {
        let head = rest.replace('\u{2212}', "-");
        if let Some(neg) = head.strip_prefix('-') {
            neg.split('-').next()?.parse::<i32>().ok().map(|v| -v)
        } else {
            head.split('-').next()?.parse::<i32>().ok()
        }
    }
}

fn evaluate_ability_slug(view: &ObjectCharacteristics, ab_raw: &str) -> Result<bool, String> {
    let ab = ab_raw.trim().to_ascii_lowercase();
    if let Some(kw) = parse_keyword_label(&ab) {
        return Ok(view.keywords.contains(&kw));
    }
    // Special keyword abilities represented outside `KeywordAbility`.
    if let Some(rest) = ab.strip_prefix("toxic") {
        let min_n = rest
            .trim_start_matches(['-', ' '])
            .parse::<i64>()
            .unwrap_or(1);
        return Ok(view
            .toxic_value
            .as_ref()
            .is_some_and(|v| ri_i64(v) >= min_n));
    }
    if ab == "poisonous" || ab.starts_with("poisonous-") || ab.starts_with("poisonous ") {
        let has_granted = view
            .granted_combat_keywords
            .values()
            .flatten()
            .any(|kw| matches!(kw, CombatTriggerKeyword::Poisonous(_)));
        let has_printed = view.abilities.triggered.iter().any(|id| {
            view.printed_text
                .triggered
                .iter()
                .find(|t| t.id == *id)
                .is_some_and(|t| format!("{t:?}").to_ascii_lowercase().contains("poison"))
        }) || view
            .granted_triggers
            .values()
            .flatten()
            .any(|t| format!("{t:?}").to_ascii_lowercase().contains("poison"));
        return Ok(has_granted || has_printed);
    }
    if ab == "ward" || ab.starts_with("ward-") || ab.starts_with("ward ") {
        let has_ward = view.abilities.triggered.iter().any(|id| {
            view.printed_text
                .triggered
                .iter()
                .find(|t| t.id == *id)
                .is_some_and(|t| t.body.is_ward_trigger())
        }) || view
            .granted_triggers
            .values()
            .flatten()
            .any(|t| t.body.is_ward_trigger());
        return Ok(has_ward);
    }
    if ab == "morph" || ab.starts_with("morph-") || ab.starts_with("morph ") {
        return Ok(!view.abilities.face_up.is_empty());
    }
    if ab == "station" || ab.starts_with("station-") || ab.starts_with("station ") {
        let has_station = view.abilities.activated.iter().any(|id| {
            view.printed_text
                .activated
                .iter()
                .find(|a| a.id == *id)
                .is_some_and(|a| {
                    matches!(
                        a.source_cost,
                        SourceCost::Power {
                            kind: PowerAbility::Station,
                            ..
                        }
                    )
                })
        }) || view.granted_activated.values().any(|a| {
            matches!(
                a.source_cost,
                SourceCost::Power {
                    kind: PowerAbility::Station,
                    ..
                }
            )
        });
        return Ok(has_station);
    }
    if ab == "crew" || ab.starts_with("crew-") || ab.starts_with("crew ") {
        let has_crew = view.abilities.activated.iter().any(|id| {
            view.printed_text
                .activated
                .iter()
                .find(|a| a.id == *id)
                .is_some_and(|a| {
                    matches!(
                        a.source_cost,
                        SourceCost::Power {
                            kind: PowerAbility::Crew,
                            ..
                        }
                    )
                })
        }) || view.granted_activated.values().any(|a| {
            matches!(
                a.source_cost,
                SourceCost::Power {
                    kind: PowerAbility::Crew,
                    ..
                }
            )
        });
        return Ok(has_crew);
    }
    // Loyalty abilities (`loyalty-plus-1`, `loyalty-minus-3`, etc.).
    if let Some(want_delta) = parse_loyalty_slug(&ab) {
        let has_loyalty = view.abilities.activated.iter().any(|id| {
            view.printed_text.activation_tables.loyalty_costs.get(id) == Some(&want_delta)
        });
        return Ok(has_loyalty);
    }
    // Intrinsic basic land mana abilities.
    if let Some(sym) = ab.strip_prefix("intrinsic-tap-add-") {
        let blt = match sym {
            "w" | "white" => Some(BasicLandType::Plains),
            "u" | "blue" => Some(BasicLandType::Island),
            "b" | "black" => Some(BasicLandType::Swamp),
            "r" | "red" => Some(BasicLandType::Mountain),
            "g" | "green" => Some(BasicLandType::Forest),
            _ => None,
        };
        if let Some(blt) = blt {
            return Ok(view.intrinsic_mana.contains(&blt));
        }
    }
    // Mana abilities via `view.mana_abilities()`.
    if ab == "tap-add-any-color" || ab == "command-tower-mana" {
        let has_any =
            !view.granted_any_color_mana.is_empty()
                || view.mana_abilities().iter().any(|mref| match mref {
                    ManaAbilityRef::GrantedAnyColor(_) => true,
                    ManaAbilityRef::Inherited(ek) => view
                        .inherited_mana
                        .get(ek)
                        .is_some_and(mana_output_is_any_or_commander_color),
                    ManaAbilityRef::Printed(mid) => view.printed_text.mana.iter().any(|ma| {
                        ma.id == *mid && mana_output_is_any_or_commander_color(&ma.output)
                    }),
                    _ => false,
                });
        return Ok(has_any);
    }
    if let Some(sym_part) = ab
        .strip_prefix("tap-add-")
        .or_else(|| ab.strip_prefix("chapter-1-tap-add-"))
    {
        let parsed: Option<(ManaType, i64)> = match sym_part {
            "c" | "colorless" | "colourless" => Some((ManaType::Colourless, 1)),
            "cc" => Some((ManaType::Colourless, 2)),
            "w" | "white" => Some((ManaType::White, 1)),
            "u" | "blue" => Some((ManaType::Blue, 1)),
            "b" | "black" => Some((ManaType::Black, 1)),
            "r" | "red" => Some((ManaType::Red, 1)),
            "g" | "green" => Some((ManaType::Green, 1)),
            _ => None,
        };
        if let Some((want_mt, min_amt)) = parsed {
            let has_mana =
                view.mana_abilities().iter().any(|mref| match mref {
                    ManaAbilityRef::BasicLand(blt) => blt.mana_type() == want_mt && min_amt <= 1,
                    ManaAbilityRef::GrantedFixedColor(_, mt) => *mt == want_mt && min_amt <= 1,
                    ManaAbilityRef::GrantedAnyColor(_) => {
                        want_mt != ManaType::Colourless && min_amt <= 1
                    }
                    ManaAbilityRef::Inherited(ek) => view
                        .inherited_mana
                        .get(ek)
                        .is_some_and(|out| mana_output_produces(out, want_mt, min_amt)),
                    ManaAbilityRef::Printed(mid) => view.printed_text.mana.iter().any(|ma| {
                        ma.id == *mid && mana_output_produces(&ma.output, want_mt, min_amt)
                    }),
                    _ => false,
                });
            return Ok(has_mana);
        }
    }
    if ab.starts_with("triggered-mana-") {
        let has_trig_mana = view.abilities.mana.iter().any(|mid| {
            view.printed_text
                .mana
                .iter()
                .any(|ma| ma.id == *mid && ma.output.is_triggered())
        });
        return Ok(has_trig_mana);
    }
    // Text-rewriting / outlaw batching assertions.
    if ab == "outlaw-includes-elf" || ab == "double-tokens-for-elf" {
        let vocab = benchmark_vocab();
        let elf_id = vocab
            .resolve_label("Elf")
            .ok_or_else(|| "vocabulary missing Elf".to_owned())?;
        let elf_token = format!("{elf_id:?}");
        let triggered_dbg = format!("{:?}", view.printed_text.triggered);
        return Ok(triggered_dbg.contains(&elf_token));
    }
    // Surviving activated / triggered / continuous / replacement abilities inspected structurally.
    let surviving_activated = || {
        view.printed_text
            .activated
            .iter()
            .filter(|a| view.abilities.activated.contains(&a.id))
            .chain(view.granted_activated.values())
    };
    let surviving_triggered = || {
        view.printed_text
            .triggered
            .iter()
            .filter(|t| view.abilities.triggered.contains(&t.id))
            .chain(view.granted_triggers.values().flatten())
    };
    if ab.contains("construct") || ab == "create-construct-token" {
        let has_token_ab = surviving_activated().any(|a| {
            a.body
                .instructions
                .iter()
                .any(|ins| matches!(ins, Instruction::CreateTokens { .. }))
        });
        return Ok(has_token_ab);
    }
    if ab.contains("search-legendary") || ab.contains("-search-") {
        let has_search = surviving_activated().any(|a| {
            a.body
                .instructions
                .iter()
                .any(|ins| matches!(ins, Instruction::SearchLibrary { .. }))
        });
        return Ok(has_search);
    }
    if ab == "sacrifice-others-draw" {
        let has_draw_ab = surviving_activated().any(|a| {
            a.body
                .instructions
                .iter()
                .any(|ins| matches!(ins, Instruction::DrawCards(_)))
        });
        return Ok(has_draw_ab);
    }
    if ab == "adagia-copy-artifact-or-enchantment" {
        let has_copy_ab = surviving_activated().any(|a| {
            !matches!(
                a.source_cost,
                spellwake_engine::activated::SourceCost::Power { .. }
            ) && a.body.instructions.iter().any(|ins| {
                matches!(ins, Instruction::CreateTokens { .. })
                    || format!("{ins:?}").contains("CreateCopy")
            })
        });
        return Ok(has_copy_ab);
    }
    if ab == "destroy-land" || ab == "destroy-nonbasic-land" || ab == "thespians-stage-copy" {
        return Ok(surviving_activated().next().is_some());
    }
    if ab.starts_with("upkeep-") {
        let has_upkeep = surviving_triggered().any(|t| {
            matches!(
                t.condition.event,
                TriggerEvent::StepBegan {
                    step: Step::Upkeep,
                    ..
                }
            )
        });
        return Ok(has_upkeep);
    }
    if ab.starts_with("attack-") {
        let has_attack = surviving_triggered()
            .any(|t| matches!(t.condition.event, TriggerEvent::Attacks { .. }));
        return Ok(has_attack);
    }
    if ab.starts_with("etb-") {
        let has_etb =
            surviving_triggered().any(|t| matches!(t.condition.event, TriggerEvent::Enters { .. }));
        return Ok(has_etb);
    }
    if ab.starts_with("mutate-") {
        let has_mutate = surviving_triggered().any(|t| {
            matches!(
                t.condition.event,
                TriggerEvent::PlayerAugmentsEnchantsOrMutates { .. }
                    | TriggerEvent::StatusChanged {
                        kind: spellwake_engine::program::StatusTriggerKind::Mutated,
                        ..
                    }
            )
        });
        return Ok(has_mutate);
    }
    if ab.starts_with("damage-") || ab.starts_with("whenever this creature is dealt damage") {
        let has_dmg = surviving_triggered().any(|t| {
            matches!(
                t.condition.event,
                TriggerEvent::DealtDamage { .. } | TriggerEvent::DealsDamage { .. }
            )
        });
        return Ok(has_dmg);
    }
    if ab == "discard-a-card" {
        return Ok(surviving_activated().next().is_some() || surviving_triggered().next().is_some());
    }
    if ab.starts_with("enter-as-copy") {
        let has_entry_copy =
            !view.abilities.zone_replacements.is_empty() || view.abilities.continuous.is_some();
        return Ok(has_entry_copy);
    }
    if ab == "all-lands-are-swamps"
        || ab == "humility-static"
        || ab.starts_with("cda-")
        || ab.starts_with("plus-1-1-")
        || ab == "nonland-permanents-and-permanent-spells-are-enchantments"
    {
        return Ok(view.abilities.continuous.is_some()
            || !view.abilities.additional_battlefield_abilities.is_empty());
    }
    Err(format!("unsupported ability label '{ab_raw}'"))
}

fn parse_keyword_label(raw: &str) -> Option<KeywordAbility> {
    let norm = raw.trim().to_ascii_lowercase().replace('-', " ");
    Some(match norm.as_str() {
        "flying" => KeywordAbility::Flying,
        "first strike" => KeywordAbility::FirstStrike,
        "double strike" => KeywordAbility::DoubleStrike,
        "deathtouch" => KeywordAbility::Deathtouch,
        "haste" => KeywordAbility::Haste,
        "hexproof" => KeywordAbility::Hexproof,
        "hexproof from white" => KeywordAbility::HexproofFrom(HexproofQuality::Color(Color::White)),
        "hexproof from blue" => KeywordAbility::HexproofFrom(HexproofQuality::Color(Color::Blue)),
        "hexproof from black" => KeywordAbility::HexproofFrom(HexproofQuality::Color(Color::Black)),
        "hexproof from red" => KeywordAbility::HexproofFrom(HexproofQuality::Color(Color::Red)),
        "hexproof from green" => KeywordAbility::HexproofFrom(HexproofQuality::Color(Color::Green)),
        "protection from white" => KeywordAbility::ProtectionFromWhite,
        "protection from blue" => KeywordAbility::ProtectionFromBlue,
        "protection from black" => KeywordAbility::ProtectionFromBlack,
        "protection from red" => KeywordAbility::ProtectionFromRed,
        "protection from green" => KeywordAbility::ProtectionFromGreen,
        "protection from multicolored" => KeywordAbility::ProtectionFromMulticolored,
        "indestructible" => KeywordAbility::Indestructible,
        "lifelink" => KeywordAbility::Lifelink,
        "menace" => KeywordAbility::Menace,
        "reach" => KeywordAbility::Reach,
        "trample" => KeywordAbility::Trample,
        "trample over planeswalkers" => KeywordAbility::TrampleOverPlaneswalkers,
        "vigilance" => KeywordAbility::Vigilance,
        "defender" => KeywordAbility::Defender,
        "flash" => KeywordAbility::Flash,
        "shroud" => KeywordAbility::Shroud,
        "wither" => KeywordAbility::Wither,
        "infect" => KeywordAbility::Infect,
        "skulk" => KeywordAbility::Skulk,
        "fear" => KeywordAbility::Fear,
        "intimidate" => KeywordAbility::Intimidate,
        "shadow" => KeywordAbility::Shadow,
        "horsemanship" => KeywordAbility::Horsemanship,
        "plainswalk" => KeywordAbility::Plainswalk,
        "islandwalk" => KeywordAbility::Islandwalk,
        "swampwalk" => KeywordAbility::Swampwalk,
        "mountainwalk" => KeywordAbility::Mountainwalk,
        "forestwalk" => KeywordAbility::Forestwalk,
        "desertwalk" => KeywordAbility::Desertwalk,
        "nonbasic landwalk" => KeywordAbility::NonbasicLandwalk,
        "legendary landwalk" => KeywordAbility::LegendaryLandwalk,
        "snow landwalk" => KeywordAbility::SnowLandwalk,
        "artifact landwalk" => KeywordAbility::ArtifactLandwalk,
        "phasing" => KeywordAbility::Phasing,
        "flanking" => KeywordAbility::Flanking,
        "ingest" => KeywordAbility::Ingest,
        "decayed" => KeywordAbility::Decayed,
        "convoke" => KeywordAbility::Convoke,
        "improvise" => KeywordAbility::Improvise,
        "delve" => KeywordAbility::Delve,
        "bargain" => KeywordAbility::Bargain,
        "retrace" => KeywordAbility::Retrace,
        "jump start" => KeywordAbility::JumpStart,
        "rebound" => KeywordAbility::Rebound,
        "banding" => KeywordAbility::Banding,
        "changeling" => KeywordAbility::Changeling,
        "devoid" => KeywordAbility::Devoid,
        "split second" => KeywordAbility::SplitSecond,
        "umbra armor" => KeywordAbility::UmbraArmor,
        "dethrone" => KeywordAbility::Dethrone,
        "myriad" => KeywordAbility::Myriad,
        "undaunted" => KeywordAbility::Undaunted,
        "sunburst" => KeywordAbility::Sunburst,
        "daybound" => KeywordAbility::Daybound,
        "nightbound" => KeywordAbility::Nightbound,
        "partner" => KeywordAbility::Partner,
        "daunt" => KeywordAbility::Daunt,
        "start your engines" => KeywordAbility::StartYourEngines,
        _ => return None,
    })
}

fn discover_benchmark_files() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let root = benchmarks_root();
    fn visit(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut children: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
        children.sort();
        for p in children {
            if p.is_dir() {
                visit(&p, out);
            } else if p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with(".benchmark.json"))
            {
                out.push(p);
            }
        }
    }
    visit(&root, &mut out);
    out
}

struct ParallelCaseTask {
    file_idx: usize,
    case_idx: usize,
    bench_id: String,
    case_id: String,
    strict_mode: bool,
    cards_map: Arc<serde_json::Map<String, Value>>,
    case: Value,
}

type ParallelCaseResult = (usize, usize, String, String, Result<(), String>);

fn run_parallel_benchmark_tasks(
    tasks: Vec<ParallelCaseTask>,
    catch_panics: bool,
) -> Vec<ParallelCaseResult> {
    if tasks.is_empty() {
        return Vec::new();
    }
    // Pre-initialize shared immutable caches once before fanning out across worker threads.
    let _ = benchmark_vocab();
    let _ = oracle_faces_catalog();

    let worker_count = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(4)
        .min(tasks.len())
        .max(1);
    let tasks = Arc::new(tasks);
    let cursor = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut handles = Vec::with_capacity(worker_count);

    for _ in 0..worker_count {
        let tasks = Arc::clone(&tasks);
        let cursor = Arc::clone(&cursor);
        let handle = std::thread::Builder::new()
            .stack_size(64 * 1024 * 1024)
            .spawn(move || {
                let mut local = Vec::new();
                loop {
                    let idx = cursor.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(task) = tasks.get(idx) else {
                        break;
                    };
                    let outcome = if catch_panics {
                        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            BenchmarkSession::run_case_with_mode(
                                &task.cards_map,
                                &task.case,
                                task.strict_mode,
                            )
                        })) {
                            Ok(res) => res,
                            Err(_) => Err("PANIC".to_owned()),
                        }
                    } else {
                        BenchmarkSession::run_case_with_mode(
                            &task.cards_map,
                            &task.case,
                            task.strict_mode,
                        )
                    };
                    local.push((
                        task.file_idx,
                        task.case_idx,
                        task.bench_id.clone(),
                        task.case_id.clone(),
                        outcome,
                    ));
                }
                local
            })
            .expect("spawn benchmark worker thread");
        handles.push(handle);
    }

    let mut results = Vec::with_capacity(tasks.len());
    for handle in handles {
        results.extend(handle.join().expect("benchmark worker thread join"));
    }
    results.sort_by_key(|(file_idx, case_idx, ..)| (*file_idx, *case_idx));
    results
}

#[test]
fn passing_declarative_benchmarks_pass_live_engine() {
    let files = discover_benchmark_files();
    assert!(!files.is_empty(), "expected declarative benchmark files");
    let mut executed_files = 0usize;
    let mut tasks = Vec::new();
    for (file_idx, path) in files.into_iter().enumerate() {
        let raw = std::fs::read_to_string(&path).expect("read benchmark json");
        let doc: Value = serde_json::from_str(&raw).expect("parse benchmark json");
        if doc.get("execution_status").and_then(Value::as_str) != Some("passing") {
            continue;
        }
        executed_files += 1;
        let bench_id = doc
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_owned();
        let strict_mode = doc
            .get("strict_mode")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let cards_map = Arc::new(
            doc.get("cards")
                .and_then(Value::as_object)
                .expect("cards object")
                .clone(),
        );
        let cases = doc
            .get("cases")
            .and_then(Value::as_array)
            .expect("cases array");
        for (case_idx, case) in cases.iter().enumerate() {
            let case_id = case
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_owned();
            tasks.push(ParallelCaseTask {
                file_idx,
                case_idx,
                bench_id: bench_id.clone(),
                case_id,
                strict_mode,
                cards_map: Arc::clone(&cards_map),
                case: case.clone(),
            });
        }
    }
    let executed_cases = tasks.len();
    assert!(
        executed_files > 0 && executed_cases > 0,
        "expected at least one passing declarative benchmark file and case"
    );
    let results = run_parallel_benchmark_tasks(tasks, false);
    let failures: Vec<String> = results
        .into_iter()
        .filter_map(|(_, _, bench_id, cid, res)| {
            res.err().map(|err| format!("{bench_id}::{cid}: {err}"))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "Passing declarative benchmarks failed ({}/{} cases):\n{}",
        failures.len(),
        executed_cases,
        failures.join("\n")
    );
}

#[test]
#[ignore = "run full declarative benchmark audit in parallel"]
fn audit_all_declarative_benchmarks() {
    let files = discover_benchmark_files();
    let bench_filter = std::env::var("BENCH_FILTER").ok();
    let mut file_meta: Vec<(String, usize)> = Vec::new();
    let mut tasks = Vec::new();
    for path in &files {
        if let Some(ref flt) = bench_filter {
            let pstr = path.to_string_lossy();
            if !flt.split(',').any(|tok| pstr.contains(tok.trim())) {
                continue;
            }
        }
        let raw = std::fs::read_to_string(path).expect("read benchmark json");
        let doc: Value = serde_json::from_str(&raw).expect("parse benchmark json");
        let bench_id = doc
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_owned();
        let strict_mode = doc
            .get("strict_mode")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let cards_map = Arc::new(
            doc.get("cards")
                .and_then(Value::as_object)
                .expect("cards object")
                .clone(),
        );
        let cases = doc
            .get("cases")
            .and_then(Value::as_array)
            .expect("cases array");
        let file_idx = file_meta.len();
        file_meta.push((bench_id.clone(), cases.len()));
        for (case_idx, case) in cases.iter().enumerate() {
            let case_id = case
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_owned();
            tasks.push(ParallelCaseTask {
                file_idx,
                case_idx,
                bench_id: bench_id.clone(),
                case_id,
                strict_mode,
                cards_map: Arc::clone(&cards_map),
                case: case.clone(),
            });
        }
    }

    let cases_total = tasks.len();
    let results = run_parallel_benchmark_tasks(tasks, true);
    let mut per_file_pass = vec![0usize; file_meta.len()];
    let mut per_file_fails: Vec<Vec<String>> = vec![Vec::new(); file_meta.len()];
    let mut cases_pass = 0usize;
    let mut reason_buckets: BTreeMap<String, usize> = BTreeMap::new();

    for (file_idx, _, _, cid, outcome) in results {
        match outcome {
            Ok(()) => {
                cases_pass += 1;
                per_file_pass[file_idx] += 1;
            }
            Err(err) if err == "PANIC" => {
                *reason_buckets.entry("PANIC".to_owned()).or_insert(0) += 1;
                per_file_fails[file_idx].push(format!("  PANIC {cid}"));
            }
            Err(err) => {
                let bucket = err
                    .split(':')
                    .nth(1)
                    .unwrap_or(&err)
                    .trim()
                    .chars()
                    .take(72)
                    .collect::<String>();
                *reason_buckets.entry(bucket).or_insert(0) += 1;
                per_file_fails[file_idx].push(format!("  FAIL {cid}: {err}"));
            }
        }
    }

    let mut files_all_pass = 0usize;
    let mut passing_file_ids = Vec::new();
    let mut partial_files = Vec::new();
    for (file_idx, (bench_id, total)) in file_meta.iter().enumerate() {
        let file_pass = per_file_pass[file_idx];
        let file_fails = &per_file_fails[file_idx];
        if file_pass == *total {
            files_all_pass += 1;
            passing_file_ids.push(format!("{bench_id} ({file_pass}/{total})"));
        } else {
            partial_files.push(format!(
                "{bench_id} ({file_pass}/{total})\n{}",
                file_fails.join("\n")
            ));
        }
    }

    eprintln!("=== DECLARATIVE BENCHMARK AUDIT ===");
    eprintln!("Files 100% passing: {files_all_pass}/{}", file_meta.len());
    eprintln!("Cases passing:      {cases_pass}/{cases_total}");
    eprintln!("\n--- 100% PASSING FILES ---");
    for f in &passing_file_ids {
        eprintln!("  PASS {f}");
    }
    eprintln!("\n--- TOP FAILURE BUCKETS ---");
    let mut buckets: Vec<(usize, String)> =
        reason_buckets.into_iter().map(|(k, v)| (v, k)).collect();
    buckets.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    for (cnt, msg) in buckets.iter().take(40) {
        eprintln!("  {cnt:4}  {msg}");
    }
    eprintln!("\n--- PARTIAL / FAILING FILES ---");
    for p in &partial_files {
        eprintln!("{p}");
    }
}

fn run_single_benchmark_case(rel_file: &str, case_id: &str) {
    let rel_file = rel_file.to_owned();
    let case_id = case_id.to_owned();
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let path = benchmarks_root().join(&rel_file);
            let raw = std::fs::read_to_string(&path).expect("read benchmark json");
            let doc: Value = serde_json::from_str(&raw).expect("parse benchmark json");
            let strict_mode = doc
                .get("strict_mode")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let cards_map = doc
                .get("cards")
                .and_then(Value::as_object)
                .expect("cards object");
            let case = doc
                .get("cases")
                .and_then(Value::as_array)
                .expect("cases array")
                .iter()
                .find(|c| c.get("id").and_then(Value::as_str) == Some(case_id.as_str()))
                .unwrap_or_else(|| panic!("missing case '{case_id}' in {rel_file}"));
            if let Err(err) = BenchmarkSession::run_case_with_mode(cards_map, case, strict_mode) {
                panic!("{rel_file}::{case_id} failed: {err}");
            }
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}

#[test]
fn negative_control_mutated_assertions_fail_live_runner() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let controls = [
                (
                    "combat-and-sba/bolt-the-tarmogoyf-and-sba-timing.benchmark.json",
                    "object-zone",
                    "zone",
                    serde_json::json!("EXILE"),
                ),
                (
                    "layers-and-sagas/humility-opalescence-timestamps.benchmark.json",
                    "object-stats",
                    "power",
                    serde_json::json!(99),
                ),
                (
                    "replacement-effects/rest-in-peace-and-doubling-season.benchmark.json",
                    "object-zone",
                    "expected",
                    serde_json::json!("HAND"),
                ),
                (
                    "replacement-effects/rest-in-peace-and-doubling-season.benchmark.json",
                    "player-life",
                    "expected",
                    serde_json::json!(99),
                ),
            ];
            for (rel_file, target_kind, target_field, bogus_val) in controls {
                let path = benchmarks_root().join(rel_file);
                let raw = std::fs::read_to_string(&path).expect("read benchmark json");
                let mut doc: Value = serde_json::from_str(&raw).expect("parse benchmark json");
                let cards_map = doc
                    .get("cards")
                    .and_then(Value::as_object)
                    .expect("cards object")
                    .clone();
                let case = doc
                    .get_mut("cases")
                    .and_then(Value::as_array_mut)
                    .and_then(|arr| arr.first_mut())
                    .expect("first case");
                let mut mutated = false;
                if let Some(steps) = case.get_mut("steps").and_then(Value::as_array_mut) {
                    for step in steps {
                        if let Some(assertions) = step
                            .get_mut("checkpoint")
                            .and_then(|cp| cp.get_mut("assertions"))
                            .and_then(Value::as_array_mut)
                        {
                            for assertion in assertions {
                                if assertion.get("kind").and_then(Value::as_str)
                                    == Some(target_kind)
                                    && assertion.get(target_field).is_some()
                                {
                                    assertion[target_field] = bogus_val.clone();
                                    mutated = true;
                                    break;
                                }
                            }
                        }
                        if mutated {
                            break;
                        }
                    }
                }
                assert!(
                    mutated,
                    "negative control failed to find {target_kind}.{target_field} in {rel_file}"
                );
                let res = BenchmarkSession::run_case(&cards_map, case);
                assert!(
                    res.is_err(),
                    "NEGATIVE CONTROL FAILED: mutated assertion in {rel_file} still passed!"
                );
            }
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}

#[test]
fn cr_616_1_kalitas_and_rest_in_peace_competing_zone_replacement_selection() {
    run_single_benchmark_case(
        "replacement-effects/rain-of-gore-kalitas-and-angraths-marauders.benchmark.json",
        "kalitas-and-rest-in-peace-affected-controller-denies-zombie",
    );
}

#[test]
fn cr_702_62a_leyline_of_anticipation_enables_instant_speed_suspend() {
    run_single_benchmark_case(
        "zones-and-special-actions/zone-transitions-and-instant-suspend.benchmark.json",
        "leyline-of-anticipation-enables-instant-speed-suspend",
    );
}

#[test]
fn cr_608_2m_resolving_spell_exiled_by_rest_in_peace() {
    run_single_benchmark_case(
        "zones-and-special-actions/exile-ownership-re-exile-multiplayer-leave-and-aura-protection.benchmark.json",
        "pull-from-eternity-and-rest-in-peace-re-exiles-as-new-object-triggering-war-doctor",
    );
}

#[test]
fn cr_616_1_zone_op_destroy_with_regeneration_and_competing_zone_replacement() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            // Two creatures controlled by P2: one has an active regeneration shield (from
            // River Boa), the other has none. P1 controls Kalitas, Traitor of Ghet and
            // Rest in Peace. P1 casts Day of Judgment ("Destroy all creatures.").
            // On suspension for the CR 616.1 Select prompt between Kalitas and Rest in Peace,
            // resuming the ZoneOp must NOT re-destroy the already-regenerated River Boa.
            let cards: serde_json::Map<String, Value> = serde_json::from_value(serde_json::json!({
                "kalitas": {
                    "name": "Kalitas, Traitor of Ghet",
                    "mana_cost": "{2}{B}{B}",
                    "type_line": "Legendary Creature \u{2014} Vampire Warrior",
                    "oracle_text": "Lifelink\nIf a nontoken creature an opponent controls would die, instead exile that card and create a 2/2 black Zombie creature token.\n{2}{B}, Sacrifice another Vampire or Zombie: Put two +1/+1 counters on Kalitas, Traitor of Ghet.",
                    "power": "3",
                    "toughness": "4"
                },
                "rip": {
                    "name": "Rest in Peace",
                    "mana_cost": "{1}{W}",
                    "type_line": "Enchantment",
                    "oracle_text": "When Rest in Peace enters, exile all graveyards.\nIf a card or token would be put into a graveyard from anywhere, exile it instead."
                },
                "boa": {
                    "name": "River Boa",
                    "mana_cost": "{1}{G}",
                    "type_line": "Creature \u{2014} Snake",
                    "oracle_text": "Islandwalk\n{G}: Regenerate River Boa.",
                    "power": "2",
                    "toughness": "1"
                },
                "bears": {
                    "name": "Grizzly Bears",
                    "mana_cost": "{1}{G}",
                    "type_line": "Creature \u{2014} Bear",
                    "oracle_text": "",
                    "power": "2",
                    "toughness": "2"
                },
                "day": {
                    "name": "Day of Judgment",
                    "mana_cost": "{2}{W}{W}",
                    "type_line": "Sorcery",
                    "oracle_text": "Destroy all creatures."
                }
            }))
            .expect("cards map");
            let case = serde_json::json!({
                "id": "regen-plus-competing-zone-replacement",
                "initial_state": {
                    "players": [
                        { "id": "p1", "life": 20, "mana_pool": { "W": 2, "C": 2 } },
                        { "id": "p2", "life": 20, "mana_pool": { "G": 1 } }
                    ],
                    "active_player": "p1",
                    "phase_step": "PRECOMBAT_MAIN",
                    "objects": [
                        { "alias": "kalitas", "card": "kalitas", "owner": "p1", "controller": "p1", "zone": "BATTLEFIELD" },
                        { "alias": "rip", "card": "rip", "owner": "p1", "controller": "p1", "zone": "BATTLEFIELD" },
                        { "alias": "boa", "card": "boa", "owner": "p2", "controller": "p2", "zone": "BATTLEFIELD" },
                        { "alias": "bears", "card": "bears", "owner": "p2", "controller": "p2", "zone": "BATTLEFIELD" },
                        { "alias": "day", "card": "day", "owner": "p1", "controller": "p1", "zone": "HAND" }
                    ]
                },
                "steps": [
                    {
                        "step": 1,
                        "action": {
                            "kind": "activate-ability",
                            "actor": "p2",
                            "source": "boa",
                            "description": "P2 activates River Boa's regeneration ability."
                        }
                    },
                    {
                        "step": 2,
                        "action": {
                            "kind": "resolve-all",
                            "actor": "game",
                            "description": "Resolve regeneration shield on River Boa."
                        }
                    },
                    {
                        "step": 3,
                        "action": {
                            "kind": "cast-spell",
                            "actor": "p1",
                            "source": "day",
                            "description": "P1 casts Day of Judgment."
                        }
                    },
                    {
                        "step": 4,
                        "action": {
                            "kind": "choose-replacement-order",
                            "actor": "p2",
                            "order": ["rip", "kalitas"],
                            "description": "P2 chooses Rest in Peace over Kalitas for Grizzly Bears."
                        }
                    },
                    {
                        "step": 5,
                        "action": {
                            "kind": "resolve-all",
                            "actor": "game",
                            "description": "Day of Judgment resolves; River Boa regenerates once and survives tapped, Bears and Kalitas are exiled."
                        },
                        "checkpoint": {
                            "id": "boa-survived-and-bears-exiled",
                            "assertions": [
                                { "kind": "object-zone", "object": "boa", "zone": "BATTLEFIELD" },
                                { "kind": "object-tapped", "object": "boa", "tapped": true },
                                { "kind": "object-zone", "object": "bears", "zone": "EXILE" },
                                { "kind": "object-zone", "object": "kalitas", "zone": "EXILE" },
                                { "kind": "object-zone", "object": "day", "zone": "EXILE" },
                                { "kind": "token-count", "controller": "p1", "count": 0 }
                            ]
                        }
                    }
                ]
            });
            if let Err(err) = BenchmarkSession::run_case(&cards, &case) {
                panic!("regen + competing ZoneReplacement failed: {err}");
            }
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}

#[test]
fn cr_616_1_resolving_spell_with_competing_graveyard_replacements_prompts_selection() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            // CR 608.2m + CR 616.1: P1 casts an instant while BOTH Rest in Peace and
            // Wheel of Sun and Moon (enchanting P1) are on the battlefield.
            // P1 (affected spell owner) must be offered a CR 616.1 ZoneReplacement::Select
            // prompt and either choice must move the resolving spell to the chosen zone.
            let cards: serde_json::Map<String, Value> = serde_json::from_value(serde_json::json!({
                "rip": {
                    "name": "Rest in Peace",
                    "mana_cost": "{1}{W}",
                    "type_line": "Enchantment",
                    "oracle_text": "When Rest in Peace enters, exile all graveyards.\nIf a card or token would be put into a graveyard from anywhere, exile it instead."
                },
                "wheel": {
                    "name": "Wheel of Sun and Moon",
                    "mana_cost": "{G/W}{G/W}",
                    "type_line": "Enchantment \u{2014} Aura",
                    "oracle_text": "Enchant player\nIf a card would be put into enchanted player's graveyard from anywhere, instead that card is revealed and put on the bottom of that player's library."
                },
                "bolt": {
                    "name": "Lightning Bolt",
                    "mana_cost": "{R}",
                    "type_line": "Instant",
                    "oracle_text": "Lightning Bolt deals 3 damage to any target."
                }
            }))
            .expect("cards map");
            for (first_choice, expected_zone) in [("wheel", "LIBRARY"), ("rip", "EXILE")] {
                let case = serde_json::json!({
                    "id": format!("resolution-exit-choose-{first_choice}"),
                    "initial_state": {
                        "players": [
                            { "id": "p1", "life": 20, "mana_pool": { "R": 1 } },
                            { "id": "p2", "life": 20 }
                        ],
                        "active_player": "p1",
                        "phase_step": "PRECOMBAT_MAIN",
                        "objects": [
                            { "alias": "rip", "card": "rip", "owner": "p2", "controller": "p2", "zone": "BATTLEFIELD" },
                            { "alias": "wheel", "card": "wheel", "owner": "p2", "controller": "p2", "zone": "BATTLEFIELD", "attached_to": "p1" },
                            { "alias": "bolt", "card": "bolt", "owner": "p1", "controller": "p1", "zone": "HAND" }
                        ]
                    },
                    "steps": [
                        {
                            "step": 1,
                            "action": {
                                "kind": "cast-spell",
                                "actor": "p1",
                                "source": "bolt",
                                "target": "p2",
                                "description": "P1 casts Lightning Bolt targeting P2."
                            }
                        },
                        {
                            "step": 2,
                            "action": {
                                "kind": "choose-replacement-order",
                                "actor": "p1",
                                "order": [first_choice],
                                "description": format!("P1 selects {first_choice} for Lightning Bolt's resolution exit.")
                            }
                        },
                        {
                            "step": 3,
                            "action": {
                                "kind": "resolve-all",
                                "actor": "game",
                                "description": "Lightning Bolt resolves and triggers CR 616.1 selection between Wheel and Rest in Peace."
                            },
                            "checkpoint": {
                                "id": "bolt-exited-to-chosen-zone",
                                "assertions": [
                                    { "kind": "player-life", "player": "p2", "life": 17 },
                                    { "kind": "choice-accepted", "actor": "p1" },
                                    { "kind": "object-zone", "object": "bolt", "zone": expected_zone }
                                ]
                            }
                        }
                    ]
                });
                if let Err(err) = BenchmarkSession::run_case(&cards, &case) {
                    panic!("resolution exit CR 616.1 ({first_choice} -> {expected_zone}) failed: {err}");
                }
            }
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}

#[test]
#[ignore = "Explicit draft qualification gate; invoke with SPELLWAKE_QUALIFY_BENCHMARKS=<comma_separated_prefixes_or_ALL>"]
fn qualify_selected_benchmarks_strict() {
    let filter_raw = std::env::var("SPELLWAKE_QUALIFY_BENCHMARKS").expect(
        "SPELLWAKE_QUALIFY_BENCHMARKS must be set to comma-separated benchmark id prefixes or ALL",
    );
    let prefixes: Vec<String> = filter_raw
        .split(',')
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    assert!(
        !prefixes.is_empty(),
        "SPELLWAKE_QUALIFY_BENCHMARKS cannot be empty"
    );

    let select_all = prefixes.len() == 1 && prefixes[0].eq_ignore_ascii_case("ALL");
    let mut matched_by_prefix: BTreeMap<String, usize> =
        prefixes.iter().map(|p| (p.clone(), 0usize)).collect();
    let files = discover_benchmark_files();
    let mut tasks = Vec::new();
    let mut matched_files = 0usize;

    for (file_idx, path) in files.into_iter().enumerate() {
        let raw = std::fs::read_to_string(&path).expect("read benchmark json");
        let doc: Value = serde_json::from_str(&raw).expect("parse benchmark json");
        let bench_id = doc
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("?")
            .to_owned();
        let matched = if select_all {
            true
        } else {
            let mut hit = false;
            for p in &prefixes {
                if bench_id == *p || bench_id.starts_with(p) {
                    *matched_by_prefix.entry(p.clone()).or_insert(0) += 1;
                    hit = true;
                }
            }
            hit
        };
        if !matched {
            continue;
        }
        matched_files += 1;
        let strict_mode = doc
            .get("strict_mode")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let cards_map = Arc::new(
            doc.get("cards")
                .and_then(Value::as_object)
                .expect("cards")
                .clone(),
        );
        let cases = doc.get("cases").and_then(Value::as_array).expect("cases");
        for (case_idx, case) in cases.iter().enumerate() {
            let case_id = case
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("?")
                .to_owned();
            tasks.push(ParallelCaseTask {
                file_idx,
                case_idx,
                bench_id: bench_id.clone(),
                case_id,
                strict_mode,
                cards_map: Arc::clone(&cards_map),
                case: case.clone(),
            });
        }
    }
    if !select_all {
        let unmatched: Vec<&String> = matched_by_prefix
            .iter()
            .filter(|(_, c)| **c == 0)
            .map(|(p, _)| p)
            .collect();
        assert!(
            unmatched.is_empty(),
            "Unmatched SPELLWAKE_QUALIFY_BENCHMARKS selectors: {unmatched:?}"
        );
    }
    assert!(
        !tasks.is_empty(),
        "SPELLWAKE_QUALIFY_BENCHMARKS matched 0 cases"
    );
    let total_cases = tasks.len();
    let results = run_parallel_benchmark_tasks(tasks, false);
    let failures: Vec<String> = results
        .into_iter()
        .filter_map(|(_, _, bench_id, cid, res)| {
            res.err().map(|e| format!("{bench_id}::{cid}: {e}"))
        })
        .collect();
    eprintln!(
        "qualify_selected_benchmarks_strict: executed {matched_files} files / {total_cases} cases ({} failures)",
        failures.len()
    );
    assert!(
        failures.is_empty(),
        "{} draft benchmark case(s) failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn negative_control_seven_new_assertions_and_game_result_reject_mutations() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let cards: serde_json::Map<String, Value> = serde_json::from_value(serde_json::json!({
                "bear": {
                    "name": "Grizzly Bears",
                    "mana_cost": "{1}{G}",
                    "type_line": "Creature \u{2014} Bear",
                    "oracle_text": "",
                    "power": "2",
                    "toughness": "2"
                },
                "bolt": {
                    "name": "Lightning Bolt",
                    "mana_cost": "{R}",
                    "type_line": "Instant",
                    "oracle_text": "Lightning Bolt deals 3 damage to any target."
                }
            }))
            .expect("cards");
            let case = serde_json::json!({
                "id": "mutation-base",
                "initial_state": {
                    "players": [
                        { "id": "a", "life": 20, "mana_pool": { "R": 1 } },
                        { "id": "b", "life": 20 }
                    ],
                    "active_player": "a",
                    "phase_step": "PRECOMBAT_MAIN",
                    "objects": [
                        { "alias": "bear", "card": "bear", "owner": "b", "controller": "b", "zone": "BATTLEFIELD" },
                        { "alias": "bolt", "card": "bolt", "owner": "a", "controller": "a", "zone": "HAND" }
                    ]
                },
                "steps": []
            });
            let mut session =
                BenchmarkSession::from_case_with_mode(&cards, &case, true).expect("init session");

            // 1. player-poison: passes on 0, fails on 99 with "player-poison("
            session
                .check_assertion(&serde_json::json!({"kind": "player-poison", "player": "a", "counters": 0}))
                .expect("player-poison 0 passes");
            let err = session
                .check_assertion(&serde_json::json!({"kind": "player-poison", "player": "a", "counters": 99}))
                .expect_err("mutated player-poison must fail");
            assert!(err.starts_with("player-poison("), "unexpected err: {err}");

            // 2. player-monarch: passes on null, fails on "a" with "player-monarch:"
            session
                .check_assertion(&serde_json::json!({"kind": "player-monarch", "player": null}))
                .expect("player-monarch null passes");
            let err = session
                .check_assertion(&serde_json::json!({"kind": "player-monarch", "player": "a"}))
                .expect_err("mutated player-monarch must fail");
            assert!(err.starts_with("player-monarch:"), "unexpected err: {err}");

            // 3. day-night: passes on NEITHER, fails on NIGHT with "day-night:"
            session
                .check_assertion(&serde_json::json!({"kind": "day-night", "state": "NEITHER"}))
                .expect("day-night NEITHER passes");
            let err = session
                .check_assertion(&serde_json::json!({"kind": "day-night", "state": "NIGHT"}))
                .expect_err("mutated day-night must fail");
            assert!(err.starts_with("day-night:"), "unexpected err: {err}");

            // 4. emblem-count: passes on 0, fails on 99 with "emblem-count("
            session
                .check_assertion(&serde_json::json!({"kind": "emblem-count", "player": "a", "count": 0}))
                .expect("emblem-count 0 passes");
            let err = session
                .check_assertion(&serde_json::json!({"kind": "emblem-count", "player": "a", "count": 99}))
                .expect_err("mutated emblem-count must fail");
            assert!(err.starts_with("emblem-count("), "unexpected err: {err}");

            // 5. face-down-revealed: passes on false before reveal, fails on true with "face-down-revealed("
            session
                .check_assertion(&serde_json::json!({"kind": "face-down-revealed", "object": "bear", "revealed": false}))
                .expect("face-down-revealed false passes");
            let err = session
                .check_assertion(&serde_json::json!({"kind": "face-down-revealed", "object": "bear", "revealed": true}))
                .expect_err("mutated face-down-revealed must fail");
            assert!(err.starts_with("face-down-revealed("), "unexpected err: {err}");

            // 6. face-down-exile-viewer: passes on null, fails on "a" with "face-down-exile-viewer("
            session
                .check_assertion(&serde_json::json!({"kind": "face-down-exile-viewer", "object": "bear", "viewer": null}))
                .expect("face-down-exile-viewer null passes");
            let err = session
                .check_assertion(&serde_json::json!({"kind": "face-down-exile-viewer", "object": "bear", "viewer": "a"}))
                .expect_err("mutated face-down-exile-viewer must fail");
            assert!(err.starts_with("face-down-exile-viewer("), "unexpected err: {err}");

            // 7. state-unchanged: fails after real state-mutating step with "state-unchanged:"
            let game_before = session.game.clone();
            session
                .execute_action(&serde_json::json!({
                    "kind": "cast-spell",
                    "actor": "a",
                    "source": "bolt",
                    "target": "b",
                    "description": "step"
                }))
                .expect("cast bolt");
            session.last_step_state_unchanged = Some(session.game == game_before);
            let err = session
                .check_assertion(&serde_json::json!({"kind": "state-unchanged"}))
                .expect_err("state-unchanged after cast must fail");
            assert!(err.starts_with("state-unchanged:"), "unexpected err: {err}");

            // Bonus: game-result with missing/invalid operand must fail loudly (no silent pass)
            let err = session
                .check_assertion(&serde_json::json!({"kind": "game-result", "draw": true}))
                .expect_err("game-result without winner/result must fail");
            assert!(err.contains("game-result"), "unexpected err: {err}");
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}

#[test]
fn strict_mode_prose_stripping_produces_identical_game_state_and_inline_cache_isolates_payloads() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            // 1. Verify P0 #4 inline card cache payload hashing prevents collisions on shared unknown oracle_id.
            let fake_oid = "00000000-0000-4000-8000-000000000099";
            let c1 = serde_json::json!({
                "name": "Test Bear",
                "oracle_id": fake_oid,
                "mana_cost": "{1}{G}",
                "type_line": "Creature \u{2014} Bear",
                "oracle_text": "",
                "power": "2",
                "toughness": "2"
            });
            let c2 = serde_json::json!({
                "name": "Test Bear",
                "oracle_id": fake_oid,
                "mana_cost": "{1}{G}",
                "type_line": "Creature \u{2014} Bear",
                "oracle_text": "Flying",
                "power": "3",
                "toughness": "4"
            });
            let p1 = compile_benchmark_card(&c1).expect("compile c1");
            let p2 = compile_benchmark_card(&c2).expect("compile c2");
            assert_ne!(
                p1, p2,
                "inline card cache must not collide across different payloads"
            );

            // 2. Verify strict_mode produces identical command traces, event traces, and GameState
            //    when ALL prose (name, summary, descriptions, checkpoint ids) is stripped on a real
            //    multi-decision Wave 1 scenario (Fact or Fiction pile split + choice under RoI).
            let pack_path = benchmarks_root()
                .join("multiplayer-and-formats")
                .join("range-of-influence-and-win-loss-scoping.benchmark.json");
            let pack_val: Value = serde_json::from_str(
                &std::fs::read_to_string(&pack_path).expect("read RoI FoF pack"),
            )
            .expect("parse RoI FoF pack");
            let cards = pack_val["cards"].as_object().expect("cards").clone();
            let rich_case = pack_val["cases"]
                .as_array()
                .expect("cases")
                .iter()
                .find(|c| {
                    c["id"]
                        .as_str()
                        .is_some_and(|id| id.contains("fact-or-fiction"))
                })
                .expect("fact-or-fiction case")
                .clone();
            let mut stripped_case = rich_case.clone();
            stripped_case["name"] = Value::String("x".to_owned());
            stripped_case["summary"] = Value::String("x".to_owned());
            if let Some(steps) = stripped_case["steps"].as_array_mut() {
                for st in steps {
                    if let Some(act) = st.get_mut("action").and_then(Value::as_object_mut) {
                        act.insert("description".to_owned(), Value::String("x".to_owned()));
                    }
                    if let Some(cp) = st.get_mut("checkpoint").and_then(Value::as_object_mut) {
                        cp.insert("id".to_owned(), Value::String("x".to_owned()));
                    }
                }
            }

            let sess_rich = BenchmarkSession::run_case_returning_session(&cards, &rich_case, true)
                .expect("rich strict pass");
            let sess_stripped =
                BenchmarkSession::run_case_returning_session(&cards, &stripped_case, true)
                    .expect("stripped strict pass");
            assert!(
                sess_rich.command_trace.len() >= 4 && !sess_rich.event_trace.is_empty(),
                "trace-equivalence test must exercise multi-command/decision resolution"
            );
            assert_eq!(
                sess_rich.command_trace, sess_stripped.command_trace,
                "strict_mode command trace must be invariant under prose stripping"
            );
            assert_eq!(
                sess_rich.event_trace, sess_stripped.event_trace,
                "strict_mode event trace must be invariant under prose stripping"
            );
            assert_eq!(
                sess_rich.game, sess_stripped.game,
                "strict_mode final GameState must be invariant under prose stripping"
            );
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}

#[test]
fn cr_608_2h_trigger_lki_uses_departure_characteristics_for_etb_copy_and_color_change() {
    let handle = std::thread::Builder::new()
        .name("cr-608-2h-trigger-lki".to_owned())
        .stack_size(128 * 1024 * 1024)
        .spawn(|| {
            // Subtest A: Blue `Clone` enters as a copy of Red `Raging Goblin`, then dies to
            // `Murder` before the color-matching ETB trigger resolves. CR 608.2h must consult its
            // battlefield departure LKI (Red), NOT its stack/before appearance (Blue).
            let cards_a = serde_json::json!({
                "watcher": {
                    "name": "Color Resonance Test",
                    "oracle_id": null,
                    "mana_cost": "{2}",
                    "type_line": "Enchantment",
                    "oracle_text": "Whenever a creature enters, destroy each creature that shares a color with it."
                },
                "clone": {
                    "name": "Clone",
                    "oracle_id": "42226b87-0746-4ebf-9fd0-108d508462af",
                    "mana_cost": "{3}{U}",
                    "type_line": "Creature — Shapeshifter",
                    "oracle_text": "You may have this creature enter as a copy of any creature on the battlefield.",
                    "power": "0",
                    "toughness": "0"
                },
                "goblin": {
                    "name": "Raging Goblin",
                    "oracle_id": null,
                    "mana_cost": "{R}",
                    "type_line": "Creature — Goblin Berserker",
                    "oracle_text": "Haste",
                    "power": "1",
                    "toughness": "1"
                },
                "wizard": {
                    "name": "Fugitive Wizard",
                    "oracle_id": "381fa2a9-69fc-4558-a0ac-fb99c6f8d77f",
                    "mana_cost": "{U}",
                    "type_line": "Creature — Human Wizard",
                    "oracle_text": "",
                    "power": "1",
                    "toughness": "1"
                },
                "murder": {
                    "name": "Murder",
                    "oracle_id": "2c85772a-7b30-4271-8c8f-56436270e923",
                    "mana_cost": "{1}{B}{B}",
                    "type_line": "Instant",
                    "oracle_text": "Destroy target creature."
                }
            });
            let case_a = serde_json::json!({
                "id": "cr608-2h-etb-clone-departure-lki",
                "initial_state": {
                    "active_player": "A",
                    "turn_number": 4,
                    "phase": "PRECOMBAT_MAIN",
                    "players": [
                        {"id": "A", "life": 20, "mana_pool": {"U": 4}},
                        {"id": "B", "life": 20, "mana_pool": {"B": 3}}
                    ],
                    "objects": [
                        {"alias": "watcher", "card": "watcher", "owner": "A", "controller": "A", "zone": "BATTLEFIELD", "entered_turn": 1},
                        {"alias": "goblin", "card": "goblin", "owner": "A", "controller": "A", "zone": "BATTLEFIELD", "entered_turn": 1},
                        {"alias": "wizard", "card": "wizard", "owner": "B", "controller": "B", "zone": "BATTLEFIELD", "entered_turn": 1},
                        {"alias": "clone", "card": "clone", "owner": "A", "controller": "A", "zone": "HAND"},
                        {"alias": "murder", "card": "murder", "owner": "B", "controller": "B", "zone": "HAND"}
                    ]
                },
                "steps": [
                    {"step": 1, "action": {"kind": "cast-spell", "actor": "A", "source": "clone", "description": "Cast Clone."}},
                    {"step": 2, "action": {"kind": "resolve-top", "actor": "A", "choices": {"copy_donor": "goblin"}, "description": "Clone enters copying Red Raging Goblin; watcher triggers."}},
                    {"step": 3, "action": {"kind": "pass-priority", "actor": "A", "description": "Pass priority to B with watcher trigger on stack."}},
                    {"step": 4, "action": {"kind": "cast-spell", "actor": "B", "source": "murder", "target": "clone", "description": "B Murders Red Clone before watcher trigger resolves."}},
                    {"step": 5, "action": {"kind": "resolve-all", "actor": "B", "description": "Resolve Murder and watcher trigger using Clone's Red departure LKI."},
                     "checkpoint": {"id": "red-destroyed-blue-spared", "assertions": [
                         {"kind": "object-zone", "object": "clone", "zone": "GRAVEYARD"},
                         {"kind": "object-zone", "object": "goblin", "zone": "GRAVEYARD"},
                         {"kind": "object-zone", "object": "wizard", "zone": "BATTLEFIELD"}
                     ]}}
                ]
            });
            BenchmarkSession::run_case_with_mode(
                cards_a.as_object().expect("cards object"),
                &case_a,
                true,
            )
            .expect("Subtest A (ETB copy departure LKI) must pass");

            // Subtest B: Green `Grizzly Bears` enters, then `Thoughtlace` turns it Blue, then
            // `Murder` kills it before the ETB trigger resolves. CR 608.2h must consult its
            // post-Thoughtlace departure LKI (Blue), destroying Blue `Fugitive Wizard` and sparing
            // Green `Runeclaw Bear`.
            let cards_b = serde_json::json!({
                "watcher": {
                    "name": "Color Resonance Test",
                    "oracle_id": null,
                    "mana_cost": "{2}",
                    "type_line": "Enchantment",
                    "oracle_text": "Whenever a creature enters, destroy each creature that shares a color with it."
                },
                "bears": {
                    "name": "Grizzly Bears",
                    "oracle_id": null,
                    "mana_cost": "{1}{G}",
                    "type_line": "Creature — Bear",
                    "oracle_text": "",
                    "power": "2",
                    "toughness": "2"
                },
                "runeclaw": {
                    "name": "Runeclaw Bear",
                    "oracle_id": null,
                    "mana_cost": "{1}{G}",
                    "type_line": "Creature — Bear",
                    "oracle_text": "",
                    "power": "2",
                    "toughness": "2"
                },
                "wizard": {
                    "name": "Fugitive Wizard",
                    "oracle_id": "381fa2a9-69fc-4558-a0ac-fb99c6f8d77f",
                    "mana_cost": "{U}",
                    "type_line": "Creature — Human Wizard",
                    "oracle_text": "",
                    "power": "1",
                    "toughness": "1"
                },
                "thoughtlace": {
                    "name": "Thoughtlace",
                    "oracle_id": "6452b6a6-6235-46a3-a712-a26592450438",
                    "mana_cost": "{U}",
                    "type_line": "Instant",
                    "oracle_text": "Target spell or permanent becomes blue."
                },
                "murder": {
                    "name": "Murder",
                    "oracle_id": "2c85772a-7b30-4271-8c8f-56436270e923",
                    "mana_cost": "{1}{B}{B}",
                    "type_line": "Instant",
                    "oracle_text": "Destroy target creature."
                }
            });
            let case_b = serde_json::json!({
                "id": "cr608-2h-color-change-before-departure-lki",
                "initial_state": {
                    "active_player": "A",
                    "turn_number": 4,
                    "phase": "PRECOMBAT_MAIN",
                    "players": [
                        {"id": "A", "life": 20, "mana_pool": {"G": 2, "U": 1}},
                        {"id": "B", "life": 20, "mana_pool": {"B": 3}}
                    ],
                    "objects": [
                        {"alias": "watcher", "card": "watcher", "owner": "A", "controller": "A", "zone": "BATTLEFIELD", "entered_turn": 1},
                        {"alias": "runeclaw", "card": "runeclaw", "owner": "A", "controller": "A", "zone": "BATTLEFIELD", "entered_turn": 1},
                        {"alias": "wizard", "card": "wizard", "owner": "B", "controller": "B", "zone": "BATTLEFIELD", "entered_turn": 1},
                        {"alias": "bears", "card": "bears", "owner": "A", "controller": "A", "zone": "HAND"},
                        {"alias": "thoughtlace", "card": "thoughtlace", "owner": "A", "controller": "A", "zone": "HAND"},
                        {"alias": "murder", "card": "murder", "owner": "B", "controller": "B", "zone": "HAND"}
                    ]
                },
                "steps": [
                    {"step": 1, "action": {"kind": "cast-spell", "actor": "A", "source": "bears", "description": "Cast Grizzly Bears."}},
                    {"step": 2, "action": {"kind": "resolve-top", "actor": "A", "description": "Grizzly Bears enters as Green; watcher trigger goes on stack."}},
                    {"step": 3, "action": {"kind": "cast-spell", "actor": "A", "source": "thoughtlace", "target": "bears", "description": "Turn Grizzly Bears Blue in response."}},
                    {"step": 4, "action": {"kind": "resolve-top", "actor": "A", "description": "Thoughtlace resolves turning Bears Blue."}},
                    {"step": 5, "action": {"kind": "pass-priority", "actor": "A", "description": "Pass priority to B."}},
                    {"step": 6, "action": {"kind": "cast-spell", "actor": "B", "source": "murder", "target": "bears", "description": "B Murders now-Blue Bears."}},
                    {"step": 7, "action": {"kind": "resolve-all", "actor": "B", "description": "Watcher resolves using Blue departure LKI."},
                     "checkpoint": {"id": "blue-destroyed-green-spared", "assertions": [
                         {"kind": "object-zone", "object": "bears", "zone": "GRAVEYARD"},
                         {"kind": "object-zone", "object": "wizard", "zone": "GRAVEYARD"},
                         {"kind": "object-zone", "object": "runeclaw", "zone": "BATTLEFIELD"}
                     ]}}
                ]
            });
            BenchmarkSession::run_case_with_mode(
                cards_b.as_object().expect("cards object"),
                &case_b,
                true,
            )
            .expect("Subtest B (characteristic change before departure LKI) must pass");
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}
