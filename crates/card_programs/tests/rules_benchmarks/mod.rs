use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use super::test_vocabulary;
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

mod actions;
mod assertions;
mod cards;
mod decisions;
mod setup;
pub(crate) mod sharding;
pub(crate) mod tests;

use cards::*;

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
                .or_else(|| v.as_bool().map(|b| b.to_string()))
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
    basic_land_type_prompt_idx: usize,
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
    devour_sacrificed: BTreeSet<String>,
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
