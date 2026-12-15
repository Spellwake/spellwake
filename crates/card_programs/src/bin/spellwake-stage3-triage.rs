//! Phase 0 Stage 3 Discovery Triage & Static IR Linter CLI.
//!
//! Streams a Scryfall Oracle/Default-Cards `.jsonl` or `.jsonl.gz` snapshot, deduplicates by
//! canonical card key under `CataloguePolicy::canonical()`, compiles every card through
//! `v2_lowering` + `Program::validate`, classifies each card into Complexity Tiers
//! (`tier1_simple`, `tier2_medium`, `tier3_complex`), and runs deterministic static IR lints
//! to flag proven systemic CR bug classes before any AI agent spends time on them.
//!
//! Usage:
//! `spellwake-stage3-triage --snapshot <cards.jsonl[.gz]> --vocab <creature-vocabulary.input.json> [--out-dir work/stage3-audit] [--bucket collectible|engine|in-game-only]`

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, BufWriter, Cursor, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use spellwake_card_programs::catalog_support::{
    SUPPORT_COMPILER_REVISION, compile_card_program_for_audit,
};
use spellwake_content::refresh::card_semantic_sha256;
use spellwake_content::{BulkMetadata, InventoryCard, Legality, inventory as build_inventory};
use spellwake_contracts::catalogue_policy::{CardBucket, CataloguePolicy};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_engine::program::{
    AttackTriggerMode, Instruction, PlayerRelation, Program, ProgramKind, TriggerEvent,
    TriggerGrouping,
};

const TRACKED_FORMATS: &[&str] = &[
    "standard",
    "pioneer",
    "modern",
    "commander",
    "legacy",
    "vintage",
];

#[derive(Deserialize)]
struct VocabEntry {
    canonical_label: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum VocabInputFile {
    Members { members: Vec<String> },
    Entries { entries: Vec<VocabEntry> },
}

fn load_creature_vocabulary(path: &Path) -> Result<CreatureTypeVocabulary, String> {
    let raw =
        fs::read_to_string(path).map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let parsed: VocabInputFile = serde_json::from_str(&raw)
        .map_err(|e| format!("failed to parse {}: {e}", path.display()))?;
    let mut members: Vec<String> = match parsed {
        VocabInputFile::Members { members } => members,
        VocabInputFile::Entries { entries } => {
            entries.into_iter().map(|e| e.canonical_label).collect()
        }
    };
    members.extend(
        spellwake_oracle_compiler::vocab::EXTRA_CREATURE_SUBTYPES
            .iter()
            .map(|s| (*s).to_owned()),
    );
    members.sort();
    members.dedup();
    CreatureTypeVocabulary::new("stage3-triage-vocab".to_owned(), [0u8; 32], members)
        .map_err(|e| format!("invalid creature vocabulary: {e:?}"))
}

#[derive(Deserialize)]
struct RawFaceKey {
    #[serde(default)]
    oracle_id: Option<String>,
}

#[derive(Deserialize)]
struct RawCardHeader {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    type_line: Option<String>,
    #[serde(default)]
    oracle_id: Option<String>,
    #[serde(default)]
    layout: String,
    #[serde(default)]
    card_faces: Option<Vec<RawFaceKey>>,
    #[serde(default)]
    legalities: BTreeMap<String, String>,
    #[serde(default)]
    set: Option<String>,
    #[serde(default)]
    set_name: Option<String>,
    #[serde(default)]
    set_type: Option<String>,
    #[serde(default)]
    digital: Option<bool>,
    #[serde(default)]
    games: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BucketFilter {
    CollectibleOnly,
    EngineSupported,
    InGameOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum ComplexityTier {
    Tier1Simple,
    Tier2Medium,
    Tier3Complex,
}

impl ComplexityTier {
    fn as_str(self) -> &'static str {
        match self {
            Self::Tier1Simple => "tier1_simple",
            Self::Tier2Medium => "tier2_medium",
            Self::Tier3Complex => "tier3_complex",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
struct ManifestFace {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    mana_cost: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    type_line: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    power: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    toughness: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    oracle_text: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct ManifestEntry {
    oracle_id: String,
    name: String,
    semantic_sha256: String,
    compiler_revision: String,
    layout: String,
    tier: ComplexityTier,
    formats: Vec<String>,
    stage2_ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    stage2_error: Option<String>,
    static_lints: Vec<String>,
    faces: Vec<ManifestFace>,
}

#[derive(Debug, Clone, Serialize)]
struct StaticBugRecord {
    oracle_id: String,
    card_name: String,
    semantic_sha256: String,
    compiler_revision: String,
    tier: ComplexityTier,
    formats: Vec<String>,
    source: &'static str,
    bug_tag: String,
    summary: String,
    ir_clue: String,
}

#[derive(Debug, Default, Serialize)]
struct TriageSummary {
    compiler_revision: String,
    elapsed_secs: f64,
    total_printings_scanned: usize,
    total_unique_selected: usize,
    stage2_ok: usize,
    stage2_failed: usize,
    by_tier: BTreeMap<String, usize>,
    by_format: BTreeMap<String, usize>,
    static_lint_cards: usize,
    static_lint_by_tier: BTreeMap<String, usize>,
    static_lint_counts: BTreeMap<String, usize>,
    static_lint_by_tier_and_tag: BTreeMap<String, BTreeMap<String, usize>>,
}

struct DedupRecord {
    bucket: CardBucket,
    is_base: bool,
    line: String,
}

fn bucket_rank(bucket: CardBucket) -> u8 {
    match bucket {
        CardBucket::Collectible => 2,
        CardBucket::InGameOnly => 1,
        CardBucket::Excluded => 0,
    }
}

fn is_ordinary_base_format(legalities: &BTreeMap<String, String>) -> bool {
    CataloguePolicy::canonical().base_formats.iter().any(|fmt| {
        matches!(
            legalities.get(fmt.as_str()).map(String::as_str),
            Some("legal" | "restricted")
        )
    })
}

fn classify_header(policy: &CataloguePolicy, raw: &RawCardHeader) -> CardBucket {
    let has_paper = raw
        .games
        .as_ref()
        .is_none_or(|games| games.iter().any(|g| g.eq_ignore_ascii_case("paper")));
    policy.classify_printing_full(
        raw.set.as_deref().unwrap_or(""),
        raw.set_name.as_deref().unwrap_or(""),
        raw.set_type.as_deref(),
        raw.digital.unwrap_or(false),
        has_paper,
        &raw.layout,
        &raw.name,
        raw.type_line.as_deref(),
    )
}

fn canonical_card_key(raw: &RawCardHeader, seq: usize) -> String {
    if let Some(oid) = raw.oracle_id.as_deref()
        && !oid.trim().is_empty()
    {
        return oid.to_owned();
    }
    if let Some(faces) = raw.card_faces.as_ref()
        && let Some(face_oid) = faces
            .iter()
            .filter_map(|f| f.oracle_id.as_deref())
            .find(|s| !s.trim().is_empty())
    {
        return format!("face-oracle:{face_oid}");
    }
    if !raw.id.trim().is_empty() {
        return format!("id:{}", raw.id);
    }
    format!("seq:{seq}")
}

fn card_oracle_key(card: &InventoryCard) -> String {
    card.oracle_id
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| card.scryfall_id.clone())
}

fn legal_formats(card: &InventoryCard) -> Vec<String> {
    TRACKED_FORMATS
        .iter()
        .filter(|&&fmt| {
            matches!(
                card.legalities.get(fmt),
                Some(Legality::Legal | Legality::Restricted)
            )
        })
        .map(|&fmt| fmt.to_owned())
        .collect()
}

fn combined_oracle_text(card: &InventoryCard) -> String {
    let mut out = String::new();
    for face in &card.faces {
        if let Some(text) = face.oracle_text.as_deref() {
            if !out.is_empty() {
                out.push_str("\n//\n");
            }
            out.push_str(text);
        }
    }
    out
}

fn strip_reminder_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0u32;
    for ch in text.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out
}

fn classify_complexity(card: &InventoryCard, program_debug: Option<&str>) -> ComplexityTier {
    let layout = card.layout.as_str();
    let multi_face_layout = matches!(
        layout,
        "transform"
            | "modal_dfc"
            | "split"
            | "adventure"
            | "meld"
            | "saga"
            | "class"
            | "case"
            | "flip"
            | "prototype"
            | "mutate"
            | "leveler"
            | "reversible_card"
    );
    if multi_face_layout || card.faces.len() > 1 {
        return ComplexityTier::Tier3Complex;
    }

    let oracle_raw = combined_oracle_text(card);
    let oracle_clean = strip_reminder_text(&oracle_raw);
    let non_empty_lines: usize = oracle_clean
        .lines()
        .filter(|line| !line.trim().is_empty())
        .count();

    let Some(dbg) = program_debug else {
        return ComplexityTier::Tier3Complex;
    };

    // High-complexity IR constructs that historically harbor silent CR discrepancies.
    let has_complex_ir = dbg.contains("Replacement")
        || dbg.contains("ExileReplacement")
        || dbg.contains("PlayPermission")
        || dbg.contains("PromptChoice")
        || dbg.contains("BindResolutionX")
        || dbg.contains("StateTrackInt")
        || dbg.contains("Storm")
        || dbg.contains("Convoke")
        || dbg.contains("Cascade")
        || dbg.contains("Suspend")
        || dbg.contains("Modal")
        || dbg.contains("CopySpell")
        || dbg.contains("AdditionalCastCost")
        || dbg.contains("GraveyardSelfCast");

    if has_complex_ir || non_empty_lines >= 3 {
        return ComplexityTier::Tier3Complex;
    }

    // Tier 1: Pure vanilla creatures, French-vanilla keyword-only creatures, or simple
    // single-line mana lands (no triggers, no non-mana activated abilities, no spell effects).
    let trimmed_oracle = oracle_clean.trim();
    let is_vanilla = trimmed_oracle.is_empty();
    let is_simple_single_line =
        non_empty_lines == 1 && !trimmed_oracle.contains('.') && !trimmed_oracle.contains(':');
    let is_simple_mana_land = non_empty_lines == 1
        && trimmed_oracle.starts_with("{T}: Add ")
        && !trimmed_oracle.contains("Spend this mana only");

    if is_vanilla || is_simple_single_line || is_simple_mana_land {
        ComplexityTier::Tier1Simple
    } else {
        ComplexityTier::Tier2Medium
    }
}

struct LintHit {
    bug_tag: &'static str,
    summary: String,
    ir_clue: String,
}

fn has_any_program_behavior(program: &Program) -> bool {
    let has_kind_behavior = match &program.kind {
        ProgramKind::Permanent(perm) => {
            perm.entry_tap.is_some()
                || perm.attachment.is_some()
                || perm.as_enters_body.is_some()
                || perm.entry_tap_unless_pay_life.is_some()
                || !perm.x_mana_allowed_types.is_empty()
                || perm.x_mana_max_one_per_color
                || !program.land_subtypes.is_empty()
        }
        ProgramKind::Spell(spell) => {
            !spell.body.instructions.is_empty()
                || spell.modes.is_some()
                || spell.uncastable_mana_cost
                || !spell.x_mana_allowed_types.is_empty()
                || spell.x_mana_max_one_per_color
        }
    };

    has_kind_behavior
        || !program.printed_keywords.is_empty()
        || !program.mana.is_empty()
        || !program.activated.is_empty()
        || !program.triggered.is_empty()
        || program.continuous.is_some()
        || !program.additional_battlefield_abilities.is_empty()
        || !program.zone_replacements.is_empty()
        || !program.face_up_abilities.is_empty()
        || !program.entry_counter_abilities.is_empty()
        || !program.cast_reductions.is_empty()
        || !program.extra_cast_costs.is_empty()
        || !program.additional_cast_costs.is_empty()
        || program.cannot_be_countered
        || program.cannot_be_copied
        || program.cast_while_searching_library
        || program.mulligan_exile_hand_draw
        || program.any_number_in_deck
        || program.forbidden_in_starting_deck
        || program.max_copies_in_deck.is_some()
        || program.conditional_flash.is_some()
        || program.attack_requirement.is_some()
        || !program.additional_attack_requirements.is_empty()
        || program.entry_copy.is_some()
        || program.entry_tap_unless.is_some()
        || program.cast_during_own_combat
        || program.cast_timing.is_some()
        || program.additional_life_cost.is_some()
        || program.splice.is_some()
        || program.plot.is_some()
        || program.has_offspring
        || program.madness.is_some()
        || program.miracle.is_some()
        || program.cast_from_own_exile
        || program.exile_action.is_some()
        || program.flashback.is_some()
        || program.discard_cast_cost
        || program.graveyard_creature_exile_cost > 0
        || program.graveyard_exile_x_cost
        || program.graveyard_self_cast.is_some()
        || program.sacrifice_creature_cast_cost
        || program.tap_creatures_cast_cost
        || program.reveal_colorless_creature_cast_cost
        || program.conditional_cost.is_some()
        || program.per_extra_target_cost.is_some()
        || program.can_be_commander
        || program.gift.is_some()
        || program.casualty.is_some()
        || program.teamwork.is_some()
        || program.conspire
        || program.dredge.is_some()
        || program.assist
        || program.cipher
        || program.enters_tapped_independent
        || program.enters_prepared
        || program.compleated
        || program.requires_ante
        || program.attraction_lights != 0
        || program.meld_partner.is_some()
        || program.sticker_sheet.is_some()
        || program.dungeon.is_some()
        || program.draft_metadata.is_some()
        || program.printed_toxic.is_some()
        || program.printed_loyalty.is_some()
        || program.loyalty_is_x
        || program.loyalty_is_star
        || program.printed_defense.is_some()
        || program.teach_cost.is_some()
        || program.flashforward_cost.is_some()
        || program.scrycast_cost.is_some()
        || program.reverse_miracle_cost.is_some()
        || program.multicleave_cost.is_some()
        || program.nightbound_back.is_some()
        || program.transform_back.is_some()
        || program.modal_back.is_some()
        || program.flip_back.is_some()
        || program.auxiliary_back.is_some()
        || program.augment.is_some()
        || program.prototype.is_some()
        || program.adventure.is_some()
        || program.prepare_spell.is_some()
        || program.split.is_some()
        || program.siege_back.is_some()
        || program.disturb.is_some()
        || format!("{:?}", program.opening_hand_action) != "None"
        || program.combat_limits != Default::default()
}

fn has_additional_cast_cost_ir(program: &Program) -> bool {
    !program.extra_cast_costs.is_empty()
        || !program.additional_cast_costs.is_empty()
        || program.additional_life_cost.is_some()
        || program.discard_cast_cost
        || program.graveyard_creature_exile_cost > 0
        || program.graveyard_exile_x_cost
        || program.sacrifice_creature_cast_cost
        || program.tap_creatures_cast_cost
        || program.reveal_colorless_creature_cast_cost
        || program.gift.is_some()
        || program.casualty.is_some()
        || program.teamwork.is_some()
        || program.conspire
        || program.per_extra_target_cost.is_some()
        || program.conditional_cost.is_some()
}

fn run_static_ir_lints(
    card: &InventoryCard,
    program: &Program,
    dbg: &str,
    vocabulary: &CreatureTypeVocabulary,
) -> Vec<LintHit> {
    let mut hits = Vec::new();
    let oracle_raw = combined_oracle_text(card);
    let oracle_lower = oracle_raw.to_ascii_lowercase();
    let oracle_clean = strip_reminder_text(&oracle_raw);
    let oracle_clean_lower = oracle_clean.to_ascii_lowercase();
    let oracle_trimmed = oracle_clean.trim();

    // Lint 1 (Galvanic Relay class): retired in v31 (toolbox_exec uses impulse_duration directly;
    // verified by stage3_wave1_e2e_audit and wave4_batch_07).

    // Lint 2 (Ambitious Augmenter class): Counters(Move) using EventValue(ChosenX) without an X binder
    // (spell `{X}` cost, activated `SourceCost::GenericX`, variable `ManaPayment`, or `BindResolutionX`).
    let has_x_mana_cost = card
        .faces
        .iter()
        .filter_map(|f| f.mana_cost.as_deref())
        .any(|mc| mc.contains("{X}"));
    let has_activated_x_cost = dbg.contains("GenericX {");
    let has_variable_mana_payment_x =
        dbg.contains("ManaPayment {") && dbg.contains("extra_generic: EventValue(ChosenX)");
    if dbg.contains("Move {")
        && dbg.contains("EventValue(ChosenX)")
        && !has_x_mana_cost
        && !has_activated_x_cost
        && !has_variable_mana_payment_x
        && !dbg.contains("BindResolutionX")
    {
        hits.push(LintHit {
            bug_tag: "unbound_chosen_x_counter_move",
            summary: "Counters(Move) references EventValue(ChosenX) on a card without an {X} cost or BindResolutionX; likely moves 0 counters.".to_owned(),
            ir_clue: "Counters(Move { amount: Some(EventValue(ChosenX)) }) without X binder".to_owned(),
        });
    }

    // Lint 3 (Dire Fleet Daredevil class): ExileReplacement on AbilitySource+LeavesBattlefield when Oracle text replaces a cast spell going to a graveyard.
    if dbg.contains("ExileReplacement")
        && dbg.contains("subject: Some(AbilitySource)")
        && dbg.contains("trigger: LeavesBattlefield")
        && (oracle_lower.contains("if that spell would be put into a graveyard")
            || oracle_lower.contains("if that card would be put into a graveyard"))
    {
        hits.push(LintHit {
            bug_tag: "exile_replacement_wrong_subject",
            summary: "Oracle text replaces a cast/exiled spell going to a graveyard with exile, but lowered IR attaches ExileReplacement to AbilitySource LeavesBattlefield.".to_owned(),
            ir_clue: "ExileReplacement { subject: Some(AbilitySource), trigger: LeavesBattlefield }".to_owned(),
        });
    }

    // Lint 4 (Territorial Bruntar / South Wind Avatar / Quilled Greatwurm class):
    // Individual-event triggers lowered with OneOrMoreTogether instead of EachOccurrence.
    if dbg.contains("grouping: OneOrMoreTogether")
        && !oracle_lower.contains("one or more")
        && (oracle_lower.contains("whenever a land you control enters")
            || oracle_lower.contains("whenever a land enters the battlefield under your control")
            || oracle_lower.contains("whenever a creature you control dies")
            || oracle_lower.contains("whenever another creature you control dies")
            || oracle_lower.contains("whenever a creature you control deals combat damage"))
    {
        hits.push(LintHit {
            bug_tag: "trigger_grouped_one_or_more_instead_of_each",
            summary: "Individual-event trigger ('whenever a land/creature ...') is lowered with grouping: OneOrMoreTogether instead of EachOccurrence, firing once instead of once per object on simultaneous events.".to_owned(),
            ir_clue: "TriggeredAbility { grouping: OneOrMoreTogether } without 'one or more' in Oracle text".to_owned(),
        });
    }

    // Lint 5 (Fang, Fearless l'Cie class): LeavesGraveyard uses AnyParticipant when Oracle says "your graveyard".
    // Inspect each TriggerEvent structurally (unwrapping AnyOf) so AnyParticipant on an unrelated
    // sibling arm (e.g. Syr Konrad's PutIntoGraveyard arm) does not false-positive against a
    // properly scoped LeavesGraveyard { player: Controller }.
    fn event_has_unscoped_leaves_gy(ev: &TriggerEvent) -> bool {
        match ev {
            TriggerEvent::LeavesGraveyard {
                player: PlayerRelation::AnyParticipant,
                ..
            } => true,
            TriggerEvent::AnyOf(events) => events.iter().any(event_has_unscoped_leaves_gy),
            _ => false,
        }
    }
    let has_unscoped_leaves_gy = program
        .triggered
        .iter()
        .any(|tr| event_has_unscoped_leaves_gy(&tr.condition.event));
    if has_unscoped_leaves_gy
        && (oracle_lower.contains("leave your graveyard")
            || oracle_lower.contains("leaves your graveyard"))
    {
        hits.push(LintHit {
            bug_tag: "leaves_graveyard_wrong_player_scope",
            summary: "Oracle text triggers only when card(s) leave your graveyard, but lowered IR uses LeavesGraveyard { player: AnyParticipant } and triggers on opponent graveyards.".to_owned(),
            ir_clue: "LeavesGraveyard { player: AnyParticipant } on 'your graveyard' trigger".to_owned(),
        });
    }

    // Lint 6 (Pit of Offerings class): OwnGraveyard target zone when Oracle says "from graveyards" or "from a graveyard".
    if dbg.contains("OwnGraveyard")
        && !oracle_lower.contains("your graveyard")
        && (oracle_lower.contains("from graveyards")
            || oracle_lower.contains("from a graveyard")
            || oracle_lower.contains("from any graveyard"))
    {
        hits.push(LintHit {
            bug_tag: "graveyard_target_restricted_to_own",
            summary: "Oracle text targets card(s) in any graveyard, but lowered IR restricts target zone to OwnGraveyard.".to_owned(),
            ir_clue: "OwnGraveyard on 'from graveyards' / 'from a graveyard' target".to_owned(),
        });
    }

    // Lints 7-8 (CR 605.1a / 605.1b mana abilities): retired in v31 because PR #560 resolves
    // untargeted non-loyalty activated mana abilities and PermanentTappedForMana triggered mana
    // abilities without using the stack at runtime (verified by stage3_wave1_e2e_audit & wave3_batch_01).

    // Lint 9 (Partner with whitespace bug): Partner search matcher has " , " typo in card name.
    if oracle_clean_lower.contains("partner with") && dbg.contains(" , ") {
        hits.push(LintHit {
            bug_tag: "partner_with_name_whitespace_typo",
            summary: "Partner with name matcher contains an extraneous space before comma (' , '), preventing library search from matching the partner card.".to_owned(),
            ir_clue: "EnglishCardName contains ' , ' on Partner with card".to_owned(),
        });
    }

    // Lint 10 (CR 603.2c): "Whenever one or more ..." trigger lowered without batched grouping.
    // Walk front face, attached sub-face programs, and delayed event triggers; accept batched
    // TriggerGrouping, CountersChanged, CR 603.8 StateThreshold, and batched AttackTriggerMode.
    fn event_is_inherently_batched(ev: &TriggerEvent) -> bool {
        match ev {
            TriggerEvent::CountersChanged { .. } | TriggerEvent::StateThreshold(_) => true,
            TriggerEvent::Attacks { mode, .. } => matches!(
                mode,
                AttackTriggerMode::GroupSubtype(_)
                    | AttackTriggerMode::GroupTotalPowerAtLeast(_)
                    | AttackTriggerMode::OpponentsAtController { .. }
                    | AttackTriggerMode::AtOpponentOrPlaneswalker
                    | AttackTriggerMode::EquippedAtPlayer
                    | AttackTriggerMode::GroupAtLeast(_)
                    | AttackTriggerMode::GroupAtLeastAtPlayer(_)
                    | AttackTriggerMode::GroupAtLeastAtController(_)
            ),
            TriggerEvent::AnyOf(events) => events.iter().any(event_is_inherently_batched),
            _ => false,
        }
    }
    fn instructions_have_batched_delayed_trigger(insns: &[Instruction]) -> bool {
        insns.iter().any(|ins| match ins {
            Instruction::ScheduleDelayedEventTrigger {
                trigger,
                extra_triggers,
                grouping,
                ..
            } => {
                matches!(
                    grouping,
                    TriggerGrouping::OneOrMoreTogether
                        | TriggerGrouping::OneOrMoreOnceEachTurn
                        | TriggerGrouping::OneOrMoreByPlayer
                ) || event_is_inherently_batched(&trigger.event)
                    || extra_triggers
                        .iter()
                        .any(|t| event_is_inherently_batched(&t.event))
            }
            Instruction::ForEach { body, .. } | Instruction::ForEachPlayerQuery { body, .. } => {
                instructions_have_batched_delayed_trigger(&body.instructions)
            }
            Instruction::RepeatLoop(spec) => {
                instructions_have_batched_delayed_trigger(&spec.body.instructions)
            }
            _ => false,
        })
    }
    fn collect_sub_programs<'a>(prog: &'a Program, out: &mut Vec<&'a Program>) {
        out.push(prog);
        for sub in [
            prog.transform_back.as_deref(),
            prog.nightbound_back.as_deref(),
            prog.modal_back.as_deref(),
            prog.flip_back.as_deref(),
            prog.auxiliary_back.as_deref(),
            prog.siege_back.as_deref(),
            prog.disturb.as_deref().map(|d| &d.back),
        ]
        .into_iter()
        .flatten()
        {
            collect_sub_programs(sub, out);
        }
    }
    let has_one_or_more_trigger_text = oracle_clean_lower.lines().any(|line| {
        let l = line.trim();
        l.starts_with("whenever one or more ")
            || l.contains(", whenever one or more ")
            || l.contains("\u{2014} whenever one or more ")
    });
    if has_one_or_more_trigger_text {
        let mut all_progs = Vec::new();
        collect_sub_programs(program, &mut all_progs);
        let any_triggered_present = all_progs.iter().any(|p| !p.triggered.is_empty());
        if any_triggered_present {
            let any_batched = all_progs.iter().any(|p| {
                p.triggered.iter().any(|tr| {
                    matches!(
                        tr.grouping,
                        TriggerGrouping::OneOrMoreTogether
                            | TriggerGrouping::OneOrMoreOnceEachTurn
                            | TriggerGrouping::OneOrMoreByPlayer
                    ) || event_is_inherently_batched(&tr.condition.event)
                        || instructions_have_batched_delayed_trigger(&tr.body.instructions)
                }) || p
                    .activated
                    .iter()
                    .any(|ab| instructions_have_batched_delayed_trigger(&ab.body.instructions))
                    || matches!(&p.kind, ProgramKind::Spell(sp) if instructions_have_batched_delayed_trigger(&sp.body.instructions))
            }) || dbg.contains("ScheduleDelayedEventTrigger")
                && (dbg.contains("grouping: OneOrMoreTogether")
                    || dbg.contains("grouping: OneOrMoreByPlayer")
                    || dbg.contains("grouping: OneOrMoreOnceEachTurn"));
            if !any_batched {
                hits.push(LintHit {
                    bug_tag: "one_or_more_trigger_not_batched",
                    summary: "Oracle text has a 'Whenever one or more ...' trigger, but every lowered TriggeredAbility uses unbatched grouping (EachOccurrence).".to_owned(),
                    ir_clue: "Program.triggered has no OneOrMoreTogether/OneOrMoreByPlayer grouping".to_owned(),
                });
            }
        }
    }

    // Lints 11-12 (Impulse next-turn expiry & Modal multi-target): retired in v31 because PR #560
    // fixed next-turn expiry (wave3_batch_03, wave4_batch_07) and ModalMultiTargetContext
    // (modal_multitarget_regression, wave3_batch_02) at runtime.

    // Lint 13 (Named tokens): Oracle explicitly names a created token, but TokenDefinition uses TokenName::Default.
    let has_explicit_named_token_text =
        oracle_clean_lower.contains("token named ") || oracle_clean_lower.contains("tokens named ");
    if has_explicit_named_token_text
        && dbg.contains("CreateTokens")
        && dbg.contains("name: Default {")
        && !dbg.contains("name: Specified(")
    {
        hits.push(LintHit {
            bug_tag: "named_token_missing_explicit_name",
            summary: "Oracle text creates an explicitly named token ('token named ...'), but lowered TokenDefinition uses TokenName::Default instead of TokenName::Specified.".to_owned(),
            ir_clue: "CreateTokens with TokenName::Default and no TokenName::Specified".to_owned(),
        });
    }

    // Lint 14 (Role tokens): Role token definition omits EnchantmentSubtype::Aura.
    if dbg.contains("CreateAuraAttached") && dbg.contains("enchantment_subtypes: {Role}") {
        hits.push(LintHit {
            bug_tag: "role_token_missing_aura_subtype",
            summary:
                "Role Aura token TokenDefinition sets enchantment_subtypes: {Role} without Aura."
                    .to_owned(),
            ir_clue: "CreateAuraAttached + enchantment_subtypes: {Role}".to_owned(),
        });
    }

    // Lint 15 (Kicked ETB): retired in v31 because PR #560 resolves EventValue(KickerCount)
    // via before.kicker_choices / characteristics.kicker_counts at runtime
    // (verified by lki_dies_kicker_case_solve and wave4_batch_07).

    // Lint 16 (Remove all counters cost): "Remove all <kind> counters from" lowered as delta: RemoveX.
    if oracle_clean_lower.contains("remove all ")
        && oracle_clean_lower.contains("counters from")
        && dbg.contains("delta: RemoveX")
    {
        hits.push(LintHit {
            bug_tag: "remove_all_counters_cost_lowered_as_remove_x",
            summary: "Activated ability cost 'Remove all ... counters' is lowered with delta: RemoveX instead of removing all counters.".to_owned(),
            ir_clue: "source_cost Counter delta: RemoveX on 'remove all ... counters' card".to_owned(),
        });
    }

    // Lint 17 (Aura selector leak): Aura with static continuous ability referencing "enchanted ..."
    // has a PermanentSelector with attached_to_source: false on a card that only affects the
    // enchanted host (and not global "all ..." / "creatures you control" buffs).
    let is_aura = program
        .enchantment_subtypes
        .iter()
        .any(|st| format!("{st:?}") == "Aura");
    let has_enchanted_static_text = oracle_clean_lower.contains("enchanted creature")
        || oracle_clean_lower.contains("enchanted permanent")
        || oracle_clean_lower.contains("enchanted land")
        || oracle_clean_lower.contains("enchanted artifact")
        || oracle_clean_lower.contains("enchanted player");
    let mentions_broad_board_group = oracle_clean_lower.contains("all creatures")
        || oracle_clean_lower.contains("all permanents")
        || oracle_clean_lower.contains("creatures you control")
        || oracle_clean_lower.contains("permanents you control")
        || oracle_clean_lower.contains("other creatures")
        || oracle_clean_lower.contains("each creature")
        || oracle_clean_lower.contains("each opponent")
        || oracle_clean_lower.contains("each player")
        || oracle_clean_lower.contains("goblin creatures get");
    if is_aura && has_enchanted_static_text && !mentions_broad_board_group {
        let mut static_dbg = String::new();
        if let Some(c) = &program.continuous {
            static_dbg.push_str(&format!("{c:?}"));
        }
        for c in &program.additional_battlefield_abilities {
            static_dbg.push_str(&format!("{c:?}"));
        }
        if static_dbg.contains("attached_to_source: false")
            && !static_dbg.contains("attached_to_source: true")
            && !static_dbg.contains("AttachedHost")
            && !static_dbg.contains("Enchanted")
            && !static_dbg.contains("SourceItself")
        {
            hits.push(LintHit {
                bug_tag: "aura_selector_missing_attached_to_source",
                summary: "Aura has static continuous ability for 'enchanted ...', but its PermanentSelector sets attached_to_source: false and may leak to other permanents.".to_owned(),
                ir_clue: "Aura continuous PermanentSelector has attached_to_source: false".to_owned(),
            });
        }
    }

    // Lint 18 (Case solve trigger): Case intervening-if solve trigger does not recheck on resolution.
    let is_case = card.layout == "case"
        || card
            .faces
            .iter()
            .filter_map(|f| f.type_line.as_deref())
            .any(|tl| tl.contains("Case"));
    if is_case
        && program.triggered.iter().any(|tr| {
            let tr_dbg = format!("{tr:?}");
            tr_dbg.contains("SolveCase")
                && tr_dbg.contains("intervening_if: Some(")
                && tr_dbg.contains("recheck_on_resolution: false")
        })
    {
        hits.push(LintHit {
            bug_tag: "case_solve_trigger_missing_intervening_if_recheck",
            summary: "Case solve trigger sets intervening_if with recheck_on_resolution: false (CR 719.3b requires rechecking the condition on resolution).".to_owned(),
            ir_clue: "Case TriggeredAbility has intervening_if: Some(...) + recheck_on_resolution: false".to_owned(),
        });
    }

    // Lint 19 (Forecast): Forecast hand-reveal ability missing upkeep / once-per-turn activation restriction.
    if oracle_clean_lower.contains("forecast")
        && dbg.contains("RevealSource(SourceFromHand)")
        && program.activation_tables.restrictions.is_empty()
    {
        hits.push(LintHit {
            bug_tag: "forecast_missing_upkeep_and_once_per_turn_restrictions",
            summary: "Forecast ability has RevealSource(SourceFromHand) but ActivationTables.restrictions is empty (missing upkeep timing and once-per-turn limit).".to_owned(),
            ir_clue: "RevealSource(SourceFromHand) with empty activation_tables.restrictions".to_owned(),
        });
    }

    // Lint 20 (SpellCast trigger MV filter): SpellCast trigger puts mana_value in filter.object while min_mana_value is None.
    if program.triggered.iter().any(|tr| {
        let cond_dbg = format!("{:?}", tr.condition);
        cond_dbg.contains("SpellCast")
            && cond_dbg.contains("mana_value: Some(")
            && cond_dbg.contains("min_mana_value: None")
    }) {
        hits.push(LintHit {
            bug_tag: "spell_cast_trigger_ignores_object_clause_mana_value",
            summary: "TriggerEvent::SpellCast stores a mana_value predicate inside filter.object while leaving min_mana_value: None.".to_owned(),
            ir_clue: "SpellCast { mana_value: Some(...), min_mana_value: None }".to_owned(),
        });
    }

    // Lint 21 (Silent drop: Graveyard self-cast): Oracle grants casting this card from graveyard, yet IR has no graveyard cast permission.
    let card_name_lower = card.name.to_ascii_lowercase();
    let mentions_self_graveyard_cast = oracle_clean_lower
        .contains("cast this card from your graveyard")
        || oracle_clean_lower.contains("cast this spell from your graveyard")
        || oracle_clean_lower.contains(&format!("cast {card_name_lower} from your graveyard"))
        || oracle_clean_lower.contains("play this card from your graveyard");
    let has_sticker_graveyard_self_cast = program.sticker_sheet.as_deref().is_some_and(|s| {
        s.ability_rows
            .iter()
            .any(|r| r.graveyard_self_cast.is_some())
    });
    if mentions_self_graveyard_cast
        && program.graveyard_self_cast.is_none()
        && !has_sticker_graveyard_self_cast
        && program.flashback.is_none()
        && program.disturb.is_none()
        && !dbg.contains("GraveyardSelfCast")
        && !dbg.contains("GraveyardSelfConditional")
        && !dbg.contains("GraveyardMatching")
        && !dbg.contains("Escape")
        && !dbg.contains("JumpStart")
        && !dbg.contains("Retrace")
        && !dbg.contains("Mayhem")
        && !dbg.contains("Harmonize")
        && !dbg.contains("PlayPermission")
        && !program.triggered.iter().any(|tr| {
            let tr_dbg = format!("{tr:?}");
            tr_dbg.contains("zone: Graveyard") && tr_dbg.contains("ImmediateCast(")
        })
    {
        hits.push(LintHit {
            bug_tag: "silent_drop_graveyard_self_cast",
            summary: "Oracle text allows casting or playing this card from your graveyard, but compiled Program has no graveyard_self_cast or graveyard play permission.".to_owned(),
            ir_clue: "graveyard_self_cast: None and no GraveyardSelfConditional on self-graveyard-cast card".to_owned(),
        });
    }

    // Lint 22 (Silent drop: Mandatory additional cast cost): Oracle says "As an additional cost to cast this spell", yet no cast cost field is populated across any face.
    if oracle_clean_lower.contains("as an additional cost to cast this spell")
        && !has_additional_cast_cost_ir(program)
        && program.cast_reductions.is_empty()
        && !dbg.contains("AdditionalCastCost")
        && !dbg.contains("ExtraActivationCost")
        && !dbg.contains("CostModifier")
        && !dbg.contains("discard_cast_cost: true")
        && !dbg.contains("sacrifice_creature_cast_cost: true")
        && !dbg.contains("tap_creatures_cast_cost: true")
        && !dbg.contains("extra_cast_costs: [")
        && !dbg.contains("additional_life_cost: Some(")
        && !dbg.contains("CastReduction")
    {
        hits.push(LintHit {
            bug_tag: "silent_drop_additional_cast_cost",
            summary: "Oracle text declares 'As an additional cost to cast this spell', but no extra/additional casting cost field is populated on Program.".to_owned(),
            ir_clue: "all Program additional/extra cast cost fields empty".to_owned(),
        });
    }

    // Lint 23 (Silent drop: Can't be countered): Oracle says "This spell can't be countered" / "<name> can't be countered", yet cannot_be_countered is false.
    let mentions_self_uncounterable = oracle_clean_lower.contains("this spell can't be countered")
        || oracle_clean_lower.contains(&format!("{card_name_lower} can't be countered"));
    if mentions_self_uncounterable
        && !program.cannot_be_countered
        && program.cannot_be_countered_if.is_none()
        && !dbg.contains("cannot_be_countered: true")
        && !dbg.contains("CannotBeCountered")
    {
        hits.push(LintHit {
            bug_tag: "silent_drop_cannot_be_countered",
            summary: "Oracle text states this spell can't be countered (unconditionally or conditionally on cast), but Program.cannot_be_countered is false and no stack-time uncounterable rule exists.".to_owned(),
            ir_clue: "Program.cannot_be_countered == false".to_owned(),
        });
    }

    // Lint 24 (Silent drop: Modal choice): Oracle has "Choose one/two/up to", yet IR has no SpellModes / Modal / PromptChoice.
    let has_modal_header = oracle_clean_lower.contains("choose one \u{2014}")
        || oracle_clean_lower.contains("choose two \u{2014}")
        || oracle_clean_lower.contains("choose one or both \u{2014}")
        || oracle_clean_lower.contains("choose one or more \u{2014}");
    let has_modes_ir = match &program.kind {
        ProgramKind::Spell(spell) => spell.modes.is_some(),
        ProgramKind::Permanent(_) => false,
    } || !program.activation_tables.modes.is_empty()
        || dbg.contains("triggered_modes: Some(")
        || dbg.contains("Modal")
        || dbg.contains("PromptChoice");
    if has_modal_header && !has_modes_ir {
        hits.push(LintHit {
            bug_tag: "silent_drop_modal_choice",
            summary: "Oracle text contains a modal 'Choose ...' header, but compiled Program has no SpellModes, triggered_modes, or PromptChoice.".to_owned(),
            ir_clue: "modes: None and no PromptChoice on modal Oracle text".to_owned(),
        });
    }

    // Lint 25 (Silent drop: Copy spell): Oracle says "Copy target ... spell/ability", yet IR lacks StackOp/CopyForEachOther/CopyTarget.
    let has_copy_spell_text = oracle_clean_lower.contains("copy target instant")
        || oracle_clean_lower.contains("copy target sorcery")
        || oracle_clean_lower.contains("copy target spell")
        || oracle_clean_lower.contains("copy target activated")
        || oracle_clean_lower.contains("copy target triggered");
    if has_copy_spell_text
        && !dbg.contains("StackOp(")
        && !dbg.contains("CopyForEachOther")
        && !dbg.contains("CopySpell")
        && !dbg.contains("CopyStack")
        && !dbg.contains("CopyTarget")
        && !dbg.contains("CopyObject")
    {
        hits.push(LintHit {
            bug_tag: "silent_drop_copy_spell",
            summary: "Oracle text copies a target spell or ability on the stack, but compiled Program contains no StackOp/Copy instruction.".to_owned(),
            ir_clue: "no StackOp/CopyForEachOther/CopyTarget in lowered IR".to_owned(),
        });
    }

    // Lint 26 (Silent drop: Completely empty Program on non-vanilla card):
    // Catches tier1_simple / tier2_medium cards whose entire printed rules text compiled to a no-op.
    if !oracle_trimmed.is_empty() && !has_any_program_behavior(program) {
        hits.push(LintHit {
            bug_tag: "silent_drop_empty_non_vanilla_program",
            summary: "Card has non-empty printed Oracle text, but compiled Program has no keywords, abilities, replacements, continuous effects, or spell instructions.".to_owned(),
            ir_clue: "Program has zero executable behavior despite non-empty oracle_text".to_owned(),
        });
    }

    // Lint 27 (Ratchet: Unexpanded tilde self-reference in TokenCopySpec.override_name):
    // Catches copy-override names like "~'s Warform" that forgot to expand `~` to the card's face name.
    if dbg.contains("override_name: Some(\"~")
        || dbg.contains("override_name: Some(EnglishCardName(\"~")
    {
        hits.push(LintHit {
            bug_tag: "token_copy_unexpanded_tilde_name",
            summary: "TokenCopySpec.override_name contains an unexpanded '~' self-reference instead of the card's face name.".to_owned(),
            ir_clue: "TokenCopySpec { override_name: Some(\"~...\") }".to_owned(),
        });
    }

    // Lint 28 (Ratchet: Triggered modal ability with unconditional "at random" dropped `random: true`):
    // Catches triggered "choose one at random" abilities (e.g. Cult of Skaro) where lowering
    // hardcoded `TriggeredModes { random: false }`. Skips conditional overrides like
    // "choose one at random. If ..., you choose one instead." (e.g. Typhoid Mary, Fractured).
    if (oracle_lower.contains("choose one at random")
        || oracle_lower.contains("choose two at random")
        || oracle_lower.contains("chosen at random"))
        && !oracle_lower.contains("choose one instead")
        && !oracle_lower.contains("choose two instead")
        && dbg.contains("TriggeredModes {")
        && program
            .triggered
            .iter()
            .any(|t| t.body.triggered_modes().is_some_and(|m| !m.random))
    {
        hits.push(LintHit {
            bug_tag: "random_modal_trigger_flag_lost",
            summary: "Triggered modal ability says 'at random' in Oracle text, but TriggeredModes.random is false.".to_owned(),
            ir_clue: "TriggeredModes { random: false }".to_owned(),
        });
    }

    // Lint 29 (Ratchet: "enchanted/equipped <type>" activation-cost modifier inverted to ATTACHED_TO_SOURCE):
    // Catches Aura/Equipment cost modifiers (e.g. Strong Back) that used ATTACHED_TO_SOURCE
    // (checking p.attached_to == src) instead of SourceRelation::AttachedToSelf.
    if (oracle_lower.contains("targeting enchanted creature")
        || oracle_lower.contains("enchanted creature's activated abilities")
        || oracle_lower.contains("equipped creature's activated abilities"))
        && dbg.contains("ActivationCostModifier")
        && dbg.contains("ATTACHED_TO_SOURCE")
    {
        hits.push(LintHit {
            bug_tag: "enchanted_host_filter_inverted",
            summary: "Aura/Equipment activation-cost modifier targets/scopes enchanted/equipped host, but lowered with ATTACHED_TO_SOURCE instead of SourceRelation::AttachedToSelf.".to_owned(),
            ir_clue: "ActivationCostModifier with ATTACHED_TO_SOURCE".to_owned(),
        });
    }

    // Lint 30 (Ratchet: CR 106.1b "mana of any type" lowered with include_colorless: false):
    // Catches mana abilities/effects saying "mana of any type that ..." (e.g. Horizon of Progress)
    // that accidentally erased colorless mana support.
    if oracle_lower.contains("mana of any type that") && dbg.contains("include_colorless: false") {
        hits.push(LintHit {
            bug_tag: "any_type_mana_dropped_colorless",
            summary: "Oracle text specifies 'mana of any type that ...' (CR 106.1b includes colorless), but compiled IR has include_colorless: false.".to_owned(),
            ir_clue: "ProducibleByFilter/FilterProducible { include_colorless: false }".to_owned(),
        });
    }

    let mut all_programs = Vec::new();
    collect_sub_programs(program, &mut all_programs);

    // Lint 31 (Ratchet: "put into your graveyard" destination owner dropped -> AnyParticipant):
    if oracle_lower.contains("put into your graveyard")
        && !oracle_lower.contains("into a graveyard")
        && !oracle_lower.contains("into an opponent's graveyard")
        && !oracle_lower.contains("into a player's graveyard")
        && !oracle_lower.contains("into any graveyard")
        && dbg.contains("PutIntoGraveyard {")
        && dbg.contains("player: AnyParticipant")
    {
        let has_unscoped = all_programs.iter().any(|prog| {
            prog.triggered.iter().any(|trig| {
                matches!(
                    trig.condition.event,
                    spellwake_engine::program::TriggerEvent::PutIntoGraveyard {
                        subject,
                        player: spellwake_engine::program::PlayerRelation::AnyParticipant,
                        ..
                    } if subject != spellwake_engine::program::ObjectFilter::self_object()
                )
            })
        });
        if has_unscoped {
            hits.push(LintHit {
                bug_tag: "put_into_your_graveyard_wrong_player_scope",
                summary: "Oracle text scopes trigger to 'put into your graveyard', but compiled PutIntoGraveyard trigger uses PlayerRelation::AnyParticipant.".to_owned(),
                ir_clue: "TriggerEvent::PutIntoGraveyard { player: AnyParticipant }".to_owned(),
            });
        }
    }

    // Lint 32 (Ratchet: multi-face / linked-exile reader with zero link_to_source: true writes):
    if dbg.contains("LinkedExile {")
        && dbg.contains("link_to_source: false")
        && !dbg.contains("link_to_source: true")
        && !dbg.contains("link_group: Some(")
    {
        hits.push(LintHit {
            bug_tag: "linked_exile_reader_missing_linked_write",
            summary: "Program reads ObjectQuery::LinkedExile across one of its faces, yet all Exile ZoneOps have link_to_source: false.".to_owned(),
            ir_clue: "LinkedExile with only link_to_source: false".to_owned(),
        });
    }

    // Lint 33 (Ratchet: OpeningHandAction::RevealAndExecute delayed event trigger expires turn 1):
    if let spellwake_engine::program::OpeningHandAction::RevealAndExecute(insns) =
        &program.opening_hand_action
        && !oracle_lower.contains("this turn")
        && !oracle_lower.contains("until end of turn")
        && insns.iter().any(|ins| {
            matches!(
                ins,
                spellwake_engine::program::Instruction::ScheduleDelayedEventTrigger {
                    expires: spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn,
                    ..
                }
            )
        })
    {
        hits.push(LintHit {
            bug_tag: "opening_hand_delayed_event_trigger_expires_eot",
            summary: "Opening-hand RevealAndExecute delayed event trigger expires UntilEndOfTurn even though Oracle text specifies no end-of-turn duration.".to_owned(),
            ir_clue: "OpeningHandAction::RevealAndExecute { expires: UntilEndOfTurn }".to_owned(),
        });
    }

    // Lint 34 (Ratchet: CR 700.4 SelfObject dies trigger forced to DiesTriggerMode::Creature):
    if all_programs.iter().any(|prog| {
        prog.triggered.iter().any(|trig| {
            matches!(
                trig.condition.event,
                spellwake_engine::program::TriggerEvent::Dies {
                    subject,
                    mode: spellwake_engine::program::DiesTriggerMode::Creature,
                } if subject == spellwake_engine::program::ObjectFilter::self_object()
            )
        })
    }) {
        hits.push(LintHit {
            bug_tag: "self_dies_trigger_forces_creature_mode",
            summary: "SelfObject dies trigger lowered with DiesTriggerMode::Creature instead of DiesTriggerMode::Permanent (CR 700.4).".to_owned(),
            ir_clue: "TriggerEvent::Dies { subject: SelfObject, mode: Creature }".to_owned(),
        });
    }

    // Lint 35 (Ratchet: multiplayer "during their turn" trigger lowered as Not(IsYourTurn)):
    if (oracle_lower.contains("during their turn")
        || oracle_lower.contains("during each of their turns"))
        && !oracle_lower.contains("during an opponent's turn")
        && !oracle_lower.contains("during each opponent's turn")
        && !oracle_lower.contains("during opponents' turns")
        && dbg.contains("Not(PlayerIsActivePlayer(Controller))")
    {
        hits.push(LintHit {
            bug_tag: "during_their_turn_trigger_uses_not_your_turn",
            summary: "Trigger specifies 'during their turn', but compiled IR checks Not(PlayerIsActivePlayer(Controller)) instead of PlayerIsActivePlayer(UniqueRelatedPlayer).".to_owned(),
            ir_clue: "Not(PlayerIsActivePlayer(Controller))".to_owned(),
        });
    }

    // Lint 36 (Ratchet: inline "you may pay <cost> any number of times" dropped RepeatLoop):
    if oracle_clean_lower.contains("you may pay ")
        && oracle_clean_lower.contains(" any number of times")
        && !oracle_clean_lower.contains("as an additional cost")
        && !dbg.contains("RepeatLoop(")
    {
        hits.push(LintHit {
            bug_tag: "pay_any_number_of_times_not_in_repeat_loop",
            summary: "Oracle text has 'you may pay <cost> any number of times', but compiled IR contains no RepeatLoop.".to_owned(),
            ir_clue: "Missing RepeatLoop for repeated inline cost payment".to_owned(),
        });
    }

    // Lint 37 (Ratchet: CR 603.7c delayed-step state tracks must be instance-scoped):
    if (dbg.contains("v2:delayed_x:") || dbg.contains("v2:delayed-ctrl:"))
        && !dbg.contains("ResolvingInstance {")
    {
        hits.push(LintHit {
            bug_tag: "delayed_step_track_not_instance_scoped",
            summary: "Delayed step trigger uses a v2:delayed_x/v2:delayed-ctrl state track without StateTrackScope::ResolvingInstance (CR 603.7c cross-instance overwrite risk).".to_owned(),
            ir_clue: "v2:delayed_x / v2:delayed-ctrl without ResolvingInstance".to_owned(),
        });
    }

    // Lint 38 (Ratchet: CR 701.54a Time Travel must lower to a 3-pile Partition prompt):
    if (oracle_clean_lower.contains("time travel.")
        || oracle_clean_lower.contains("time travel,")
        || oracle_clean_lower.contains("time travel ")
        || oracle_clean_lower.ends_with("time travel"))
        && !oracle_clean_lower.contains("whenever you time travel")
        && !oracle_clean_lower.contains("if you would time travel")
        && !dbg.contains("pile_count: 3")
    {
        hits.push(LintHit {
            bug_tag: "time_travel_not_partition_prompt",
            summary: "Card performs Time Travel (CR 701.54a) without emitting a 3-pile PromptDomain::Partition across battlefield permanents and suspended exiled cards.".to_owned(),
            ir_clue: "Missing pile_count: 3 Partition for TimeTravel".to_owned(),
        });
    }

    // Lint 39 (Ratchet: atomic CR 701.10 life-with-P/T exchange must emit ExchangeWithStat):
    if (oracle_clean_lower.contains("exchange your life total with")
        || oracle_clean_lower.contains("exchange target opponent's life total with"))
        && (oracle_clean_lower.contains("'s toughness") || oracle_clean_lower.contains("'s power"))
        && !dbg.contains("ExchangeWithStat")
    {
        hits.push(LintHit {
            bug_tag: "exchange_life_with_stat_not_atomic",
            summary: "Card exchanges a player's life total with a creature's power/toughness without atomic LifeOp::ExchangeWithStat (CR 701.10).".to_owned(),
            ir_clue: "Missing ExchangeWithStat".to_owned(),
        });
    }

    // Lint 40 (Ratchet: "target triggered ability" must set triggered_only: true on SpellFilter):
    if oracle_clean_lower.contains("target triggered ability")
        && !oracle_clean_lower.contains("activated or triggered ability")
        && !oracle_clean_lower.contains("triggered or activated ability")
        && !dbg.contains("triggered_only: true")
    {
        hits.push(LintHit {
            bug_tag: "triggered_ability_target_missing_triggered_only",
            summary: "Card targets a triggered ability specifically, but compiled IR lacks triggered_only: true on SpellFilter.".to_owned(),
            ir_clue: "Missing triggered_only: true".to_owned(),
        });
    }

    // Lint 41 (Ratchet: InheritZoneAbilities with EXILED_WITH_SELF must scan LinkedExile, not AnyBattlefield):
    let has_exiled_inherit_on_battlefield = program
        .continuous
        .iter()
        .chain(program.additional_battlefield_abilities.iter())
        .any(|ab| {
            let spellwake_engine::characteristics::StaticContinuousAbility::Battlefield {
                parts,
                ..
            } = ab
            else {
                return false;
            };
            parts.0.iter().any(|part| {
                matches!(
                    part,
                    spellwake_engine::characteristics::StaticPart::InheritZoneAbilities {
                        zone: spellwake_engine::characteristics::StaticZone::AnyBattlefield,
                        filter,
                        ..
                    } if filter.has_flag(spellwake_engine::program::ObjectFilterFlags::EXILED_WITH_SELF)
                )
            })
        });
    if has_exiled_inherit_on_battlefield {
        hits.push(LintHit {
            bug_tag: "inherit_exiled_with_self_wrong_zone",
            summary: "Static InheritZoneAbilities with EXILED_WITH_SELF scans AnyBattlefield instead of StaticZone::LinkedExile.".to_owned(),
            ir_clue: "InheritZoneAbilities { zone: AnyBattlefield, filter: EXILED_WITH_SELF }".to_owned(),
        });
    }

    // Lint 42 (Ratchet: CR 603.12 "When <flt> is/are exiled this way, ..." must lower to EmitReflexiveTrigger):
    if (oracle_clean_lower.contains("is exiled this way,")
        || oracle_clean_lower.contains("are exiled this way,"))
        && oracle_clean_lower.contains("when ")
        && dbg.contains("ScheduleDelayedEventTrigger { trigger: TriggerSpec { event: Exiled")
        && !dbg.contains("EmitReflexiveTrigger")
    {
        hits.push(LintHit {
            bug_tag: "exiled_this_way_delayed_after_exile",
            summary: "CR 603.12 'When ... is/are exiled this way' reflexive trigger lowered to post-exile ScheduleDelayedEventTrigger instead of EmitReflexiveTrigger.".to_owned(),
            ir_clue: "ScheduleDelayedEventTrigger(Exiled) without EmitReflexiveTrigger".to_owned(),
        });
    }

    // Lint 43 (Ratchet: "untap this creature, then transform it" must transform Source, not a prior Bound moved card):
    if oracle_clean_lower.contains("untap this creature, then transform it")
        && dbg.contains("op: Orientation(Transform)")
        && dbg.contains("source: Bound(")
        && !dbg.contains("source: Source, selection: All, op: Orientation(Transform)")
    {
        hits.push(LintHit {
            bug_tag: "self_mutate_then_transform_it_bound_card",
            summary: "Follow-up 'then transform it' after 'untap this creature' bound to a prior moved card instead of ObjectQuery::Source.".to_owned(),
            ir_clue: "Orientation(Transform) targeting Bound instead of Source".to_owned(),
        });
    }

    // Collect every executable instruction slice across all sub-programs for body-scoped lints.
    let mut body_slices: Vec<&[Instruction]> = Vec::new();
    for prog in &all_programs {
        if let ProgramKind::Spell(sp) = &prog.kind {
            body_slices.push(&sp.body.instructions);
            if let Some(modes) = &sp.modes {
                if let Some(prefix) = &modes.prefix {
                    body_slices.push(&prefix.instructions);
                }
                for body in &modes.additional {
                    body_slices.push(&body.instructions);
                }
                if let Some(suffix) = &modes.suffix {
                    body_slices.push(&suffix.instructions);
                }
            }
        }
        for ab in &prog.activated {
            body_slices.push(&ab.body.instructions);
        }
        for tr in &prog.triggered {
            body_slices.push(&tr.body.instructions);
        }
    }

    // Lint 44 (Ratchet: "loses all other card types" without "abilities" must not remove abilities):
    // Catches type-overwriting continuous effects (e.g. Swift Reconfiguration) that accidentally
    // emitted AbilityRemoval::All or NonMana when Oracle text only strips card types, not abilities.
    if (oracle_clean_lower.contains("loses all other card types")
        || oracle_clean_lower.contains("lose all other card types"))
        && !oracle_clean_lower.contains("types and abilities")
        && !oracle_clean_lower.contains("loses all abilities")
        && !oracle_clean_lower.contains("lose all abilities")
        && !oracle_clean_lower.contains("loses all other abilities")
        && !oracle_clean_lower.contains("lose all other abilities")
        && !oracle_clean_lower.contains("with no abilities")
        && (dbg.contains("ability_removal: Some(All)")
            || dbg.contains("ability_removal: Some(NonMana)"))
    {
        hits.push(LintHit {
            bug_tag: "loses_other_types_drops_abilities",
            summary: "Oracle text says 'loses all other card types' without removing abilities, yet compiled IR emits AbilityRemoval::All or NonMana.".to_owned(),
            ir_clue: "ability_removal: Some(All|NonMana) on type-only removal card".to_owned(),
        });
    }

    // Lint 45 (Ratchet: BoundStat(Power|Toughness) must not read a DrawCards.bind_drawn binding):
    // Catches cards like Momentous Fall / Life's Legacy where DrawCards overwrote the last-moved
    // binding so a subsequent toughness/power read inspected the drawn cards instead of the creature.
    let reads_drawn_as_pt = body_slices.iter().any(|insns| {
        let drawn_ids: Vec<u16> = insns
            .iter()
            .filter_map(|ins| match ins {
                Instruction::DrawCards(spec) => spec.bind_drawn.map(|b| b.0),
                _ => None,
            })
            .collect();
        if drawn_ids.is_empty() {
            return false;
        }
        let body_dbg = format!("{insns:?}");
        drawn_ids.iter().any(|id| {
            let prefix = format!("BoundStat {{ binding: BindingId({id}), stat: ");
            body_dbg.contains(&format!("{prefix}Power"))
                || body_dbg.contains(&format!("{prefix}Toughness"))
                || body_dbg.contains(&format!("{prefix}BasePower"))
                || body_dbg.contains(&format!("{prefix}BaseToughness"))
        })
    });
    if reads_drawn_as_pt {
        hits.push(LintHit {
            bug_tag: "bound_stat_reads_drawn_binding",
            summary: "Body reads Power/Toughness via BoundStat from a BindingId produced by DrawCards.bind_drawn instead of the referenced creature.".to_owned(),
            ir_clue: "BoundStat { binding: <DrawCards.bind_drawn>, stat: Power|Toughness }".to_owned(),
        });
    }

    // Lint 46 (Ratchet: ImmediateCast with bind_succeeded: None followed by BoundBool BranchCondition):
    // Catches "You may cast that card. If you don't, ..." (e.g. Chandra, Torch of Defiance) where
    // ImmediateCast failed to bind its cast outcome so the branch checked an earlier Exile binding.
    // Scans forward across pre-init ZoneOp(ZoneDest::None) instructions emitted by lower_if_previous.
    let stale_cast_branch = body_slices.iter().any(|insns| {
        insns.iter().enumerate().any(|(idx, ins)| {
            let is_unbound_immediate_cast = matches!(
                ins,
                Instruction::StackOp(spec)
                    if matches!(
                        &spec.op,
                        spellwake_engine::toolbox::StackOpKind::ImmediateCast(imm)
                            if imm.bind_succeeded.is_none() && imm.bind_cast_as_spell.is_none()
                    )
            );
            if !is_unbound_immediate_cast {
                return false;
            }
            for next_ins in &insns[idx + 1..] {
                match next_ins {
                    Instruction::ZoneOp(spec)
                        if matches!(
                            spec.destination,
                            spellwake_engine::toolbox::ZoneDest::None
                        ) =>
                    {
                        continue;
                    }
                    Instruction::BranchCondition { condition, .. } => {
                        let cond_dbg = format!("{condition:?}");
                        return cond_dbg.contains("BoundBool");
                    }
                    _ => return false,
                }
            }
            false
        })
    });
    if stale_cast_branch {
        hits.push(LintHit {
            bug_tag: "immediate_cast_branch_uses_stale_bool",
            summary: "StackOp(ImmediateCast) leaves bind_succeeded: None before a BranchCondition testing BoundBool, causing the branch to test a prior instruction instead of whether the cast happened.".to_owned(),
            ir_clue: "ImmediateCast { bind_succeeded: None } followed by BranchCondition(BoundBool)".to_owned(),
        });
    }

    // Lint 47 (Ratchet: "from among those cards" after LookOnly/RevealOnly + Sacrifice/Destroy):
    // Catches Birthing Ritual-style bodies where PromptChoice(BoundFiltered) references the
    // sacrificed permanent's binding instead of the earlier LookOnly/RevealOnly card pool.
    if oracle_clean_lower.contains("from among those cards")
        || oracle_clean_lower.contains("from among them")
    {
        let binds_sac_instead_of_look = body_slices.iter().any(|insns| {
            let mut look_ids: Vec<u16> = Vec::new();
            let mut sac_ids: Vec<u16> = Vec::new();
            for ins in *insns {
                if let Instruction::ZoneOp(spec) = ins
                    && let Some(b) = spec.bind_moved
                {
                    match &spec.destination {
                        spellwake_engine::toolbox::ZoneDest::LookOnly { .. }
                        | spellwake_engine::toolbox::ZoneDest::RevealOnly => {
                            look_ids.push(b.0);
                        }
                        spellwake_engine::toolbox::ZoneDest::Graveyard {
                            semantics:
                                spellwake_engine::toolbox::GraveyardSemantics::Sacrifice
                                | spellwake_engine::toolbox::GraveyardSemantics::Destroy { .. },
                        } => {
                            sac_ids.push(b.0);
                        }
                        _ => {}
                    }
                }
            }
            if look_ids.is_empty() || sac_ids.is_empty() {
                return false;
            }
            let body_dbg = format!("{insns:?}");
            sac_ids.iter().any(|sid| {
                !look_ids.contains(sid)
                    && body_dbg.contains(&format!("BoundFiltered {{ binding: BindingId({sid})"))
            })
        });
        if binds_sac_instead_of_look {
            hits.push(LintHit {
                bug_tag: "among_those_cards_bound_to_sacrifice_instead_of_look",
                summary: "PromptChoice(BoundFiltered) for 'from among those cards' binds a Sacrifice/Destroy binding instead of the earlier LookOnly/RevealOnly card pool.".to_owned(),
                ir_clue: "BoundFiltered referencing Sacrifice/Destroy bind_moved while LookOnly/RevealOnly exists".to_owned(),
            });
        }
    }

    // Lint 48 (Ratchet: canonical non-creature subtype shadowed by playtest/Un-set creature vocab):
    // Catches unqualified subtype references like "for each Locus you control" (Trenchpost,
    // Cloudpost, Glimmerpost) lowering to a CreatureTypeId when the same token exists in
    // EXTRA_CREATURE_SUBTYPES (e.g. Swarm of Locus).
    let face_type_tokens: Vec<Vec<String>> = card
        .faces
        .iter()
        .filter_map(|f| f.type_line.as_deref())
        .map(|tl| {
            tl.to_ascii_lowercase()
                .split(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '\'')
                .filter(|w| !w.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .collect();
    let shadowed_noncreature_subtype =
        vocabulary
            .members()
            .iter()
            .enumerate()
            .find_map(|(ord, label)| {
                let lower = label.to_ascii_lowercase();
                let is_canonical_noncreature = matches!(
                    lower.as_str(),
                    "plains"
                        | "island"
                        | "swamp"
                        | "mountain"
                        | "forest"
                        | "desert"
                        | "dimension"
                        | "gate"
                        | "lair"
                        | "locus"
                        | "mine"
                        | "power-plant"
                        | "sphere"
                        | "tower"
                        | "urza's"
                        | "cave"
                        | "town"
                        | "planet"
                        | "attraction"
                        | "blood"
                        | "bobblehead"
                        | "book"
                        | "clue"
                        | "communicator"
                        | "contraption"
                        | "equipment"
                        | "food"
                        | "fortification"
                        | "gold"
                        | "incubator"
                        | "junk"
                        | "lander"
                        | "map"
                        | "mutagen"
                        | "powerstone"
                        | "shard"
                        | "spacecraft"
                        | "treasure"
                        | "vehicle"
                        | "aura"
                        | "background"
                        | "plan"
                        | "cartouche"
                        | "case"
                        | "class"
                        | "curse"
                        | "role"
                        | "room"
                        | "rune"
                        | "saga"
                        | "shrine"
                        | "adventure"
                        | "arcane"
                        | "lesson"
                        | "trap"
                        | "omen"
                )
                    || spellwake_engine::program::PlaneswalkerSubtype::ALL
                        .iter()
                        .any(|pw| pw.label().eq_ignore_ascii_case(&lower));
                if !is_canonical_noncreature {
                    return None;
                }
                // Skip genuine playtest/Un-set creatures that intentionally carry that creature subtype
                // on the same face (e.g. Swarm of Locus: "Creature — Insect Locus") or explicitly say
                // "<sub_lower> creature".
                let is_creature_face_with_sub = face_type_tokens.iter().any(|tokens| {
                    tokens.iter().any(|t| t == "creature" || t == "kindred")
                        && tokens.iter().any(|t| t == &lower)
                });
                let mentions_as_creature = oracle_clean_lower
                    .contains(&format!("{lower} creature"))
                    || oracle_clean_lower.contains(&format!("{lower} creatures"));
                if is_creature_face_with_sub || mentions_as_creature {
                    return None;
                }
                let needle = format!("CreatureTypeId {{ ordinal: {ord} }}");
                if dbg.contains(&needle) {
                    Some((label.as_str(), ord))
                } else {
                    None
                }
            });
    if let Some((label, ord)) = shadowed_noncreature_subtype {
        hits.push(LintHit {
            bug_tag: "noncreature_subtype_shadowed_by_creature_vocab",
            summary: format!(
                "Canonical non-creature subtype '{label}' lowered as CreatureTypeId {{ ordinal: {ord} }} instead of its non-creature subtype."
            ),
            ir_clue: format!("CreatureTypeId {{ ordinal: {ord} }} for '{label}'"),
        });
    }

    // Lint 49 (Ratchet: Beseech the Mirror class — ImmediateCast followed by WasCast):
    // When a spell/ability lets you optionally cast a card via `ImmediateCast` and then tests
    // "If you don't cast it this way" / "If that card isn't cast", testing `WasCast`
    // checks whether the resolving spell itself was cast rather than whether `ImmediateCast`
    // actually cast the inner card.
    let cast_followed_by_source_was_cast = body_slices.iter().any(|insns| {
        insns.windows(2).any(|w| {
            matches!(
                &w[0],
                Instruction::StackOp(spec)
                    if matches!(
                        spec.op,
                        spellwake_engine::toolbox::StackOpKind::ImmediateCast(_)
                    )
            ) && matches!(
                &w[1],
                Instruction::BranchCondition { condition, .. }
                    if format!("{condition:?}").contains("WasCast")
            )
        })
    });
    if cast_followed_by_source_was_cast {
        hits.push(LintHit {
            bug_tag: "immediate_cast_followed_by_source_was_cast",
            summary: "StackOp(ImmediateCast) is immediately followed by a BranchCondition testing WasCast instead of the ImmediateCast's bind_succeeded binding.".to_owned(),
            ir_clue: "ImmediateCast followed by BranchCondition(WasCast)".to_owned(),
        });
    }

    // Lint 50 (Ratchet: Yawgmoth's Will / Gaea's Will class — OptionalSequence wrapping PlayPermission):
    // A duration-scoped `PlayPermission` is already permissive ("you may play ..."); wrapping it
    // in `OptionalSequence { instructions: 1 }` forces an unnecessary yes/no prompt on resolution.
    let optional_wraps_play_perm = body_slices.iter().any(|insns| {
        insns.windows(2).any(|w| {
            matches!(
                &w[0],
                Instruction::OptionalSequence {
                    instructions: 1,
                    ..
                }
            ) && matches!(
                &w[1],
                Instruction::ApplyContinuous(spec)
                    if matches!(
                        spec.payload,
                        spellwake_engine::toolbox::ContinuousPayload::PlayPermission { .. }
                    )
            )
        })
    });
    if optional_wraps_play_perm {
        hits.push(LintHit {
            bug_tag: "optional_sequence_wrapping_play_permission",
            summary: "OptionalSequence { instructions: 1 } wraps a duration-scoped PlayPermission, forcing a redundant yes/no prompt on resolution.".to_owned(),
            ir_clue: "OptionalSequence { instructions: 1 } before ApplyContinuous(PlayPermission)".to_owned(),
        });
    }

    // Lint 51 (Ratchet: Valgavoth class — "play/cast cards exiled with ~" missing linked_to_source):
    // Cards granting static permission to play/cast cards exiled with self must set
    // `linked_to_source: true` so unrelated cards in exile are not playable.
    if (oracle_clean_lower.contains("may play cards exiled with")
        || oracle_clean_lower.contains("may cast spells from among cards exiled with")
        || oracle_clean_lower
            .contains("may play lands and cast spells from among cards exiled with"))
        && !oracle_clean_lower.contains("counter on it")
        && !oracle_clean_lower.contains("counters on them")
    {
        let exile_perm_unlinked = program
            .continuous
            .iter()
            .chain(program.additional_battlefield_abilities.iter())
            .any(|ab| {
                matches!(
                    ab,
                    spellwake_engine::characteristics::StaticContinuousAbility::CastPermission {
                        permission:
                            spellwake_engine::characteristics::CastPermissionRule::ZoneCastExt(spec),
                        ..
                    } if spec
                        .zones
                        .contains(&spellwake_engine::characteristics::CastPermissionZone::Exile)
                        && !spec.linked_to_source
                )
            });
        if exile_perm_unlinked {
            hits.push(LintHit {
                bug_tag: "exiled_with_self_missing_linked_to_source",
                summary: "Static exile cast/play permission for 'cards exiled with ~' has linked_to_source: false, allowing unrelated cards in exile to be played.".to_owned(),
                ir_clue: "ZoneCastExt { zones: [Exile], linked_to_source: false }".to_owned(),
            });
        }
    }

    // Lint 52 (Ratchet: The Darkness Crystal class — targeting "card exiled with ~" in wrong zone):
    // Targeting a card exiled with self must use `TargetZone::Exile`, never Battlefield or Graveyard.
    if oracle_clean_lower.contains("target creature card exiled with")
        || oracle_clean_lower.contains("target card exiled with")
        || oracle_clean_lower.contains("target nonland card exiled with")
        || oracle_clean_lower.contains("target permanent card exiled with")
    {
        let all_bodies = program
            .activated
            .iter()
            .map(|a| &a.body)
            .chain(program.triggered.iter().map(|t| &t.body))
            .chain(match &program.kind {
                spellwake_engine::program::ProgramKind::Spell(s) => Some(&s.body),
                _ => None,
            });
        let wrong_exile_target = all_bodies.into_iter().any(|body| {
            let tdbg = format!("{:?}", body.target);
            (tdbg.contains("EXILED_WITH_SELF") || tdbg.contains("LinkedExile"))
                && !tdbg.contains("zone: Exile")
                && (tdbg.contains("zone: Battlefield") || tdbg.contains("Graveyard"))
        });
        if wrong_exile_target {
            hits.push(LintHit {
                bug_tag: "exiled_with_self_target_wrong_zone",
                summary: "Target for 'card exiled with ~' lowered to Battlefield/Graveyard instead of TargetZone::Exile.".to_owned(),
                ir_clue: "BodyTarget with EXILED_WITH_SELF/LinkedExile in non-Exile zone".to_owned(),
            });
        }
    }

    // Lint 53 (Ratchet: Leyline of the Void / Dauthi Voidwalker / Valgavoth class):
    // "If a card would be put into ... graveyard from anywhere, exile it instead" applies only to
    // cards (`ZoneObjectKind::Card`), NOT tokens (`Either`), so creature tokens still trigger dies.
    if (oracle_clean_lower.contains("if a card would be put into")
        || oracle_clean_lower.contains("if a card you don't own would be put into")
        || oracle_clean_lower.contains("if a card an opponent owns would be put into"))
        && oracle_clean_lower.contains("graveyard")
        && oracle_clean_lower.contains("exile it instead")
        && !oracle_clean_lower.contains("card or token")
    {
        let card_gy_uses_either = program.zone_replacements.iter().any(|zr| {
            zr.destination == spellwake_engine::program::PublicZoneDestination::Graveyard
                && zr.replace_with == spellwake_engine::program::PublicZoneDestination::Exile
                && zr.objects == spellwake_engine::program::ZoneObjectKind::Either
        });
        if card_gy_uses_either {
            hits.push(LintHit {
                bug_tag: "zone_replacement_card_uses_either",
                summary: "Graveyard-to-exile replacement says 'If a card would be put into a graveyard' but lowered with objects: Either instead of Card (incorrectly exiling tokens).".to_owned(),
                ir_clue: "ZoneReplacementAbility { objects: Either } for 'if a card'".to_owned(),
            });
        }
    }

    // Lint 54 (Ratchet: Lathril, Blade of the Elves class — `{T}, Tap N untapped <X>` missing exclude_source):
    // When an activated ability requires both `{T}` and tapping N untapped permanents, tapping the
    // source itself must not double-count toward the N permanents (`exclude_source: true`).
    let tap_self_and_others_missing_exclude = program.activated.iter().any(|ab| {
        matches!(
            ab.source_cost,
            spellwake_engine::activated::SourceCost::TapPermanents {
                tap_source: true,
                exclude_source: false,
                ..
            }
        )
    });
    if tap_self_and_others_missing_exclude {
        hits.push(LintHit {
            bug_tag: "tap_permanents_tap_source_missing_exclude_source",
            summary: "Activated ability costs both {T} and TapPermanents, but TapPermanents has exclude_source: false (allowing the source to double-count for both).".to_owned(),
            ir_clue: "cost.tap: true with SourceCost::TapPermanents { exclude_source: false }".to_owned(),
        });
    }

    // Lint 55 (Ratchet: Utopia Sprawl class — Aura "Whenever enchanted <X> is tapped for mana" missing attached_host):
    let is_aura = card
        .faces
        .iter()
        .filter_map(|f| f.type_line.as_deref())
        .any(|tl| tl.to_ascii_lowercase().contains("aura"));
    if is_aura
        && oracle_clean_lower.contains("whenever enchanted ")
        && oracle_clean_lower.contains("is tapped for mana")
    {
        let bad_aura_mana_trig = program.triggered.iter().any(|t| match &t.condition.event {
            spellwake_engine::program::TriggerEvent::PlayerAction {
                action:
                    spellwake_engine::program::PlayerTriggerAction::PermanentTappedForMana(filter),
                ..
            }
            | spellwake_engine::program::TriggerEvent::ScopedPlayerAction {
                action:
                    spellwake_engine::program::PlayerTriggerAction::PermanentTappedForMana(filter),
                ..
            } => {
                let fdbg = format!("{filter:?}");
                !fdbg.contains("AttachedToSelf")
                    && !fdbg.contains("AttachedToSource")
                    && !fdbg.contains("attached_host: Some(")
            }
            _ => false,
        });
        if bad_aura_mana_trig {
            hits.push(LintHit {
                bug_tag: "permanent_tapped_for_mana_aura_missing_attached",
                summary: "Aura trigger 'Whenever enchanted <X> is tapped for mana' lowered PermanentTappedForMana without an attached_host / AttachedToSelf filter.".to_owned(),
                ir_clue: "PermanentTappedForMana missing AttachedToSelf on Aura".to_owned(),
            });
        }
    }

    // Lint 56 (Ratchet: Valgavoth class — Ward multi-permanent sacrifice missing require_exact_min):
    if oracle_clean_lower.contains("ward—sacrifice ")
        && !oracle_clean_lower.contains("ward—sacrifice a ")
        && !oracle_clean_lower.contains("ward—sacrifice an ")
        && !oracle_clean_lower.contains("ward—sacrifice one ")
        && dbg.contains("require_exact_min: false")
    {
        let ward_bad_sac = program.triggered.iter().any(|t| {
            let ev_dbg = format!("{:?}", t.condition.event);
            let body_dbg = format!("{:?}", t.body.instructions);
            ev_dbg.contains("BecomesTarget")
                && body_dbg.contains("require_exact_min: false")
                && body_dbg.contains("semantics: Sacrifice")
        });
        if ward_bad_sac {
            hits.push(LintHit {
                bug_tag: "ward_multi_sacrifice_missing_require_exact_min",
                summary: "Ward with multi-permanent sacrifice lowered with require_exact_min: false, allowing opponents to pay Ward by sacrificing fewer permanents than required.".to_owned(),
                ir_clue: "Ward sacrifice prompt with require_exact_min: false".to_owned(),
            });
        }
    }

    // Lint 57 (Ratchet: Terrasymbiosis / Exemplar of Light class):
    // "Whenever you put one or more ... counters on" must set `by_controller_only: true`.
    if (oracle_clean_lower.contains("whenever you put one or more")
        || oracle_clean_lower.contains("whenever you put a "))
        && oracle_clean_lower.contains("counter")
    {
        let bad_counter_trig = program.triggered.iter().any(|t| {
            matches!(
                &t.condition.event,
                spellwake_engine::program::TriggerEvent::CountersChanged {
                    kind: spellwake_engine::program::CounterTriggerKind::PlusOnePlaced {
                        by_controller_only: false,
                    },
                    ..
                }
            )
        });
        if bad_counter_trig {
            hits.push(LintHit {
                bug_tag: "counters_changed_you_put_missing_by_controller_only",
                summary: "Trigger says 'Whenever you put ... counter(s)' but lowered CountersChanged with by_controller_only: false.".to_owned(),
                ir_clue: "CountersChanged { kind: PlusOnePlaced { by_controller_only: false } }".to_owned(),
            });
        }
    }

    // Lint 58 (Ratchet: Six class — "nonland permanent cards" in graveyard/exile with empty any_types):
    if oracle_clean_lower.contains("nonland permanent cards") {
        let nonland_perm_allows_instants = program
            .continuous
            .iter()
            .chain(program.additional_battlefield_abilities.iter())
            .any(|ab| {
                let spellwake_engine::characteristics::StaticContinuousAbility::CastPermission {
                    permission,
                    ..
                } = ab
                else {
                    return false;
                };
                let sel = match permission {
                    spellwake_engine::characteristics::CastPermissionRule::ZoneCastExt(spec) => {
                        &spec.filter
                    }
                    spellwake_engine::characteristics::CastPermissionRule::GraveyardMatching {
                        filter,
                        ..
                    } => filter,
                    _ => return false,
                };
                let clause_is_untyped_nonland = |c: &spellwake_engine::program::ObjectClause| {
                    c.any_types == spellwake_engine::program::CardTypeMask::EMPTY
                        && c.required_types == spellwake_engine::program::CardTypeMask::EMPTY
                        && c.forbidden_types
                            .intersects(spellwake_engine::program::CardTypeMask::LAND)
                };
                match sel.as_ref() {
                    spellwake_engine::program::ObjectFilter::Clause(c) => {
                        clause_is_untyped_nonland(c)
                    }
                    spellwake_engine::program::ObjectFilter::Either(a, b) => {
                        clause_is_untyped_nonland(a) || clause_is_untyped_nonland(b)
                    }
                    spellwake_engine::program::ObjectFilter::AnyOf { clauses, len } => clauses
                        .iter()
                        .take(usize::from(*len))
                        .any(clause_is_untyped_nonland),
                }
            });
        if nonland_perm_allows_instants {
            hits.push(LintHit {
                bug_tag: "nonland_permanent_selector_empty_any_types",
                summary: "Non-battlefield 'nonland permanent cards' cast permission lowered with empty any_types and forbidden Land, erroneously allowing instants and sorceries.".to_owned(),
                ir_clue: "CastPermission PermanentSelector { any_types: {}, forbidden_types: {Land} }".to_owned(),
            });
        }
    }

    // Lint 59 (Ratchet: Karn / Tezzeret CR 205.1b class — "becomes an artifact creature" drops prior types):
    if oracle_clean_lower.contains("becomes an artifact creature")
        && !oracle_clean_lower.contains("loses all other card types")
        && !oracle_clean_lower.contains("and is no longer")
    {
        let bad_cr205_1b = body_slices.iter().any(|insns| {
            insns.iter().any(|ins| {
                if let Instruction::ApplyContinuous(spec) = ins
                    && let spellwake_engine::toolbox::ContinuousPayload::ResolvedParts(parts) =
                        &spec.payload
                {
                    parts.0.iter().any(|p| {
                        let base = match p {
                            spellwake_engine::characteristics::ResolvedPartSpec::Type(t)
                            | spellwake_engine::characteristics::ResolvedPartSpec::TypeWithSubtypes {
                                base: t,
                                ..
                            } => t,
                            _ => return false,
                        };
                        matches!(
                            &base.types,
                            spellwake_engine::characteristics::TypeOperation::Set(types)
                                if types.contains(&spellwake_engine::program::CardType::Artifact)
                                    && types.contains(&spellwake_engine::program::CardType::Creature)
                        )
                    })
                } else {
                    false
                }
            })
        });
        if bad_cr205_1b {
            hits.push(LintHit {
                bug_tag: "artifact_creature_set_type_violates_cr205_1b",
                summary: "'becomes an artifact creature' lowered with TypeOperation::Set({Artifact, Creature}), violating CR 205.1b (artifact creatures retain prior types and subtypes like Land).".to_owned(),
                ir_clue: "TypeOperation::Set({Artifact, Creature}) on 'becomes an artifact creature'".to_owned(),
            });
        }
    }

    // Lint 60 (Ratchet: Necropotence class — face-down exile leaks viewer: Some(Controller) without look/play text):
    if oracle_clean_lower.contains("exile")
        && oracle_clean_lower.contains("face down")
        && !oracle_clean_lower.contains("look at")
        && !oracle_clean_lower.contains("may look")
        && !oracle_clean_lower.contains("you may play")
        && !oracle_clean_lower.contains("you may cast")
        && !oracle_clean_lower.contains("plot")
        && !oracle_clean_lower.contains("foretell")
        && !oracle_clean_lower.contains("hideaway")
    {
        let leaked_viewer = body_slices.iter().any(|insns| {
            insns.iter().any(|ins| {
                matches!(
                    ins,
                    Instruction::ZoneOp(spec)
                        if matches!(
                            spec.destination,
                            spellwake_engine::toolbox::ZoneDest::Exile {
                                face_down: true,
                                viewer: Some(
                                    spellwake_engine::toolbox::PlayerSelector::Resolving(
                                        spellwake_engine::program::ResolvingPlayer::Controller
                                    )
                                ),
                                ..
                            }
                        )
                )
            })
        });
        if leaked_viewer {
            hits.push(LintHit {
                bug_tag: "face_down_exile_viewer_without_look_permission",
                summary: "Face-down exile sets viewer: Some(Resolving(Controller)) despite Oracle text granting no permission to look at or play the exiled card.".to_owned(),
                ir_clue: "ZoneDest::Exile { face_down: true, viewer: Some(Resolving(Controller)) }".to_owned(),
            });
        }
    }

    // Lint 61 (Ratchet: Oko, Thief of Crowns CR 611.2a class — "loses all abilities and becomes" without duration lowered as UntilEndOfTurn):
    if oracle_clean_lower.contains("loses all abilities and becomes")
        && !oracle_clean_lower.contains("until end of turn")
        && !oracle_clean_lower.contains("until your next turn")
        && !oracle_clean_lower.contains("for as long as")
        && !oracle_clean_lower.contains("this turn")
    {
        let wrong_eot = body_slices.iter().any(|insns| {
            insns.iter().any(|ins| {
                if let Instruction::ApplyContinuous(spec) = ins
                    && matches!(
                        spec.duration,
                        spellwake_engine::characteristics::ResolvedDuration::UntilEndOfTurn
                    )
                    && let spellwake_engine::toolbox::ContinuousPayload::ResolvedParts(parts) =
                        &spec.payload
                {
                    parts.0.iter().any(|p| {
                        matches!(
                            p,
                            spellwake_engine::characteristics::ResolvedPartSpec::Abilities(
                                spellwake_engine::characteristics::AbilityChange {
                                    removal: Some(
                                        spellwake_engine::characteristics::AbilityRemoval::All
                                    ),
                                    ..
                                }
                            )
                        )
                    })
                } else {
                    false
                }
            })
        });
        if wrong_eot {
            hits.push(LintHit {
                bug_tag: "loses_all_abilities_without_eot_has_eot_duration",
                summary: "'loses all abilities and becomes' with no stated duration lowered with UntilEndOfTurn instead of CR 611.2a Permanent/NoStatedDuration.".to_owned(),
                ir_clue: "AbilityRemoval::All with ResolvedDuration::UntilEndOfTurn without duration text".to_owned(),
            });
        }
    }

    // Lint 62 (Ratchet: Emrakul, the Promised End CR 500.7 class — ControlPlayerTurn + delayed EndStep TakeExtraTurn):
    let emrakul_delayed_extra_turn = body_slices.iter().any(|insns| {
        let mut has_ctrl_no_extra = false;
        let mut has_delayed_extra = false;
        for ins in *insns {
            if let Instruction::MutatePlayer(spec) = ins
                && matches!(
                    spec.op,
                    spellwake_engine::toolbox::PlayerMutation::TurnFlow(
                        spellwake_engine::toolbox::TurnFlowOp::ControlPlayerTurn {
                            scope: spellwake_engine::toolbox::TurnControlScope::NextTurn,
                            extra_turn_after: false,
                            ..
                        }
                    )
                )
            {
                has_ctrl_no_extra = true;
            }
            if let Instruction::ScheduleDelayedStepTrigger { body, .. } = ins
                && format!("{:?}", body.instructions).contains("TakeExtraTurn")
            {
                has_delayed_extra = true;
            }
        }
        has_ctrl_no_extra && has_delayed_extra
    });
    if emrakul_delayed_extra_turn {
        hits.push(LintHit {
            bug_tag: "control_next_turn_extra_turn_uses_delayed_trigger",
            summary: "ControlPlayerTurn(NextTurn) followed by ScheduleDelayedStepTrigger(TakeExtraTurn) instead of extra_turn_after: true (CR 500.7).".to_owned(),
            ir_clue: "ControlPlayerTurn { extra_turn_after: false } + ScheduleDelayedStepTrigger(TakeExtraTurn)".to_owned(),
        });
    }

    // Lint 63 (Ratchet: CR 702.176a Impending class — noncreature static & end-step time-counter
    // removal must check SourceStateExpr::ImpendingPaid, not merely time counters >= 1):
    let impending_missing_guard = all_programs.iter().any(|p| {
        if !matches!(
            p.conditional_cost,
            Some(spellwake_engine::program::ConditionalCastCost::Impending { .. })
        ) {
            return false;
        }
        fn cond_checks_impending_paid(cond: &spellwake_engine::toolbox::ConditionExpr) -> bool {
            use spellwake_engine::program::{SourceStateExpr, ValueExpr};
            use spellwake_engine::toolbox::ConditionExpr;
            match cond {
                ConditionExpr::And(items) | ConditionExpr::Or(items) => {
                    items.iter().any(cond_checks_impending_paid)
                }
                ConditionExpr::Not(inner) => cond_checks_impending_paid(inner),
                ConditionExpr::Compare { left, right, .. } => {
                    matches!(
                        left.as_ref(),
                        ValueExpr::SourceState(SourceStateExpr::ImpendingPaid)
                    ) || matches!(
                        right.as_ref(),
                        ValueExpr::SourceState(SourceStateExpr::ImpendingPaid)
                    )
                }
                _ => false,
            }
        }
        let has_guarded_static = p
            .continuous
            .iter()
            .chain(p.additional_battlefield_abilities.iter())
            .any(|sa| {
                matches!(
                    sa,
                    spellwake_engine::characteristics::StaticContinuousAbility::Battlefield {
                        selector,
                        ..
                    } if selector
                        .source_condition
                        .as_ref()
                        .is_some_and(cond_checks_impending_paid)
                )
            });
        let has_guarded_trigger = p.triggered.iter().any(|tr| {
            tr.condition
                .intervening_if
                .as_ref()
                .is_some_and(cond_checks_impending_paid)
        });
        !has_guarded_static || !has_guarded_trigger
    });
    if impending_missing_guard {
        hits.push(LintHit {
            bug_tag: "impending_missing_paid_guard",
            summary: "Impending permanent static or end-step trigger omits SourceStateExpr::ImpendingPaid (CR 702.176a).".to_owned(),
            ir_clue: "ConditionalCastCost::Impending without SourceStateExpr::ImpendingPaid guard".to_owned(),
        });
    }

    // Lint 64 (Ratchet: CR 119.7 Reverse the Sands class — LifeOp::RedistributeTotals must pair
    // with ChoiceCategory::LifeRedistribution so forbidden life gains/losses are rejected):
    let unguarded_redistribution = body_slices.iter().any(|insns| {
        insns.iter().any(|ins| {
            if let Instruction::AdjustLife(spec) = ins
                && let spellwake_engine::toolbox::LifeOp::RedistributeTotals { assignment } =
                    spec.op
            {
                !insns.iter().any(|other| {
                    matches!(
                        other,
                        Instruction::PromptChoice(p)
                            if p.bind_to == assignment
                                && p.category == spellwake_engine::toolbox::ChoiceCategory::LifeRedistribution
                    )
                })
            } else {
                false
            }
        })
    });
    if unguarded_redistribution {
        hits.push(LintHit {
            bug_tag: "redistribute_life_totals_missing_category",
            summary: "LifeOp::RedistributeTotals paired with non-LifeRedistribution PromptChoice (CR 119.7).".to_owned(),
            ir_clue: "LifeOp::RedistributeTotals without ChoiceCategory::LifeRedistribution".to_owned(),
        });
    }

    // Lint 65 (Ratchet: Divergent Transformations / Polymorph-in-ForEach class — inside a
    // ForEach object loop, `that card` after an in-loop RevealOnly UntilMatch must read the
    // newly revealed matched binding, not the outer loop object):
    fn has_foreach_reveal_rebind_bug(insns: &[Instruction]) -> bool {
        fn check_inner(
            bind_item: spellwake_engine::toolbox::BindingId,
            inner: &[Instruction],
        ) -> bool {
            let mut matched_slots = Vec::new();
            let mut has_reveal_until = false;
            for ins in inner {
                match ins {
                    Instruction::ForEachPlayerQuery { body, .. } => {
                        if check_inner(bind_item, &body.instructions) {
                            return true;
                        }
                    }
                    Instruction::ZoneOp(spec) => {
                        if matches!(
                            spec.destination,
                            spellwake_engine::toolbox::ZoneDest::RevealOnly
                        ) && matches!(
                            &spec.source,
                            spellwake_engine::toolbox::ObjectQuery::ZoneScan {
                                slice: spellwake_engine::toolbox::QuerySlice::UntilMatch { .. },
                                ..
                            }
                        ) {
                            has_reveal_until = true;
                        }
                        if has_reveal_until
                            && matches!(spec.destination, spellwake_engine::toolbox::ZoneDest::None)
                            && matches!(
                                spec.source,
                                spellwake_engine::toolbox::ObjectQuery::BoundFiltered { .. }
                            )
                            && let Some(slot) = spec.bind_moved
                        {
                            matched_slots.push(slot);
                        }
                    }
                    _ => {}
                }
            }
            if matched_slots.is_empty() {
                return false;
            }
            let moves_outer_to_bf = inner.iter().any(|ins| {
                matches!(
                    ins,
                    Instruction::ZoneOp(spec)
                        if matches!(
                            spec.source,
                            spellwake_engine::toolbox::ObjectQuery::Bound(slot) if slot == bind_item
                        ) && matches!(
                            spec.destination,
                            spellwake_engine::toolbox::ZoneDest::Battlefield { .. }
                        )
                )
            });
            let uses_matched_for_move = inner.iter().any(|ins| {
                matches!(
                    ins,
                    Instruction::ZoneOp(spec)
                        if matches!(
                            spec.source,
                            spellwake_engine::toolbox::ObjectQuery::Bound(slot)
                                if matched_slots.contains(&slot)
                        ) && !matches!(spec.destination, spellwake_engine::toolbox::ZoneDest::None)
                )
            });
            moves_outer_to_bf && !uses_matched_for_move
        }
        insns.iter().any(|ins| match ins {
            Instruction::ForEach {
                bind_item, body, ..
            } => check_inner(*bind_item, &body.instructions),
            Instruction::ForEachPlayerQuery { body, .. } => {
                has_foreach_reveal_rebind_bug(&body.instructions)
            }
            _ => false,
        })
    }
    if body_slices
        .iter()
        .any(|insns| has_foreach_reveal_rebind_bug(insns))
    {
        hits.push(LintHit {
            bug_tag: "foreach_reveal_rebinds_outer_loop_object",
            summary: "ForEach object loop reveals until a match, then puts the outer loop object onto the battlefield instead of the newly revealed matched card.".to_owned(),
            ir_clue: "ForEach { bind_item } -> RevealOnly(UntilMatch) + ZoneOp(Bound(bind_item) -> Battlefield)".to_owned(),
        });
    }

    // Lint 66 (Ratchet: Double Major class — `, except it isn't legendary if the spell is
    // legendary` must not wrap the entire Copy StackOp in a Battlefield Legendary BranchCondition):
    let vacuous_except_if_copy = oracle_clean_lower.contains("except")
        && oracle_clean_lower.contains("legendary")
        && body_slices.iter().any(|insns| {
            insns.windows(2).any(|pair| {
                matches!(
                    &pair[0],
                    Instruction::BranchCondition { condition, .. }
                        if matches!(
                            condition.as_ref(),
                            spellwake_engine::toolbox::ConditionExpr::AnyMatch { query, .. }
                                if matches!(
                                    query.as_ref(),
                                    spellwake_engine::toolbox::ObjectQuery::ZoneScan {
                                        zone: spellwake_engine::toolbox::QueryZone::Battlefield,
                                        ..
                                    }
                                )
                        )
                ) && matches!(
                    &pair[1],
                    Instruction::StackOp(spec)
                        if matches!(
                            &spec.op,
                            spellwake_engine::toolbox::StackOpKind::Copy {
                                exceptions: Some(ex),
                                ..
                            } if ex.nonlegendary
                        )
                )
            })
        });
    if vacuous_except_if_copy {
        hits.push(LintHit {
            bug_tag: "copy_spell_wrapped_in_vacuous_except_if",
            summary: "Copy spell with ', except it isn't legendary if ...' is wrapped in a Battlefield Legendary BranchCondition instead of parsing the qualifier inside CopyExceptions.".to_owned(),
            ir_clue: "BranchCondition(AnyMatch(Battlefield, Legendary)) guarding StackOp(Copy { nonlegendary: true })".to_owned(),
        });
    }

    // Lint 67 (Ratchet: CR 702.62b Greater Gargadon class — activated ability restricted to
    // SUSPENDED source must also require OnlyFromExile):
    fn restriction_has_suspended_without_exile(
        r: &spellwake_engine::activated::ActivationRestriction,
        has_exile_ancestor: bool,
    ) -> bool {
        use spellwake_engine::activated::ActivationRestriction as AR;
        match r {
            AR::OnlyFromExile => false,
            AR::All(items) => {
                let has_exile = has_exile_ancestor
                    || items.iter().any(|item| matches!(item, AR::OnlyFromExile));
                items
                    .iter()
                    .any(|item| restriction_has_suspended_without_exile(item, has_exile))
            }
            AR::Condition(cond) => {
                !has_exile_ancestor
                    && matches!(
                        cond.as_ref(),
                        spellwake_engine::toolbox::ConditionExpr::Compare { left, .. }
                            if matches!(
                                left.as_ref(),
                                spellwake_engine::program::ValueExpr::ObjectMatches {
                                    subject: spellwake_engine::program::MatchObjectRef::AbilitySource,
                                    filter,
                                } if filter.any_clause(|c| {
                                    c.flags.contains(
                                        spellwake_engine::program::ObjectFilterFlags::SUSPENDED,
                                    )
                                })
                            )
                    )
            }
            _ => false,
        }
    }
    let suspended_missing_exile = all_programs.iter().any(|p| {
        p.activation_tables
            .restrictions
            .values()
            .any(|r| restriction_has_suspended_without_exile(r, false))
    });
    if suspended_missing_exile {
        hits.push(LintHit {
            bug_tag: "suspended_activation_missing_only_from_exile",
            summary: "Activated ability requires SourceMatches(SUSPENDED) without ActivationRestriction::OnlyFromExile (CR 702.62b).".to_owned(),
            ir_clue: "ActivationRestriction::Condition(SourceMatches(SUSPENDED)) missing OnlyFromExile".to_owned(),
        });
    }

    // Lint 68 (Ratchet: Azor class — ApplyContinuous inside ForEachPlayerQuery must not use
    // UniqueRelatedPlayer for next-turn duration instead of LoopPlayer):
    fn has_loop_duration_unique_related_player(insns: &[Instruction]) -> bool {
        use spellwake_engine::characteristics::ResolvedDuration as RD;
        use spellwake_engine::program::ResolvingPlayer;
        use spellwake_engine::toolbox::PlayerSelector;
        insns.iter().any(|ins| match ins {
            Instruction::ForEachPlayerQuery { body, .. } => {
                body.instructions.iter().any(|inner| {
                    matches!(
                        inner,
                        Instruction::ApplyContinuous(spec)
                            if matches!(
                                &spec.duration,
                                RD::DuringPlayerSelectorNextTurn(sel)
                                    | RD::UntilPlayerSelectorNextTurn(sel)
                                    if matches!(
                                        sel.as_ref(),
                                        PlayerSelector::Resolving(
                                            ResolvingPlayer::UniqueRelatedPlayer
                                        )
                                    )
                            )
                    )
                }) || has_loop_duration_unique_related_player(&body.instructions)
            }
            Instruction::ForEach { body, .. } => {
                has_loop_duration_unique_related_player(&body.instructions)
            }
            _ => false,
        })
    }
    if body_slices
        .iter()
        .any(|insns| has_loop_duration_unique_related_player(insns))
    {
        hits.push(LintHit {
            bug_tag: "for_each_player_duration_uses_unique_related_player",
            summary: "ApplyContinuous inside ForEachPlayerQuery uses UniqueRelatedPlayer instead of LoopPlayer for a next-turn duration.".to_owned(),
            ir_clue: "ForEachPlayerQuery -> ApplyContinuous { duration: *PlayerSelectorNextTurn(UniqueRelatedPlayer) }".to_owned(),
        });
    }

    // Lint 69 (Ratchet: Chaotic Transformation class — inside an object `ForEach` loop,
    // `shares a <property> with it` must lower to `RelationReference::Bound(bind_item)`, not
    // `SHARES_*_WITH_TARGET` which drifts onto an outer target slot or fails MultiTarget validation):
    fn filter_uses_shares_with_target(filter: &spellwake_engine::program::ObjectFilter) -> bool {
        use spellwake_engine::program::ObjectFilterFlags as F;
        filter.any_clause(|c| {
            c.flags.contains(F::SHARES_COLOR_WITH_TARGET)
                || c.flags.contains(F::SHARES_CREATURE_TYPE_WITH_TARGET)
                || c.flags.contains(F::SHARES_CARD_TYPE_WITH_TARGET)
                || c.relation_predicate.is_some_and(|rp| {
                    rp.reference == spellwake_engine::program::RelationReference::Target
                })
        })
    }
    fn query_uses_shares_with_target(query: &spellwake_engine::toolbox::ObjectQuery) -> bool {
        use spellwake_engine::toolbox::{ObjectQuery as OQ, QuerySlice};
        match query {
            OQ::ZoneScan { filter, slice, .. } => {
                filter_uses_shares_with_target(filter)
                    || matches!(
                        slice,
                        QuerySlice::UntilMatch { filter: match_flt, .. }
                            if filter_uses_shares_with_target(match_flt)
                    )
            }
            OQ::BoundFiltered { filter, .. } => filter_uses_shares_with_target(filter),
            OQ::Filtered { source, filter } => {
                filter_uses_shares_with_target(filter) || query_uses_shares_with_target(source)
            }
            OQ::Union(items) => items.iter().any(query_uses_shares_with_target),
            OQ::Difference(base, exclude) => {
                query_uses_shares_with_target(base) || query_uses_shares_with_target(exclude)
            }
            _ => false,
        }
    }
    fn has_foreach_shares_with_target(insns: &[Instruction]) -> bool {
        fn inner_has(insns: &[Instruction]) -> bool {
            insns.iter().any(|ins| match ins {
                Instruction::ZoneOp(spec) => query_uses_shares_with_target(&spec.source),
                Instruction::MutateObject(spec) => query_uses_shares_with_target(&spec.source),
                Instruction::ForEach { body, .. }
                | Instruction::ForEachPlayerQuery { body, .. } => inner_has(&body.instructions),
                _ => false,
            })
        }
        insns.iter().any(|ins| match ins {
            Instruction::ForEach { body, .. } => inner_has(&body.instructions),
            Instruction::ForEachPlayerQuery { body, .. } => {
                has_foreach_shares_with_target(&body.instructions)
            }
            _ => false,
        })
    }
    if body_slices
        .iter()
        .any(|insns| has_foreach_shares_with_target(insns))
    {
        hits.push(LintHit {
            bug_tag: "foreach_object_loop_shares_property_with_target",
            summary: "Object filter inside an object ForEach loop uses SHARES_*_WITH_TARGET / RelationReference::Target instead of RelationReference::Bound(bind_item).".to_owned(),
            ir_clue: "ForEach { bind_item } -> ObjectFilter(SHARES_*_WITH_TARGET)".to_owned(),
        });
    }

    // Lint 70 (Ratchet: Scarlet Spider class — Web-slinging / Sneak permanent referencing
    // "the returned creature/permanent/card" in enters-with counters must read ReturnedCostObject,
    // not AbilitySource):
    let mentions_returned_cost_obj = oracle_clean_lower.contains("the returned creature")
        || oracle_clean_lower.contains("the returned permanent")
        || oracle_clean_lower.contains("the returned card");
    if mentions_returned_cost_obj
        && all_programs.iter().any(|p| {
            matches!(
                p.conditional_cost,
                Some(
                    spellwake_engine::program::ConditionalCastCost::WebSlinging(_)
                        | spellwake_engine::program::ConditionalCastCost::Sneak { .. }
                )
            ) && p.entry_counter_abilities.iter().any(|ec| match ec {
                spellwake_engine::program::EntryCounterAbility::DynamicCounter {
                    amount, ..
                }
                | spellwake_engine::program::EntryCounterAbility::ConditionalCounter {
                    amount,
                    ..
                } => matches!(
                    amount,
                    spellwake_engine::program::ValueExpr::ObjectStat {
                        subject: spellwake_engine::program::ValueObjectRef::AbilitySource,
                        ..
                    }
                ),
                _ => false,
            })
        })
    {
        hits.push(LintHit {
            bug_tag: "returned_cost_object_stat_drifted_to_source",
            summary: "Web-slinging/Sneak card referencing 'the returned creature/permanent/card' lowered its entry-counter ValueExpr to ValueObjectRef::AbilitySource instead of ReturnedCostObject.".to_owned(),
            ir_clue: "EntryCounterAbility(ObjectStat { subject: AbilitySource }) on WebSlinging/Sneak card".to_owned(),
        });
    }

    hits
}

#[derive(Serialize)]
struct IrDumpEntry {
    oracle_id: String,
    name: String,
    tier: ComplexityTier,
    formats: Vec<String>,
    faces: Vec<ManifestFace>,
    ir_debug: String,
}

fn run_triage(
    snapshot: &Path,
    vocab_path: &Path,
    out_dir: &Path,
    filter: BucketFilter,
    dump_ir: bool,
) -> Result<ExitCode, String> {
    let started = Instant::now();
    let vocabulary = load_creature_vocabulary(vocab_path)?;
    let policy = CataloguePolicy::canonical();

    let mut total_printings_scanned = 0usize;
    let mut deduped: BTreeMap<String, DedupRecord> = BTreeMap::new();
    let mut seq = 0usize;

    let mut handle_line = |line: String, line_num: usize| -> Result<(), String> {
        if line.trim().is_empty() {
            return Ok(());
        }
        seq += 1;
        total_printings_scanned += 1;
        let header: RawCardHeader = serde_json::from_str(&line)
            .map_err(|e| format!("malformed JSONL card at line {line_num}: {e}"))?;
        let bucket = classify_header(policy, &header);
        let is_base = is_ordinary_base_format(&header.legalities);
        let key = canonical_card_key(&header, seq);
        match deduped.get_mut(&key) {
            Some(existing) => {
                let new_rank = bucket_rank(bucket);
                let old_rank = bucket_rank(existing.bucket);
                let replace = if new_rank != old_rank {
                    new_rank > old_rank
                } else {
                    is_base && !existing.is_base
                };
                if replace {
                    *existing = DedupRecord {
                        bucket,
                        is_base,
                        line,
                    };
                }
            }
            None => {
                deduped.insert(
                    key,
                    DedupRecord {
                        bucket,
                        is_base,
                        line,
                    },
                );
            }
        }
        Ok(())
    };

    let is_gz = snapshot
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gz"));
    let file =
        File::open(snapshot).map_err(|e| format!("failed to open {}: {e}", snapshot.display()))?;
    if is_gz {
        let reader = BufReader::new(GzDecoder::new(file));
        for (idx, line_res) in reader.lines().enumerate() {
            let line = line_res.map_err(|e| format!("i/o error at line {}: {e}", idx + 1))?;
            handle_line(line, idx + 1)?;
        }
    } else {
        let reader = BufReader::new(file);
        for (idx, line_res) in reader.lines().enumerate() {
            let line = line_res.map_err(|e| format!("i/o error at line {}: {e}", idx + 1))?;
            handle_line(line, idx + 1)?;
        }
    }

    let mut jsonl_buf = String::new();
    for rec in deduped.into_values() {
        let include = match filter {
            BucketFilter::CollectibleOnly => rec.bucket == CardBucket::Collectible,
            BucketFilter::EngineSupported => rec.bucket.is_engine_supported(),
            BucketFilter::InGameOnly => rec.bucket == CardBucket::InGameOnly,
        };
        if include {
            jsonl_buf.push_str(&rec.line);
            jsonl_buf.push('\n');
        }
    }

    let metadata = BulkMetadata {
        object: "bulk_data".to_owned(),
        id: "stage3-triage-snapshot".to_owned(),
        kind: "oracle_cards".to_owned(),
        updated_at: "2026-12-09T00:00:00Z".to_owned(),
        jsonl_download_uri: "https://data.scryfall.io/oracle-cards/stage3-triage.jsonl.gz"
            .to_owned(),
        compressed_size: jsonl_buf.len().max(1) as u64,
    };
    let inventory = build_inventory(Cursor::new(jsonl_buf.as_bytes()), metadata, "0".repeat(64))
        .map_err(|e| format!("failed to build inventory from deduplicated snapshot: {e}"))?;

    fs::create_dir_all(out_dir)
        .map_err(|e| format!("failed to create {}: {e}", out_dir.display()))?;

    let manifest_path = out_dir.join("manifest.jsonl");
    let static_bugs_path = out_dir.join("static-bugs.jsonl");
    let summary_path = out_dir.join("triage-summary.json");
    let ir_dump_path = out_dir.join("ir-dump.jsonl");

    let mut manifest_writer = BufWriter::new(
        File::create(&manifest_path)
            .map_err(|e| format!("failed to create {}: {e}", manifest_path.display()))?,
    );
    let mut static_bugs_writer = BufWriter::new(
        File::create(&static_bugs_path)
            .map_err(|e| format!("failed to create {}: {e}", static_bugs_path.display()))?,
    );
    let mut ir_dump_writer = if dump_ir {
        Some(BufWriter::new(File::create(&ir_dump_path).map_err(
            |e| format!("failed to create {}: {e}", ir_dump_path.display()),
        )?))
    } else {
        None
    };

    let mut summary = TriageSummary {
        compiler_revision: SUPPORT_COMPILER_REVISION.to_owned(),
        total_printings_scanned,
        total_unique_selected: inventory.cards.len(),
        ..TriageSummary::default()
    };

    let mut nonland_names = None;

    for (idx, card) in inventory.cards.iter().enumerate() {
        let oracle_id = card_oracle_key(card);
        let semantic_sha256 = card_semantic_sha256(&inventory, idx)
            .map_err(|e| format!("semantic sha256 failed for {}: {e}", card.name))?;
        let formats = legal_formats(card);
        for fmt in &formats {
            *summary.by_format.entry(fmt.clone()).or_insert(0) += 1;
        }

        let compile_res: Result<Box<Program>, String> =
            compile_card_program_for_audit(card, &inventory, &vocabulary, &mut nonland_names);

        let mut static_lints: BTreeSet<String> = BTreeSet::new();
        let mut ir_dbg_for_dump: Option<String> = None;
        let (stage2_ok, stage2_error, tier, lint_hits) = match compile_res {
            Ok(program) => {
                summary.stage2_ok += 1;
                let dbg = format!("{program:?}");
                let tier = classify_complexity(card, Some(&dbg));
                let hits = run_static_ir_lints(card, &program, &dbg, &vocabulary);
                if dump_ir {
                    ir_dbg_for_dump = Some(dbg);
                }
                (true, None, tier, hits)
            }
            Err(err_str) => {
                summary.stage2_failed += 1;
                let tier = classify_complexity(card, None);
                let hits = vec![LintHit {
                    bug_tag: "stage2_compile_or_validate_failed",
                    summary: format!("Failed Stage 2 lowering or Program::validate: {err_str}"),
                    ir_clue: err_str.clone(),
                }];
                (false, Some(err_str), tier, hits)
            }
        };

        *summary.by_tier.entry(tier.as_str().to_owned()).or_insert(0) += 1;

        if !lint_hits.is_empty() {
            summary.static_lint_cards += 1;
            *summary
                .static_lint_by_tier
                .entry(tier.as_str().to_owned())
                .or_insert(0) += 1;
        }
        for hit in lint_hits {
            static_lints.insert(hit.bug_tag.to_owned());
            *summary
                .static_lint_counts
                .entry(hit.bug_tag.to_owned())
                .or_insert(0) += 1;
            *summary
                .static_lint_by_tier_and_tag
                .entry(tier.as_str().to_owned())
                .or_default()
                .entry(hit.bug_tag.to_owned())
                .or_insert(0) += 1;
            let bug_rec = StaticBugRecord {
                oracle_id: oracle_id.clone(),
                card_name: card.name.clone(),
                semantic_sha256: semantic_sha256.clone(),
                compiler_revision: SUPPORT_COMPILER_REVISION.to_owned(),
                tier,
                formats: formats.clone(),
                source: "static_ir_lint",
                bug_tag: hit.bug_tag.to_owned(),
                summary: hit.summary,
                ir_clue: hit.ir_clue,
            };
            serde_json::to_writer(&mut static_bugs_writer, &bug_rec)
                .map_err(|e| format!("failed to write static bug: {e}"))?;
            static_bugs_writer
                .write_all(b"\n")
                .map_err(|e| format!("failed to write newline: {e}"))?;
        }

        let manifest_faces: Vec<ManifestFace> = card
            .faces
            .iter()
            .map(|f| ManifestFace {
                name: f.name.clone(),
                mana_cost: f.mana_cost.clone(),
                type_line: f.type_line.clone(),
                power: f.power.clone(),
                toughness: f.toughness.clone(),
                oracle_text: f.oracle_text.clone(),
            })
            .collect();
        if let (Some(writer), Some(ir_debug)) = (&mut ir_dump_writer, ir_dbg_for_dump) {
            let dump_rec = IrDumpEntry {
                oracle_id: oracle_id.clone(),
                name: card.name.clone(),
                tier,
                formats: formats.clone(),
                faces: manifest_faces.clone(),
                ir_debug,
            };
            serde_json::to_writer(&mut *writer, &dump_rec)
                .map_err(|e| format!("failed to write ir dump entry: {e}"))?;
            writer
                .write_all(b"\n")
                .map_err(|e| format!("failed to write newline: {e}"))?;
        }
        let entry = ManifestEntry {
            oracle_id,
            name: card.name.clone(),
            semantic_sha256,
            compiler_revision: SUPPORT_COMPILER_REVISION.to_owned(),
            layout: card.layout.clone(),
            tier,
            formats,
            stage2_ok,
            stage2_error,
            static_lints: static_lints.into_iter().collect(),
            faces: manifest_faces,
        };
        serde_json::to_writer(&mut manifest_writer, &entry)
            .map_err(|e| format!("failed to write manifest entry: {e}"))?;
        manifest_writer
            .write_all(b"\n")
            .map_err(|e| format!("failed to write newline: {e}"))?;
    }

    manifest_writer
        .flush()
        .map_err(|e| format!("failed to flush manifest: {e}"))?;
    static_bugs_writer
        .flush()
        .map_err(|e| format!("failed to flush static bugs: {e}"))?;
    if let Some(writer) = &mut ir_dump_writer {
        writer
            .flush()
            .map_err(|e| format!("failed to flush ir dump: {e}"))?;
    }

    summary.elapsed_secs = started.elapsed().as_secs_f64();
    let summary_json = serde_json::to_string_pretty(&summary)
        .map_err(|e| format!("failed to serialize summary: {e}"))?;
    fs::write(&summary_path, &summary_json)
        .map_err(|e| format!("failed to write {}: {e}", summary_path.display()))?;

    println!("{summary_json}");
    Ok(ExitCode::SUCCESS)
}

fn parse_args() -> Result<(PathBuf, PathBuf, PathBuf, BucketFilter, bool), String> {
    let mut snapshot: Option<PathBuf> = None;
    let mut vocab: Option<PathBuf> = None;
    let mut out_dir = PathBuf::from("work/stage3-audit");
    let mut filter = BucketFilter::CollectibleOnly;
    let mut dump_ir = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--snapshot" => {
                snapshot = Some(PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--snapshot requires a path".to_owned())?,
                ));
            }
            "--vocab" => {
                vocab = Some(PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--vocab requires a path".to_owned())?,
                ));
            }
            "--out-dir" => {
                out_dir = PathBuf::from(
                    args.next()
                        .ok_or_else(|| "--out-dir requires a path".to_owned())?,
                );
            }
            "--bucket" => {
                let raw = args.next().ok_or_else(|| {
                    "--bucket requires collectible|engine|in-game-only".to_owned()
                })?;
                filter = match raw.as_str() {
                    "collectible" => BucketFilter::CollectibleOnly,
                    "engine" => BucketFilter::EngineSupported,
                    "in-game-only" => BucketFilter::InGameOnly,
                    other => {
                        return Err(format!(
                            "unknown --bucket '{other}'; expected collectible|engine|in-game-only"
                        ));
                    }
                };
            }
            "--dump-ir" => {
                dump_ir = true;
            }
            "-h" | "--help" => {
                eprintln!(
                    "Usage: spellwake-stage3-triage --snapshot <cards.jsonl[.gz]> --vocab <vocab.json> [--out-dir work/stage3-audit] [--bucket collectible|engine|in-game-only] [--dump-ir]"
                );
                std::process::exit(0);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }

    let snapshot = snapshot.ok_or_else(|| "--snapshot is required".to_owned())?;
    let vocab = vocab.ok_or_else(|| "--vocab is required".to_owned())?;
    Ok((snapshot, vocab, out_dir, filter, dump_ir))
}

fn main() -> ExitCode {
    let (snapshot, vocab, out_dir, filter, dump_ir) = match parse_args() {
        Ok(parsed) => parsed,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::FAILURE;
        }
    };

    // Run on a 64 MiB stack thread so deep compiler/lowering recursion never overflows
    // Windows' default thread stack in debug or release builds.
    let handle = std::thread::Builder::new()
        .name("stage3-triage".to_owned())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || run_triage(&snapshot, &vocab, &out_dir, filter, dump_ir));

    match handle {
        Ok(join) => match join.join() {
            Ok(Ok(code)) => code,
            Ok(Err(err)) => {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            }
            Err(_) => {
                eprintln!("error: triage worker thread panicked");
                ExitCode::FAILURE
            }
        },
        Err(err) => {
            eprintln!("error: failed to spawn triage worker thread: {err}");
            ExitCode::FAILURE
        }
    }
}
