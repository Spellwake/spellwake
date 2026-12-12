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
    attachment::AttachmentKind,
    characteristics::{Color, EvaluatedCharacteristics, KeywordAbility, ObjectCharacteristics},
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
    land::{CardNameIndex, EntryChoice, EntryTap, LandType},
    mana::{
        CastMode, CastResource, CastingPayment, FloatingMana, HybridAlternative, HybridSide,
        ManaCost, ManaPayment, ManaSpend, ManaType,
    },
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    occurrence::{RulesOccurrence, RulesRecord, ZoneReason},
    priority::{PriorityPhase, SeatId},
    program::{
        BodyTarget, CardType, CounterTriggerKind, PlaneswalkerSubtype, Program, ProgramKind,
        SplitHalf, TriggerEvent,
    },
    setup::{GameSeed, StartingLife},
    shuffle::EntropyTape,
    stack_window::{StackKind, WindowPhase},
    targets::TargetRef,
    toolbox::{PromptChoiceReply, ResolvedPromptDomain},
    turn::{Step, TurnStart},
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

fn compile_benchmark_card(card_val: &Value) -> Result<Program, String> {
    let vocab = benchmark_vocab();
    let oid = card_val.get("oracle_id").and_then(Value::as_str);
    let requested_name = card_val.get("name").and_then(Value::as_str).unwrap_or("");
    let cache_key = if let Some(oid) = oid {
        format!("oid:{oid}:{requested_name}")
    } else {
        format!(
            "inline:{}:{}:{}",
            card_val.get("name").and_then(Value::as_str).unwrap_or(""),
            card_val
                .get("type_line")
                .and_then(Value::as_str)
                .unwrap_or(""),
            card_val
                .get("oracle_text")
                .and_then(Value::as_str)
                .unwrap_or("")
        )
    };
    if let Ok(guard) = compiled_program_cache().lock()
        && let Some(cached) = guard.get(&cache_key)
    {
        return cached.clone();
    }

    let mut input: CustomCardCompileInput = if let Some(oid) = oid
        && let Some(pinned) = oracle_faces_catalog().get(oid)
    {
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
                loyalty: None,
                defense: None,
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

fn parse_step(phase: &str) -> Result<Step, String> {
    match phase {
        "UNTAP" => Ok(Step::Untap),
        "UPKEEP" => Ok(Step::Upkeep),
        "DRAW" => Ok(Step::Draw),
        "PRECOMBAT_MAIN" | "MAIN1" | "MAIN" => Ok(Step::PrecombatMain),
        "BEGIN_COMBAT" | "BEGINNING_OF_COMBAT" | "COMBAT_BEGIN" => Ok(Step::BeginningCombat),
        "DECLARE_ATTACKERS" | "COMBAT_DECLARE_ATTACKERS" => Ok(Step::DeclareAttackers),
        "DECLARE_BLOCKERS" | "COMBAT_DECLARE_BLOCKERS" => Ok(Step::DeclareBlockers),
        "COMBAT_DAMAGE" | "FIRST_STRIKE_COMBAT_DAMAGE" => Ok(Step::CombatDamage),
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

fn parse_x_from_text(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    for i in 0..bytes.len() {
        if (bytes[i] == b'X' || bytes[i] == b'x')
            && i + 1 < bytes.len()
            && bytes[i + 1] == b'='
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric())
        {
            let mut j = i + 2;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 2
                && let Ok(val) = text[i + 2..j].parse::<i64>()
            {
                return Some(val);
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
    description: String,
    target: Option<String>,
    targets: Vec<String>,
    order: Vec<String>,
    search_choice: Option<String>,
    sacrifice: Option<String>,
    _ability: Option<String>,
}

impl StepHint {
    fn from_action(action: &Value) -> Self {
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
        let sacrifice = action.get("sacrifice").and_then(|v| {
            v.as_str().map(str::to_owned).or_else(|| {
                v.as_array()
                    .and_then(|a| a.first())
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
        });
        Self {
            description: action
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned(),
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
            sacrifice,
            _ability: action
                .get("ability")
                .and_then(Value::as_str)
                .map(str::to_owned),
        }
    }

    fn all_target_aliases(&self) -> Vec<&str> {
        let mut out = Vec::new();
        if let Some(t) = &self.target {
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
    damage_assigned: Vec<(CardId, String, i64)>,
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
}

impl BenchmarkSession {
    fn from_case(cards_map: &serde_json::Map<String, Value>, case: &Value) -> Result<Self, String> {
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
        let mut mana = Vec::new();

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
            starting_life.push(StartingLife {
                player: seat,
                total: life.into(),
            });
            if let Some(pool) = p.get("mana_pool").and_then(Value::as_object) {
                for (sym, amt_val) in pool {
                    let amt = amt_val.as_i64().unwrap_or(0);
                    if amt > 0 {
                        let mt = parse_mana_type(sym).unwrap_or(ManaType::Colourless);
                        mana.push(FloatingMana {
                            player: seat,
                            mana_type: mt,
                            amount: amt.into(),
                        });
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

        let mut aliases = BTreeMap::new();
        let mut card_aliases = BTreeMap::new();
        let mut card_names = BTreeMap::new();
        let mut programs = BTreeMap::new();
        let mut seed_cards = Vec::new();
        let mut battlefield_entries: Vec<(i64, usize, CardId)> = Vec::new();
        let mut library_entries: Vec<(SeatId, i64, usize, SeedCard)> = Vec::new();

        struct PostSeed {
            card: CardId,
            tapped: bool,
            face_down: bool,
            attached_to: Option<String>,
            counters: BTreeMap<String, i64>,
            on_battlefield: bool,
        }
        let mut post_seeds = Vec::new();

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
            let program = compile_benchmark_card(card_spec)?;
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

            let mut counters_map = BTreeMap::new();
            if let Some(cobj) = obj.get("counters").and_then(Value::as_object) {
                for (k, v) in cobj {
                    if let Some(n) = v.as_i64() {
                        counters_map.insert(k.clone(), n);
                    }
                }
            }
            post_seeds.push(PostSeed {
                card: cid,
                tapped: obj.get("tapped").and_then(Value::as_bool).unwrap_or(false),
                face_down: obj
                    .get("face_down")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                attached_to: obj
                    .get("attached_to")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                counters: counters_map,
                on_battlefield: zone_str == "BATTLEFIELD",
            });

            match zone_str {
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
                "STACK" => {
                    return Err("unsupported initial_state zone STACK".to_owned());
                }
                other => return Err(format!("unknown initial_state zone '{other}'")),
            }
        }

        library_entries.sort_by_key(|(owner, lib_idx, orig, _)| (*owner, *lib_idx, *orig));
        for (_, _, _, sc) in library_entries {
            seed_cards.push(sc);
        }

        let case_json = case.to_string();
        let checks_deck_loss =
            case_json.contains("\"game-result\"") || case_json.contains("\"library-order\"");
        if !checks_deck_loss {
            for (s_idx, &seat) in seats.iter().enumerate() {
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

        let mut post_seed_err: Option<String> = None;
        let cand = GameState::initialize_scheduled_with_setup(
            GameId(9200),
            context,
            seed,
            TurnStart {
                number: turn_number,
                step,
            },
            |game| {
                // Pre-existing battlefield permanents in mid-game benchmark snapshots have been
                // controlled since their controller's most recent turn start (no spurious
                // summoning sickness).
                for &seat in &seats {
                    game.seed_turn_start_control(seat)?;
                }
                for ps in &post_seeds {
                    if !ps.on_battlefield {
                        continue;
                    }
                    let Some(oid) = game.execution().window().cards().current_identity(ps.card)
                    else {
                        continue;
                    };
                    if ps.tapped {
                        game.seed_permanent_tapped(oid, true)?;
                    }
                    if ps.face_down {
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
                    if let Some(host_alias) = &ps.attached_to {
                        if let Some(&host_card) = aliases.get(host_alias)
                            && let Some(host_oid) = game
                                .execution()
                                .window()
                                .cards()
                                .current_identity(host_card)
                        {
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
                }
                Ok(())
            },
        )
        .map_err(|e| format!("initialize_scheduled failed: {e:?}"))?;
        if let Some(err) = post_seed_err {
            return Err(err);
        }
        let game = cand
            .into_state()
            .with_entropy(EntropyTape::new(vec![0x1234_5678_9abc_def0; 256]));

        let mut seen_object_cards = BTreeMap::new();
        for o in game.execution().window().cards().iter() {
            if let Some(c) = o.card_id() {
                seen_object_cards.insert(o.id(), c);
            }
        }
        Ok(Self {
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
            triggers_fired: BTreeMap::new(),
            damage_assigned: Vec::new(),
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
        })
    }

    fn object_of(&self, alias: &str) -> Result<&GameObject, String> {
        let &card = self
            .aliases
            .get(alias)
            .ok_or_else(|| format!("unknown object alias '{alias}'"))?;
        let cards = self.game.execution().window().cards();
        let oid = cards
            .current_identity(card)
            .ok_or_else(|| format!("card '{alias}' has no current identity"))?;
        cards
            .get(oid)
            .ok_or_else(|| format!("object '{alias}' not found"))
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
        self.game
            .execution()
            .window()
            .cards()
            .get(oid)
            .and_then(GameObject::card_id)
            .and_then(|c| self.card_names.get(&c).cloned())
    }

    fn resolve_target(&self, name: &str) -> Result<TargetRef, String> {
        if let Some(&seat) = self.players.get(name) {
            return Ok(TargetRef::Player(seat));
        }
        // Handle stack ability target syntax like "animate_dead:etb-reanimate"
        if let Some((alias, _suffix)) = name.split_once(':')
            && let Some(&cid) = self.aliases.get(alias)
        {
            for entry in self.game.execution().window().entries().iter().rev() {
                let matches_entry = match entry.kind() {
                    StackKind::ActivatedAbility { source }
                    | StackKind::TriggeredAbility { source } => source.card_id() == Some(cid),
                    StackKind::CardSpell(id) => {
                        self.game
                            .execution()
                            .window()
                            .cards()
                            .get(*id)
                            .and_then(GameObject::card_id)
                            == Some(cid)
                    }
                    _ => false,
                };
                if matches_entry {
                    return Ok(TargetRef::Stack(entry.id()));
                }
            }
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
            if let DrawEvent::Drawn { player, .. } = ev {
                *self.cards_drawn.entry(*player).or_insert(0) += 1;
            }
        }
        let cards = cand.state().execution().window().cards();
        for tt in cand.turn_transitions() {
            if self.turn_order_seen.last() != Some(&tt.active_after) {
                self.turn_order_seen.push(tt.active_after);
            }
        }
        for rec in &cand.rules_journal().records {
            match rec {
                RulesRecord::TriggerDiscovered(wait) => {
                    if let Some(cid) = wait.source.object.card_id() {
                        *self.triggers_fired.entry(cid).or_insert(0) += 1;
                    }
                }
                RulesRecord::Event(ev) => {
                    for occ in &ev.occurrences {
                        match &occ.value {
                            RulesOccurrence::ZoneChange(change)
                                if matches!(change.reason, ZoneReason::StateBased(_)) =>
                            {
                                if let Some(cid) = change.before.object.card_id() {
                                    self.sba_sacrificed.insert(cid);
                                }
                            }
                            RulesOccurrence::DamageDealt { damage, .. } => {
                                if let spellwake_engine::damage::DamageSourceId::Object(src_oid) =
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
        let cand = self
            .game
            .advance(GameInput {
                basis: self.game.basis().clone(),
                actor,
                command,
            })
            .map_err(|e| format!("{e:?}"))?;
        self.observe_candidate(&cand);
        self.game = cand.into_state();
        Ok(())
    }

    fn pass_priority(&mut self) -> Result<(), String> {
        let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            self.game.execution().window().phase()
        else {
            return Err(format!(
                "expected priority, got {:?}, pending={:?}",
                self.game.execution().window().phase(),
                self.game.pending_decision().map(|d| d.frame().clone())
            ));
        };
        self.try_advance(holder, GameCommand::Pass)
    }

    fn pass_until_actor_has_priority(&mut self, actor: SeatId) -> Result<(), String> {
        for _ in 0..24 {
            if self.game.pending_decision().is_some() {
                self.handle_pending_decision(None)?;
                continue;
            }
            if let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                self.game.execution().window().phase()
            {
                if holder == actor {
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
        for mt in [
            ManaType::Colourless,
            ManaType::White,
            ManaType::Blue,
            ManaType::Black,
            ManaType::Red,
            ManaType::Green,
        ] {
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
            && text_lower.contains(&name.to_ascii_lowercase())
        {
            return true;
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
        // 2. Description substring match
        let desc_low = h.description.to_ascii_lowercase();
        if !desc_low.is_empty()
            && let Some(&found) = domain
                .iter()
                .find(|&&id| self.object_matches_hint(id, &desc_low))
        {
            return Some(found);
        }
        None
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
            for &tr in domain {
                match tr {
                    TargetRef::Object(oid) if self.object_matches_hint(oid, &desc_low) => {
                        return Some(tr);
                    }
                    TargetRef::Player(s) => {
                        if let Some(pname) = self.seat_names.get(&s)
                            && desc_low.contains(&format!("player {}", pname.to_ascii_lowercase()))
                        {
                            return Some(tr);
                        }
                    }
                    _ => {}
                }
            }
        }
        None
    }

    fn pick_entry_choice(
        &self,
        rule: EntryTap,
        chooser: SeatId,
        eligible_reveals: &[ObjectId],
        card_names: &[spellwake_contracts::names::EnglishCardName],
        hint: Option<&StepHint>,
    ) -> EntryChoice {
        let desc_low = hint
            .map(|h| h.description.to_ascii_lowercase())
            .unwrap_or_default();
        match rule {
            EntryTap::ReadAhead { final_chapter } => {
                let mut ch = 1u8;
                if desc_low.contains("chapter 3") || desc_low.contains("chapter iii") {
                    ch = 3.min(final_chapter);
                } else if desc_low.contains("chapter 2") || desc_low.contains("chapter ii") {
                    ch = 2.min(final_chapter);
                }
                EntryChoice::Chapter(ch.max(1))
            }
            EntryTap::AlwaysChooseColor | EntryTap::ChooseColor => {
                let color = if desc_low.contains("white") {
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
                };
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
                let idx = card_names
                    .iter()
                    .position(|n| desc_low.contains(&n.as_str().to_ascii_lowercase()))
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
                    let idx = labels
                        .iter()
                        .position(|l| desc_low.contains(&l.to_ascii_lowercase()))
                        .unwrap_or(0);
                    EntryChoice::OptionIndex(idx as u8)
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
        let dec_id = pending.id();
        let desc_low = hint
            .map(|h| h.description.to_ascii_lowercase())
            .unwrap_or_default();

        let choice = match pending.frame() {
            RuleFrame::Checks(check) => match check {
                CheckDecision::GraveyardOrder(domain) => {
                    DecisionReply::OrderGraveyard(domain.domain().to_vec())
                }
                CheckDecision::CleanupDiscard(domain) | CheckDecision::CleanupSelect(domain) => {
                    let take = domain.required().min(domain.domain().len());
                    DecisionReply::Discard(domain.domain()[..take].to_vec())
                }
                CheckDecision::ReturnCommanders(domain) => {
                    if desc_low.contains("leave") || desc_low.contains("decline") {
                        DecisionReply::ReturnCommanders(vec![])
                    } else {
                        DecisionReply::ReturnCommanders(domain.domain().to_vec())
                    }
                }
                CheckDecision::Legend(frame) => {
                    let conflict = frame
                        .conflicts()
                        .first()
                        .ok_or_else(|| "empty LegendChoice conflicts".to_owned())?;
                    // Prefer explicitly named "keep <alias>"; otherwise keep the oldest permanent
                    // (smallest ObjectId / original non-clone permanent).
                    let explicit_keep = if desc_low.contains("keep ") {
                        self.pick_object_from_hint(conflict.domain(), hint)
                    } else {
                        None
                    };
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
                if let Some(h) = hint
                    && !h.order.is_empty()
                    && ordered.len() > 1
                {
                    // `hint.order` is top-to-bottom stack order; `OrderTriggers` expects
                    // bottom-to-top order (earlier in `hint.order` = later in `OrderTriggers`).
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
                        // Find best matching slot in `hint.order` (top-to-bottom).
                        for (idx, label) in h.order.iter().enumerate() {
                            let low = label.to_ascii_lowercase();
                            if !alias.is_empty() && !low.contains(&alias) {
                                continue;
                            }
                            let wants_gain = low.contains("gain");
                            let wants_drain = low.contains("drain") || low.contains("lose");
                            if wants_gain && is_gain_life && !is_lose_life {
                                return h.order.len() - idx;
                            }
                            if wants_drain && is_lose_life && !is_gain_life {
                                return h.order.len() - idx;
                            }
                        }
                        for (idx, label) in h.order.iter().enumerate() {
                            let low = label.to_ascii_lowercase();
                            if !alias.is_empty() && low.contains(&alias) {
                                return h.order.len() - idx;
                            }
                        }
                        0
                    };
                    ordered.sort_by_key(|&tid| rank_of(tid));
                }
                self.last_choice_accepted = Some(chooser);
                DecisionReply::OrderTriggers(ordered)
            }
            RuleFrame::TriggerTarget(frame) => {
                self.last_choice_accepted = Some(chooser);
                if let Some(modal) = frame.modal() {
                    let chosen_modes: Vec<CastMode> = modal
                        .modes
                        .iter()
                        .take(usize::from(modal.minimum.max(1)))
                        .map(|m| CastMode {
                            mode: m.index,
                            target: m.targets.first().copied(),
                            targets: Vec::new(),
                        })
                        .collect();
                    DecisionReply::TriggerModes(chosen_modes)
                } else if let Some(slots) = frame.target_slots() {
                    let mut slot_targets = Vec::new();
                    let hint_aliases = hint.map(StepHint::all_target_aliases).unwrap_or_default();
                    for (idx, slot) in slots.iter().enumerate() {
                        let mut picked = Vec::new();
                        if let Some(alias) = hint_aliases.get(idx)
                            && let Ok(tr) = self.resolve_target(alias)
                            && slot.targets.contains(&tr)
                        {
                            picked.push(tr);
                        }
                        if picked.is_empty() && slot.minimum > 0 {
                            for &tr in &slot.targets {
                                if picked.len() >= slot.minimum {
                                    break;
                                }
                                picked.push(tr);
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
                    for h in [hint, self.last_step_hint.as_ref()].into_iter().flatten() {
                        for alias in h.all_target_aliases() {
                            if let Ok(tr) = self.resolve_target(alias)
                                && frame.domain().contains(&tr)
                                && !picked.contains(&tr)
                                && picked.len() < max
                            {
                                picked.push(tr);
                            }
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
                    DecisionReply::TriggerPermanentTargets(picked)
                } else if let Some((min, max)) = frame.ordered_any_target_bounds() {
                    let mut picked = Vec::new();
                    if let Some(h) = hint {
                        for alias in h.all_target_aliases() {
                            if let Ok(tr) = self.resolve_target(alias)
                                && frame.domain().contains(&tr)
                                && !picked.contains(&tr)
                                && picked.len() < max
                            {
                                picked.push(tr);
                            }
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
                    DecisionReply::TriggerPermanentTargets(picked)
                } else {
                    let target = self
                        .pick_target_from_hint(frame.domain(), hint)
                        .or_else(|| frame.domain().first().copied())
                        .ok_or_else(|| "empty TriggerTargetChoice targets".to_owned())?;
                    DecisionReply::TriggerTarget(target)
                }
            }
            RuleFrame::OptionalEffect(frame) => {
                self.last_choice_accepted = Some(chooser);
                if let Some(offer) = frame.exile_cast() {
                    let decline = desc_low.contains("decline") || desc_low.contains("not cast");
                    if decline && frame.options().contains(&OptionalEffectChoice::Decline) {
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Decline)
                    } else {
                        let target = offer.targets.as_deref().and_then(|ts| {
                            self.pick_target_from_hint(ts, hint)
                                .or_else(|| ts.first().copied())
                        });
                        let cp = CastingPayment::default();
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
                } else if desc_low.contains("decline") || desc_low.contains("choose not to") {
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
            RuleFrame::EntryChoice(frame) => {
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
                        donors,
                        battlefield_donors,
                        ..
                    } => {
                        let decline = desc_low.contains("decline")
                            || desc_low.contains("not copy")
                            || desc_low.contains("enters as itself");
                        if decline && !donors.is_empty() {
                            DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(None))
                        } else if let Some(picked) = self.pick_object_from_hint(donors, hint) {
                            DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(Some(
                                picked,
                            )))
                        } else if let Some(&first) = donors.first() {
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
                    ZoneReplacementRequest::ConfirmOptional { .. } => {
                        let ans = if desc_low.contains("decline") || desc_low.contains("not apply")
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
                                DecisionReply::LibraryTop(LibraryTopReply::SearchSplit {
                                    battlefield: picked,
                                    hand: None,
                                })
                            } else if frame.is_hand_graveyard_search() {
                                DecisionReply::LibraryTop(LibraryTopReply::SearchHandGraveyard {
                                    hand: picked,
                                    graveyard: None,
                                })
                            } else if frame.is_battlefield_batch_search()
                                || frame.is_exile_batch_search()
                                || frame.is_bounded_batch_search()
                            {
                                DecisionReply::LibraryTop(LibraryTopReply::SearchBattlefield {
                                    selected_in_timestamp_order: picked.into_iter().collect(),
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
                if let Some(picked) = self.pick_object_from_hint(dom, hint) {
                    selected.push(picked);
                }
                for &oid in dom {
                    if selected.len() >= need {
                        break;
                    }
                    if !selected.contains(&oid) {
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
                let target = self
                    .pick_target_from_hint(frame.domain(), hint)
                    .or_else(|| frame.domain().first().copied())
                    .ok_or_else(|| "empty LinkedAuraChoice domain".to_owned())?;
                DecisionReply::LinkedAuraChoice(target)
            }
            RuleFrame::TokenAuraChoice(frame) => {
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
            RuleFrame::CopyTargets(_frame) => {
                self.last_choice_accepted = Some(chooser);
                if let Some(h) = hint
                    && let Some(t) = h.target.as_deref()
                    && let Ok(tr) = self.resolve_target(t)
                {
                    DecisionReply::CopyTargets(CopyTargetChoice::Change(tr))
                } else {
                    // Check description for "to <target>" (e.g. "redirects Krosan Grip from Memnite to Ornithopter"),
                    // selecting the earliest matching object/player immediately following " to ".
                    let after_to = desc_low.split(" to ").nth(1).unwrap_or(&desc_low);
                    let mut best: Option<(usize, TargetRef)> = None;
                    for (alias, &cid) in &self.aliases {
                        let alias_low = alias.to_ascii_lowercase();
                        let name_low = self
                            .card_names
                            .get(&cid)
                            .map(|s| s.to_ascii_lowercase())
                            .unwrap_or_default();
                        let pos_a = after_to.find(&alias_low);
                        let pos_n = if !name_low.is_empty() {
                            after_to.find(&name_low)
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
                            && best.is_none_or(|(bp, _)| p < bp)
                        {
                            best = Some((p, tr));
                        }
                    }
                    if let Some((_, tr)) = best {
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
                let idx = frame
                    .labels()
                    .iter()
                    .position(|l| desc_low.contains(&l.to_ascii_lowercase()))
                    .unwrap_or(0);
                DecisionReply::OptionIndex(idx as u8)
            }
            RuleFrame::PromptChoice(frame) => {
                self.last_choice_accepted = Some(chooser);
                let reply = match &frame.domain {
                    ResolvedPromptDomain::Objects {
                        candidates, min, ..
                    } => {
                        let mut sel = Vec::new();
                        if let Some(p) = self.pick_object_from_hint(candidates, hint) {
                            sel.push(p);
                        }
                        for &c in candidates {
                            if sel.len() >= *min {
                                break;
                            }
                            if !sel.contains(&c) {
                                sel.push(c);
                            }
                        }
                        PromptChoiceReply::Objects(sel)
                    }
                    ResolvedPromptDomain::Players {
                        candidates, min, ..
                    } => {
                        let need = usize::from(*min).min(candidates.len());
                        PromptChoiceReply::Players(candidates[..need].to_vec())
                    }
                    ResolvedPromptDomain::Options { labels, min, .. } => {
                        let idx = labels
                            .iter()
                            .position(|l| desc_low.contains(&l.to_ascii_lowercase()))
                            .unwrap_or(0) as u8;
                        let count = usize::from(*min).max(1);
                        PromptChoiceReply::Options(vec![idx; count])
                    }
                    ResolvedPromptDomain::Number { min, .. } => {
                        PromptChoiceReply::Number(min.clone())
                    }
                    ResolvedPromptDomain::Color { allowed } => {
                        PromptChoiceReply::Color(allowed.first().copied().unwrap_or(ManaType::Blue))
                    }
                    ResolvedPromptDomain::CardType { allowed } => PromptChoiceReply::CardType(
                        allowed.first().copied().unwrap_or(CardType::Creature),
                    ),
                    ResolvedPromptDomain::CreatureType { allowed } => {
                        let vocab = benchmark_vocab();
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
                        PromptChoiceReply::BasicLandType(
                            allowed.first().copied().unwrap_or(LandType::Island),
                        )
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
                    ResolvedPromptDomain::Text { .. } => {
                        PromptChoiceReply::Text("choice".to_owned())
                    }
                    ResolvedPromptDomain::Targets {
                        candidates, min, ..
                    } => {
                        let mut sel = Vec::new();
                        if let Some(t) = self.pick_target_from_hint(candidates, hint) {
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
                } else if let Ok(pay) = self.build_mana_payment(chooser, frame.cost()) {
                    DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(pay))
                } else {
                    DecisionReply::ResolutionPayment(ResolutionPaymentReply::Decline)
                }
            }
            RuleFrame::ManaColor(frame) => {
                let mt = frame
                    .colors()
                    .iter()
                    .next()
                    .copied()
                    .unwrap_or(ManaType::Blue);
                DecisionReply::ManaColor(mt)
            }
            RuleFrame::ResolutionManaColor(frame) => {
                if let Some((_, _, total)) = frame.split() {
                    DecisionReply::SplitMana(total.clone())
                } else {
                    let mt = frame
                        .colors()
                        .iter()
                        .next()
                        .copied()
                        .unwrap_or(ManaType::Blue);
                    DecisionReply::ManaColor(mt)
                }
            }
            RuleFrame::CreatureType(frame) => {
                let vocab = benchmark_vocab();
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
                if let Some(t) = self.pick_target_from_hint(&domain_vec, hint) {
                    picked.push(t);
                } else {
                    picked = domain_vec;
                }
                DecisionReply::Proliferate(picked)
            }
            RuleFrame::RevealedPiles(_) => DecisionReply::ChoosePile(0),
            RuleFrame::DrawReplacement(frame) => match &frame.domain {
                DrawReplacementDomain::Collector(seats) => DecisionReply::DrawReplacement(
                    DrawReplacementChoice::Collector(seats.first().copied().unwrap_or(chooser)),
                ),
                DrawReplacementDomain::LandKind => {
                    DecisionReply::DrawReplacement(DrawReplacementChoice::Draw)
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
            },
            RuleFrame::Mutation(_) => DecisionReply::MutateOnTop(
                !desc_low.contains("under") && !desc_low.contains("bottom"),
            ),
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
                DecisionReply::ReselectAttackDefender(frame.defenders().next())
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
            RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                DecisionReply::DeclareAttackers(vec![])
            }
            RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                DecisionReply::DeclareBlockers(vec![])
            }
            RuleFrame::Combat(CombatDecision::DamageAssignments(frame)) => {
                let mut all_assignments = Vec::new();
                for domain in frame.domains() {
                    let mut remaining = ri_i64(domain.power());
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
                let first = *frame
                    .sources()
                    .first()
                    .ok_or_else(|| "empty DamageSourceChoice".to_owned())?;
                self.last_choice_accepted = Some(chooser);
                DecisionReply::ChooseDamageSource(first)
            }
            other => {
                return Err(format!("unhandled pending decision: {other:?}"));
            }
        };
        self.try_advance(
            chooser,
            GameCommand::Reply {
                decision: dec_id,
                choice,
            },
        )?;
        Ok(true)
    }

    fn resolve_stack(&mut self, only_top: bool, hint: Option<&StepHint>) -> Result<(), String> {
        let top_entry_id = self
            .game
            .execution()
            .window()
            .entries()
            .last()
            .map(|e| e.id());
        if top_entry_id.is_none() {
            while self.game.pending_decision().is_some() {
                if !self.handle_pending_decision(hint)? {
                    break;
                }
            }
            return Ok(());
        }
        for _ in 0..128 {
            if self.game.outcome().is_some() {
                break;
            }
            if self.game.pending_decision().is_some() {
                self.handle_pending_decision(hint)?;
                continue;
            }
            let entries = self.game.execution().window().entries();
            if only_top {
                // Stop once the originally-top entry has left the stack and all resulting
                // trigger-stacking decisions have been resolved.
                if !entries.iter().any(|e| Some(e.id()) == top_entry_id) {
                    break;
                }
            } else if entries.is_empty() {
                break;
            }
            self.pass_priority()?;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn build_cast_command(
        &self,
        prog: &Program,
        spell_obj: ObjectId,
        targets: &[TargetRef],
        chosen_x: Option<i64>,
        payment_opt: Option<ManaPayment>,
        hybrid_choices: Vec<HybridSide>,
        action: &Value,
    ) -> GameCommand {
        let desc_low = action
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let ab_hint = action
            .get("ability")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();

        let mut cp = CastingPayment {
            chosen_x: chosen_x.map(RulesInteger::from),
            mana: payment_opt.clone(),
            hybrid_choices,
            ..Default::default()
        };

        if ab_hint.contains("adventure") || desc_low.contains("adventure") {
            cp.adventure = true;
        }
        if ab_hint.contains("fuse") || desc_low.contains("fused") {
            cp.fused = true;
        }
        if ab_hint.contains("disturb") || desc_low.contains("disturb") {
            cp.disturb = true;
        }
        if ab_hint.contains("prototype") || desc_low.contains("prototype") {
            cp.prototype = true;
        }
        if ab_hint.contains("prepare") || desc_low.contains("prepared") {
            cp.prepare = true;
        }
        if ab_hint.contains("kicker") || desc_low.contains("kicked") || desc_low.contains("kicker")
        {
            cp.additional.insert(0, 1.into());
        }
        if ab_hint.contains("alternative") || desc_low.contains("alternative cost") {
            cp.use_alternative = true;
        }
        if ab_hint.contains("right") || desc_low.contains("right half") {
            cp.split_half = Some(SplitHalf::Right);
        } else if ab_hint.contains("left") || desc_low.contains("left half") {
            cp.split_half = Some(SplitHalf::Left);
        }

        if let Some(sac_v) = action.get("sacrifice") {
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
            for s in sac_aliases {
                if let Ok(obj) = self.object_of(s) {
                    cp.objects.push(CastResource::SacrificeForSpell(obj.id()));
                }
            }
        }

        let spell_bt = match &prog.kind {
            ProgramKind::Spell(s) => Some(&s.body.target),
            ProgramKind::Permanent(_) => None,
        };
        let has_perm_bounds = matches!(
            &prog.kind,
            ProgramKind::Spell(s) if s.body.permanent_target_bounds().is_some()
        );
        let is_modal = matches!(
            &prog.kind,
            ProgramKind::Spell(s) if s.modes.is_some()
        );
        if let ProgramKind::Spell(s) = &prog.kind
            && let Some(modes) = &s.modes
        {
            let mode_count = usize::from(modes.minimum.max(1));
            let total_modes = 1 + modes.additional.len();
            let mut chosen_modes: Vec<CastMode> = Vec::new();
            let mut tgt_idx = 0usize;
            // Pick modes whose target shape fits the provided targets first, then fill up to `mode_count`.
            let mut preferred_indices: Vec<usize> = Vec::new();
            for idx in 0..total_modes {
                let body = if idx == 0 {
                    &s.body
                } else {
                    &modes.additional[idx - 1]
                };
                let wants_target = body.target != BodyTarget::None;
                if wants_target && !targets.is_empty() {
                    preferred_indices.push(idx);
                }
            }
            for idx in 0..total_modes {
                if !preferred_indices.contains(&idx) {
                    preferred_indices.push(idx);
                }
            }
            for idx in preferred_indices.into_iter().take(mode_count) {
                let body = if idx == 0 {
                    &s.body
                } else {
                    &modes.additional[idx - 1]
                };
                let t = if body.target != BodyTarget::None {
                    let picked = targets.get(tgt_idx).copied();
                    if picked.is_some() {
                        tgt_idx += 1;
                    }
                    picked
                } else {
                    None
                };
                chosen_modes.push(CastMode {
                    mode: idx as u8,
                    target: t,
                    targets: Vec::new(),
                });
            }
            cp.modes = chosen_modes;
        }
        let is_aura_perm = matches!(
            &prog.kind,
            ProgramKind::Permanent(p) if matches!(p.attachment, Some(AttachmentKind::Aura(_)))
        );
        let is_mutate_cast = ab_hint.contains("mutate") || desc_low.contains("mutate");
        let is_multi_target = matches!(spell_bt, Some(BodyTarget::MultiTarget(_)));
        let is_untargeted_prog = matches!(spell_bt, Some(BodyTarget::None))
            || (matches!(&prog.kind, ProgramKind::Permanent(_))
                && !is_aura_perm
                && !is_mutate_cast);

        let needs_resources = chosen_x.is_some()
            || targets.len() > 1
            || is_multi_target
            || has_perm_bounds
            || is_modal
            || !cp.hybrid_choices.is_empty()
            || cp.adventure
            || cp.fused
            || cp.disturb
            || cp.prototype
            || cp.prepare
            || cp.use_alternative
            || cp.split_half.is_some()
            || !cp.additional.is_empty()
            || !cp.objects.is_empty()
            || cp.graveyard_permission.is_some()
            || cp.use_granted_flashback;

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
            let first_target = if has_perm_bounds {
                cp.permanent_targets = targets.to_vec();
                None
            } else if is_multi_target {
                cp.slot_targets = targets.iter().copied().map(|t| vec![t]).collect();
                None
            } else if targets.len() == 1 {
                Some(targets[0])
            } else if targets.len() > 1 {
                cp.fixed_targets = targets.to_vec();
                cp.permanent_targets = targets.to_vec();
                cp.slot_targets = targets.iter().copied().map(|t| vec![t]).collect();
                None
            } else {
                None
            };
            GameCommand::CastWithResources {
                spell: spell_obj,
                target: first_target,
                payment: cp,
            }
        } else if targets.is_empty() {
            GameCommand::CastUntargeted {
                spell: spell_obj,
                payment: payment_opt,
            }
        } else {
            match payment_opt {
                Some(payment) => GameCommand::CastPaid {
                    spell: spell_obj,
                    target: targets[0],
                    payment,
                },
                None => GameCommand::Cast {
                    spell: spell_obj,
                    target: targets[0],
                },
            }
        }
    }

    fn auto_tap_mana_sources_if_needed(&mut self, actor: SeatId, cost: &ManaCost) {
        if self.build_mana_payment(actor, cost).is_ok() {
            return;
        }
        // Tap untapped mana-producing permanents controlled by `actor` (e.g. Plains in Eerie Interlude).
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
                {
                    continue;
                }
                if let Some(view) = eval.get(obj.id())
                    && let Some(mref) = view.mana_abilities().into_iter().next()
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
                break;
            }
            while self.game.pending_decision().is_some() {
                if self.handle_pending_decision(None).is_err() {
                    break;
                }
            }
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
        self.auto_tap_mana_sources_if_needed(actor, base_cost);
        let mut hybrid_variants: Vec<(ManaCost, Vec<HybridSide>)> =
            vec![(base_cost.clone(), Vec::new())];
        if !prog.hybrid_symbols.is_empty() && prog.hybrid_symbols.len() <= 5 {
            // Generate all combinations of hybrid/Phyrexian side choices (e.g. {W/B}{W/B} -> W+W, W+B, B+W, B+B).
            let mut combos: Vec<(ManaCost, Vec<HybridSide>)> =
                vec![(base_cost.clone(), Vec::new())];
            for sym in &prog.hybrid_symbols {
                let mut next_combos = Vec::new();
                for (cur_cost, cur_sides) in &combos {
                    // First side (default mana already present in `base_cost`)
                    let mut s1 = cur_sides.clone();
                    s1.push(HybridSide::First);
                    next_combos.push((cur_cost.clone(), s1));
                    // Alternative side(s)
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

        let pool = self.mana_pool_snapshot(actor);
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

        // If casting from graveyard, collect candidate permission-granting permanents controlled by `actor`.
        let from_graveyard = self
            .game
            .execution()
            .window()
            .cards()
            .get(spell_obj)
            .is_some_and(|o| matches!(o.zone(), ObjectZone::Graveyard(_)));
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

        let mut last_err = String::new();
        for &gy_perm in &gy_perms {
            for (cost, sides) in &candidates {
                let Ok(pay) = self.build_mana_payment(actor, cost) else {
                    continue;
                };
                let pay_opt = if pay.spend.is_empty() {
                    None
                } else {
                    Some(pay)
                };
                let mut cmd = self.build_cast_command(
                    prog,
                    spell_obj,
                    targets,
                    chosen_x,
                    pay_opt.clone(),
                    sides.clone(),
                    action,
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
                            .filter(|_| !matches!(&prog.kind, ProgramKind::Permanent(_))),
                        payment: cp,
                    };
                }
                match self.try_advance(actor, cmd) {
                    Ok(()) => return Ok(()),
                    Err(e) => {
                        if e.contains("UnexpectedTarget") && !targets.is_empty() {
                            let retry_cmd = self.build_cast_command(
                                prog,
                                spell_obj,
                                &[],
                                chosen_x,
                                pay_opt,
                                sides.clone(),
                                action,
                            );
                            if self.try_advance(actor, retry_cmd).is_ok() {
                                return Ok(());
                            }
                        }
                        let is_retryable = e.contains("InvalidManaPayment")
                            || e.contains("InsufficientMana")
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
                prog,
                spell_obj,
                targets,
                chosen_x,
                None,
                Vec::new(),
                action,
            );
            self.try_advance(actor, cmd)
        } else {
            Err(last_err)
        }
    }

    fn execute_action(&mut self, action: &Value) -> Result<(), String> {
        let kind = action
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(|| "action missing kind".to_owned())?;
        let actor_str = action
            .get("actor")
            .and_then(Value::as_str)
            .unwrap_or("game");
        let hint = StepHint::from_action(action);
        let desc = hint.description.as_str();
        self.last_action_rejected = None;
        self.last_choice_accepted = None;

        match kind {
            "play-land" => {
                let actor = self.seat_of(actor_str)?;
                let src = action
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "play-land missing source".to_owned())?;
                self.pass_until_actor_has_priority(actor)?;
                let land = self.object_of(src)?.id();
                self.try_advance(actor, GameCommand::PlayLand { land })?;
            }
            "cast-spell" | "cast-from-library" | "attempt-illegal-cast" => {
                let actor = self.seat_of(actor_str)?;
                let src = action
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("{kind} missing source"))?;
                if kind != "attempt-illegal-cast" {
                    self.pass_until_actor_has_priority(actor)?;
                } else {
                    let _ = self.pass_until_actor_has_priority(actor);
                }
                let card_id = *self
                    .aliases
                    .get(src)
                    .ok_or_else(|| format!("unknown spell alias '{src}'"))?;
                let spell_obj = self.object_of(src)?.id();
                let prog = self
                    .programs
                    .get(&card_id)
                    .ok_or_else(|| format!("missing program for '{src}'"))?
                    .clone();
                let base_cost = program_casting_cost(&prog);
                let chosen_x = parse_x_from_text(desc);
                let mut total_cost = base_cost.clone();
                if let Some(x) = chosen_x {
                    let x_syms = i64::from(prog.x_mana_symbols.max(1));
                    total_cost.generic = total_cost.generic.plus(&RulesInteger::from(x * x_syms));
                }

                let mut targets = Vec::new();
                if let Some(t) = action.get("target").and_then(Value::as_str) {
                    targets.push(self.resolve_target(t)?);
                }
                if let Some(ts) = action.get("targets").and_then(Value::as_array) {
                    for tv in ts {
                        if let Some(s) = tv.as_str() {
                            targets.push(self.resolve_target(s)?);
                        }
                    }
                }

                let pool_before = self.mana_pool_snapshot(actor);
                let res = if kind == "attempt-illegal-cast" {
                    let pay_opt = self
                        .build_mana_payment(actor, &total_cost)
                        .ok()
                        .filter(|p| !p.spend.is_empty());
                    let cmd = self.build_cast_command(
                        &prog,
                        spell_obj,
                        &targets,
                        chosen_x,
                        pay_opt,
                        Vec::new(),
                        action,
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
                    let pool_after = self.mana_pool_snapshot(actor);
                    let mut spent_req: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
                    let mut total_spent_amt = 0i64;
                    for (mt, before) in &pool_before {
                        let after = pool_after.get(mt).copied().unwrap_or(0);
                        let diff = before - after;
                        if diff > 0 {
                            total_spent_amt += diff;
                            if *mt != ManaType::Colourless {
                                spent_req.insert(*mt, diff.into());
                            }
                        }
                    }
                    // Compare actual spent mana against printed required colors to reconstruct
                    // canonical (generic, required) for spell-total-cost assertions.
                    let mut actual_req = BTreeMap::new();
                    let mut req_used = 0i64;
                    for (&mt, req_amt) in &base_cost.required {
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
                    self.last_cast_cost.insert(card_id, actual_cost);
                    self.last_cast_mv.insert(card_id, printed_mv);
                    self.last_step_hint = Some(hint.clone());
                    self.creature_type_prompt_idx = 0;
                }
            }
            "activate-mana-ability" => {
                let actor = self.seat_of(actor_str)?;
                let src = action
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "activate-mana-ability missing source".to_owned())?;
                self.pass_until_actor_has_priority(actor)?;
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
                let ability = mana_abilities
                    .into_iter()
                    .next()
                    .ok_or_else(|| format!("'{src}' has no mana ability"))?;
                let mut sac_objs = Vec::new();
                if let Some(sac_alias) = &hint.sacrifice
                    && let Ok(obj) = self.object_of(sac_alias)
                {
                    sac_objs.push(obj.id());
                }
                let cmd = if !sac_objs.is_empty() {
                    GameCommand::ActivateManaWithCostObjects {
                        source: src_id,
                        ability,
                        objects: sac_objs,
                    }
                } else {
                    GameCommand::ActivateMana {
                        source: src_id,
                        ability,
                    }
                };
                self.try_advance(actor, cmd)?;
            }
            "activate-ability" | "attempt-illegal-activation" => {
                let actor = self.seat_of(actor_str)?;
                let src = action
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("{kind} missing source"))?;
                if kind != "attempt-illegal-activation" {
                    self.pass_until_actor_has_priority(actor)?;
                } else {
                    let _ = self.pass_until_actor_has_priority(actor);
                }
                let card_id = *self
                    .aliases
                    .get(src)
                    .ok_or_else(|| format!("unknown ability source '{src}'"))?;
                let src_id = self.object_of(src)?.id();
                let prog = self
                    .programs
                    .get(&card_id)
                    .ok_or_else(|| format!("missing program for '{src}'"))?
                    .clone();
                let ab_hint = action.get("ability").and_then(Value::as_str).unwrap_or("");
                let ab_hint_low = ab_hint.to_ascii_lowercase();
                let desc_low = desc.to_ascii_lowercase();
                let target_opt = match action.get("target").and_then(Value::as_str) {
                    Some(t) => Some(self.resolve_target(t)?),
                    None => None,
                };
                // Check granted activated abilities (e.g. Wandering Fumarole {0}: Switch P/T,
                // Urza's Saga Chapter II Construct, Manascape Refractor) when printed abilities
                // are empty or when the hint / mana affordability matches a granted ability.
                let prefer_granted = prog.activated.is_empty()
                    || ab_hint_low.contains("switch")
                    || ab_hint_low.contains("construct")
                    || desc_low.contains("{0}")
                    || !prog
                        .activated
                        .iter()
                        .any(|ab| self.build_mana_payment(actor, &ab.mana_cost).is_ok());
                if prefer_granted {
                    let eval = self
                        .game
                        .execution()
                        .evaluated_characteristics()
                        .map_err(|e| format!("eval failed: {e:?}"))?;
                    if let Some(view) = eval.get(src_id)
                        && let Some((&effect_key, granted_ab)) = view
                            .granted_activated
                            .iter()
                            .find(|(_, gab)| self.build_mana_payment(actor, &gab.mana_cost).is_ok())
                            .or_else(|| view.granted_activated.iter().next())
                    {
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
                                    self.last_action_rejected = Some(e);
                                    return Ok(());
                                }
                                return Err(e);
                            }
                        };
                        let res = self.try_advance(
                            actor,
                            GameCommand::ActivateGranted {
                                source: src_id,
                                effect: effect_key,
                                target: target_opt,
                                payment: pay_opt,
                            },
                        );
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
                        }
                        return Ok(());
                    }
                }
                let chosen_ab = if let Some(loy_str) = ab_hint.strip_prefix("loyalty:") {
                    let want: i32 = loy_str
                        .replace('\u{2212}', "-")
                        .parse()
                        .map_err(|_| format!("invalid loyalty hint '{ab_hint}'"))?;
                    prog.activated
                        .iter()
                        .find(|ab| prog.activation_tables.loyalty_costs.get(&ab.id) == Some(&want))
                        .ok_or_else(|| format!("no loyalty {want} ability on '{src}'"))?
                } else if prog.activated.len() == 1 {
                    &prog.activated[0]
                } else if ab_hint_low.contains("switch") || desc_low.contains("{0}") {
                    prog.activated
                        .iter()
                        .find(|ab| {
                            ab.mana_cost.generic == RulesInteger::from(0)
                                && ab.mana_cost.required.is_empty()
                        })
                        .or_else(|| prog.activated.first())
                        .ok_or_else(|| format!("no activated abilities on '{src}'"))?
                } else {
                    // Prefer an affordable ability matching target/untargeted shape
                    prog.activated
                        .iter()
                        .find(|ab| {
                            let wants_target = ab.body.target != BodyTarget::None;
                            wants_target == target_opt.is_some()
                                && self.build_mana_payment(actor, &ab.mana_cost).is_ok()
                        })
                        .or_else(|| {
                            prog.activated
                                .iter()
                                .find(|ab| self.build_mana_payment(actor, &ab.mana_cost).is_ok())
                        })
                        .or_else(|| prog.activated.first())
                        .ok_or_else(|| format!("no activated abilities on '{src}'"))?
                };
                let pay_opt = match self.build_mana_payment(actor, &chosen_ab.mana_cost) {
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
                };
                let mut cost_objs = Vec::new();
                if let Some(sac_alias) = &hint.sacrifice
                    && sac_alias != src
                    && let Ok(obj) = self.object_of(sac_alias)
                {
                    cost_objs.push(obj.id());
                }
                let cmd = if !cost_objs.is_empty() {
                    GameCommand::ActivateWithCostObjects {
                        source: src_id,
                        ability: chosen_ab.id,
                        granting_effect: None,
                        target: target_opt,
                        objects: cost_objs,
                        payment: pay_opt,
                    }
                } else {
                    match target_opt {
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
                    }
                };
                let mut res = self.try_advance(actor, cmd);
                if let Err(ref e) = res
                    && e.contains("InvalidPowerContributors")
                {
                    let eval = self
                        .game
                        .execution()
                        .evaluated_characteristics()
                        .map_err(|err| format!("eval failed: {err:?}"))?;
                    let creatures: Vec<ObjectId> = self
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
                        Err(e) => self.last_action_rejected = Some(e),
                        Ok(()) => {
                            return Err(format!(
                                "attempt-illegal-activation on '{src}' unexpectedly succeeded"
                            ));
                        }
                    }
                } else {
                    res?;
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

                let cmd = if ab_or_desc.contains("foretell") {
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
                    let card_id = *self
                        .aliases
                        .get(src)
                        .ok_or_else(|| format!("unknown room source '{src}'"))?;
                    let prog = self
                        .programs
                        .get(&card_id)
                        .ok_or_else(|| format!("missing program for room '{src}'"))?;
                    let card_name = self
                        .card_names
                        .get(&card_id)
                        .map(|s| s.to_ascii_lowercase())
                        .unwrap_or_default();
                    let want_left =
                        if let Some((left_name, right_name)) = card_name.split_once("//") {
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
                    let morph_cost =
                        card_id
                            .and_then(|cid| self.programs.get(&cid))
                            .and_then(|p| {
                                p.face_up_abilities
                                    .first()
                                    .map(|fu| fu.cost().clone())
                                    .or_else(|| Some(program_casting_cost(p)))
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
                self.resolve_stack(true, Some(&hint))?;
            }
            "resolve-all" => {
                self.resolve_stack(false, Some(&hint))?;
            }
            "pass-priority" => {
                if self.game.pending_decision().is_some() {
                    self.handle_pending_decision(Some(&hint))?;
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
                self.queued_replacement_order =
                    Some((actor, hint.order.clone(), hint.description.clone()));
                if self.game.pending_decision().is_some() {
                    self.handle_pending_decision(Some(&hint))?;
                }
            }
            "declare-attackers" => {
                let actor = self.seat_of(actor_str)?;
                for _ in 0..48 {
                    if let Some(p) = self.game.pending_decision()
                        && matches!(p.frame(), RuleFrame::Combat(CombatDecision::Attackers(_)))
                        && p.chooser() == actor
                    {
                        break;
                    }
                    if self.game.pending_decision().is_some() {
                        self.handle_pending_decision(None)?;
                    } else {
                        self.pass_priority()?;
                    }
                }
                let pending = self
                    .game
                    .pending_decision()
                    .cloned()
                    .ok_or_else(|| "expected DeclareAttackers prompt".to_owned())?;
                let mut attacker_aliases = Vec::new();
                if let Some(s) = action.get("source").and_then(Value::as_str) {
                    attacker_aliases.push(s.to_owned());
                }
                if let Some(ts) = action.get("targets").and_then(Value::as_array) {
                    for tv in ts {
                        if let Some(s) = tv.as_str()
                            && !self.players.contains_key(s)
                        {
                            attacker_aliases.push(s.to_owned());
                        }
                    }
                }
                let defender_str = action.get("target").and_then(Value::as_str);
                let mut defending_pw = None;
                let defender = if let Some(ds) = defender_str {
                    if let Some(&seat) = self.players.get(ds) {
                        seat
                    } else if let Ok(pw_obj) = self.object_of(ds) {
                        defending_pw = Some(pw_obj.id());
                        pw_obj.controller().unwrap_or_else(|| {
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
                    let att_obj = self.object_of(&a)?;
                    let att_id = att_obj.id();
                    if let Some(cid) = att_obj.card_id() {
                        self.last_attackers.push(cid);
                    }
                    decls.push(AttackDeclaration {
                        attacker: att_id,
                        defender,
                        defending_planeswalker: defending_pw,
                    });
                }
                self.last_choice_accepted = Some(pending.chooser());
                self.blocked_attackers.clear();
                self.try_advance(
                    pending.chooser(),
                    GameCommand::Reply {
                        decision: pending.id(),
                        choice: DecisionReply::DeclareAttackers(decls),
                    },
                )?;
            }
            "declare-blockers" => {
                let actor = self.seat_of(actor_str)?;
                for _ in 0..48 {
                    if let Some(p) = self.game.pending_decision()
                        && matches!(p.frame(), RuleFrame::Combat(CombatDecision::Blockers(_)))
                    {
                        break;
                    }
                    if self.game.pending_decision().is_some() {
                        self.handle_pending_decision(None)?;
                    } else {
                        self.pass_priority()?;
                    }
                }
                let pending = self
                    .game
                    .pending_decision()
                    .cloned()
                    .ok_or_else(|| "expected DeclareBlockers prompt".to_owned())?;
                let mut decls = Vec::new();
                if let (Some(blk), Some(att)) = (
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
                        self.blocked_attackers.entry(att_c).or_default().push(blk_c);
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
                        self.blocked_attackers
                            .entry(att_cid)
                            .or_default()
                            .push(blk_c);
                    }
                    decls.push(BlockDeclaration {
                        blocker: blk_id,
                        attacker: att_id,
                    });
                }
                let chooser = if pending.chooser() == actor {
                    actor
                } else {
                    pending.chooser()
                };
                self.last_choice_accepted = Some(chooser);
                self.try_advance(
                    chooser,
                    GameCommand::Reply {
                        decision: pending.id(),
                        choice: DecisionReply::DeclareBlockers(decls),
                    },
                )?;
            }
            "assign-combat-damage" => {
                for _ in 0..48 {
                    if self.game.outcome().is_some() {
                        break;
                    }
                    if self.game.pending_decision().is_some() {
                        self.handle_pending_decision(Some(&hint))?;
                        continue;
                    }
                    if let Some(t) = self.game.turn()
                        && matches!(t.position().step, Step::EndCombat | Step::PostcombatMain)
                    {
                        break;
                    }
                    self.pass_priority()?;
                }
            }
            "advance-phase" => {
                let target_step = parse_step(
                    action
                        .get("phase")
                        .and_then(Value::as_str)
                        .ok_or_else(|| "advance-phase missing phase".to_owned())?,
                )?;
                for _ in 0..96 {
                    if self.game.outcome().is_some() {
                        break;
                    }
                    if self.game.pending_decision().is_some() {
                        self.handle_pending_decision(Some(&hint))?;
                        continue;
                    }
                    if let Some(t) = self.game.turn()
                        && t.position().step == target_step
                        && self.game.execution().window().entries().is_empty()
                    {
                        break;
                    }
                    self.pass_priority()?;
                }
            }
            "advance-to-next-turn" => {
                let start_turn = self.game.turn().map(|t| t.position().number).unwrap_or(0);
                let target_step = action
                    .get("phase")
                    .and_then(Value::as_str)
                    .map(parse_step)
                    .transpose()?;
                for _ in 0..128 {
                    if self.game.outcome().is_some() {
                        break;
                    }
                    if self.game.pending_decision().is_some() {
                        self.handle_pending_decision(Some(&hint))?;
                        continue;
                    }
                    if let Some(t) = self.game.turn()
                        && t.position().number > start_turn
                        && target_step.is_none_or(|want| t.position().step == want)
                    {
                        break;
                    }
                    self.pass_priority()?;
                }
            }
            "player-leaves-game" => {
                let actor = self.seat_of(actor_str)?;
                self.try_advance(actor, GameCommand::Concede)?;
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
                let got = object_zone_label(self.object_of(alias)?.zone());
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
                let want_arr = asrt
                    .get("subtypes")
                    .or_else(|| asrt.get("expected"))
                    .and_then(Value::as_array)
                    .ok_or_else(|| "object-subtypes missing subtypes".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                let vocab = benchmark_vocab();
                let got = collect_object_subtypes(&view, &vocab);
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
                let matched = got_names
                    .iter()
                    .any(|n| n.eq_ignore_ascii_case(want) || n.contains(want));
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
                let want_val = asrt.get("attached_to");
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
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                let base_name = self.aliases.get(alias).and_then(|c| self.card_names.get(c));
                let cur_name = view.current_names.iter().next().map(|n| n.as_str());
                let is_flipped = match (base_name, cur_name) {
                    (Some(b), Some(c)) => !b.starts_with(c),
                    _ => false,
                };
                if is_flipped != want {
                    return Err(format!(
                        "object-flipped({alias}): expected {want}, got {is_flipped}"
                    ));
                }
            }
            "object-colors" => {
                let alias = obj_alias.ok_or_else(|| "object-colors missing object".to_owned())?;
                let want_arr = asrt
                    .get("colors")
                    .and_then(Value::as_array)
                    .ok_or_else(|| "object-colors missing colors".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                let got: BTreeSet<String> = view
                    .current_colors
                    .iter()
                    .map(|c| match c {
                        Color::White => "W",
                        Color::Blue => "U",
                        Color::Black => "B",
                        Color::Red => "R",
                        Color::Green => "G",
                    })
                    .map(str::to_owned)
                    .collect();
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
                let got = self.object_of(alias)?.controller();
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
                let got = self.object_of(alias)?.tapped();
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
                        && self.game.execution().foretold_on(obj.id()).is_some());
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
                let oid = self.object_of(alias)?.id();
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
                let oid = self.object_of(alias)?.id();
                let got = self
                    .game
                    .execution()
                    .battlefield_marked_damage(oid)
                    .map(|d| ri_i64(&d))
                    .unwrap_or(0);
                if got != want {
                    return Err(format!(
                        "object-damage-marked({alias}): expected {want}, got {got}"
                    ));
                }
            }
            "object-counters" => {
                let alias = obj_alias.ok_or_else(|| "object-counters missing object".to_owned())?;
                let oid = self.object_of(alias)?.id();
                if let Some(cmap) = asrt.get("counters").and_then(Value::as_object) {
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
                    let ab = ab_v.as_str().unwrap_or("").to_ascii_lowercase();
                    if ab == "all-lands-are-swamps" || ab == "humility-static" {
                        if view.abilities.continuous.is_some()
                            || !view.abilities.additional_battlefield_abilities.is_empty()
                        {
                            return Err(format!(
                                "object-abilities-absent({alias}): still has static abilities for '{ab}'"
                            ));
                        }
                    } else if let Some(kw) = parse_keyword_label(&ab) {
                        if view.keywords.contains(&kw) {
                            return Err(format!(
                                "object-abilities-absent({alias}): still has keyword {kw:?}"
                            ));
                        }
                    } else if ab == "intrinsic-tap-add-r" {
                        if view
                            .intrinsic_mana
                            .contains(&spellwake_engine::land::BasicLandType::Mountain)
                        {
                            return Err(format!(
                                "object-abilities-absent({alias}): still has intrinsic {{T}}: Add {{R}}"
                            ));
                        }
                    } else if ab == "outlaw-includes-elf" {
                        // CR 700.12: 'outlaw' is a defined batching term and must NOT be
                        // rewritten to include Elf by creature-type text-changing effects.
                        let vocab = benchmark_vocab();
                        let elf_id = vocab
                            .resolve_label("Elf")
                            .ok_or_else(|| "vocabulary missing Elf".to_owned())?;
                        let elf_token = format!("{elf_id:?}");
                        let triggered_dbg = format!("{:?}", view.printed_text.triggered);
                        if triggered_dbg.contains(&elf_token) {
                            return Err(format!(
                                "object-abilities-absent({alias}, {ab}): outlaw batching was rewritten to include Elf"
                            ));
                        }
                    } else {
                        return Err(format!(
                            "object-abilities-absent({alias}): unsupported ability label '{ab}'"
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
                    let ab = ab_v.as_str().unwrap_or("").to_ascii_lowercase();
                    if let Some(kw) = parse_keyword_label(&ab) {
                        if !view.keywords.contains(&kw) {
                            return Err(format!(
                                "object-abilities-present({alias}): missing keyword {kw:?}"
                            ));
                        }
                    } else if ab == "intrinsic-tap-add-r" {
                        if !view
                            .intrinsic_mana
                            .contains(&spellwake_engine::land::BasicLandType::Mountain)
                        {
                            return Err(format!(
                                "object-abilities-present({alias}): missing intrinsic {{T}}: Add {{R}}"
                            ));
                        }
                    } else if ab == "tap-add-any-color" {
                        let has_any_color = !view.granted_any_color_mana.is_empty()
                            || view.inherited_mana.values().any(|out| {
                                matches!(
                                    out,
                                    spellwake_engine::mana::ManaOutput::ChooseColor { colors, .. }
                                        if colors.len() >= 5
                                )
                            });
                        if !has_any_color {
                            return Err(format!(
                                "object-abilities-present({alias}): missing tap-add-any-color mana ability"
                            ));
                        }
                    } else if ab == "double-tokens-for-elf" {
                        let vocab = benchmark_vocab();
                        let elf_id = vocab
                            .resolve_label("Elf")
                            .ok_or_else(|| "vocabulary missing Elf".to_owned())?;
                        let elf_token = format!("{elf_id:?}");
                        let triggered_dbg = format!("{:?}", view.printed_text.triggered);
                        if !triggered_dbg.contains(&elf_token) {
                            return Err(format!(
                                "object-abilities-present({alias}): triggered text does not reference Elf"
                            ));
                        }
                    } else if ab.starts_with("toxic") {
                        if view.toxic_value.is_none() {
                            return Err(format!(
                                "object-abilities-present({alias}): missing toxic"
                            ));
                        }
                    } else {
                        return Err(format!(
                            "object-abilities-present({alias}): unsupported ability label '{ab}'"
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
                let got: Vec<String> = self
                    .turn_order_seen
                    .iter()
                    .filter_map(|s| self.seat_names.get(s).cloned())
                    .collect();
                if got != want {
                    return Err(format!("turn-order: expected {want:?}, got {got:?}"));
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
                let got_blocked = self
                    .blocked_attackers
                    .get(&cid)
                    .is_some_and(|b| !b.is_empty());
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
                let cid = *self
                    .aliases
                    .get(src)
                    .ok_or_else(|| format!("unknown trigger source '{src}'"))?;
                let fired = self.triggers_fired.get(&cid).copied().unwrap_or(0);
                if fired > 0 {
                    return Err(format!("trigger-not-fired({src}): fired {fired} times"));
                }
            }
            "trigger-count" => {
                let src = asrt
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "trigger-count missing source".to_owned())?;
                let want = asrt
                    .get("count")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| "trigger-count missing count".to_owned())?
                    as usize;
                let cid = *self
                    .aliases
                    .get(src)
                    .ok_or_else(|| format!("unknown trigger source '{src}'"))?;
                let got = self.triggers_fired.get(&cid).copied().unwrap_or(0);
                if got != want {
                    return Err(format!("trigger-count({src}): expected {want}, got {got}"));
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
            "choice-accepted" => {
                if let Some(actor_str) = asrt.get("actor").and_then(Value::as_str) {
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
                if let Some(choice_str) = asrt.get("choice").and_then(Value::as_str) {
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
                        "left-half-unlocked" => {
                            if !doors.is_some_and(|(left, _)| left) {
                                return Err(format!(
                                    "choice-accepted({src_alias}, {choice_str}): left door not unlocked (doors={doors:?})"
                                ));
                            }
                        }
                        other => {
                            return Err(format!(
                                "choice-accepted({src_alias}): unsupported choice '{other}'"
                            ));
                        }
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
                if self.sba_sacrificed.contains(&cid)
                    || self.object_of(alias)?.zone() != ObjectZone::Battlefield
                {
                    return Err(format!("sba-not-sacrificed({alias}): was moved/sacrificed"));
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
                let got_cost = self
                    .last_cast_cost
                    .get(&cid)
                    .ok_or_else(|| format!("spell '{alias}' was not cast"))?;
                if got_cost != &want_cost {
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
                let cid = *self
                    .aliases
                    .get(alias)
                    .ok_or_else(|| format!("unknown spell '{alias}'"))?;
                let got = *self
                    .last_cast_mv
                    .get(&cid)
                    .ok_or_else(|| format!("spell '{alias}' was not cast"))?;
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
                            && o.is_token()
                            && o.controller() == Some(seat)
                            && want_name.as_ref().is_none_or(|wn| {
                                eval.get(o.id()).is_some_and(|v| {
                                    v.current_names.iter().any(|n| {
                                        let ln = n.as_str().to_ascii_lowercase();
                                        ln.contains(wn) || wn.contains(&ln)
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
                        let cid = *self
                            .aliases
                            .get(alias)
                            .ok_or_else(|| format!("stack-contains: unknown alias '{alias}'"))?;
                        if !stack_cards.contains(&cid) {
                            return Err(format!("stack-contains: missing '{alias}' on stack"));
                        }
                    }
                } else if let Some(src) = asrt
                    .get("source")
                    .or_else(|| asrt.get("object"))
                    .and_then(Value::as_str)
                {
                    let cid = *self
                        .aliases
                        .get(src)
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

    fn run_case(cards_map: &serde_json::Map<String, Value>, case: &Value) -> Result<(), String> {
        let mut session = Self::from_case(cards_map, case)?;
        let steps = case
            .get("steps")
            .and_then(Value::as_array)
            .ok_or_else(|| "case missing steps".to_owned())?;
        for step in steps {
            let step_num = step.get("step").and_then(Value::as_u64).unwrap_or(0);
            let action = step
                .get("action")
                .ok_or_else(|| format!("step {step_num} missing action"))?;
            session
                .execute_action(action)
                .map_err(|e| format!("step {step_num} ({}): {e}", action["kind"]))?;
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
        Ok(())
    }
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
        "indestructible" => KeywordAbility::Indestructible,
        "lifelink" => KeywordAbility::Lifelink,
        "menace" => KeywordAbility::Menace,
        "reach" => KeywordAbility::Reach,
        "trample" => KeywordAbility::Trample,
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

#[test]
fn passing_declarative_benchmarks_pass_live_engine() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let files = discover_benchmark_files();
            assert!(!files.is_empty(), "expected declarative benchmark files");
            let mut executed_files = 0usize;
            let mut executed_cases = 0usize;
            let mut failures = Vec::new();
            for path in files {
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
                let cards_map = doc
                    .get("cards")
                    .and_then(Value::as_object)
                    .expect("cards object");
                let cases = doc
                    .get("cases")
                    .and_then(Value::as_array)
                    .expect("cases array");
                for case in cases {
                    executed_cases += 1;
                    let cid = case
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("?")
                        .to_owned();
                    if let Err(err) = BenchmarkSession::run_case(cards_map, case) {
                        failures.push(format!("{bench_id}::{cid}: {err}"));
                    }
                }
            }
            assert!(
                executed_files > 0 && executed_cases > 0,
                "expected at least one passing declarative benchmark file and case"
            );
            assert!(
                failures.is_empty(),
                "Passing declarative benchmarks failed ({}/{} cases):\n{}",
                failures.len(),
                executed_cases,
                failures.join("\n")
            );
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}

#[test]
#[ignore = "run full 86-file (312-case) declarative benchmark audit"]
fn audit_all_declarative_benchmarks() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let files = discover_benchmark_files();
            let mut files_all_pass = 0usize;
            let mut cases_pass = 0usize;
            let mut cases_total = 0usize;
            let mut reason_buckets: BTreeMap<String, usize> = BTreeMap::new();
            let mut passing_file_ids = Vec::new();
            let mut partial_files = Vec::new();

            for path in &files {
                let raw = std::fs::read_to_string(path).expect("read benchmark json");
                let doc: Value = serde_json::from_str(&raw).expect("parse benchmark json");
                let bench_id = doc
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or("?")
                    .to_owned();
                let cards_map = doc
                    .get("cards")
                    .and_then(Value::as_object)
                    .expect("cards object");
                let cases = doc
                    .get("cases")
                    .and_then(Value::as_array)
                    .expect("cases array");
                let mut file_pass = 0usize;
                let mut file_fails = Vec::new();
                for case in cases {
                    cases_total += 1;
                    let cid = case
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("?")
                        .to_owned();
                    let run_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        BenchmarkSession::run_case(cards_map, case)
                    }));
                    match run_res {
                        Ok(Ok(())) => {
                            cases_pass += 1;
                            file_pass += 1;
                        }
                        Ok(Err(err)) => {
                            let bucket = err
                                .split(':')
                                .nth(1)
                                .unwrap_or(&err)
                                .trim()
                                .chars()
                                .take(72)
                                .collect::<String>();
                            *reason_buckets.entry(bucket).or_insert(0) += 1;
                            file_fails.push(format!("  FAIL {cid}: {err}"));
                        }
                        Err(_) => {
                            *reason_buckets.entry("PANIC".to_owned()).or_insert(0) += 1;
                            file_fails.push(format!("  PANIC {cid}"));
                        }
                    }
                }
                if file_pass == cases.len() {
                    files_all_pass += 1;
                    passing_file_ids.push(format!("{bench_id} ({file_pass}/{})", cases.len()));
                } else if file_pass > 0 {
                    partial_files.push(format!(
                        "{bench_id} ({file_pass}/{})\n{}",
                        cases.len(),
                        file_fails.join("\n")
                    ));
                } else {
                    partial_files.push(format!(
                        "{bench_id} (0/{})\n{}",
                        cases.len(),
                        file_fails.join("\n")
                    ));
                }
            }

            eprintln!("=== DECLARATIVE BENCHMARK AUDIT ===");
            eprintln!("Files 100% passing: {files_all_pass}/{}", files.len());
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
            eprintln!("\n--- ALL NON-PASSING FILES ---");
            for p in &partial_files {
                eprintln!("{p}");
            }
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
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
            if let Err(err) = BenchmarkSession::run_case(cards_map, case) {
                panic!("{rel_file}::{case_id} failed: {err}");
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
