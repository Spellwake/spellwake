//! Strictly-typed `v2::ir` effect sequence and control-flow lowering.
//!
//! Lowers all 25 `v2::Effect` variants into `spellwake_engine::program::ExecutableBody`,
//! including structured branching (`BranchCondition`, `Jump`), `IfPrevious` binding checks,
//! `OptionalSequence`, `EmitReflexiveTrigger`, `Unless`, `ForEach`, `BindVariable`,
//! `DelayedTrigger`, `ScopedDuration`, `ExchangeControl`, and `FixedTargetClause`
//! decomposition when sequential effects require distinct targets.

use std::cell::Cell;
use std::collections::BTreeSet;
use std::mem;

use spellwake_engine::{
    characteristics::{
        AbilityChange, BlockingRestriction, CastPermissionRule, DamagePreventFollowup,
        DamagePreventMode, LibraryTopPermission, ReplaceableEvent, ResolvedDuration,
        ResolvedPartSpec, ResolvedPartsSpec, StaticAbilityId, StaticContinuousAbility,
        StaticDamageKind, StaticDamageOp, StaticDamageRecipient, StaticDamageRule,
        StaticModifierRule, StaticReplacementAction,
    },
    damage::{
        DamageSourceChoiceFilter, PreventionRecipientSpec, PreventionSourceSpec, TurnPreventionSpec,
    },
    effects::CounterKind as EngineCounterKind,
    mana::{ManaCost, ManaOutputRestriction},
    program::{
        AffectedPlayers, BodyTarget, CardType, Comparison, ControllerFilter, CounterSubjectRef,
        CreatureTypeSlot, DamageAmountSpec, DamageRecipientsRef, EffectManaYield, EffectSubject,
        EventValueKind, ExecutableBody, Instruction, LookTopKeepDest, LookTopRestDest,
        MatchObjectRef, MultiTargetSpec, ObjectClause, ObjectFilter as EngineObjectFilter,
        ObjectStatKind, PlayerRelation, PlayerStatExpr, PlayerTargetFilter, RepeatLoopSpec,
        ResolutionCondition, ResolvingPlayer, SearchDestination, SingleTargetKind, StatAggregate,
        TargetBound, TargetSlotRelation, TargetSlotSpec, TargetZone, TemporaryRuleKind,
        ValueExpr as EngineValueExpr, ValueObjectRef,
    },
    token::TokenRecipients,
    toolbox::{
        AdjustLifeSpec, ApplyContinuousSpec, AttachOp, BindingId, ChoiceCategory,
        ConditionExpr as EngineConditionExpr, ContinuousPayload, ControlOp, CounterOp,
        DamageSourceQuery, DamageTargetQuery, DealDamageSpec, ExecValue, GraveyardSemantics,
        ImmediateCastSpec, LibraryOrderPos, LifeOp as EngineLifeOp, MutateObjectSpec,
        MutatePlayerSpec, ObjectMutation as EngineObjectMutation, ObjectQuery, PlayerKeywordAction,
        PlayerMutation as EnginePlayerMutation, PlayerSelector, PromptChoiceSpec, PromptDomain,
        QuerySlice, QueryZone, SelectionConstraint, StackOpKind, StackOpSpec, StackTargetSelector,
        StateTrackKeySpec, StateTrackOp, StateTrackScope, SubtypeChoiceKind, TagKey, TagValue,
        TokenAttachOp, TurnFlowOp, ZoneController, ZoneDest as EngineZoneDest, ZoneOpSpec,
        ZoneSelection,
    },
    turn::Step,
};
use spellwake_oracle_compiler::{ast, v2::ir as v2};

use crate::v2_lowering::{
    atoms, condition, cost,
    ctx::{BodyAcc, LowerCtx},
    error::{LowerResult, LoweringError},
    filter, mutation, replacement, static_ability, token, trigger, value, zone_op,
};

thread_local! {
    static REPEAT_CONTINUE_SLOT: Cell<Option<BindingId>> = const { Cell::new(None) };
    static PENDING_MULTI_TARGET_CONSTRAINTS: Cell<(bool, bool)> = const { Cell::new((false, false)) };
    static BOUND_COLOR_SLOT: Cell<Option<BindingId>> = const { Cell::new(None) };
}

struct MultiTargetConstraintsGuard {
    prev: (bool, bool),
}

impl MultiTargetConstraintsGuard {
    fn enter() -> Self {
        let prev = PENDING_MULTI_TARGET_CONSTRAINTS.with(|cell| cell.replace((false, false)));
        Self { prev }
    }

    fn take(&self) -> (bool, bool) {
        PENDING_MULTI_TARGET_CONSTRAINTS.with(Cell::get)
    }
}

impl Drop for MultiTargetConstraintsGuard {
    fn drop(&mut self) {
        PENDING_MULTI_TARGET_CONSTRAINTS.with(|cell| cell.set(self.prev));
    }
}

fn record_multi_target_constraints(differ_in_controller: bool, share_card_type: bool) {
    if differ_in_controller || share_card_type {
        PENDING_MULTI_TARGET_CONSTRAINTS.with(|cell| {
            let (cur_diff, cur_share) = cell.get();
            cell.set((
                cur_diff || differ_in_controller,
                cur_share || share_card_type,
            ));
        });
    }
}

struct RepeatContinueGuard {
    prev: Option<BindingId>,
}

impl RepeatContinueGuard {
    fn enter(slot: BindingId) -> Self {
        let prev = REPEAT_CONTINUE_SLOT.with(|cell| cell.replace(Some(slot)));
        Self { prev }
    }
}

impl Drop for RepeatContinueGuard {
    fn drop(&mut self) {
        REPEAT_CONTINUE_SLOT.with(|cell| cell.set(self.prev));
    }
}

fn current_repeat_continue_slot() -> Option<BindingId> {
    REPEAT_CONTINUE_SLOT.with(Cell::get)
}

fn lower_player_selector(
    player: v2::PlayerRef,
    acc: &mut BodyAcc,
    ctx: &LowerCtx<'_>,
) -> LowerResult<PlayerSelector> {
    if player == v2::PlayerRef::EachOtherOpponent {
        Ok(PlayerSelector::EachOtherOpponent)
    } else {
        atoms::lower_player_ref(player, acc, ctx)
    }
}

/// Lower a sequence of `v2::Effect` instructions into an existing [`BodyAcc`].
///
/// Handles multi-target clauses automatically by promoting distinct-target sequential
/// effects into `Instruction::FixedTargetClause` blocks when `acc.register_target`
/// signals `v2:multiple-distinct-targets`.
/// Replace top-level `UntilEndOfThatTurn` duration on an effect with `UntilEndOfTurn`,
/// returning `Some(rewritten)` if the effect carried `UntilEndOfThatTurn`.
fn rewrite_until_end_of_that_turn(eff: &v2::Effect) -> Option<v2::Effect> {
    match eff {
        v2::Effect::MutateObject {
            subject,
            mutation,
            duration: v2::Duration::UntilEndOfThatTurn,
        } => Some(v2::Effect::MutateObject {
            subject: subject.clone(),
            mutation: mutation.clone(),
            duration: v2::Duration::UntilEndOfTurn,
        }),
        v2::Effect::MutatePlayer {
            player,
            mutation,
            duration: v2::Duration::UntilEndOfThatTurn,
        } => Some(v2::Effect::MutatePlayer {
            player: *player,
            mutation: mutation.clone(),
            duration: v2::Duration::UntilEndOfTurn,
        }),
        v2::Effect::ApplyContinuous {
            effect,
            duration: v2::Duration::UntilEndOfThatTurn,
        } => Some(v2::Effect::ApplyContinuous {
            effect: effect.clone(),
            duration: v2::Duration::UntilEndOfTurn,
        }),
        v2::Effect::ScopedDuration {
            duration: v2::Duration::UntilEndOfThatTurn,
            body,
        } => Some(v2::Effect::ScopedDuration {
            duration: v2::Duration::UntilEndOfTurn,
            body: body.clone(),
        }),
        _ => None,
    }
}

/// Fuse sequential "that turn" / end-of-combat delayed pairs before lowering:
/// - `DelayedTrigger(Step, body)` followed by `UntilEndOfThatTurn` effect -> fold into delayed body.
/// - `ExtraTurn` followed by `UntilEndOfThatTurn` effect -> schedule on `ThatTurn`'s untap step.
/// - `ScopedDuration(UntilEndOfCombat, [FlipCoin])` followed by `BranchCondition(Won/LostCoinFlip)`
///   -> fuse both into a single `DelayedTrigger(EndOfCombat)`.
fn normalize_that_turn_and_eoc_fusions(effects: &[v2::Effect]) -> Option<Vec<v2::Effect>> {
    let mut changed = false;
    let mut out: Vec<v2::Effect> = Vec::with_capacity(effects.len());
    let mut i = 0;
    while i < effects.len() {
        if let v2::Effect::DelayedTrigger {
            trigger: trig @ v2::DelayedTriggerKind::Step { .. },
            body,
        } = &effects[i]
            && let Some(next) = effects.get(i + 1)
            && let Some(rewritten) = rewrite_until_end_of_that_turn(next)
        {
            let mut merged = body.clone();
            merged.push(rewritten);
            out.push(v2::Effect::DelayedTrigger {
                trigger: trig.clone(),
                body: merged,
            });
            changed = true;
            i += 2;
            continue;
        }
        if matches!(
            &effects[i],
            v2::Effect::MutatePlayer {
                mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::ExtraTurn),
                ..
            }
        ) && let Some(next) = effects.get(i + 1)
            && let Some(rewritten) = rewrite_until_end_of_that_turn(next)
        {
            out.push(effects[i].clone());
            out.push(v2::Effect::DelayedTrigger {
                trigger: v2::DelayedTriggerKind::Step {
                    step: ast::TurnStepAst::UntapStep,
                    owner: v2::StepOwner::ThatTurn,
                },
                body: vec![rewritten],
            });
            changed = true;
            i += 2;
            continue;
        }
        if let v2::Effect::ScopedDuration {
            duration: v2::Duration::UntilEndOfCombat,
            body,
        } = &effects[i]
            && let [
                flip @ v2::Effect::MutatePlayer {
                    mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::FlipCoin),
                    ..
                },
            ] = body.as_slice()
            && let Some(
                branch @ v2::Effect::BranchCondition {
                    condition:
                        v2::ConditionExpr::PlayerCheck {
                            kind:
                                v2::PlayerConditionKind::LostCoinFlip
                                | v2::PlayerConditionKind::WonCoinFlip,
                            ..
                        },
                    ..
                },
            ) = effects.get(i + 1)
        {
            out.push(v2::Effect::DelayedTrigger {
                trigger: v2::DelayedTriggerKind::Step {
                    step: ast::TurnStepAst::EndOfCombat,
                    owner: v2::StepOwner::Next,
                },
                body: vec![flip.clone(), branch.clone()],
            });
            changed = true;
            i += 2;
            continue;
        }
        out.push(effects[i].clone());
        i += 1;
    }
    changed.then_some(out)
}

pub(crate) fn lower_effects_into(
    effects: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if let Some(normalized) = normalize_that_turn_and_eoc_fusions(effects) {
        return lower_effects_into(&normalized, acc, ctx);
    }
    // Triggered ordered any-target damage (e.g. Drakuseth, Maw of Flames: "4 damage to any
    // target and 3 damage to each of up to two other targets").
    if ctx.in_trigger
        && !acc.target_set
        && acc.instructions.is_empty()
        && ctx.inside_control_flow_depth == 0
        && let [
            v2::Effect::DealDamage {
                source: v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                target:
                    v2::SubjectRef::AnyTarget
                    | v2::SubjectRef::AnyTargetCounted {
                        count: v2::TargetCount::Exact(1),
                        another: false,
                    },
                amount: first_amt,
                divided_by: None,
            },
            v2::Effect::DealDamage {
                source: v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                target:
                    v2::SubjectRef::AnyTargetCounted {
                        count: v2::TargetCount::UpTo(2),
                        another: true,
                    },
                amount: others_amt,
                divided_by: None,
            },
        ] = effects
        && let (Some(first), Some(others)) = (
            value::lower_value_const(first_amt),
            value::lower_value_const(others_amt),
        )
        && first > 0
        && others > 0
    {
        acc.register_target(BodyTarget::SINGLE_ANY_TARGET, v2::TargetCount::Exact(1))?;
        sync_ctx_target_flags(acc, ctx);
        acc.push(Instruction::DealDamage(Box::new(
            DealDamageSpec::ordered_targets(i64::from(first).into(), i64::from(others).into()),
        )));
        return Ok(());
    }

    let mut i = 0;
    let mut process_start = 0;
    let mut last_multi_player_group: Option<v2::PlayerRef> = None;
    let mut last_life_lost_slot: Option<BindingId> = None;
    let mut last_energy_paid_slot: Option<BindingId> = None;
    while i < effects.len() {
        if i == process_start
            && current_repeat_continue_slot().is_none()
            && !ctx.in_loop_player
            && ctx.in_loop_object.is_none()
            && let Some(next_i) =
                try_lower_repeat_process_segment(effects, process_start, acc, ctx)?
        {
            i = next_i;
            process_start = next_i;
            continue;
        }

        // 0a0. Consume `PriorActionCount(DealtDamageThisWay | EnergyPaidThisWay | ThatMany)` from a
        //      preceding `"you may pay any amount of {E}"` prompt (e.g. Harnessed Lightning).
        if let Some(slot) = last_energy_paid_slot
            && effect_uses_energy_paid_this_way(&effects[i])
            && !effect_mentions_var_deep(&effects[i], v2::VarName::X)
        {
            let mut rewritten = effects[i].clone();
            rewrite_energy_paid_in_effect(&mut rewritten);
            let prev_x = ctx.bound_x_slot;
            ctx.bound_x_slot = Some(slot);
            let step_res = lower_step_with_target_dispatch(&rewritten, acc, ctx);
            ctx.bound_x_slot = prev_x;
            step_res?;
            last_energy_paid_slot = None;
            i += 1;
            continue;
        }

        // 0a. Consume `PriorActionCount(LifeLostThisWay)` from a preceding `AdjustLife(Lose/LoseHalf/Pay)`
        //     whose `bind_amount` recorded the total life lost into `last_life_lost_slot`.
        if let Some(slot) = last_life_lost_slot
            && effect_uses_life_lost_this_way(&effects[i])
        {
            if let v2::Effect::BindVariable {
                var: v2::VarName::X,
                expr,
                body,
            } = &effects[i]
                && value_expr_uses_life_lost_this_way(expr)
                && !value_expr_mentions_var(expr, v2::VarName::X)
                && !body.iter().any(effect_uses_life_lost_this_way)
            {
                let mut rewritten_expr = expr.clone();
                rewrite_life_lost_in_value_expr(&mut rewritten_expr);
                let prev_x = ctx.bound_x_slot;
                ctx.bound_x_slot = Some(slot);
                let val_res = (|| {
                    register_value_expr_player_targets(&rewritten_expr, acc, ctx)?;
                    value::lower_value_expr(&rewritten_expr, ctx)
                })();
                ctx.bound_x_slot = prev_x;
                let val = val_res?;
                acc.push(Instruction::MutatePlayer(Box::new(
                    MutatePlayerSpec::bind_resolution_x(val),
                )));
                lower_effects_into(body, acc, ctx)?;
                i += 1;
                continue;
            }
            if !effect_mentions_var_deep(&effects[i], v2::VarName::X) {
                let mut rewritten = effects[i].clone();
                rewrite_life_lost_in_effect(&mut rewritten);
                let prev_x = ctx.bound_x_slot;
                ctx.bound_x_slot = Some(slot);
                let step_res = lower_step_with_target_dispatch(&rewritten, acc, ctx);
                ctx.bound_x_slot = prev_x;
                step_res?;
                i += 1;
                continue;
            }
        }

        // 0b. Lower finite `"Repeat this process once"`, `"Then if <cond>, repeat this process once"`,
        //     and `"Repeat this process N times"` by repeating the preceding process slice.
        if i > process_start && current_repeat_continue_slot().is_none() {
            let process = &effects[process_start..i];
            if is_repeat_process_once_effect(&effects[i])
                && !slice_has_object_target(process)
                && !slice_has_repeat_process(process)
            {
                lower_effects_into(process, acc, ctx)?;
                process_start = i + 1;
                i += 1;
                continue;
            }
            if let v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            } = &effects[i]
                && else_body.is_empty()
                && then_body.len() == 1
                && is_repeat_process_once_effect(&then_body[0])
                && !cond_mentions_anaphora(condition)
                && !slice_has_object_target(process)
                && !slice_has_repeat_process(process)
            {
                let rewritten = v2::Effect::BranchCondition {
                    condition: condition.clone(),
                    then_body: process.to_vec(),
                    else_body: Vec::new(),
                };
                lower_step_with_target_dispatch(&rewritten, acc, ctx)?;
                process_start = i + 1;
                i += 1;
                continue;
            }
            if let v2::Effect::ForEach {
                over: v2::ForEachDomain::Count(count_expr),
                body,
            } = &effects[i]
                && body.len() == 1
                && is_repeat_process_once_effect(&body[0])
                && !acc.target_set
                && !slice_has_any_target(process)
                && !slice_has_repeat_process(process)
            {
                register_value_expr_player_targets(count_expr, acc, ctx)?;
                let count_val = value::lower_value_expr(count_expr, ctx)?;
                let sub_body = lower_effect_body(process, ctx)?;
                if sub_body.target != BodyTarget::None {
                    return Err(LoweringError::Unsupported(
                        "v2:player-action-repeat-process-once",
                    ));
                }
                acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec::counted(
                    count_val, sub_body,
                ))));
                process_start = i + 1;
                i += 1;
                continue;
            }
        }

        // 0. Fuse `[MutateObject(RemoveCounters { all: true }), DealDamage { amount: PriorActionCount(..) }]`
        //    by binding the current counter count into resolution X before clearing (Leeches, Ashling the Pilgrim).
        if let Some(next_i) = try_fuse_clear_counters_then_deal_damage(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 0c. Fuse two distinct-target `DealDamage` steps replaced together by a conditional
        //     `ReplacePrevious([DealDamage, DealDamage])` (e.g. Searing Blaze Landfall) into two
        //     per-target `BranchCondition` steps so each clause lowers with its own target.
        if let Some((fused_pair, next_i)) = try_fuse_two_target_damage_replace_previous(effects, i)
        {
            for step in &fused_pair {
                lower_step_with_target_dispatch(step, acc, ctx)?;
            }
            i = next_i;
            continue;
        }

        // 1. Fuse `[base_effect, BranchCondition { cond, then: [ReplacePrevious(alt), ..], else: [] }]`.
        if let Some((mut rewritten, mut next_i)) = try_fuse_replace_previous(effects, i) {
            // If a trailing search tail (`[Reveal?, Move|Exile?, deferrable?, Shuffle, post-shuffle Move-to-top?]`)
            // follows a replaced search-library branch (e.g. Increasing Ambition, Nissa's Triumph),
            // distribute that trailing tail into both arms so each arm fuses cleanly.
            if let v2::Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } = &mut rewritten
                && body_has_unshuffled_search(then_body)
                && body_has_unshuffled_search(else_body)
            {
                let mut scan_state = SearchFusionState {
                    merged_reveal: false,
                    merged_to: None,
                    merged_mods: v2::EntryModifiers::default(),
                    seen_reveal: false,
                    seen_move: false,
                    found_shuffle: false,
                    deferred_post_search: Vec::new(),
                };
                let mut scan_j = next_i;
                while scan_j < effects.len() {
                    if !scan_state.absorb_step(&effects[scan_j]) {
                        break;
                    }
                    scan_j += 1;
                    if scan_state.found_shuffle {
                        break;
                    }
                }
                if scan_state.found_shuffle {
                    if scan_state.try_absorb_post_shuffle_top(effects.get(scan_j)) {
                        scan_j += 1;
                    }
                    then_body.extend_from_slice(&effects[next_i..scan_j]);
                    else_body.extend_from_slice(&effects[next_i..scan_j]);
                    next_i = scan_j;
                }
            }
            let prev_len = acc.instructions.len();
            lower_step_with_target_dispatch(&rewritten, acc, ctx)?;
            if effects.get(next_i).is_some_and(|next| {
                is_copy_retarget_followup_matching(next, &rewritten, &acc.instructions[prev_len..])
            }) {
                next_i += 1;
            }
            i = next_i;
            continue;
        }

        // 2. Fuse `[Destroy { can_regenerate: true }, (mid)?, MutateObject(Anaphora|DestroyedThisWay, CantBeRegenerated)]`.
        if let Some((fused_list, next_i)) = try_fuse_destroy_no_regen(effects, i) {
            for fused in &fused_list {
                lower_step_with_target_dispatch(fused, acc, ctx)?;
            }
            i = next_i;
            continue;
        }

        // 2b. Fuse `[ZoneOp(CounterSpell, to: None), IfPrevious(true, [ReplacePrevious([ZoneOp(Exile|Move, ThatSpell, to: Some(dest))]), rest..])]`
        //     into `ZoneOp(CounterSpell, to: Some(dest))` plus any remaining `IfPrevious(true, rest)` (Deny the Divine, Dissipate, Transcendent Dragon, etc.).
        if let Some((fused_list, next_i)) = try_fuse_counter_spell_destination(effects, i) {
            for fused in &fused_list {
                lower_step_with_target_dispatch(fused, acc, ctx)?;
            }
            i = next_i;
            continue;
        }

        // 3. Fuse `[MutateObject(GrantKeywords([Flashback])), MutatePlayer(FlashbackCostEqualsManaCost)]`.
        if is_flashback_grant_plus_cost_clause(effects, i) {
            lower_step_with_target_dispatch(&effects[i], acc, ctx)?;
            i += 2;
            continue;
        }

        // 2z. Fuse `[ImmediateCast, ApplyReplacement(ZoneChange(-> Graveyard) => Exile)]`
        //     (e.g. Ogre Battlecaster: "If that spell would be put into a graveyard, exile it instead").
        if let v2::Effect::ApplyReplacement {
            replacement: repl,
            duration: v2::Duration::Instant | v2::Duration::UntilEndOfTurn,
        } = &effects[i]
            && is_graveyard_to_exile_replacement(repl)
            && set_last_immediate_cast_exile_on_graveyard(&mut acc.instructions)
        {
            i += 1;
            continue;
        }

        // 2za. Fuse `[MutateObject(PutCounters), AbilityCounterCap { kind, max }]`
        //      (e.g. Clockwork Steed/Avian/Swarm/Beast) by clamping added counters to `max - current`.
        if let Some((capped_eff, next_i)) = try_fuse_ability_counter_cap(effects, i) {
            lower_step_with_target_dispatch(&capped_eff, acc, ctx)?;
            i = next_i;
            continue;
        }

        // 2zb. Fuse `[base_effect(You), ForEach { body: [MutatePlayer(ThatPlayer, DoTheSame)] }]`
        //      (e.g. Curse of Disturbance/Vitality/Opulence/Verbosity) by cloning `base_effect`
        //      with `You` substituted by the acting player.
        if let Some((rewritten_pair, next_i)) = try_fuse_player_action_do_the_same(effects, i) {
            for step in &rewritten_pair {
                lower_step_with_target_dispatch(step, acc, ctx)?;
            }
            i = next_i;
            continue;
        }

        // 2zc. Fuse `[CreateToken | ZoneOp(->BF) | Optional/ForEach wrapping them, EntersTappedAndAttacking(Anaphora, from: [])]`
        //      (and conditional `BranchCondition([EntersTappedAndAttacking])` after `CreateToken`).
        if let Some(next_i) = try_fuse_enters_tapped_and_attacking_followup(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 2z0. Fuse `[PromptChoice(ChooseObject(Compound([TargetObject(ctrl=You), TargetObject(ctrl=Opp/NotYou)]))), ...]`
        //      so downstream references to "the creature you control" / "the creature an opponent controls"
        //      and "those creatures fight each other" bind cleanly to the two MultiTarget slots
        //      (Blizzard Brawl, Tail Swipe, Malamet Battle Glyph, Joust, Hog-Monkey Rampage, Beastie Beatdown).
        if let Some(next_i) = try_fuse_choose_two_creatures_sequence(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 2z1. Fuse `[PromptChoice(ChooseObject(TargetObject(f))), ForEach(Count(TimesKicked), [PromptChoice(ChooseObject(TargetObject(f, another: true)))])]`
        //      into a single `TargetBound::KickerCount { base: 1 }` multi-target slot (e.g. Strength of the Tajuru).
        if let Some(next_i) = try_fuse_kicker_multi_target_choose(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 2z2. Urabrask: fold trailing `Optional([MutatePlayer(GrantPlayPermission(Anaphora))])`
        //      into preceding `NextTimeReplacement.instead` so the play permission applies to the
        //      card exiled by the replacement when the draw is actually replaced.
        if let v2::Effect::NextTimeReplacement {
            player,
            event,
            instead,
            duration,
        } = &effects[i]
            && let Some(v2::Effect::Optional { body: opt_body, .. }) = effects.get(i + 1)
            && opt_body.len() == 1
            && let v2::Effect::MutatePlayer {
                mutation: v2::PlayerMutation::GrantPlayPermission { subject, .. },
                ..
            } = &opt_body[0]
            && matches!(subject.as_ref(), v2::SubjectRef::Anaphora(_))
        {
            let mut merged_instead = instead.clone();
            merged_instead.push(opt_body[0].clone());
            let fused = v2::Effect::NextTimeReplacement {
                player: *player,
                event: event.clone(),
                instead: merged_instead,
                duration: duration.clone(),
            };
            lower_step_with_target_dispatch(&fused, acc, ctx)?;
            i += 2;
            continue;
        }

        // 2z3. Campsite Cuisine: `[Optional([ZoneOp(Sacrifice, Counted(filter, Var(X)))]), ReflexiveTrigger(refl)]`
        //      on a non-X card: sacrifice any number (>=1) of matching permanents, bind `ResolutionX`
        //      to the count sacrificed, and emit the reflexive trigger with X bound.
        if ctx.bound_x_slot.is_none()
            && let v2::Effect::Optional {
                actor: v2::PlayerRef::You,
                body: opt_body,
            } = &effects[i]
            && opt_body.len() == 1
            && let v2::Effect::ZoneOp {
                actor: v2::PlayerRef::You,
                op: v2::ZoneOpKind::Sacrifice,
                subject: sac_subject,
                from,
                to,
                modifiers,
                except,
                count: sac_count,
            } = &opt_body[0]
            && let Some(sac_filter) = match (sac_subject, sac_count) {
                (
                    v2::SubjectRef::Counted {
                        filter,
                        count:
                            v2::CountSpec {
                                count: v2::ValueExpr::Var(v2::VarName::X),
                                ..
                            },
                    },
                    None,
                ) => Some(filter.clone()),
                (
                    v2::SubjectRef::Group(filter)
                    | v2::SubjectRef::All(filter)
                    | v2::SubjectRef::Each(filter),
                    Some(v2::CountSpec {
                        count: v2::ValueExpr::Var(v2::VarName::X),
                        ..
                    }),
                ) => Some(filter.clone()),
                _ => None,
            }
            && let Some(v2::Effect::ReflexiveTrigger(refl_body)) = effects.get(i + 1)
        {
            let any_num_sac = v2::Effect::Optional {
                actor: v2::PlayerRef::You,
                body: vec![v2::Effect::ZoneOp {
                    actor: v2::PlayerRef::You,
                    op: v2::ZoneOpKind::Sacrifice,
                    subject: v2::SubjectRef::Counted {
                        filter: sac_filter.clone(),
                        count: v2::CountSpec {
                            count: v2::ValueExpr::Const(1),
                            up_to: false,
                            any_number: true,
                        },
                    },
                    from: from.clone(),
                    to: to.clone(),
                    modifiers: modifiers.clone(),
                    except: except.clone(),
                    count: None,
                }],
            };
            lower_step_with_target_dispatch(&any_num_sac, acc, ctx)?;
            if let Some(moved_slot) = ctx.last_moved_binding {
                acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec {
                    players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    op: EnginePlayerMutation::BindResolutionX(EngineValueExpr::BoundCount {
                        binding: moved_slot,
                        filter: None,
                    }),
                })));
            }
            let _ = refl_body;
            lower_step_with_target_dispatch(&effects[i + 1], acc, ctx)?;
            i += 2;
            continue;
        }

        // 2z4. Endeavor cycle: `[MutatePlayer(RollDie { sides, count: 2 }), PromptChoice(ChooseCharacteristic(Number)), eff1, eff2..]`
        //      Emit `DieRollMode::ChooseOne` (which stores chosen in `last_die_roll`/`last_action_count`
        //      and the other die in `BindingId::UNCHOSEN_DIE_ROLL`), lower `eff1` with the chosen result,
        //      bind `ResolutionX` to `UNCHOSEN_DIE_ROLL`, and lower `eff2..` with `use_unchosen_die_roll = true`.
        if let v2::Effect::MutatePlayer {
            player: v2::PlayerRef::You,
            mutation: v2::PlayerMutation::RollDie { sides, count: 2 },
            ..
        } = &effects[i]
            && let Some(v2::Effect::PromptChoice {
                chooser: v2::PlayerRef::You,
                kind: v2::ChoiceKind::ChooseCharacteristic(v2::CharacteristicKind::Number),
            }) = effects.get(i + 1)
            && effects.len() >= i + 4
            && let Some(nz_sides) = std::num::NonZeroU16::new(u16::from(*sides))
        {
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: EnginePlayerMutation::RandomEvent(
                    spellwake_engine::toolbox::RandomEventOp::RollDie {
                        sides: nz_sides,
                        count: EngineValueExpr::literal(2),
                        mode: spellwake_engine::program::DieRollMode::ChooseOne,
                        bonus: None,
                        bands: Vec::new(),
                    },
                ),
            })));
            lower_step_with_target_dispatch(&effects[i + 2], acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec {
                players: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                op: EnginePlayerMutation::BindResolutionX(EngineValueExpr::BoundCount {
                    binding: BindingId::UNCHOSEN_DIE_ROLL,
                    filter: None,
                }),
            })));
            let prev_unchosen = ctx.use_unchosen_die_roll;
            ctx.use_unchosen_die_roll = true;
            let tail_res = lower_effects_into(&effects[(i + 3)..], acc, ctx);
            ctx.use_unchosen_die_roll = prev_unchosen;
            tail_res?;
            i = effects.len();
            continue;
        }

        // 3a. Fuse `[GrantPlayPermission, SpendManaAsAnyType]` (directly or via `ScopedDuration`).
        if let Some(next_i) = try_fuse_grant_play_with_any_color(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 3a1. Fuse face-down exile `[Optional(You, [ScopedDuration(LookAt), GrantPlayPermission, (SpendManaAsAnyType)?])]`.
        if let Some(next_i) = try_lower_face_down_look_and_play(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 3a1b. Fuse `[CreateToken | Move(-> Battlefield) | DelayedTrigger(Move -> Battlefield), ApplyReplacement(EntersTapped, Instant)]`.
        if let Some(next_i) = try_fuse_enters_tapped_followup(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 3a2. Fuse `[AddMana / BindVariable(AddMana), ManaRule]` into restricted/retained `EffectManaYield`.
        if let Some(next_i) = try_fuse_add_mana_with_rule(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 3a2a. Fuse `[ChooseCharacteristic(Color), AddMana(ThatColor(amount))]`
        //       (Nykthos, Nyx Lotus, Three Tree City).
        if let Some(next_i) = try_fuse_choose_color_add_mana(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 3a2b. Fuse `[BranchCondition { else_body: [] }, IfPrevious { succeeded: false, body }]`
        //       into `BranchCondition { else_body: body }` (e.g. Blood Lust, Brood Birthing).
        if let v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } = &effects[i]
            && else_body.is_empty()
            && let Some(v2::Effect::IfPrevious {
                succeeded: false,
                body: otherwise_body,
            }) = effects.get(i + 1)
        {
            lower_branch_condition(condition, then_body, otherwise_body, acc, ctx)?;
            i += 2;
            continue;
        }

        // 3a2b2. Fuse `[DealDamage { divided_by: Some(You), .. }, AdjustLife { player: TargetPlayer | TargetOpponent, .. }]`
        //        onto a 2-slot `MultiTarget` preserving `division_slot` (e.g. Fiery Justice).
        if !acc.target_set
            && let v2::Effect::DealDamage {
                source: dmg_src @ v2::SubjectRef::SelfObject,
                target: dmg_tgt,
                amount: dmg_amt,
                divided_by: Some(v2::PlayerRef::You),
            } = &effects[i]
            && let Some(v2::Effect::AdjustLife {
                player: life_player @ (v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent),
                amount: life_amt,
                op: life_op,
            }) = effects.get(i + 1)
            && matches!(
                dmg_tgt,
                v2::SubjectRef::AnyTarget
                    | v2::SubjectRef::AnyTargetCounted { .. }
                    | v2::SubjectRef::TargetObject { .. }
                    | v2::SubjectRef::TargetPlayer { .. }
            )
        {
            let _ = dmg_src;
            let (bt, tc) = atoms::lower_subject_to_target(dmg_tgt, ctx)?;
            if let Some(div_kind) = SingleTargetKind::from_body_target(&bt) {
                let total_expr = value::lower_value_expr(dmg_amt, ctx)?;
                let max_targets = match tc {
                    v2::TargetCount::Exact(n) | v2::TargetCount::UpTo(n) => Some(n),
                    v2::TargetCount::AnyNumber => None,
                    v2::TargetCount::VariableX | v2::TargetCount::UpToX => None,
                };
                let (min_b, max_b) = atoms::lower_target_count_bounds(tc)?;
                let div_slot = ctx.alloc_binding()?;
                let p_slot = ctx.alloc_binding()?;
                let spec = MultiTargetSpec::new(vec![
                    TargetSlotSpec::new(div_kind, min_b, max_b, div_slot),
                    TargetSlotSpec::single(
                        SingleTargetKind::Player {
                            opponents_only: *life_player == v2::PlayerRef::TargetOpponent,
                        },
                        p_slot,
                    ),
                ])
                .with_division_slot(0, total_expr.clone());
                acc.target = BodyTarget::multi(spec);
                acc.target_set = true;
                ctx.has_object_target = true;
                ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                    ObjectQuery::Bound(div_slot),
                    EngineZoneDest::None,
                ))));
                acc.push(Instruction::DealDamage(Box::new(DealDamageSpec::divided(
                    total_expr,
                    max_targets,
                ))));
                let life_val = value::lower_value_expr(life_amt, ctx)?;
                let eng_op = match life_op {
                    v2::LifeOp::Gain => EngineLifeOp::Gain(life_val),
                    v2::LifeOp::Lose => EngineLifeOp::Lose(life_val),
                    v2::LifeOp::Set => EngineLifeOp::Set(life_val),
                };
                acc.push(Instruction::AdjustLife(Box::new(AdjustLifeSpec::new(
                    PlayerSelector::Bound(p_slot),
                    eng_op,
                ))));
                ctx.last_damage_was_self = true;
                i += 2;
                continue;
            }
        }

        // 3a2b. Expand `[BranchCondition(HasKeyword(k0) => GrantKeywords([k0])), SameIsTrueFor(ks)]`
        //       (Odric, Lunarch Marshal; Bleeding Effect; Thunderous Orator; etc.).
        if let Some(next_i) = try_expand_same_is_true_for(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 3a2c. Fuse `[DealDamage, ApplyReplacement(ExcessDamageRedirect) | DelayedTrigger(WhenExcessDamageDealt)]`
        //       into `DealDamageSpec.{excess_to_controller, excess_rider}` (Ram Through, Gandalf's Sanction, Pigment Storm, Megatron).
        if matches!(
            &effects[i],
            v2::Effect::DealDamage { .. } | v2::Effect::BindVariable { .. }
        ) && let Some(next_i) = try_fuse_deal_damage_excess(effects, i, acc, ctx)?
        {
            i = next_i;
            continue;
        }

        // 3a2d. Fuse `[ScopedDuration(UntilEndOfCombat, [ZoneOp]), IfPrevious { succeeded, body }]`
        //       so the followup executes inside the delayed trigger (e.g. Basalt Golem).
        if let v2::Effect::ScopedDuration {
            duration: v2::Duration::UntilEndOfCombat,
            body: eoc_body,
        } = &effects[i]
            && let [
                v2::Effect::ZoneOp {
                    actor,
                    op:
                        op @ (v2::ZoneOpKind::Destroy { .. }
                        | v2::ZoneOpKind::Exile { counters: None, .. }
                        | v2::ZoneOpKind::Sacrifice
                        | v2::ZoneOpKind::Move),
                    subject,
                    from,
                    to,
                    modifiers,
                    except,
                    count: None,
                },
            ] = eoc_body.as_slice()
            && let Some(v2::Effect::IfPrevious {
                succeeded,
                body: follow_body,
            }) = effects.get(i + 1)
        {
            let prev_len = acc.instructions.len();
            lower_delayed_end_of_combat_zone_op(
                *actor,
                op,
                subject,
                from,
                to.as_ref(),
                modifiers,
                except.as_deref(),
                acc,
                ctx,
            )?;
            if let Some(Instruction::ScheduleDelayedStepTrigger { body: dt_body, .. }) =
                acc.instructions[prev_len..].last_mut()
                && let Some(Instruction::ZoneOp(zspec)) = dt_body.instructions.first_mut()
            {
                let succ_slot = ctx.alloc_binding()?;
                zspec.bind_succeeded = Some(succ_slot);
                let mut follow_acc = BodyAcc::new();
                let saved_moved = ctx.last_moved_binding;
                let saved_succ = ctx.last_succeeded_binding;
                let branch_idx = dt_body.instructions.len();
                let cond = if *succeeded {
                    EngineConditionExpr::BoundBool(succ_slot)
                } else {
                    EngineConditionExpr::Not(Box::new(EngineConditionExpr::BoundBool(succ_slot)))
                };
                follow_acc.push(Instruction::BranchCondition {
                    condition: Box::new(cond),
                    destination: 0,
                });
                let follow_res = lower_effects_into(follow_body, &mut follow_acc, ctx);
                ctx.last_moved_binding = saved_moved;
                ctx.last_succeeded_binding = saved_succ;
                if follow_res.is_ok() && !follow_acc.target_set {
                    let after = branch_idx + follow_acc.instructions.len();
                    let delta = isize::try_from(branch_idx).unwrap_or(0);
                    for mut ins in follow_acc.instructions {
                        ins.shift_jumps(delta, 0);
                        dt_body.instructions.push(ins);
                    }
                    if let Some(Instruction::BranchCondition { destination, .. }) =
                        dt_body.instructions.get_mut(branch_idx)
                    {
                        *destination = after;
                    }
                    i += 2;
                    continue;
                }
            }
        }

        // 3a3. Fuse `[DealDamage, ApplyReplacement(Dies(...) => Exile)]` (or conditional creature check) into `exile_if_dies`.
        if let Some(next_i) = try_fuse_deal_damage_exile_if_dies(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 3a3a. Fuse `[PreventDamage { amount: None, .. }, followup]` into `TemporaryStatic`
        //       with `StaticDamageOp::PreventAndFollowup { mode: All, followup }` when supported.
        if let Some(next_i) = try_fuse_prevent_damage_followup(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 3a3a2. Lower `"you may pay any amount of {E}"` followed by a consumer of the paid amount
        //        (e.g. Harnessed Lightning) via a `PromptDomain::Number` energy prompt bound to `slot`.
        if let Some(slot) = try_lower_pay_any_amount_energy(effects, i, acc, ctx)? {
            last_energy_paid_slot = Some(slot);
            i += 1;
            continue;
        }

        // 3a3b. Fuse `[CreateToken(CopyOf) | CopyObject, (MutateObject(It, GrantKeywords([Haste])))?, (DelayedTrigger(Next EndStep, [Sacrifice|Exile(It)]))?]`
        //       into `TokenCopySpec { haste, sacrifice_at_end_step, exile_at_end_step }` (Feldon of the Third Path, etc.).
        if let Some(next_i) = try_fuse_token_copy_followups(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 3a3c. Fuse `[CreateToken(Creature { power: None, toughness: None, .. }), MutateObject(It, SetDynamicBasePT { .. }, Permanent)]`.
        if let Some(next_i) = token::try_fuse_token_dynamic_pt(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 3a4. Fuse `[LookTop(reveal), SeparateIntoPiles(2), (ChoosePile)?, Move(OnePile), Move(OtherPile)]`
        //      into `PlayerMutation::RevealTopTwoPiles` (Fact or Fiction / Sphinx of Uthuun / Steam Augury).
        if let Some(next_i) = try_fuse_reveal_top_two_piles(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 3b. Fuse `[CopyObject / Optional(CopyObject) / DelayedTrigger(CopyObject) / ScopedDuration(DelayedTrigger(CopyObject)), (Optional)? MutatePlayer(Retarget(TheCopy|TheCopies|Them))]`
        //     since `StackOpKind::Copy { may_choose_new_targets: true }` already implements retargeting.
        if matches!(
            &effects[i],
            v2::Effect::CopyObject { .. }
                | v2::Effect::Optional { .. }
                | v2::Effect::DelayedTrigger { .. }
                | v2::Effect::ScopedDuration { .. }
                | v2::Effect::BranchCondition { .. }
                | v2::Effect::IfPrevious { .. }
                | v2::Effect::ForEach { .. }
                | v2::Effect::StartingWith { .. }
                | v2::Effect::Vote { .. }
        ) && effects
            .get(i + 1)
            .is_some_and(|next| extract_copy_retarget_player(next).is_some())
        {
            let prev_len = acc.instructions.len();
            lower_step_with_target_dispatch(&effects[i], acc, ctx)?;
            if is_copy_retarget_followup_matching(
                &effects[i + 1],
                &effects[i],
                &acc.instructions[prev_len..],
            ) {
                i += 2;
                continue;
            }
            i += 1;
            continue;
        }

        // 4-tempt. Distribute a trailing search-shuffle across a Tempting Offer search sequence
        // (`[SearchLibrary(You), (Move)?, Optional(EachOpponent, [Search, ..]), ForEach(EachPlayerWhoDoes, [Search, ..]), Shuffle]`).
        if let Some((rewritten_tempt, next_i)) = try_distribute_tempting_search_shuffle(effects, i)
        {
            lower_effects_into(&rewritten_tempt, acc, ctx)?;
            i = next_i;
            continue;
        }

        // 4. Fuse `[SearchLibrary { shuffle: false }, (Reveal)?, (Move|Exile)?, (post-move)?, Shuffle, (Move to Top)?]`.
        if let Some((fused_list, next_i)) = try_fuse_search_library_sequence(effects, i) {
            if fused_list.len() >= 2 && fused_list[1..].iter().any(effect_has_repeat_process) {
                lower_effects_into(&fused_list, acc, ctx)?;
            } else {
                for fused in &fused_list {
                    lower_step_with_target_dispatch(fused, acc, ctx)?;
                }
            }
            i = next_i;
            continue;
        }

        // 4-branch. Distribute a trailing search-shuffle into a `BranchCondition`, `IfPrevious`,
        // `ReflexiveTrigger`, or `ForEach` arm containing an unshuffled search (e.g. Last Light
        // of Durin's Day, Haunting Echoes, Winds of Abandon).
        if let Some((rewritten, next_i)) = try_distribute_trailing_search_shuffle(effects, i) {
            lower_step_with_target_dispatch(&rewritten, acc, ctx)?;
            i = next_i;
            continue;
        }

        // 4a. Fuse split-destination search (`[SearchLibrary(shuffle: false), (Reveal)?, Move(OneOfThem -> Bf tapped), Move(TheRest -> Hand), Shuffle]`, etc.).
        if let Some(next_i) = try_fuse_split_search_library_sequence(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 4b. Fuse conditional-destination or extra-search sequences (e.g. Stoic Farmer, Tithe, Morbid search).
        if let Some(next_i) = try_fuse_conditional_search_library_sequence(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 4c. Fuse `[ZoneOp/Optional(EachPlayer | EachOpponent), ForEach(EachPlayerWhoCant(same), followup)]`
        //     into a single per-player loop checking `last_succeeded_binding`.
        if let Some(next_i) = try_fuse_for_each_player_who_cant(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 4d. Fuse `[ZoneOp/Optional(EachPlayer | EachOpponent), ForEach(EachPlayerWhoDoes(same), followup)]`
        //     preserving APNAP order via StateTrack counters (Tempting Offer / per-player followups).
        if let Some(next_i) = try_fuse_for_each_player_who_does(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 4e. Collect objects moved inside `ForEach(Player(_), body)` into `ctx.last_moved_binding`
        //     via a temporary object tag when a subsequent effect in the same slice uses object
        //     anaphora (e.g. Jace, Architect of Thought -8).
        if let v2::Effect::ForEach {
            over: v2::ForEachDomain::Player(player_ref),
            body: loop_body,
        } = &effects[i]
            && !ctx.in_loop_player
            && ctx.last_moved_binding.is_none()
            && !ctx.has_object_target
            && effects
                .get((i + 1)..)
                .is_some_and(body_uses_object_anaphora)
        {
            lower_for_each_player_collecting_moved(*player_ref, loop_body, acc, ctx)?;
            i += 1;
            continue;
        }

        // 5. Fuse `Optional` with inline mana payment or follow-up `IfPrevious` / `ReflexiveTrigger`.
        {
            let prev_len = acc.instructions.len();
            if let Some(mut next_i) = try_lower_optional_sequence(effects, i, acc, ctx)? {
                if effects.get(next_i).is_some_and(|next| {
                    is_copy_retarget_followup_matching(
                        next,
                        &effects[i],
                        &acc.instructions[prev_len..],
                    )
                }) {
                    next_i += 1;
                }
                i = next_i;
                continue;
            }
        }

        // 5a. Fuse standalone `MutatePlayer(PayCost(Mana | ScaledMana))` with follow-up
        //     `IfPrevious` / `ReflexiveTrigger` (e.g. Pact upkeep triggers).
        if let Some(next_i) = try_lower_mana_payment_sequence(effects, i, acc, ctx)? {
            i = next_i;
            continue;
        }

        // 5b. Nest a sibling step-delayed trigger using object anaphora inside an immediately
        //     preceding event-delayed trigger (optionally wrapped in `ScopedDuration`) that creates
        //     tokens when no outer antecedent exists (e.g. Dalkovan Encampment: "Whenever you
        //     attack this turn, create tokens. Sacrifice them at the beginning of the next end step.").
        if let Some(
            step_dt @ v2::Effect::DelayedTrigger {
                trigger: v2::DelayedTriggerKind::Step { .. },
                body: step_body,
            },
        ) = effects.get(i + 1)
            && body_uses_object_anaphora(step_body)
            && outer_antecedent_query_for_delayed(acc, ctx).is_none()
        {
            let nested_event_dt = match &effects[i] {
                v2::Effect::DelayedTrigger {
                    trigger: v2::DelayedTriggerKind::Event(trig),
                    body: ev_body,
                } if body_creates_tokens(ev_body) => {
                    let mut merged_body = ev_body.clone();
                    merged_body.push(step_dt.clone());
                    Some(v2::Effect::DelayedTrigger {
                        trigger: v2::DelayedTriggerKind::Event(trig.clone()),
                        body: merged_body,
                    })
                }
                v2::Effect::ScopedDuration { duration, body } => {
                    if let [
                        v2::Effect::DelayedTrigger {
                            trigger: v2::DelayedTriggerKind::Event(trig),
                            body: ev_body,
                        },
                    ] = body.as_slice()
                        && body_creates_tokens(ev_body)
                    {
                        let mut merged_body = ev_body.clone();
                        merged_body.push(step_dt.clone());
                        Some(v2::Effect::ScopedDuration {
                            duration: duration.clone(),
                            body: vec![v2::Effect::DelayedTrigger {
                                trigger: v2::DelayedTriggerKind::Event(trig.clone()),
                                body: merged_body,
                            }],
                        })
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some(fused) = nested_event_dt {
                lower_step_with_target_dispatch(&fused, acc, ctx)?;
                i += 2;
                continue;
            }
        }

        // 6. Fuse `[BranchCondition { condition, then_body, else_body: [] }, IfPrevious { succeeded: false, body }]`
        //    into a single two-armed `BranchCondition`.
        if let v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } = &effects[i]
            && else_body.is_empty()
            && let Some(v2::Effect::IfPrevious {
                succeeded: false,
                body: otherwise_body,
            }) = effects.get(i + 1)
        {
            let fused = v2::Effect::BranchCondition {
                condition: condition.clone(),
                then_body: then_body.clone(),
                else_body: otherwise_body.clone(),
            };
            lower_step_with_target_dispatch(&fused, acc, ctx)?;
            i += 2;
            continue;
        }

        // 6a. When a body already carries a target (or FixedTargetClauses) and the next step is
        //     `Choose [up to one] target <X>` followed by an effect acting on that target, lower
        //     the pair together as one independent `FixedTargetClause`.
        if ctx.inside_control_flow_depth == 0
            && (acc.target_set
                || acc
                    .instructions
                    .iter()
                    .any(|ins| matches!(ins, Instruction::FixedTargetClause(_))))
            && let v2::Effect::PromptChoice {
                kind:
                    v2::ChoiceKind::ChooseObject(
                        v2::SubjectRef::TargetObject {
                            count: v2::TargetCount::Exact(1..) | v2::TargetCount::UpTo(1..),
                            another: false,
                            ..
                        }
                        | v2::SubjectRef::TargetPlayer {
                            count: v2::TargetCount::Exact(1),
                            ..
                        }
                        | v2::SubjectRef::AnyTarget,
                    ),
                ..
            } = &effects[i]
            && i + 1 < effects.len()
        {
            let saved_acc = acc.clone();
            let saved_ctx = CtxFlowSnapshot::capture(ctx);
            ctx.has_object_target = false;
            ctx.has_spell_target = false;
            ctx.last_player_target = None;
            ctx.last_moved_binding = None;
            let mut sub_acc = BodyAcc::new();
            let pair_res = (|| -> LowerResult<ExecutableBody> {
                lower_one_effect(&effects[i], &mut sub_acc, ctx)?;
                lower_one_effect(&effects[i + 1], &mut sub_acc, ctx)?;
                sub_acc.into_body()
            })();
            if let Ok(mut next_body) = pair_res
                && !has_disallowed_fixed_clause_bounds(&next_body)
                && next_body.target != BodyTarget::None
                && next_body
                    .instructions
                    .iter()
                    .any(Instruction::uses_mode_target)
            {
                let already_fixed = acc
                    .instructions
                    .iter()
                    .any(|ins| matches!(ins, Instruction::FixedTargetClause(_)));
                let promoted = if already_fixed {
                    let first_binds_ctrl = acc
                        .instructions
                        .iter()
                        .find_map(|ins| match ins {
                            Instruction::FixedTargetClause(b) => Some(b.as_ref()),
                            _ => None,
                        })
                        .is_some_and(fixed_clause_binds_first_target_controller);
                    if first_binds_ctrl
                        && !(ctx.in_trigger && ctx.trigger_has_participant)
                        && !effect_has_another_target(&effects[i + 1])
                    {
                        rewrite_related_player_to_first_target_controller(&mut next_body);
                    }
                    acc.push(Instruction::FixedTargetClause(Box::new(next_body)));
                    true
                } else {
                    match mem::take(acc).into_body() {
                        Ok(prior_body)
                            if !has_disallowed_fixed_clause_bounds(&prior_body)
                                && prior_body
                                    .instructions
                                    .iter()
                                    .any(Instruction::uses_mode_target) =>
                        {
                            if fixed_clause_binds_first_target_controller(&prior_body)
                                && !(ctx.in_trigger && ctx.trigger_has_participant)
                                && !effect_has_another_target(&effects[i + 1])
                            {
                                rewrite_related_player_to_first_target_controller(&mut next_body);
                            }
                            acc.push(Instruction::FixedTargetClause(Box::new(prior_body)));
                            acc.push(Instruction::FixedTargetClause(Box::new(next_body)));
                            true
                        }
                        _ => false,
                    }
                };
                if promoted {
                    last_multi_player_group = None;
                    i += 2;
                    continue;
                }
            }
            *acc = saved_acc;
            saved_ctx.restore(ctx);
        }

        // 6b. After `Choose target player/opponent`, resolve `ThatPlayer` controller/owner/zone
        //     references in subsequent non-looping value expressions to `TargetPlayer`/`TargetOpponent`
        //     so `Count(filter(controller: ThatPlayer))` consumes the registered player target.
        if !ctx.in_loop_player
            && let v2::Effect::PromptChoice {
                kind:
                    v2::ChoiceKind::ChooseObject(v2::SubjectRef::TargetPlayer {
                        opponent_only,
                        count: v2::TargetCount::Exact(1),
                    }),
                ..
            } = &effects[i]
            && i + 1 < effects.len()
        {
            lower_step_with_target_dispatch(&effects[i], acc, ctx)?;
            if let Some(rewritten_tail) =
                try_rewrite_target_player_anaphora_tail(&effects[i + 1..], *opponent_only)
            {
                lower_effects_into(&rewritten_tail, acc, ctx)?;
                break;
            }
            i += 1;
            continue;
        }

        // 6c. After `Choose [up to N] target <objects>` or a multi-target mutation, a following
        //     `ForEach(Object(simple_filter), body)` ("For each of those creatures" / "For each of them")
        //     iterates `ObjectQuery::Targets` rather than scanning the entire battlefield
        //     (Hate Mirage, Hunted by The Family, Become Brutes).
        let is_target_echo_for_each = match (&effects[i], effects.get(i + 1)) {
            (
                v2::Effect::PromptChoice {
                    kind: v2::ChoiceKind::ChooseObject(v2::SubjectRef::TargetObject { .. }),
                    ..
                },
                Some(v2::Effect::ForEach {
                    over: v2::ForEachDomain::Object(loop_filter),
                    ..
                }),
            ) => is_anaphoric_target_echo_filter(loop_filter),
            (
                v2::Effect::MutateObject {
                    subject:
                        v2::SubjectRef::TargetObject {
                            filter: target_filter,
                            count,
                            ..
                        },
                    ..
                },
                Some(v2::Effect::ForEach {
                    over: v2::ForEachDomain::Object(loop_filter),
                    body: loop_body,
                }),
            ) => {
                !matches!(count, v2::TargetCount::Exact(1))
                    && is_anaphoric_target_echo_filter(loop_filter)
                    && loop_filter.any_types == target_filter.any_types
                    && loop_filter.all_types == target_filter.all_types
                    && body_uses_object_anaphora(loop_body)
            }
            _ => false,
        };
        if is_target_echo_for_each
            && let Some(v2::Effect::ForEach {
                body: loop_body, ..
            }) = effects.get(i + 1)
        {
            lower_step_with_target_dispatch(&effects[i], acc, ctx)?;
            let prev_len = acc.instructions.len();
            lower_for_each_over_query(ObjectQuery::Targets, loop_body, acc, ctx)?;
            let next_i = try_absorb_token_copy_followups_after(
                effects,
                i + 2,
                &mut acc.instructions[prev_len..],
            );
            last_multi_player_group = None;
            i = next_i;
            continue;
        }

        // 6d. When a prior step acted on a multi-player group (e.g. `EachOpponent` on Skull Rend)
        //     and a follow-up step refers to `ThatPlayer` with no single player/object target bound,
        //     wrap the follow-up step in `ForEachPlayerQuery` over that same group.
        if !ctx.in_loop_player
            && !ctx.in_trigger
            && !acc.target_set
            && ctx.last_player_target.is_none()
            && let Some(group) = last_multi_player_group
            && effect_references_that_player(&effects[i])
        {
            let selector = lower_player_selector(group, acc, ctx)?;
            let prev_loop = ctx.in_loop_player;
            ctx.in_loop_player = true;
            let sub_body_res = lower_effect_body(std::slice::from_ref(&effects[i]), ctx);
            ctx.in_loop_player = prev_loop;
            let sub_body = sub_body_res?;
            acc.push(Instruction::ForEachPlayerQuery {
                selector: Box::new(selector),
                bind_player: BindingId::LOOP_PLAYER,
                body: Box::new(sub_body),
            });
            i += 1;
            continue;
        }

        let step_multi_group = extract_effect_multi_player_group(&effects[i]);
        let is_life_loss_step = is_life_loss_producer(&effects[i]);
        let wants_life_lost_bind =
            is_life_loss_step && has_downstream_life_lost_consumer(&effects[i + 1..]);
        let prev_ins_len = acc.instructions.len();
        lower_step_with_target_dispatch(&effects[i], acc, ctx)?;
        if wants_life_lost_bind {
            if acc.instructions.len() == prev_ins_len + 1
                && let Instruction::AdjustLife(spec) = &mut acc.instructions[prev_ins_len]
                && spec.bind_amount.is_none()
                && matches!(
                    spec.op,
                    EngineLifeOp::Lose(_) | EngineLifeOp::LoseHalf { .. } | EngineLifeOp::Pay(_)
                )
            {
                let slot = ctx.alloc_binding()?;
                spec.bind_amount = Some(slot);
                last_life_lost_slot = Some(slot);
            } else {
                last_life_lost_slot = None;
            }
        } else if is_life_loss_step {
            last_life_lost_slot = None;
        }
        if let Some(group) = step_multi_group {
            last_multi_player_group = Some(group);
        } else if acc.target_set || ctx.last_player_target.is_some() {
            last_multi_player_group = None;
        }
        if let Some(next_eff) = effects.get(i + 1)
            && let Some(emitted) = acc.instructions.get(prev_ins_len..)
            && is_copy_retarget_followup_matching(next_eff, &effects[i], emitted)
        {
            i += 2;
            continue;
        }
        i += 1;
    }
    normalize_body_target_bounds(acc);
    Ok(())
}

fn rewrite_that_player_in_filter(f: &mut v2::ObjectFilter, opponent_only: bool) -> bool {
    let target_ctrl = if opponent_only {
        ast::ControllerRelation::TargetOpponent
    } else {
        ast::ControllerRelation::TargetPlayer
    };
    let target_zone = if opponent_only {
        v2::ZoneOwner::TargetOpponent
    } else {
        v2::ZoneOwner::TargetPlayer
    };
    let mut changed = false;
    if matches!(
        f.controller,
        Some(ast::ControllerRelation::ThatPlayer | ast::ControllerRelation::OwnerThatPlayer)
    ) {
        f.controller = Some(target_ctrl);
        changed = true;
    }
    if matches!(
        f.owner,
        Some(ast::ControllerRelation::ThatPlayer | ast::ControllerRelation::OwnerThatPlayer)
    ) {
        f.owner = Some(target_ctrl);
        changed = true;
    }
    for z in &mut f.zones {
        if z.owner == v2::ZoneOwner::ThatPlayer {
            z.owner = target_zone;
            changed = true;
        }
    }
    for sb in &mut f.stat_bounds {
        changed |= rewrite_that_player_in_value(&mut sb.value, opponent_only);
    }
    for pred in &mut f.predicates {
        if let v2::FilterPredicate::AnyOf(subs) = pred {
            for sub in subs {
                changed |= rewrite_that_player_in_filter(sub, opponent_only);
            }
        }
    }
    changed
}

fn rewrite_that_player_in_value(expr: &mut v2::ValueExpr, opponent_only: bool) -> bool {
    let target_zone = if opponent_only {
        v2::ZoneOwner::TargetOpponent
    } else {
        v2::ZoneOwner::TargetPlayer
    };
    match expr {
        v2::ValueExpr::Count(f)
        | v2::ValueExpr::AggregateStat { filter: f, .. }
        | v2::ValueExpr::ManaSpentFromFilter(f)
        | v2::ValueExpr::DistinctCounterKinds(f)
        | v2::ValueExpr::DistinctCardTypesAmong(f) => {
            rewrite_that_player_in_filter(f, opponent_only)
        }
        v2::ValueExpr::DistinctCardTypes(z) | v2::ValueExpr::DistinctManaValues(z) => {
            if z.owner == v2::ZoneOwner::ThatPlayer {
                z.owner = target_zone;
                true
            } else {
                false
            }
        }
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            let ca = rewrite_that_player_in_value(a, opponent_only);
            let cb = rewrite_that_player_in_value(b, opponent_only);
            ca || cb
        }
        v2::ValueExpr::Div { expr: inner, .. } => {
            rewrite_that_player_in_value(inner, opponent_only)
        }
        _ => false,
    }
}

fn rewrite_chosen_player_ref(p: &mut v2::PlayerRef) -> bool {
    if *p == v2::PlayerRef::ChosenPlayer {
        *p = v2::PlayerRef::ThatPlayer;
        true
    } else {
        false
    }
}

fn rewrite_target_player_anaphora_in_effects(
    effects: &mut [v2::Effect],
    opponent_only: bool,
) -> bool {
    let mut changed = false;
    for eff in effects {
        if matches!(
            eff,
            v2::Effect::PromptChoice {
                kind: v2::ChoiceKind::ChooseObject(
                    v2::SubjectRef::Player(_) | v2::SubjectRef::TargetPlayer { .. }
                ),
                ..
            }
        ) {
            break;
        }
        match eff {
            v2::Effect::MutatePlayer {
                player, mutation, ..
            } if !zone_op::is_multi_player_ref(*player) => {
                changed |= rewrite_chosen_player_ref(player);
                if let v2::PlayerMutation::GainCounters { count, .. } = mutation {
                    changed |= rewrite_that_player_in_value(count, opponent_only);
                }
            }
            v2::Effect::AdjustLife { player, amount, .. }
                if !zone_op::is_multi_player_ref(*player) =>
            {
                changed |= rewrite_chosen_player_ref(player);
                changed |= rewrite_that_player_in_value(amount, opponent_only);
            }
            v2::Effect::CreateToken {
                controller, count, ..
            } if !zone_op::is_multi_player_ref(*controller) => {
                changed |= rewrite_chosen_player_ref(controller);
                changed |= rewrite_that_player_in_value(count, opponent_only);
            }
            v2::Effect::DealDamage { target, amount, .. } => {
                if let v2::SubjectRef::Player(p) = target {
                    changed |= rewrite_chosen_player_ref(p);
                }
                changed |= rewrite_that_player_in_value(amount, opponent_only);
            }
            v2::Effect::ZoneOp {
                actor,
                subject,
                count,
                ..
            } if !zone_op::is_multi_player_ref(*actor) => {
                changed |= rewrite_chosen_player_ref(actor);
                match subject {
                    v2::SubjectRef::Player(p) | v2::SubjectRef::HandOf(p) => {
                        changed |= rewrite_chosen_player_ref(p);
                    }
                    _ => {}
                }
                if let Some(cs) = count {
                    changed |= rewrite_that_player_in_value(&mut cs.count, opponent_only);
                }
            }
            v2::Effect::BindVariable { expr, body, .. } => {
                changed |= rewrite_that_player_in_value(expr, opponent_only);
                changed |= rewrite_target_player_anaphora_in_effects(body, opponent_only);
            }
            v2::Effect::Optional { actor, body } => {
                changed |= rewrite_chosen_player_ref(actor);
                changed |= rewrite_target_player_anaphora_in_effects(body, opponent_only);
            }
            v2::Effect::ScopedDuration { body, .. }
            | v2::Effect::IfPrevious { body, .. }
            | v2::Effect::Unless { body, .. } => {
                changed |= rewrite_target_player_anaphora_in_effects(body, opponent_only);
            }
            v2::Effect::UnlessEffect { body, unless } => {
                changed |= rewrite_target_player_anaphora_in_effects(body, opponent_only);
                changed |= rewrite_target_player_anaphora_in_effects(unless, opponent_only);
            }
            v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            } => {
                changed |= rewrite_that_player_in_condition(condition, opponent_only);
                changed |= rewrite_target_player_anaphora_in_effects(then_body, opponent_only);
                changed |= rewrite_target_player_anaphora_in_effects(else_body, opponent_only);
            }
            _ => {}
        }
    }
    changed
}

fn rewrite_that_player_ref_to_target(p: &mut v2::PlayerRef, opponent_only: bool) -> bool {
    if matches!(*p, v2::PlayerRef::ThatPlayer | v2::PlayerRef::ChosenPlayer) {
        *p = if opponent_only {
            v2::PlayerRef::TargetOpponent
        } else {
            v2::PlayerRef::TargetPlayer
        };
        true
    } else {
        false
    }
}

fn rewrite_that_player_in_condition(cond: &mut v2::ConditionExpr, opponent_only: bool) -> bool {
    match cond {
        v2::ConditionExpr::Compare { lhs, rhs, .. } => {
            let ca = rewrite_that_player_in_value(lhs, opponent_only);
            let cb = rewrite_that_player_in_value(rhs, opponent_only);
            ca || cb
        }
        v2::ConditionExpr::ControlsMoreThan {
            player,
            other,
            filter,
        } => {
            let cp = rewrite_that_player_ref_to_target(player, opponent_only);
            let co = rewrite_that_player_ref_to_target(other, opponent_only);
            let cf = rewrite_that_player_in_filter(filter, opponent_only);
            cp || co || cf
        }
        v2::ConditionExpr::Controls { player, filter, .. }
        | v2::ConditionExpr::SacrificedPermanentThisTurn { player, filter } => {
            let cp = rewrite_that_player_ref_to_target(player, opponent_only);
            let cf = rewrite_that_player_in_filter(filter, opponent_only);
            cp || cf
        }
        v2::ConditionExpr::ControlsSubject { player, .. }
        | v2::ConditionExpr::PlayerHasCounters { player, .. }
        | v2::ConditionExpr::PlayerCheck { player, .. } => {
            rewrite_that_player_ref_to_target(player, opponent_only)
        }
        v2::ConditionExpr::PlayerTurnEvent { player, filter, .. } => {
            let cp = rewrite_that_player_ref_to_target(player, opponent_only);
            let cf = filter
                .as_mut()
                .is_some_and(|f| rewrite_that_player_in_filter(f, opponent_only));
            cp || cf
        }
        v2::ConditionExpr::PermanentEnteredThisTurn {
            filter, controller, ..
        } => {
            let cp = rewrite_that_player_ref_to_target(controller, opponent_only);
            let cf = rewrite_that_player_in_filter(filter, opponent_only);
            cp || cf
        }
        v2::ConditionExpr::SubjectMatches { filter, .. }
        | v2::ConditionExpr::ZoneHasCount { filter, .. } => {
            rewrite_that_player_in_filter(filter, opponent_only)
        }
        v2::ConditionExpr::Not(inner) => rewrite_that_player_in_condition(inner, opponent_only),
        v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
            let ca = rewrite_that_player_in_condition(a, opponent_only);
            let cb = rewrite_that_player_in_condition(b, opponent_only);
            ca || cb
        }
        _ => false,
    }
}

fn try_rewrite_target_player_anaphora_tail(
    tail: &[v2::Effect],
    opponent_only: bool,
) -> Option<Vec<v2::Effect>> {
    let mut cloned = tail.to_vec();
    rewrite_target_player_anaphora_in_effects(&mut cloned, opponent_only).then_some(cloned)
}

/// Normalize target bounds so `x_target_count` and `up_to_x_target_count`
/// satisfy `ExecutableBody::validate_in_with_facts` invariants.
fn normalize_body_target_bounds(acc: &mut BodyAcc) {
    if (acc.x_target_count || acc.up_to_x_target_count) && acc.target_bounds.is_none() {
        let supports_bounds = matches!(
            acc.target,
            BodyTarget::Object {
                zone: TargetZone::Battlefield
                    | TargetZone::OwnGraveyard
                    | TargetZone::AnyGraveyard { .. }
                    | TargetZone::Exile {
                        owned_flashback_only: false
                    },
                ..
            }
        );
        if supports_bounds {
            acc.target_bounds = Some((0, u16::MAX));
        }
    }
}

/// Register any `TargetOpponent` or `TargetPlayer` reference embedded inside a `v2::ValueExpr`.
pub(crate) fn register_value_expr_player_targets(
    expr: &v2::ValueExpr,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match expr {
        v2::ValueExpr::Count(f)
        | v2::ValueExpr::AggregateStat { filter: f, .. }
        | v2::ValueExpr::ManaSpentFromFilter(f)
        | v2::ValueExpr::DistinctCounterKinds(f)
        | v2::ValueExpr::DistinctCardTypesAmong(f)
        | v2::ValueExpr::MaxPlayerCount { filter: f, .. }
        | v2::ValueExpr::MinPlayerCount { filter: f, .. } => {
            register_filter_player_targets(f, acc, ctx)
        }
        v2::ValueExpr::PlayerCounterCount { player, .. }
        | v2::ValueExpr::DomainCount(player)
        | v2::ValueExpr::PartySize(player)
        | v2::ValueExpr::PlayerStat { player, .. }
        | v2::ValueExpr::Speed(player)
        | v2::ValueExpr::CommanderCastCount(player)
        | v2::ValueExpr::DamageDealtToPlayerThisTurn(player)
        | v2::ValueExpr::StartingLifeTotal(player)
        | v2::ValueExpr::HalfStartingLifeTotal { player, .. }
        | v2::ValueExpr::DungeonsCompleted { player, .. } => {
            register_player_ref_target(*player, acc, ctx)
        }
        v2::ValueExpr::TokensCreatedThisTurn { player, filter } => {
            register_player_ref_target(*player, acc, ctx)?;
            if let Some(f) = filter {
                register_filter_player_targets(f, acc, ctx)?;
            }
            Ok(())
        }
        v2::ValueExpr::SpellsCastByPlayerThisTurn { player, filter }
        | v2::ValueExpr::PermanentsSacrificedThisTurn { player, filter } => {
            register_player_ref_target(*player, acc, ctx)?;
            register_filter_player_targets(filter, acc, ctx)
        }
        v2::ValueExpr::ExcessOverYourCount {
            player,
            filter,
            your_filter,
        } => {
            register_player_ref_target(*player, acc, ctx)?;
            register_filter_player_targets(filter, acc, ctx)?;
            register_filter_player_targets(your_filter, acc, ctx)
        }
        v2::ValueExpr::CardsPutIntoGraveyardThisTurn { zone_owner, .. } => {
            register_zone_owner_target(*zone_owner, acc, ctx)
        }
        v2::ValueExpr::DamageDealtToSubjectThisTurn { target, source } => {
            if matches!(target.as_ref(), v2::SubjectRef::TargetObject { .. }) {
                let (bt, tc) = atoms::lower_subject_to_target(target, ctx)?;
                acc.register_target(bt, tc)?;
                sync_ctx_target_flags(acc, ctx);
            } else {
                register_subject_filter_player_targets(target, acc, ctx)?;
            }
            if let Some(src) = source {
                register_filter_player_targets(src, acc, ctx)?;
            }
            Ok(())
        }
        v2::ValueExpr::EventCountThisTurn {
            player: Some(p), ..
        } => register_player_ref_target(*p, acc, ctx),
        v2::ValueExpr::DistinctCardTypes(z) | v2::ValueExpr::DistinctManaValues(z) => {
            register_zone_owner_target(z.owner, acc, ctx)
        }
        v2::ValueExpr::CounterCount { subject, .. }
        | v2::ValueExpr::ColorCount(subject)
        | v2::ValueExpr::ObjectStat { subject, .. }
        | v2::ValueExpr::StatDifference(subject) => {
            if matches!(subject.as_ref(), v2::SubjectRef::TargetObject { .. }) {
                let (bt, tc) = atoms::lower_subject_to_target(subject, ctx)?;
                acc.register_target(bt, tc)?;
                sync_ctx_target_flags(acc, ctx);
                Ok(())
            } else {
                register_subject_filter_player_targets(subject, acc, ctx)
            }
        }
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            register_value_expr_player_targets(a, acc, ctx)?;
            register_value_expr_player_targets(b, acc, ctx)
        }
        v2::ValueExpr::Div { expr: inner, .. } => {
            register_value_expr_player_targets(inner, acc, ctx)
        }
        _ => Ok(()),
    }
}

/// Register any `TargetOpponent` or `TargetPlayer` embedded inside a non-targeting `ObjectFilter`.
pub(crate) fn register_filter_player_targets(
    f: &v2::ObjectFilter,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if let Some(rel) = f.controller {
        register_controller_rel_target(rel, acc, ctx)?;
    }
    if let Some(rel) = f.owner {
        register_controller_rel_target(rel, acc, ctx)?;
    }
    for z in &f.zones {
        register_zone_owner_target(z.owner, acc, ctx)?;
    }
    for sb in &f.stat_bounds {
        register_value_expr_player_targets(&sb.value, acc, ctx)?;
    }
    for pred in &f.predicates {
        match pred {
            v2::FilterPredicate::AnyOf(subs) => {
                for sub in subs {
                    register_filter_player_targets(sub, acc, ctx)?;
                }
            }
            v2::FilterPredicate::Exclude(subj) => {
                register_subject_filter_player_targets(subj, acc, ctx)?;
            }
            v2::FilterPredicate::ControlledByPlayerRef(player)
            | v2::FilterPredicate::DealtDamageToPlayer { player, .. } => {
                register_player_ref_target(*player, acc, ctx)?;
            }
            v2::FilterPredicate::GreatestStat { scope, .. }
            | v2::FilterPredicate::LeastStat { scope, .. }
            | v2::FilterPredicate::FromSource(scope) => {
                register_filter_player_targets(scope, acc, ctx)?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// Register player targets embedded inside non-targeting group/counted subjects or player subjects.
pub(crate) fn register_subject_filter_player_targets(
    subject: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match subject {
        v2::SubjectRef::Each(f)
        | v2::SubjectRef::All(f)
        | v2::SubjectRef::Group(f)
        | v2::SubjectRef::Counted { filter: f, .. } => register_filter_player_targets(f, acc, ctx),
        v2::SubjectRef::Player(p) | v2::SubjectRef::HandOf(p) => {
            register_player_ref_target(*p, acc, ctx)
        }
        v2::SubjectRef::TopCardOf(z) => register_zone_owner_target(z.owner, acc, ctx),
        v2::SubjectRef::Compound(parts) => {
            for part in parts {
                if !matches!(
                    part,
                    v2::SubjectRef::TargetObject { .. }
                        | v2::SubjectRef::AnyTarget
                        | v2::SubjectRef::TargetPlayer { .. }
                ) {
                    register_subject_filter_player_targets(part, acc, ctx)?;
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn register_player_ref_target(
    player: v2::PlayerRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match player {
        v2::PlayerRef::TargetOpponent => {
            acc.register_target(BodyTarget::SINGLE_OPPONENT, v2::TargetCount::Exact(1))?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            Ok(())
        }
        v2::PlayerRef::TargetPlayer => {
            acc.register_target(BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1))?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            Ok(())
        }
        _ => Ok(()),
    }
}

fn register_zone_owner_target(
    owner: v2::ZoneOwner,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match owner {
        v2::ZoneOwner::TargetOpponent => {
            acc.register_target(BodyTarget::SINGLE_OPPONENT, v2::TargetCount::Exact(1))?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            Ok(())
        }
        v2::ZoneOwner::TargetPlayer => {
            acc.register_target(BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1))?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            Ok(())
        }
        _ => Ok(()),
    }
}

fn register_controller_rel_target(
    rel: ast::ControllerRelation,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match rel {
        ast::ControllerRelation::TargetOpponent => {
            acc.register_target(BodyTarget::SINGLE_OPPONENT, v2::TargetCount::Exact(1))?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            Ok(())
        }
        ast::ControllerRelation::TargetPlayer => {
            acc.register_target(BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1))?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            Ok(())
        }
        _ => Ok(()),
    }
}

fn has_disallowed_fixed_clause_bounds(body: &ExecutableBody) -> bool {
    body.has_x_target_count()
        || body.has_up_to_x_target_count()
        || body
            .permanent_target_bounds()
            .is_some_and(|(_, max)| max >= usize::from(u16::MAX))
}

fn is_single_target_compound_part(subj: &v2::SubjectRef) -> bool {
    matches!(
        subj,
        v2::SubjectRef::TargetObject { .. }
            | v2::SubjectRef::TargetPlayer { .. }
            | v2::SubjectRef::AnyTarget
            | v2::SubjectRef::AnyTargetCounted { .. }
    )
}

fn try_split_multi_target_compound_effect(eff: &v2::Effect) -> Option<Vec<v2::Effect>> {
    match eff {
        v2::Effect::ZoneOp {
            actor,
            op,
            subject: v2::SubjectRef::Compound(parts),
            from,
            to,
            modifiers,
            except,
            count,
        } if parts.len() >= 2 && parts.iter().all(is_single_target_compound_part) => Some(
            parts
                .iter()
                .map(|part| v2::Effect::ZoneOp {
                    actor: *actor,
                    op: op.clone(),
                    subject: part.clone(),
                    from: from.clone(),
                    to: to.clone(),
                    modifiers: modifiers.clone(),
                    except: except.clone(),
                    count: count.clone(),
                })
                .collect(),
        ),
        v2::Effect::MutateObject {
            subject: v2::SubjectRef::Compound(parts),
            mutation,
            duration,
        } if parts.len() >= 2 && parts.iter().all(is_single_target_compound_part) => Some(
            parts
                .iter()
                .map(|part| v2::Effect::MutateObject {
                    subject: part.clone(),
                    mutation: mutation.clone(),
                    duration: duration.clone(),
                })
                .collect(),
        ),
        v2::Effect::DealDamage {
            source,
            target: v2::SubjectRef::Compound(parts),
            amount,
            divided_by: None,
        } if parts.len() >= 2 && parts.iter().all(is_single_target_compound_part) => Some(
            parts
                .iter()
                .map(|part| v2::Effect::DealDamage {
                    source: source.clone(),
                    target: part.clone(),
                    amount: amount.clone(),
                    divided_by: None,
                })
                .collect(),
        ),
        _ => None,
    }
}

fn fixed_clause_binds_first_target_controller(body: &ExecutableBody) -> bool {
    !body.is_up_to_one_target()
        && matches!(
            body.target,
            BodyTarget::Player { .. }
                | BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                }
                | BodyTarget::AnyTarget(_)
        )
}

fn rewrite_related_player_to_first_target_controller(body: &mut ExecutableBody) {
    let map_clause = |mut c: ObjectClause| {
        if matches!(c.controller, ControllerFilter::RelatedPlayer) {
            c.controller = ControllerFilter::FirstTargetController;
        }
        if matches!(c.owner, ControllerFilter::RelatedPlayer) {
            c.owner = ControllerFilter::FirstTargetController;
        }
        c
    };
    if let BodyTarget::Object {
        zone: TargetZone::Battlefield,
        filter,
    } = &mut body.target
        && filter.has_related_player()
    {
        *filter = filter.map_clauses(map_clause);
    }
}

fn subject_has_another_target(subj: &v2::SubjectRef) -> bool {
    match subj {
        v2::SubjectRef::TargetObject { another, .. }
        | v2::SubjectRef::AnyTargetCounted { another, .. } => *another,
        v2::SubjectRef::Compound(parts) => parts.iter().any(subject_has_another_target),
        _ => false,
    }
}

fn effect_has_another_target(eff: &v2::Effect) -> bool {
    match eff {
        v2::Effect::ZoneOp {
            subject, except, ..
        } => {
            subject_has_another_target(subject)
                || except.as_deref().is_some_and(subject_has_another_target)
        }
        v2::Effect::MutateObject {
            subject, mutation, ..
        } => {
            subject_has_another_target(subject)
                || matches!(
                    mutation,
                    v2::ObjectMutation::Fight(other) if subject_has_another_target(other)
                )
        }
        v2::Effect::DealDamage { source, target, .. } => {
            subject_has_another_target(source) || subject_has_another_target(target)
        }
        v2::Effect::CopyObject { subject, .. } | v2::Effect::ExchangeControl { subject } => {
            subject_has_another_target(subject)
        }
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::Unless { body, .. }
        | v2::Effect::ForEach { body, .. } => body.iter().any(effect_has_another_target),
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            then_body.iter().any(effect_has_another_target)
                || else_body.iter().any(effect_has_another_target)
        }
        _ => false,
    }
}

fn lower_step_with_target_dispatch(
    eff: &v2::Effect,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if matches!(acc.target, BodyTarget::MultiTarget(_)) {
        let saved_acc = acc.clone();
        let saved_ctx = CtxFlowSnapshot::capture(ctx);
        let mut sub_acc = BodyAcc::new();
        match lower_one_effect(eff, &mut sub_acc, ctx) {
            Ok(()) => {
                if sub_acc.instructions.is_empty() {
                    if sub_acc.target_set {
                        return Err(LoweringError::Unsupported("v2:multiple-distinct-targets"));
                    }
                    return Ok(());
                }
                if sub_acc.target_set {
                    if try_append_sub_acc_as_multi_slot(acc, sub_acc, eff, ctx)? {
                        return Ok(());
                    }
                    *acc = saved_acc;
                    saved_ctx.restore(ctx);
                    return Err(LoweringError::Unsupported("v2:multiple-distinct-targets"));
                }
                extend_shifted_instructions(acc, sub_acc.instructions);
                return Ok(());
            }
            Err(LoweringError::Unsupported("v2:target:compound-subject"))
                if ctx.inside_control_flow_depth == 0 =>
            {
                *acc = saved_acc;
                saved_ctx.restore(ctx);
                if let Some(split_effects) = try_split_multi_target_compound_effect(eff) {
                    for sub in &split_effects {
                        lower_step_with_target_dispatch(sub, acc, ctx)?;
                    }
                    return Ok(());
                }
                return Err(LoweringError::Unsupported("v2:target:compound-subject"));
            }
            Err(LoweringError::Unsupported(
                "v2:subject:unbound-anaphora"
                | "v2:subject:unbound-same-target"
                | "v2:player:unbound-that-player"
                | "v2:player:unbound-its-controller"
                | "v2:player:unbound-its-owner"
                | "v2:player:unbound-spell-controller",
            )) => {
                *acc = saved_acc;
                saved_ctx.restore(ctx);
                return lower_one_effect(eff, acc, ctx);
            }
            Err(err) => {
                *acc = saved_acc;
                saved_ctx.restore(ctx);
                return Err(err);
            }
        }
    }

    let already_fixed_clauses = acc
        .instructions
        .iter()
        .any(|ins| matches!(ins, Instruction::FixedTargetClause(_)));

    if already_fixed_clauses {
        let saved_ctx = CtxFlowSnapshot::capture(ctx);
        let mut sub_acc = BodyAcc::new();
        match lower_one_effect(eff, &mut sub_acc, ctx) {
            Ok(()) => {
                if sub_acc.instructions.is_empty() {
                    if sub_acc.target_set {
                        return Err(LoweringError::Unsupported("v2:multiple-distinct-targets"));
                    }
                    return Ok(());
                }
                if sub_acc.target_set {
                    let mut sub_body = sub_acc.into_body()?;
                    if has_disallowed_fixed_clause_bounds(&sub_body)
                        || !sub_body
                            .instructions
                            .iter()
                            .any(Instruction::uses_mode_target)
                    {
                        return Err(LoweringError::Unsupported("v2:multiple-distinct-targets"));
                    }
                    let first_binds_ctrl = acc
                        .instructions
                        .iter()
                        .find_map(|ins| match ins {
                            Instruction::FixedTargetClause(b) => Some(b.as_ref()),
                            _ => None,
                        })
                        .is_some_and(fixed_clause_binds_first_target_controller);
                    if first_binds_ctrl
                        && !(ctx.in_trigger && ctx.trigger_has_participant)
                        && !effect_has_another_target(eff)
                    {
                        rewrite_related_player_to_first_target_controller(&mut sub_body);
                    }
                    acc.push(Instruction::FixedTargetClause(Box::new(sub_body)));
                } else {
                    splice_untargeted_instructions(acc, sub_acc.instructions);
                }
                return Ok(());
            }
            Err(LoweringError::Unsupported("v2:target:compound-subject"))
                if ctx.inside_control_flow_depth == 0 =>
            {
                saved_ctx.restore(ctx);
                if let Some(split_effects) = try_split_multi_target_compound_effect(eff) {
                    for sub in &split_effects {
                        lower_step_with_target_dispatch(sub, acc, ctx)?;
                    }
                    return Ok(());
                }
                return Err(LoweringError::Unsupported("v2:target:compound-subject"));
            }
            Err(
                err @ LoweringError::Unsupported(
                    "v2:subject:unbound-anaphora"
                    | "v2:subject:unbound-same-target"
                    | "v2:player:unbound-that-player"
                    | "v2:player:unbound-its-controller"
                    | "v2:player:unbound-its-owner"
                    | "v2:player:unbound-spell-controller",
                ),
            ) => {
                saved_ctx.restore(ctx);
                if let Some(Instruction::FixedTargetClause(last_body)) = acc.instructions.last_mut()
                {
                    let mut clause_acc = BodyAcc::new();
                    clause_acc.target = last_body.target.clone();
                    clause_acc.target_set = true;
                    clause_acc.up_to_one = last_body.is_up_to_one_target();
                    if !clause_acc.up_to_one
                        && let Some((min, max)) = last_body.permanent_target_bounds()
                        && let (Ok(min_u16), Ok(max_u16)) = (u16::try_from(min), u16::try_from(max))
                    {
                        clause_acc.target_bounds = Some((min_u16, max_u16));
                    }
                    clause_acc.instructions = last_body.instructions.clone();
                    if lower_one_effect(eff, &mut clause_acc, ctx).is_ok()
                        && let Ok(updated) = clause_acc.into_body()
                        && !has_disallowed_fixed_clause_bounds(&updated)
                        && updated
                            .instructions
                            .iter()
                            .any(Instruction::uses_mode_target)
                    {
                        **last_body = updated;
                        return Ok(());
                    }
                    saved_ctx.restore(ctx);
                }
                return Err(err);
            }
            Err(err) => return Err(err),
        }
    }

    if !acc.target_set || ctx.inside_control_flow_depth > 0 {
        if ctx.inside_control_flow_depth == 0
            && let Some(split_effects) = try_split_multi_target_compound_effect(eff)
        {
            let saved_acc = acc.clone();
            let saved_ctx = CtxFlowSnapshot::capture(ctx);
            return match lower_one_effect(eff, acc, ctx) {
                Ok(()) => Ok(()),
                Err(LoweringError::Unsupported("v2:target:compound-subject")) => {
                    *acc = saved_acc;
                    saved_ctx.restore(ctx);
                    for sub in &split_effects {
                        lower_step_with_target_dispatch(sub, acc, ctx)?;
                    }
                    Ok(())
                }
                Err(err) => Err(err),
            };
        }
        return lower_one_effect(eff, acc, ctx);
    }

    // `TurnFlowOp::AdditionalCombat` requires `BodyTarget::None` at body validation time
    // (e.g. Seize the Day: "Untap target creature. After this main phase, there is an
    // additional combat phase followed by an additional main phase."). Promote the preceding
    // targeted clause into a `FixedTargetClause` so the outer body carries `BodyTarget::None`.
    if is_untargeted_additional_combat(eff) {
        let saved_acc = acc.clone();
        let prior_body = mem::take(acc).into_body()?;
        if !has_disallowed_fixed_clause_bounds(&prior_body)
            && prior_body
                .instructions
                .iter()
                .any(Instruction::uses_mode_target)
        {
            acc.push(Instruction::FixedTargetClause(Box::new(prior_body)));
            return lower_one_effect(eff, acc, ctx);
        }
        *acc = saved_acc;
    }

    let saved_acc = acc.clone();
    let saved_ctx = CtxFlowSnapshot::capture(ctx);
    match lower_one_effect(eff, acc, ctx) {
        Ok(()) => Ok(()),
        Err(LoweringError::Unsupported("v2:target:compound-subject")) => {
            *acc = saved_acc;
            saved_ctx.restore(ctx);
            if let Some(split_effects) = try_split_multi_target_compound_effect(eff) {
                for sub in &split_effects {
                    lower_step_with_target_dispatch(sub, acc, ctx)?;
                }
                return Ok(());
            }
            Err(LoweringError::Unsupported("v2:target:compound-subject"))
        }
        Err(LoweringError::Unsupported("v2:multiple-distinct-targets")) => {
            *acc = saved_acc;
            saved_ctx.restore(ctx);

            // Handle follow-up `It fights target ...` or `It deals damage equal to its power to target ...`.
            if try_promote_anaphoric_two_target_followup(eff, acc, ctx)? {
                return Ok(());
            }

            let mut sub_acc = BodyAcc::new();
            lower_one_effect(eff, &mut sub_acc, ctx)?;
            if !sub_acc.target_set || sub_acc.instructions.is_empty() {
                return Err(LoweringError::Unsupported("v2:multiple-distinct-targets"));
            }
            let saved_before_multi = acc.clone();
            if promote_acc_to_multi_target(acc, ctx)?.is_some()
                && try_append_sub_acc_as_multi_slot(acc, sub_acc.clone(), eff, ctx)?
            {
                return Ok(());
            }
            *acc = saved_before_multi;
            let prior_body = mem::take(acc).into_body()?;
            let mut next_body = sub_acc.into_body()?;
            if has_disallowed_fixed_clause_bounds(&prior_body)
                || has_disallowed_fixed_clause_bounds(&next_body)
                || !prior_body
                    .instructions
                    .iter()
                    .any(Instruction::uses_mode_target)
                || !next_body
                    .instructions
                    .iter()
                    .any(Instruction::uses_mode_target)
            {
                return Err(LoweringError::Unsupported("v2:multiple-distinct-targets"));
            }
            if fixed_clause_binds_first_target_controller(&prior_body)
                && !(ctx.in_trigger && ctx.trigger_has_participant)
                && !effect_has_another_target(eff)
            {
                rewrite_related_player_to_first_target_controller(&mut next_body);
            }
            acc.push(Instruction::FixedTargetClause(Box::new(prior_body)));
            acc.push(Instruction::FixedTargetClause(Box::new(next_body)));
            Ok(())
        }
        Err(err) => Err(err),
    }
}

fn try_promote_anaphoric_two_target_followup(
    eff: &v2::Effect,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    if !acc.target_set
        || acc.target_bounds.is_some()
        || acc.x_target_count
        || acc.up_to_x_target_count
    {
        return Ok(false);
    }
    match eff {
        v2::Effect::MutateObject {
            subject,
            mutation: v2::ObjectMutation::Fight(other),
            duration,
        } if matches!(duration, v2::Duration::Instant | v2::Duration::Permanent)
            && is_prior_target_anaphora(subject)
            && matches!(other.as_ref(), v2::SubjectRef::TargetObject { .. }) =>
        {
            if !matches!(
                acc.target,
                BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                }
            ) {
                return Ok(false);
            }
            let (bt2, tc2) = atoms::lower_subject_to_target(other, ctx)?;
            if !matches!(
                bt2,
                BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                }
            ) || !matches!(tc2, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1))
            {
                return Ok(false);
            }
            prepend_remember_permanent_target(acc);
            let prior_body = mem::take(acc).into_body()?;
            let mut second_acc = BodyAcc::new();
            second_acc.register_target(bt2, tc2)?;
            second_acc.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::remember_permanent_target(),
            )));
            let mut second_body = second_acc.into_body()?;
            if fixed_clause_binds_first_target_controller(&prior_body)
                && !(ctx.in_trigger && ctx.trigger_has_participant)
            {
                rewrite_related_player_to_first_target_controller(&mut second_body);
            }
            acc.push(Instruction::FixedTargetClause(Box::new(prior_body)));
            acc.push(Instruction::FixedTargetClause(Box::new(second_body)));
            acc.push(Instruction::DealDamage(Box::new(DealDamageSpec::fight(
                ObjectQuery::LinkedTarget { index: 0 },
                ObjectQuery::LinkedTarget { index: 1 },
            ))));
            Ok(true)
        }
        v2::Effect::MutateObject {
            subject: first_subj @ v2::SubjectRef::TargetObject { .. },
            mutation: v2::ObjectMutation::Fight(other),
            duration,
        } if matches!(duration, v2::Duration::Instant | v2::Duration::Permanent)
            && is_prior_target_anaphora(other) =>
        {
            if !matches!(
                acc.target,
                BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                }
            ) {
                return Ok(false);
            }
            let (bt2, tc2) = atoms::lower_subject_to_target(first_subj, ctx)?;
            if !matches!(
                bt2,
                BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                }
            ) || !matches!(tc2, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1))
            {
                return Ok(false);
            }
            prepend_remember_permanent_target(acc);
            let prior_body = mem::take(acc).into_body()?;
            let mut second_acc = BodyAcc::new();
            second_acc.register_target(bt2, tc2)?;
            second_acc.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::remember_permanent_target(),
            )));
            let mut second_body = second_acc.into_body()?;
            if fixed_clause_binds_first_target_controller(&prior_body)
                && !(ctx.in_trigger && ctx.trigger_has_participant)
            {
                rewrite_related_player_to_first_target_controller(&mut second_body);
            }
            acc.push(Instruction::FixedTargetClause(Box::new(prior_body)));
            acc.push(Instruction::FixedTargetClause(Box::new(second_body)));
            acc.push(Instruction::DealDamage(Box::new(DealDamageSpec::fight(
                ObjectQuery::LinkedTarget { index: 0 },
                ObjectQuery::LinkedTarget { index: 1 },
            ))));
            Ok(true)
        }
        v2::Effect::DealDamage {
            source,
            target,
            amount,
            divided_by: None,
        } if is_prior_target_anaphora(source)
            && is_power_of_source_expr(amount, source)
            && acc.target.guarantees_creature() =>
        {
            let (bt2, tc2) = atoms::lower_subject_to_target(target, ctx)?;
            let valid_recip = matches!(
                bt2,
                BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                } | BodyTarget::Player { .. }
                    | BodyTarget::AnyTarget(_)
            );
            if !valid_recip || !matches!(tc2, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1))
            {
                return Ok(false);
            }
            prepend_remember_permanent_target(acc);
            let prior_body = mem::take(acc).into_body()?;
            let mut second_acc = BodyAcc::new();
            second_acc.register_target(bt2, tc2)?;
            second_acc.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::remember_permanent_target(),
            )));
            let mut second_body = second_acc.into_body()?;
            if fixed_clause_binds_first_target_controller(&prior_body)
                && !(ctx.in_trigger && ctx.trigger_has_participant)
                && !subject_has_another_target(target)
            {
                rewrite_related_player_to_first_target_controller(&mut second_body);
            }
            acc.push(Instruction::FixedTargetClause(Box::new(prior_body)));
            acc.push(Instruction::FixedTargetClause(Box::new(second_body)));
            acc.push(Instruction::DealDamage(Box::new(
                DealDamageSpec::creature_power_to_other(false),
            )));
            Ok(true)
        }
        v2::Effect::DealDamage {
            source,
            target: target @ v2::SubjectRef::TargetObject { .. },
            amount,
            divided_by: None,
        } if is_prior_target_anaphora(source)
            && matches!(
                acc.target,
                BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                }
            ) =>
        {
            let Ok((bt2, tc2)) = atoms::lower_subject_to_target(target, ctx) else {
                return Ok(false);
            };
            if !matches!(
                bt2,
                BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                }
            ) || !matches!(tc2, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1))
            {
                return Ok(false);
            }
            if value::scan_value_expr_player_target(amount).is_some() {
                return Ok(false);
            }
            let Ok(amt) = value::lower_value_expr(amount, ctx) else {
                return Ok(false);
            };
            if amt.uses_target() {
                return Ok(false);
            }
            prepend_remember_permanent_target(acc);
            let prior_body = mem::take(acc).into_body()?;
            let mut second_acc = BodyAcc::new();
            second_acc.register_target(bt2, tc2)?;
            second_acc.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::remember_permanent_target(),
            )));
            let mut second_body = second_acc.into_body()?;
            if fixed_clause_binds_first_target_controller(&prior_body)
                && !(ctx.in_trigger && ctx.trigger_has_participant)
                && !subject_has_another_target(target)
            {
                rewrite_related_player_to_first_target_controller(&mut second_body);
            }
            acc.push(Instruction::FixedTargetClause(Box::new(prior_body)));
            acc.push(Instruction::FixedTargetClause(Box::new(second_body)));
            acc.push(Instruction::DealDamage(Box::new(DealDamageSpec::new(
                DamageSourceQuery::Objects(ObjectQuery::LinkedTarget { index: 0 }),
                DamageTargetQuery::Objects(ObjectQuery::LinkedTarget { index: 1 }),
                DamageAmountSpec::Expr(amt),
            ))));
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn prepend_remember_permanent_target(acc: &mut BodyAcc) {
    for ins in &mut acc.instructions {
        ins.shift_jumps(1, 0);
    }
    acc.instructions.insert(
        0,
        Instruction::MutateObject(Box::new(MutateObjectSpec::remember_permanent_target())),
    );
}

fn is_prior_target_anaphora(subj: &v2::SubjectRef) -> bool {
    matches!(
        subj,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
                | v2::AnaphoraRef::ThatCreature
                | v2::AnaphoraRef::ThatPermanent
                | v2::AnaphoraRef::SameTarget
        )
    )
}

fn is_power_of_source_expr(amount: &v2::ValueExpr, source: &v2::SubjectRef) -> bool {
    matches!(
        amount,
        v2::ValueExpr::ObjectStat {
            subject,
            stat: ast::StatKind::Power,
        } if is_prior_target_anaphora(subject) || subject.as_ref() == source
    )
}

fn is_untargeted_additional_combat(eff: &v2::Effect) -> bool {
    match eff {
        v2::Effect::MutatePlayer {
            mutation: v2::PlayerMutation::AdditionalCombat { .. },
            ..
        } => true,
        v2::Effect::Optional { body, .. } | v2::Effect::ScopedDuration { body, .. } => {
            !body.is_empty() && body.iter().all(is_untargeted_additional_combat)
        }
        _ => false,
    }
}

fn try_fuse_clear_counters_then_deal_damage(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    if ctx.bound_x_slot.is_some() {
        return Ok(None);
    }
    let v2::Effect::MutateObject {
        subject,
        mutation:
            v2::ObjectMutation::RemoveCounters {
                kind,
                count: None,
                all: true,
            },
        duration,
    } = &effects[i]
    else {
        return Ok(None);
    };
    if !matches!(duration, v2::Duration::Instant | v2::Duration::Permanent)
        || matches!(kind, v2::CounterKind::Any)
    {
        return Ok(None);
    }
    let Some(v2::Effect::DealDamage {
        source,
        target,
        amount:
            v2::ValueExpr::PriorActionCount(
                v2::PriorActionKind::DealtDamageThisWay
                | v2::PriorActionKind::CountersRemovedThisWay
                | v2::PriorActionKind::ThatMany,
            ),
        divided_by,
    }) = effects.get(i + 1)
    else {
        return Ok(None);
    };

    let Ok(engine_kind) = atoms::lower_counter_kind(kind) else {
        return Ok(None);
    };

    if engine_kind.is_player_counter()
        && matches!(
            subject,
            v2::SubjectRef::Player(_) | v2::SubjectRef::TargetPlayer { .. }
        )
    {
        let rp = match subject {
            v2::SubjectRef::Player(p) => atoms::lower_resolving_player(*p, acc, ctx)?,
            v2::SubjectRef::TargetPlayer {
                opponent_only,
                count: t_count @ v2::TargetCount::Exact(1),
            } => {
                acc.register_target(
                    BodyTarget::Player {
                        opponents_only: *opponent_only,
                    },
                    *t_count,
                )?;
                ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                ResolvingPlayer::TargetPlayer
            }
            _ => return Ok(None),
        };
        let count_expr = EngineValueExpr::CounterCount {
            subject: CounterSubjectRef::PlayerCounter(rp, engine_kind),
            kind: Some(engine_kind),
        };
        acc.push(Instruction::MutatePlayer(Box::new(
            MutatePlayerSpec::bind_resolution_x(count_expr),
        )));
        acc.push(Instruction::MutatePlayer(Box::new(
            MutatePlayerSpec::pay_counter(
                PlayerSelector::Resolving(rp),
                engine_kind,
                EngineValueExpr::chosen_x(),
            ),
        )));
        let rewritten_dmg = v2::Effect::DealDamage {
            source: source.clone(),
            target: target.clone(),
            amount: v2::ValueExpr::Var(v2::VarName::X),
            divided_by: *divided_by,
        };
        lower_step_with_target_dispatch(&rewritten_dmg, acc, ctx)?;
        return Ok(Some(i + 2));
    }

    if !engine_kind.is_player_counter() {
        let counter_subj = match subject {
            v2::SubjectRef::SelfObject => Some(CounterSubjectRef::AbilitySource),
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::EquippedCreature
                | v2::AnaphoraRef::EnchantedCreature
                | v2::AnaphoraRef::EnchantedPermanent,
            ) => Some(CounterSubjectRef::AttachedHost),
            v2::SubjectRef::TargetObject {
                count: v2::TargetCount::Exact(1),
                ..
            } => {
                let (bt, tc) = atoms::lower_subject_to_target(subject, ctx)?;
                acc.register_target(bt, tc)?;
                ctx.has_object_target = true;
                Some(CounterSubjectRef::TargetObject)
            }
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                | v2::AnaphoraRef::ThatCreature
                | v2::AnaphoraRef::ThatPermanent
                | v2::AnaphoraRef::ThatObject
                | v2::AnaphoraRef::SameTarget,
            ) => {
                if acc.target_set && atoms::target_is_object_like(&acc.target) {
                    Some(CounterSubjectRef::TargetObject)
                } else if ctx.in_trigger {
                    Some(CounterSubjectRef::TriggerSubject)
                } else if ctx.self_antecedent {
                    Some(CounterSubjectRef::AbilitySource)
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(cs) = counter_subj {
            let count_expr = EngineValueExpr::CounterCount {
                subject: cs,
                kind: Some(engine_kind),
            };
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::bind_resolution_x(count_expr),
            )));
            lower_step_with_target_dispatch(&effects[i], acc, ctx)?;
            let rewritten_dmg = v2::Effect::DealDamage {
                source: source.clone(),
                target: target.clone(),
                amount: v2::ValueExpr::Var(v2::VarName::X),
                divided_by: *divided_by,
            };
            lower_step_with_target_dispatch(&rewritten_dmg, acc, ctx)?;
            return Ok(Some(i + 2));
        }
    }

    Ok(None)
}

type ReplaceBranchParts<'a> = (
    &'a v2::ConditionExpr,
    Option<(v2::VarName, &'a v2::ValueExpr)>,
    &'a [v2::Effect],
    &'a [v2::Effect],
);

fn extract_replace_previous_branch(eff: &v2::Effect) -> Option<ReplaceBranchParts<'_>> {
    match eff {
        v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } if else_body.is_empty() => {
            let v2::Effect::ReplacePrevious(alt_effects) = then_body.first()? else {
                return None;
            };
            Some((condition, None, alt_effects.as_slice(), &then_body[1..]))
        }
        v2::Effect::BindVariable { var, expr, body } => {
            let [
                v2::Effect::BranchCondition {
                    condition,
                    then_body,
                    else_body,
                },
            ] = body.as_slice()
            else {
                return None;
            };
            if !else_body.is_empty() {
                return None;
            }
            let v2::Effect::ReplacePrevious(alt_effects) = then_body.first()? else {
                return None;
            };
            Some((
                condition,
                Some((*var, expr)),
                alt_effects.as_slice(),
                &then_body[1..],
            ))
        }
        _ => None,
    }
}

type OwnedReplaceBranch<'a> = (
    &'a v2::ConditionExpr,
    Option<(v2::VarName, &'a v2::ValueExpr)>,
    Vec<v2::Effect>,
);

fn extract_replace_previous_owned(eff: &v2::Effect) -> Option<OwnedReplaceBranch<'_>> {
    if let Some((cond, bind_wrap, alt_effects, then_tail)) = extract_replace_previous_branch(eff) {
        let mut merged = alt_effects.to_vec();
        merged.extend_from_slice(then_tail);
        return Some((cond, bind_wrap, merged));
    }
    if let v2::Effect::BranchCondition {
        condition,
        then_body,
        else_body,
    } = eff
        && else_body.is_empty()
        && let Some(v2::Effect::Optional {
            actor,
            body: opt_body,
        }) = then_body.first()
        && let Some(v2::Effect::ReplacePrevious(alt_effects)) = opt_body.first()
    {
        let mut inner = alt_effects.clone();
        inner.extend_from_slice(&opt_body[1..]);
        let mut merged = vec![v2::Effect::Optional {
            actor: *actor,
            body: inner,
        }];
        merged.extend_from_slice(&then_body[1..]);
        return Some((condition, None, merged));
    }
    None
}

fn is_anaphoric_damage_target(subj: &v2::SubjectRef) -> bool {
    match subj {
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::Them
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThosePermanents
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThoseCreatures
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::SameTarget,
        ) => true,
        v2::SubjectRef::Compound(parts) => is_anaphoric_permanent_or_player(parts),
        _ => false,
    }
}

fn body_has_any_search(body: &[v2::Effect]) -> bool {
    body.iter().any(|e| match e {
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::SearchLibrary { .. },
            ..
        } => true,
        v2::Effect::Optional { body, .. } | v2::Effect::BindVariable { body, .. } => {
            body_has_any_search(body)
        }
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => body_has_any_search(then_body) || body_has_any_search(else_body),
        _ => false,
    })
}

fn is_hand_reveal_prefix(eff: &v2::Effect) -> bool {
    matches!(
        eff,
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Reveal,
            subject: v2::SubjectRef::Group(f) | v2::SubjectRef::Counted { filter: f, .. },
            to: None,
            except: None,
            ..
        } if f.zones.len() == 1 && f.zones[0].zone == v2::ZoneKind::Hand
    )
}

fn is_search_destination_move_or_exile(eff: &v2::Effect) -> bool {
    matches!(
        eff,
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Move,
            subject,
            to: Some(_),
            except: None,
            count: None,
            ..
        } | v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Exile { counters: None, .. },
            subject,
            except: None,
            count: None,
            ..
        } if is_search_anaphora(subject)
    )
}

fn scan_search_prefix_end(effects: &[v2::Effect], search_idx: usize) -> usize {
    let mut k = search_idx + 1;
    let mut seen_shuffle = false;
    while k < effects.len() && k <= search_idx + 5 {
        let eff = &effects[k];
        if !seen_shuffle && (is_pure_search_shuffle(eff) || is_conditional_search_shuffle(eff)) {
            seen_shuffle = true;
            k += 1;
            continue;
        }
        let is_followup = matches!(
            eff,
            v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::Reveal
                    | v2::ZoneOpKind::Move
                    | v2::ZoneOpKind::Exile { counters: None, .. },
                subject,
                ..
            } if is_search_anaphora(subject)
        );
        if is_followup {
            k += 1;
            if seen_shuffle {
                break;
            }
        } else {
            break;
        }
    }
    k
}

fn try_fuse_search_replace_slice(effects: &[v2::Effect], i: usize) -> Option<(v2::Effect, usize)> {
    let first_eff = effects.get(i)?;
    let search_idx = if matches!(
        first_eff,
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::SearchLibrary { .. },
            ..
        }
    ) {
        i
    } else if is_hand_reveal_prefix(first_eff)
        && effects.get(i + 1).is_some_and(|e| {
            matches!(
                e,
                v2::Effect::ZoneOp {
                    op: v2::ZoneOpKind::SearchLibrary { .. },
                    ..
                }
            )
        })
    {
        i + 1
    } else {
        return None;
    };

    let k = scan_search_prefix_end(effects, search_idx);
    if k <= search_idx + 1 && search_idx == i {
        return None;
    }
    let (condition, bind_wrap, alt_effects, then_tail) =
        extract_replace_previous_branch(effects.get(k)?)?;

    if body_has_any_search(alt_effects) {
        let mut merged_then = alt_effects.to_vec();
        // If `ReplacePrevious` replaced only the search header (e.g. Reclaim the Wastes:
        // "search your library for two basic land cards instead of one") without repeating the
        // reveal/move/shuffle tail, inherit the original search's trailing steps.
        if merged_then.len() == 1
            && then_tail.is_empty()
            && matches!(
                &merged_then[0],
                v2::Effect::ZoneOp {
                    op: v2::ZoneOpKind::SearchLibrary { shuffle: false, .. },
                    to: None,
                    ..
                }
            )
            && k > search_idx + 1
        {
            merged_then.extend_from_slice(&effects[(search_idx + 1)..k]);
        }
        merged_then.extend_from_slice(then_tail);
        let final_then = match bind_wrap {
            Some((var, expr)) => vec![v2::Effect::BindVariable {
                var,
                expr: expr.clone(),
                body: merged_then,
            }],
            None => merged_then,
        };
        return Some((
            v2::Effect::BranchCondition {
                condition: condition.clone(),
                then_body: final_then,
                else_body: effects[i..k].to_vec(),
            },
            k + 1,
        ));
    }

    // Handle destination-only replacement after a search sequence (e.g. Embermouth Sentinel:
    // "search ... reveal it, then shuffle and put that card on top. If you control a Dragon,
    // put that card onto the battlefield tapped instead.").
    if search_idx == i
        && alt_effects.len() == 1
        && is_search_destination_move_or_exile(&alt_effects[0])
    {
        let mut then_search = Vec::with_capacity(k - i + 1 + then_tail.len());
        then_search.push(effects[search_idx].clone());
        let mut shuffle_eff: Option<v2::Effect> = None;
        for step in &effects[(search_idx + 1)..k] {
            if matches!(
                step,
                v2::Effect::ZoneOp {
                    op: v2::ZoneOpKind::Reveal,
                    ..
                }
            ) {
                then_search.push(step.clone());
            } else if is_pure_search_shuffle(step) || is_conditional_search_shuffle(step) {
                shuffle_eff = Some(step.clone());
            }
        }
        then_search.push(alt_effects[0].clone());
        if let Some(shuf) = shuffle_eff {
            then_search.push(shuf);
        }
        then_search.extend_from_slice(then_tail);
        let final_then = match bind_wrap {
            Some((var, expr)) => vec![v2::Effect::BindVariable {
                var,
                expr: expr.clone(),
                body: then_search,
            }],
            None => then_search,
        };
        return Some((
            v2::Effect::BranchCondition {
                condition: condition.clone(),
                then_body: final_then,
                else_body: effects[i..k].to_vec(),
            },
            k + 1,
        ));
    }

    None
}

fn is_anaphoric_or_that_player_damage_target(subj: &v2::SubjectRef) -> bool {
    if is_anaphoric_damage_target(subj) {
        return true;
    }
    match subj {
        v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer) => true,
        v2::SubjectRef::Compound(parts) if parts.len() == 2 => {
            let is_player =
                |s: &v2::SubjectRef| matches!(s, v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer));
            let is_pw = |s: &v2::SubjectRef| {
                matches!(
                    s,
                    v2::SubjectRef::Group(f)
                        if f.any_types == ast::CardTypeMask::PLANESWALKER
                            && f.all_types.is_empty()
                )
            };
            (is_player(&parts[0]) && is_pw(&parts[1])) || (is_pw(&parts[0]) && is_player(&parts[1]))
        }
        _ => false,
    }
}

fn try_fuse_two_target_damage_replace_previous(
    effects: &[v2::Effect],
    i: usize,
) -> Option<(Vec<v2::Effect>, usize)> {
    let v2::Effect::DealDamage {
        source: s1 @ v2::SubjectRef::SelfObject,
        target: t1,
        divided_by: None,
        ..
    } = effects.get(i)?
    else {
        return None;
    };
    let v2::Effect::DealDamage {
        source: s2,
        target: t2,
        divided_by: None,
        ..
    } = effects.get(i + 1)?
    else {
        return None;
    };
    if !matches!(
        s2,
        v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
    ) {
        return None;
    }
    let next = effects.get(i + 2)?;
    let (condition, alt_pair): (&v2::ConditionExpr, [v2::Effect; 2]) =
        if let Some((cond, None, merged)) = extract_replace_previous_owned(next)
            && merged.len() == 2
        {
            let mut it = merged.into_iter();
            (cond, [it.next()?, it.next()?])
        } else if let v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } = next
            && else_body.is_empty()
            && let [
                first @ v2::Effect::DealDamage { .. },
                v2::Effect::ReplacePrevious(alt),
            ] = then_body.as_slice()
            && let [second @ v2::Effect::DealDamage { .. }] = alt.as_slice()
        {
            (condition, [first.clone(), second.clone()])
        } else {
            return None;
        };
    if cond_mentions_anaphora(condition) {
        return None;
    }
    let [
        v2::Effect::DealDamage {
            source: alt_s1,
            target: alt_t1,
            amount: alt_a1,
            divided_by: None,
        },
        v2::Effect::DealDamage {
            source: alt_s2,
            target: alt_t2,
            amount: alt_a2,
            divided_by: None,
        },
    ] = alt_pair
    else {
        return None;
    };
    if !matches!(
        alt_s1,
        v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
    ) || !matches!(
        alt_s2,
        v2::SubjectRef::SelfObject | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
    ) {
        return None;
    }
    if !is_anaphoric_or_that_player_damage_target(&alt_t1)
        || !is_anaphoric_or_that_player_damage_target(&alt_t2)
    {
        return None;
    }
    Some((
        vec![
            v2::Effect::BranchCondition {
                condition: condition.clone(),
                then_body: vec![v2::Effect::DealDamage {
                    source: s1.clone(),
                    target: t1.clone(),
                    amount: alt_a1,
                    divided_by: None,
                }],
                else_body: vec![effects[i].clone()],
            },
            v2::Effect::BranchCondition {
                condition: condition.clone(),
                then_body: vec![v2::Effect::DealDamage {
                    source: s2.clone(),
                    target: t2.clone(),
                    amount: alt_a2,
                    divided_by: None,
                }],
                else_body: vec![effects[i + 1].clone()],
            },
        ],
        i + 3,
    ))
}

fn try_fuse_replace_previous(effects: &[v2::Effect], i: usize) -> Option<(v2::Effect, usize)> {
    // Handle `Optional { actor, body }` whose entire body is a search-and-replace sequence
    // (e.g. Embermouth Sentinel). Hoist `BranchCondition` outside `Optional` so `OptionalSequence`
    // does not contain nested control flow.
    if let v2::Effect::Optional { actor, body } = &effects[i]
        && let Some((
            v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            },
            end_idx,
        )) = try_fuse_search_replace_slice(body, 0)
        && end_idx == body.len()
        && !cond_mentions_anaphora(&condition)
    {
        return Some((
            v2::Effect::BranchCondition {
                condition,
                then_body: vec![v2::Effect::Optional {
                    actor: *actor,
                    body: then_body,
                }],
                else_body: vec![v2::Effect::Optional {
                    actor: *actor,
                    body: else_body,
                }],
            },
            i + 1,
        ));
    }

    // Handle `[Optional { actor, body }, BranchCondition([ReplacePrevious(...)])]` where the
    // replacement branch sits as a sibling after the optional search sequence (e.g. Embermouth
    // Sentinel).
    if let v2::Effect::Optional { actor, body } = &effects[i]
        && let Some(next_eff) = effects.get(i + 1)
        && extract_replace_previous_branch(next_eff).is_some()
    {
        let mut combined = body.clone();
        combined.push(next_eff.clone());
        if let Some((
            v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            },
            end_idx,
        )) = try_fuse_search_replace_slice(&combined, 0)
            && end_idx == combined.len()
            && !cond_mentions_anaphora(&condition)
        {
            return Some((
                v2::Effect::BranchCondition {
                    condition,
                    then_body: vec![v2::Effect::Optional {
                        actor: *actor,
                        body: then_body,
                    }],
                    else_body: vec![v2::Effect::Optional {
                        actor: *actor,
                        body: else_body,
                    }],
                },
                i + 2,
            ));
        }
    }

    // Handle multi-step search-library prefixes (including Reveal, Move/Exile, Shuffle, and
    // post-shuffle Move-to-top) followed by a `ReplacePrevious` branch.
    if let Some((rewritten, next_i)) = try_fuse_search_replace_slice(effects, i) {
        return Some((rewritten, next_i));
    }

    // Handle `[Destroy, CantBeRegenerated]` or `[GrantFlashback, FlashbackCostEqualsManaCost]`
    // followed by a `ReplacePrevious` branch (e.g. Kirtar's Wrath, Archmage's Newt).
    if let Some((fused_destroy, after_destroy)) = try_fuse_destroy_no_regen(effects, i)
        && let Some((condition, bind_wrap, alt_effects, then_tail)) = effects
            .get(after_destroy)
            .and_then(extract_replace_previous_branch)
    {
        let mut merged_then = alt_effects.to_vec();
        merged_then.extend_from_slice(then_tail);
        let final_then = match bind_wrap {
            Some((var, expr)) => vec![v2::Effect::BindVariable {
                var,
                expr: expr.clone(),
                body: merged_then,
            }],
            None => merged_then,
        };
        return Some((
            v2::Effect::BranchCondition {
                condition: condition.clone(),
                then_body: final_then,
                else_body: fused_destroy,
            },
            after_destroy + 1,
        ));
    }

    if is_flashback_grant_plus_cost_clause(effects, i)
        && let Some((condition, bind_wrap, alt_effects, then_tail)) =
            effects.get(i + 2).and_then(extract_replace_previous_branch)
    {
        let mut merged_then = alt_effects.to_vec();
        merged_then.extend_from_slice(then_tail);
        let final_then = match bind_wrap {
            Some((var, expr)) => vec![v2::Effect::BindVariable {
                var,
                expr: expr.clone(),
                body: merged_then,
            }],
            None => merged_then,
        };
        return Some((
            v2::Effect::BranchCondition {
                condition: condition.clone(),
                then_body: final_then,
                else_body: effects[i..(i + 2)].to_vec(),
            },
            i + 3,
        ));
    }

    let mut j = i + 1;
    let mut current = effects[i].clone();
    let mut fused = false;
    while let Some((condition, bind_wrap, mut merged_then)) =
        effects.get(j).and_then(extract_replace_previous_owned)
    {
        // When replacing a targeted `DealDamage` with an anaphoric damage clause (e.g. Shower of
        // Coals, Sorcerer's Wand, Scepter of Empires, Chocobo Kick), carry the base target (and
        // base source if the replacement refers to it anaphorically) into `then_body` so both
        // arms share the target cleanly instead of encountering `SameTarget` before the target.
        if let v2::Effect::DealDamage {
            source: base_source,
            target: base_target,
            divided_by: None,
            ..
        } = &current
            && matches!(
                base_target,
                v2::SubjectRef::AnyTargetCounted { .. }
                    | v2::SubjectRef::AnyTarget
                    | v2::SubjectRef::TargetObject { .. }
                    | v2::SubjectRef::TargetPlayer { .. }
                    | v2::SubjectRef::Compound(_)
            )
            && merged_then.len() == 1
            && let v2::Effect::DealDamage {
                source: alt_source,
                target: alt_target,
                divided_by: None,
                ..
            } = &mut merged_then[0]
        {
            if is_anaphoric_damage_target(alt_target) {
                *alt_target = base_target.clone();
            }
            if matches!(alt_source, v2::SubjectRef::Anaphora(_))
                && matches!(
                    base_source,
                    v2::SubjectRef::SelfObject | v2::SubjectRef::TargetObject { .. }
                )
            {
                *alt_source = base_source.clone();
            }
        }
        // Carry target opponent into `ControlPlayerNextTurn` replacement branches
        // (e.g. Secret of Bloodbending: "You control target opponent during their next combat phase.
        // If this spell's additional cost was paid, you control that player during their next turn instead.")
        if let v2::Effect::MutatePlayer {
            mutation:
                v2::PlayerMutation::ControlPlayerDuring {
                    target: base_target,
                    ..
                },
            ..
        } = &current
            && merged_then.len() == 1
            && let v2::Effect::ControlPlayerNextTurn {
                target: alt_target,
                turn_owner: alt_owner,
                ..
            } = &mut merged_then[0]
        {
            if *alt_target == v2::PlayerRef::ThatPlayer {
                *alt_target = *base_target;
            }
            if *alt_owner == v2::PlayerRef::ThatPlayer {
                *alt_owner = *base_target;
            }
        }
        // Carry the base target into `PreventDamage` replacement branches (e.g. Orim's Touch:
        // "Prevent the next 2 damage ... to any target. If kicked, prevent the next 4 ... to that permanent or player instead.")
        if let v2::Effect::PreventDamage {
            target: Some(base_target),
            ..
        } = &current
            && atoms::subject_is_targeting(base_target)
            && merged_then.len() == 1
            && let v2::Effect::PreventDamage {
                target: Some(alt_target),
                ..
            } = &mut merged_then[0]
            && (is_anaphoric_damage_target(alt_target)
                || matches!(alt_target, v2::SubjectRef::Compound(parts) if is_anaphoric_permanent_or_player(parts)))
        {
            *alt_target = base_target.clone();
        }
        // When replacing `CreateToken { spec: base_spec, .. }` with an anaphoric token copy
        // (e.g. Adipose Offspring: "create a 2/2 white Alien creature token. If this creature's
        // emerge cost was paid, instead create X of those tokens"), carry `base_spec` forward.
        if let v2::Effect::CreateToken {
            spec: base_spec, ..
        } = &current
        {
            for alt_eff in &mut merged_then {
                if let v2::Effect::CreateToken { spec: alt_spec, .. } = alt_eff
                    && let v2::TokenSpec::CopyOf { source, .. } = alt_spec
                    && matches!(source.as_ref(), v2::SubjectRef::Anaphora(_))
                {
                    *alt_spec = base_spec.clone();
                }
            }
        }
        if let v2::Effect::MutateObject {
            subject: base_subject,
            ..
        } = &current
            && matches!(
                base_subject,
                v2::SubjectRef::SelfObject
                    | v2::SubjectRef::Group(_)
                    | v2::SubjectRef::All(_)
                    | v2::SubjectRef::Each(_)
            )
        {
            for alt_eff in &mut merged_then {
                if let v2::Effect::MutateObject {
                    subject: alt_subject,
                    ..
                } = alt_eff
                    && matches!(
                        alt_subject,
                        v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It
                                | v2::AnaphoraRef::ThoseCreatures
                                | v2::AnaphoraRef::ThosePermanents
                                | v2::AnaphoraRef::ThatCreature
                                | v2::AnaphoraRef::ThatPermanent
                                | v2::AnaphoraRef::ThatObject
                                | v2::AnaphoraRef::Them
                        )
                    )
                {
                    *alt_subject = base_subject.clone();
                }
            }
        }
        let final_then = match bind_wrap {
            Some((var, expr)) => vec![v2::Effect::BindVariable {
                var,
                expr: expr.clone(),
                body: merged_then,
            }],
            None => merged_then,
        };
        current = v2::Effect::BranchCondition {
            condition: condition.clone(),
            then_body: final_then,
            else_body: vec![current],
        };
        fused = true;
        j += 1;
    }
    fused.then_some((current, j))
}

fn extract_counter_exile_followup_dest(
    eff: &v2::Effect,
) -> Option<(v2::ZoneDest, Vec<v2::Effect>)> {
    let v2::Effect::IfPrevious {
        succeeded: true,
        body,
    } = eff
    else {
        return None;
    };
    let (first, rest) = body.split_first()?;
    let inner_eff = match first {
        v2::Effect::ReplacePrevious(inner) => match inner.as_slice() {
            [only] => only,
            _ => return None,
        },
        only => only,
    };
    let mut extra_rest: Vec<v2::Effect> = Vec::new();
    let dest = match inner_eff {
        v2::Effect::ZoneOp {
            op:
                v2::ZoneOpKind::Exile {
                    face_down: false,
                    counters,
                },
            subject:
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::ThatSpell | v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCard,
                ),
            to,
            ..
        } if to.as_ref().is_none_or(|d| d.zone == v2::ZoneKind::Exile) => {
            if let Some((kind, count)) = counters {
                extra_rest.push(v2::Effect::MutateObject {
                    subject: v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                    mutation: v2::ObjectMutation::PutCounters {
                        kind: kind.clone(),
                        count: count.clone(),
                    },
                    duration: v2::Duration::Instant,
                });
            }
            to.clone().unwrap_or(v2::ZoneDest {
                zone: v2::ZoneKind::Exile,
                owner: v2::ZoneOwner::Default,
                library_position: None,
                library_order: None,
                under_control: None,
            })
        }
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Move,
            subject:
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::ThatSpell | v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCard,
                ),
            to: Some(dest),
            ..
        } => dest.clone(),
        _ => return None,
    };
    extra_rest.extend_from_slice(rest);
    Some((dest, extra_rest))
}

fn try_fuse_counter_spell_destination(
    effects: &[v2::Effect],
    i: usize,
) -> Option<(Vec<v2::Effect>, usize)> {
    let (dest, rest) = extract_counter_exile_followup_dest(effects.get(i + 1)?)?;
    let fused_head = match &effects[i] {
        v2::Effect::ZoneOp {
            actor,
            op: v2::ZoneOpKind::CounterSpell { unless_pay },
            subject,
            from,
            to: None,
            modifiers,
            except,
            count,
        } => v2::Effect::ZoneOp {
            actor: *actor,
            op: v2::ZoneOpKind::CounterSpell {
                unless_pay: unless_pay.clone(),
            },
            subject: subject.clone(),
            from: from.clone(),
            to: Some(dest),
            modifiers: modifiers.clone(),
            except: except.clone(),
            count: count.clone(),
        },
        v2::Effect::Unless {
            body,
            payer,
            cost,
            condition: None,
        } if body.len() == 1 => {
            let v2::Effect::ZoneOp {
                actor,
                op: v2::ZoneOpKind::CounterSpell { unless_pay },
                subject,
                from,
                to: None,
                modifiers,
                except,
                count,
            } = &body[0]
            else {
                return None;
            };
            v2::Effect::Unless {
                body: vec![v2::Effect::ZoneOp {
                    actor: *actor,
                    op: v2::ZoneOpKind::CounterSpell {
                        unless_pay: unless_pay.clone(),
                    },
                    subject: subject.clone(),
                    from: from.clone(),
                    to: Some(dest),
                    modifiers: modifiers.clone(),
                    except: except.clone(),
                    count: count.clone(),
                }],
                payer: *payer,
                cost: cost.clone(),
                condition: None,
            }
        }
        _ => return None,
    };
    let mut out = Vec::with_capacity(if rest.is_empty() { 1 } else { 2 });
    out.push(fused_head);
    if !rest.is_empty() {
        out.push(v2::Effect::IfPrevious {
            succeeded: true,
            body: rest,
        });
    }
    Some((out, i + 2))
}

fn is_cant_be_regenerated_for_prior_destroy(eff: &v2::Effect, allow_destroyed_group: bool) -> bool {
    let v2::Effect::MutateObject {
        subject: mut_subj,
        mutation: v2::ObjectMutation::CantBeRegenerated,
        duration,
    } = eff
    else {
        return false;
    };
    if !matches!(
        duration,
        v2::Duration::Instant | v2::Duration::UntilEndOfTurn
    ) {
        return false;
    }
    let matches_anaphora = matches!(
        mut_subj,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
                | v2::AnaphoraRef::Them
                | v2::AnaphoraRef::ThatCreature
                | v2::AnaphoraRef::ThatPermanent
                | v2::AnaphoraRef::ThoseCreatures
                | v2::AnaphoraRef::ThosePermanents
                | v2::AnaphoraRef::SameTarget
        ) | v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
    );
    if matches_anaphora {
        return true;
    }
    allow_destroyed_group
        && matches!(
            mut_subj,
            v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f)
                if f.predicates.iter().any(|p| {
                    matches!(
                        p,
                        v2::FilterPredicate::AffectedByPriorAction(
                            v2::PriorActionKind::DestroyedThisWay
                        )
                    )
                })
        )
}

fn try_fuse_destroy_no_regen(effects: &[v2::Effect], i: usize) -> Option<(Vec<v2::Effect>, usize)> {
    let v2::Effect::ZoneOp {
        actor,
        op: v2::ZoneOpKind::Destroy {
            can_regenerate: true,
        },
        subject,
        from,
        to,
        modifiers,
        except,
        count,
    } = &effects[i]
    else {
        return None;
    };
    let fused_destroy = v2::Effect::ZoneOp {
        actor: *actor,
        op: v2::ZoneOpKind::Destroy {
            can_regenerate: false,
        },
        subject: subject.clone(),
        from: from.clone(),
        to: to.clone(),
        modifiers: modifiers.clone(),
        except: except.clone(),
        count: count.clone(),
    };
    if effects
        .get(i + 1)
        .is_some_and(|e| is_cant_be_regenerated_for_prior_destroy(e, true))
    {
        return Some((vec![fused_destroy], i + 2));
    }
    // Also handle one intervening effect (e.g. Kirtar's Wrath Threshold arm:
    // "destroy all creatures, then create two 1/1 white Spirit creature tokens with flying.
    // Creatures destroyed this way can't be regenerated.").
    if let Some(mid) = effects.get(i + 1)
        && !matches!(
            mid,
            v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::Destroy { .. },
                ..
            }
        )
        && effects
            .get(i + 2)
            .is_some_and(|e| is_cant_be_regenerated_for_prior_destroy(e, true))
    {
        return Some((vec![fused_destroy, mid.clone()], i + 3));
    }
    None
}

fn instructions_emit_retargetable_stack_copy(instructions: &[Instruction]) -> bool {
    instructions.iter().any(|ins| match ins {
        Instruction::StackOp(spec) => matches!(
            spec.op,
            spellwake_engine::toolbox::StackOpKind::Copy {
                may_choose_new_targets: true,
                ..
            } | spellwake_engine::toolbox::StackOpKind::CopyCapturedAbility
        ),
        Instruction::RepeatLoop(spec) => {
            instructions_emit_retargetable_stack_copy(&spec.body.instructions)
        }
        Instruction::ForEach { body, .. }
        | Instruction::ForEachPlayerQuery { body, .. }
        | Instruction::ScheduleDelayedEventTrigger { body, .. }
        | Instruction::ScheduleDelayedStepTrigger { body, .. }
        | Instruction::EmitReflexiveTrigger { body }
        | Instruction::FixedTargetClause(body) => {
            instructions_emit_retargetable_stack_copy(&body.instructions)
        }
        Instruction::PromptChoice(spec) => spec
            .option_branches
            .iter()
            .any(|branch| instructions_emit_retargetable_stack_copy(&branch.instructions)),
        _ => false,
    })
}

fn extract_copy_retarget_player(eff: &v2::Effect) -> Option<v2::PlayerRef> {
    let bare = |e: &v2::Effect| -> Option<v2::PlayerRef> {
        match e {
            v2::Effect::MutatePlayer {
                player,
                mutation:
                    v2::PlayerMutation::Retarget {
                        subject,
                        new_target: None,
                    },
                ..
            } if matches!(
                subject.as_ref(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::TheCopy | v2::AnaphoraRef::TheCopies | v2::AnaphoraRef::Them
                )
            ) =>
            {
                Some(*player)
            }
            _ => None,
        }
    };
    if let Some(player) = bare(eff) {
        return Some(player);
    }
    if let v2::Effect::Optional { actor, body } = eff
        && body.len() == 1
        && let Some(inner_player) = bare(&body[0])
        && (*actor == inner_player
            || matches!(
                inner_player,
                v2::PlayerRef::ThatPlayer | v2::PlayerRef::ThatSpellController
            ))
    {
        return Some(*actor);
    }
    None
}

fn collect_copy_object_actors(eff: &v2::Effect, out: &mut Vec<v2::PlayerRef>) {
    match eff {
        v2::Effect::CopyObject { actor, .. } => out.push(*actor),
        v2::Effect::Optional { body, .. }
        | v2::Effect::DelayedTrigger { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ForEach { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::ReflexiveTrigger(body)
        | v2::Effect::StartingWith { body, .. }
        | v2::Effect::Unless { body, .. }
        | v2::Effect::UnlessEffect { body, .. } => {
            for inner in body {
                collect_copy_object_actors(inner, out);
            }
        }
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            for inner in then_body {
                collect_copy_object_actors(inner, out);
            }
            for inner in else_body {
                collect_copy_object_actors(inner, out);
            }
        }
        _ => {}
    }
}

fn copy_retarget_player_matches_actor(
    retarget_player: v2::PlayerRef,
    copy_actor: v2::PlayerRef,
) -> bool {
    if copy_actor == v2::PlayerRef::You {
        return retarget_player == v2::PlayerRef::You;
    }
    retarget_player == copy_actor
        || retarget_player == v2::PlayerRef::ThatPlayer
        || (copy_actor == v2::PlayerRef::ThatPlayer
            && matches!(
                retarget_player,
                v2::PlayerRef::ThatSpellController
                    | v2::PlayerRef::TargetPlayer
                    | v2::PlayerRef::TargetOpponent
                    | v2::PlayerRef::EachOpponent
                    | v2::PlayerRef::EachOtherPlayer
                    | v2::PlayerRef::EachOtherOpponent
                    | v2::PlayerRef::EachPlayer
            ))
}

fn is_copy_retarget_followup_matching(
    next: &v2::Effect,
    prev: &v2::Effect,
    emitted: &[Instruction],
) -> bool {
    let Some(retarget_player) = extract_copy_retarget_player(next) else {
        return false;
    };
    if !instructions_emit_retargetable_stack_copy(emitted) {
        return false;
    }
    let mut actors = Vec::new();
    collect_copy_object_actors(prev, &mut actors);
    if actors.is_empty() {
        return retarget_player == v2::PlayerRef::You;
    }
    actors
        .into_iter()
        .all(|actor| copy_retarget_player_matches_actor(retarget_player, actor))
}

fn is_spend_mana_as_any_type(eff: &v2::Effect) -> bool {
    match eff {
        v2::Effect::MutatePlayer {
            mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::SpendManaAsAnyType),
            ..
        } => true,
        v2::Effect::Optional { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::IfPrevious {
            succeeded: true,
            body,
        } => body.len() == 1 && is_spend_mana_as_any_type(&body[0]),
        _ => false,
    }
}

fn effective_grant_play_duration<'a>(
    outer_duration: &'a v2::Duration,
    inner_dur: &'a v2::Duration,
) -> LowerResult<&'a v2::Duration> {
    if *inner_dur == v2::Duration::UntilEndOfTurn
        && matches!(
            outer_duration,
            v2::Duration::UntilEndOfNextTurn
                | v2::Duration::UntilYourNextEndStep
                | v2::Duration::UntilYourNextTurn
                | v2::Duration::UntilYourNextUpkeep
                | v2::Duration::ForAsLongAsExiled
                | v2::Duration::ForTheRestOfTheGame
                | v2::Duration::Permanent
        )
    {
        Ok(outer_duration)
    } else {
        merge_scoped_duration(outer_duration, inner_dur)
    }
}

fn try_fuse_grant_play_with_any_color(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    let Some(next_eff) = effects.get(i + 1) else {
        return Ok(None);
    };
    if !is_spend_mana_as_any_type(next_eff) {
        return Ok(None);
    }
    match &effects[i] {
        v2::Effect::MutatePlayer {
            player,
            mutation:
                v2::PlayerMutation::GrantPlayPermission {
                    cast_only,
                    subject,
                    free,
                },
            duration,
        } => {
            mutation::lower_grant_play_permission(
                *player, *cast_only, subject, *free, true, duration, acc, ctx,
            )?;
            Ok(Some(i + 2))
        }
        v2::Effect::ScopedDuration {
            duration: outer_dur,
            body,
        } => {
            if let [
                v2::Effect::MutatePlayer {
                    player,
                    mutation:
                        v2::PlayerMutation::GrantPlayPermission {
                            cast_only,
                            subject,
                            free,
                        },
                    duration: inner_dur,
                },
            ] = body.as_slice()
            {
                let effective = effective_grant_play_duration(outer_dur, inner_dur)?;
                mutation::lower_grant_play_permission(
                    *player, *cast_only, subject, *free, true, effective, acc, ctx,
                )?;
                return Ok(Some(i + 2));
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

fn is_flashback_grant_plus_cost_clause(effects: &[v2::Effect], i: usize) -> bool {
    let v2::Effect::MutateObject {
        mutation: v2::ObjectMutation::GrantKeywords(kws),
        duration,
        ..
    } = &effects[i]
    else {
        return false;
    };
    if kws.len() != 1
        || kws[0].kind != v2::KeywordKind::Flashback
        || kws[0].param.is_some()
        || !matches!(
            duration,
            v2::Duration::Instant | v2::Duration::UntilEndOfTurn
        )
    {
        return false;
    }
    matches!(
        effects.get(i + 1),
        Some(v2::Effect::MutatePlayer {
            mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::FlashbackCostEqualsManaCost),
            ..
        })
    )
}

fn is_search_anaphora(subj: &v2::SubjectRef) -> bool {
    matches!(
        subj,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
                | v2::AnaphoraRef::Them
                | v2::AnaphoraRef::ThatCard
                | v2::AnaphoraRef::ThoseCards
                | v2::AnaphoraRef::ThatLand
                | v2::AnaphoraRef::ThatCreature
                | v2::AnaphoraRef::ThatPermanent
                | v2::AnaphoraRef::ThoseCreatures
                | v2::AnaphoraRef::ThosePermanents
                | v2::AnaphoraRef::ThatObject
                | v2::AnaphoraRef::RevealedCard
        )
    )
}

pub(crate) fn is_empty_entry_modifiers(mods: &v2::EntryModifiers) -> bool {
    !mods.tapped
        && !mods.attacking
        && !mods.face_down
        && !mods.transformed
        && mods.with_counter.is_none()
        && mods.attached_to.is_none()
}

fn from_is_empty_or_library(from: &[v2::ZoneRef]) -> bool {
    from.iter().all(|z| {
        matches!(
            z.zone,
            v2::ZoneKind::Library | v2::ZoneKind::Graveyard | v2::ZoneKind::Hand
        )
    })
}

fn is_pure_search_shuffle(eff: &v2::Effect) -> bool {
    matches!(
        eff,
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Shuffle,
            subject: v2::SubjectRef::Player(_) | v2::SubjectRef::TargetPlayer { .. },
            from,
            to,
            modifiers,
            except: None,
            count: None,
            ..
        } if from.iter().all(|z| z.zone == v2::ZoneKind::Library)
            && to
                .as_ref()
                .is_none_or(|d| d.zone == v2::ZoneKind::Library)
            && is_empty_entry_modifiers(modifiers)
    )
}

fn is_conditional_search_shuffle(eff: &v2::Effect) -> bool {
    match eff {
        v2::Effect::IfPrevious {
            succeeded: true,
            body,
        } => body.len() == 1 && is_pure_search_shuffle(&body[0]),
        v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } => {
            else_body.is_empty()
                && then_body.len() == 1
                && is_pure_search_shuffle(&then_body[0])
                && matches!(
                    condition,
                    v2::ConditionExpr::EventCheck(v2::EventCheckKind::PriorObjectEvent(
                        v2::PriorActionKind::SearchedThisWay
                    )) | v2::ConditionExpr::PriorActionMatched {
                        action: v2::PriorActionKind::SearchedThisWay,
                        ..
                    }
                )
        }
        _ => false,
    }
}

fn is_energy_only_mana_cost(cost: &v2::Cost) -> bool {
    match cost {
        v2::Cost::Mana(mc) => cost::is_energy_only_mana_symbols(mc),
        v2::Cost::ScaledMana { base, .. } => cost::is_energy_only_mana_symbols(base),
        _ => false,
    }
}

/// Emit a player choice selecting one opponent into `chosen_opponent` (`ResolvingPlayer::ChosenPlayer`).
pub(crate) fn emit_choose_any_opponent(
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let bind_to = ctx.alloc_binding()?;
    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
        chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
        domain: PromptDomain::Players {
            selector: PlayerSelector::Group(AffectedPlayers::EachOpponent),
            min: 1,
            max: 1,
            random: false,
        },
        category: ChoiceCategory::Generic,
        bind_to,
        bind_unchosen: None,
        tag_partition: None,
        auto_resolve_trivial: true,
        option_branches: Vec::new(),
    })));
    ctx.last_player_target = Some(ResolvingPlayer::ChosenPlayer);
    Ok(())
}

fn mana_type_in_color_mask(mt: spellwake_engine::mana::ManaType, mask: ast::ColorMask) -> bool {
    match mt {
        spellwake_engine::mana::ManaType::White => (mask.0 & ast::ColorMask::WHITE.0) != 0,
        spellwake_engine::mana::ManaType::Blue => (mask.0 & ast::ColorMask::BLUE.0) != 0,
        spellwake_engine::mana::ManaType::Black => (mask.0 & ast::ColorMask::BLACK.0) != 0,
        spellwake_engine::mana::ManaType::Red => (mask.0 & ast::ColorMask::RED.0) != 0,
        spellwake_engine::mana::ManaType::Green => (mask.0 & ast::ColorMask::GREEN.0) != 0,
        spellwake_engine::mana::ManaType::Colourless => false,
    }
}

fn yield_colors_covered_by_mask(yield_kind: &EffectManaYield, mask: ast::ColorMask) -> bool {
    match yield_kind {
        EffectManaYield::Fixed(bundle) => {
            !bundle.is_empty()
                && bundle
                    .iter()
                    .all(|(&mt, _)| mana_type_in_color_mask(mt, mask))
        }
        EffectManaYield::Counted { kind, .. } => mana_type_in_color_mask(*kind, mask),
        EffectManaYield::Choice { colors, .. } => {
            !colors.is_empty() && colors.iter().all(|&mt| mana_type_in_color_mask(mt, mask))
        }
        EffectManaYield::Split { first, second, .. } => {
            mana_type_in_color_mask(*first, mask) && mana_type_in_color_mask(*second, mask)
        }
        _ => false,
    }
}

fn apply_mana_restriction_to_yield(
    yield_kind: EffectManaYield,
    rule: &v2::ManaRuleKind,
    rule_duration: &v2::Duration,
    ctx: &mut LowerCtx<'_>,
) -> Option<EffectManaYield> {
    if let v2::ManaRuleKind::KeepColorAcrossSteps(mask) = rule {
        if *rule_duration == v2::Duration::UntilEndOfTurn
            && yield_colors_covered_by_mask(&yield_kind, *mask)
        {
            return Some(EffectManaYield::RetainedUntilCleanup(Box::new(yield_kind)));
        }
        return None;
    }
    if !matches!(
        rule_duration,
        v2::Duration::Instant | v2::Duration::UntilEndOfTurn | v2::Duration::Permanent
    ) {
        return None;
    }
    let ManaOutputRestriction::Fixed(restriction) = cost::try_lower_mana_spend_rule(rule, ctx)?
    else {
        return None;
    };
    match yield_kind {
        EffectManaYield::Fixed(bundle) => Some(EffectManaYield::RestrictedFixed {
            bundle,
            restriction,
        }),
        EffectManaYield::Choice { colors, amount } => Some(EffectManaYield::RestrictedChoice {
            colors,
            amount,
            restriction,
        }),
        EffectManaYield::Counted { kind, amount } => Some(EffectManaYield::RestrictedCounted {
            kind,
            amount,
            restriction,
        }),
        _ => None,
    }
}

fn wrap_add_mana_retained_until_cleanup(ins: &mut Instruction) -> bool {
    match ins {
        Instruction::MutatePlayer(spec) => {
            if let spellwake_engine::toolbox::PlayerMutation::AddMana(yield_kind) = &mut spec.op {
                if !matches!(yield_kind, EffectManaYield::RetainedUntilCleanup(_)) {
                    let inner =
                        mem::replace(yield_kind, EffectManaYield::Fixed(Default::default()));
                    *yield_kind = EffectManaYield::RetainedUntilCleanup(Box::new(inner));
                }
                true
            } else {
                false
            }
        }
        Instruction::RepeatLoop(spec) => {
            let mut any = false;
            for inner in &mut spec.body.instructions {
                any |= wrap_add_mana_retained_until_cleanup(inner);
            }
            any
        }
        _ => false,
    }
}

fn wrap_add_mana_retained_until_end_of_combat(ins: &mut Instruction) -> bool {
    match ins {
        Instruction::MutatePlayer(spec) => {
            if let spellwake_engine::toolbox::PlayerMutation::AddMana(yield_kind) = &mut spec.op {
                match yield_kind {
                    EffectManaYield::RetainedUntilEndOfCombat { .. } => true,
                    EffectManaYield::Counted { kind, amount } => {
                        let k = *kind;
                        let amt = mem::replace(amount, EngineValueExpr::Literal(0.into()));
                        *yield_kind = EffectManaYield::RetainedUntilEndOfCombat {
                            kind: k,
                            amount: amt,
                        };
                        true
                    }
                    EffectManaYield::Fixed(bundle) if bundle.len() == 1 => {
                        if let Some((&k, qty)) = bundle.iter().next() {
                            *yield_kind = EffectManaYield::RetainedUntilEndOfCombat {
                                kind: k,
                                amount: EngineValueExpr::Literal(qty.clone()),
                            };
                            true
                        } else {
                            false
                        }
                    }
                    _ => false,
                }
            } else {
                false
            }
        }
        Instruction::RepeatLoop(spec) => {
            let mut any = false;
            for inner in &mut spec.body.instructions {
                any |= wrap_add_mana_retained_until_end_of_combat(inner);
            }
            any
        }
        _ => false,
    }
}

fn wrap_recent_add_mana_retained(
    rule_player: v2::PlayerRef,
    until_end_of_combat: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    let expected_rp = atoms::lower_resolving_player(rule_player, acc, ctx)?;
    let mut wrapped = false;
    for ins in acc.instructions.iter_mut().rev() {
        let matches_player = match ins {
            Instruction::MutatePlayer(spec) => {
                matches!(
                    spec.op,
                    spellwake_engine::toolbox::PlayerMutation::AddMana(_)
                ) && spec.players == PlayerSelector::Resolving(expected_rp)
            }
            Instruction::RepeatLoop(spec) => spec.body.instructions.iter().any(|inner| {
                matches!(
                    inner,
                    Instruction::MutatePlayer(spec)
                        if matches!(spec.op, spellwake_engine::toolbox::PlayerMutation::AddMana(_))
                            && spec.players == PlayerSelector::Resolving(expected_rp)
                )
            }),
            _ => false,
        };
        if matches_player {
            wrapped |= if until_end_of_combat {
                wrap_add_mana_retained_until_end_of_combat(ins)
            } else {
                wrap_add_mana_retained_until_cleanup(ins)
            };
        } else if wrapped {
            break;
        }
    }
    Ok(wrapped)
}

fn try_fuse_choose_color_add_mana(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    let v2::Effect::PromptChoice {
        chooser,
        kind: v2::ChoiceKind::ChooseCharacteristic(v2::CharacteristicKind::Color),
    } = &effects[i]
    else {
        return Ok(None);
    };
    let Some(v2::Effect::MutatePlayer {
        player,
        mutation: v2::PlayerMutation::AddMana(v2::ManaSpec::ThatColor(amount)),
        duration: v2::Duration::Instant,
    }) = effects.get(i + 1)
    else {
        return Ok(None);
    };
    if *chooser != v2::PlayerRef::You || *player != v2::PlayerRef::You {
        return Ok(None);
    }
    if matches!(amount, v2::ValueExpr::DevotionToChosenColor) {
        let colors = [
            (
                "White",
                spellwake_engine::mana::ManaType::White,
                spellwake_engine::program::ColorMask::WHITE,
            ),
            (
                "Blue",
                spellwake_engine::mana::ManaType::Blue,
                spellwake_engine::program::ColorMask::BLUE,
            ),
            (
                "Black",
                spellwake_engine::mana::ManaType::Black,
                spellwake_engine::program::ColorMask::BLACK,
            ),
            (
                "Red",
                spellwake_engine::mana::ManaType::Red,
                spellwake_engine::program::ColorMask::RED,
            ),
            (
                "Green",
                spellwake_engine::mana::ManaType::Green,
                spellwake_engine::program::ColorMask::GREEN,
            ),
        ];
        let labels = colors.iter().map(|(l, _, _)| (*l).to_string()).collect();
        let option_branches = colors
            .iter()
            .map(|(_, mt, mask)| {
                ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutatePlayer(Box::new(
                        MutatePlayerSpec::add_mana(
                            ResolvingPlayer::Controller,
                            EffectManaYield::Counted {
                                kind: *mt,
                                amount: EngineValueExpr::Devotion(*mask),
                            },
                        ),
                    ))],
                )
            })
            .collect();
        let bind_to = ctx.alloc_binding()?;
        acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
            chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
            domain: PromptDomain::Options {
                labels,
                min: 1,
                max: 1,
                allow_repeat: false,
                secret: false,
                exclude_used_on_source: false,
                dynamic_count: None,
            },
            category: ChoiceCategory::Generic,
            bind_to,
            bind_unchosen: None,
            tag_partition: None,
            auto_resolve_trivial: false,
            option_branches,
        })));
        return Ok(Some(i + 2));
    }
    let lowered_amount = value::lower_value_expr(amount, ctx)?;
    let all_colors = [
        spellwake_engine::mana::ManaType::White,
        spellwake_engine::mana::ManaType::Blue,
        spellwake_engine::mana::ManaType::Black,
        spellwake_engine::mana::ManaType::Red,
        spellwake_engine::mana::ManaType::Green,
    ]
    .into_iter()
    .collect();
    acc.push(Instruction::MutatePlayer(Box::new(
        MutatePlayerSpec::add_mana(
            ResolvingPlayer::Controller,
            EffectManaYield::Choice {
                colors: all_colors,
                amount: lowered_amount,
            },
        ),
    )));
    Ok(Some(i + 2))
}

fn try_fuse_add_mana_with_rule(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    let Some(v2::Effect::MutatePlayer {
        player: rule_player,
        mutation: v2::PlayerMutation::ManaRule(rule),
        duration: rule_dur,
    }) = effects.get(i + 1)
    else {
        return Ok(None);
    };
    match &effects[i] {
        v2::Effect::MutatePlayer {
            player,
            mutation: v2::PlayerMutation::AddMana(spec),
            duration: v2::Duration::Instant,
        } if player == rule_player => {
            let yield_kind = atoms::lower_mana_spec(spec, ctx)?;
            let Some(restricted) = apply_mana_restriction_to_yield(yield_kind, rule, rule_dur, ctx)
            else {
                return Ok(None);
            };
            let rp = if *player == v2::PlayerRef::AnyOpponent {
                emit_choose_any_opponent(acc, ctx)?;
                ResolvingPlayer::ChosenPlayer
            } else {
                atoms::lower_resolving_player(*player, acc, ctx)?
            };
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::add_mana(rp, restricted),
            )));
            Ok(Some(i + 2))
        }
        v2::Effect::BindVariable {
            var: v2::VarName::X,
            expr,
            body,
        } if body.len() == 1 => {
            let v2::Effect::MutatePlayer {
                player,
                mutation: v2::PlayerMutation::AddMana(spec),
                duration: v2::Duration::Instant,
            } = &body[0]
            else {
                return Ok(None);
            };
            if player != rule_player {
                return Ok(None);
            }
            let yield_kind = atoms::lower_mana_spec(spec, ctx)?;
            let Some(restricted) = apply_mana_restriction_to_yield(yield_kind, rule, rule_dur, ctx)
            else {
                return Ok(None);
            };
            register_value_expr_player_targets(expr, acc, ctx)?;
            let val = value::lower_value_expr(expr, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::bind_resolution_x(val),
            )));
            let rp = atoms::lower_resolving_player(*player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::add_mana(rp, restricted),
            )));
            Ok(Some(i + 2))
        }
        _ => Ok(None),
    }
}

fn is_dealt_damage_this_way_dies_exile_replacement(eff: &v2::Effect) -> bool {
    let v2::Effect::ApplyReplacement {
        replacement,
        duration,
    } = eff
    else {
        return false;
    };
    let v2::Replacement::EventInstead {
        event: v2::TriggerEvent::Dies { subject },
        instead,
    } = replacement.as_ref()
    else {
        return false;
    };
    if !matches!(
        duration,
        v2::Duration::Instant | v2::Duration::UntilEndOfTurn | v2::Duration::Permanent
    ) {
        return false;
    }
    let subject_ok = match subject {
        v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) => {
            let v2::ObjectFilter {
                all_types,
                any_types,
                forbidden_types,
                required_supertypes,
                forbidden_supertypes,
                subtypes,
                subtypes_match_any,
                forbidden_subtypes,
                any_colors,
                forbidden_colors,
                color_arity,
                controller,
                owner,
                zones,
                combat,
                tapped,
                token,
                required_keywords,
                keywords_match_any,
                forbidden_keywords,
                stat_bounds,
                flags,
                predicates,
                any_permanent: _,
                any_card,
                any_spell,
                is_ability,
            } = f.as_ref();
            let is_creature_or_any = all_types.is_empty()
                && (any_types.is_empty() || *any_types == ast::CardTypeMask::CREATURE);
            is_creature_or_any
                && forbidden_types.is_empty()
                && required_supertypes.is_empty()
                && forbidden_supertypes.is_empty()
                && subtypes.is_empty()
                && !*subtypes_match_any
                && forbidden_subtypes.is_empty()
                && any_colors.is_empty()
                && forbidden_colors.is_empty()
                && color_arity.is_none()
                && controller.is_none()
                && owner.is_none()
                && zones.is_empty()
                && combat.is_none()
                && tapped.is_none()
                && token.is_none()
                && required_keywords.is_empty()
                && !*keywords_match_any
                && forbidden_keywords.is_empty()
                && stat_bounds.is_empty()
                && flags.is_empty()
                && !*any_card
                && !*any_spell
                && !*is_ability
                && predicates.as_slice()
                    == [v2::FilterPredicate::AffectedByPriorAction(
                        v2::PriorActionKind::DealtDamageThisWay,
                    )]
        }
        _ => false,
    };
    if !subject_ok {
        return false;
    }
    matches!(
        instead.as_slice(),
        [v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Exile {
                face_down: false,
                counters: None,
            },
            subject: v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject
            ),
            from,
            to: None,
            modifiers,
            except: None,
            count: None,
            ..
        }] if from.is_empty() && is_empty_entry_modifiers(modifiers)
    )
}

fn is_anaphora_dies_exile_replacement(eff: &v2::Effect) -> bool {
    let v2::Effect::ApplyReplacement {
        replacement,
        duration: v2::Duration::UntilEndOfTurn,
    } = eff
    else {
        return false;
    };
    let v2::Replacement::EventInstead {
        event: v2::TriggerEvent::Dies { subject },
        instead,
    } = replacement.as_ref()
    else {
        return false;
    };
    if !matches!(
        subject,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
                | v2::AnaphoraRef::ThatCreature
                | v2::AnaphoraRef::ThatPermanent
                | v2::AnaphoraRef::ThatObject
        )
    ) {
        return false;
    }
    matches!(
        instead.as_slice(),
        [v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Exile {
                face_down: false,
                counters: None,
            },
            subject: v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject
            ),
            from,
            to: None,
            modifiers,
            except: None,
            count: None,
            ..
        }] if from.is_empty() && is_empty_entry_modifiers(modifiers)
    )
}

fn mark_recent_deal_damage_exile_if_dies(slice: &mut [Instruction]) -> bool {
    let mut marked = false;
    for ins in slice {
        if let Instruction::DealDamage(spec) = ins {
            spec.exile_if_dies = true;
            marked = true;
        } else if let Instruction::FixedTargetClause(body) = ins {
            for inner in &mut body.instructions {
                if let Instruction::DealDamage(spec) = inner {
                    spec.exile_if_dies = true;
                    marked = true;
                }
            }
        }
    }
    marked
}

fn is_plain_creature_filter(f: &v2::ObjectFilter) -> bool {
    *f == v2::ObjectFilter {
        any_types: ast::CardTypeMask(16),
        ..v2::ObjectFilter::default()
    } || *f
        == v2::ObjectFilter {
            all_types: ast::CardTypeMask(16),
            ..v2::ObjectFilter::default()
        }
}

fn try_fuse_deal_damage_exile_if_dies(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    let v2::Effect::DealDamage { target, .. } = &effects[i] else {
        return Ok(None);
    };
    let single_object_or_any_target = matches!(
        target,
        v2::SubjectRef::AnyTarget
            | v2::SubjectRef::TargetObject {
                count: v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1),
                ..
            }
    );
    let Some(next) = effects.get(i + 1) else {
        return Ok(None);
    };

    // Case A: `[DealDamage, ApplyReplacement(Dies(DealtDamageThisWay | ThatCreature) => Exile)]`.
    if is_dealt_damage_this_way_dies_exile_replacement(next)
        || (single_object_or_any_target && is_anaphora_dies_exile_replacement(next))
    {
        let prev_len = acc.instructions.len();
        lower_step_with_target_dispatch(&effects[i], acc, ctx)?;
        let marked = mark_recent_deal_damage_exile_if_dies(&mut acc.instructions[prev_len..]);
        return Ok(Some(if marked { i + 2 } else { i + 1 }));
    }

    // Case B: `[DealDamage(single target), <intervening non-damage effect>, ApplyReplacement(Dies(ThatCreature | DealtDamageThisWay) => Exile)]`
    // (e.g. Fiery Annihilation: deal 5 to target creature, exile attached Equipment, if that creature would die this turn exile it instead).
    if single_object_or_any_target
        && !matches!(next, v2::Effect::DealDamage { .. })
        && let Some(third) = effects.get(i + 2)
        && (is_dealt_damage_this_way_dies_exile_replacement(third)
            || is_anaphora_dies_exile_replacement(third))
    {
        let prev_len = acc.instructions.len();
        lower_step_with_target_dispatch(&effects[i], acc, ctx)?;
        let marked = mark_recent_deal_damage_exile_if_dies(&mut acc.instructions[prev_len..]);
        if marked {
            lower_step_with_target_dispatch(next, acc, ctx)?;
            return Ok(Some(i + 3));
        }
        return Ok(Some(i + 1));
    }

    // Case C: `[DealDamage(AnyTarget), BranchCondition(SubjectMatches(It, Creature), [..., ApplyReplacement(Dies(It) => Exile), ...], [])]`
    // (e.g. Disintegrate, Carbonize: bind target permanent via `ZoneDest::None` so `CantBeRegenerated`
    // uses `ObjectQuery::Bound` without triggering an `AnyTarget` vs `Permanent` operand-family clash).
    if matches!(target, v2::SubjectRef::AnyTarget)
        && let v2::Effect::BranchCondition {
            condition:
                cond @ v2::ConditionExpr::SubjectMatches {
                    subject,
                    filter: cond_filter,
                },
            then_body,
            else_body,
        } = next
        && else_body.is_empty()
        && matches!(
            subject.as_ref(),
            v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCreature)
        )
        && is_plain_creature_filter(cond_filter)
        && then_body.iter().any(is_anaphora_dies_exile_replacement)
    {
        let prev_len = acc.instructions.len();
        lower_step_with_target_dispatch(&effects[i], acc, ctx)?;
        let marked = mark_recent_deal_damage_exile_if_dies(&mut acc.instructions[prev_len..]);
        if !marked {
            return Ok(Some(i + 1));
        }
        let remaining_then: Vec<v2::Effect> = then_body
            .iter()
            .filter(|e| !is_anaphora_dies_exile_replacement(e))
            .cloned()
            .collect();
        if !remaining_then.is_empty() {
            let snap_slot = ctx.alloc_binding()?;
            let mut snap_spec = ZoneOpSpec::move_all(ObjectQuery::Targets, EngineZoneDest::None);
            snap_spec.bind_moved = Some(snap_slot);
            acc.push(Instruction::ZoneOp(Box::new(snap_spec)));
            let prev_moved = ctx.last_moved_binding;
            ctx.last_moved_binding = Some(snap_slot);
            let branch_res = lower_branch_condition(cond, &remaining_then, &[], acc, ctx);
            ctx.last_moved_binding = prev_moved;
            branch_res?;
        }
        return Ok(Some(i + 2));
    }

    Ok(None)
}

fn is_token_copy_anaphora(subj: &v2::SubjectRef) -> bool {
    matches!(
        subj,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
                | v2::AnaphoraRef::Them
                | v2::AnaphoraRef::ThatToken
                | v2::AnaphoraRef::ThatCreature
                | v2::AnaphoraRef::ThatPermanent
                | v2::AnaphoraRef::ThatObject
                | v2::AnaphoraRef::ThoseCreatures
                | v2::AnaphoraRef::ThosePermanents
                | v2::AnaphoraRef::TheCopy
                | v2::AnaphoraRef::TheCopies
        )
    )
}

fn is_grant_haste_to_token_copy(eff: &v2::Effect) -> bool {
    matches!(
        eff,
        v2::Effect::MutateObject {
            subject,
            mutation: v2::ObjectMutation::GrantKeywords(kws),
            duration: v2::Duration::Permanent | v2::Duration::UntilEndOfTurn | v2::Duration::Instant,
        } if is_token_copy_anaphora(subject)
            && matches!(
                kws.as_slice(),
                [v2::KeywordSpec {
                    kind: v2::KeywordKind::Haste,
                    param: None,
                }]
            )
    )
}

fn extract_end_step_token_copy_cleanup(eff: &v2::Effect) -> Option<(bool, bool)> {
    let v2::Effect::DelayedTrigger {
        trigger:
            v2::DelayedTriggerKind::Step {
                step: ast::TurnStepAst::EndStep,
                owner: v2::StepOwner::Next | v2::StepOwner::The,
            },
        body,
    } = eff
    else {
        return None;
    };
    let [
        v2::Effect::ZoneOp {
            actor: v2::PlayerRef::You,
            op,
            subject,
            from,
            to: None,
            modifiers,
            except: None,
            count: None,
        },
    ] = body.as_slice()
    else {
        return None;
    };
    if !from.is_empty() || !is_empty_entry_modifiers(modifiers) || !is_token_copy_anaphora(subject)
    {
        return None;
    }
    match op {
        v2::ZoneOpKind::Sacrifice => Some((true, false)),
        v2::ZoneOpKind::Exile {
            face_down: false,
            counters: None,
        } => Some((false, true)),
        _ => None,
    }
}

fn patch_token_copy_specs(
    slice: &mut [Instruction],
    haste: bool,
    sacrifice_at_end_step: bool,
    exile_at_end_step: bool,
) -> bool {
    let mut patched = false;
    for ins in slice {
        match ins {
            Instruction::MutateObject(spec) => {
                if let EngineObjectMutation::TokenAttach(TokenAttachOp::CreateCopy(copy_spec)) =
                    &mut spec.op
                {
                    if haste {
                        copy_spec.haste = true;
                    }
                    if sacrifice_at_end_step {
                        copy_spec.sacrifice_at_end_step = true;
                    }
                    if exile_at_end_step {
                        copy_spec.exile_at_end_step = true;
                    }
                    patched = true;
                }
            }
            Instruction::ForEach { body, .. }
            | Instruction::ForEachPlayerQuery { body, .. }
            | Instruction::FixedTargetClause(body) => {
                patched |= patch_token_copy_specs(
                    &mut body.instructions,
                    haste,
                    sacrifice_at_end_step,
                    exile_at_end_step,
                );
            }
            _ => {}
        }
    }
    patched
}

fn try_absorb_token_copy_followups_after(
    effects: &[v2::Effect],
    start_idx: usize,
    emitted: &mut [Instruction],
) -> usize {
    let mut j = start_idx;
    let mut haste = false;
    let mut sac_end = false;
    let mut exile_end = false;
    if effects.get(j).is_some_and(is_grant_haste_to_token_copy) {
        haste = true;
        j += 1;
    }
    if let Some((sac, ex)) = effects.get(j).and_then(extract_end_step_token_copy_cleanup) {
        sac_end = sac;
        exile_end = ex;
        j += 1;
    }
    if j == start_idx {
        return start_idx;
    }
    if patch_token_copy_specs(emitted, haste, sac_end, exile_end) {
        j
    } else {
        start_idx
    }
}

fn try_fuse_token_copy_followups(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    let is_token_copy = matches!(
        &effects[i],
        v2::Effect::CreateToken {
            spec: v2::TokenSpec::CopyOf { .. },
            ..
        } | v2::Effect::CopyObject { .. }
    );
    if !is_token_copy {
        return Ok(None);
    }
    let has_followup = effects.get(i + 1).is_some_and(|e| {
        is_grant_haste_to_token_copy(e) || extract_end_step_token_copy_cleanup(e).is_some()
    });
    if !has_followup {
        return Ok(None);
    }
    let prev_len = acc.instructions.len();
    lower_step_with_target_dispatch(&effects[i], acc, ctx)?;
    let next_i =
        try_absorb_token_copy_followups_after(effects, i + 1, &mut acc.instructions[prev_len..]);
    Ok(Some(next_i))
}

fn lower_pile_chosen_dest(
    dest: &v2::ZoneDest,
    mods: &v2::EntryModifiers,
) -> Option<LookTopKeepDest> {
    if mods.face_down
        || mods.transformed
        || mods.with_counter.is_some()
        || mods.attached_to.is_some()
    {
        return None;
    }
    match dest.zone {
        v2::ZoneKind::Hand if !mods.tapped && !mods.attacking => Some(LookTopKeepDest::Hand),
        v2::ZoneKind::Battlefield => Some(LookTopKeepDest::Battlefield {
            tapped: mods.tapped,
            attacking: mods.attacking,
        }),
        v2::ZoneKind::Graveyard if !mods.tapped && !mods.attacking => {
            Some(LookTopKeepDest::Graveyard)
        }
        v2::ZoneKind::Library
            if !mods.tapped
                && !mods.attacking
                && matches!(dest.library_position, None | Some(v2::LibraryPosition::Top)) =>
        {
            Some(LookTopKeepDest::LibraryTop)
        }
        _ => None,
    }
}

fn lower_pile_other_dest(
    dest: &v2::ZoneDest,
    mods: &v2::EntryModifiers,
) -> Option<LookTopRestDest> {
    if mods.tapped
        || mods.attacking
        || mods.face_down
        || mods.transformed
        || mods.with_counter.is_some()
        || mods.attached_to.is_some()
    {
        return None;
    }
    match dest.zone {
        v2::ZoneKind::Graveyard => Some(LookTopRestDest::Graveyard),
        v2::ZoneKind::Exile => Some(LookTopRestDest::Exile),
        v2::ZoneKind::Hand => Some(LookTopRestDest::Hand),
        v2::ZoneKind::Library => match (dest.library_position, dest.library_order) {
            (Some(v2::LibraryPosition::Bottom), Some(v2::LibraryOrder::RandomOrder)) => {
                Some(LookTopRestDest::BottomRandom)
            }
            (Some(v2::LibraryPosition::Bottom), _) => Some(LookTopRestDest::BottomOrder),
            (None | Some(v2::LibraryPosition::Top), _) => Some(LookTopRestDest::TopOrder),
            _ => None,
        },
        _ => None,
    }
}

fn try_fuse_reveal_top_two_piles(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    let v2::Effect::ZoneOp {
        actor: v2::PlayerRef::You,
        op: v2::ZoneOpKind::LookTop { reveal: true },
        subject: look_subj,
        from: look_from,
        to: None,
        except: None,
        count: look_count,
        ..
    } = &effects[i]
    else {
        return Ok(None);
    };
    if !look_from.is_empty()
        && look_from.iter().any(|z| {
            z.zone != v2::ZoneKind::Library
                || !matches!(z.owner, v2::ZoneOwner::Default | v2::ZoneOwner::You)
        })
    {
        return Ok(None);
    }
    let Some(v2::Effect::ZoneOp {
        actor: sep_actor,
        op:
            v2::ZoneOpKind::SeparateIntoPiles {
                pile_count: 2,
                face_down_piles: 0,
            },
        ..
    }) = effects.get(i + 1)
    else {
        return Ok(None);
    };
    let (controller_divides, target_opponent) = match sep_actor {
        v2::PlayerRef::You => (true, false),
        v2::PlayerRef::AnyOpponent => (false, false),
        v2::PlayerRef::TargetOpponent => (false, true),
        _ => return Ok(None),
    };
    let mut j = i + 2;
    let mut target_opp_chooser = target_opponent;
    if let Some(v2::Effect::ZoneOp {
        actor: choose_actor,
        op: v2::ZoneOpKind::ChoosePile,
        ..
    }) = effects.get(j)
    {
        let chooser_ok = if controller_divides {
            match choose_actor {
                v2::PlayerRef::AnyOpponent => true,
                v2::PlayerRef::TargetOpponent => {
                    target_opp_chooser = true;
                    true
                }
                _ => false,
            }
        } else {
            *choose_actor == v2::PlayerRef::You
        };
        if !chooser_ok {
            return Ok(None);
        }
        j += 1;
    }
    let mut chosen_dest: Option<LookTopKeepDest> = None;
    let mut other_dest: Option<LookTopRestDest> = None;
    for _ in 0..2 {
        let Some(eff) = effects.get(j) else {
            break;
        };
        let (subj, dest, mods) = match eff {
            v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::Move,
                subject,
                to: Some(dest),
                modifiers,
                except: None,
                count: None,
                ..
            } => (subject, dest.clone(), modifiers),
            v2::Effect::ZoneOp {
                op:
                    v2::ZoneOpKind::Exile {
                        face_down: false,
                        counters: None,
                    },
                subject,
                modifiers,
                except: None,
                count: None,
                ..
            } => (
                subject,
                v2::ZoneDest {
                    zone: v2::ZoneKind::Exile,
                    owner: v2::ZoneOwner::Default,
                    library_position: None,
                    library_order: None,
                    under_control: None,
                },
                modifiers,
            ),
            _ => break,
        };
        match subj {
            v2::SubjectRef::Anaphora(v2::AnaphoraRef::OnePile) if chosen_dest.is_none() => {
                let Some(d) = lower_pile_chosen_dest(&dest, mods) else {
                    return Ok(None);
                };
                chosen_dest = Some(d);
                j += 1;
            }
            v2::SubjectRef::Anaphora(v2::AnaphoraRef::OtherPile | v2::AnaphoraRef::TheRest)
                if other_dest.is_none() =>
            {
                let Some(d) = lower_pile_other_dest(&dest, mods) else {
                    return Ok(None);
                };
                other_dest = Some(d);
                j += 1;
            }
            _ => break,
        }
    }
    let (Some(chosen_dest), Some(other_dest)) = (chosen_dest, other_dest) else {
        return Ok(None);
    };
    let count_spec = match (look_count, look_subj) {
        (Some(c), _) => c,
        (None, v2::SubjectRef::Counted { count, .. }) => count,
        _ => return Ok(None),
    };
    if count_spec.up_to || count_spec.any_number {
        return Ok(None);
    }
    if target_opp_chooser {
        acc.register_target(BodyTarget::SINGLE_OPPONENT, v2::TargetCount::Exact(1))?;
        ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
    }
    register_value_expr_player_targets(&count_spec.count, acc, ctx)?;
    let count_val = value::lower_value_expr(&count_spec.count, ctx)?;
    acc.push(Instruction::MutatePlayer(Box::new(
        MutatePlayerSpec::reveal_top_two_piles(
            count_val,
            controller_divides,
            target_opp_chooser,
            chosen_dest,
            other_dest,
        ),
    )));
    Ok(Some(j))
}

fn try_fuse_split_search_library_sequence(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    let v2::Effect::ZoneOp {
        actor,
        op:
            v2::ZoneOpKind::SearchLibrary {
                reveal,
                shuffle: false,
                exact,
            },
        subject,
        from,
        to: None,
        modifiers,
        except,
        count,
    } = &effects[i]
    else {
        return Ok(None);
    };
    if !is_empty_entry_modifiers(modifiers) {
        return Ok(None);
    }
    let eff_search_count = count.as_ref().or(match subject {
        v2::SubjectRef::Counted { count: sc, .. } => Some(sc),
        _ => None,
    });
    let Some(search_cs) = eff_search_count else {
        return Ok(None);
    };
    let Some(total_n) = (!search_cs.any_number)
        .then(|| value::lower_value_const(&search_cs.count))
        .flatten()
    else {
        return Ok(None);
    };
    if total_n < 2 {
        return Ok(None);
    }
    let mut j = i + 1;
    let mut merged_reveal = *reveal;
    if let Some(v2::Effect::ZoneOp {
        op: v2::ZoneOpKind::Reveal,
        subject: r_subj,
        to: None,
        except: None,
        count: None,
        ..
    }) = effects.get(j)
        && is_search_anaphora(r_subj)
    {
        merged_reveal = true;
        j += 1;
    }
    let (
        Some(v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Move,
            subject: m1_subj,
            from: m1_from,
            to: Some(m1_dest),
            modifiers: m1_mods,
            except: None,
            count: m1_count,
            ..
        }),
        Some(v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Move,
            subject: m2_subj,
            from: m2_from,
            to: Some(m2_dest),
            modifiers: m2_mods,
            except: None,
            count: m2_count,
            ..
        }),
    ) = (effects.get(j), effects.get(j + 1))
    else {
        return Ok(None);
    };
    let is_single_move_count = |c: &Option<v2::CountSpec>| {
        c.as_ref().is_none_or(|cs| {
            !cs.up_to && !cs.any_number && value::lower_value_const(&cs.count) == Some(1)
        })
    };
    if !m1_from.is_empty() || !m2_from.is_empty() {
        return Ok(None);
    }
    let is_one_subj = |s: &v2::SubjectRef| {
        matches!(
            s,
            v2::SubjectRef::OneOfThem(v2::ValueExpr::Const(1))
                | v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCard | v2::AnaphoraRef::ThatLand
                )
        )
    };
    let is_other_subj = |s: &v2::SubjectRef| {
        matches!(
            s,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::TheRest
                    | v2::AnaphoraRef::OtherPile
                    | v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCard
                    | v2::AnaphoraRef::ThatLand
            ) | v2::SubjectRef::OneOfThem(v2::ValueExpr::Const(1))
        )
    };
    let m1_n = match m1_subj {
        v2::SubjectRef::OneOfThem(expr) if m1_count.is_none() => value::lower_value_const(expr),
        s if is_one_subj(s) && is_single_move_count(m1_count) => Some(1),
        _ => None,
    };
    let m2_n = match m2_subj {
        v2::SubjectRef::OneOfThem(expr) if m2_count.is_none() => value::lower_value_const(expr),
        s if is_other_subj(s) && is_single_move_count(m2_count) => {
            m1_n.and_then(|k1| total_n.checked_sub(k1))
        }
        _ => None,
    };
    let (Some(k1), Some(k2)) = (m1_n, m2_n) else {
        return Ok(None);
    };
    if k1 < 1 || k2 < 1 || k1 + k2 != total_n {
        return Ok(None);
    }
    let Some(shuf_eff) = effects.get(j + 2) else {
        return Ok(None);
    };
    if !is_pure_search_shuffle(shuf_eff) && !is_conditional_search_shuffle(shuf_eff) {
        return Ok(None);
    }
    let dest_owner_ok = |dest: &v2::ZoneDest| {
        matches!(dest.owner, v2::ZoneOwner::Default | v2::ZoneOwner::You)
            && matches!(
                dest.under_control,
                None | Some(v2::ZoneOwner::Default | v2::ZoneOwner::You)
            )
            && dest.library_position.is_none()
            && dest.library_order.is_none()
    };
    let is_bf_tapped = |dest: &v2::ZoneDest, mods: &v2::EntryModifiers| {
        dest.zone == v2::ZoneKind::Battlefield
            && dest_owner_ok(dest)
            && mods.tapped
            && !mods.attacking
            && !mods.face_down
            && !mods.transformed
            && mods.with_counter.is_none()
            && mods.attached_to.is_none()
    };
    let is_plain_zone = |dest: &v2::ZoneDest, mods: &v2::EntryModifiers, zone: v2::ZoneKind| {
        dest.zone == zone && dest_owner_ok(dest) && is_empty_entry_modifiers(mods)
    };
    if total_n == 2 && k1 == 1 && k2 == 1 {
        let split_dest = if is_bf_tapped(m1_dest, m1_mods)
            && is_plain_zone(m2_dest, m2_mods, v2::ZoneKind::Hand)
        {
            Some(SearchDestination::SplitBattlefieldTappedAndHand)
        } else if !search_cs.up_to
            && is_plain_zone(m1_dest, m1_mods, v2::ZoneKind::Hand)
            && is_plain_zone(m2_dest, m2_mods, v2::ZoneKind::Graveyard)
        {
            Some(SearchDestination::SplitHandAndGraveyard)
        } else {
            None
        };
        if let Some(split_dest) = split_dest {
            zone_op::lower_split_search_library(
                *actor,
                merged_reveal,
                *exact,
                subject,
                from,
                except.as_deref(),
                count.as_ref(),
                split_dest,
                acc,
                ctx,
            )?;
            return Ok(Some(j + 3));
        }
    }

    Ok(None)
}

fn extract_single_search_dest(body: &[v2::Effect]) -> Option<(v2::ZoneDest, v2::EntryModifiers)> {
    let [eff] = body else {
        return None;
    };
    match eff {
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Move,
            subject,
            from,
            to: Some(dest),
            modifiers,
            except: None,
            count: None,
            ..
        } if is_search_anaphora(subject) && from_is_empty_or_library(from) => {
            Some((dest.clone(), modifiers.clone()))
        }
        v2::Effect::ZoneOp {
            op:
                v2::ZoneOpKind::Exile {
                    face_down,
                    counters: None,
                },
            subject,
            from,
            to,
            modifiers,
            except: None,
            count: None,
            ..
        } if is_search_anaphora(subject)
            && from_is_empty_or_library(from)
            && to.as_ref().is_none_or(|d| d.zone == v2::ZoneKind::Exile) =>
        {
            let mut mods = modifiers.clone();
            if *face_down {
                mods.face_down = true;
            }
            Some((
                v2::ZoneDest {
                    zone: v2::ZoneKind::Exile,
                    owner: v2::ZoneOwner::Default,
                    library_position: None,
                    library_order: None,
                    under_control: None,
                },
                mods,
            ))
        }
        _ => None,
    }
}

fn is_single_card_search_count(subject: &v2::SubjectRef, count: Option<&v2::CountSpec>) -> bool {
    if matches!(subject, v2::SubjectRef::Compound(_)) {
        return false;
    }
    let eff_count = count.or(match subject {
        v2::SubjectRef::Counted { count: sc, .. } => Some(sc),
        _ => None,
    });
    match eff_count {
        None => true,
        Some(cs) => !cs.any_number && value::lower_value_const(&cs.count) == Some(1),
    }
}

fn is_morbid_creature_died_condition(cond: &v2::ConditionExpr) -> bool {
    matches!(
        cond,
        v2::ConditionExpr::PlayerTurnEvent {
            player: v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer,
            event: v2::TurnEventKind::CreatureDied,
            filter: None,
            min_count: 1,
        }
    )
}

fn try_fuse_conditional_search_library_sequence(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    // Support `Optional { actor, body }` wrapping a conditional-destination search sequence by
    // hoisting the condition outside `Optional` when the condition does not depend on the card.
    if let v2::Effect::Optional { actor, body } = &effects[i]
        && let Some(rewritten) = try_rewrite_conditional_search_slice(body, 0)
        && rewritten.1 == body.len()
        && let v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } = rewritten.0
    {
        let hoisted = v2::Effect::BranchCondition {
            condition,
            then_body: vec![v2::Effect::Optional {
                actor: *actor,
                body: then_body,
            }],
            else_body: vec![v2::Effect::Optional {
                actor: *actor,
                body: else_body,
            }],
        };
        lower_step_with_target_dispatch(&hoisted, acc, ctx)?;
        return Ok(Some(i + 1));
    }

    if let Some((rewritten, next_i)) = try_rewrite_conditional_search_slice(effects, i) {
        lower_step_with_target_dispatch(&rewritten, acc, ctx)?;
        return Ok(Some(next_i));
    }

    // Pattern C: Morbid optional battlefield destination (`HandOrBattlefieldIfCreatureDied`).
    let v2::Effect::ZoneOp {
        actor,
        op:
            v2::ZoneOpKind::SearchLibrary {
                reveal,
                shuffle: false,
                exact,
            },
        subject,
        from,
        to: None,
        modifiers,
        except,
        count,
    } = &effects[i]
    else {
        return Ok(None);
    };
    if !is_empty_entry_modifiers(modifiers) || !is_single_card_search_count(subject, count.as_ref())
    {
        return Ok(None);
    }
    let mut j = i + 1;
    let mut merged_reveal = *reveal;
    if let Some(v2::Effect::ZoneOp {
        op: v2::ZoneOpKind::Reveal,
        subject: r_subj,
        to: None,
        except: None,
        count: None,
        ..
    }) = effects.get(j)
        && is_search_anaphora(r_subj)
    {
        merged_reveal = true;
        j += 1;
    }
    let Some(v2::Effect::BranchCondition {
        condition,
        then_body,
        else_body,
    }) = effects.get(j)
    else {
        return Ok(None);
    };
    if !is_morbid_creature_died_condition(condition) {
        return Ok(None);
    }
    let [v2::Effect::Optional { body: opt_then, .. }] = then_body.as_slice() else {
        return Ok(None);
    };
    let Some((bf_dest, bf_mods)) = extract_single_search_dest(opt_then) else {
        return Ok(None);
    };
    if bf_dest.zone != v2::ZoneKind::Battlefield
        || bf_dest.under_control.is_some()
        || !is_empty_entry_modifiers(&bf_mods)
    {
        return Ok(None);
    }
    let (else_slice, after_branch) = if !else_body.is_empty() {
        (else_body.as_slice(), j + 1)
    } else if let Some(v2::Effect::IfPrevious {
        succeeded: false,
        body: otherwise,
    }) = effects.get(j + 1)
    {
        (otherwise.as_slice(), j + 2)
    } else {
        return Ok(None);
    };
    let Some((hand_dest, hand_mods)) = extract_single_search_dest(else_slice) else {
        return Ok(None);
    };
    if hand_dest.zone != v2::ZoneKind::Hand || !is_empty_entry_modifiers(&hand_mods) {
        return Ok(None);
    }
    let Some(shuf_eff) = effects.get(after_branch) else {
        return Ok(None);
    };
    if !is_pure_search_shuffle(shuf_eff) && !is_conditional_search_shuffle(shuf_eff) {
        return Ok(None);
    }
    zone_op::lower_split_search_library(
        *actor,
        merged_reveal,
        *exact,
        subject,
        from,
        except.as_deref(),
        count.as_ref(),
        SearchDestination::HandOrBattlefieldIfCreatureDied,
        acc,
        ctx,
    )?;
    Ok(Some(after_branch + 1))
}

fn try_rewrite_conditional_search_slice(
    effects: &[v2::Effect],
    i: usize,
) -> Option<(v2::Effect, usize)> {
    let v2::Effect::ZoneOp {
        actor,
        op:
            v2::ZoneOpKind::SearchLibrary {
                reveal,
                shuffle: false,
                exact,
            },
        subject,
        from,
        to: None,
        modifiers,
        except,
        count,
    } = effects.get(i)?
    else {
        return None;
    };
    if !is_empty_entry_modifiers(modifiers) {
        return None;
    }

    // Pattern B (e.g. Tithe): `[Search(1), BranchCondition(cond, [Optional([Search(1, same)])], []), (Reveal)?, Move/Exile(dest), Shuffle]`.
    if is_single_card_search_count(subject, count.as_ref())
        && let Some(v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        }) = effects.get(i + 1)
        && else_body.is_empty()
        && !cond_mentions_anaphora(condition)
        && let [
            v2::Effect::Optional {
                actor: opt_actor,
                body: opt_body,
            },
        ] = then_body.as_slice()
        && opt_actor == actor
        && let [
            v2::Effect::ZoneOp {
                actor: actor2,
                op:
                    v2::ZoneOpKind::SearchLibrary {
                        reveal: reveal2,
                        shuffle: false,
                        exact: exact2,
                    },
                subject: subject2,
                from: from2,
                to: None,
                modifiers: mods2,
                except: except2,
                count: count2,
            },
        ] = opt_body.as_slice()
        && actor2 == actor
        && subject2 == subject
        && from2 == from
        && except2 == except
        && is_empty_entry_modifiers(mods2)
        && is_single_card_search_count(subject2, count2.as_ref())
    {
        let mut j = i + 2;
        let mut merged_reveal = *reveal || *reveal2;
        if let Some(v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Reveal,
            subject: r_subj,
            to: None,
            except: None,
            count: None,
            ..
        }) = effects.get(j)
            && is_search_anaphora(r_subj)
        {
            merged_reveal = true;
            j += 1;
        }
        let (dest, dest_mods) = extract_single_search_dest(std::slice::from_ref(effects.get(j)?))?;
        let shuf = effects.get(j + 1)?;
        if !is_pure_search_shuffle(shuf) && !is_conditional_search_shuffle(shuf) {
            return None;
        }
        let two_search = v2::Effect::ZoneOp {
            actor: *actor,
            op: v2::ZoneOpKind::SearchLibrary {
                reveal: merged_reveal,
                shuffle: true,
                exact: *exact && *exact2,
            },
            subject: subject.clone(),
            from: from.clone(),
            to: Some(dest.clone()),
            modifiers: dest_mods.clone(),
            except: except.clone(),
            count: Some(v2::CountSpec {
                count: v2::ValueExpr::Const(2),
                up_to: true,
                any_number: false,
            }),
        };
        let one_search = v2::Effect::ZoneOp {
            actor: *actor,
            op: v2::ZoneOpKind::SearchLibrary {
                reveal: merged_reveal,
                shuffle: true,
                exact: *exact,
            },
            subject: subject.clone(),
            from: from.clone(),
            to: Some(dest),
            modifiers: dest_mods,
            except: except.clone(),
            count: count.clone(),
        };
        return Some((
            v2::Effect::BranchCondition {
                condition: condition.clone(),
                then_body: vec![two_search],
                else_body: vec![one_search],
            },
            j + 2,
        ));
    }

    // Pattern A (e.g. Stoic Farmer, Ruin in Their Wake, Scholar of New Horizons, Archdruid's Charm,
    // Treasure Chest):
    // `[Search, (Reveal)?, BranchCondition(cond, then: [(Optional)? Move(dest1)], else: [Move(dest2)]), Shuffle]`.
    let mut j = i + 1;
    let mut merged_reveal = *reveal;
    if let Some(v2::Effect::ZoneOp {
        op: v2::ZoneOpKind::Reveal,
        subject: r_subj,
        to: None,
        except: None,
        count: None,
        ..
    }) = effects.get(j)
        && is_search_anaphora(r_subj)
    {
        merged_reveal = true;
        j += 1;
    }
    let Some(v2::Effect::BranchCondition {
        condition,
        then_body,
        else_body,
    }) = effects.get(j)
    else {
        return None;
    };
    let (then_dest, then_mods, then_is_optional) = match then_body.as_slice() {
        [
            v2::Effect::Optional {
                actor: opt_actor,
                body: opt_inner,
            },
        ] if opt_actor == actor => {
            let (d, m) = extract_single_search_dest(opt_inner)?;
            (d, m, true)
        }
        other => {
            let (d, m) = extract_single_search_dest(other)?;
            (d, m, false)
        }
    };
    let (else_slice, after_branch) = if !else_body.is_empty() {
        (else_body.as_slice(), j + 1)
    } else if let Some(v2::Effect::IfPrevious {
        succeeded: false,
        body: otherwise,
    }) = effects.get(j + 1)
    {
        (otherwise.as_slice(), j + 2)
    } else if let Some(v2::Effect::BranchCondition {
        condition: v2::ConditionExpr::EventCheck(v2::EventCheckKind::DidntPutInZone(zone)),
        then_body: otherwise,
        else_body: inner_else,
    }) = effects.get(j + 1)
        && inner_else.is_empty()
        && *zone == then_dest.zone
    {
        (otherwise.as_slice(), j + 2)
    } else {
        return None;
    };
    let (else_dest, else_mods) = extract_single_search_dest(else_slice)?;
    let shuf = effects.get(after_branch)?;
    if !is_pure_search_shuffle(shuf) && !is_conditional_search_shuffle(shuf) {
        return None;
    }

    // Sub-pattern A2: searched-card single card-type predicate (e.g. Archdruid's Charm, Treasure Chest).
    if let v2::ConditionExpr::SubjectMatches {
        subject: cond_subj,
        filter: cond_flt,
    } = condition
        && is_search_anaphora(cond_subj)
        && is_single_card_search_count(subject, count.as_ref())
        && !(*exact)
        && (from.is_empty()
            || matches!(
                from.as_slice(),
                [v2::ZoneRef {
                    zone: v2::ZoneKind::Library,
                    owner: v2::ZoneOwner::Default | v2::ZoneOwner::You,
                }]
            ))
    {
        let type_mask = cond_flt.all_types.union(cond_flt.any_types);
        let is_pure_single_type = type_mask.0.count_ones() == 1
            && cond_flt.forbidden_types.is_empty()
            && cond_flt.required_supertypes.is_empty()
            && cond_flt.forbidden_supertypes.is_empty()
            && cond_flt.subtypes.is_empty()
            && cond_flt.forbidden_subtypes.is_empty()
            && cond_flt.any_colors.is_empty()
            && cond_flt.forbidden_colors.is_empty()
            && cond_flt.color_arity.is_none()
            && cond_flt.controller.is_none()
            && cond_flt.owner.is_none()
            && cond_flt.zones.is_empty()
            && cond_flt.combat.is_none()
            && cond_flt.tapped.is_none()
            && cond_flt.token.is_none()
            && cond_flt.required_keywords.is_empty()
            && cond_flt.forbidden_keywords.is_empty()
            && cond_flt.stat_bounds.is_empty()
            && cond_flt.flags.is_empty()
            && cond_flt.predicates.is_empty()
            && !cond_flt.any_permanent
            && !cond_flt.any_spell
            && !cond_flt.is_ability;
        if is_pure_single_type
            && let Some((then_subj, else_subj)) =
                partition_search_subject_by_card_type(subject, type_mask, then_is_optional)
        {
            let then_search = v2::Effect::ZoneOp {
                actor: *actor,
                op: v2::ZoneOpKind::SearchLibrary {
                    reveal: merged_reveal,
                    shuffle: true,
                    exact: false,
                },
                subject: then_subj,
                from: from.clone(),
                to: Some(then_dest),
                modifiers: then_mods,
                except: except.clone(),
                count: count.clone(),
            };
            let else_search = v2::Effect::ZoneOp {
                actor: *actor,
                op: v2::ZoneOpKind::SearchLibrary {
                    reveal: merged_reveal,
                    shuffle: true,
                    exact: false,
                },
                subject: else_subj,
                from: from.clone(),
                to: Some(else_dest),
                modifiers: else_mods,
                except: except.clone(),
                count: count.clone(),
            };
            return Some((
                v2::Effect::PromptChoice {
                    chooser: *actor,
                    kind: v2::ChoiceKind::ChooseBranch(vec![vec![then_search], vec![else_search]]),
                },
                after_branch + 1,
            ));
        }
        return None;
    }

    if cond_mentions_anaphora(condition) {
        return None;
    }

    let then_search = v2::Effect::ZoneOp {
        actor: *actor,
        op: v2::ZoneOpKind::SearchLibrary {
            reveal: merged_reveal,
            shuffle: true,
            exact: *exact,
        },
        subject: subject.clone(),
        from: from.clone(),
        to: Some(then_dest),
        modifiers: then_mods,
        except: except.clone(),
        count: count.clone(),
    };
    let else_search = v2::Effect::ZoneOp {
        actor: *actor,
        op: v2::ZoneOpKind::SearchLibrary {
            reveal: merged_reveal,
            shuffle: true,
            exact: *exact,
        },
        subject: subject.clone(),
        from: from.clone(),
        to: Some(else_dest),
        modifiers: else_mods,
        except: except.clone(),
        count: count.clone(),
    };
    let branch_then = if then_is_optional {
        if !is_single_card_search_count(subject, count.as_ref()) || *exact {
            return None;
        }
        vec![v2::Effect::PromptChoice {
            chooser: *actor,
            kind: v2::ChoiceKind::ChooseBranch(vec![vec![then_search], vec![else_search.clone()]]),
        }]
    } else {
        vec![then_search]
    };
    Some((
        v2::Effect::BranchCondition {
            condition: condition.clone(),
            then_body: branch_then,
            else_body: vec![else_search],
        },
        after_branch + 1,
    ))
}

fn partition_search_subject_by_card_type(
    subject: &v2::SubjectRef,
    type_mask: ast::CardTypeMask,
    then_is_optional: bool,
) -> Option<(v2::SubjectRef, v2::SubjectRef)> {
    let split_filter = |base: &v2::ObjectFilter| -> Option<(v2::ObjectFilter, v2::ObjectFilter)> {
        if (base.forbidden_types.0 & type_mask.0) != 0 {
            return None;
        }
        let mut then_flt = base.clone();
        if base.all_types.is_empty()
            && (base.any_types.is_empty() || (base.any_types.0 & type_mask.0) != 0)
        {
            then_flt.any_types = type_mask;
        } else {
            return None;
        }
        let mut else_flt = base.clone();
        if !then_is_optional {
            else_flt.forbidden_types = ast::CardTypeMask(else_flt.forbidden_types.0 | type_mask.0);
            let remaining = ast::CardTypeMask(else_flt.any_types.0 & !type_mask.0);
            if !remaining.is_empty() {
                else_flt.any_types = remaining;
            }
        }
        Some((then_flt, else_flt))
    };
    match subject {
        v2::SubjectRef::Group(base) => {
            let (t, e) = split_filter(base)?;
            Some((
                v2::SubjectRef::Group(Box::new(t)),
                v2::SubjectRef::Group(Box::new(e)),
            ))
        }
        v2::SubjectRef::Counted {
            filter: base,
            count,
        } => {
            let (t, e) = split_filter(base)?;
            Some((
                v2::SubjectRef::Counted {
                    filter: Box::new(t),
                    count: count.clone(),
                },
                v2::SubjectRef::Counted {
                    filter: Box::new(e),
                    count: count.clone(),
                },
            ))
        }
        _ => None,
    }
}

fn is_deferrable_post_search_effect(eff: &v2::Effect) -> bool {
    match eff {
        v2::Effect::MutateObject { subject, .. } => is_search_anaphora(subject),
        v2::Effect::AdjustLife { .. } => true,
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Discard { .. },
            from,
            to,
            ..
        } => {
            from.iter().all(|z| z.zone != v2::ZoneKind::Library)
                && to.as_ref().is_none_or(|d| d.zone != v2::ZoneKind::Library)
        }
        v2::Effect::Optional { body, .. } => {
            body.len() == 1 && is_deferrable_post_search_effect(&body[0])
        }
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            else_body.is_empty()
                && !then_body.is_empty()
                && then_body.iter().all(|inner| {
                    is_deferrable_post_search_effect(inner)
                        || matches!(
                            inner,
                            v2::Effect::MutatePlayer {
                                mutation: v2::PlayerMutation::Action(
                                    v2::PlayerActionKind::RepeatProcessOnce
                                ),
                                ..
                            }
                        )
                })
        }
        _ => false,
    }
}

struct SearchFusionState {
    merged_reveal: bool,
    merged_to: Option<v2::ZoneDest>,
    merged_mods: v2::EntryModifiers,
    seen_reveal: bool,
    seen_move: bool,
    found_shuffle: bool,
    deferred_post_search: Vec<v2::Effect>,
}

impl SearchFusionState {
    fn absorb_step(&mut self, eff: &v2::Effect) -> bool {
        match eff {
            v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::Reveal,
                subject: r_subj,
                from: r_from,
                to: None,
                modifiers: r_mods,
                except: None,
                count: None,
                ..
            } if !self.seen_reveal
                && is_search_anaphora(r_subj)
                && from_is_empty_or_library(r_from)
                && is_empty_entry_modifiers(r_mods) =>
            {
                self.merged_reveal = true;
                self.seen_reveal = true;
                true
            }
            v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::Move,
                subject: m_subj,
                from: m_from,
                to: Some(m_dest),
                modifiers: m_mods,
                except: None,
                count: None,
                ..
            } if !self.seen_move
                && self.merged_to.is_none()
                && is_search_anaphora(m_subj)
                && from_is_empty_or_library(m_from) =>
            {
                self.merged_to = Some(m_dest.clone());
                self.merged_mods = m_mods.clone();
                self.seen_move = true;
                true
            }
            v2::Effect::ZoneOp {
                op:
                    v2::ZoneOpKind::Exile {
                        face_down,
                        counters: None,
                    },
                subject: e_subj,
                from: e_from,
                to: e_to,
                modifiers: e_mods,
                except: None,
                count: None,
                ..
            } if !self.seen_move
                && self.merged_to.is_none()
                && is_search_anaphora(e_subj)
                && from_is_empty_or_library(e_from)
                && e_to.as_ref().is_none_or(|d| d.zone == v2::ZoneKind::Exile) =>
            {
                self.merged_to = Some(v2::ZoneDest {
                    zone: v2::ZoneKind::Exile,
                    owner: v2::ZoneOwner::Default,
                    library_position: None,
                    library_order: None,
                    under_control: None,
                });
                let mut mods = e_mods.clone();
                if *face_down {
                    mods.face_down = true;
                }
                self.merged_mods = mods;
                self.seen_move = true;
                true
            }
            eff if is_pure_search_shuffle(eff) || is_conditional_search_shuffle(eff) => {
                self.found_shuffle = true;
                true
            }
            eff if self.merged_to.is_some()
                && self.deferred_post_search.len() < 2
                && is_deferrable_post_search_effect(eff) =>
            {
                self.deferred_post_search.push(eff.clone());
                true
            }
            _ => false,
        }
    }

    fn try_absorb_post_shuffle_top(&mut self, eff: Option<&v2::Effect>) -> bool {
        if self.merged_to.is_none()
            && let Some(v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::Move,
                subject: m_subj,
                from: m_from,
                to: Some(m_dest),
                modifiers: m_mods,
                except: None,
                count: None,
                ..
            }) = eff
            && is_search_anaphora(m_subj)
            && from_is_empty_or_library(m_from)
            && m_dest.zone == v2::ZoneKind::Library
            && matches!(
                m_dest.library_position,
                Some(v2::LibraryPosition::Top) | None
            )
        {
            self.merged_to = Some(m_dest.clone());
            self.merged_mods = m_mods.clone();
            true
        } else {
            false
        }
    }
}

fn effect_has_unshuffled_search(e: &v2::Effect) -> bool {
    match e {
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::SearchLibrary { shuffle: false, .. },
            ..
        } => true,
        v2::Effect::Optional { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ReflexiveTrigger(body)
        | v2::Effect::ForEach { body, .. } => body_has_unshuffled_search(body),
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => body_has_unshuffled_search(then_body) || body_has_unshuffled_search(else_body),
        _ => false,
    }
}

fn body_has_unshuffled_search(body: &[v2::Effect]) -> bool {
    body.iter().any(effect_has_unshuffled_search)
}

fn body_has_library_dest_move(body: &[v2::Effect]) -> bool {
    body.iter().any(|e| match e {
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Move,
            to: Some(dest),
            ..
        } => dest.zone == v2::ZoneKind::Library,
        v2::Effect::Optional { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ReflexiveTrigger(body)
        | v2::Effect::ForEach { body, .. } => body_has_library_dest_move(body),
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => body_has_library_dest_move(then_body) || body_has_library_dest_move(else_body),
        _ => false,
    })
}

fn body_has_direct_unshuffled_search(body: &[v2::Effect]) -> bool {
    body.iter().any(|e| match e {
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::SearchLibrary { shuffle: false, .. },
            ..
        } => true,
        v2::Effect::Optional { body, .. } | v2::Effect::BindVariable { body, .. } => {
            body_has_direct_unshuffled_search(body)
        }
        _ => false,
    })
}

fn distribute_trailing_shuffle_into_body(
    body: &mut Vec<v2::Effect>,
    trailing: &v2::Effect,
) -> bool {
    if !body_has_unshuffled_search(body) {
        return false;
    }
    if body_has_direct_unshuffled_search(body) {
        body.push(trailing.clone());
        return true;
    }
    for eff in body.iter_mut().rev() {
        if !effect_has_unshuffled_search(eff) {
            continue;
        }
        match eff {
            v2::Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } => {
                let mut changed = false;
                if body_has_unshuffled_search(then_body) {
                    changed |= distribute_trailing_shuffle_into_body(then_body, trailing);
                }
                if body_has_unshuffled_search(else_body) {
                    changed |= distribute_trailing_shuffle_into_body(else_body, trailing);
                }
                return changed;
            }
            v2::Effect::IfPrevious { body: inner, .. } | v2::Effect::ReflexiveTrigger(inner) => {
                return distribute_trailing_shuffle_into_body(inner, trailing);
            }
            v2::Effect::ForEach { body: inner, .. } if !body_has_library_dest_move(inner) => {
                return distribute_trailing_shuffle_into_body(inner, trailing);
            }
            _ => return false,
        }
    }
    false
}

fn try_distribute_trailing_search_shuffle(
    effects: &[v2::Effect],
    i: usize,
) -> Option<(v2::Effect, usize)> {
    // Handle `ForEach { over, body }` whose body ends in an unshuffled search with `to: None`,
    // followed by `[Move(search_anaphora -> non-library dest), Shuffle]` (e.g. Winds of Abandon).
    if let v2::Effect::ForEach { over, body } = &effects[i]
        && matches!(
            body.last(),
            Some(v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::SearchLibrary { shuffle: false, .. },
                to: None,
                ..
            })
        )
        && let (
            Some(
                move_eff @ v2::Effect::ZoneOp {
                    op: v2::ZoneOpKind::Move,
                    subject: move_subj,
                    from: move_from,
                    to: Some(move_dest),
                    except: None,
                    count: None,
                    ..
                },
            ),
            Some(shuf_eff),
        ) = (effects.get(i + 1), effects.get(i + 2))
        && move_from.is_empty()
        && move_dest.zone != v2::ZoneKind::Library
        && is_search_anaphora(move_subj)
        && (is_pure_search_shuffle(shuf_eff) || is_conditional_search_shuffle(shuf_eff))
    {
        let mut new_body = body.clone();
        new_body.push(move_eff.clone());
        new_body.push(shuf_eff.clone());
        return Some((
            v2::Effect::ForEach {
                over: over.clone(),
                body: new_body,
            },
            i + 3,
        ));
    }

    let trailing = effects.get(i + 1)?;
    if !is_pure_search_shuffle(trailing) && !is_conditional_search_shuffle(trailing) {
        return None;
    }

    match &effects[i] {
        v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } if body_has_unshuffled_search(then_body) || body_has_unshuffled_search(else_body) => {
            let mut new_then = then_body.clone();
            let mut new_else = else_body.clone();
            let mut changed = false;
            if body_has_unshuffled_search(&new_then) {
                changed |= distribute_trailing_shuffle_into_body(&mut new_then, trailing);
            }
            if body_has_unshuffled_search(&new_else) {
                changed |= distribute_trailing_shuffle_into_body(&mut new_else, trailing);
            }
            changed.then_some((
                v2::Effect::BranchCondition {
                    condition: condition.clone(),
                    then_body: new_then,
                    else_body: new_else,
                },
                i + 2,
            ))
        }
        v2::Effect::IfPrevious { succeeded, body } if body_has_unshuffled_search(body) => {
            let mut new_body = body.clone();
            distribute_trailing_shuffle_into_body(&mut new_body, trailing).then_some((
                v2::Effect::IfPrevious {
                    succeeded: *succeeded,
                    body: new_body,
                },
                i + 2,
            ))
        }
        v2::Effect::ReflexiveTrigger(body) if body_has_unshuffled_search(body) => {
            let mut new_body = body.clone();
            distribute_trailing_shuffle_into_body(&mut new_body, trailing)
                .then_some((v2::Effect::ReflexiveTrigger(new_body), i + 2))
        }
        v2::Effect::ForEach { over, body }
            if body_has_unshuffled_search(body) && !body_has_library_dest_move(body) =>
        {
            let mut new_body = body.clone();
            distribute_trailing_shuffle_into_body(&mut new_body, trailing).then_some((
                v2::Effect::ForEach {
                    over: over.clone(),
                    body: new_body,
                },
                i + 2,
            ))
        }
        _ => None,
    }
}

fn is_tempt_trailing_shuffle(eff: &v2::Effect) -> bool {
    if is_pure_search_shuffle(eff) || is_conditional_search_shuffle(eff) {
        return true;
    }
    matches!(
        eff,
        v2::Effect::ForEach {
            over: v2::ForEachDomain::EachPlayerWhoDoes(_) | v2::ForEachDomain::Player(_),
            body,
        } if body.len() == 1 && is_pure_search_shuffle(&body[0])
    )
}

fn make_pure_shuffle_effect(actor: v2::PlayerRef) -> v2::Effect {
    v2::Effect::ZoneOp {
        actor,
        op: v2::ZoneOpKind::Shuffle,
        subject: v2::SubjectRef::Player(actor),
        from: Vec::new(),
        to: None,
        modifiers: v2::EntryModifiers::default(),
        except: None,
        count: None,
    }
}

fn try_distribute_tempting_search_shuffle(
    effects: &[v2::Effect],
    i: usize,
) -> Option<(Vec<v2::Effect>, usize)> {
    let v2::Effect::ZoneOp {
        actor: init_actor,
        op: v2::ZoneOpKind::SearchLibrary { shuffle: false, .. },
        ..
    } = &effects[i]
    else {
        return None;
    };
    let mut opt_idx = i + 1;
    while opt_idx < effects.len() {
        match &effects[opt_idx] {
            v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::Reveal,
                subject,
                to: None,
                except: None,
                count: None,
                ..
            } if is_search_anaphora(subject) => opt_idx += 1,
            v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::Move,
                subject,
                from,
                to: Some(dest),
                except: None,
                count: None,
                ..
            } if from.is_empty()
                && dest.zone != v2::ZoneKind::Library
                && is_search_anaphora(subject) =>
            {
                opt_idx += 1;
            }
            v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::Exile { .. },
                subject,
                from,
                to: None,
                except: None,
                count: None,
                ..
            } if from.is_empty() && is_search_anaphora(subject) => opt_idx += 1,
            _ => break,
        }
    }
    let Some(v2::Effect::Optional {
        actor: opp_group,
        body: opt_body,
    }) = effects.get(opt_idx)
    else {
        return None;
    };
    if !zone_op::is_multi_player_ref(*opp_group)
        || !body_has_unshuffled_search(opt_body)
        || body_has_library_dest_move(opt_body)
    {
        return None;
    }
    let Some(v2::Effect::ForEach {
        over: v2::ForEachDomain::EachPlayerWhoDoes(does_group),
        body: does_body,
    }) = effects.get(opt_idx + 1)
    else {
        return None;
    };
    if does_group != opp_group
        || !body_has_unshuffled_search(does_body)
        || body_has_library_dest_move(does_body)
    {
        return None;
    }
    let trailing = effects.get(opt_idx + 2)?;
    if !is_tempt_trailing_shuffle(trailing) {
        return None;
    }

    let mut rewritten = effects[i..opt_idx].to_vec();
    rewritten.push(make_pure_shuffle_effect(*init_actor));
    let mut new_opt_body = opt_body.clone();
    new_opt_body.push(make_pure_shuffle_effect(*opp_group));
    rewritten.push(v2::Effect::Optional {
        actor: *opp_group,
        body: new_opt_body,
    });
    let mut new_does_body = does_body.clone();
    new_does_body.push(make_pure_shuffle_effect(*init_actor));
    rewritten.push(v2::Effect::ForEach {
        over: v2::ForEachDomain::EachPlayerWhoDoes(*does_group),
        body: new_does_body,
    });
    Some((rewritten, opt_idx + 3))
}

fn try_fuse_search_library_sequence(
    effects: &[v2::Effect],
    i: usize,
) -> Option<(Vec<v2::Effect>, usize)> {
    let mut bind_wrapper: Option<(v2::VarName, v2::ValueExpr)> = None;
    let mut opt_actor: Option<v2::PlayerRef> = None;
    let (search_eff, inner_tail): (&v2::Effect, &[v2::Effect]) = match &effects[i] {
        eff @ v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::SearchLibrary { shuffle: false, .. },
            ..
        } => (eff, &[][..]),
        v2::Effect::Optional { actor, body } => {
            let first = body.first()?;
            if !matches!(
                first,
                v2::Effect::ZoneOp {
                    op: v2::ZoneOpKind::SearchLibrary { shuffle: false, .. },
                    ..
                }
            ) {
                return None;
            }
            opt_actor = Some(*actor);
            (first, &body[1..])
        }
        v2::Effect::BindVariable { var, expr, body } => {
            let first = body.first()?;
            match first {
                eff @ v2::Effect::ZoneOp {
                    op: v2::ZoneOpKind::SearchLibrary { shuffle: false, .. },
                    ..
                } => {
                    bind_wrapper = Some((*var, expr.clone()));
                    (eff, &body[1..])
                }
                v2::Effect::Optional {
                    actor,
                    body: opt_body,
                } if body.len() == 1 => {
                    let inner_first = opt_body.first()?;
                    if !matches!(
                        inner_first,
                        v2::Effect::ZoneOp {
                            op: v2::ZoneOpKind::SearchLibrary { shuffle: false, .. },
                            ..
                        }
                    ) {
                        return None;
                    }
                    bind_wrapper = Some((*var, expr.clone()));
                    opt_actor = Some(*actor);
                    (inner_first, &opt_body[1..])
                }
                _ => return None,
            }
        }
        _ => return None,
    };

    let v2::Effect::ZoneOp {
        actor,
        op:
            v2::ZoneOpKind::SearchLibrary {
                reveal,
                shuffle: false,
                exact,
            },
        subject,
        from,
        to,
        modifiers,
        except,
        count,
    } = search_eff
    else {
        return None;
    };

    let mut state = SearchFusionState {
        merged_reveal: *reveal,
        merged_to: to.clone(),
        merged_mods: modifiers.clone(),
        seen_reveal: false,
        seen_move: false,
        found_shuffle: false,
        deferred_post_search: Vec::new(),
    };

    // Absorb any reveal/move/post-move/shuffle already nested inside `Optional` / `BindVariable`.
    let mut inner_idx = 0;
    while inner_idx < inner_tail.len() {
        if !state.absorb_step(&inner_tail[inner_idx]) {
            return None;
        }
        inner_idx += 1;
        if state.found_shuffle {
            if state.try_absorb_post_shuffle_top(inner_tail.get(inner_idx)) {
                inner_idx += 1;
            }
            if inner_idx != inner_tail.len() {
                return None;
            }
            break;
        }
    }

    let mut j = i + 1;

    if state.found_shuffle {
        if state.try_absorb_post_shuffle_top(effects.get(j)) {
            j += 1;
        }
    } else if opt_actor.is_some()
        && let Some(v2::Effect::IfPrevious {
            succeeded: true,
            body: if_body,
        }) = effects.get(j)
    {
        let mut idx = 0;
        while idx < if_body.len() {
            if !state.absorb_step(&if_body[idx]) {
                break;
            }
            idx += 1;
            if state.found_shuffle {
                break;
            }
        }
        if state.found_shuffle {
            if state.try_absorb_post_shuffle_top(if_body.get(idx)) {
                idx += 1;
            }
            if idx == if_body.len() {
                j += 1;
            } else {
                return None;
            }
        } else {
            return None;
        }
    } else {
        while j < effects.len() {
            if !state.absorb_step(&effects[j]) {
                break;
            }
            j += 1;
            if state.found_shuffle {
                break;
            }
        }

        if !state.found_shuffle {
            return None;
        }

        if state.try_absorb_post_shuffle_top(effects.get(j)) {
            j += 1;
        }
    }

    let fused_search = v2::Effect::ZoneOp {
        actor: *actor,
        op: v2::ZoneOpKind::SearchLibrary {
            reveal: state.merged_reveal,
            shuffle: true,
            exact: *exact,
        },
        subject: subject.clone(),
        from: from.clone(),
        to: state.merged_to,
        modifiers: state.merged_mods,
        except: except.clone(),
        count: count.clone(),
    };

    let mut seq = Vec::with_capacity(1 + state.deferred_post_search.len());
    seq.push(fused_search);
    seq.extend(state.deferred_post_search);

    let out_list = match opt_actor {
        Some(opt_p) => vec![v2::Effect::Optional {
            actor: opt_p,
            body: seq,
        }],
        None => seq,
    };
    let out_list = match bind_wrapper {
        Some((var, expr)) => vec![v2::Effect::BindVariable {
            var,
            expr,
            body: out_list,
        }],
        None => out_list,
    };
    Some((out_list, j))
}

fn try_lower_optional_sequence(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    let v2::Effect::Optional { actor, body } = &effects[i] else {
        return Ok(None);
    };

    // Sub-case 0: `Optional { actor: AnyPlayer | AnyOpponent, body }` with optional follow-up
    // `IfPrevious` branches lowers to `PlayerMutation::OfferAnyPlayer`.
    if matches!(
        *actor,
        v2::PlayerRef::AnyPlayer | v2::PlayerRef::AnyOpponent
    ) {
        let (paid_effs, declined_effs, next_i) = match effects.get(i + 1) {
            Some(v2::Effect::IfPrevious {
                succeeded: true,
                body: paid,
            }) => match effects.get(i + 2) {
                Some(v2::Effect::IfPrevious {
                    succeeded: false,
                    body: declined,
                }) => (Some(paid.as_slice()), Some(declined.as_slice()), i + 3),
                _ => (Some(paid.as_slice()), None, i + 2),
            },
            Some(v2::Effect::IfPrevious {
                succeeded: false,
                body: declined,
            }) => (None, Some(declined.as_slice()), i + 2),
            _ => (None, None, i + 1),
        };
        lower_offer_any_player(*actor, body, paid_effs, declined_effs, acc, ctx)?;
        return Ok(Some(next_i));
    }

    // Sub-case 0: atomic `Optional([PayCost(Mana), PayCost(PayLife)])` (e.g. Miara, Thorn of the Glade).
    if let Some((mana_cost, life_expr)) = extract_mana_and_life_unless_pair(body, *actor) {
        let payer_ref = *actor;
        match effects.get(i + 1) {
            Some(v2::Effect::IfPrevious {
                succeeded: true,
                body: then_body,
            }) => {
                if let Some(v2::Effect::IfPrevious {
                    succeeded: false,
                    body: else_body,
                }) = effects.get(i + 2)
                {
                    lower_optional_mana_and_life_payment(
                        payer_ref,
                        mana_cost,
                        life_expr,
                        Some(then_body),
                        Some(else_body),
                        false,
                        acc,
                        ctx,
                    )?;
                    return Ok(Some(i + 3));
                }
                lower_optional_mana_and_life_payment(
                    payer_ref,
                    mana_cost,
                    life_expr,
                    Some(then_body),
                    None,
                    false,
                    acc,
                    ctx,
                )?;
                return Ok(Some(i + 2));
            }
            Some(v2::Effect::ReflexiveTrigger(then_body)) => {
                lower_optional_mana_and_life_payment(
                    payer_ref,
                    mana_cost,
                    life_expr,
                    Some(then_body),
                    None,
                    true,
                    acc,
                    ctx,
                )?;
                return Ok(Some(i + 2));
            }
            Some(v2::Effect::IfPrevious {
                succeeded: false,
                body: else_body,
            }) => {
                lower_optional_mana_and_life_payment(
                    payer_ref,
                    mana_cost,
                    life_expr,
                    None,
                    Some(else_body),
                    false,
                    acc,
                    ctx,
                )?;
                return Ok(Some(i + 2));
            }
            _ => {
                lower_optional_mana_and_life_payment(
                    payer_ref, mana_cost, life_expr, None, None, false, acc, ctx,
                )?;
                return Ok(Some(i + 1));
            }
        }
    }

    // Sub-case 0b: atomic `Optional([Sacrifice SelfObject, PayCost(Mana | ScaledMana)])`
    // (e.g. Preferred Selection).
    if let Some(mana_cost) = extract_sacrifice_self_and_mana_pair(body, *actor) {
        let payer_ref = *actor;
        match effects.get(i + 1) {
            Some(v2::Effect::IfPrevious {
                succeeded: true,
                body: then_body,
            }) => {
                if let Some(v2::Effect::IfPrevious {
                    succeeded: false,
                    body: else_body,
                }) = effects.get(i + 2)
                {
                    lower_optional_sacrifice_self_and_mana_payment(
                        payer_ref,
                        mana_cost,
                        Some(then_body),
                        Some(else_body),
                        false,
                        acc,
                        ctx,
                    )?;
                    return Ok(Some(i + 3));
                }
                lower_optional_sacrifice_self_and_mana_payment(
                    payer_ref,
                    mana_cost,
                    Some(then_body),
                    None,
                    false,
                    acc,
                    ctx,
                )?;
                return Ok(Some(i + 2));
            }
            Some(v2::Effect::ReflexiveTrigger(then_body)) => {
                lower_optional_sacrifice_self_and_mana_payment(
                    payer_ref,
                    mana_cost,
                    Some(then_body),
                    None,
                    true,
                    acc,
                    ctx,
                )?;
                return Ok(Some(i + 2));
            }
            Some(v2::Effect::IfPrevious {
                succeeded: false,
                body: else_body,
            }) => {
                lower_optional_sacrifice_self_and_mana_payment(
                    payer_ref,
                    mana_cost,
                    None,
                    Some(else_body),
                    false,
                    acc,
                    ctx,
                )?;
                return Ok(Some(i + 2));
            }
            _ => {
                lower_optional_sacrifice_self_and_mana_payment(
                    payer_ref, mana_cost, None, None, false, acc, ctx,
                )?;
                return Ok(Some(i + 1));
            }
        }
    }

    // Sub-case 1: `Optional` starts with `MutatePlayer(PayCost(Mana | ScaledMana))`.
    if let Some(v2::Effect::MutatePlayer {
        player,
        mutation:
            v2::PlayerMutation::PayCost(cost @ (v2::Cost::Mana(_) | v2::Cost::ScaledMana { .. })),
        duration,
    }) = body.first()
        && matches!(duration, v2::Duration::Instant | v2::Duration::Permanent)
        && !is_energy_only_mana_cost(cost)
    {
        let payer_ref = if *player == v2::PlayerRef::You {
            *actor
        } else {
            *player
        };
        if body.len() > 1 {
            lower_optional_mana_payment(payer_ref, cost, Some(&body[1..]), None, false, acc, ctx)?;
            return Ok(Some(i + 1));
        }
        match effects.get(i + 1) {
            Some(v2::Effect::IfPrevious {
                succeeded: true,
                body: then_body,
            }) => {
                let (folded_then, next_after_then) =
                    fold_trailing_replace_previous(then_body, effects, i + 2);
                if let Some(v2::Effect::IfPrevious {
                    succeeded: false,
                    body: else_body,
                }) = effects.get(next_after_then)
                {
                    lower_optional_mana_payment(
                        payer_ref,
                        cost,
                        Some(&folded_then),
                        Some(else_body),
                        false,
                        acc,
                        ctx,
                    )?;
                    return Ok(Some(next_after_then + 1));
                }
                lower_optional_mana_payment(
                    payer_ref,
                    cost,
                    Some(&folded_then),
                    None,
                    false,
                    acc,
                    ctx,
                )?;
                return Ok(Some(next_after_then));
            }
            Some(v2::Effect::ReflexiveTrigger(then_body)) => {
                let (folded_then, next_after_then) =
                    fold_trailing_replace_previous(then_body, effects, i + 2);
                lower_optional_mana_payment(
                    payer_ref,
                    cost,
                    Some(&folded_then),
                    None,
                    true,
                    acc,
                    ctx,
                )?;
                return Ok(Some(next_after_then));
            }
            Some(v2::Effect::IfPrevious {
                succeeded: false,
                body: else_body,
            }) => {
                lower_optional_mana_payment(
                    payer_ref,
                    cost,
                    None,
                    Some(else_body),
                    false,
                    acc,
                    ctx,
                )?;
                return Ok(Some(i + 2));
            }
            _ => {
                lower_optional_mana_payment(payer_ref, cost, None, None, false, acc, ctx)?;
                return Ok(Some(i + 1));
            }
        }
    }

    // Sub-case 2: non-mana `Optional` followed by `IfPrevious { succeeded: true, body }`.
    if let Some(v2::Effect::IfPrevious {
        succeeded: true,
        body: follow,
    }) = effects.get(i + 1)
    {
        let (folded_follow, next_idx) = fold_trailing_replace_previous(follow, effects, i + 2);
        lower_optional_with_if_previous(*actor, body, &folded_follow, acc, ctx)?;
        return Ok(Some(next_idx));
    }

    // Sub-case 3: non-mana `Optional` followed by `ReflexiveTrigger(follow)`.
    if let Some(v2::Effect::ReflexiveTrigger(follow)) = effects.get(i + 1) {
        let (folded_follow, next_idx) = fold_trailing_replace_previous(follow, effects, i + 2);
        lower_optional_with_reflexive(*actor, body, &folded_follow, acc, ctx)?;
        return Ok(Some(next_idx));
    }

    Ok(None)
}

fn fold_trailing_replace_previous(
    base_body: &[v2::Effect],
    effects: &[v2::Effect],
    start_idx: usize,
) -> (Vec<v2::Effect>, usize) {
    let mut j = start_idx;
    let mut current = base_body.to_vec();
    while let Some((condition, bind_wrap, merged_then)) =
        effects.get(j).and_then(extract_replace_previous_owned)
    {
        let final_then = match bind_wrap {
            Some((var, expr)) => vec![v2::Effect::BindVariable {
                var,
                expr: expr.clone(),
                body: merged_then,
            }],
            None => merged_then,
        };
        current = vec![v2::Effect::BranchCondition {
            condition: condition.clone(),
            then_body: final_then,
            else_body: current,
        }];
        j += 1;
    }
    (current, j)
}

fn try_lower_mana_payment_sequence(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    let v2::Effect::MutatePlayer {
        player,
        mutation:
            v2::PlayerMutation::PayCost(cost @ (v2::Cost::Mana(_) | v2::Cost::ScaledMana { .. })),
        duration,
    } = &effects[i]
    else {
        return Ok(None);
    };
    if !matches!(duration, v2::Duration::Instant | v2::Duration::Permanent)
        || is_energy_only_mana_cost(cost)
    {
        return Ok(None);
    }
    match effects.get(i + 1) {
        Some(v2::Effect::IfPrevious {
            succeeded: true,
            body: then_body,
        }) => {
            if let Some(v2::Effect::IfPrevious {
                succeeded: false,
                body: else_body,
            }) = effects.get(i + 2)
            {
                lower_optional_mana_payment(
                    *player,
                    cost,
                    Some(then_body),
                    Some(else_body),
                    false,
                    acc,
                    ctx,
                )?;
                return Ok(Some(i + 3));
            }
            lower_optional_mana_payment(*player, cost, Some(then_body), None, false, acc, ctx)?;
            Ok(Some(i + 2))
        }
        Some(v2::Effect::ReflexiveTrigger(then_body)) => {
            lower_optional_mana_payment(*player, cost, Some(then_body), None, true, acc, ctx)?;
            Ok(Some(i + 2))
        }
        Some(v2::Effect::IfPrevious {
            succeeded: false,
            body: else_body,
        }) => {
            lower_optional_mana_payment(*player, cost, None, Some(else_body), false, acc, ctx)?;
            Ok(Some(i + 2))
        }
        _ => {
            lower_optional_mana_payment(*player, cost, None, None, false, acc, ctx)?;
            Ok(Some(i + 1))
        }
    }
}

fn lower_offer_any_player(
    actor: v2::PlayerRef,
    cost_effs: &[v2::Effect],
    paid_effs: Option<&[v2::Effect]>,
    declined_effs: Option<&[v2::Effect]>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if cost_effs.is_empty() {
        return Err(LoweringError::Unsupported("v2:optional-empty-body"));
    }
    let players = match actor {
        v2::PlayerRef::AnyPlayer => AffectedPlayers::EachPlayer,
        v2::PlayerRef::AnyOpponent => AffectedPlayers::EachOpponent,
        _ => return Err(LoweringError::Unsupported("v2:player:any-player")),
    };
    if ctx.last_moved_binding.is_none()
        && matches!(
            acc.instructions.last(),
            Some(Instruction::SearchLibrary { .. })
        )
    {
        let slot = ctx.alloc_binding()?;
        let mut bind_spec = ZoneOpSpec::move_all(ObjectQuery::LastMoved, EngineZoneDest::None);
        bind_spec.bind_moved = Some(slot);
        acc.push(Instruction::ZoneOp(Box::new(bind_spec)));
        ctx.last_moved_binding = Some(slot);
    }
    let rewritten_cost = rewrite_offer_cost_effects(actor, cost_effs);
    let cost_body = lower_offer_sub_body(&rewritten_cost, true, acc, ctx)?;
    if cost_body.instructions.is_empty() {
        return Err(LoweringError::Unsupported("v2:optional-empty-body"));
    }
    let paid_body = match paid_effs {
        Some(effs) if !effs.is_empty() => lower_offer_sub_body(effs, true, acc, ctx)?,
        _ => ExecutableBody::new(BodyTarget::None, Vec::new()),
    };
    let declined_body = match declined_effs {
        Some(effs) if !effs.is_empty() => {
            Some(Box::new(lower_offer_sub_body(effs, false, acc, ctx)?))
        }
        _ => None,
    };
    acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
        PlayerSelector::Group(players),
        EnginePlayerMutation::OfferAnyPlayer {
            cost_body: Box::new(cost_body),
            paid_body: Box::new(paid_body),
            declined_body,
        },
    ))));
    Ok(())
}

fn lower_offer_sub_body(
    effects: &[v2::Effect],
    in_loop_player: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ExecutableBody> {
    let mut sub_acc = acc.clone();
    sub_acc.instructions.clear();
    let prev_loop = ctx.in_loop_player;
    ctx.in_loop_player = in_loop_player;
    let res = lower_effects_into(effects, &mut sub_acc, ctx);
    ctx.in_loop_player = prev_loop;
    res?;
    if !acc.target_set && sub_acc.target_set {
        acc.target = sub_acc.target;
        acc.target_set = true;
        acc.target_bounds = sub_acc.target_bounds;
        acc.up_to_one = sub_acc.up_to_one;
        acc.x_target_count = sub_acc.x_target_count;
        acc.up_to_x_target_count = sub_acc.up_to_x_target_count;
    }
    Ok(ExecutableBody::new(BodyTarget::None, sub_acc.instructions))
}

fn rewrite_offer_actor_ref(p: v2::PlayerRef, offer_actor: v2::PlayerRef) -> v2::PlayerRef {
    if p == offer_actor || p == v2::PlayerRef::You {
        v2::PlayerRef::ThatPlayer
    } else {
        p
    }
}

fn rewrite_offer_zone_owner(owner: v2::ZoneOwner) -> v2::ZoneOwner {
    match owner {
        v2::ZoneOwner::You | v2::ZoneOwner::Any => v2::ZoneOwner::ThatPlayer,
        other => other,
    }
}

fn rewrite_offer_subject_ref(subj: &v2::SubjectRef, offer_actor: v2::PlayerRef) -> v2::SubjectRef {
    match subj {
        v2::SubjectRef::Player(p) if *p == offer_actor => {
            v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them) => {
            v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
        }
        v2::SubjectRef::HandOf(p) if *p == offer_actor || *p == v2::PlayerRef::You => {
            v2::SubjectRef::HandOf(v2::PlayerRef::ThatPlayer)
        }
        other => other.clone(),
    }
}

fn rewrite_offer_cost_effects(
    offer_actor: v2::PlayerRef,
    effects: &[v2::Effect],
) -> Vec<v2::Effect> {
    effects
        .iter()
        .map(|eff| match eff {
            v2::Effect::ZoneOp {
                actor,
                op,
                subject,
                from,
                to,
                modifiers,
                except,
                count,
            } => v2::Effect::ZoneOp {
                actor: rewrite_offer_actor_ref(*actor, offer_actor),
                op: op.clone(),
                subject: rewrite_offer_subject_ref(subject, offer_actor),
                from: from
                    .iter()
                    .copied()
                    .map(|mut z| {
                        z.owner = rewrite_offer_zone_owner(z.owner);
                        z
                    })
                    .collect(),
                to: to.clone(),
                modifiers: modifiers.clone(),
                except: except.clone(),
                count: count.clone(),
            },
            v2::Effect::AdjustLife { player, amount, op } => v2::Effect::AdjustLife {
                player: rewrite_offer_actor_ref(*player, offer_actor),
                amount: amount.clone(),
                op: *op,
            },
            v2::Effect::MutatePlayer {
                player,
                mutation,
                duration,
            } => v2::Effect::MutatePlayer {
                player: rewrite_offer_actor_ref(*player, offer_actor),
                mutation: mutation.clone(),
                duration: duration.clone(),
            },
            v2::Effect::DealDamage {
                source,
                target,
                amount,
                divided_by,
            } => v2::Effect::DealDamage {
                source: source.clone(),
                target: rewrite_offer_subject_ref(target, offer_actor),
                amount: amount.clone(),
                divided_by: *divided_by,
            },
            v2::Effect::CreateToken {
                controller,
                count,
                spec,
                modifiers,
            } => v2::Effect::CreateToken {
                controller: rewrite_offer_actor_ref(*controller, offer_actor),
                count: count.clone(),
                spec: spec.clone(),
                modifiers: modifiers.clone(),
            },
            other => other.clone(),
        })
        .collect()
}

fn emit_hybrid_mana_payment_choice(
    payer_rp: ResolvingPlayer,
    options: Vec<ManaCost>,
    extra_generic: EngineValueExpr,
    paid_slot: BindingId,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let bind_to = ctx.alloc_binding()?;
    let mut labels = Vec::with_capacity(options.len() + 1);
    let mut option_branches = Vec::with_capacity(options.len() + 1);
    for (idx, opt_cost) in options.into_iter().enumerate() {
        labels.push(format!("Pay option {}", idx + 1));
        option_branches.push(ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::PromptChoice(Box::new(PromptChoiceSpec::offer_dynamic_mana_payment(
                    payer_rp,
                    opt_cost,
                    extra_generic.clone(),
                    1,
                    2,
                ))),
                Instruction::BindEnv {
                    binding: paid_slot,
                    value: Box::new(ExecValue::Bool(true)),
                },
            ],
        ));
    }
    labels.push("Decline".to_string());
    option_branches.push(ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::BindEnv {
            binding: paid_slot,
            value: Box::new(ExecValue::Bool(false)),
        }],
    ));
    acc.push(Instruction::BindEnv {
        binding: paid_slot,
        value: Box::new(ExecValue::Bool(false)),
    });
    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
        chooser: PlayerSelector::Resolving(payer_rp),
        domain: PromptDomain::Options {
            labels,
            min: 1,
            max: 1,
            allow_repeat: false,
            secret: false,
            exclude_used_on_source: false,
            dynamic_count: None,
        },
        category: ChoiceCategory::Generic,
        bind_to,
        bind_unchosen: None,
        tag_partition: None,
        auto_resolve_trivial: false,
        option_branches,
    })));
    Ok(())
}

fn lower_optional_paid_declined_from_flag(
    paid_slot: BindingId,
    paid_body: Option<&[v2::Effect]>,
    declined_body: Option<&[v2::Effect]>,
    reflexive: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    ctx.last_succeeded_binding = Some(paid_slot);
    match (paid_body, declined_body) {
        (None, None) => Ok(()),
        (Some(then_effs), None) => {
            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::BoundBool(paid_slot)),
                destination: 0,
            });
            if reflexive {
                let sub_body = lower_effect_body(then_effs, ctx)?;
                acc.push(Instruction::EmitReflexiveTrigger {
                    body: Box::new(sub_body),
                });
            } else {
                ctx.inside_control_flow_depth += 1;
                let res = lower_effects_into(then_effs, acc, ctx);
                ctx.inside_control_flow_depth -= 1;
                res?;
            }
            let after_paid = acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                acc.instructions.get_mut(branch_idx)
            {
                *destination = after_paid;
            }
            Ok(())
        }
        (None, Some(else_effs)) => {
            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::Not(Box::new(
                    EngineConditionExpr::BoundBool(paid_slot),
                ))),
                destination: 0,
            });
            ctx.inside_control_flow_depth += 1;
            let res = lower_effects_into(else_effs, acc, ctx);
            ctx.inside_control_flow_depth -= 1;
            res?;
            let after_declined = acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                acc.instructions.get_mut(branch_idx)
            {
                *destination = after_declined;
            }
            Ok(())
        }
        (Some(then_effs), Some(else_effs)) => {
            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::BoundBool(paid_slot)),
                destination: 0,
            });
            if reflexive {
                let sub_body = lower_effect_body(then_effs, ctx)?;
                acc.push(Instruction::EmitReflexiveTrigger {
                    body: Box::new(sub_body),
                });
            } else {
                ctx.inside_control_flow_depth += 1;
                let res = lower_effects_into(then_effs, acc, ctx);
                ctx.inside_control_flow_depth -= 1;
                res?;
            }
            let jump_idx = acc.instructions.len();
            acc.push(Instruction::Jump { destination: 0 });
            let else_start = acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                acc.instructions.get_mut(branch_idx)
            {
                *destination = else_start;
            }
            ctx.inside_control_flow_depth += 1;
            let res = lower_effects_into(else_effs, acc, ctx);
            ctx.inside_control_flow_depth -= 1;
            res?;
            let after_all = acc.instructions.len();
            if let Some(Instruction::Jump { destination }) = acc.instructions.get_mut(jump_idx) {
                *destination = after_all;
            }
            Ok(())
        }
    }
}

// Parameters mirror `lower_optional_mana_payment` plus the paired life expression.
#[allow(clippy::too_many_arguments)]
fn lower_optional_mana_and_life_payment(
    payer: v2::PlayerRef,
    mana_cost: &v2::Cost,
    life_expr: &v2::ValueExpr,
    paid_body: Option<&[v2::Effect]>,
    declined_body: Option<&[v2::Effect]>,
    reflexive: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let (options, extra_generic) = zone_op::lower_unless_mana_cost_options(mana_cost, ctx)?;
    let payer_rp = atoms::lower_resolving_player(payer, acc, ctx)?;
    register_value_expr_player_targets(life_expr, acc, ctx)?;
    let life_amt = value::lower_value_expr(life_expr, ctx)?;
    let paid_slot = ctx.alloc_binding()?;
    acc.push(Instruction::BindEnv {
        binding: paid_slot,
        value: Box::new(ExecValue::Bool(false)),
    });
    let life_check_idx = acc.instructions.len();
    acc.push(Instruction::BranchCondition {
        condition: Box::new(EngineConditionExpr::Compare {
            left: Box::new(EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerLife(
                payer_rp,
            ))),
            op: Comparison::GreaterOrEqual,
            right: Box::new(life_amt.clone()),
        }),
        destination: 0,
    });
    if options.len() == 1 {
        let fixed = options.into_iter().next().unwrap_or_else(ManaCost::free);
        let mana_idx = acc.instructions.len();
        acc.push(Instruction::PromptChoice(Box::new(
            PromptChoiceSpec::offer_dynamic_mana_payment(
                payer_rp,
                fixed,
                extra_generic,
                mana_idx + 1,
                mana_idx + 3,
            ),
        )));
        acc.push(Instruction::AdjustLife(Box::new(AdjustLifeSpec::pay(
            PlayerSelector::Resolving(payer_rp),
            life_amt,
        ))));
        acc.push(Instruction::BindEnv {
            binding: paid_slot,
            value: Box::new(ExecValue::Bool(true)),
        });
    } else {
        let mana_paid_slot = ctx.alloc_binding()?;
        emit_hybrid_mana_payment_choice(
            payer_rp,
            options,
            extra_generic,
            mana_paid_slot,
            acc,
            ctx,
        )?;
        let pay_life_branch = acc.instructions.len();
        acc.push(Instruction::BranchCondition {
            condition: Box::new(EngineConditionExpr::BoundBool(mana_paid_slot)),
            destination: pay_life_branch + 3,
        });
        acc.push(Instruction::AdjustLife(Box::new(AdjustLifeSpec::pay(
            PlayerSelector::Resolving(payer_rp),
            life_amt,
        ))));
        acc.push(Instruction::BindEnv {
            binding: paid_slot,
            value: Box::new(ExecValue::Bool(true)),
        });
    }
    let after_cost = acc.instructions.len();
    if let Some(Instruction::BranchCondition { destination, .. }) =
        acc.instructions.get_mut(life_check_idx)
    {
        *destination = after_cost;
    }
    lower_optional_paid_declined_from_flag(paid_slot, paid_body, declined_body, reflexive, acc, ctx)
}

fn lower_optional_mana_payment(
    payer: v2::PlayerRef,
    cost: &v2::Cost,
    paid_body: Option<&[v2::Effect]>,
    declined_body: Option<&[v2::Effect]>,
    reflexive: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let (options, extra_generic) = zone_op::lower_unless_mana_cost_options(cost, ctx)?;
    let payer_rp = atoms::lower_resolving_player(payer, acc, ctx)?;

    if options.len() > 1 {
        let paid_slot = ctx.alloc_binding()?;
        emit_hybrid_mana_payment_choice(payer_rp, options, extra_generic, paid_slot, acc, ctx)?;
        return lower_optional_paid_declined_from_flag(
            paid_slot,
            paid_body,
            declined_body,
            reflexive,
            acc,
            ctx,
        );
    }

    let fixed = options.into_iter().next().unwrap_or_else(ManaCost::free);
    let paid_slot = ctx.alloc_binding()?;
    acc.push(Instruction::BindEnv {
        binding: paid_slot,
        value: Box::new(ExecValue::Bool(false)),
    });

    if paid_body.is_none() && declined_body.is_none() {
        let prompt_idx = acc.instructions.len();
        acc.push(Instruction::PromptChoice(Box::new(
            PromptChoiceSpec::offer_dynamic_mana_payment(
                payer_rp,
                fixed,
                extra_generic,
                prompt_idx + 1,
                prompt_idx + 2,
            ),
        )));
        acc.push(Instruction::BindEnv {
            binding: paid_slot,
            value: Box::new(ExecValue::Bool(true)),
        });
        ctx.last_succeeded_binding = Some(paid_slot);
        return Ok(());
    }

    let prompt_idx = acc.instructions.len();
    acc.push(Instruction::PromptChoice(Box::new(
        PromptChoiceSpec::offer_dynamic_mana_payment(
            payer_rp,
            fixed,
            extra_generic,
            prompt_idx + 1,
            0,
        ),
    )));

    let paid_start = acc.instructions.len();
    if let Some(then_effs) = paid_body {
        acc.push(Instruction::BindEnv {
            binding: paid_slot,
            value: Box::new(ExecValue::Bool(true)),
        });
        if reflexive {
            let sub_body = lower_effect_body(then_effs, ctx)?;
            acc.push(Instruction::EmitReflexiveTrigger {
                body: Box::new(sub_body),
            });
        } else {
            lower_effects_into(then_effs, acc, ctx)?;
        }
    }

    if let Some(else_effs) = declined_body {
        let jump_idx = if paid_body.is_some() {
            let idx = acc.instructions.len();
            acc.push(Instruction::Jump { destination: 0 });
            Some(idx)
        } else {
            None
        };
        let declined_start = acc.instructions.len();
        lower_effects_into(else_effs, acc, ctx)?;
        let after_all = acc.instructions.len();
        if let Some(j_idx) = jump_idx
            && let Some(Instruction::Jump { destination }) = acc.instructions.get_mut(j_idx)
        {
            *destination = after_all;
        }
        if let Some(Instruction::PromptChoice(spec)) = acc.instructions.get_mut(prompt_idx)
            && let Some((_, paid_dest, declined_dest)) = spec.as_mana_payment_mut()
        {
            *paid_dest = if paid_body.is_some() {
                paid_start
            } else {
                after_all
            };
            *declined_dest = declined_start;
        }
    } else {
        let after_paid = acc.instructions.len();
        if let Some(Instruction::PromptChoice(spec)) = acc.instructions.get_mut(prompt_idx)
            && let Some((_, paid_dest, declined_dest)) = spec.as_mana_payment_mut()
        {
            *paid_dest = paid_start;
            *declined_dest = after_paid;
        }
    }
    ctx.last_succeeded_binding = Some(paid_slot);
    Ok(())
}

fn can_record_optional_succeeded(actor: v2::PlayerRef, ctx: &LowerCtx<'_>) -> bool {
    !matches!(actor, v2::PlayerRef::AnyPlayer | v2::PlayerRef::AnyOpponent)
        && (ctx.in_loop_player
            || !matches!(
                actor,
                v2::PlayerRef::EachPlayer
                    | v2::PlayerRef::EachOpponent
                    | v2::PlayerRef::EachOtherPlayer
                    | v2::PlayerRef::EachOtherOpponent
            ))
}

fn lower_optional_with_if_previous(
    actor: v2::PlayerRef,
    body: &[v2::Effect],
    follow: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if body.is_empty() || follow.is_empty() {
        return Err(LoweringError::Unsupported("v2:optional-empty-body"));
    }
    let saved_acc = acc.clone();
    let saved_ctx = CtxFlowSnapshot::capture(ctx);
    let mut combined = Vec::with_capacity(body.len() + follow.len());
    combined.extend_from_slice(body);
    combined.extend_from_slice(follow);
    let record_succeeded = can_record_optional_succeeded(actor, ctx);
    match lower_optional_core(actor, &combined, record_succeeded, false, acc, ctx) {
        Ok(()) => Ok(()),
        Err(LoweringError::Unsupported("v2:optional-nested-control-flow")) => {
            *acc = saved_acc;
            saved_ctx.restore(ctx);

            let prev_succeeded = ctx.last_succeeded_binding;
            lower_optional_core(actor, body, true, true, acc, ctx)?;
            let ok_slot = if ctx.last_succeeded_binding != prev_succeeded
                && let Some(existing) = ctx.last_succeeded_binding
            {
                existing
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:optional-nested-control-flow",
                ));
            };

            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::BoundBool(ok_slot)),
                destination: 0,
            });
            ctx.inside_control_flow_depth += 1;
            let follow_res = lower_effects_into(follow, acc, ctx);
            ctx.inside_control_flow_depth -= 1;
            follow_res?;
            let after_follow = acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                acc.instructions.get_mut(branch_idx)
            {
                *destination = after_follow;
            }
            Ok(())
        }
        Err(err) => Err(err),
    }
}

fn lower_optional_with_reflexive(
    actor: v2::PlayerRef,
    body: &[v2::Effect],
    follow: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if body.is_empty() || follow.is_empty() {
        return Err(LoweringError::Unsupported("v2:optional-empty-body"));
    }
    let prev_succeeded = ctx.last_succeeded_binding;
    let prev_exact = ctx.exact_remove_counters;
    ctx.exact_remove_counters = true;
    let opt_res = lower_optional_core(actor, body, true, true, acc, ctx);
    ctx.exact_remove_counters = prev_exact;
    opt_res?;
    let ok_slot = if ctx.last_succeeded_binding != prev_succeeded
        && let Some(existing) = ctx.last_succeeded_binding
    {
        existing
    } else {
        return Err(LoweringError::Unsupported(
            "v2:optional-reflexive-untracked",
        ));
    };

    let sub_body = lower_effect_body(follow, ctx)?;
    let after_emit = acc.instructions.len() + 2;
    acc.push(Instruction::BranchCondition {
        condition: Box::new(EngineConditionExpr::BoundBool(ok_slot)),
        destination: after_emit,
    });
    acc.push(Instruction::EmitReflexiveTrigger {
        body: Box::new(sub_body),
    });
    Ok(())
}

fn validate_optional_slice(slice: &[Instruction]) -> LowerResult<()> {
    for (idx, ins) in slice.iter().enumerate() {
        if matches!(
            ins,
            Instruction::BranchCondition { .. }
                | Instruction::Jump { .. }
                | Instruction::OptionalSequence { .. }
        ) {
            return Err(LoweringError::Unsupported(
                "v2:optional-nested-control-flow",
            ));
        }
        if idx > 0
            && let Instruction::PromptChoice(spec) = ins
            && spec.as_mana_payment().is_some()
        {
            return Err(LoweringError::Unsupported(
                "v2:optional-nested-control-flow",
            ));
        }
    }
    if let Some(Instruction::PromptChoice(spec)) = slice.first()
        && spec.as_mana_payment().is_some()
        && slice.len() < 2
    {
        return Err(LoweringError::Unsupported(
            "v2:optional-nested-control-flow",
        ));
    }
    Ok(())
}

fn maybe_preinit_optional_unchosen(
    acc: &mut BodyAcc,
    opt_idx: usize,
    prior_moved: Option<BindingId>,
    prior_unchosen: Option<BindingId>,
    ctx: &LowerCtx<'_>,
) {
    if let (Some(src), Some(uid)) = (prior_moved, ctx.last_unchosen_binding)
        && Some(uid) != prior_unchosen
    {
        let mut init_spec = ZoneOpSpec::move_all(ObjectQuery::Bound(src), EngineZoneDest::None);
        init_spec.bind_moved = Some(uid);
        for ins in &mut acc.instructions {
            ins.shift_jumps(1, opt_idx);
        }
        acc.instructions
            .insert(opt_idx, Instruction::ZoneOp(Box::new(init_spec)));
    }
}

/// Lower a sequence of `v2::Effect` instructions into a standalone [`ExecutableBody`].
pub(crate) fn lower_effect_body(
    effects: &[v2::Effect],
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ExecutableBody> {
    if effects.is_empty() {
        return Err(LoweringError::Unsupported("v2:empty-effect-body"));
    }
    let constraints_guard = MultiTargetConstraintsGuard::enter();
    let mut acc = BodyAcc::new();
    lower_effects_into(effects, &mut acc, ctx)?;
    let mut body = acc.into_body()?;
    let (differ_ctrl, share_type) = constraints_guard.take();
    if differ_ctrl {
        body = body.with_targets_must_differ_in_controller();
    }
    if share_type {
        body = body.with_targets_must_share_card_type();
    }
    Ok(body)
}

fn sync_ctx_target_flags(acc: &BodyAcc, ctx: &mut LowerCtx<'_>) {
    ctx.has_object_target = acc.target_set && atoms::target_is_object_like(&acc.target);
    ctx.has_spell_target = acc.target_set && atoms::target_is_spell_like(&acc.target);
}

#[derive(Clone)]
pub(crate) struct CtxFlowSnapshot {
    next_binding_slot: u16,
    has_object_target: bool,
    has_spell_target: bool,
    last_moved_binding: Option<BindingId>,
    last_unchosen_binding: Option<BindingId>,
    last_succeeded_binding: Option<BindingId>,
    self_antecedent: bool,
    attached_host_antecedent: bool,
    delayed_tag_key: Option<(TagKey, Option<spellwake_engine::toolbox::QueryZone>)>,
    last_damage_was_self: bool,
    last_amassed_army: bool,
    last_energy_paid: bool,
    last_prevented_damage: bool,
    last_player_target: Option<ResolvingPlayer>,
    bindings: crate::v2_lowering::ctx::BindingEnv,
}

impl CtxFlowSnapshot {
    pub(crate) fn capture(ctx: &LowerCtx<'_>) -> Self {
        Self {
            next_binding_slot: ctx.next_binding_slot,
            has_object_target: ctx.has_object_target,
            has_spell_target: ctx.has_spell_target,
            last_moved_binding: ctx.last_moved_binding,
            last_unchosen_binding: ctx.last_unchosen_binding,
            last_succeeded_binding: ctx.last_succeeded_binding,
            self_antecedent: ctx.self_antecedent,
            attached_host_antecedent: ctx.attached_host_antecedent,
            delayed_tag_key: ctx.delayed_tag_key.clone(),
            last_damage_was_self: ctx.last_damage_was_self,
            last_amassed_army: ctx.last_amassed_army,
            last_energy_paid: ctx.last_energy_paid,
            last_prevented_damage: ctx.last_prevented_damage,
            last_player_target: ctx.last_player_target,
            bindings: ctx.bindings.clone(),
        }
    }

    pub(crate) fn restore(&self, ctx: &mut LowerCtx<'_>) {
        ctx.next_binding_slot = self.next_binding_slot;
        ctx.has_object_target = self.has_object_target;
        ctx.has_spell_target = self.has_spell_target;
        ctx.last_moved_binding = self.last_moved_binding;
        ctx.last_unchosen_binding = self.last_unchosen_binding;
        ctx.last_succeeded_binding = self.last_succeeded_binding;
        ctx.self_antecedent = self.self_antecedent;
        ctx.attached_host_antecedent = self.attached_host_antecedent;
        ctx.delayed_tag_key = self.delayed_tag_key.clone();
        ctx.last_damage_was_self = self.last_damage_was_self;
        ctx.last_amassed_army = self.last_amassed_army;
        ctx.last_energy_paid = self.last_energy_paid;
        ctx.last_prevented_damage = self.last_prevented_damage;
        ctx.last_player_target = self.last_player_target;
        ctx.bindings = self.bindings.clone();
    }
}

fn splice_untargeted_instructions(acc: &mut BodyAcc, mut incoming: Vec<Instruction>) {
    let offset = acc.instructions.len();
    if offset > 0 {
        let delta = isize::try_from(offset).unwrap_or(isize::MAX);
        for ins in &mut incoming {
            ins.shift_jumps(delta, 0);
        }
    }
    acc.instructions.extend(incoming);
}

fn lower_one_effect(
    eff: &v2::Effect,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match eff {
        v2::Effect::ZoneOp {
            actor,
            op,
            subject,
            from,
            to,
            modifiers,
            except,
            count,
        } => {
            if matches!(subject, v2::SubjectRef::SelfObject) {
                ctx.self_antecedent = true;
            } else if subject_is_attached_host(subject) {
                ctx.attached_host_antecedent = true;
            }
            zone_op::lower_zone_op(
                *actor,
                op,
                subject,
                from,
                to.as_ref(),
                modifiers,
                except.as_deref(),
                count.as_ref(),
                acc,
                ctx,
            )
        }
        v2::Effect::DealDamage {
            source,
            target,
            amount,
            divided_by,
        } => {
            lower_deal_damage(source, target, amount, *divided_by, acc, ctx)?;
            ctx.has_prior_damage = true;
            Ok(())
        }
        v2::Effect::PreventDamage {
            amount,
            combat_only,
            source,
            target,
            duration,
        } => {
            lower_prevent_damage(
                amount.as_ref(),
                *combat_only,
                source.as_ref(),
                target.as_ref(),
                duration,
                acc,
                ctx,
            )?;
            ctx.last_prevented_damage = true;
            Ok(())
        }
        v2::Effect::AdjustLife { player, amount, op } => {
            lower_adjust_life(*player, amount, *op, acc, ctx)
        }
        v2::Effect::MutateObject {
            subject,
            mutation: obj_mut,
            duration,
        } => {
            if ctx.in_loop_object.is_none()
                && acc.target_set
                && atoms::target_is_object_like(&acc.target)
            {
                let multi_target =
                    acc.target_bounds.is_some() || acc.x_target_count || acc.up_to_x_target_count;
                if let Some(attached_subj) =
                    zone_op::rewrite_attached_subject_for_loop(subject, !multi_target)
                {
                    let inner = v2::Effect::MutateObject {
                        subject: attached_subj,
                        mutation: obj_mut.clone(),
                        duration: duration.clone(),
                    };
                    return lower_for_each_over_query_clean_attached(
                        ObjectQuery::Targets,
                        std::slice::from_ref(&inner),
                        acc,
                        ctx,
                    );
                }
            }
            if ctx.in_loop_object.is_none()
                && matches!(
                    subject,
                    v2::SubjectRef::Each(_) | v2::SubjectRef::All(_) | v2::SubjectRef::Group(_)
                )
                && (object_mutation_references_attached_anaphora(obj_mut)
                    || matches!(
                        obj_mut,
                        v2::ObjectMutation::PutCounters {
                            count: v2::ValueExpr::ObjectStat { subject: amt_subj, .. },
                            ..
                        } if matches!(
                            amt_subj.as_ref(),
                            v2::SubjectRef::Anaphora(
                                v2::AnaphoraRef::It
                                    | v2::AnaphoraRef::ThatCreature
                                    | v2::AnaphoraRef::ThatPermanent
                                    | v2::AnaphoraRef::ThatObject
                            )
                        )
                    ))
            {
                let host_q = atoms::lower_subject_to_query(subject, acc, ctx)?;
                let inner = v2::Effect::MutateObject {
                    subject: v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                    mutation: rewrite_attached_anaphora_in_object_mutation(obj_mut),
                    duration: duration.clone(),
                };
                return lower_for_each_over_query_clean_attached(
                    host_q,
                    std::slice::from_ref(&inner),
                    acc,
                    ctx,
                );
            }
            if try_lower_player_object_mutation(subject, obj_mut, duration, acc, ctx)? {
                return Ok(());
            }
            if try_lower_mutate_of_chosen_player(subject, obj_mut, duration, acc, ctx)? {
                return Ok(());
            }
            if let Some(normalized) = normalize_double_pt_mutation(subject, obj_mut) {
                lower_object_mutation_clean_grant_ctx(subject, &normalized, duration, acc, ctx)
            } else {
                lower_object_mutation_clean_grant_ctx(subject, obj_mut, duration, acc, ctx)
            }
        }
        v2::Effect::MutatePlayer {
            mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::RepeatProcessOnce),
            ..
        } => {
            if let Some(slot) = current_repeat_continue_slot() {
                acc.push(Instruction::BindEnv {
                    binding: slot,
                    value: Box::new(ExecValue::Bool(true)),
                });
                Ok(())
            } else {
                Err(LoweringError::Unsupported(
                    "v2:player-action-repeat-process-once",
                ))
            }
        }
        v2::Effect::MutatePlayer {
            player,
            mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::KeepManaAcrossSteps),
            duration: dur @ (v2::Duration::UntilEndOfTurn | v2::Duration::UntilEndOfCombat),
        } => {
            if wrap_recent_add_mana_retained(
                *player,
                *dur == v2::Duration::UntilEndOfCombat,
                acc,
                ctx,
            )? {
                Ok(())
            } else {
                Err(LoweringError::Unsupported(
                    "v2:player-action-keep-mana-across-steps",
                ))
            }
        }
        v2::Effect::MutatePlayer {
            player,
            mutation:
                v2::PlayerMutation::PayCost(cost @ (v2::Cost::Mana(_) | v2::Cost::ScaledMana { .. })),
            duration,
        } if matches!(duration, v2::Duration::Instant | v2::Duration::Permanent)
            && !is_energy_only_mana_cost(cost) =>
        {
            lower_optional_mana_payment(*player, cost, None, None, false, acc, ctx)
        }
        v2::Effect::MutatePlayer {
            mutation:
                v2::PlayerMutation::ScaledAction {
                    kind: v2::ScaledPlayerAction::Connive,
                    ..
                },
            ..
        } if ctx.is_spell_body => Err(LoweringError::Unsupported(
            "v2:spell-connive-missing-target",
        )),
        v2::Effect::MutatePlayer {
            player,
            mutation: player_mut,
            duration,
        } => {
            mutation::lower_player_mutation(*player, player_mut, duration, acc, ctx)?;
            if matches!(
                player_mut,
                v2::PlayerMutation::Action(v2::PlayerActionKind::ManifestDread)
            ) {
                let moved_slot = ctx.alloc_binding()?;
                let mut bind_spec =
                    ZoneOpSpec::move_all(ObjectQuery::LastMoved, EngineZoneDest::None);
                bind_spec.bind_moved = Some(moved_slot);
                acc.push(Instruction::ZoneOp(Box::new(bind_spec)));
                ctx.last_moved_binding = Some(moved_slot);
            }
            Ok(())
        }
        v2::Effect::CreateToken {
            controller,
            count,
            spec,
            modifiers,
        } => {
            let prev_len = acc.instructions.len();
            token::lower_token_creation(*controller, count, spec, modifiers, acc, ctx)?;
            normalize_create_aura_attached_host(acc, prev_len);
            Ok(())
        }
        v2::Effect::CopyObject {
            actor,
            subject,
            count,
            modifiers,
            exceptions,
        } => {
            let that_spell = v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatSpell);
            let effective_subject = if ctx.in_trigger
                && ctx.trigger_is_spell_cast
                && matches!(subject, v2::SubjectRef::SelfObject)
            {
                &that_spell
            } else {
                subject
            };
            token::lower_copy_object(
                *actor,
                effective_subject,
                count,
                modifiers,
                exceptions,
                acc,
                ctx,
            )
        }
        v2::Effect::ApplyContinuous { effect, duration } => {
            if let v2::StaticAbility::PlayerRestriction {
                player,
                restriction,
                condition: Some(cond),
            } = effect.as_ref()
            {
                let uncond = v2::Effect::ApplyContinuous {
                    effect: Box::new(v2::StaticAbility::PlayerRestriction {
                        player: *player,
                        restriction: *restriction,
                        condition: None,
                    }),
                    duration: duration.clone(),
                };
                return lower_branch_condition(cond, &[uncond], &[], acc, ctx);
            }
            if let v2::StaticAbility::CantCastSpellsMatching {
                player,
                filter,
                condition: Some(cond),
            } = effect.as_ref()
            {
                let uncond = v2::Effect::ApplyContinuous {
                    effect: Box::new(v2::StaticAbility::CantCastSpellsMatching {
                        player: *player,
                        filter: filter.clone(),
                        condition: None,
                    }),
                    duration: duration.clone(),
                };
                return lower_branch_condition(cond, &[uncond], &[], acc, ctx);
            }
            if let v2::StaticAbility::LevelStructure(v2::LevelMarker::ClassLevel(lvl)) =
                effect.as_ref()
                && *lvl >= 2
            {
                acc.push(Instruction::MutateObject(Box::new(
                    MutateObjectSpec::advance_class_level(*lvl),
                )));
                return Ok(());
            }
            if matches!(
                effect.as_ref(),
                v2::StaticAbility::SubjectRule {
                    subject: v2::SubjectRef::SelfObject,
                    ..
                }
            ) {
                ctx.self_antecedent = true;
            }
            if *duration == v2::Duration::Instant
                && try_lower_instant_zone_cast_permission(effect, acc, ctx)?
            {
                return Ok(());
            }
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            if try_lower_temp_library_top_play(effect, dur.clone(), acc, ctx)? {
                return Ok(());
            }
            static_ability::lower_temporary_static(effect, dur, acc, ctx)?;
            Ok(())
        }
        v2::Effect::ApplyReplacement {
            replacement: repl,
            duration,
        } => {
            let dur =
                if *duration == v2::Duration::Instant && is_graveyard_to_exile_replacement(repl) {
                    ResolvedDuration::UntilEndOfTurn
                } else {
                    atoms::lower_duration_with_ctx(duration, ctx)?
                };
            let is_zero_redirect = matches!(
                repl.as_ref(),
                v2::Replacement::DamageRule(v2::DamageReplacement::RedirectNext { amount, .. })
                    if value::lower_value_const(amount) == Some(0)
            );
            let prev_len = acc.instructions.len();
            if let v2::Replacement::DamageRule(v2::DamageReplacement::RedirectNext {
                amount,
                from:
                    from @ v2::SubjectRef::TargetObject {
                        filter: f1,
                        count: v2::TargetCount::Exact(1),
                        another: false,
                    },
                to:
                    v2::SubjectRef::TargetObject {
                        filter: f2,
                        count: v2::TargetCount::Exact(1),
                        another: true,
                    },
            }) = repl.as_ref()
                && f1 != f2
                && (f2.flags.0 & v2::FilterFlags::EXCLUDE_SELF.0) != 0
            {
                let mut f2_clean = (**f2).clone();
                f2_clean.flags.0 &= !v2::FilterFlags::EXCLUDE_SELF.0;
                if f2_clean == **f1 {
                    let normalized =
                        v2::Replacement::DamageRule(v2::DamageReplacement::RedirectNext {
                            amount: amount.clone(),
                            from: from.clone(),
                            to: v2::SubjectRef::TargetObject {
                                filter: Box::new(f2_clean),
                                count: v2::TargetCount::Exact(1),
                                another: true,
                            },
                        });
                    replacement::lower_temporary_replacement(&normalized, dur, acc, ctx)?;
                } else {
                    replacement::lower_temporary_replacement(repl, dur, acc, ctx)?;
                }
            } else {
                replacement::lower_temporary_replacement(repl, dur, acc, ctx)?;
            }
            if is_zero_redirect {
                for ins in &mut acc.instructions[prev_len..] {
                    if let Instruction::ApplyContinuous(spec) = ins
                        && let ContinuousPayload::TemporaryRule(rule) = &mut spec.payload
                        && let TemporaryRuleKind::RedirectNextDamage { amount, .. } = rule.as_mut()
                    {
                        *amount = None;
                    }
                }
            }
            rewrite_last_moved_exile_replacement(repl, acc, prev_len, ctx)?;
            Ok(())
        }
        v2::Effect::PromptChoice { chooser, kind } => lower_prompt_choice(*chooser, kind, acc, ctx),
        v2::Effect::Optional { actor, body } => lower_optional(*actor, body, acc, ctx),
        v2::Effect::BranchCondition {
            condition: cond,
            then_body,
            else_body,
        } => lower_branch_condition(cond, then_body, else_body, acc, ctx),
        v2::Effect::IfPrevious { succeeded, body } => lower_if_previous(*succeeded, body, acc, ctx),
        v2::Effect::ReflexiveTrigger(body) => lower_reflexive_trigger(body, acc, ctx),
        v2::Effect::ReplacePrevious(_) => {
            Err(LoweringError::Unsupported("v2:effect-replace-previous"))
        }
        v2::Effect::Unless {
            body,
            payer,
            cost,
            condition: cond,
        } => lower_unless(body, *payer, cost.as_ref(), cond.as_ref(), acc, ctx),
        v2::Effect::UnlessEffect { body, unless } => lower_unless_effect(body, unless, acc, ctx),
        v2::Effect::ForEach { over, body } => lower_for_each(over, body, acc, ctx),
        v2::Effect::BindVariable { var, expr, body } => {
            lower_bind_variable(*var, expr, body, acc, ctx)
        }
        v2::Effect::DelayedTrigger { trigger: dt, body } => {
            lower_delayed_trigger(dt, body, None, acc, ctx)
        }
        v2::Effect::ScopedDuration { duration, body } => {
            lower_scoped_duration(duration, body, acc, ctx)
        }
        v2::Effect::StartingWith { player, body } => lower_starting_with(*player, body, acc, ctx),
        v2::Effect::ExchangeControl { subject } => lower_exchange_control(subject, acc, ctx),
        v2::Effect::Restriction(_) => {
            Err(LoweringError::Unsupported("v2:effect-inline-restriction"))
        }
        v2::Effect::Meld => Err(LoweringError::Unsupported("v2:effect:meld")),
        v2::Effect::SameIsTrueFor { .. } => {
            Err(LoweringError::Unsupported("v2:effect:same-is-true-for"))
        }
        v2::Effect::LicidAttach { end_cost } => {
            let v2::Cost::Mana(mc) = end_cost else {
                return Err(LoweringError::Unsupported("v2:effect:licid-attach"));
            };
            let (mana_cost, x_count, hybrids) = atoms::lower_mana_cost(mc)?;
            if x_count != 0 || !hybrids.is_empty() {
                return Err(LoweringError::Unsupported("v2:effect:licid-attach"));
            }
            acc.register_target(BodyTarget::SINGLE_CREATURE, v2::TargetCount::Exact(1))?;
            ctx.has_object_target = true;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Targets,
                EngineObjectMutation::Attach(AttachOp::Licid {
                    end_cost: mana_cost,
                }),
            ))));
            Ok(())
        }
        v2::Effect::Vote {
            voter,
            secret,
            domain,
        } => {
            let voters = lower_player_selector(*voter, acc, ctx)?;
            match domain {
                v2::VoteDomain::NamedChoices(options) if options.len() >= 2 => {
                    ctx.vote_option_labels = options.clone();
                    acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                        voters,
                        EnginePlayerMutation::Vote {
                            options: options.clone(),
                            secret: *secret,
                        },
                    ))));
                    Ok(())
                }
                v2::VoteDomain::Player { .. }
                | v2::VoteDomain::Object(_)
                | v2::VoteDomain::Colors(_)
                | v2::VoteDomain::NamedChoices(_)
                | v2::VoteDomain::ObjectOrPlayer(_) => {
                    Err(LoweringError::Unsupported("v2:effect-vote-domain"))
                }
            }
        }
        v2::Effect::ActivateLoyaltyTwiceThisTurn {
            subject,
            additional,
        } => {
            if subject.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:effect-activate-loyalty-twice-scoped-subject",
                ));
            }
            if *additional {
                for _ in 0..2 {
                    acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                        PlayerSelector::Resolving(ResolvingPlayer::Controller),
                        EnginePlayerMutation::TurnFlow(TurnFlowOp::AdditionalLoyaltyActivation),
                    ))));
                }
            } else {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::temporary_static(StaticContinuousAbility::Modifier {
                            id: ctx.alloc_static_id(),
                            rule: StaticModifierRule::TwiceLoyaltyPerTurn,
                        }),
                        ResolvedDuration::UntilEndOfTurn,
                    ),
                )));
            }
            Ok(())
        }
        v2::Effect::EntersTappedAndAttacking {
            actor,
            subject,
            from,
            to,
            defending,
            or_planeswalker_or_battle: _,
            modifiers,
            except,
            count,
        } => {
            let defending_sel = defending
                .map(|p| lower_player_selector(p, acc, ctx))
                .transpose()?;
            let mut mods = modifiers.clone();
            mods.tapped = true;
            mods.attacking = true;
            let start = acc.instructions.len();
            zone_op::lower_zone_op(
                *actor,
                &v2::ZoneOpKind::Move,
                subject,
                from,
                Some(to),
                &mods,
                except.as_deref(),
                count.as_ref(),
                acc,
                ctx,
            )?;
            if let Some(def_sel) = defending_sel {
                for instr in &mut acc.instructions[start..] {
                    if let Instruction::ZoneOp(spec) = instr {
                        spec.attacking_defender = Some(def_sel.clone());
                    }
                }
            }
            Ok(())
        }
        v2::Effect::PutCardUnderLibraryTop {
            actor,
            subject,
            from,
            owner,
            depth,
            count,
        } => {
            if let Some(k) = value::lower_value_const(depth) {
                let library_position = if k < 0 {
                    return Err(LoweringError::Unsupported(
                        "v2:effect-put-card-under-library-top-depth",
                    ));
                } else if k == 0 {
                    v2::LibraryPosition::Top
                } else {
                    let one_based = k.checked_add(1).and_then(|v| u16::try_from(v).ok()).ok_or(
                        LoweringError::Unsupported("v2:effect-put-card-under-library-top-depth"),
                    )?;
                    v2::LibraryPosition::FromTop(one_based)
                };
                let dest = v2::ZoneDest {
                    owner: *owner,
                    zone: v2::ZoneKind::Library,
                    library_position: Some(library_position),
                    library_order: None,
                    under_control: None,
                };
                zone_op::lower_zone_op(
                    *actor,
                    &v2::ZoneOpKind::Move,
                    subject,
                    from,
                    Some(&dest),
                    &v2::EntryModifiers::default(),
                    None,
                    count.as_ref(),
                    acc,
                    ctx,
                )
            } else {
                register_value_expr_player_targets(depth, acc, ctx)?;
                let depth_expr = value::lower_value_expr(depth, ctx)?;
                let one_based_depth = EngineValueExpr::Add(
                    Box::new(depth_expr),
                    Box::new(EngineValueExpr::literal(1)),
                );
                let dest = v2::ZoneDest {
                    owner: *owner,
                    zone: v2::ZoneKind::Library,
                    library_position: Some(v2::LibraryPosition::FromTop(1)),
                    library_order: None,
                    under_control: None,
                };
                let prev_len = acc.instructions.len();
                zone_op::lower_zone_op(
                    *actor,
                    &v2::ZoneOpKind::Move,
                    subject,
                    from,
                    Some(&dest),
                    &v2::EntryModifiers::default(),
                    None,
                    count.as_ref(),
                    acc,
                    ctx,
                )?;
                let mut patched = false;
                for ins in &mut acc.instructions[prev_len..] {
                    if let Instruction::ZoneOp(spec) = ins
                        && let EngineZoneDest::Library {
                            position: LibraryOrderPos::NthFromTop(pos),
                        } = &mut spec.destination
                    {
                        **pos = one_based_depth.clone();
                        patched = true;
                    }
                }
                if !patched {
                    return Err(LoweringError::Unsupported(
                        "v2:effect-put-card-under-library-top-dynamic",
                    ));
                }
                Ok(())
            }
        }
        v2::Effect::DefineVariable { var, expr } => {
            if *var != v2::VarName::X {
                return Err(LoweringError::Unsupported(
                    "v2:effect-define-variable-non-x",
                ));
            }
            register_value_expr_player_targets(expr, acc, ctx)?;
            let lowered = value::lower_value_expr(expr, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::bind_resolution_x(lowered),
            )));
            Ok(())
        }
        v2::Effect::RepeatProcess {
            until: None,
            count: None,
            any_number: false,
            for_filters,
        } if for_filters.is_empty() => {
            if let Some(slot) = current_repeat_continue_slot() {
                acc.push(Instruction::BindEnv {
                    binding: slot,
                    value: Box::new(ExecValue::Bool(true)),
                });
                Ok(())
            } else {
                Err(LoweringError::Unsupported("v2:effect-repeat-process"))
            }
        }
        v2::Effect::RepeatProcess { .. } => {
            Err(LoweringError::Unsupported("v2:effect-repeat-process"))
        }
        v2::Effect::FriendOrFoe {
            friend_body,
            foe_body,
        } => {
            if ctx.in_loop_player || friend_body.is_empty() || foe_body.is_empty() {
                return Err(LoweringError::Unsupported("v2:effect-friend-or-foe"));
            }
            let prev_loop = ctx.in_loop_player;
            ctx.in_loop_player = true;
            let loop_res = (|| -> LowerResult<ExecutableBody> {
                let mut sub_acc = BodyAcc::new();
                lower_prompt_choice(
                    v2::PlayerRef::You,
                    &v2::ChoiceKind::ChooseBranch(vec![friend_body.clone(), foe_body.clone()]),
                    &mut sub_acc,
                    ctx,
                )?;
                sub_acc.into_body()
            })();
            ctx.in_loop_player = prev_loop;
            let body = loop_res?;
            acc.push(Instruction::ForEachPlayerQuery {
                selector: Box::new(PlayerSelector::Group(AffectedPlayers::EachPlayer)),
                bind_player: BindingId::LOOP_PLAYER,
                body: Box::new(body),
            });
            Ok(())
        }
        v2::Effect::SecretlyChoose { chooser, kind, .. } => {
            let prev_len = acc.instructions.len();
            lower_prompt_choice(*chooser, kind, acc, ctx)?;
            mark_prompts_secret(&mut acc.instructions[prev_len..]);
            Ok(())
        }
        v2::Effect::Guess { .. } => Err(LoweringError::Unsupported("v2:effect-guess")),
        v2::Effect::ExchangeStat { .. } => {
            Err(LoweringError::Unsupported("v2:effect-exchange-stat"))
        }
        v2::Effect::ExchangeTextBox { .. } => {
            Err(LoweringError::Unsupported("v2:effect-exchange-text-box"))
        }
        v2::Effect::RestartGame { .. } => Err(LoweringError::Unsupported("v2:effect-restart-game")),
        v2::Effect::AdditionalStep {
            player,
            step,
            is_beginning_phase,
            count,
        } => {
            let ps = match player {
                Some(p) => lower_player_selector(*p, acc, ctx)?,
                None => PlayerSelector::Resolving(ResolvingPlayer::Controller),
            };
            let engine_step = if *is_beginning_phase {
                spellwake_engine::turn::Step::Untap
            } else {
                atoms::lower_step(*step)?
            };
            let count_expr = value::lower_value_expr(count, ctx)?;
            let after_phase = *is_beginning_phase || ctx.trigger_damage_event.is_some();
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::TurnFlow(TurnFlowOp::AdditionalStep {
                    step: engine_step,
                    is_beginning_phase: *is_beginning_phase,
                    after_phase,
                    count: count_expr,
                }),
            ))));
            Ok(())
        }
        v2::Effect::CopyForEachOther {
            subject: _,
            filter: target_filter,
            include_players,
        } => {
            let copy_target = if ctx.has_object_target || acc.target_set {
                spellwake_engine::program::StackCopyTarget::TargetSpellOrAbility
            } else {
                spellwake_engine::program::StackCopyTarget::TriggeringSpell
            };
            let mut cleaned_filter = target_filter.clone();
            cleaned_filter.predicates.retain(|p| {
                !matches!(
                    p,
                    v2::FilterPredicate::CouldBeTargetedBy(_) | v2::FilterPredicate::CouldTarget(_)
                )
            });
            let engine_filter = filter::lower_object_filter(&cleaned_filter, ctx)?;
            let copy_controller = if !acc.target_set && ctx.last_player_target.is_some() {
                ctx.last_player_target.map(PlayerSelector::Resolving)
            } else {
                None
            };
            acc.push(Instruction::StackOp(Box::new(StackOpSpec {
                target: StackTargetSelector::CopyTarget(copy_target),
                op: StackOpKind::CopyForEachOther {
                    filter: Box::new(engine_filter),
                    include_players: *include_players,
                    copy_controller,
                },
            })));
            Ok(())
        }
        v2::Effect::OnlyFilterCanAttack { .. } => Err(LoweringError::Unsupported(
            "v2:effect-only-filter-can-attack",
        )),
        v2::Effect::AbilityCounterCap { .. } => {
            Err(LoweringError::Unsupported("v2:effect-ability-counter-cap"))
        }
        v2::Effect::RollDieAdd {
            player,
            sides,
            count,
            add,
        } => {
            let Some(nz) = std::num::NonZeroU16::new(u16::from(*sides)) else {
                return Err(LoweringError::Unsupported("v2:effect-roll-die-add"));
            };
            let ps = lower_player_selector(*player, acc, ctx)?;
            let count_expr = value::lower_value_expr(count, ctx)?;
            let bonus_expr = value::lower_value_expr(add, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::RandomEvent(
                    spellwake_engine::toolbox::RandomEventOp::RollDie {
                        sides: nz,
                        count: count_expr,
                        mode: spellwake_engine::program::DieRollMode::Sum,
                        bonus: Some(bonus_expr),
                        bands: Vec::new(),
                    },
                ),
            ))));
            Ok(())
        }
        v2::Effect::RollPriorDie { .. } => {
            Err(LoweringError::Unsupported("v2:effect-roll-prior-die"))
        }
        v2::Effect::EntersBlocking { .. } => {
            Err(LoweringError::Unsupported("v2:effect-enters-blocking"))
        }
        v2::Effect::EntersFlipped { .. } => {
            Err(LoweringError::Unsupported("v2:effect-enters-flipped"))
        }
        v2::Effect::GainControlOfChosenPermanent { .. } => Err(LoweringError::Unsupported(
            "v2:effect-gain-control-of-chosen-permanent",
        )),
        v2::Effect::RepeatAsManyTimesAsYouChoose { .. } => Err(LoweringError::Unsupported(
            "v2:effect-repeat-as-many-times-as-you-choose",
        )),
        v2::Effect::ExileAllButBottom {
            player,
            keep_count,
            face_down,
        } => zone_op::lower_exile_all_but_bottom(*player, keep_count, *face_down, acc, ctx),
        v2::Effect::ExileTopUntilCondition { .. } => Err(LoweringError::Unsupported(
            "v2:effect-exile-top-until-condition",
        )),
        v2::Effect::PreventUpToDamage { .. } => {
            Err(LoweringError::Unsupported("v2:effect-prevent-up-to-damage"))
        }
        v2::Effect::NextTimeReplacement {
            player,
            event,
            instead,
            duration,
        } => lower_next_time_replacement(*player, event, instead, duration, acc, ctx),
        v2::Effect::NoteStatOnZoneChange { .. } => Err(LoweringError::Unsupported(
            "v2:effect-note-stat-on-zone-change",
        )),
        v2::Effect::FightDifferentTargets { .. } => Err(LoweringError::Unsupported(
            "v2:effect-fight-different-targets",
        )),
        v2::Effect::ChangeAttackTargetTo { .. } => Err(LoweringError::Unsupported(
            "v2:effect-change-attack-target-to",
        )),
        v2::Effect::CostReducedBy { .. } => Err(LoweringError::Unsupported(
            "v2:effect-inline-cost-reduced-by",
        )),
        v2::Effect::ControlPlayerNextTurn {
            controller,
            target,
            turn_owner: _,
        } => {
            let target_sel = lower_player_selector(*target, acc, ctx)?;
            let ctrl_sel = lower_player_selector(*controller, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                target_sel,
                EnginePlayerMutation::TurnFlow(TurnFlowOp::ControlPlayerTurn {
                    controller: ctrl_sel,
                    scope: spellwake_engine::toolbox::TurnControlScope::NextTurn,
                }),
            ))));
            Ok(())
        }
        v2::Effect::DiscardAnyTimeAsInstant { .. } => Err(LoweringError::Unsupported(
            "v2:effect-discard-any-time-as-instant",
        )),
        v2::Effect::TapFilterForMana { .. } => {
            Err(LoweringError::Unsupported("v2:effect-tap-filter-for-mana"))
        }
        v2::Effect::ReorderGraveyard {
            actor,
            graveyard,
            at_random,
        } => zone_op::lower_reorder_graveyard(*actor, graveyard, *at_random, acc, ctx),
        v2::Effect::ChooseBlockersRule { .. } => {
            Err(LoweringError::Unsupported("v2:effect-choose-blockers-rule"))
        }
        v2::Effect::HasNoEffect(_) => Err(LoweringError::Unsupported("v2:effect-has-no-effect")),
        v2::Effect::IfDidntPay { .. } => Err(LoweringError::Unsupported("v2:effect-if-didnt-pay")),
        v2::Effect::BiddingAction(_) => Err(LoweringError::Unsupported("v2:effect-bidding-action")),
        v2::Effect::RestrictionNote(_) => Err(LoweringError::Unsupported(
            "v2:stage4c:effect-restriction-note",
        )),
        v2::Effect::ActivateLimitByValue { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:effect-activate-limit-by-value",
        )),
        v2::Effect::ExileOrRevealUntil {
            actor,
            target_player,
            reveal_only,
            until_filter,
            until_count,
            or_total_cards,
            until_total_mv,
        } => zone_op::lower_exile_or_reveal_until(
            *actor,
            *target_player,
            *reveal_only,
            until_filter.as_deref(),
            until_count.as_ref(),
            or_total_cards.as_ref(),
            until_total_mv.as_ref(),
            acc,
            ctx,
        ),
        v2::Effect::SimultaneousZoneSwap { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:effect-simultaneous-zone-swap",
        )),
        v2::Effect::PutAndAttachMany { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:effect-put-and-attach-many",
        )),
        v2::Effect::ActivateLoyaltyMoreTimesThisTurn { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:effect-activate-loyalty-more-times-this-turn",
        )),
        v2::Effect::RepeatProcessExceptCantChoose { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:effect-repeat-process-except-cant-choose",
        )),
        v2::Effect::BeforePriorFight(_) => Err(LoweringError::Unsupported(
            "v2:stage4c:effect-before-prior-fight",
        )),
        v2::Effect::ExileFromLibraryPosition {
            actor,
            zone,
            position,
            count,
        } => zone_op::lower_exile_from_library_position(*actor, zone, *position, count, acc, ctx),
        v2::Effect::DivideBlockersStep { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:effect-divide-blockers-step",
        )),
    }
}

const ALL_PLAYER_COUNTER_KINDS: [EngineCounterKind; 4] = [
    EngineCounterKind::Poison,
    EngineCounterKind::Experience,
    EngineCounterKind::Energy,
    EngineCounterKind::Rad,
];

fn is_you_or_your_planeswalkers_attack_target(subj: &v2::SubjectRef) -> bool {
    match subj {
        v2::SubjectRef::Player(v2::PlayerRef::You) => true,
        v2::SubjectRef::Compound(parts) if parts.len() == 2 => {
            let is_you =
                |s: &v2::SubjectRef| matches!(s, v2::SubjectRef::Player(v2::PlayerRef::You));
            let is_your_pws = |s: &v2::SubjectRef| {
                matches!(
                    s,
                    v2::SubjectRef::Group(f)
                        | v2::SubjectRef::All(f)
                        | v2::SubjectRef::Each(f)
                        if f.any_types == ast::CardTypeMask::PLANESWALKER
                            && f.all_types.is_empty()
                            && matches!(f.controller, Some(ast::ControllerRelation::You))
                )
            };
            (is_you(&parts[0]) && is_your_pws(&parts[1]))
                || (is_your_pws(&parts[0]) && is_you(&parts[1]))
        }
        _ => false,
    }
}

fn emit_player_counter_mutations(
    rp: ResolvingPlayer,
    kinds: &[EngineCounterKind],
    remove_all: bool,
    acc: &mut BodyAcc,
) {
    let player_sel = PlayerSelector::Resolving(rp);
    for &kind in kinds {
        let current = EngineValueExpr::CounterCount {
            subject: CounterSubjectRef::PlayerCounter(rp, kind),
            kind: None,
        };
        let spec = if remove_all {
            MutatePlayerSpec::pay_counter(player_sel.clone(), kind, current)
        } else {
            MutatePlayerSpec::add_counter(player_sel.clone(), kind, current)
        };
        acc.push(Instruction::MutatePlayer(Box::new(spec)));
    }
}

fn try_lower_player_object_mutation(
    subject: &v2::SubjectRef,
    obj_mut: &v2::ObjectMutation,
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    if !matches!(
        subject,
        v2::SubjectRef::Player(_)
            | v2::SubjectRef::TargetPlayer {
                count: v2::TargetCount::Exact(1),
                ..
            }
    ) {
        return Ok(false);
    }

    // 1. Player counter doubling / lose-all-counters (Aetheric Amplifier, Final Act).
    let counter_op: Option<(Vec<EngineCounterKind>, bool)> = match obj_mut {
        v2::ObjectMutation::DoubleCounters { kind }
            if matches!(duration, v2::Duration::Instant | v2::Duration::Permanent) =>
        {
            match kind {
                None | Some(v2::CounterKind::Any) => {
                    Some((ALL_PLAYER_COUNTER_KINDS.to_vec(), false))
                }
                Some(ck) => {
                    let ek = atoms::lower_counter_kind(ck)?;
                    if ek.is_player_counter() {
                        Some((vec![ek], false))
                    } else {
                        None
                    }
                }
            }
        }
        v2::ObjectMutation::RemoveCounters {
            kind,
            count: _,
            all: true,
        } if matches!(duration, v2::Duration::Instant | v2::Duration::Permanent) => match kind {
            v2::CounterKind::Any => Some((ALL_PLAYER_COUNTER_KINDS.to_vec(), true)),
            ck => {
                let ek = atoms::lower_counter_kind(ck)?;
                if ek.is_player_counter() {
                    Some((vec![ek], true))
                } else {
                    None
                }
            }
        },
        _ => None,
    };

    if let Some((kinds, remove_all)) = counter_op {
        match subject {
            v2::SubjectRef::TargetPlayer {
                opponent_only,
                count: v2::TargetCount::Exact(1),
            } => {
                acc.register_target(
                    BodyTarget::Player {
                        opponents_only: *opponent_only,
                    },
                    v2::TargetCount::Exact(1),
                )?;
                ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                emit_player_counter_mutations(
                    ResolvingPlayer::TargetPlayer,
                    &kinds,
                    remove_all,
                    acc,
                );
                return Ok(true);
            }
            v2::SubjectRef::Player(p)
                if !ctx.in_loop_player
                    && matches!(
                        p,
                        v2::PlayerRef::EachPlayer
                            | v2::PlayerRef::EachOpponent
                            | v2::PlayerRef::EachOtherPlayer
                            | v2::PlayerRef::EachOtherOpponent
                    ) =>
            {
                let selector = lower_player_selector(*p, acc, ctx)?;
                let mut sub_acc = BodyAcc::new();
                emit_player_counter_mutations(
                    ResolvingPlayer::LoopPlayer,
                    &kinds,
                    remove_all,
                    &mut sub_acc,
                );
                let sub_body = sub_acc.into_body()?;
                acc.push(Instruction::ForEachPlayerQuery {
                    selector: Box::new(selector),
                    bind_player: BindingId::LOOP_PLAYER,
                    body: Box::new(sub_body),
                });
                return Ok(true);
            }
            v2::SubjectRef::Player(p) => {
                let rp = atoms::lower_resolving_player(*p, acc, ctx)?;
                if matches!(
                    p,
                    v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
                ) {
                    ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                }
                emit_player_counter_mutations(rp, &kinds, remove_all, acc);
                return Ok(true);
            }
            _ => return Ok(false),
        }
    }

    // 2. Player "can't attack you [or planeswalkers you control]" (Champions of Minas Tirith).
    if let v2::ObjectMutation::ApplyRule(v2::RuleRestrictionKind::CantAttackTarget(tgt)) = obj_mut
        && is_you_or_your_planeswalkers_attack_target(tgt)
    {
        let eff_dur = if *duration == v2::Duration::Instant {
            &v2::Duration::UntilEndOfTurn
        } else {
            duration
        };
        let dur = atoms::lower_duration_with_ctx(eff_dur, ctx)?;
        let player_sel = match subject {
            v2::SubjectRef::TargetPlayer {
                opponent_only,
                count: v2::TargetCount::Exact(1),
            } => {
                acc.register_target(
                    BodyTarget::Player {
                        opponents_only: *opponent_only,
                    },
                    v2::TargetCount::Exact(1),
                )?;
                ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer)
            }
            v2::SubjectRef::Player(p) => {
                let sel = lower_player_selector(*p, acc, ctx)?;
                if matches!(
                    p,
                    v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
                ) {
                    ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                }
                sel
            }
            _ => return Ok(false),
        };
        acc.push(Instruction::ApplyContinuous(Box::new(
            ApplyContinuousSpec::resolved_parts(
                ObjectQuery::zone(
                    QueryZone::BattlefieldControlledBy(Box::new(player_sel)),
                    EngineObjectFilter::creature(),
                ),
                ResolvedPartsSpec(vec![ResolvedPartSpec::BlockingRestriction(
                    BlockingRestriction::CannotAttackSourceController,
                )]),
                dur,
            ),
        )));
        return Ok(true);
    }

    Ok(false)
}

fn lower_deal_damage(
    source: &v2::SubjectRef,
    target: &v2::SubjectRef,
    amount: &v2::ValueExpr,
    divided_by: Option<v2::PlayerRef>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if !ctx.in_loop_player
        && divided_by.is_none()
        && let v2::SubjectRef::Player(player) = target
        && zone_op::is_multi_player_ref(*player)
        && zone_op::value_expr_references_player_or_that_player(amount, *player)
    {
        let group_sel = lower_player_selector(*player, acc, ctx)?;
        let prev_loop = ctx.in_loop_player;
        ctx.in_loop_player = true;
        let sub_res = (|| {
            let mut sub_acc = BodyAcc::new();
            lower_deal_damage(
                source,
                &v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer),
                amount,
                None,
                &mut sub_acc,
                ctx,
            )?;
            sub_acc.into_body()
        })();
        ctx.in_loop_player = prev_loop;
        let sub_body = sub_res?;
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(group_sel),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(sub_body),
        });
        return Ok(());
    }
    if ctx.in_loop_object.is_none()
        && divided_by.is_none()
        && matches!(
            target,
            v2::SubjectRef::Each(_) | v2::SubjectRef::All(_) | v2::SubjectRef::Group(_)
        )
        && value_expr_references_attached_anaphora(amount)
    {
        let target_query = atoms::lower_subject_to_query(target, acc, ctx)?;
        let inner = v2::Effect::DealDamage {
            source: source.clone(),
            target: v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
            amount: rewrite_attached_anaphora_in_value_expr(amount),
            divided_by: None,
        };
        return lower_for_each_over_query_clean_attached(
            target_query,
            std::slice::from_ref(&inner),
            acc,
            ctx,
        );
    }
    if divided_by.is_none()
        && (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
        && matches!(source, v2::SubjectRef::TargetObject { .. })
        && matches!(
            target,
            v2::SubjectRef::TargetObject { .. }
                | v2::SubjectRef::TargetPlayer { .. }
                | v2::SubjectRef::AnyTarget
                | v2::SubjectRef::AnyTargetCounted { .. }
        )
        && try_lower_multi_target_deal_damage(source, target, amount, acc, ctx)?
    {
        return Ok(());
    }
    if divided_by.is_none()
        && acc.target_set
        && matches!(
            source,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::Them
                    | v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThoseCreatures
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThosePermanents
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::SameTarget
            )
        )
        && matches!(
            target,
            v2::SubjectRef::TargetObject { .. }
                | v2::SubjectRef::TargetPlayer { .. }
                | v2::SubjectRef::AnyTarget
                | v2::SubjectRef::AnyTargetCounted { .. }
        )
        && try_lower_anaphora_source_multi_target_deal_damage(source, target, amount, acc, ctx)?
    {
        return Ok(());
    }
    if divided_by.is_none()
        && !acc.target_set
        && let v2::SubjectRef::TargetObject {
            filter: src_flt,
            count: src_cnt,
            another: src_another,
        } = source
        && is_power_of_source_expr(amount, source)
    {
        let dealer_subj = if src_flt.all_types.is_empty()
            && src_flt.any_types.is_empty()
            && !src_flt.any_permanent
            && !src_flt.any_card
            && !src_flt.any_spell
            && !src_flt.subtypes.is_empty()
            && src_flt
                .subtypes
                .iter()
                .all(|s| ctx.lookup_creature_type(s).is_some())
        {
            let mut patched = (**src_flt).clone();
            patched.any_types = ast::CardTypeMask::CREATURE;
            v2::SubjectRef::TargetObject {
                filter: Box::new(patched),
                count: *src_cnt,
                another: *src_another,
            }
        } else {
            source.clone()
        };
        if let Ok((dealer_bt, dealer_tc)) = atoms::lower_subject_to_target(&dealer_subj, ctx)
            && dealer_bt.guarantees_creature()
            && matches!(
                dealer_tc,
                v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1)
            )
            && let Ok((recip_bt, recip_tc)) = atoms::lower_subject_to_target(target, ctx)
            && matches!(
                recip_bt,
                BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                } | BodyTarget::Player { .. }
                    | BodyTarget::AnyTarget(_)
            )
            && matches!(
                recip_tc,
                v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1)
            )
            && dealer_bt != recip_bt
        {
            let mut c1 = BodyAcc::new();
            c1.register_target(dealer_bt, dealer_tc)?;
            c1.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::remember_permanent_target(),
            )));
            let mut c2 = BodyAcc::new();
            c2.register_target(recip_bt, recip_tc)?;
            c2.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::remember_permanent_target(),
            )));
            let b1 = c1.into_body()?;
            let mut b2 = c2.into_body()?;
            if fixed_clause_binds_first_target_controller(&b1)
                && !(ctx.in_trigger && ctx.trigger_has_participant)
                && !subject_has_another_target(target)
            {
                rewrite_related_player_to_first_target_controller(&mut b2);
            }
            acc.push(Instruction::FixedTargetClause(Box::new(b1)));
            acc.push(Instruction::FixedTargetClause(Box::new(b2)));
            acc.push(Instruction::DealDamage(Box::new(
                DealDamageSpec::creature_power_to_other(false),
            )));
            return Ok(());
        }
    }

    if divided_by.is_none()
        && !acc.target_set
        && matches!(source, v2::SubjectRef::TargetObject { .. })
        && matches!(target, v2::SubjectRef::TargetObject { .. })
        && value::scan_value_expr_player_target(amount).is_none()
        && let Ok((dealer_bt, dealer_tc)) = atoms::lower_subject_to_target(source, ctx)
        && matches!(
            dealer_bt,
            BodyTarget::Object {
                zone: TargetZone::Battlefield,
                ..
            }
        )
        && matches!(
            dealer_tc,
            v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1)
        )
        && let Ok((recip_bt, recip_tc)) = atoms::lower_subject_to_target(target, ctx)
        && matches!(
            recip_bt,
            BodyTarget::Object {
                zone: TargetZone::Battlefield,
                ..
            }
        )
        && matches!(
            recip_tc,
            v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1)
        )
        && dealer_bt != recip_bt
        && let Ok(amt) = value::lower_value_expr(amount, ctx)
        && !amt.uses_target()
    {
        let mut c1 = BodyAcc::new();
        c1.register_target(dealer_bt, dealer_tc)?;
        c1.push(Instruction::MutateObject(Box::new(
            MutateObjectSpec::remember_permanent_target(),
        )));
        let mut c2 = BodyAcc::new();
        c2.register_target(recip_bt, recip_tc)?;
        c2.push(Instruction::MutateObject(Box::new(
            MutateObjectSpec::remember_permanent_target(),
        )));
        let b1 = c1.into_body()?;
        let mut b2 = c2.into_body()?;
        if fixed_clause_binds_first_target_controller(&b1)
            && !(ctx.in_trigger && ctx.trigger_has_participant)
            && !subject_has_another_target(target)
        {
            rewrite_related_player_to_first_target_controller(&mut b2);
        }
        acc.push(Instruction::FixedTargetClause(Box::new(b1)));
        acc.push(Instruction::FixedTargetClause(Box::new(b2)));
        acc.push(Instruction::DealDamage(Box::new(DealDamageSpec::new(
            DamageSourceQuery::Objects(ObjectQuery::LinkedTarget { index: 0 }),
            DamageTargetQuery::Objects(ObjectQuery::LinkedTarget { index: 1 }),
            DamageAmountSpec::Expr(amt),
        ))));
        ctx.has_object_target = false;
        return Ok(());
    }

    if let v2::SubjectRef::Player(p) = target
        && matches!(
            p,
            v2::PlayerRef::ItsController
                | v2::PlayerRef::ThatObjectController
                | v2::PlayerRef::ItsOwner
                | v2::PlayerRef::ThatSpellController
                | v2::PlayerRef::DefendingPlayer
                | v2::PlayerRef::ActivePlayer
                | v2::PlayerRef::EnchantedPlayer
                | v2::PlayerRef::ChosenPlayer
        )
        && let Ok(rp) = atoms::lower_resolving_player(*p, acc, ctx)
    {
        ctx.last_player_target = Some(rp);
        sync_ctx_target_flags(acc, ctx);
    }

    if divided_by.is_none()
        && matches!(
            source,
            v2::SubjectRef::Each(_) | v2::SubjectRef::All(_) | v2::SubjectRef::Group(_)
        )
        && let Some(recip_query) = match target {
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                | v2::AnaphoraRef::ThatCreature
                | v2::AnaphoraRef::ThatPermanent
                | v2::AnaphoraRef::ThatObject,
            ) => {
                if acc.target_set && atoms::target_is_object_like(&acc.target) {
                    Some(DamageTargetQuery::Targets)
                } else {
                    Some(DamageTargetQuery::Relative(Box::new(
                        DamageRecipientsRef::EachSourceToItself,
                    )))
                }
            }
            v2::SubjectRef::Player(
                v2::PlayerRef::ItsController | v2::PlayerRef::ThatObjectController,
            ) => Some(DamageTargetQuery::Relative(Box::new(
                DamageRecipientsRef::EachSourceController,
            ))),
            _ => None,
        }
    {
        let dmg_amt = match amount {
            v2::ValueExpr::ObjectStat {
                subject: amt_subj,
                stat: ast::StatKind::Power,
            } if matches!(
                amt_subj.as_ref(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatObject
                )
            ) =>
            {
                DamageAmountSpec::SourcePower
            }
            v2::ValueExpr::ObjectStat {
                subject: amt_subj,
                stat: ast::StatKind::Toughness,
            } if matches!(
                amt_subj.as_ref(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatObject
                )
            ) =>
            {
                DamageAmountSpec::SourceToughness
            }
            other => {
                register_value_expr_player_targets(other, acc, ctx)?;
                DamageAmountSpec::Expr(value::lower_value_expr(other, ctx)?)
            }
        };
        let src_query =
            DamageSourceQuery::Objects(atoms::lower_subject_to_query(source, acc, ctx)?);
        acc.push(Instruction::DealDamage(Box::new(DealDamageSpec::new(
            src_query,
            recip_query,
            dmg_amt,
        ))));
        ctx.last_damage_was_self = false;
        return Ok(());
    }

    let amass_source_anaphora = ctx.last_amassed_army
        && matches!(
            source,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject
                    | v2::AnaphoraRef::ThatToken
            )
        );
    let prev_self_ant = ctx.self_antecedent;
    let prev_obj_target = ctx.has_object_target;
    if matches!(source, v2::SubjectRef::SelfObject)
        && !ctx.has_object_target
        && ctx.last_moved_binding.is_none()
        && !ctx.trigger_has_object_subject
    {
        ctx.self_antecedent = true;
    } else if matches!(source, v2::SubjectRef::TargetObject { .. })
        && !acc.target_set
        && !matches!(
            target,
            v2::SubjectRef::TargetObject { .. }
                | v2::SubjectRef::TargetPlayer { .. }
                | v2::SubjectRef::AnyTarget
                | v2::SubjectRef::AnyTargetCounted { .. }
        )
    {
        ctx.has_object_target = true;
    }
    let amt_res =
        if amass_source_anaphora && let Some(amass_amt) = lower_amass_stat_value_expr(amount) {
            Ok(amass_amt)
        } else if ctx.in_loop_player {
            let normalized = zone_op::normalize_loop_player_value_expr(amount);
            register_value_expr_player_targets(&normalized, acc, ctx)
                .and_then(|()| value::lower_value_expr(&normalized, ctx))
        } else {
            register_value_expr_player_targets(amount, acc, ctx)
                .and_then(|()| value::lower_value_expr(amount, ctx))
        };
    ctx.self_antecedent = prev_self_ant;
    ctx.has_object_target = prev_obj_target;
    let amt = amt_res?;

    let allow_it_as_self = ctx.self_antecedent
        || (!ctx.is_spell_body
            && !ctx.in_trigger
            && !acc.target_set
            && ctx.last_moved_binding.is_none());

    if let Some(divider) = divided_by {
        let is_self_source = matches!(source, v2::SubjectRef::SelfObject)
            || (allow_it_as_self
                && matches!(source, v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)));
        if !is_self_source {
            return Err(LoweringError::Unsupported("v2:divided-damage-non-self"));
        }
        if divider != v2::PlayerRef::You {
            return Err(LoweringError::Unsupported(
                "v2:divided-damage-non-controller",
            ));
        }
        if !matches!(
            target,
            v2::SubjectRef::TargetObject { .. }
                | v2::SubjectRef::TargetPlayer { .. }
                | v2::SubjectRef::AnyTarget
                | v2::SubjectRef::AnyTargetCounted { .. }
        ) {
            return Err(LoweringError::Unsupported("v2:divided-damage-non-target"));
        }
        let (bt, t_count) = atoms::lower_subject_to_target(target, ctx)?;
        acc.register_target(bt, t_count)?;
        acc.target_bounds = None;
        acc.up_to_one = false;
        let max_targets = match t_count {
            v2::TargetCount::Exact(n) | v2::TargetCount::UpTo(n) => Some(n),
            v2::TargetCount::AnyNumber => None,
            v2::TargetCount::VariableX | v2::TargetCount::UpToX => {
                return Err(LoweringError::Unsupported("v2:divided-damage-x-targets"));
            }
        };
        acc.push(Instruction::DealDamage(Box::new(DealDamageSpec::divided(
            amt,
            max_targets,
        ))));
        ctx.last_damage_was_self = true;
        return Ok(());
    }

    let src_is_self = match source {
        v2::SubjectRef::SelfObject => true,
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::It) if allow_it_as_self => true,
        _ => false,
    };
    if subject_is_attached_host(source) || subject_is_attached_host(target) {
        ctx.attached_host_antecedent = true;
    }
    if matches!(target, v2::SubjectRef::SelfObject) {
        ctx.self_antecedent = true;
    }
    let src_query = match source {
        v2::SubjectRef::SelfObject => {
            ctx.self_antecedent = true;
            DamageSourceQuery::EntrySource
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::It) if allow_it_as_self => {
            ctx.self_antecedent = true;
            DamageSourceQuery::EntrySource
        }
        _ if amass_source_anaphora => DamageSourceQuery::Objects(ObjectQuery::CreatedTokens),
        other => DamageSourceQuery::Objects(atoms::lower_subject_to_query(other, acc, ctx)?),
    };

    let recipients = lower_damage_recipients(target, acc, ctx)?;
    acc.push(Instruction::DealDamage(Box::new(DealDamageSpec::new(
        src_query,
        recipients,
        DamageAmountSpec::Expr(amt),
    ))));
    ctx.last_damage_was_self = src_is_self;
    Ok(())
}

fn is_anaphoric_permanent_or_player(parts: &[v2::SubjectRef]) -> bool {
    if parts.len() != 2 {
        return false;
    }
    let is_obj_anaph = |s: &v2::SubjectRef| {
        matches!(
            s,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThosePermanents
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThoseCreatures
                    | v2::AnaphoraRef::ThatObject
                    | v2::AnaphoraRef::It
                    | v2::AnaphoraRef::Them
                    | v2::AnaphoraRef::SameTarget
            )
        )
    };
    let is_player_anaph = |s: &v2::SubjectRef| {
        matches!(
            s,
            v2::SubjectRef::Player(
                v2::PlayerRef::AnyPlayer | v2::PlayerRef::ThatPlayer | v2::PlayerRef::EachPlayer
            )
        )
    };
    (is_obj_anaph(&parts[0]) && is_player_anaph(&parts[1]))
        || (is_player_anaph(&parts[0]) && is_obj_anaph(&parts[1]))
}

fn lower_damage_recipients(
    target: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<DamageTargetQuery> {
    match target {
        v2::SubjectRef::AnyTarget => {
            acc.register_target(BodyTarget::SINGLE_ANY_TARGET, v2::TargetCount::Exact(1))?;
            Ok(DamageTargetQuery::Targets)
        }
        v2::SubjectRef::AnyTargetCounted { count, another } => {
            if !*another
                && !acc.target_set
                && (matches!(count, v2::TargetCount::Exact(1))
                    || damage_announced_bounds(*count).is_some())
            {
                acc.register_target(BodyTarget::SINGLE_ANY_TARGET, *count)?;
                if matches!(count, v2::TargetCount::Exact(1)) {
                    return Ok(DamageTargetQuery::Targets);
                }
                if let Some((min_targets, max_targets)) = damage_announced_bounds(*count) {
                    acc.target_bounds = None;
                    acc.up_to_one = false;
                    return Ok(DamageTargetQuery::AnnouncedTargets {
                        min_targets,
                        max_targets,
                    });
                }
            }
            if !*another
                && acc.target_set
                && acc.target == BodyTarget::SINGLE_ANY_TARGET
                && ctx.inside_control_flow_depth > 0
                && let Some((min_targets, max_targets)) = damage_announced_bounds(*count)
                && acc.instructions.iter().any(|ins| {
                    matches!(
                        ins,
                        Instruction::DealDamage(spec)
                            if matches!(
                                spec.recipients,
                                DamageTargetQuery::AnnouncedTargets {
                                    min_targets: prev_min,
                                    max_targets: prev_max,
                                } if prev_min == min_targets && prev_max == max_targets
                            )
                    )
                })
            {
                return Ok(DamageTargetQuery::AnnouncedTargets {
                    min_targets,
                    max_targets,
                });
            }
            if !acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)) {
                let (min, max) = atoms::lower_target_count_bounds(*count)?;
                let slot_id = ctx.alloc_binding()?;
                let mut slot =
                    TargetSlotSpec::new(SingleTargetKind::SINGLE_ANY_TARGET, min, max, slot_id);
                if *another
                    && let BodyTarget::MultiTarget(spec) = &acc.target
                    && !spec.slots.is_empty()
                {
                    let prev_idx = u8::try_from(spec.slots.len() - 1)
                        .map_err(|_| LoweringError::Unsupported("v2:multiple-distinct-targets"))?;
                    slot = slot.with_relation(TargetSlotRelation::DistinctFromSlot(prev_idx));
                }
                acc.register_multi_slot(slot)?;
                ctx.has_object_target = true;
                return Ok(DamageTargetQuery::BoundTargets(slot_id));
            }
            Err(LoweringError::Unsupported("v2:multiple-distinct-targets"))
        }
        v2::SubjectRef::TargetPlayer {
            opponent_only,
            count,
        } => {
            acc.register_target(
                BodyTarget::Player {
                    opponents_only: *opponent_only,
                },
                *count,
            )?;
            if matches!(count, v2::TargetCount::Exact(1)) {
                Ok(DamageTargetQuery::Players(PlayerSelector::Resolving(
                    ResolvingPlayer::TargetPlayer,
                )))
            } else if let Some((min_targets, max_targets)) = damage_announced_bounds(*count) {
                acc.target_bounds = None;
                acc.up_to_one = false;
                Ok(DamageTargetQuery::AnnouncedTargets {
                    min_targets,
                    max_targets,
                })
            } else {
                Ok(DamageTargetQuery::Targets)
            }
        }
        v2::SubjectRef::TargetObject { another, .. } => {
            let (bt, tc) = atoms::lower_subject_to_target(target, ctx)?;
            if matches!(acc.target, BodyTarget::MultiTarget(_))
                && let Some(kind) = SingleTargetKind::from_body_target(&bt)
            {
                let (min, max) = atoms::lower_target_count_bounds(tc)?;
                let slot_id = ctx.alloc_binding()?;
                let mut slot = TargetSlotSpec::new(kind, min, max, slot_id);
                if *another
                    && let BodyTarget::MultiTarget(spec) = &acc.target
                    && !spec.slots.is_empty()
                {
                    let prev_idx = u8::try_from(spec.slots.len() - 1)
                        .map_err(|_| LoweringError::Unsupported("v2:multiple-distinct-targets"))?;
                    slot = slot.with_relation(TargetSlotRelation::DistinctFromSlot(prev_idx));
                }
                acc.register_multi_slot(slot)?;
                ctx.has_object_target = true;
                return Ok(DamageTargetQuery::BoundTargets(slot_id));
            }
            acc.register_target(bt, tc)?;
            Ok(DamageTargetQuery::Targets)
        }
        v2::SubjectRef::Player(player_ref) => Ok(DamageTargetQuery::Players(
            lower_player_selector(*player_ref, acc, ctx)?,
        )),
        other if atoms::is_player_subject(other) => Ok(DamageTargetQuery::Players(
            atoms::lower_subject_to_player_selector(other, acc, ctx)?,
        )),
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget)
            if let BodyTarget::MultiTarget(spec) = &acc.target
                && let Some(slot) = spec.slots.last() =>
        {
            Ok(DamageTargetQuery::BoundTargets(slot.bind_to))
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them)
            if !ctx.has_object_target
                && ctx.last_moved_binding.is_none()
                && ctx.in_loop_object.is_none() =>
        {
            if let Some(sel) = resolve_anaphora_them_player_selector(acc, ctx) {
                Ok(DamageTargetQuery::Players(sel))
            } else {
                Ok(DamageTargetQuery::Objects(atoms::lower_subject_to_query(
                    target, acc, ctx,
                )?))
            }
        }
        v2::SubjectRef::Compound(parts) => {
            if acc.target_set && is_anaphoric_permanent_or_player(parts) {
                return Ok(DamageTargetQuery::Targets);
            }
            if (!acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)))
                && let Some((permanent, opponents_only, tc)) =
                    mutation::try_extract_permanent_or_player_target(target, ctx)?
            {
                let (min, max) = atoms::lower_target_count_bounds(tc)?;
                let slot_id = ctx.alloc_binding()?;
                acc.register_multi_slot(TargetSlotSpec::new(
                    SingleTargetKind::PermanentOrPlayer {
                        permanent,
                        opponents_only,
                    },
                    min,
                    max,
                    slot_id,
                ))?;
                ctx.has_object_target = true;
                return Ok(DamageTargetQuery::BoundTargets(slot_id));
            }
            if let Ok((bt, tc)) = atoms::lower_subject_to_target(target, ctx)
                && !matches!(bt, BodyTarget::None)
            {
                acc.register_target(bt.clone(), tc)?;
                if matches!(bt, BodyTarget::Player { .. } | BodyTarget::AnyTarget(_))
                    && let Some((min_targets, max_targets)) = damage_announced_bounds(tc)
                {
                    acc.target_bounds = None;
                    acc.up_to_one = false;
                    return Ok(DamageTargetQuery::AnnouncedTargets {
                        min_targets,
                        max_targets,
                    });
                }
                return Ok(DamageTargetQuery::Targets);
            }
            let mut obj_queries = Vec::new();
            let mut player_sels = Vec::new();
            for part in parts {
                match part {
                    v2::SubjectRef::Player(p) => {
                        player_sels.push(lower_player_selector(*p, acc, ctx)?);
                    }
                    v2::SubjectRef::TargetPlayer {
                        opponent_only,
                        count,
                    } => {
                        acc.register_target(
                            BodyTarget::Player {
                                opponents_only: *opponent_only,
                            },
                            *count,
                        )?;
                        player_sels.push(PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer));
                    }
                    v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them)
                        if !ctx.has_object_target
                            && ctx.last_moved_binding.is_none()
                            && ctx.in_loop_object.is_none()
                            && let Some(sel) = resolve_anaphora_them_player_selector(acc, ctx) =>
                    {
                        player_sels.push(sel);
                    }
                    other if atoms::is_player_subject(other) => {
                        player_sels.push(atoms::lower_subject_to_player_selector(other, acc, ctx)?);
                    }
                    other => {
                        obj_queries.push(atoms::lower_subject_to_query(other, acc, ctx)?);
                    }
                }
            }
            let obj_query = match obj_queries.len() {
                0 => None,
                1 => obj_queries.into_iter().next(),
                _ => Some(ObjectQuery::Union(obj_queries)),
            };
            let player_sel = match player_sels.len() {
                0 => None,
                1 => player_sels.into_iter().next(),
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:damage-compound-multiple-player-selectors",
                    ));
                }
            };
            match (obj_query, player_sel) {
                (Some(objects), Some(players)) => Ok(DamageTargetQuery::Both { objects, players }),
                (Some(objects), None) => Ok(DamageTargetQuery::Objects(objects)),
                (None, Some(players)) => Ok(DamageTargetQuery::Players(players)),
                (None, None) => Err(LoweringError::Unsupported("v2:damage-compound-empty")),
            }
        }
        other => {
            register_subject_filter_player_targets(other, acc, ctx)?;
            Ok(DamageTargetQuery::Objects(atoms::lower_subject_to_query(
                other, acc, ctx,
            )?))
        }
    }
}

fn damage_announced_bounds(count: v2::TargetCount) -> Option<(u16, u16)> {
    match count {
        v2::TargetCount::Exact(n) if n > 1 => Some((n, n)),
        v2::TargetCount::UpTo(n) if n >= 1 => Some((0, n)),
        v2::TargetCount::AnyNumber | v2::TargetCount::VariableX | v2::TargetCount::UpToX => {
            Some((0, u16::MAX))
        }
        _ => None,
    }
}

fn is_chosen_damage_source_filter(
    f: &v2::ObjectFilter,
    ctx: &mut LowerCtx<'_>,
) -> Option<DamageSourceChoiceFilter> {
    let (cleaned, chosen_player) = filter::split_of_chosen_player(f);
    if chosen_player != Some(v2::PlayerRef::You) {
        return None;
    }
    let clean_rest = cleaned.forbidden_types.is_empty()
        && cleaned.required_supertypes.is_empty()
        && cleaned.forbidden_supertypes.is_empty()
        && cleaned.subtypes.is_empty()
        && cleaned.forbidden_subtypes.is_empty()
        && cleaned.forbidden_colors.is_empty()
        && cleaned.color_arity.is_none()
        && cleaned.controller.is_none()
        && cleaned.owner.is_none()
        && cleaned.zones.is_empty()
        && cleaned.combat.is_none()
        && cleaned.tapped.is_none()
        && cleaned.token.is_none()
        && cleaned.required_keywords.is_empty()
        && cleaned.forbidden_keywords.is_empty()
        && cleaned.stat_bounds.is_empty()
        && cleaned.flags.is_empty()
        && cleaned.predicates.is_empty()
        && !cleaned.any_spell
        && !cleaned.is_ability;
    if clean_rest {
        if cleaned.all_types.is_empty() && cleaned.any_types.is_empty() {
            if cleaned.any_colors.is_empty() {
                return Some(DamageSourceChoiceFilter::Any);
            }
            return Some(DamageSourceChoiceFilter::Colors(atoms::lower_color_mask(
                cleaned.any_colors,
            )));
        }
        if cleaned.any_colors.is_empty()
            && ((cleaned.all_types == ast::CardTypeMask::CREATURE && cleaned.any_types.is_empty())
                || (cleaned.any_types == ast::CardTypeMask::CREATURE
                    && cleaned.all_types.is_empty()))
        {
            return Some(DamageSourceChoiceFilter::Creature);
        }
    }
    if cleaned.zones.is_empty()
        && !cleaned.is_ability
        && let Ok(ef) = filter::lower_object_filter(&cleaned, ctx)
    {
        return Some(DamageSourceChoiceFilter::Matching(Box::new(ef)));
    }
    None
}

fn lower_turn_prevention_recipient(
    target: Option<&v2::SubjectRef>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<PreventionRecipientSpec>> {
    match target {
        None => Ok(Some(PreventionRecipientSpec::Any)),
        Some(v2::SubjectRef::Player(v2::PlayerRef::You)) => {
            Ok(Some(PreventionRecipientSpec::Controller))
        }
        Some(v2::SubjectRef::Player(v2::PlayerRef::EachPlayer)) => {
            Ok(Some(PreventionRecipientSpec::AllPlayers))
        }
        Some(v2::SubjectRef::SelfObject) => Ok(Some(PreventionRecipientSpec::AbilitySource)),
        Some(v2::SubjectRef::AnyTarget) => {
            acc.register_target(BodyTarget::SINGLE_ANY_TARGET, v2::TargetCount::Exact(1))?;
            Ok(Some(PreventionRecipientSpec::Target))
        }
        Some(v2::SubjectRef::TargetPlayer {
            opponent_only,
            count: v2::TargetCount::Exact(1),
        }) => {
            acc.register_target(
                BodyTarget::Player {
                    opponents_only: *opponent_only,
                },
                v2::TargetCount::Exact(1),
            )?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            Ok(Some(PreventionRecipientSpec::Target))
        }
        Some(subj @ v2::SubjectRef::TargetObject { .. }) => {
            let (bt, tc) = atoms::lower_subject_to_target(subj, ctx)?;
            if !matches!(tc, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1)) {
                return Ok(None);
            }
            acc.register_target(bt, tc)?;
            ctx.has_object_target = true;
            Ok(Some(PreventionRecipientSpec::Target))
        }
        Some(v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::SameTarget,
        )) if acc.target_set => Ok(Some(PreventionRecipientSpec::Target)),
        Some(v2::SubjectRef::Compound(parts)) if parts.len() == 2 => {
            if acc.target_set && is_anaphoric_permanent_or_player(parts) {
                return Ok(Some(PreventionRecipientSpec::Target));
            }
            let has_you = parts
                .iter()
                .any(|p| matches!(p, v2::SubjectRef::Player(v2::PlayerRef::You)));
            let other = parts
                .iter()
                .find(|p| !matches!(p, v2::SubjectRef::Player(v2::PlayerRef::You)));
            if has_you
                && let Some(
                    v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f),
                ) = other
                && f.controller == Some(ast::ControllerRelation::You)
                && f.forbidden_types.is_empty()
                && f.subtypes.is_empty()
                && f.any_colors.is_empty()
                && f.predicates.is_empty()
                && f.flags.is_empty()
            {
                if f.any_permanent && f.all_types.is_empty() && f.any_types.is_empty() {
                    return Ok(Some(
                        PreventionRecipientSpec::ControllerAndControlledPermanents,
                    ));
                }
                if (f.all_types == ast::CardTypeMask::CREATURE && f.any_types.is_empty())
                    || (f.any_types == ast::CardTypeMask::CREATURE && f.all_types.is_empty())
                {
                    return Ok(Some(
                        PreventionRecipientSpec::ControllerAndControlledCreatures,
                    ));
                }
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

fn try_lower_turn_prevention_spec(
    combat_only: bool,
    source: Option<&v2::SubjectRef>,
    target: Option<&v2::SubjectRef>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    let is_obj_anaph = |s: &v2::SubjectRef| {
        matches!(
            s,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::Them
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject
                    | v2::AnaphoraRef::ThoseCreatures
                    | v2::AnaphoraRef::ThosePermanents
                    | v2::AnaphoraRef::SameTarget
            )
        )
    };

    let is_self_like = |s: &v2::SubjectRef| {
        matches!(s, v2::SubjectRef::SelfObject)
            || (is_obj_anaph(s)
                && !acc.target_set
                && (ctx.self_antecedent
                    || (!ctx.is_spell_body && !ctx.in_trigger && ctx.last_moved_binding.is_none())))
    };

    let acc_is_multi_perm_target = acc.target_set
        && matches!(
            acc.target,
            BodyTarget::Object {
                zone: TargetZone::Battlefield,
                ..
            }
        )
        && (acc.target_bounds.is_some() || acc.x_target_count || acc.up_to_x_target_count);

    // Case 1: `"Prevent all [combat] damage that would be dealt to and dealt by <subject>"`.
    // `TurnPreventionSpec` with `both_directions: true` matches both source and recipient against
    // `source` and ignores `recipient`; keeping `recipient: Any` avoids a redundant target-family
    // conflict in `validate_prevent_damage_spec`.
    if let (Some(src), Some(tgt)) = (source, target) {
        if is_self_like(src) && is_self_like(tgt) {
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::prevent_damage(TurnPreventionSpec {
                    combat_only,
                    source: PreventionSourceSpec::AbilitySource,
                    recipient: PreventionRecipientSpec::Any,
                    both_directions: true,
                }),
            )));
            return Ok(true);
        }
        if is_obj_anaph(src)
            && is_obj_anaph(tgt)
            && acc.target_set
            && matches!(
                acc.target,
                BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                }
            )
        {
            let source_spec = if acc_is_multi_perm_target {
                PreventionSourceSpec::AllPermanentTargets
            } else {
                PreventionSourceSpec::TargetPermanent
            };
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::prevent_damage(TurnPreventionSpec {
                    combat_only,
                    source: source_spec,
                    recipient: PreventionRecipientSpec::Any,
                    both_directions: true,
                }),
            )));
            return Ok(true);
        }
        if matches!(src, v2::SubjectRef::TargetObject { .. })
            && (src == tgt || is_obj_anaph(tgt))
            && let Ok((bt, tc)) = atoms::lower_subject_to_target(src, ctx)
            && matches!(
                bt,
                BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                }
            )
        {
            let source_spec = if matches!(tc, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1))
            {
                PreventionSourceSpec::TargetPermanent
            } else {
                PreventionSourceSpec::AllPermanentTargets
            };
            acc.register_target(bt, tc)?;
            ctx.has_object_target = true;
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::prevent_damage(TurnPreventionSpec {
                    combat_only,
                    source: source_spec,
                    recipient: PreventionRecipientSpec::Any,
                    both_directions: true,
                }),
            )));
            return Ok(true);
        }
    }

    // Case 1a: `"Prevent all [combat] damage those creatures would deal [to <recipient>] this turn"`.
    if let Some(src) = source
        && is_obj_anaph(src)
        && acc_is_multi_perm_target
        && let Some(recipient) = lower_turn_prevention_recipient(target, acc, ctx)?
        && !matches!(recipient, PreventionRecipientSpec::Target)
    {
        acc.push(Instruction::ApplyContinuous(Box::new(
            ApplyContinuousSpec::prevent_damage(TurnPreventionSpec {
                combat_only,
                source: PreventionSourceSpec::AllPermanentTargets,
                recipient,
                both_directions: false,
            }),
        )));
        return Ok(true);
    }

    // Case 1b: `"Prevent all [combat] damage target <spell> would deal this turn"` (e.g. Dromoka's Command).
    if let Some(src @ v2::SubjectRef::TargetObject { .. }) = source
        && let Ok((bt @ BodyTarget::Spell { .. }, tc)) = atoms::lower_subject_to_target(src, ctx)
        && matches!(tc, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1))
        && let Some(recipient) = lower_turn_prevention_recipient(target, acc, ctx)?
        && !matches!(recipient, PreventionRecipientSpec::Target)
    {
        acc.register_target(bt, tc)?;
        acc.push(Instruction::ApplyContinuous(Box::new(
            ApplyContinuousSpec::prevent_damage(TurnPreventionSpec {
                combat_only,
                source: PreventionSourceSpec::TargetSpell,
                recipient,
                both_directions: false,
            }),
        )));
        return Ok(true);
    }

    // Case 2: `"a [color|creature] source of your choice"` -> `PreventionSourceSpec::ChosenSource`.
    let chosen_choice_filter = match source {
        Some(v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::ThatSource | v2::AnaphoraRef::ThatObject,
        )) if !acc.target_set && !ctx.in_trigger => Some(DamageSourceChoiceFilter::Any),
        Some(v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f)) => {
            is_chosen_damage_source_filter(f, ctx)
        }
        Some(v2::SubjectRef::Counted { filter: f, count })
            if !count.any_number
                && !count.up_to
                && value::lower_value_const(&count.count) == Some(1) =>
        {
            is_chosen_damage_source_filter(f, ctx)
        }
        _ => None,
    };
    if let Some(choice_filter) = chosen_choice_filter
        && let Some(recipient) = lower_turn_prevention_recipient(target, acc, ctx)?
    {
        acc.push(Instruction::ApplyContinuous(Box::new(
            ApplyContinuousSpec::prevent_damage(TurnPreventionSpec {
                combat_only,
                source: PreventionSourceSpec::ChosenSource(choice_filter),
                recipient,
                both_directions: false,
            }),
        )));
        return Ok(true);
    }

    Ok(false)
}

fn lower_prevent_damage(
    amount: Option<&v2::ValueExpr>,
    combat_only: bool,
    source: Option<&v2::SubjectRef>,
    target: Option<&v2::SubjectRef>,
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let dur = match duration {
        v2::Duration::Instant => ResolvedDuration::UntilEndOfTurn,
        other => atoms::lower_duration_with_ctx(other, ctx)?,
    };

    if amount.is_none() && combat_only && source.is_none() && target.is_none() {
        acc.push(Instruction::ApplyContinuous(Box::new(
            ApplyContinuousSpec::temporary_rule(
                TemporaryRuleKind::prevent_all_combat_damage(),
                dur,
            ),
        )));
        return Ok(());
    }

    if amount.is_none()
        && dur == ResolvedDuration::UntilEndOfTurn
        && try_lower_turn_prevention_spec(combat_only, source, target, acc, ctx)?
    {
        return Ok(());
    }

    if let Some(v2::SubjectRef::Compound(parts)) = source
        && amount.is_none()
        && !parts.is_empty()
    {
        for part in parts {
            lower_prevent_damage(amount, combat_only, Some(part), target, duration, acc, ctx)?;
        }
        return Ok(());
    }

    if let Some(expr) = amount {
        register_value_expr_player_targets(expr, acc, ctx)?;
    }
    let lowered_amount = amount
        .map(|expr| value::lower_value_expr(expr, ctx).map(Box::new))
        .transpose()?;

    if amount.is_none()
        && target.is_none()
        && !acc.target_set
        && matches!(
            source,
            Some(v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatSource
            ))
        )
    {
        let bound_q = if let Some(bid) = ctx.last_moved_binding {
            Some(ObjectQuery::Bound(bid))
        } else if ctx.in_trigger {
            Some(ObjectQuery::EffectSubject(Box::new(
                EffectSubject::TriggerSubject,
            )))
        } else {
            None
        };
        if let Some(q) = bound_q {
            let kind = if combat_only {
                spellwake_engine::characteristics::StaticDamageKind::CombatOnly
            } else {
                spellwake_engine::characteristics::StaticDamageKind::Any
            };
            let spec = ApplyContinuousSpec::static_rule(
                Some(q),
                StaticContinuousAbility::DamageRule {
                    id: ctx.alloc_static_id(),
                    rule: spellwake_engine::characteristics::StaticDamageRule::ModifyDamage {
                        source: None,
                        source_controller: PlayerRelation::AnyParticipant,
                        recipient: StaticDamageRecipient::Any,
                        kind,
                        op: spellwake_engine::characteristics::StaticDamageOp::PreventAll,
                    },
                },
                dur,
            );
            acc.push(Instruction::ApplyContinuous(Box::new(spec)));
            return Ok(());
        }
    }

    let allow_prevent_it_as_self = ctx.self_antecedent
        || (!ctx.is_spell_body
            && !ctx.in_trigger
            && !acc.target_set
            && ctx.last_moved_binding.is_none());

    let (source_filter, source_is_target, source_chosen_object) = match source {
        None => (None, false, false),
        Some(v2::SubjectRef::SelfObject) => (Some(EngineObjectFilter::self_object()), false, false),
        Some(v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Group(f)) => {
            register_filter_player_targets(f, acc, ctx)?;
            (Some(filter::lower_object_filter(f, ctx)?), false, false)
        }
        Some(subj @ v2::SubjectRef::TargetObject { .. }) => {
            let (bt, tc) = atoms::lower_subject_to_target(subj, ctx)?;
            acc.register_target(bt, tc)?;
            ctx.has_object_target = true;
            (None, true, false)
        }
        Some(v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::SameTarget,
        )) if acc.target_set => (None, true, false),
        Some(v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCreature | v2::AnaphoraRef::ThatPermanent,
        )) if allow_prevent_it_as_self => (Some(EngineObjectFilter::self_object()), false, false),
        Some(v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::ThatSource | v2::AnaphoraRef::ThatObject,
        )) if !acc.target_set
            && ctx.last_moved_binding.is_none()
            && ctx.in_loop_object.is_none()
            && !ctx.in_trigger =>
        {
            (None, false, true)
        }
        Some(_) => {
            return Err(LoweringError::Unsupported("v2:prevent-damage-source"));
        }
    };

    if let Some(v2::SubjectRef::Compound(parts)) = target
        && amount.is_none()
        && !parts.is_empty()
        && !parts.iter().any(atoms::subject_is_targeting)
    {
        for part in parts {
            lower_prevent_damage(amount, combat_only, source, Some(part), duration, acc, ctx)?;
        }
        return Ok(());
    }

    let mut divided = false;
    let recipient = match target {
        None => StaticDamageRecipient::Any,
        Some(v2::SubjectRef::Player(v2::PlayerRef::You)) => StaticDamageRecipient::Controller,
        Some(v2::SubjectRef::Player(v2::PlayerRef::EachOpponent)) => {
            StaticDamageRecipient::Opponents
        }
        Some(v2::SubjectRef::Player(v2::PlayerRef::EachPlayer)) => StaticDamageRecipient::Players,
        Some(v2::SubjectRef::Player(v2::PlayerRef::TargetPlayer)) => {
            acc.register_target(BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1))?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            StaticDamageRecipient::TargetAny
        }
        Some(v2::SubjectRef::Player(v2::PlayerRef::TargetOpponent)) => {
            acc.register_target(BodyTarget::SINGLE_OPPONENT, v2::TargetCount::Exact(1))?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            StaticDamageRecipient::TargetAny
        }
        Some(v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer))
            if ctx.last_player_target == Some(ResolvingPlayer::TargetPlayer)
                || (acc.target_set && matches!(acc.target, BodyTarget::Player { .. })) =>
        {
            StaticDamageRecipient::TargetAny
        }
        Some(v2::SubjectRef::SelfObject) => StaticDamageRecipient::SelfObject,
        Some(v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EnchantedCreature
            | v2::AnaphoraRef::EnchantedPermanent
            | v2::AnaphoraRef::EquippedCreature,
        )) => StaticDamageRecipient::AttachedHost,
        Some(v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::SameTarget,
        )) if acc.target_set => {
            if matches!(
                acc.target,
                BodyTarget::Player { .. } | BodyTarget::AnyTarget(_)
            ) {
                StaticDamageRecipient::TargetAny
            } else {
                StaticDamageRecipient::TargetObject
            }
        }
        Some(v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject,
        )) if ctx.attached_host_antecedent => StaticDamageRecipient::AttachedHost,
        Some(v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them))
            if acc.target_set
                && matches!(
                    acc.target,
                    BodyTarget::Player { .. } | BodyTarget::AnyTarget(_)
                ) =>
        {
            StaticDamageRecipient::TargetAny
        }
        Some(v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatObject,
        )) if allow_prevent_it_as_self => StaticDamageRecipient::SelfObject,
        Some(v2::SubjectRef::AnyTarget) => {
            acc.register_target(BodyTarget::SINGLE_ANY_TARGET, v2::TargetCount::Exact(1))?;
            StaticDamageRecipient::TargetAny
        }
        Some(v2::SubjectRef::AnyTargetCounted {
            count: v2::TargetCount::Exact(1),
            another: false,
        }) => {
            acc.register_target(BodyTarget::SINGLE_ANY_TARGET, v2::TargetCount::Exact(1))?;
            StaticDamageRecipient::TargetAny
        }
        Some(v2::SubjectRef::AnyTargetCounted {
            count: count @ (v2::TargetCount::AnyNumber | v2::TargetCount::UpTo(_)),
            another: false,
        }) if lowered_amount.is_some() => {
            acc.register_target(BodyTarget::SINGLE_ANY_TARGET, *count)?;
            divided = true;
            StaticDamageRecipient::TargetAny
        }
        Some(v2::SubjectRef::AnyTargetCounted { .. }) => {
            return Err(LoweringError::Unsupported("v2:prevent-damage-multi-target"));
        }
        Some(v2::SubjectRef::TargetPlayer {
            opponent_only,
            count,
        }) => {
            acc.register_target(
                BodyTarget::Player {
                    opponents_only: *opponent_only,
                },
                *count,
            )?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            StaticDamageRecipient::TargetAny
        }
        Some(subj @ v2::SubjectRef::TargetObject { .. }) => {
            let (bt, tc) = atoms::lower_subject_to_target(subj, ctx)?;
            acc.register_target(bt, tc)?;
            ctx.has_object_target = true;
            if let BodyTarget::MultiTarget(spec) = &acc.target
                && let Some(slot) = spec.slots.last()
            {
                StaticDamageRecipient::BoundTarget(slot.bind_to)
            } else {
                StaticDamageRecipient::TargetObject
            }
        }
        Some(v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Group(f)) => {
            register_filter_player_targets(f, acc, ctx)?;
            StaticDamageRecipient::MatchingPermanent(filter::lower_object_filter(f, ctx)?)
        }
        Some(subj @ v2::SubjectRef::Compound(parts))
            if parts.iter().any(atoms::subject_is_targeting) =>
        {
            let (bt, tc) = atoms::lower_subject_to_target(subj, ctx)?;
            acc.register_target(bt, tc)?;
            if let BodyTarget::MultiTarget(spec) = &acc.target
                && let Some(slot) = spec.slots.last()
            {
                StaticDamageRecipient::BoundTarget(slot.bind_to)
            } else {
                StaticDamageRecipient::TargetAny
            }
        }
        Some(v2::SubjectRef::Compound(parts)) if parts.len() == 2 => {
            if acc.target_set && is_anaphoric_permanent_or_player(parts) {
                StaticDamageRecipient::TargetAny
            } else {
                let player_part = parts.iter().find_map(|p| match p {
                    v2::SubjectRef::Player(pr) => Some(*pr),
                    _ => None,
                });
                let obj_filter_part = parts.iter().find_map(|p| match p {
                    v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) => {
                        Some(f)
                    }
                    _ => None,
                });
                if let (Some(pr), Some(f)) = (player_part, obj_filter_part) {
                    let players = match pr {
                        v2::PlayerRef::You => Some(PlayerRelation::Controller),
                        v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent => {
                            Some(PlayerRelation::Opponent)
                        }
                        v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => {
                            Some(PlayerRelation::AnyParticipant)
                        }
                        _ => None,
                    };
                    if let Some(players) = players {
                        register_filter_player_targets(f, acc, ctx)?;
                        let permanent = filter::lower_object_filter(f, ctx)?;
                        StaticDamageRecipient::MatchingPermanentOrPlayer { permanent, players }
                    } else {
                        return Err(LoweringError::Unsupported("v2:prevent-damage-target"));
                    }
                } else {
                    return Err(LoweringError::Unsupported("v2:prevent-damage-target"));
                }
            }
        }
        Some(_) => {
            return Err(LoweringError::Unsupported("v2:prevent-damage-target"));
        }
    };

    acc.push(Instruction::ApplyContinuous(Box::new(
        ApplyContinuousSpec::temporary_rule(
            TemporaryRuleKind::PreventDamageShield {
                amount: lowered_amount,
                source: source_filter,
                source_chosen_color: false,
                source_chosen_type: false,
                source_chosen_object,
                source_is_target,
                half_round_down: false,
                recipient,
                combat_only,
                one_shot: source_chosen_object && amount.is_none(),
                divided,
                followup: None,
            },
            dur,
        ),
    )));
    Ok(())
}

fn lower_adjust_life(
    player: v2::PlayerRef,
    amount: &v2::ValueExpr,
    op: v2::LifeOp,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if player == v2::PlayerRef::AnyOpponent {
        emit_choose_any_opponent(acc, ctx)?;
        return lower_adjust_life(v2::PlayerRef::ChosenPlayer, amount, op, acc, ctx);
    }
    if op == v2::LifeOp::Lose
        && let v2::ValueExpr::Div {
            expr: inner,
            denom: 2,
            rounding,
        } = amount
        && let v2::ValueExpr::PlayerStat {
            player: stat_player,
            stat: ast::PlayerStatKind::LifeTotal,
        } = inner.as_ref()
        && (*stat_player == player || *stat_player == v2::PlayerRef::ThatPlayer)
    {
        let ps = lower_player_selector(player, acc, ctx)?;
        if matches!(
            player,
            v2::PlayerRef::ItsController
                | v2::PlayerRef::ThatObjectController
                | v2::PlayerRef::ItsOwner
                | v2::PlayerRef::ThatSpellController
                | v2::PlayerRef::DefendingPlayer
                | v2::PlayerRef::ActivePlayer
                | v2::PlayerRef::EnchantedPlayer
                | v2::PlayerRef::ChosenPlayer
        ) && let Ok(rp) = atoms::lower_resolving_player(player, acc, ctx)
        {
            ctx.last_player_target = Some(rp);
        }
        acc.push(Instruction::AdjustLife(Box::new(
            AdjustLifeSpec::lose_half(ps, matches!(rounding, ast::Rounding::Up)),
        )));
        return Ok(());
    }
    if !ctx.in_loop_player
        && zone_op::is_multi_player_ref(player)
        && zone_op::value_expr_references_player_or_that_player(amount, player)
    {
        let group_sel = lower_player_selector(player, acc, ctx)?;
        let prev_loop = ctx.in_loop_player;
        ctx.in_loop_player = true;
        let sub_res = (|| {
            let mut sub_acc = BodyAcc::new();
            lower_adjust_life(v2::PlayerRef::ThatPlayer, amount, op, &mut sub_acc, ctx)?;
            sub_acc.into_body()
        })();
        ctx.in_loop_player = prev_loop;
        let sub_body = sub_res?;
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(group_sel),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(sub_body),
        });
        return Ok(());
    }
    let ps = lower_player_selector(player, acc, ctx)?;
    if matches!(
        player,
        v2::PlayerRef::ItsController
            | v2::PlayerRef::ThatObjectController
            | v2::PlayerRef::ItsOwner
            | v2::PlayerRef::ThatSpellController
            | v2::PlayerRef::DefendingPlayer
            | v2::PlayerRef::ActivePlayer
            | v2::PlayerRef::EnchantedPlayer
            | v2::PlayerRef::ChosenPlayer
    ) && let Ok(rp) = atoms::lower_resolving_player(player, acc, ctx)
    {
        ctx.last_player_target = Some(rp);
        sync_ctx_target_flags(acc, ctx);
    }

    let amt = if let v2::ValueExpr::ObjectStat { subject, stat } = amount
        && matches!(
            subject.as_ref(),
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCard
                    | v2::AnaphoraRef::ExiledObject
                    | v2::AnaphoraRef::TheExiledCard
            )
        )
        && ctx.last_moved_binding.is_none()
        && matches!(
            acc.instructions.last(),
            Some(Instruction::SearchLibrary { .. })
        ) {
        EngineValueExpr::QueryAggregate {
            query: Box::new(ObjectQuery::LastMoved),
            op: spellwake_engine::program::QueryAggregateOp::Stat {
                stat: atoms::lower_stat_kind(*stat),
                op: StatAggregate::Sum,
            },
        }
    } else if ctx.in_loop_player {
        let normalized = zone_op::normalize_loop_player_value_expr(amount);
        register_value_expr_player_targets(&normalized, acc, ctx)?;
        value::lower_value_expr(&normalized, ctx)?
    } else {
        register_value_expr_player_targets(amount, acc, ctx)?;
        value::lower_value_expr(amount, ctx)?
    };
    let engine_op = match op {
        v2::LifeOp::Gain => EngineLifeOp::Gain(amt),
        v2::LifeOp::Lose => EngineLifeOp::Lose(amt),
        v2::LifeOp::Set => EngineLifeOp::Set(amt),
    };
    acc.push(Instruction::AdjustLife(Box::new(AdjustLifeSpec::new(
        ps, engine_op,
    ))));
    Ok(())
}

fn lower_prompt_choice(
    chooser: v2::PlayerRef,
    kind: &v2::ChoiceKind,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if chooser == v2::PlayerRef::AnyOpponent {
        emit_choose_any_opponent(acc, ctx)?;
        return lower_prompt_choice(v2::PlayerRef::ChosenPlayer, kind, acc, ctx);
    }
    if !ctx.in_loop_player
        && matches!(
            chooser,
            v2::PlayerRef::EachPlayer
                | v2::PlayerRef::EachOpponent
                | v2::PlayerRef::EachOtherPlayer
                | v2::PlayerRef::EachOtherOpponent
        )
    {
        let selector = lower_player_selector(chooser, acc, ctx)?;
        let prev = ctx.in_loop_player;
        ctx.in_loop_player = true;
        let sub_res = (|| {
            let mut sub_acc = BodyAcc::new();
            lower_prompt_choice(v2::PlayerRef::ThatPlayer, kind, &mut sub_acc, ctx)?;
            sub_acc.into_body()
        })();
        ctx.in_loop_player = prev;
        let mut sub_body = sub_res?;
        for op in &mut sub_body.instructions {
            if let Instruction::PromptChoice(spec) = op
                && let PromptDomain::Objects {
                    ref mut append_bindings,
                    ..
                } = spec.domain
            {
                *append_bindings = true;
                acc.push(Instruction::BindEnv {
                    binding: spec.bind_to,
                    value: Box::new(ExecValue::Objects(Vec::new())),
                });
                if let Some(unchosen_slot) = spec.bind_unchosen {
                    acc.push(Instruction::BindEnv {
                        binding: unchosen_slot,
                        value: Box::new(ExecValue::Objects(Vec::new())),
                    });
                }
            }
        }
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(selector),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(sub_body),
        });
        return Ok(());
    }
    let chooser_sel = lower_player_selector(chooser, acc, ctx)?;
    match kind {
        v2::ChoiceKind::ChooseCharacteristic(ck) => {
            let domain = match ck {
                v2::CharacteristicKind::Color => PromptDomain::color(),
                v2::CharacteristicKind::CardType => PromptDomain::card_type(Vec::new()),
                v2::CharacteristicKind::CreatureType => PromptDomain::Subtype {
                    kind: SubtypeChoiceKind::Creature,
                    excluding: BTreeSet::new(),
                    legacy_slot: Some(CreatureTypeSlot::new(
                        mutation::next_free_creature_type_slot_ordinal(acc),
                    )),
                },
                v2::CharacteristicKind::BasicLandType => PromptDomain::basic_land_type(),
                v2::CharacteristicKind::CardName => PromptDomain::card_name(false),
                v2::CharacteristicKind::NonlandCardName => PromptDomain::card_name(true),
                v2::CharacteristicKind::NonbasicLandCardName => PromptDomain::card_name(false),
                v2::CharacteristicKind::LandType => {
                    return Err(LoweringError::Unsupported("v2:choice-land-type"));
                }
                v2::CharacteristicKind::ColorWord => {
                    return Err(LoweringError::Unsupported("v2:choice-color-word"));
                }
                v2::CharacteristicKind::OddOrEven => {
                    PromptDomain::labeled_option(vec!["Odd".to_string(), "Even".to_string()])
                }
                v2::CharacteristicKind::BasicLandTypes(_) => {
                    return Err(LoweringError::Unsupported(
                        "v2:choice-multiple-basic-land-types",
                    ));
                }
                v2::CharacteristicKind::BinaryMode => {
                    return Err(LoweringError::Unsupported("v2:choice-binary-mode"));
                }
                v2::CharacteristicKind::Number => PromptDomain::Number {
                    min: Box::new(EngineValueExpr::literal(0)),
                    max: Box::new(EngineValueExpr::literal(i64::from(i32::MAX))),
                },
                v2::CharacteristicKind::PlaneswalkerType => PromptDomain::Subtype {
                    kind: SubtypeChoiceKind::Planeswalker,
                    excluding: BTreeSet::new(),
                    legacy_slot: None,
                },
                v2::CharacteristicKind::PermanentType => PromptDomain::card_type(vec![
                    CardType::Artifact,
                    CardType::Battle,
                    CardType::Creature,
                    CardType::Enchantment,
                    CardType::Land,
                    CardType::Planeswalker,
                ]),
                v2::CharacteristicKind::CreatureCardName => {
                    return Err(LoweringError::Unsupported("v2:choice-creature-card-name"));
                }
                v2::CharacteristicKind::NonbasicLandType => {
                    return Err(LoweringError::Unsupported("v2:choice-nonbasic-land-type"));
                }
                v2::CharacteristicKind::Direction => {
                    return Err(LoweringError::Unsupported("v2:choice-direction"));
                }
                v2::CharacteristicKind::ArtifactCardName => {
                    return Err(LoweringError::Unsupported("v2:choice-artifact-card-name"));
                }
                v2::CharacteristicKind::EnchantmentCardName => {
                    return Err(LoweringError::Unsupported(
                        "v2:choice-enchantment-card-name",
                    ));
                }
                v2::CharacteristicKind::InstantOrSorceryCardName => {
                    return Err(LoweringError::Unsupported(
                        "v2:choice-instant-or-sorcery-card-name",
                    ));
                }
                v2::CharacteristicKind::LandCardName => {
                    return Err(LoweringError::Unsupported("v2:choice-land-card-name"));
                }
                v2::CharacteristicKind::NonartifactNonlandCardName => {
                    return Err(LoweringError::Unsupported(
                        "v2:choice-nonartifact-nonland-card-name",
                    ));
                }
                v2::CharacteristicKind::Letter => {
                    return Err(LoweringError::Unsupported("v2:stage4c:choice-letter"));
                }
                v2::CharacteristicKind::NumberInRange { min, max } => PromptDomain::Number {
                    min: Box::new(EngineValueExpr::literal(i64::from(*min))),
                    max: Box::new(EngineValueExpr::literal(i64::from(*max))),
                },
                v2::CharacteristicKind::NumberAtLeast(min_v) => PromptDomain::Number {
                    min: Box::new(EngineValueExpr::literal(i64::from(*min_v))),
                    max: Box::new(EngineValueExpr::literal(i64::from(i32::MAX))),
                },
                v2::CharacteristicKind::NumberAtMost(max) => PromptDomain::Number {
                    min: Box::new(EngineValueExpr::literal(0)),
                    max: Box::new(EngineValueExpr::literal(i64::from(*max))),
                },
            };
            if matches!(
                ck,
                v2::CharacteristicKind::Number
                    | v2::CharacteristicKind::NumberInRange { .. }
                    | v2::CharacteristicKind::NumberAtLeast(_)
                    | v2::CharacteristicKind::NumberAtMost(_)
            ) {
                ctx.has_chosen_number = true;
            }
            let bind_to = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: chooser_sel,
                domain,
                category: ChoiceCategory::Generic,
                bind_to,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            Ok(())
        }
        v2::ChoiceKind::ChooseBranch(branches) => lower_option_branches(
            chooser_sel,
            branches,
            ChoiceCategory::Modal,
            1,
            1,
            false,
            acc,
            ctx,
        ),
        v2::ChoiceKind::VillainousChoice { options } => lower_option_branches(
            chooser_sel,
            options,
            ChoiceCategory::VillainousChoice,
            1,
            1,
            false,
            acc,
            ctx,
        ),
        v2::ChoiceKind::Modal { count, modes } => {
            let mode_count = u8::try_from(modes.len())
                .map_err(|_| LoweringError::Unsupported("v2:modal-too-many-modes"))?;
            let (min, max, allow_repeat) = match count {
                v2::ChoiceCount::Exact(n) => (*n, *n, false),
                v2::ChoiceCount::UpTo(n) => (0, *n, false),
                v2::ChoiceCount::OneOrBoth => (1, 2.min(mode_count), false),
                v2::ChoiceCount::OneOrMore => (1, mode_count, false),
                v2::ChoiceCount::AnyNumber => (0, mode_count, false),
                v2::ChoiceCount::Repeatable(n) => (*n, *n, true),
                v2::ChoiceCount::RepeatableUpTo(n) => (0, *n, true),
                v2::ChoiceCount::VariableX => {
                    return Err(LoweringError::Unsupported("v2:modal-variable-x"));
                }
                v2::ChoiceCount::UniqueOne
                | v2::ChoiceCount::UniqueOnePerTurn
                | v2::ChoiceCount::RepeatableX
                | v2::ChoiceCount::OneOrBothWithCommander => {
                    return Err(LoweringError::Unsupported("v2:modal-extended-choice-count"));
                }
                v2::ChoiceCount::RandomOne => {
                    return Err(LoweringError::Unsupported("v2:modal-random-one"));
                }
                v2::ChoiceCount::Random(_) => {
                    return Err(LoweringError::Unsupported("v2:modal-random-count"));
                }
                v2::ChoiceCount::UpToX => {
                    return Err(LoweringError::Unsupported("v2:modal-up-to-x"));
                }
                v2::ChoiceCount::UpToThatMany => {
                    return Err(LoweringError::Unsupported("v2:modal-up-to-that-many"));
                }
                v2::ChoiceCount::UniqueOneNotChosen => {
                    return Err(LoweringError::Unsupported("v2:modal-unique-one-not-chosen"));
                }
                v2::ChoiceCount::RepeatableUpToX => {
                    return Err(LoweringError::Unsupported("v2:modal-repeatable-up-to-x"));
                }
                v2::ChoiceCount::EachModeDifferentPlayer { .. } => {
                    return Err(LoweringError::Unsupported(
                        "v2:modal-each-mode-different-player",
                    ));
                }
            };
            let bodies: Vec<Vec<v2::Effect>> = modes.iter().map(|m| m.body.clone()).collect();
            lower_option_branches(
                chooser_sel,
                &bodies,
                ChoiceCategory::Modal,
                min,
                max,
                allow_repeat,
                acc,
                ctx,
            )
        }
        v2::ChoiceKind::Spree { .. } => Err(LoweringError::Unsupported("v2:choice-spree-inline")),
        v2::ChoiceKind::ChooseObject(subj) => {
            match subj {
                v2::SubjectRef::Player(p) => {
                    let selector = match p {
                        v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent => {
                            PlayerSelector::Group(AffectedPlayers::EachOpponent)
                        }
                        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer => {
                            PlayerSelector::Group(AffectedPlayers::EachPlayer)
                        }
                        v2::PlayerRef::EachOtherPlayer => {
                            PlayerSelector::Group(AffectedPlayers::EachOtherPlayer)
                        }
                        v2::PlayerRef::EachOtherOpponent => PlayerSelector::EachOtherOpponent,
                        other => lower_player_selector(*other, acc, ctx)?,
                    };
                    let bind_to = ctx.alloc_binding()?;
                    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                        chooser: chooser_sel,
                        domain: PromptDomain::Players {
                            selector,
                            min: 1,
                            max: 1,
                            random: false,
                        },
                        category: ChoiceCategory::Generic,
                        bind_to,
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: false,
                        option_branches: Vec::new(),
                    })));
                    ctx.last_player_target = Some(ResolvingPlayer::ChosenPlayer);
                    return Ok(());
                }
                v2::SubjectRef::TargetPlayer {
                    opponent_only,
                    count,
                } => {
                    acc.register_target(
                        BodyTarget::Player {
                            opponents_only: *opponent_only,
                        },
                        *count,
                    )?;
                    ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                    return Ok(());
                }
                v2::SubjectRef::PlayerWithCondition { player, condition }
                    if matches!(
                        player,
                        v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
                    ) && (!acc.target_set
                        || matches!(acc.target, BodyTarget::MultiTarget(_)))
                        && let Some(ptf) = atoms::extract_oath_player_target_filter(condition) =>
                {
                    let slot = ctx.alloc_binding()?;
                    acc.register_multi_slot(TargetSlotSpec::single(
                        SingleTargetKind::PlayerFiltered(ptf),
                        slot,
                    ))?;
                    ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                    return Ok(());
                }
                other if atoms::is_player_subject(other) => {
                    let selector = atoms::lower_subject_to_player_selector(other, acc, ctx)?;
                    let bind_to = ctx.alloc_binding()?;
                    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                        chooser: chooser_sel,
                        domain: PromptDomain::Players {
                            selector,
                            min: 1,
                            max: 1,
                            random: false,
                        },
                        category: ChoiceCategory::Generic,
                        bind_to,
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: false,
                        option_branches: Vec::new(),
                    })));
                    ctx.last_player_target = Some(ResolvingPlayer::ChosenPlayer);
                    return Ok(());
                }
                v2::SubjectRef::AnyTargetCounted { count, another } => {
                    if !*another && !acc.target_set && matches!(count, v2::TargetCount::Exact(1)) {
                        acc.register_target(
                            BodyTarget::SINGLE_ANY_TARGET,
                            v2::TargetCount::Exact(1),
                        )?;
                        sync_ctx_target_flags(acc, ctx);
                        ctx.last_moved_binding = None;
                        return Ok(());
                    }
                    if !acc.target_set || matches!(acc.target, BodyTarget::MultiTarget(_)) {
                        let (min, max) = atoms::lower_target_count_bounds(*count)?;
                        let slot_id = ctx.alloc_binding()?;
                        let mut slot = TargetSlotSpec::new(
                            SingleTargetKind::SINGLE_ANY_TARGET,
                            min,
                            max,
                            slot_id,
                        );
                        if *another
                            && let BodyTarget::MultiTarget(spec) = &acc.target
                            && !spec.slots.is_empty()
                        {
                            let prev_idx = u8::try_from(spec.slots.len() - 1).map_err(|_| {
                                LoweringError::Unsupported("v2:multiple-distinct-targets")
                            })?;
                            slot =
                                slot.with_relation(TargetSlotRelation::DistinctFromSlot(prev_idx));
                        }
                        acc.register_multi_slot(slot)?;
                        ctx.has_object_target = true;
                        ctx.last_moved_binding = Some(slot_id);
                        return Ok(());
                    }
                    return Err(LoweringError::Unsupported("v2:multiple-distinct-targets"));
                }
                v2::SubjectRef::Compound(parts)
                    if parts.len() >= 2
                        && (!acc.target_set
                            || matches!(acc.target, BodyTarget::MultiTarget(_)))
                        && parts.iter().all(|p| {
                            matches!(
                                p,
                                v2::SubjectRef::TargetPlayer { .. }
                                    | v2::SubjectRef::TargetObject { .. }
                                    | v2::SubjectRef::AnyTarget
                                    | v2::SubjectRef::AnyTargetCounted { .. }
                            )
                        }) =>
                {
                    let mut player_slot_idx: Option<u8> = None;
                    let mut last_obj_slot: Option<BindingId> = None;
                    let mut prev_slot_idx: Option<u8> = None;
                    for part in parts {
                        match part {
                            v2::SubjectRef::TargetPlayer {
                                opponent_only,
                                count,
                            } => {
                                let (min, max) = atoms::lower_target_count_bounds(*count)?;
                                let sid = ctx.alloc_binding()?;
                                let mut slot = TargetSlotSpec::new(
                                    SingleTargetKind::Player {
                                        opponents_only: *opponent_only,
                                    },
                                    min,
                                    max,
                                    sid,
                                );
                                if let Some(prev_p) = player_slot_idx {
                                    slot = slot.with_relation(
                                        TargetSlotRelation::DistinctFromSlot(prev_p),
                                    );
                                }
                                let idx = acc.register_multi_slot(slot)?;
                                if player_slot_idx.is_none() {
                                    player_slot_idx = Some(idx);
                                }
                                prev_slot_idx = Some(idx);
                                ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                            }
                            v2::SubjectRef::TargetObject {
                                filter: raw_f,
                                count,
                                another,
                            } => {
                                let mut f = (**raw_f).clone();
                                let refs_that_player_ctrl = matches!(
                                    f.controller,
                                    Some(ast::ControllerRelation::ThatPlayer)
                                );
                                let refs_that_player_gy = f.zones.iter().any(|z| {
                                    z.zone == v2::ZoneKind::Graveyard
                                        && z.owner == v2::ZoneOwner::ThatPlayer
                                });
                                if refs_that_player_ctrl && player_slot_idx.is_some() {
                                    f.controller = None;
                                }
                                if refs_that_player_gy && player_slot_idx.is_some() {
                                    for z in &mut f.zones {
                                        if z.zone == v2::ZoneKind::Graveyard
                                            && z.owner == v2::ZoneOwner::ThatPlayer
                                        {
                                            z.owner = v2::ZoneOwner::Any;
                                        }
                                    }
                                }
                                let clean_part = v2::SubjectRef::TargetObject {
                                    filter: Box::new(f),
                                    count: *count,
                                    another: *another,
                                };
                                let (bt, tc) = atoms::lower_subject_to_target(&clean_part, ctx)?;
                                let Some(kind) = SingleTargetKind::from_body_target(&bt) else {
                                    return Err(LoweringError::Unsupported(
                                        "v2:target:compound-subject",
                                    ));
                                };
                                let (min, max) = atoms::lower_target_count_bounds(tc)?;
                                let sid = ctx.alloc_binding()?;
                                let mut slot = TargetSlotSpec::new(kind, min, max, sid);
                                if let Some(p_idx) = player_slot_idx {
                                    if refs_that_player_ctrl {
                                        slot = slot.with_relation(
                                            TargetSlotRelation::SameControllerAsSlot(p_idx),
                                        );
                                    }
                                    if refs_that_player_gy {
                                        slot = slot.with_relation(
                                            TargetSlotRelation::OwnedByPlayerSlot(p_idx),
                                        );
                                    }
                                }
                                if *another && let Some(prev) = prev_slot_idx {
                                    slot = slot
                                        .with_relation(TargetSlotRelation::DistinctFromSlot(prev));
                                }
                                let idx = acc.register_multi_slot(slot)?;
                                prev_slot_idx = Some(idx);
                                last_obj_slot = Some(sid);
                                ctx.has_object_target = true;
                            }
                            v2::SubjectRef::AnyTarget => {
                                let sid = ctx.alloc_binding()?;
                                let idx = acc.register_multi_slot(TargetSlotSpec::single(
                                    SingleTargetKind::SINGLE_ANY_TARGET,
                                    sid,
                                ))?;
                                prev_slot_idx = Some(idx);
                                last_obj_slot = Some(sid);
                                ctx.has_object_target = true;
                            }
                            v2::SubjectRef::AnyTargetCounted { count, another } => {
                                let (min, max) = atoms::lower_target_count_bounds(*count)?;
                                let sid = ctx.alloc_binding()?;
                                let mut slot = TargetSlotSpec::new(
                                    SingleTargetKind::SINGLE_ANY_TARGET,
                                    min,
                                    max,
                                    sid,
                                );
                                if *another && let Some(prev) = prev_slot_idx {
                                    slot = slot
                                        .with_relation(TargetSlotRelation::DistinctFromSlot(prev));
                                }
                                let idx = acc.register_multi_slot(slot)?;
                                prev_slot_idx = Some(idx);
                                last_obj_slot = Some(sid);
                                ctx.has_object_target = true;
                            }
                            _ => {}
                        }
                    }
                    ctx.last_moved_binding = last_obj_slot;
                    return Ok(());
                }
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget) if acc.target_set => {
                    if let BodyTarget::MultiTarget(spec) = &acc.target
                        && let Some(slot) = spec.slots.last()
                    {
                        ctx.last_moved_binding = Some(slot.bind_to);
                        ctx.has_object_target = true;
                    }
                    return Ok(());
                }
                v2::SubjectRef::TargetObject {
                    filter,
                    count,
                    another,
                } if atoms::has_target_filter_extras(filter, *count, ctx) => {
                    let slot_id =
                        atoms::register_target_object_slot(filter, *count, *another, acc, ctx)?;
                    sync_ctx_target_flags(acc, ctx);
                    ctx.last_moved_binding = Some(slot_id);
                    return Ok(());
                }
                v2::SubjectRef::TargetObject { .. } | v2::SubjectRef::AnyTarget => {
                    // "Choose [up to N / any number of] target <objects>" selects targets on cast;
                    // register the target on `acc` and clear `last_moved_binding` so downstream
                    // anaphora (`it`/`them`/`those cards`) binds directly to `ObjectQuery::Targets`.
                    let (bt, tc) = atoms::lower_subject_to_target(subj, ctx)?;
                    acc.register_target(bt, tc)?;
                    sync_ctx_target_flags(acc, ctx);
                    ctx.last_moved_binding = None;
                    return Ok(());
                }
                _ => {}
            }
            let (query, min, max, constraint, max_total_power) = match subj {
                v2::SubjectRef::OneOfThem(val_expr) => {
                    let q = if let Some(slot) = ctx.resolve_one_of_them_binding() {
                        ObjectQuery::Bound(slot)
                    } else if let Some(slot) = ctx.last_moved_binding {
                        ObjectQuery::Bound(slot)
                    } else if let Some(prior_q) = resolve_prior_objects_fallback(acc, ctx) {
                        prior_q
                    } else if ctx.link_exiles_to_source {
                        ObjectQuery::LinkedExile { group: None }
                    } else {
                        return Err(LoweringError::Unsupported("v2:subject:one-of-them"));
                    };
                    register_value_expr_player_targets(val_expr, acc, ctx)?;
                    let amt = value::lower_value_expr(val_expr, ctx)?;
                    (q, amt.clone(), amt, None, None)
                }
                v2::SubjectRef::Counted { filter: f, count } => {
                    let has_among_prior = f
                        .predicates
                        .iter()
                        .any(|p| matches!(p, v2::FilterPredicate::AmongPriorCards));
                    let mut f_clean = f.as_ref().clone();
                    if has_among_prior {
                        f_clean
                            .predicates
                            .retain(|p| !matches!(p, v2::FilterPredicate::AmongPriorCards));
                    }
                    let max_total_power = if let Some((cmp_op, bound_val)) =
                        extract_max_total_power_bound(&mut f_clean.stat_bounds)
                    {
                        register_value_expr_player_targets(&bound_val, acc, ctx)?;
                        let lowered = value::lower_value_expr(&bound_val, ctx)?;
                        let adjusted = match cmp_op {
                            ast::CompareOp::Le => lowered,
                            ast::CompareOp::Lt => match value::lower_value_const(&bound_val) {
                                Some(n) => EngineValueExpr::literal(i64::from(n.saturating_sub(1))),
                                None => EngineValueExpr::Sub(
                                    Box::new(lowered),
                                    Box::new(EngineValueExpr::literal(1)),
                                ),
                            },
                            _ => {
                                return Err(LoweringError::Unsupported(
                                    "v2:filter:dynamic-power-bound",
                                ));
                            }
                        };
                        Some(Box::new(adjusted))
                    } else {
                        None
                    };
                    let constraint = if f_clean.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) {
                        f_clean.flags.0 &= !v2::FilterFlags::DIFFERENT_NAMES.0;
                        Some(SelectionConstraint::DistinctNames)
                    } else if f_clean.flags.contains(v2::FilterFlags::DIFFERENT_POWERS) {
                        f_clean.flags.0 &= !v2::FilterFlags::DIFFERENT_POWERS.0;
                        Some(SelectionConstraint::DistinctPowers)
                    } else {
                        None
                    };
                    register_filter_player_targets(&f_clean, acc, ctx)?;
                    let ef = filter::lower_object_filter(&f_clean, ctx)?;
                    let q = if has_among_prior {
                        if let Some(src_slot) = ctx.last_moved_binding {
                            ObjectQuery::BoundFiltered {
                                binding: src_slot,
                                filter: Box::new(ef),
                            }
                        } else if let Some(prior_q) = resolve_prior_objects_fallback(acc, ctx) {
                            if ef == EngineObjectFilter::any() {
                                prior_q
                            } else {
                                ObjectQuery::Filtered {
                                    source: Box::new(prior_q),
                                    filter: Box::new(ef),
                                }
                            }
                        } else {
                            return Err(LoweringError::Unsupported(
                                "v2:filter:pred:among-prior-cards",
                            ));
                        }
                    } else {
                        let zone = if f_clean.zones.is_empty() {
                            QueryZone::Battlefield
                        } else if f_clean.zones.len() == 1 {
                            atoms::lower_zone_ref(f_clean.zones[0], acc, ctx)?
                        } else {
                            return Err(LoweringError::Unsupported("v2:choose-object-multi-zone"));
                        };
                        ObjectQuery::zone(zone, ef)
                    };
                    let max_e = if count.any_number {
                        EngineValueExpr::literal(i64::from(u16::MAX))
                    } else {
                        register_value_expr_player_targets(&count.count, acc, ctx)?;
                        value::lower_value_expr(&count.count, ctx)?
                    };
                    let min_e = if count.up_to || count.any_number {
                        EngineValueExpr::literal(0)
                    } else {
                        max_e.clone()
                    };
                    (q, min_e, max_e, constraint, max_total_power)
                }
                other => {
                    let q = atoms::lower_subject_to_query(other, acc, ctx)?;
                    (
                        q,
                        EngineValueExpr::literal(1),
                        EngineValueExpr::literal(1),
                        None,
                        None,
                    )
                }
            };
            let bind_to = ctx.alloc_binding()?;
            let bind_unchosen = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: chooser_sel,
                domain: PromptDomain::Objects {
                    query,
                    min: Box::new(min),
                    max: Box::new(max),
                    constraint,
                    max_total_power,
                    hidden: false,
                    append_bindings: false,
                },
                category: ChoiceCategory::Generic,
                bind_to,
                bind_unchosen: Some(bind_unchosen),
                tag_partition: None,
                auto_resolve_trivial: true,
                option_branches: Vec::new(),
            })));
            ctx.last_moved_binding = Some(bind_to);
            ctx.last_unchosen_binding = Some(bind_unchosen);
            Ok(())
        }
        v2::ChoiceKind::ChooseKeywordAndGrant {
            subject,
            keywords,
            duration,
        } => {
            if keywords.len() < 2 || keywords.len() > usize::from(u8::MAX) {
                return Err(LoweringError::Unsupported(
                    "v2:choose-keyword-and-grant-count",
                ));
            }
            let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
            let query = atoms::lower_subject_to_query(subject, acc, ctx)?;
            let mut labels = Vec::with_capacity(keywords.len());
            let mut option_branches = Vec::with_capacity(keywords.len());
            use spellwake_engine::characteristics::KeywordAbility;
            let mut push_kw_branch = |label: String, engine_kw: KeywordAbility| {
                labels.push(label);
                option_branches.push(ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::ApplyContinuous(Box::new(
                        ApplyContinuousSpec::resolved_parts(
                            query.clone(),
                            ResolvedPartsSpec(vec![ResolvedPartSpec::Abilities(
                                AbilityChange::grant_keywords([engine_kw]),
                            )]),
                            dur.clone(),
                        ),
                    ))],
                ));
            };
            for kw in keywords {
                if kw.kind == v2::KeywordKind::Protection
                    && matches!(kw.param, Some(v2::KeywordParam::ChosenColor))
                {
                    for (label, engine_kw) in [
                        ("ProtectionFromWhite", KeywordAbility::ProtectionFromWhite),
                        ("ProtectionFromBlue", KeywordAbility::ProtectionFromBlue),
                        ("ProtectionFromBlack", KeywordAbility::ProtectionFromBlack),
                        ("ProtectionFromRed", KeywordAbility::ProtectionFromRed),
                        ("ProtectionFromGreen", KeywordAbility::ProtectionFromGreen),
                    ] {
                        push_kw_branch(label.to_string(), engine_kw);
                    }
                    continue;
                }
                let engine_kw = atoms::lower_keyword_ability(kw, ctx)?;
                push_kw_branch(format!("{:?}", kw.kind), engine_kw);
            }
            let bind_to = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: chooser_sel,
                domain: PromptDomain::Options {
                    labels,
                    min: 1,
                    max: 1,
                    allow_repeat: false,
                    secret: false,
                    exclude_used_on_source: false,
                    dynamic_count: None,
                },
                category: ChoiceCategory::Generic,
                bind_to,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches,
            })));
            Ok(())
        }
        v2::ChoiceKind::ChooseCounterFromList { subject, kinds } => {
            if kinds.is_empty() || kinds.len() > usize::from(u8::MAX) {
                return Err(LoweringError::Unsupported(
                    "v2:choose-counter-from-list-count",
                ));
            }
            let query = if let v2::SubjectRef::Counted { filter, count } = subject {
                let is_battlefield = filter.zones.is_empty()
                    || matches!(
                        filter.zones.as_slice(),
                        [v2::ZoneRef {
                            zone: v2::ZoneKind::Battlefield,
                            ..
                        }]
                    );
                if !is_battlefield
                    || filter.any_spell
                    || filter.is_ability
                    || (filter.any_card
                        && filter.all_types.is_empty()
                        && filter.any_types.is_empty())
                {
                    return Err(LoweringError::Unsupported(
                        "v2:choose-counter-from-list-non-battlefield",
                    ));
                }
                if filter.flags.contains(v2::FilterFlags::AT_RANDOM) {
                    return Err(LoweringError::Unsupported(
                        "v2:choose-counter-from-list-random",
                    ));
                }
                let mut f_clean = (**filter).clone();
                let constraint = if f_clean.flags.contains(v2::FilterFlags::DIFFERENT_NAMES) {
                    f_clean.flags.0 &= !v2::FilterFlags::DIFFERENT_NAMES.0;
                    Some(SelectionConstraint::DistinctNames)
                } else if f_clean.flags.contains(v2::FilterFlags::DIFFERENT_POWERS) {
                    f_clean.flags.0 &= !v2::FilterFlags::DIFFERENT_POWERS.0;
                    Some(SelectionConstraint::DistinctPowers)
                } else {
                    None
                };
                register_filter_player_targets(&f_clean, acc, ctx)?;
                let ef = atoms::lower_object_filter_resolving_attached_target(&f_clean, acc, ctx)?;
                let (min_e, max_e) = if count.any_number {
                    (
                        EngineValueExpr::literal(0),
                        EngineValueExpr::literal(i64::from(u16::MAX)),
                    )
                } else {
                    register_value_expr_player_targets(&count.count, acc, ctx)?;
                    let max_v = value::lower_value_expr(&count.count, ctx)?;
                    let min_v = if count.up_to {
                        EngineValueExpr::literal(0)
                    } else {
                        max_v.clone()
                    };
                    (min_v, max_v)
                };
                let chosen_slot = ctx.alloc_binding()?;
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: chooser_sel.clone(),
                    domain: PromptDomain::Objects {
                        query: ObjectQuery::zone(QueryZone::Battlefield, ef),
                        min: Box::new(min_e),
                        max: Box::new(max_e),
                        constraint,
                        max_total_power: None,
                        hidden: false,
                        append_bindings: false,
                    },
                    category: ChoiceCategory::Generic,
                    bind_to: chosen_slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: true,
                    option_branches: Vec::new(),
                })));
                ObjectQuery::Bound(chosen_slot)
            } else {
                atoms::lower_subject_to_query(subject, acc, ctx)?
            };
            if kinds.len() == 1 {
                let engine_kind = atoms::lower_counter_kind(&kinds[0])?;
                acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                    query,
                    EngineObjectMutation::Counters(CounterOp::Add {
                        kind: engine_kind,
                        amount: EngineValueExpr::literal(1),
                    }),
                ))));
                return Ok(());
            }
            let mut labels = Vec::with_capacity(kinds.len());
            let mut option_branches = Vec::with_capacity(kinds.len());
            for kind in kinds {
                let engine_kind = atoms::lower_counter_kind(kind)?;
                labels.push(format!("{kind:?}"));
                option_branches.push(ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        query.clone(),
                        EngineObjectMutation::Counters(CounterOp::Add {
                            kind: engine_kind,
                            amount: EngineValueExpr::literal(1),
                        }),
                    )))],
                ));
            }
            let bind_to = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: chooser_sel,
                domain: PromptDomain::Options {
                    labels,
                    min: 1,
                    max: 1,
                    allow_repeat: false,
                    secret: false,
                    exclude_used_on_source: false,
                    dynamic_count: None,
                },
                category: ChoiceCategory::Generic,
                bind_to,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches,
            })));
            Ok(())
        }
        v2::ChoiceKind::ChooseAbilitiesFromList { .. } => {
            Err(LoweringError::Unsupported("v2:choice-abilities-from-list"))
        }
        v2::ChoiceKind::ModalConditionalUpgrade { .. } => Err(LoweringError::Unsupported(
            "v2:choice-modal-conditional-upgrade",
        )),
        v2::ChoiceKind::ChooseColorOfFilter(_) => {
            Err(LoweringError::Unsupported("v2:choice-color-of-filter"))
        }
        v2::ChoiceKind::ChooseNumberWithMin(_) => {
            Err(LoweringError::Unsupported("v2:choice-number-with-min"))
        }
        v2::ChoiceKind::ChooseSharedCardTypeAmongCraftCards { .. } => Err(
            LoweringError::Unsupported("v2:choice-shared-card-type-among-craft-cards"),
        ),
        v2::ChoiceKind::ChooseNamedOptions(labels) => {
            if labels.is_empty() || labels.len() > usize::from(u8::MAX) {
                return Err(LoweringError::Unsupported("v2:choice-named-options-count"));
            }
            let bind_to = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: chooser_sel,
                domain: PromptDomain::Options {
                    labels: labels.clone(),
                    min: 1,
                    max: 1,
                    allow_repeat: false,
                    secret: false,
                    exclude_used_on_source: false,
                    dynamic_count: None,
                },
                category: ChoiceCategory::Generic,
                bind_to,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            Ok(())
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn lower_option_branches(
    chooser: PlayerSelector,
    branches: &[Vec<v2::Effect>],
    category: ChoiceCategory,
    min: u8,
    max: u8,
    allow_repeat: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if branches.len() < 2 || branches.len() > usize::from(u8::MAX) {
        return Err(LoweringError::Unsupported("v2:choice-branch-count"));
    }
    if min > max || (!allow_repeat && usize::from(max) > branches.len()) {
        return Err(LoweringError::Unsupported("v2:choice-branch-bounds"));
    }
    let had_outer_target = acc.target_set;
    if ctx.last_moved_binding.is_none()
        && !had_outer_target
        && branches.iter().any(|b| body_uses_object_anaphora(b))
    {
        let prior_q = match acc.instructions.last() {
            Some(Instruction::CreateTokens { .. }) => Some(ObjectQuery::CreatedTokens),
            Some(Instruction::SearchLibrary { .. }) => Some(ObjectQuery::LastMoved),
            _ => None,
        };
        if let Some(pq) = prior_q {
            let slot = ctx.alloc_binding()?;
            let mut bind_spec = ZoneOpSpec::move_all(pq, EngineZoneDest::None);
            bind_spec.bind_moved = Some(slot);
            acc.push(Instruction::ZoneOp(Box::new(bind_spec)));
            ctx.last_moved_binding = Some(slot);
        }
    }
    let mut labels = Vec::with_capacity(branches.len());
    let mut branch_accs: Vec<BodyAcc> = Vec::with_capacity(branches.len());
    let mut branch_ok_slots = Vec::with_capacity(branches.len());
    let mut branch_moved_slots = Vec::with_capacity(branches.len());
    let saved_moved = ctx.last_moved_binding;
    let saved_unchosen = ctx.last_unchosen_binding;
    let saved_succeeded = ctx.last_succeeded_binding;
    let saved_has_obj = ctx.has_object_target;
    let saved_has_spell = ctx.has_spell_target;
    let saved_player_tgt = ctx.last_player_target;
    let saved_self = ctx.self_antecedent;
    let saved_attached_host = ctx.attached_host_antecedent;
    let saved_dmg_self = ctx.last_damage_was_self;
    let saved_zone_put = ctx.last_zone_put;
    if had_outer_target {
        ctx.inside_control_flow_depth += 1;
    }
    let mut all_branches_self_antecedent = !branches.is_empty();
    let mut first_branch_self_antecedent = false;
    let loop_res: LowerResult<()> = (|| {
        for (idx, branch) in branches.iter().enumerate() {
            labels.push(format!("Option {}", idx + 1));
            if branch.is_empty() {
                return Err(LoweringError::Unsupported("v2:empty-effect-body"));
            }
            let reset_branch_ctx = |ctx: &mut LowerCtx<'_>| {
                ctx.last_moved_binding = saved_moved;
                ctx.last_unchosen_binding = saved_unchosen;
                ctx.last_succeeded_binding = saved_succeeded;
                ctx.has_object_target = saved_has_obj;
                ctx.has_spell_target = saved_has_spell;
                ctx.last_player_target = saved_player_tgt;
                ctx.self_antecedent = saved_self;
                ctx.attached_host_antecedent = saved_attached_host;
                ctx.last_damage_was_self = saved_dmg_self;
                ctx.last_zone_put = saved_zone_put;
            };
            reset_branch_ctx(ctx);
            let mut b_acc = BodyAcc::new();
            if had_outer_target {
                b_acc.target = acc.target.clone();
                b_acc.target_set = true;
                b_acc.target_bounds = acc.target_bounds;
                b_acc.up_to_one = acc.up_to_one;
                b_acc.x_target_count = acc.x_target_count;
                b_acc.up_to_x_target_count = acc.up_to_x_target_count;
            }
            if let Err(err) = lower_effects_into(branch, &mut b_acc, ctx) {
                if matches!(
                    err,
                    LoweringError::Unsupported("v2:subject:unbound-anaphora")
                ) && idx > 0
                {
                    let mut retried = false;
                    if !had_outer_target && branch_accs[0].target_set {
                        reset_branch_ctx(ctx);
                        b_acc = BodyAcc::new();
                        b_acc.target = branch_accs[0].target.clone();
                        b_acc.target_set = true;
                        b_acc.target_bounds = branch_accs[0].target_bounds;
                        b_acc.up_to_one = branch_accs[0].up_to_one;
                        b_acc.x_target_count = branch_accs[0].x_target_count;
                        b_acc.up_to_x_target_count = branch_accs[0].up_to_x_target_count;
                        sync_ctx_target_flags(&b_acc, ctx);
                        if lower_effects_into(branch, &mut b_acc, ctx).is_ok() {
                            retried = true;
                        }
                    }
                    if !retried && !saved_self && first_branch_self_antecedent {
                        reset_branch_ctx(ctx);
                        ctx.self_antecedent = true;
                        b_acc = BodyAcc::new();
                        if had_outer_target {
                            b_acc.target = acc.target.clone();
                            b_acc.target_set = true;
                            b_acc.target_bounds = acc.target_bounds;
                            b_acc.up_to_one = acc.up_to_one;
                            b_acc.x_target_count = acc.x_target_count;
                            b_acc.up_to_x_target_count = acc.up_to_x_target_count;
                        }
                        if lower_effects_into(branch, &mut b_acc, ctx).is_ok() {
                            retried = true;
                        }
                    }
                    if !retried {
                        return Err(err);
                    }
                } else {
                    return Err(err);
                }
            }
            if idx == 0 {
                first_branch_self_antecedent = ctx.self_antecedent;
            }
            all_branches_self_antecedent &= ctx.self_antecedent;
            let produced_ok = if ctx.last_succeeded_binding != saved_succeeded {
                ctx.last_succeeded_binding
            } else {
                None
            };
            let produced_moved = if ctx.last_moved_binding != saved_moved {
                ctx.last_moved_binding
            } else {
                None
            };
            branch_ok_slots.push(produced_ok);
            branch_moved_slots.push(produced_moved);
            branch_accs.push(b_acc);
        }
        Ok(())
    })();
    if had_outer_target {
        ctx.inside_control_flow_depth -= 1;
    }
    ctx.last_moved_binding = saved_moved;
    ctx.last_unchosen_binding = saved_unchosen;
    ctx.last_succeeded_binding = saved_succeeded;
    ctx.has_object_target = saved_has_obj;
    ctx.has_spell_target = saved_has_spell;
    ctx.last_player_target = saved_player_tgt;
    ctx.self_antecedent = saved_self || all_branches_self_antecedent;
    ctx.attached_host_antecedent = saved_attached_host;
    ctx.last_damage_was_self = saved_dmg_self;
    ctx.last_zone_put = saved_zone_put;
    loop_res?;

    let unify_moved_slot = if min == 1 && max == 1 && branch_moved_slots.iter().all(Option::is_some)
    {
        let shared_moved = ctx.alloc_binding()?;
        for (b_acc, moved_opt) in branch_accs.iter_mut().zip(branch_moved_slots.iter()) {
            if let Some(b_moved) = *moved_opt {
                let mut bind_spec =
                    ZoneOpSpec::move_all(ObjectQuery::Bound(b_moved), EngineZoneDest::None);
                bind_spec.bind_moved = Some(shared_moved);
                b_acc.push(Instruction::ZoneOp(Box::new(bind_spec)));
            }
        }
        acc.push(Instruction::BindEnv {
            binding: shared_moved,
            value: Box::new(ExecValue::Objects(Vec::new())),
        });
        Some(shared_moved)
    } else {
        None
    };

    let unify_ok_slot = if min == 1 && max == 1 && branch_ok_slots.iter().all(Option::is_some) {
        let shared_ok = ctx.alloc_binding()?;
        for (b_acc, ok_opt) in branch_accs.iter_mut().zip(branch_ok_slots.iter()) {
            if let Some(b_ok) = *ok_opt {
                let skip = b_acc.instructions.len() + 2;
                b_acc.push(Instruction::BranchCondition {
                    condition: Box::new(EngineConditionExpr::BoundBool(b_ok)),
                    destination: skip,
                });
                b_acc.push(Instruction::BindEnv {
                    binding: shared_ok,
                    value: Box::new(ExecValue::Bool(true)),
                });
            }
        }
        acc.push(Instruction::BindEnv {
            binding: shared_ok,
            value: Box::new(ExecValue::Bool(false)),
        });
        Some(shared_ok)
    } else {
        None
    };

    // Engine requires `PromptChoice.option_branches[i].target == BodyTarget::None` and inherits
    // `self.target` from the enclosing body. Clear inherited outer targets, or hoist a shared
    // branch target onto `acc` when every targeted branch agrees on the exact same target.
    if had_outer_target {
        for b_acc in &mut branch_accs {
            b_acc.target = BodyTarget::None;
            b_acc.target_set = false;
            b_acc.target_bounds = None;
            b_acc.up_to_one = false;
            b_acc.x_target_count = false;
            b_acc.up_to_x_target_count = false;
        }
    } else {
        type BranchTargetSig = (BodyTarget, Option<(u16, u16)>, bool, bool, bool);
        let mut shared_target: Option<BranchTargetSig> = None;
        let mut can_hoist = true;
        let mut branch_remaps: Vec<Option<(BindingId, BindingId)>> =
            Vec::with_capacity(branch_accs.len());
        for b_acc in &branch_accs {
            if !b_acc.target_set {
                branch_remaps.push(None);
                continue;
            }
            let sig = (
                b_acc.target.clone(),
                b_acc.target_bounds,
                b_acc.up_to_one,
                b_acc.x_target_count,
                b_acc.up_to_x_target_count,
            );
            match &shared_target {
                None => {
                    shared_target = Some(sig);
                    branch_remaps.push(None);
                }
                Some(prev) if *prev == sig => {
                    branch_remaps.push(None);
                }
                Some((
                    BodyTarget::MultiTarget(prev_mt),
                    prev_bounds,
                    prev_up_to_one,
                    prev_x,
                    prev_up_to_x,
                )) if *prev_bounds == b_acc.target_bounds
                    && *prev_up_to_one == b_acc.up_to_one
                    && *prev_x == b_acc.x_target_count
                    && *prev_up_to_x == b_acc.up_to_x_target_count
                    && prev_mt.slots.len() == 1
                    && prev_mt.division_slot.is_none()
                    && prev_mt.constraints.is_empty() =>
                {
                    if let BodyTarget::MultiTarget(cur_mt) = &b_acc.target
                        && cur_mt.slots.len() == 1
                        && cur_mt.division_slot.is_none()
                        && cur_mt.constraints.is_empty()
                    {
                        let mut normalized = cur_mt.slots[0].clone();
                        let from_bid = normalized.bind_to;
                        let to_bid = prev_mt.slots[0].bind_to;
                        normalized.bind_to = to_bid;
                        if normalized == prev_mt.slots[0] {
                            branch_remaps.push(Some((from_bid, to_bid)));
                        } else {
                            can_hoist = false;
                            break;
                        }
                    } else {
                        can_hoist = false;
                        break;
                    }
                }
                Some(_) => {
                    can_hoist = false;
                    break;
                }
            }
        }
        if can_hoist {
            for (b_acc, remap) in branch_accs.iter_mut().zip(branch_remaps) {
                if let Some((from_bid, to_bid)) = remap {
                    remap_binding_in_instructions(&mut b_acc.instructions, from_bid, to_bid);
                }
            }
        }
        if can_hoist && let Some((bt, bounds, up_to_one, x_cnt, up_to_x_cnt)) = shared_target {
            let count = if up_to_x_cnt {
                v2::TargetCount::UpToX
            } else if x_cnt {
                v2::TargetCount::VariableX
            } else if up_to_one {
                v2::TargetCount::UpTo(1)
            } else if let Some((lo, hi)) = bounds {
                if lo == 0 && hi == u16::MAX {
                    v2::TargetCount::AnyNumber
                } else if lo == 0 {
                    v2::TargetCount::UpTo(hi)
                } else if lo == hi {
                    v2::TargetCount::Exact(hi)
                } else {
                    v2::TargetCount::Exact(1)
                }
            } else {
                v2::TargetCount::Exact(1)
            };
            acc.register_target(bt, count)?;
            sync_ctx_target_flags(acc, ctx);
            for b_acc in &mut branch_accs {
                b_acc.target = BodyTarget::None;
                b_acc.target_set = false;
                b_acc.target_bounds = None;
                b_acc.up_to_one = false;
                b_acc.x_target_count = false;
                b_acc.up_to_x_target_count = false;
            }
        }
    }

    let mut option_branches = Vec::with_capacity(branch_accs.len());
    for b_acc in branch_accs {
        option_branches.push(b_acc.into_body()?);
    }

    let bind_to = ctx.alloc_binding()?;
    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
        chooser,
        domain: PromptDomain::Options {
            labels,
            min,
            max,
            allow_repeat,
            secret: false,
            exclude_used_on_source: false,
            dynamic_count: None,
        },
        category,
        bind_to,
        bind_unchosen: None,
        tag_partition: None,
        auto_resolve_trivial: false,
        option_branches,
    })));
    if let Some(shared_ok) = unify_ok_slot {
        ctx.last_succeeded_binding = Some(shared_ok);
    }
    if let Some(shared_moved) = unify_moved_slot {
        ctx.last_moved_binding = Some(shared_moved);
    }
    Ok(())
}

fn lower_optional(
    actor: v2::PlayerRef,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let record_succeeded = can_record_optional_succeeded(actor, ctx);
    lower_optional_core(actor, body, record_succeeded, true, acc, ctx)
}

fn lower_optional_core(
    actor: v2::PlayerRef,
    body: &[v2::Effect],
    record_succeeded: bool,
    allow_prompt_fallback: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if body.is_empty() {
        return Err(LoweringError::Unsupported("v2:optional-empty-body"));
    }
    if actor == v2::PlayerRef::You
        && let [
            v2::Effect::MutateObject {
                subject:
                    v2::SubjectRef::Counted {
                        count:
                            v2::CountSpec {
                                any_number: true, ..
                            },
                        ..
                    },
                mutation: v2::ObjectMutation::AttachTo(_),
                ..
            },
        ] = body
    {
        return lower_effects_into(body, acc, ctx);
    }
    if matches!(actor, v2::PlayerRef::AnyPlayer | v2::PlayerRef::AnyOpponent) {
        if record_succeeded {
            return Err(LoweringError::Unsupported(
                "v2:optional-nested-control-flow",
            ));
        }
        return lower_offer_any_player(actor, body, None, None, acc, ctx);
    }
    if !ctx.in_loop_player
        && matches!(
            actor,
            v2::PlayerRef::EachPlayer
                | v2::PlayerRef::EachOpponent
                | v2::PlayerRef::EachOtherPlayer
                | v2::PlayerRef::EachOtherOpponent
        )
    {
        if record_succeeded {
            return Err(LoweringError::Unsupported(
                "v2:optional-nested-control-flow",
            ));
        }
        let selector = lower_player_selector(actor, acc, ctx)?;
        let inherit_outer_target = acc.target_set
            && atoms::target_is_object_like(&acc.target)
            && ctx.last_moved_binding.is_none()
            && body_uses_object_anaphora(body);
        let prev = ctx.in_loop_player;
        ctx.in_loop_player = true;
        let sub_res = (|| {
            let mut sub_acc = BodyAcc::new();
            if inherit_outer_target {
                sub_acc.target = acc.target.clone();
                sub_acc.target_set = true;
            }
            lower_optional(v2::PlayerRef::ThatPlayer, body, &mut sub_acc, ctx)?;
            if inherit_outer_target {
                sub_acc.target = BodyTarget::None;
                sub_acc.target_set = false;
            }
            sub_acc.into_body()
        })();
        ctx.in_loop_player = prev;
        let sub_body = sub_res?;
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(selector),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(sub_body),
        });
        return Ok(());
    }
    if let Some(()) = try_lower_optional_immediate_cast(actor, body, acc, ctx)? {
        return Ok(());
    }
    let saved_acc = acc.clone();
    let saved_ctx = CtxFlowSnapshot::capture(ctx);
    let chooser = atoms::lower_resolving_player(actor, acc, ctx)?;
    let prior_moved = ctx.last_moved_binding;
    let prior_unchosen = ctx.last_unchosen_binding;
    let prior_succeeded = ctx.last_succeeded_binding;
    let deduped_body: Vec<v2::Effect>;
    let body_to_lower: &[v2::Effect] = if matches!(
        actor,
        v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
    ) && matches!(acc.target, BodyTarget::MultiTarget(_))
    {
        deduped_body = body
            .iter()
            .map(|e| {
                let mut cloned = e.clone();
                match &mut cloned {
                    v2::Effect::ZoneOp {
                        actor: op_actor,
                        subject,
                        ..
                    } => {
                        if *op_actor == actor {
                            *op_actor = v2::PlayerRef::ThatPlayer;
                        }
                        if let v2::SubjectRef::Player(p) = subject
                            && *p == actor
                        {
                            *p = v2::PlayerRef::ThatPlayer;
                        }
                    }
                    v2::Effect::AdjustLife { player, .. }
                    | v2::Effect::MutatePlayer { player, .. }
                        if *player == actor =>
                    {
                        *player = v2::PlayerRef::ThatPlayer;
                    }
                    _ => {}
                }
                cloned
            })
            .collect();
        &deduped_body
    } else {
        body
    };
    if allow_prompt_fallback
        && chooser == ResolvingPlayer::TargetPlayer
        && matches!(acc.target, BodyTarget::MultiTarget(_))
    {
        *acc = saved_acc;
        saved_ctx.restore(ctx);
        return lower_optional_as_yes_no_prompt(actor, body_to_lower, acc, ctx);
    }
    let opt_idx = acc.instructions.len();
    acc.push(Instruction::OptionalSequence {
        chooser,
        instructions: 0,
    });
    lower_effects_into(body_to_lower, acc, ctx)?;
    let raw_count = acc.instructions.len().saturating_sub(opt_idx + 1);
    if raw_count == 0 {
        return Err(LoweringError::Unsupported("v2:optional-empty-body"));
    }
    if let Err(err) = validate_optional_slice(&acc.instructions[(opt_idx + 1)..]) {
        if allow_prompt_fallback
            && matches!(
                err,
                LoweringError::Unsupported("v2:optional-nested-control-flow")
            )
            && !matches!(body, [v2::Effect::Optional { .. }])
        {
            *acc = saved_acc;
            saved_ctx.restore(ctx);
            return lower_optional_as_yes_no_prompt(actor, body, acc, ctx);
        }
        return Err(err);
    }
    let preinit_ok_slot = if record_succeeded {
        let slot = if ctx.last_succeeded_binding != prior_succeeded
            && let Some(existing) = ctx.last_succeeded_binding
        {
            existing
        } else {
            let slot = ctx.alloc_binding()?;
            acc.push(Instruction::BindEnv {
                binding: slot,
                value: Box::new(ExecValue::Bool(true)),
            });
            ctx.last_succeeded_binding = Some(slot);
            slot
        };
        Some(slot)
    } else {
        None
    };
    let count = acc.instructions.len().saturating_sub(opt_idx + 1);
    if let Some(Instruction::OptionalSequence { instructions, .. }) =
        acc.instructions.get_mut(opt_idx)
    {
        *instructions = count;
    }
    let mut shifted_opt_idx = opt_idx;
    if let Some(ok_slot) = preinit_ok_slot {
        for ins in &mut acc.instructions {
            ins.shift_jumps(1, shifted_opt_idx);
        }
        acc.instructions.insert(
            shifted_opt_idx,
            Instruction::BindEnv {
                binding: ok_slot,
                value: Box::new(ExecValue::Bool(false)),
            },
        );
        shifted_opt_idx += 1;
    }
    maybe_preinit_optional_unchosen(acc, shifted_opt_idx, prior_moved, prior_unchosen, ctx);
    Ok(())
}

fn subject_is_attached_host(subj: &v2::SubjectRef) -> bool {
    matches!(
        subj,
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EquippedCreature
                | v2::AnaphoraRef::EnchantedCreature
                | v2::AnaphoraRef::EnchantedPermanent
        )
    )
}

fn resolve_anaphora_them_player_selector(
    acc: &BodyAcc,
    ctx: &LowerCtx<'_>,
) -> Option<PlayerSelector> {
    if ctx.in_loop_player {
        Some(PlayerSelector::Resolving(ResolvingPlayer::LoopPlayer))
    } else if acc.target_set && matches!(acc.target, BodyTarget::Player { .. }) {
        Some(PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer))
    } else if let Some(rp) = ctx.last_player_target {
        Some(PlayerSelector::Resolving(rp))
    } else if ctx.in_trigger && ctx.trigger_has_participant && !ctx.trigger_has_object_subject {
        Some(PlayerSelector::Resolving(
            ResolvingPlayer::UniqueRelatedPlayer,
        ))
    } else {
        None
    }
}

pub(super) fn resolve_prior_objects_fallback(
    acc: &BodyAcc,
    ctx: &LowerCtx<'_>,
) -> Option<ObjectQuery> {
    if (acc.target_set && atoms::target_is_object_like(&acc.target)) || ctx.has_object_target {
        return Some(ObjectQuery::Targets);
    }
    if let Some((tag_key, tag_zone)) = &ctx.delayed_tag_key {
        return Some(ObjectQuery::Tagged {
            key: tag_key.clone(),
            value: Some(TagValue::Unit),
            zone: tag_zone.clone(),
            filter: None,
        });
    }
    for ins in acc.instructions.iter().rev() {
        match ins {
            Instruction::CreateTokens { .. } => return Some(ObjectQuery::CreatedTokens),
            Instruction::SearchLibrary { .. } => return Some(ObjectQuery::LastMoved),
            Instruction::ZoneOp(spec) if !matches!(spec.source, ObjectQuery::Empty) => {
                return Some(
                    spec.bind_moved
                        .map_or(ObjectQuery::LastMoved, ObjectQuery::Bound),
                );
            }
            _ => {}
        }
    }
    if ctx.in_trigger && ctx.trigger_has_object_subject {
        return Some(ObjectQuery::TriggerSubject);
    }
    None
}

fn cond_mentions_attached_host(cond: &v2::ConditionExpr) -> bool {
    match cond {
        v2::ConditionExpr::HasKeyword { subject, .. }
        | v2::ConditionExpr::SubjectState { subject, .. }
        | v2::ConditionExpr::SubjectMatches { subject, .. }
        | v2::ConditionExpr::SubjectCombatWith { subject, .. }
        | v2::ConditionExpr::SubjectAttachedTo { subject, .. }
        | v2::ConditionExpr::AttachedCount { subject, .. }
        | v2::ConditionExpr::TargetsFilter { subject, .. }
        | v2::ConditionExpr::ManaCostContains { subject, .. }
        | v2::ConditionExpr::InZone { subject, .. }
        | v2::ConditionExpr::CastFromZone { subject, .. }
        | v2::ConditionExpr::SubjectCheck { subject, .. } => subject_is_attached_host(subject),
        v2::ConditionExpr::SharesTypeWith { subject, other, .. }
        | v2::ConditionExpr::HasGreaterStatThan { subject, other, .. } => {
            subject_is_attached_host(subject) || subject_is_attached_host(other)
        }
        v2::ConditionExpr::Compare { lhs, rhs, .. } => {
            value_expr_mentions_attached_host(lhs) || value_expr_mentions_attached_host(rhs)
        }
        v2::ConditionExpr::Not(inner) => cond_mentions_attached_host(inner),
        v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
            cond_mentions_attached_host(a) || cond_mentions_attached_host(b)
        }
        _ => false,
    }
}

fn value_expr_mentions_attached_host(expr: &v2::ValueExpr) -> bool {
    match expr {
        v2::ValueExpr::ObjectStat { subject, .. }
        | v2::ValueExpr::CounterCount { subject, .. }
        | v2::ValueExpr::ColorCount(subject)
        | v2::ValueExpr::StatDifference(subject) => subject_is_attached_host(subject),
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            value_expr_mentions_attached_host(a) || value_expr_mentions_attached_host(b)
        }
        v2::ValueExpr::Div { expr, .. } => value_expr_mentions_attached_host(expr),
        _ => false,
    }
}

fn cond_mentions_self(cond: &v2::ConditionExpr) -> bool {
    match cond {
        v2::ConditionExpr::HasKeyword { subject, .. }
        | v2::ConditionExpr::SubjectState { subject, .. }
        | v2::ConditionExpr::SubjectMatches { subject, .. }
        | v2::ConditionExpr::SubjectCombatWith { subject, .. }
        | v2::ConditionExpr::SubjectAttachedTo { subject, .. }
        | v2::ConditionExpr::AttachedCount { subject, .. }
        | v2::ConditionExpr::TargetsFilter { subject, .. }
        | v2::ConditionExpr::ManaCostContains { subject, .. }
        | v2::ConditionExpr::InZone { subject, .. }
        | v2::ConditionExpr::CastFromZone { subject, .. }
        | v2::ConditionExpr::SubjectCheck { subject, .. } => {
            matches!(subject.as_ref(), v2::SubjectRef::SelfObject)
        }
        v2::ConditionExpr::SharesTypeWith { subject, other, .. }
        | v2::ConditionExpr::HasGreaterStatThan { subject, other, .. } => {
            matches!(subject.as_ref(), v2::SubjectRef::SelfObject)
                || matches!(other.as_ref(), v2::SubjectRef::SelfObject)
        }
        v2::ConditionExpr::Compare { lhs, rhs, .. } => {
            value_expr_mentions_self(lhs) || value_expr_mentions_self(rhs)
        }
        v2::ConditionExpr::Flag(flag) => matches!(
            flag,
            v2::ConditionFlag::WasKicked
                | v2::ConditionFlag::WasBargained
                | v2::ConditionFlag::WasCastFromHand
                | v2::ConditionFlag::YouCastIt
                | v2::ConditionFlag::ControlsSelf
                | v2::ConditionFlag::GiftWasPromised
                | v2::ConditionFlag::TributeNotPaid
                | v2::ConditionFlag::AdditionalCostPaid
                | v2::ConditionFlag::CardsExiledWithSelf
        ),
        v2::ConditionExpr::Not(inner) => cond_mentions_self(inner),
        v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
            cond_mentions_self(a) || cond_mentions_self(b)
        }
        _ => false,
    }
}

fn value_expr_mentions_self(expr: &v2::ValueExpr) -> bool {
    match expr {
        v2::ValueExpr::ObjectStat { subject, .. }
        | v2::ValueExpr::CounterCount { subject, .. }
        | v2::ValueExpr::ColorCount(subject)
        | v2::ValueExpr::StatDifference(subject) => {
            matches!(subject.as_ref(), v2::SubjectRef::SelfObject)
        }
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            value_expr_mentions_self(a) || value_expr_mentions_self(b)
        }
        v2::ValueExpr::Div { expr, .. } => value_expr_mentions_self(expr),
        _ => false,
    }
}

fn player_ref_is_object_anaphora(p: v2::PlayerRef) -> bool {
    matches!(
        p,
        v2::PlayerRef::ItsController
            | v2::PlayerRef::ThatObjectController
            | v2::PlayerRef::ThatSpellController
            | v2::PlayerRef::ItsOwner
    )
}

fn cond_mentions_anaphora(cond: &v2::ConditionExpr) -> bool {
    match cond {
        v2::ConditionExpr::HasKeyword { subject, .. }
        | v2::ConditionExpr::SubjectState { subject, .. }
        | v2::ConditionExpr::SubjectMatches { subject, .. }
        | v2::ConditionExpr::SubjectCombatWith { subject, .. }
        | v2::ConditionExpr::SubjectAttachedTo { subject, .. }
        | v2::ConditionExpr::AttachedCount { subject, .. }
        | v2::ConditionExpr::TargetsFilter { subject, .. }
        | v2::ConditionExpr::ManaCostContains { subject, .. }
        | v2::ConditionExpr::InZone { subject, .. }
        | v2::ConditionExpr::CastFromZone { subject, .. }
        | v2::ConditionExpr::SubjectCheck { subject, .. } => {
            matches!(subject.as_ref(), v2::SubjectRef::Anaphora(_))
        }
        v2::ConditionExpr::ControlsSubject { player, subject } => {
            player_ref_is_object_anaphora(*player)
                || matches!(subject.as_ref(), v2::SubjectRef::Anaphora(_))
        }
        v2::ConditionExpr::Controls { player, .. }
        | v2::ConditionExpr::SacrificedPermanentThisTurn { player, .. }
        | v2::ConditionExpr::PlayerHasCounters { player, .. }
        | v2::ConditionExpr::PlayerCheck { player, .. }
        | v2::ConditionExpr::PlayerTurnEvent { player, .. } => {
            player_ref_is_object_anaphora(*player)
        }
        v2::ConditionExpr::ControlsMoreThan { player, other, .. } => {
            player_ref_is_object_anaphora(*player) || player_ref_is_object_anaphora(*other)
        }
        v2::ConditionExpr::PermanentEnteredThisTurn { controller, .. } => {
            player_ref_is_object_anaphora(*controller)
        }
        v2::ConditionExpr::SharesTypeWith { subject, other, .. }
        | v2::ConditionExpr::HasGreaterStatThan { subject, other, .. } => {
            matches!(subject.as_ref(), v2::SubjectRef::Anaphora(_))
                || matches!(other.as_ref(), v2::SubjectRef::Anaphora(_))
        }
        v2::ConditionExpr::Compare { lhs, rhs, .. } => {
            value_expr_mentions_anaphora(lhs) || value_expr_mentions_anaphora(rhs)
        }
        v2::ConditionExpr::Not(inner) => cond_mentions_anaphora(inner),
        v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
            cond_mentions_anaphora(a) || cond_mentions_anaphora(b)
        }
        _ => false,
    }
}

fn value_expr_mentions_anaphora(expr: &v2::ValueExpr) -> bool {
    match expr {
        v2::ValueExpr::ObjectStat { subject, .. }
        | v2::ValueExpr::CounterCount { subject, .. }
        | v2::ValueExpr::ColorCount(subject)
        | v2::ValueExpr::StatDifference(subject) => {
            matches!(subject.as_ref(), v2::SubjectRef::Anaphora(_))
        }
        v2::ValueExpr::PlayerCounterCount { player, .. }
        | v2::ValueExpr::DomainCount(player)
        | v2::ValueExpr::PartySize(player)
        | v2::ValueExpr::PlayerStat { player, .. }
        | v2::ValueExpr::Speed(player)
        | v2::ValueExpr::CommanderCastCount(player)
        | v2::ValueExpr::DamageDealtToPlayerThisTurn(player) => {
            player_ref_is_object_anaphora(*player)
        }
        v2::ValueExpr::EventCountThisTurn {
            player: Some(player),
            ..
        } => player_ref_is_object_anaphora(*player),
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            value_expr_mentions_anaphora(a) || value_expr_mentions_anaphora(b)
        }
        v2::ValueExpr::Div { expr, .. } => value_expr_mentions_anaphora(expr),
        _ => false,
    }
}

fn is_direct_target_subject(subj: &v2::SubjectRef) -> bool {
    matches!(
        subj,
        v2::SubjectRef::TargetObject { .. }
            | v2::SubjectRef::AnyTarget
            | v2::SubjectRef::TargetPlayer { .. }
    )
}

fn find_first_direct_target_in_cond(cond: &v2::ConditionExpr) -> Option<&v2::SubjectRef> {
    match cond {
        v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
            find_first_direct_target_in_cond(a).or_else(|| find_first_direct_target_in_cond(b))
        }
        v2::ConditionExpr::Not(inner) => find_first_direct_target_in_cond(inner),
        v2::ConditionExpr::SubjectMatches { subject, .. }
        | v2::ConditionExpr::SubjectState { subject, .. }
        | v2::ConditionExpr::HasKeyword { subject, .. }
        | v2::ConditionExpr::ControlsSubject { subject, .. } => {
            if matches!(
                subject.as_ref(),
                v2::SubjectRef::TargetObject { .. }
                    | v2::SubjectRef::AnyTarget
                    | v2::SubjectRef::AnyTargetCounted { .. }
            ) {
                Some(subject.as_ref())
            } else {
                None
            }
        }
        _ => None,
    }
}

fn find_first_direct_target(effects: &[v2::Effect]) -> Option<&v2::SubjectRef> {
    for eff in effects {
        let candidate = match eff {
            v2::Effect::ZoneOp { subject, .. } => {
                if is_direct_target_subject(subject) {
                    Some(subject)
                } else {
                    return None;
                }
            }
            v2::Effect::CreateToken {
                spec: v2::TokenSpec::CopyOf { source, .. },
                ..
            } => {
                if is_direct_target_subject(source) {
                    Some(source.as_ref())
                } else {
                    return None;
                }
            }
            v2::Effect::CreateToken { .. } => return None,
            v2::Effect::CopyObject { subject, .. } => {
                if is_direct_target_subject(subject) {
                    Some(subject)
                } else {
                    return None;
                }
            }
            v2::Effect::MutateObject {
                subject, mutation, ..
            } => {
                let has_second_target = match mutation {
                    v2::ObjectMutation::Fight(other) => is_direct_target_subject(other),
                    v2::ObjectMutation::MoveCounters { from, to, .. } => {
                        is_direct_target_subject(from) && is_direct_target_subject(to)
                    }
                    _ => false,
                };
                if has_second_target {
                    return None;
                }
                Some(subject)
            }
            v2::Effect::DealDamage { source, target, .. } => {
                let src_is_target = is_direct_target_subject(source);
                let tgt_is_target = is_direct_target_subject(target)
                    || matches!(target, v2::SubjectRef::AnyTargetCounted { .. });
                if src_is_target && !tgt_is_target {
                    Some(source)
                } else if tgt_is_target && !src_is_target {
                    Some(target)
                } else {
                    return None;
                }
            }
            v2::Effect::PromptChoice {
                kind: v2::ChoiceKind::ChooseObject(subj),
                ..
            } => Some(subj),
            v2::Effect::ScopedDuration { body, .. }
            | v2::Effect::Optional { body, .. }
            | v2::Effect::BindVariable { body, .. }
            | v2::Effect::ForEach { body, .. }
            | v2::Effect::IfPrevious { body, .. }
            | v2::Effect::Unless { body, .. } => {
                if let Some(t) = find_first_direct_target(body) {
                    return Some(t);
                }
                None
            }
            v2::Effect::UnlessEffect { body, unless } => {
                if let Some(t) = find_first_direct_target(body) {
                    return Some(t);
                }
                if let Some(t) = find_first_direct_target(unless) {
                    return Some(t);
                }
                None
            }
            v2::Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } => {
                if let Some(t) = find_first_direct_target(then_body) {
                    return Some(t);
                }
                if let Some(t) = find_first_direct_target(else_body) {
                    return Some(t);
                }
                None
            }
            _ => None,
        };
        if let Some(subj) = candidate
            && is_direct_target_subject(subj)
        {
            return Some(subj);
        }
    }
    None
}

fn body_creates_tokens(effects: &[v2::Effect]) -> bool {
    effects.iter().any(|e| match e {
        v2::Effect::CreateToken { .. } | v2::Effect::CopyObject { .. } => true,
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::ForEach { body, .. }
        | v2::Effect::Unless { body, .. } => body_creates_tokens(body),
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => body_creates_tokens(then_body) || body_creates_tokens(else_body),
        _ => false,
    })
}

fn find_first_direct_player_target(effects: &[v2::Effect]) -> Option<BodyTarget> {
    for eff in effects {
        match eff {
            v2::Effect::ZoneOp { actor, .. }
            | v2::Effect::AdjustLife { player: actor, .. }
            | v2::Effect::MutatePlayer { player: actor, .. } => match actor {
                v2::PlayerRef::TargetPlayer => return Some(BodyTarget::SINGLE_PLAYER),
                v2::PlayerRef::TargetOpponent => return Some(BodyTarget::SINGLE_OPPONENT),
                _ => {}
            },
            v2::Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } => {
                if let Some(t) = find_first_direct_player_target(then_body) {
                    return Some(t);
                }
                if let Some(t) = find_first_direct_player_target(else_body) {
                    return Some(t);
                }
            }
            _ => {}
        }
    }
    None
}

fn player_ref_to_ctrl_rel(player: v2::PlayerRef) -> Option<ast::ControllerRelation> {
    match player {
        v2::PlayerRef::You => Some(ast::ControllerRelation::You),
        v2::PlayerRef::TargetPlayer => Some(ast::ControllerRelation::TargetPlayer),
        v2::PlayerRef::TargetOpponent => Some(ast::ControllerRelation::TargetOpponent),
        v2::PlayerRef::DefendingPlayer => Some(ast::ControllerRelation::DefendingPlayer),
        v2::PlayerRef::ActivePlayer => Some(ast::ControllerRelation::ActivePlayer),
        v2::PlayerRef::ThatPlayer => Some(ast::ControllerRelation::ThatPlayer),
        _ => None,
    }
}

pub(crate) fn derive_difference_expr(cond: &v2::ConditionExpr) -> Option<v2::ValueExpr> {
    match cond {
        v2::ConditionExpr::Compare { lhs, op, rhs } => match op {
            ast::CompareOp::Lt | ast::CompareOp::Le => {
                if matches!(lhs.as_ref(), v2::ValueExpr::Const(0)) {
                    Some((**rhs).clone())
                } else {
                    Some(v2::ValueExpr::Sub(rhs.clone(), lhs.clone()))
                }
            }
            ast::CompareOp::Gt | ast::CompareOp::Ge => {
                if matches!(rhs.as_ref(), v2::ValueExpr::Const(0)) {
                    Some((**lhs).clone())
                } else {
                    Some(v2::ValueExpr::Sub(lhs.clone(), rhs.clone()))
                }
            }
            ast::CompareOp::Eq => None,
        },
        v2::ConditionExpr::HasGreaterStatThan {
            subject,
            other,
            stat: Some(stat),
        } => Some(v2::ValueExpr::Sub(
            Box::new(v2::ValueExpr::ObjectStat {
                subject: subject.clone(),
                stat: *stat,
            }),
            Box::new(v2::ValueExpr::ObjectStat {
                subject: other.clone(),
                stat: *stat,
            }),
        )),
        v2::ConditionExpr::ControlsMoreThan {
            player,
            other,
            filter,
        } if filter.controller.is_none() => {
            let lhs_ctrl = player_ref_to_ctrl_rel(*player)?;
            let rhs_ctrl = player_ref_to_ctrl_rel(*other)?;
            let mut lhs_flt = (**filter).clone();
            lhs_flt.controller = Some(lhs_ctrl);
            let mut rhs_flt = (**filter).clone();
            rhs_flt.controller = Some(rhs_ctrl);
            Some(v2::ValueExpr::Sub(
                Box::new(v2::ValueExpr::Count(Box::new(lhs_flt))),
                Box::new(v2::ValueExpr::Count(Box::new(rhs_flt))),
            ))
        }
        v2::ConditionExpr::And(a, b) => {
            derive_difference_expr(a).or_else(|| derive_difference_expr(b))
        }
        _ => None,
    }
}

fn rewrite_difference_in_value(expr: &mut v2::ValueExpr, replacement: &v2::ValueExpr) -> bool {
    match expr {
        v2::ValueExpr::PriorActionCount(v2::PriorActionKind::DifferenceThisWay)
        | v2::ValueExpr::PriorDifference => {
            *expr = replacement.clone();
            true
        }
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            let ca = rewrite_difference_in_value(a, replacement);
            let cb = rewrite_difference_in_value(b, replacement);
            ca || cb
        }
        v2::ValueExpr::Div { expr: inner, .. } => rewrite_difference_in_value(inner, replacement),
        _ => false,
    }
}

fn rewrite_difference_in_effect(eff: &mut v2::Effect, replacement: &v2::ValueExpr) -> bool {
    match eff {
        v2::Effect::ZoneOp { count, subject, .. } => {
            let mut changed = false;
            if let Some(cs) = count {
                changed |= rewrite_difference_in_value(&mut cs.count, replacement);
            }
            if let v2::SubjectRef::Counted { count: cs, .. } = subject {
                changed |= rewrite_difference_in_value(&mut cs.count, replacement);
            } else if let v2::SubjectRef::OneOfThem(val) = subject {
                changed |= rewrite_difference_in_value(val, replacement);
            }
            changed
        }
        v2::Effect::AdjustLife { amount, .. }
        | v2::Effect::DealDamage { amount, .. }
        | v2::Effect::CreateToken { count: amount, .. }
        | v2::Effect::CopyObject { count: amount, .. } => {
            rewrite_difference_in_value(amount, replacement)
        }
        v2::Effect::PreventDamage {
            amount: Some(amount),
            ..
        } => rewrite_difference_in_value(amount, replacement),
        v2::Effect::MutateObject { mutation, .. } => match mutation {
            v2::ObjectMutation::PutCounters { count, .. }
            | v2::ObjectMutation::MoveCounters { count, .. }
            | v2::ObjectMutation::DistributeCounters { count, .. }
            | v2::ObjectMutation::KeywordAction { amount: count, .. } => {
                rewrite_difference_in_value(count, replacement)
            }
            v2::ObjectMutation::RemoveCounters {
                count: Some(count), ..
            } => rewrite_difference_in_value(count, replacement),
            v2::ObjectMutation::ModifyPT {
                scale: Some(scale), ..
            } => rewrite_difference_in_value(scale, replacement),
            v2::ObjectMutation::SetDynamicBasePT {
                power, toughness, ..
            } => {
                let cp = rewrite_difference_in_value(power, replacement);
                let ct = rewrite_difference_in_value(toughness, replacement);
                cp || ct
            }
            _ => false,
        },
        v2::Effect::MutatePlayer {
            mutation:
                v2::PlayerMutation::GainCounters { count, .. }
                | v2::PlayerMutation::ScaledAction { amount: count, .. }
                | v2::PlayerMutation::Amass { amount: count, .. },
            ..
        } => rewrite_difference_in_value(count, replacement),
        v2::Effect::MutatePlayer { .. } => false,
        v2::Effect::BindVariable { expr, body, .. } => {
            let ce = rewrite_difference_in_value(expr, replacement);
            let mut cb = false;
            for sub in body {
                cb |= rewrite_difference_in_effect(sub, replacement);
            }
            ce || cb
        }
        v2::Effect::Optional { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::Unless { body, .. } => {
            let mut changed = false;
            for sub in body {
                changed |= rewrite_difference_in_effect(sub, replacement);
            }
            changed
        }
        v2::Effect::ForEach { over, body } => {
            let mut changed = match over {
                v2::ForEachDomain::Count(val) | v2::ForEachDomain::EachUnitOfValue(val) => {
                    rewrite_difference_in_value(val, replacement)
                }
                _ => false,
            };
            for sub in body {
                changed |= rewrite_difference_in_effect(sub, replacement);
            }
            changed
        }
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            let mut changed = false;
            for sub in then_body {
                changed |= rewrite_difference_in_effect(sub, replacement);
            }
            for sub in else_body {
                changed |= rewrite_difference_in_effect(sub, replacement);
            }
            changed
        }
        _ => false,
    }
}

pub(crate) fn rewrite_difference_in_effects(
    effects: &[v2::Effect],
    replacement: &v2::ValueExpr,
) -> (Vec<v2::Effect>, bool) {
    let mut cloned = effects.to_vec();
    let mut changed = false;
    for eff in &mut cloned {
        changed |= rewrite_difference_in_effect(eff, replacement);
    }
    (cloned, changed)
}

fn rewrite_loop_player_ref(p: &mut v2::PlayerRef, from: v2::PlayerRef) {
    let matches_from = *p == from
        || (from == v2::PlayerRef::ItsController && *p == v2::PlayerRef::ThatObjectController);
    if matches_from {
        *p = v2::PlayerRef::ThatPlayer;
    }
}

fn rewrite_loop_zone_owner(owner: &mut v2::ZoneOwner, from: v2::PlayerRef) {
    let matches_from = matches!(
        (from, *owner),
        (
            v2::PlayerRef::EachPlayer | v2::PlayerRef::EachOtherPlayer,
            v2::ZoneOwner::EachPlayer
        ) | (
            v2::PlayerRef::EachOpponent | v2::PlayerRef::EachOtherOpponent,
            v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents
        ) | (
            v2::PlayerRef::ItsOwner,
            v2::ZoneOwner::ItsOwner | v2::ZoneOwner::TheirOwners | v2::ZoneOwner::ThatCreatureOwner
        )
    );
    if matches_from {
        *owner = v2::ZoneOwner::ThatPlayer;
    }
}

fn rewrite_loop_filter(flt: &mut v2::ObjectFilter, from: v2::PlayerRef) {
    for z in &mut flt.zones {
        rewrite_loop_zone_owner(&mut z.owner, from);
    }
    for pred in &mut flt.predicates {
        match pred {
            v2::FilterPredicate::OfChosenPlayer(p) | v2::FilterPredicate::OfPlayerChoice(p) => {
                rewrite_loop_player_ref(p, from)
            }
            v2::FilterPredicate::AnyOf(subs) => {
                for sub in subs {
                    rewrite_loop_filter(sub, from);
                }
            }
            _ => {}
        }
    }
}

fn rewrite_loop_subject(subj: &mut v2::SubjectRef, from: v2::PlayerRef) {
    match subj {
        v2::SubjectRef::Player(p) | v2::SubjectRef::HandOf(p) => {
            rewrite_loop_player_ref(p, from);
        }
        v2::SubjectRef::Group(flt)
        | v2::SubjectRef::All(flt)
        | v2::SubjectRef::Each(flt)
        | v2::SubjectRef::Counted { filter: flt, .. } => {
            rewrite_loop_filter(flt, from);
        }
        v2::SubjectRef::Compound(parts) => {
            for part in parts {
                rewrite_loop_subject(part, from);
            }
        }
        _ => {}
    }
}

fn rewrite_loop_effect(eff: &mut v2::Effect, from: v2::PlayerRef) {
    match eff {
        v2::Effect::ZoneOp {
            actor,
            subject,
            from: from_zones,
            to,
            ..
        } => {
            rewrite_loop_player_ref(actor, from);
            rewrite_loop_subject(subject, from);
            for z in from_zones {
                rewrite_loop_zone_owner(&mut z.owner, from);
            }
            if let Some(dest) = to {
                rewrite_loop_zone_owner(&mut dest.owner, from);
                if let Some(uc) = &mut dest.under_control {
                    rewrite_loop_zone_owner(uc, from);
                }
            }
        }
        v2::Effect::AdjustLife { player, .. }
        | v2::Effect::MutatePlayer { player, .. }
        | v2::Effect::CreateToken {
            controller: player, ..
        }
        | v2::Effect::PromptChoice {
            chooser: player, ..
        } => {
            rewrite_loop_player_ref(player, from);
        }
        v2::Effect::CopyObject { actor, subject, .. } => {
            rewrite_loop_player_ref(actor, from);
            rewrite_loop_subject(subject, from);
        }
        v2::Effect::DealDamage { target, .. } => {
            rewrite_loop_subject(target, from);
        }
        v2::Effect::MutateObject { subject, .. } => {
            rewrite_loop_subject(subject, from);
        }
        v2::Effect::Optional { actor, body } => {
            rewrite_loop_player_ref(actor, from);
            for sub in body {
                rewrite_loop_effect(sub, from);
            }
        }
        v2::Effect::Unless { body, payer, .. } => {
            if let Some(p) = payer {
                rewrite_loop_player_ref(p, from);
            }
            for sub in body {
                rewrite_loop_effect(sub, from);
            }
        }
        v2::Effect::UnlessEffect { body, unless } => {
            for sub in body {
                rewrite_loop_effect(sub, from);
            }
            for sub in unless {
                rewrite_loop_effect(sub, from);
            }
        }
        v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::IfPrevious { body, .. } => {
            for sub in body {
                rewrite_loop_effect(sub, from);
            }
        }
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            for sub in then_body {
                rewrite_loop_effect(sub, from);
            }
            for sub in else_body {
                rewrite_loop_effect(sub, from);
            }
        }
        _ => {}
    }
}

fn try_fuse_for_each_player_who_cant(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    if ctx.in_loop_player {
        return Ok(None);
    }
    let Some(v2::Effect::ForEach {
        over: v2::ForEachDomain::EachPlayerWhoCant(cant_player),
        body: cant_body,
    }) = effects.get(i + 1)
    else {
        return Ok(None);
    };
    if cant_body.is_empty()
        || !matches!(
            cant_player,
            v2::PlayerRef::EachPlayer
                | v2::PlayerRef::EachOpponent
                | v2::PlayerRef::EachOtherPlayer
                | v2::PlayerRef::EachOtherOpponent
        )
    {
        return Ok(None);
    }

    let first_player_matches = |p: v2::PlayerRef| {
        p == *cant_player
            || (p == v2::PlayerRef::EachPlayer && *cant_player == v2::PlayerRef::EachOpponent)
    };
    let (first_actor, first_effs_raw): (v2::PlayerRef, Vec<v2::Effect>) = match &effects[i] {
        v2::Effect::ZoneOp { actor, op, .. }
            if first_player_matches(*actor)
                && matches!(
                    op,
                    v2::ZoneOpKind::Discard { .. }
                        | v2::ZoneOpKind::Sacrifice
                        | v2::ZoneOpKind::Exile { .. }
                        | v2::ZoneOpKind::Move
                ) =>
        {
            (*actor, vec![effects[i].clone()])
        }
        v2::Effect::Optional { actor, body }
            if first_player_matches(*actor) && !body.is_empty() =>
        {
            (*actor, vec![effects[i].clone()])
        }
        v2::Effect::MutatePlayer {
            player,
            mutation: v2::PlayerMutation::PayCost(_),
            ..
        } if first_player_matches(*player) => (*player, vec![effects[i].clone()]),
        v2::Effect::ForEach {
            over: v2::ForEachDomain::Player(p),
            body,
        } if first_player_matches(*p) && !body.is_empty() => (*p, body.clone()),
        _ => return Ok(None),
    };

    let mut rewritten_first = first_effs_raw;
    for sub in &mut rewritten_first {
        rewrite_loop_effect(sub, first_actor);
    }
    let mut rewritten_cant_body = cant_body.clone();
    for sub in &mut rewritten_cant_body {
        rewrite_loop_effect(sub, *cant_player);
    }

    if first_actor != *cant_player {
        let first_sel = lower_player_selector(first_actor, acc, ctx)?;
        let cant_sel = lower_player_selector(*cant_player, acc, ctx)?;
        let track_slot = ctx.alloc_binding()?;
        let per_player_key = StateTrackKeySpec {
            scope: StateTrackScope::Player(Box::new(PlayerSelector::Bound(BindingId::LOOP_PLAYER))),
            name: format!("v2:who_cant:{}", track_slot.0),
        };
        let prev_loop = ctx.in_loop_player;
        let prev_succeeded = ctx.last_succeeded_binding;
        let prev_moved = ctx.last_moved_binding;
        let prev_unchosen = ctx.last_unchosen_binding;

        ctx.in_loop_player = true;
        ctx.last_succeeded_binding = None;
        let pass1_res = (|| -> LowerResult<ExecutableBody> {
            let mut sub_acc = BodyAcc::new();
            lower_effects_into(&rewritten_first, &mut sub_acc, ctx)?;
            let cant_cond = if let Some(ok_slot) = ctx.last_succeeded_binding {
                EngineConditionExpr::Not(Box::new(EngineConditionExpr::BoundBool(ok_slot)))
            } else if last_instruction_sets_action_succeeded(sub_acc.instructions.last()) {
                EngineConditionExpr::Compare {
                    left: Box::new(EngineValueExpr::event(EventValueKind::LastActionSucceeded)),
                    op: Comparison::Equal,
                    right: Box::new(EngineValueExpr::literal(0)),
                }
            } else {
                return Err(LoweringError::Unsupported("v2:for-each-player-who-cant"));
            };
            let branch_idx = sub_acc.instructions.len();
            sub_acc.push(Instruction::BranchCondition {
                condition: Box::new(cant_cond),
                destination: 0,
            });
            sub_acc.push(Instruction::UpdateStateTrack {
                key: Box::new(per_player_key.clone()),
                op: StateTrackOp::SetInt(Box::new(EngineValueExpr::literal(1))),
            });
            let after_mark = sub_acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                sub_acc.instructions.get_mut(branch_idx)
            {
                *destination = after_mark;
            }
            if sub_acc.target_set {
                return Err(LoweringError::Unsupported("v2:for-each-player-who-cant"));
            }
            sub_acc.into_body()
        })();

        ctx.last_succeeded_binding = None;
        ctx.last_moved_binding = None;
        ctx.last_unchosen_binding = None;
        let pass2_res = (|| -> LowerResult<ExecutableBody> {
            let mut sub_acc = BodyAcc::new();
            let branch_idx = sub_acc.instructions.len();
            sub_acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::Compare {
                    left: Box::new(EngineValueExpr::StateTrackInt(Box::new(
                        per_player_key.clone(),
                    ))),
                    op: Comparison::GreaterOrEqual,
                    right: Box::new(EngineValueExpr::literal(1)),
                }),
                destination: 0,
            });
            sub_acc.push(Instruction::UpdateStateTrack {
                key: Box::new(per_player_key.clone()),
                op: StateTrackOp::Clear,
            });
            lower_effects_into(&rewritten_cant_body, &mut sub_acc, ctx)?;
            let after_body = sub_acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                sub_acc.instructions.get_mut(branch_idx)
            {
                *destination = after_body;
            }
            if sub_acc.target_set {
                return Err(LoweringError::Unsupported("v2:for-each-player-who-cant"));
            }
            sub_acc.into_body()
        })();

        ctx.in_loop_player = prev_loop;
        ctx.last_succeeded_binding = prev_succeeded;
        ctx.last_moved_binding = prev_moved;
        ctx.last_unchosen_binding = prev_unchosen;

        let pass1_body = pass1_res?;
        let pass2_body = pass2_res?;
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(first_sel),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(pass1_body),
        });
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(cant_sel),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(pass2_body),
        });
        return Ok(Some(i + 2));
    }

    let selector = lower_player_selector(*cant_player, acc, ctx)?;
    let prev_loop = ctx.in_loop_player;
    let prev_succeeded = ctx.last_succeeded_binding;
    let prev_moved = ctx.last_moved_binding;
    let prev_unchosen = ctx.last_unchosen_binding;

    ctx.in_loop_player = true;
    ctx.last_succeeded_binding = None;
    let loop_body_res = (|| -> LowerResult<ExecutableBody> {
        let mut sub_acc = BodyAcc::new();
        lower_effects_into(&rewritten_first, &mut sub_acc, ctx)?;
        let cant_cond = if let Some(ok_slot) = ctx.last_succeeded_binding {
            EngineConditionExpr::Not(Box::new(EngineConditionExpr::BoundBool(ok_slot)))
        } else if last_instruction_sets_action_succeeded(sub_acc.instructions.last()) {
            EngineConditionExpr::Compare {
                left: Box::new(EngineValueExpr::event(EventValueKind::LastActionSucceeded)),
                op: Comparison::Equal,
                right: Box::new(EngineValueExpr::literal(0)),
            }
        } else {
            return Err(LoweringError::Unsupported("v2:for-each-player-who-cant"));
        };
        let branch_idx = sub_acc.instructions.len();
        sub_acc.push(Instruction::BranchCondition {
            condition: Box::new(cant_cond),
            destination: 0,
        });
        lower_effects_into(&rewritten_cant_body, &mut sub_acc, ctx)?;
        let after_body = sub_acc.instructions.len();
        if let Some(Instruction::BranchCondition { destination, .. }) =
            sub_acc.instructions.get_mut(branch_idx)
        {
            *destination = after_body;
        }
        if sub_acc.target_set {
            return Err(LoweringError::Unsupported("v2:for-each-player-who-cant"));
        }
        sub_acc.into_body()
    })();

    ctx.in_loop_player = prev_loop;
    ctx.last_succeeded_binding = prev_succeeded;
    ctx.last_moved_binding = prev_moved;
    ctx.last_unchosen_binding = prev_unchosen;

    let sub_body = loop_body_res?;
    acc.push(Instruction::ForEachPlayerQuery {
        selector: Box::new(selector),
        bind_player: BindingId::LOOP_PLAYER,
        body: Box::new(sub_body),
    });
    Ok(Some(i + 2))
}

fn effect_references_player_or_that_player(eff: &v2::Effect, target: v2::PlayerRef) -> bool {
    let matches_p = |p: v2::PlayerRef| p == v2::PlayerRef::ThatPlayer || p == target;
    let matches_zone_owner = |o: v2::ZoneOwner| {
        matches!(o, v2::ZoneOwner::ThatPlayer)
            || matches!(
                (target, o),
                (
                    v2::PlayerRef::EachPlayer | v2::PlayerRef::EachOtherPlayer,
                    v2::ZoneOwner::EachPlayer
                ) | (
                    v2::PlayerRef::EachOpponent | v2::PlayerRef::EachOtherOpponent,
                    v2::ZoneOwner::Opponent | v2::ZoneOwner::Opponents
                )
            )
    };
    let mut subject_has = false;
    match eff {
        v2::Effect::ZoneOp {
            actor,
            subject,
            from,
            to,
            count,
            ..
        } => {
            if matches_p(*actor)
                || from.iter().any(|z| matches_zone_owner(z.owner))
                || to.as_ref().is_some_and(|d| {
                    matches_zone_owner(d.owner) || d.under_control.is_some_and(matches_zone_owner)
                })
                || count.as_ref().is_some_and(|cs| {
                    zone_op::value_expr_references_player_or_that_player(&cs.count, target)
                })
            {
                return true;
            }
            subject_has = matches!(subject, v2::SubjectRef::Player(p) | v2::SubjectRef::HandOf(p) if matches_p(*p));
        }
        v2::Effect::AdjustLife { player, amount, .. } => {
            return matches_p(*player)
                || zone_op::value_expr_references_player_or_that_player(amount, target);
        }
        v2::Effect::CreateToken {
            controller, count, ..
        } => {
            return matches_p(*controller)
                || zone_op::value_expr_references_player_or_that_player(count, target);
        }
        v2::Effect::MutatePlayer {
            player, mutation, ..
        } => {
            if matches_p(*player) {
                return true;
            }
            match mutation {
                v2::PlayerMutation::GainCounters { count, .. }
                | v2::PlayerMutation::ScaledAction { amount: count, .. }
                | v2::PlayerMutation::Amass { amount: count, .. } => {
                    return zone_op::value_expr_references_player_or_that_player(count, target);
                }
                _ => {}
            }
        }
        v2::Effect::DealDamage {
            target: tgt,
            amount,
            ..
        } => {
            if zone_op::value_expr_references_player_or_that_player(amount, target) {
                return true;
            }
            subject_has = matches!(tgt, v2::SubjectRef::Player(p) if matches_p(*p));
        }
        v2::Effect::MutateObject {
            subject, mutation, ..
        } => {
            if let v2::ObjectMutation::GrantKeywords(kws) = mutation
                && kws.iter().any(|kw| {
                    matches!(kw.param, Some(v2::KeywordParam::ChosenPlayer))
                        || matches!(
                            &kw.param,
                            Some(v2::KeywordParam::Filter(f))
                                if zone_op::value_expr_references_player_or_that_player(
                                    &v2::ValueExpr::Count(f.clone()),
                                    target,
                                )
                        )
                })
            {
                return true;
            }
            subject_has = match subject {
                v2::SubjectRef::Player(p) | v2::SubjectRef::HandOf(p) => matches_p(*p),
                v2::SubjectRef::Each(f)
                | v2::SubjectRef::All(f)
                | v2::SubjectRef::Group(f)
                | v2::SubjectRef::Counted { filter: f, .. } => {
                    zone_op::value_expr_references_player_or_that_player(
                        &v2::ValueExpr::Count(f.clone()),
                        target,
                    )
                }
                _ => false,
            };
        }
        v2::Effect::Optional { actor, body } => {
            return matches_p(*actor)
                || body
                    .iter()
                    .any(|e| effect_references_player_or_that_player(e, target));
        }
        v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::Unless { body, .. }
        | v2::Effect::ReflexiveTrigger(body) => {
            return body
                .iter()
                .any(|e| effect_references_player_or_that_player(e, target));
        }
        v2::Effect::BindVariable { expr, body, .. } => {
            return zone_op::value_expr_references_player_or_that_player(expr, target)
                || body
                    .iter()
                    .any(|e| effect_references_player_or_that_player(e, target));
        }
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            return then_body
                .iter()
                .any(|e| effect_references_player_or_that_player(e, target))
                || else_body
                    .iter()
                    .any(|e| effect_references_player_or_that_player(e, target));
        }
        _ => {}
    }
    subject_has
}

/// Fuse `[MutateObject(PutCounters { kind, count }), AbilityCounterCap { kind, max }]`
/// (e.g. Clockwork Steed/Avian/Swarm/Beast) by clamping added counters to `min(count, max - existing)`.
fn try_fuse_ability_counter_cap(effects: &[v2::Effect], i: usize) -> Option<(v2::Effect, usize)> {
    let v2::Effect::MutateObject {
        subject,
        mutation: v2::ObjectMutation::PutCounters { kind, count },
        duration,
    } = effects.get(i)?
    else {
        return None;
    };
    let v2::Effect::AbilityCounterCap {
        kind: cap_kind,
        max,
    } = effects.get(i + 1)?
    else {
        return None;
    };
    if kind != cap_kind {
        return None;
    }
    let remaining_cap = v2::ValueExpr::Sub(
        Box::new(v2::ValueExpr::Const(i32::from(*max))),
        Box::new(v2::ValueExpr::CounterCount {
            subject: Box::new(subject.clone()),
            kind: kind.clone(),
        }),
    );
    let capped_count = v2::ValueExpr::Min(Box::new(count.clone()), Box::new(remaining_cap));
    Some((
        v2::Effect::MutateObject {
            subject: subject.clone(),
            mutation: v2::ObjectMutation::PutCounters {
                kind: kind.clone(),
                count: capped_count,
            },
            duration: duration.clone(),
        },
        i + 2,
    ))
}

/// Clone a simple controller effect (`CreateToken`, `AdjustLife`, `ZoneOp`, `MutatePlayer`)
/// with `You` substituted by `replacement` for `"Each opponent ... does the same"` clauses.
fn clone_effect_for_player_do_the_same(
    eff: &v2::Effect,
    replacement: v2::PlayerRef,
) -> Option<v2::Effect> {
    match eff {
        v2::Effect::CreateToken {
            controller: v2::PlayerRef::You,
            count,
            spec,
            modifiers,
        } => Some(v2::Effect::CreateToken {
            controller: replacement,
            count: count.clone(),
            spec: spec.clone(),
            modifiers: modifiers.clone(),
        }),
        v2::Effect::AdjustLife {
            player: v2::PlayerRef::You,
            amount,
            op,
        } => Some(v2::Effect::AdjustLife {
            player: replacement,
            amount: amount.clone(),
            op: *op,
        }),
        v2::Effect::ZoneOp {
            actor: v2::PlayerRef::You,
            op,
            subject,
            from,
            to,
            modifiers,
            except,
            count,
        } => {
            let new_subject = match subject {
                v2::SubjectRef::Player(v2::PlayerRef::You) => v2::SubjectRef::Player(replacement),
                other => other.clone(),
            };
            Some(v2::Effect::ZoneOp {
                actor: replacement,
                op: op.clone(),
                subject: new_subject,
                from: from.clone(),
                to: to.clone(),
                modifiers: modifiers.clone(),
                except: except.clone(),
                count: count.clone(),
            })
        }
        v2::Effect::MutatePlayer {
            player: v2::PlayerRef::You,
            mutation,
            duration,
        } => Some(v2::Effect::MutatePlayer {
            player: replacement,
            mutation: mutation.clone(),
            duration: duration.clone(),
        }),
        _ => None,
    }
}

/// Fuse `[base_effect(You), ForEach { over, body: [MutatePlayer(ThatPlayer, DoTheSame)] }]`
/// (e.g. Curse of Disturbance / Vitality / Opulence / Verbosity) or direct `MutatePlayer(p, DoTheSame)`.
fn try_fuse_player_action_do_the_same(
    effects: &[v2::Effect],
    i: usize,
) -> Option<(Vec<v2::Effect>, usize)> {
    let base = effects.get(i)?;
    match effects.get(i + 1)? {
        v2::Effect::ForEach { over, body }
            if matches!(
                body.as_slice(),
                [v2::Effect::MutatePlayer {
                    player: v2::PlayerRef::ThatPlayer,
                    mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::DoTheSame),
                    duration: v2::Duration::Instant,
                }]
            ) =>
        {
            let cloned = clone_effect_for_player_do_the_same(base, v2::PlayerRef::ThatPlayer)?;
            Some((
                vec![
                    base.clone(),
                    v2::Effect::ForEach {
                        over: over.clone(),
                        body: vec![cloned],
                    },
                ],
                i + 2,
            ))
        }
        v2::Effect::MutatePlayer {
            player,
            mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::DoTheSame),
            duration: v2::Duration::Instant,
        } => {
            let cloned = clone_effect_for_player_do_the_same(base, *player)?;
            Some((vec![base.clone(), cloned], i + 2))
        }
        _ => None,
    }
}

fn is_anaphoric_enters_tapped_and_attacking(
    eff: &v2::Effect,
) -> Option<(Option<v2::PlayerRef>, bool)> {
    let v2::Effect::EntersTappedAndAttacking {
        subject,
        from,
        to,
        defending,
        or_planeswalker_or_battle,
        ..
    } = eff
    else {
        return None;
    };
    if !from.is_empty() || to.zone != v2::ZoneKind::Battlefield || to.under_control.is_some() {
        return None;
    }
    let is_anaphoric_or_token = match subject {
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::Them
            | v2::AnaphoraRef::ThatToken
            | v2::AnaphoraRef::ThoseTokens
            | v2::AnaphoraRef::ThatCard
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThoseCreatures
            | v2::AnaphoraRef::ThatPermanent,
        ) => true,
        v2::SubjectRef::Group(f) => f.token == Some(true),
        _ => false,
    };
    if !is_anaphoric_or_token {
        return None;
    }
    Some((*defending, *or_planeswalker_or_battle))
}

fn mark_effect_enters_tapped_and_attacking(eff: &mut v2::Effect) -> bool {
    match eff {
        v2::Effect::CreateToken { modifiers, .. } => {
            modifiers.tapped = true;
            modifiers.attacking = true;
            true
        }
        v2::Effect::ZoneOp {
            op: v2::ZoneOpKind::Move,
            to: Some(dest),
            modifiers,
            ..
        } if dest.zone == v2::ZoneKind::Battlefield => {
            modifiers.tapped = true;
            modifiers.attacking = true;
            true
        }
        v2::Effect::Optional { body, .. } | v2::Effect::ForEach { body, .. } => body
            .last_mut()
            .is_some_and(mark_effect_enters_tapped_and_attacking),
        _ => false,
    }
}

fn patch_emitted_attacking_defender(
    instructions: &mut [Instruction],
    def_sel: &PlayerSelector,
    def_scope: Option<spellwake_engine::token::AttackingDefenderScope>,
) {
    for ins in instructions {
        match ins {
            Instruction::ZoneOp(spec) => {
                if matches!(
                    spec.destination,
                    EngineZoneDest::Battlefield {
                        attacking: true,
                        ..
                    }
                ) {
                    spec.attacking_defender = Some(def_sel.clone());
                }
            }
            Instruction::CreateTokens { creations } => {
                if let Some(scope) = def_scope {
                    for g in creations.iter_mut() {
                        if g.attacking_defender.is_some() {
                            g.attacking_defender = Some(scope);
                        }
                    }
                }
            }
            Instruction::MutateObject(spec) => {
                if let Some(scope) = def_scope
                    && let EngineObjectMutation::TokenAttach(
                        spellwake_engine::toolbox::TokenAttachOp::CreateCopy(copy_spec),
                    ) = &mut spec.op
                    && copy_spec.enters_attacking
                {
                    copy_spec.defender_scope = scope;
                }
            }
            Instruction::RepeatLoop(spec) => {
                patch_emitted_attacking_defender(&mut spec.body.instructions, def_sel, def_scope);
            }
            Instruction::ForEach { body, .. } | Instruction::ForEachPlayerQuery { body, .. } => {
                patch_emitted_attacking_defender(&mut body.instructions, def_sel, def_scope);
            }
            _ => {}
        }
    }
}

/// Fuse `[CreateToken | ZoneOp(->BF) | Optional/ForEach, EntersTappedAndAttacking(Anaphora, from: [])]`
/// (and conditional `[CreateToken, BranchCondition([EntersTappedAndAttacking])]`) directly onto the
/// preceding entry instruction so tokens/cards enter tapped and attacking without a redundant move.
fn try_fuse_enters_tapped_and_attacking_followup(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    let Some(next) = effects.get(i + 1) else {
        return Ok(None);
    };
    if let Some((defending, or_pw)) = is_anaphoric_enters_tapped_and_attacking(next) {
        let mut modified = effects[i].clone();
        if !mark_effect_enters_tapped_and_attacking(&mut modified) {
            return Ok(None);
        }
        let start = acc.instructions.len();
        lower_step_with_target_dispatch(&modified, acc, ctx)?;
        if let Some(def_player) = defending {
            let def_sel = lower_player_selector(def_player, acc, ctx)?;
            let def_scope = atoms::lower_resolving_player(def_player, acc, ctx)
                .ok()
                .map(|rp| {
                    if or_pw {
                        spellwake_engine::token::AttackingDefenderScope::PlayerOrTheirPlaneswalker(
                            rp,
                        )
                    } else {
                        spellwake_engine::token::AttackingDefenderScope::Player(rp)
                    }
                });
            patch_emitted_attacking_defender(&mut acc.instructions[start..], &def_sel, def_scope);
        }
        return Ok(Some(i + 2));
    }
    if let v2::Effect::BranchCondition {
        condition,
        then_body,
        else_body,
    } = next
        && else_body.is_empty()
        && then_body.len() == 1
        && !cond_mentions_anaphora(condition)
        && let Some((defending, or_pw)) = is_anaphoric_enters_tapped_and_attacking(&then_body[0])
        && matches!(effects[i], v2::Effect::CreateToken { .. })
    {
        let mut modified = effects[i].clone();
        if !mark_effect_enters_tapped_and_attacking(&mut modified) {
            return Ok(None);
        }
        let branch = v2::Effect::BranchCondition {
            condition: condition.clone(),
            then_body: vec![modified],
            else_body: vec![effects[i].clone()],
        };
        let start = acc.instructions.len();
        lower_step_with_target_dispatch(&branch, acc, ctx)?;
        if let Some(def_player) = defending {
            let def_sel = lower_player_selector(def_player, acc, ctx)?;
            let def_scope = atoms::lower_resolving_player(def_player, acc, ctx)
                .ok()
                .map(|rp| {
                    if or_pw {
                        spellwake_engine::token::AttackingDefenderScope::PlayerOrTheirPlaneswalker(
                            rp,
                        )
                    } else {
                        spellwake_engine::token::AttackingDefenderScope::Player(rp)
                    }
                });
            patch_emitted_attacking_defender(&mut acc.instructions[start..], &def_sel, def_scope);
        }
        return Ok(Some(i + 2));
    }
    Ok(None)
}

fn try_fuse_for_each_player_who_does(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    if ctx.in_loop_player {
        return Ok(None);
    }
    let Some(v2::Effect::ForEach {
        over: v2::ForEachDomain::EachPlayerWhoDoes(does_player),
        body: does_body,
    }) = effects.get(i + 1)
    else {
        return Ok(None);
    };
    if does_body.is_empty()
        || !matches!(
            does_player,
            v2::PlayerRef::EachPlayer
                | v2::PlayerRef::EachOpponent
                | v2::PlayerRef::EachOtherPlayer
                | v2::PlayerRef::EachOtherOpponent
        )
    {
        return Ok(None);
    }

    let actor_matches = |actor: v2::PlayerRef| -> bool {
        actor == *does_player
            || (actor == v2::PlayerRef::EachPlayer
                && matches!(
                    does_player,
                    v2::PlayerRef::EachOpponent
                        | v2::PlayerRef::EachOtherPlayer
                        | v2::PlayerRef::EachOtherOpponent
                ))
    };

    let (first_actor, first_effs_raw): (v2::PlayerRef, Vec<v2::Effect>) = match &effects[i] {
        v2::Effect::ZoneOp { actor, op, .. }
            if actor_matches(*actor)
                && matches!(
                    op,
                    v2::ZoneOpKind::Discard { .. }
                        | v2::ZoneOpKind::Sacrifice
                        | v2::ZoneOpKind::Exile { .. }
                        | v2::ZoneOpKind::Move
                ) =>
        {
            (*actor, vec![effects[i].clone()])
        }
        v2::Effect::Optional { actor, body } if actor_matches(*actor) && !body.is_empty() => {
            (*actor, vec![effects[i].clone()])
        }
        v2::Effect::MutatePlayer {
            player,
            mutation: v2::PlayerMutation::PayCost(_),
            ..
        } if actor_matches(*player) => (*player, vec![effects[i].clone()]),
        v2::Effect::ForEach {
            over: v2::ForEachDomain::Player(p),
            body,
        } if actor_matches(*p) && !body.is_empty() => (*p, body.clone()),
        _ => return Ok(None),
    };

    let mut rewritten_first = first_effs_raw;
    for sub in &mut rewritten_first {
        rewrite_loop_effect(sub, first_actor);
    }
    let first_selector = lower_player_selector(first_actor, acc, ctx)?;
    let does_selector = lower_player_selector(*does_player, acc, ctx)?;
    let track_slot = ctx.alloc_binding()?;
    let per_player_followup = first_actor != *does_player
        || does_body
            .iter()
            .any(|e| effect_references_player_or_that_player(e, *does_player));

    if !per_player_followup {
        let selector = does_selector;
        // Case A (Tempting Offer): count how many players did the action in APNAP order,
        // then repeat the controller's followup that many times after all players have acted.
        let count_key = StateTrackKeySpec {
            scope: StateTrackScope::Player(Box::new(PlayerSelector::Resolving(
                ResolvingPlayer::Controller,
            ))),
            name: format!("v2:who_does_count:{}", track_slot.0),
        };
        let prev_loop = ctx.in_loop_player;
        let prev_succeeded = ctx.last_succeeded_binding;
        let prev_moved = ctx.last_moved_binding;
        let prev_unchosen = ctx.last_unchosen_binding;

        ctx.in_loop_player = true;
        ctx.last_succeeded_binding = None;
        let inherit_first_target = acc.target_set
            && atoms::target_is_object_like(&acc.target)
            && ctx.last_moved_binding.is_none()
            && body_uses_object_anaphora(&rewritten_first);
        let loop_body_res = (|| -> LowerResult<ExecutableBody> {
            let mut sub_acc = BodyAcc::new();
            if inherit_first_target {
                sub_acc.target = acc.target.clone();
                sub_acc.target_set = true;
            }
            lower_effects_into(&rewritten_first, &mut sub_acc, ctx)?;
            if inherit_first_target {
                sub_acc.target = BodyTarget::None;
                sub_acc.target_set = false;
            }
            let did_cond = if let Some(ok_slot) = ctx.last_succeeded_binding {
                EngineConditionExpr::BoundBool(ok_slot)
            } else if last_instruction_sets_action_succeeded(sub_acc.instructions.last()) {
                EngineConditionExpr::Compare {
                    left: Box::new(EngineValueExpr::event(EventValueKind::LastActionSucceeded)),
                    op: Comparison::GreaterOrEqual,
                    right: Box::new(EngineValueExpr::literal(1)),
                }
            } else {
                return Err(LoweringError::Unsupported("v2:for-each-player-who-does"));
            };
            let branch_idx = sub_acc.instructions.len();
            sub_acc.push(Instruction::BranchCondition {
                condition: Box::new(did_cond),
                destination: 0,
            });
            sub_acc.push(Instruction::UpdateStateTrack {
                key: Box::new(count_key.clone()),
                op: StateTrackOp::AddInt(Box::new(EngineValueExpr::literal(1))),
            });
            let after_inc = sub_acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                sub_acc.instructions.get_mut(branch_idx)
            {
                *destination = after_inc;
            }
            if sub_acc.target_set {
                return Err(LoweringError::Unsupported("v2:for-each-player-who-does"));
            }
            sub_acc.into_body()
        })();

        ctx.in_loop_player = prev_loop;
        ctx.last_succeeded_binding = prev_succeeded;
        ctx.last_moved_binding = prev_moved;
        ctx.last_unchosen_binding = prev_unchosen;

        let loop_body = loop_body_res?;
        let inherit_repeat_target = acc.target_set
            && atoms::target_is_object_like(&acc.target)
            && ctx.last_moved_binding.is_none()
            && body_uses_object_anaphora(does_body);
        let repeat_body = if inherit_repeat_target {
            let mut r_acc = BodyAcc::new();
            r_acc.target = acc.target.clone();
            r_acc.target_set = true;
            lower_effects_into(does_body, &mut r_acc, ctx)?;
            r_acc.target = BodyTarget::None;
            r_acc.target_set = false;
            r_acc.into_body()?
        } else {
            let body = lower_effect_body(does_body, ctx)?;
            if body.target != BodyTarget::None {
                return Err(LoweringError::Unsupported("v2:for-each-player-who-does"));
            }
            body
        };

        acc.push(Instruction::UpdateStateTrack {
            key: Box::new(count_key.clone()),
            op: StateTrackOp::SetInt(Box::new(EngineValueExpr::literal(0))),
        });
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(selector),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(loop_body),
        });
        acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec::counted(
            EngineValueExpr::StateTrackInt(Box::new(count_key.clone())),
            repeat_body,
        ))));
        acc.push(Instruction::UpdateStateTrack {
            key: Box::new(count_key),
            op: StateTrackOp::Clear,
        });
        return Ok(Some(i + 2));
    }

    // Case B (per-player two-phase followup, e.g. Step Between Worlds, Borderland Explorer):
    // Pass 1 records each acting player in a per-player StateTrack flag; Pass 2 runs the
    // followup in APNAP order for each flagged player and clears the flag.
    let per_player_key = StateTrackKeySpec {
        scope: StateTrackScope::Player(Box::new(PlayerSelector::Bound(BindingId::LOOP_PLAYER))),
        name: format!("v2:who_does:{}", track_slot.0),
    };
    let mut rewritten_does_body = does_body.clone();
    for sub in &mut rewritten_does_body {
        rewrite_loop_effect(sub, *does_player);
    }

    let prev_loop = ctx.in_loop_player;
    let prev_succeeded = ctx.last_succeeded_binding;
    let prev_moved = ctx.last_moved_binding;
    let prev_unchosen = ctx.last_unchosen_binding;

    ctx.in_loop_player = true;
    ctx.last_succeeded_binding = None;
    let pass1_res = (|| -> LowerResult<ExecutableBody> {
        let mut sub_acc = BodyAcc::new();
        sub_acc.push(Instruction::UpdateStateTrack {
            key: Box::new(per_player_key.clone()),
            op: StateTrackOp::SetInt(Box::new(EngineValueExpr::literal(0))),
        });
        lower_effects_into(&rewritten_first, &mut sub_acc, ctx)?;
        let did_cond = if let Some(ok_slot) = ctx.last_succeeded_binding {
            EngineConditionExpr::BoundBool(ok_slot)
        } else if last_instruction_sets_action_succeeded(sub_acc.instructions.last()) {
            EngineConditionExpr::Compare {
                left: Box::new(EngineValueExpr::event(EventValueKind::LastActionSucceeded)),
                op: Comparison::GreaterOrEqual,
                right: Box::new(EngineValueExpr::literal(1)),
            }
        } else {
            return Err(LoweringError::Unsupported("v2:for-each-player-who-does"));
        };
        let branch_idx = sub_acc.instructions.len();
        sub_acc.push(Instruction::BranchCondition {
            condition: Box::new(did_cond),
            destination: 0,
        });
        sub_acc.push(Instruction::UpdateStateTrack {
            key: Box::new(per_player_key.clone()),
            op: StateTrackOp::SetInt(Box::new(EngineValueExpr::literal(1))),
        });
        let after_mark = sub_acc.instructions.len();
        if let Some(Instruction::BranchCondition { destination, .. }) =
            sub_acc.instructions.get_mut(branch_idx)
        {
            *destination = after_mark;
        }
        if sub_acc.target_set {
            return Err(LoweringError::Unsupported("v2:for-each-player-who-does"));
        }
        sub_acc.into_body()
    })();

    ctx.last_succeeded_binding = None;
    ctx.last_moved_binding = None;
    ctx.last_unchosen_binding = None;
    let pass2_res = (|| -> LowerResult<ExecutableBody> {
        let mut sub_acc = BodyAcc::new();
        let branch_idx = sub_acc.instructions.len();
        sub_acc.push(Instruction::BranchCondition {
            condition: Box::new(EngineConditionExpr::Compare {
                left: Box::new(EngineValueExpr::StateTrackInt(Box::new(
                    per_player_key.clone(),
                ))),
                op: Comparison::GreaterOrEqual,
                right: Box::new(EngineValueExpr::literal(1)),
            }),
            destination: 0,
        });
        sub_acc.push(Instruction::UpdateStateTrack {
            key: Box::new(per_player_key.clone()),
            op: StateTrackOp::Clear,
        });
        lower_effects_into(&rewritten_does_body, &mut sub_acc, ctx)?;
        let after_body = sub_acc.instructions.len();
        if let Some(Instruction::BranchCondition { destination, .. }) =
            sub_acc.instructions.get_mut(branch_idx)
        {
            *destination = after_body;
        }
        if sub_acc.target_set {
            return Err(LoweringError::Unsupported("v2:for-each-player-who-does"));
        }
        sub_acc.into_body()
    })();

    ctx.in_loop_player = prev_loop;
    ctx.last_succeeded_binding = prev_succeeded;
    ctx.last_moved_binding = prev_moved;
    ctx.last_unchosen_binding = prev_unchosen;

    let pass1_body = pass1_res?;
    let pass2_body = pass2_res?;
    acc.push(Instruction::ForEachPlayerQuery {
        selector: Box::new(first_selector),
        bind_player: BindingId::LOOP_PLAYER,
        body: Box::new(pass1_body),
    });
    acc.push(Instruction::ForEachPlayerQuery {
        selector: Box::new(does_selector),
        bind_player: BindingId::LOOP_PLAYER,
        body: Box::new(pass2_body),
    });
    Ok(Some(i + 2))
}

fn lower_for_each_player_collecting_moved(
    player_ref: v2::PlayerRef,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let selector = lower_player_selector(player_ref, acc, ctx)?;
    let tag_slot = ctx.alloc_binding()?;
    let tag_key = TagKey::Label(format!("v2:loop_moved:{}", tag_slot.0));

    let prev_loop = ctx.in_loop_player;
    let prev_moved = ctx.last_moved_binding;
    ctx.in_loop_player = true;
    ctx.last_moved_binding = None;
    let mut sub_acc = BodyAcc::new();
    let res = lower_effects_into(body, &mut sub_acc, ctx);
    let inner_moved = ctx.last_moved_binding;
    ctx.in_loop_player = prev_loop;
    ctx.last_moved_binding = prev_moved;
    res?;

    if sub_acc.target_set
        && let Some(affected) = map_group_player_ref_to_affected(player_ref)
        && try_lift_per_player_target_loop(affected, acc, &mut sub_acc, ctx)?
    {
        return Ok(());
    }

    let search_insert_idx = if inner_moved.is_none() {
        sub_acc
            .instructions
            .iter()
            .rposition(|ins| matches!(ins, Instruction::SearchLibrary { .. }))
    } else {
        None
    };
    let moved_query = if let Some(slot) = inner_moved {
        Some(ObjectQuery::Bound(slot))
    } else if search_insert_idx.is_some() {
        Some(ObjectQuery::LastMoved)
    } else if sub_acc
        .instructions
        .iter()
        .any(|ins| matches!(ins, Instruction::CreateTokens { .. }))
    {
        Some(ObjectQuery::CreatedTokens)
    } else {
        None
    };

    if let Some(mq) = moved_query {
        let tagged_query = ObjectQuery::Tagged {
            key: tag_key.clone(),
            value: Some(TagValue::Unit),
            zone: None,
            filter: None,
        };
        acc.push(Instruction::SetObjectTag {
            query: Box::new(tagged_query.clone()),
            key: tag_key.clone(),
            value: None,
        });
        let tag_ins = Instruction::SetObjectTag {
            query: Box::new(mq),
            key: tag_key.clone(),
            value: Some(TagValue::Unit),
        };
        if let Some(search_idx) = search_insert_idx {
            let insert_at = search_idx + 1;
            for ins in &mut sub_acc.instructions {
                ins.shift_jumps(1, insert_at);
            }
            sub_acc.instructions.insert(insert_at, tag_ins);
        } else {
            sub_acc.push(tag_ins);
        }
        let sub_body = sub_acc.into_body()?;
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(selector),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(sub_body),
        });
        let collected_slot = ctx.alloc_binding()?;
        let mut collect_spec = ZoneOpSpec::move_all(tagged_query.clone(), EngineZoneDest::None);
        collect_spec.bind_moved = Some(collected_slot);
        acc.push(Instruction::ZoneOp(Box::new(collect_spec)));
        acc.push(Instruction::SetObjectTag {
            query: Box::new(tagged_query),
            key: tag_key,
            value: None,
        });
        ctx.last_moved_binding = Some(collected_slot);
    } else {
        let sub_body = sub_acc.into_body()?;
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(selector),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(sub_body),
        });
    }
    Ok(())
}

fn lower_branch_condition(
    cond: &v2::ConditionExpr,
    then_body: &[v2::Effect],
    else_body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if then_body.is_empty() && else_body.is_empty() {
        return Err(LoweringError::Unsupported("v2:branch-both-empty"));
    }

    // Hoisted per-creature keyword check wrapping a group mutation (e.g. Akroma, Vision of Ixidor:
    // "each other creature you control gets +1/+1 if it has flying, +1/+1 if it has first strike...").
    if else_body.is_empty()
        && let v2::ConditionExpr::HasKeyword { subject, keyword } = cond
        && matches!(
            subject.as_ref(),
            v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCreature)
        )
        && let [
            v2::Effect::MutateObject {
                subject: v2::SubjectRef::Each(flt) | v2::SubjectRef::All(flt),
                mutation,
                duration,
            },
        ] = then_body
    {
        let mut restricted = flt.clone();
        restricted.required_keywords.push(*keyword);
        let rewritten = v2::Effect::MutateObject {
            subject: v2::SubjectRef::Each(restricted),
            mutation: mutation.clone(),
            duration: duration.clone(),
        };
        return lower_step_with_target_dispatch(&rewritten, acc, ctx);
    }

    if let Some((payer, pay_cost)) = extract_player_pays_cost_condition(cond) {
        if then_body.is_empty() && !else_body.is_empty() {
            return lower_unless(else_body, Some(payer), Some(&pay_cost), None, acc, ctx);
        }
        if !then_body.is_empty() && else_body.is_empty() {
            let pay_eff = v2::Effect::MutatePlayer {
                player: payer,
                mutation: v2::PlayerMutation::PayCost(pay_cost),
                duration: v2::Duration::Instant,
            };
            let mut opt_body = Vec::with_capacity(1 + then_body.len());
            opt_body.push(pay_eff);
            opt_body.extend_from_slice(then_body);
            return lower_optional(payer, &opt_body, acc, ctx);
        }
        // Both `then_body` (if paid) and `else_body` (if declined) are non-empty.
        let paid_branch = {
            let mut v = Vec::with_capacity(1 + then_body.len());
            v.push(v2::Effect::MutatePlayer {
                player: payer,
                mutation: v2::PlayerMutation::PayCost(pay_cost),
                duration: v2::Duration::Instant,
            });
            v.extend_from_slice(then_body);
            v
        };
        let branches = vec![paid_branch, else_body.to_vec()];
        let chooser_sel = atoms::lower_player_ref(payer, acc, ctx)?;
        return lower_option_branches(
            chooser_sel,
            &branches,
            ChoiceCategory::Generic,
            1,
            1,
            false,
            acc,
            ctx,
        );
    }

    let rewritten_then_storage;
    let effective_then = if let Some(diff_expr) = derive_difference_expr(cond) {
        let (rewritten, changed) = rewrite_difference_in_effects(then_body, &diff_expr);
        if changed {
            rewritten_then_storage = rewritten;
            rewritten_then_storage.as_slice()
        } else {
            then_body
        }
    } else {
        then_body
    };

    // Pre-register a single unambiguous target from `else_body` or `then_body` when either
    // `cond` references that target via anaphora (e.g. "Destroy target artifact if its mana value
    // is 2 or less") or `try_fuse_replace_previous` moved the original targeting effect into
    // `else_body` while `then_body` references it via anaphora (e.g. Colossal Growth, Increasing
    // Confusion, Hypnotic Cloud).
    if !acc.target_set
        && !effective_then.is_empty()
        && !else_body.is_empty()
        && matches!(
            cond,
            v2::ConditionExpr::EventCheck(v2::EventCheckKind::KeywordCostPaid(
                v2::KeywordKind::Kicker
            )) | v2::ConditionExpr::Flag(v2::ConditionFlag::WasKicked)
        )
        && let (Some(kicked_subj), Some(base_subj)) = (
            find_first_direct_target(effective_then),
            find_first_direct_target(else_body),
        )
        && kicked_subj != base_subj
        && let (Ok((kicked_bt, kicked_tc)), Ok((base_bt, base_tc))) = (
            atoms::lower_subject_to_target(kicked_subj, ctx),
            atoms::lower_subject_to_target(base_subj, ctx),
        )
        && kicked_bt != base_bt
        && matches!(
            base_tc,
            v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1)
        )
        && kicked_tc == base_tc
        && let (Some(base_kind), Some(kicked_kind)) = (
            SingleTargetKind::from_body_target(&base_bt),
            SingleTargetKind::from_body_target(&kicked_bt),
        )
    {
        let (min, max) = atoms::lower_target_count_bounds(base_tc)?;
        let slot_id = ctx.alloc_binding()?;
        acc.register_multi_slot(
            TargetSlotSpec::new(base_kind, min, max, slot_id).with_kicker_widened_kind(kicked_kind),
        )?;
        ctx.has_object_target = true;
        let anaph = v2::SubjectRef::Anaphora(v2::AnaphoraRef::SameTarget);
        let rw_then: Vec<v2::Effect> = effective_then
            .iter()
            .map(|e| rewrite_direct_target_to_anaphora(e, kicked_subj, &anaph))
            .collect();
        let rw_else: Vec<v2::Effect> = else_body
            .iter()
            .map(|e| rewrite_direct_target_to_anaphora(e, base_subj, &anaph))
            .collect();
        return lower_branch_condition(cond, &rw_then, &rw_else, acc, ctx);
    }

    if !acc.target_set {
        let pre_target = if !else_body.is_empty()
            && find_first_direct_target(effective_then).is_none()
        {
            find_first_direct_target(else_body)
        } else if cond_mentions_anaphora(cond) {
            find_first_direct_target(effective_then).or_else(|| find_first_direct_target(else_body))
        } else {
            None
        }
        .or_else(|| find_first_direct_target_in_cond(cond));
        if let Some(target_subj) = pre_target
            && let Ok((bt, tc)) = atoms::lower_subject_to_target(target_subj, ctx)
        {
            acc.register_target(bt, tc)?;
            sync_ctx_target_flags(acc, ctx);
            if matches!(acc.target, BodyTarget::Player { .. }) {
                ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            }
        } else if !else_body.is_empty()
            && find_first_direct_player_target(effective_then).is_none()
            && let Some(pt) = find_first_direct_player_target(else_body)
        {
            acc.register_target(pt, v2::TargetCount::Exact(1))?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
        }
    }

    let prev_attached_host_antecedent = ctx.attached_host_antecedent;
    if !ctx.has_object_target
        && !ctx.has_spell_target
        && ctx.last_moved_binding.is_none()
        && !ctx.attached_host_antecedent
        && !(ctx.in_trigger && ctx.trigger_has_object_subject)
        && then_body.iter().any(|eff| match eff {
            v2::Effect::MutateObject { subject, .. }
            | v2::Effect::ZoneOp { subject, .. }
            | v2::Effect::DealDamage {
                target: subject, ..
            } => matches!(
                subject,
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::EquippedCreature
                        | v2::AnaphoraRef::EnchantedCreature
                        | v2::AnaphoraRef::EnchantedPermanent
                )
            ),
            _ => false,
        })
    {
        ctx.attached_host_antecedent = true;
    }
    let prev_self_antecedent = ctx.self_antecedent;
    if !ctx.has_object_target
        && !ctx.has_spell_target
        && ctx.last_moved_binding.is_none()
        && !ctx.attached_host_antecedent
        && !ctx.self_antecedent
        && !(ctx.in_trigger && ctx.trigger_has_object_subject)
        && then_body.iter().any(|eff| match eff {
            v2::Effect::MutateObject { subject, .. }
            | v2::Effect::ZoneOp { subject, .. }
            | v2::Effect::DealDamage {
                source: subject, ..
            } => matches!(subject, v2::SubjectRef::SelfObject),
            _ => false,
        })
    {
        ctx.self_antecedent = true;
    }

    register_condition_player_targets(cond, acc, ctx)?;
    let lowered_cond = {
        let raw = condition::lower_condition_expr(cond, ctx);
        ctx.attached_host_antecedent = prev_attached_host_antecedent;
        ctx.self_antecedent = prev_self_antecedent;
        let raw = raw?;
        // Promote target-referencing top-level `Compare` to `Resolution` when safe so the body
        // validator recognizes the target operand used by the condition (e.g. Tithe, Waking the
        // Trolls) without hitting flow-fact gates on move/discard/reveal matchers.
        match raw {
            EngineConditionExpr::Compare { left, op, right }
                if acc.target_set
                    && !effective_then.is_empty()
                    && (left.uses_target() || right.uses_target())
                    && value_expr_safe_for_resolution_condition(&left)
                    && value_expr_safe_for_resolution_condition(&right) =>
            {
                EngineConditionExpr::Resolution(Box::new(ResolutionCondition {
                    left: *left,
                    comparison: op,
                    right: *right,
                }))
            }
            other => other,
        }
    };
    let prev_self = ctx.self_antecedent;
    let prev_attached_host = ctx.attached_host_antecedent;
    if cond_mentions_self(cond) {
        ctx.self_antecedent = true;
    }
    if cond_mentions_attached_host(cond) {
        ctx.attached_host_antecedent = true;
    }

    let prev_prior_compare_diff = ctx.prior_compare_diff.take();
    ctx.prior_compare_diff = match &lowered_cond {
        EngineConditionExpr::Compare { left, op, right } => match op {
            Comparison::Less | Comparison::LessOrEqual => {
                Some(((**right).clone(), (**left).clone()))
            }
            Comparison::Greater
            | Comparison::GreaterOrEqual
            | Comparison::Equal
            | Comparison::NotEqual => Some(((**left).clone(), (**right).clone())),
            Comparison::IsPrime => None,
        },
        EngineConditionExpr::Resolution(rc) => match rc.comparison {
            Comparison::Less | Comparison::LessOrEqual => Some((rc.right.clone(), rc.left.clone())),
            Comparison::Greater
            | Comparison::GreaterOrEqual
            | Comparison::Equal
            | Comparison::NotEqual => Some((rc.left.clone(), rc.right.clone())),
            Comparison::IsPrime => None,
        },
        _ => None,
    };
    let prev_zone_put = ctx.last_zone_put;
    let prev_moved = ctx.last_moved_binding;
    let prev_unchosen = ctx.last_unchosen_binding;
    let prev_succeeded = ctx.last_succeeded_binding;
    let prev_cf_depth = ctx.inside_control_flow_depth;
    ctx.inside_control_flow_depth = prev_cf_depth + 1;
    let res: LowerResult<()> = (|| {
        if effective_then.is_empty() {
            let negated = EngineConditionExpr::Not(Box::new(lowered_cond));
            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(negated),
                destination: 0,
            });
            lower_effects_into(else_body, acc, ctx)?;
            let after_else = acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                acc.instructions.get_mut(branch_idx)
            {
                *destination = after_else;
            }
            if let Some(slot) = ctx.last_succeeded_binding
                && ctx.last_succeeded_binding != prev_succeeded
            {
                for ins in &mut acc.instructions {
                    ins.shift_jumps(1, branch_idx);
                }
                acc.instructions.insert(
                    branch_idx,
                    Instruction::BindEnv {
                        binding: slot,
                        value: Box::new(ExecValue::Bool(false)),
                    },
                );
            }
            return Ok(());
        }

        let mut branch_idx = acc.instructions.len();
        acc.push(Instruction::BranchCondition {
            condition: Box::new(lowered_cond),
            destination: 0,
        });
        lower_effects_into(effective_then, acc, ctx)?;
        let then_moved = ctx.last_moved_binding;
        let then_unchosen = ctx.last_unchosen_binding;
        let then_succeeded = ctx.last_succeeded_binding;

        if else_body.is_empty() {
            let after_then = acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                acc.instructions.get_mut(branch_idx)
            {
                *destination = after_then;
            }
            if let Some((_, crate::v2_lowering::ctx::ZonePutTracker::BoundBool(slot))) =
                ctx.last_zone_put
                && ctx.last_zone_put != prev_zone_put
            {
                for ins in &mut acc.instructions {
                    ins.shift_jumps(1, branch_idx);
                }
                acc.instructions.insert(
                    branch_idx,
                    Instruction::BindEnv {
                        binding: slot,
                        value: Box::new(ExecValue::Bool(false)),
                    },
                );
                branch_idx += 1;
            }
            if let Some(slot) = then_succeeded
                && then_succeeded != prev_succeeded
            {
                for ins in &mut acc.instructions {
                    ins.shift_jumps(1, branch_idx);
                }
                acc.instructions.insert(
                    branch_idx,
                    Instruction::BindEnv {
                        binding: slot,
                        value: Box::new(ExecValue::Bool(false)),
                    },
                );
                branch_idx += 1;
            }
            if let Some(slot) = then_moved
                && then_moved != prev_moved
            {
                for ins in &mut acc.instructions {
                    ins.shift_jumps(1, branch_idx);
                }
                acc.instructions.insert(
                    branch_idx,
                    Instruction::BindEnv {
                        binding: slot,
                        value: Box::new(ExecValue::Objects(Vec::new())),
                    },
                );
            }
            return Ok(());
        }

        let mut jump_idx = acc.instructions.len();
        acc.push(Instruction::Jump { destination: 0 });
        let else_start = acc.instructions.len();
        if let Some(Instruction::BranchCondition { destination, .. }) =
            acc.instructions.get_mut(branch_idx)
        {
            *destination = else_start;
        }
        ctx.last_moved_binding = prev_moved;
        ctx.last_unchosen_binding = prev_unchosen;
        ctx.last_succeeded_binding = prev_succeeded;
        lower_effects_into(else_body, acc, ctx)?;
        let else_moved = ctx.last_moved_binding;
        let else_unchosen = ctx.last_unchosen_binding;
        let else_succeeded = ctx.last_succeeded_binding;
        if let (Some(tm), Some(em)) = (then_moved, else_moved)
            && tm != em
            && Some(tm) != prev_moved
            && Some(em) != prev_moved
        {
            let merged_moved = ctx.alloc_binding()?;
            let mut copy_then = ZoneOpSpec::move_all(ObjectQuery::Bound(tm), EngineZoneDest::None);
            copy_then.bind_moved = Some(merged_moved);
            for ins in &mut acc.instructions {
                ins.shift_jumps(1, jump_idx + 1);
            }
            acc.instructions
                .insert(jump_idx, Instruction::ZoneOp(Box::new(copy_then)));
            jump_idx += 1;
            let mut copy_else = ZoneOpSpec::move_all(ObjectQuery::Bound(em), EngineZoneDest::None);
            copy_else.bind_moved = Some(merged_moved);
            acc.push(Instruction::ZoneOp(Box::new(copy_else)));
            ctx.last_moved_binding = Some(merged_moved);
        }
        if let (Some(tu), Some(eu)) = (then_unchosen, else_unchosen)
            && tu != eu
            && Some(tu) != prev_unchosen
            && Some(eu) != prev_unchosen
        {
            // Both arms produced distinct `unchosen` bindings (e.g. Follow the Lumarets);
            // unify them into one binding slot so a trailing "put the rest..." sees the active arm.
            let merged = ctx.alloc_binding()?;
            let mut copy_then = ZoneOpSpec::move_all(ObjectQuery::Bound(tu), EngineZoneDest::None);
            copy_then.bind_moved = Some(merged);
            for ins in &mut acc.instructions {
                ins.shift_jumps(1, jump_idx + 1);
            }
            acc.instructions
                .insert(jump_idx, Instruction::ZoneOp(Box::new(copy_then)));
            jump_idx += 1;
            let mut copy_else = ZoneOpSpec::move_all(ObjectQuery::Bound(eu), EngineZoneDest::None);
            copy_else.bind_moved = Some(merged);
            acc.push(Instruction::ZoneOp(Box::new(copy_else)));
            ctx.last_unchosen_binding = Some(merged);
        }
        let after_else = acc.instructions.len();
        if let Some(Instruction::Jump { destination }) = acc.instructions.get_mut(jump_idx) {
            *destination = after_else;
        }
        // If only one arm created a new `last_succeeded_binding`, pre-initialize it to `false`
        // before the branch so downstream `IfPrevious` never reads an unbound slot.
        let then_new_ok = then_succeeded.filter(|&s| Some(s) != prev_succeeded);
        let else_new_ok = else_succeeded.filter(|&s| Some(s) != prev_succeeded);
        match (then_new_ok, else_new_ok) {
            (Some(s), None) | (None, Some(s)) => {
                for ins in &mut acc.instructions {
                    ins.shift_jumps(1, branch_idx);
                }
                acc.instructions.insert(
                    branch_idx,
                    Instruction::BindEnv {
                        binding: s,
                        value: Box::new(ExecValue::Bool(false)),
                    },
                );
                ctx.last_succeeded_binding = Some(s);
            }
            (Some(ts), Some(es)) if ts != es => {
                let merged_ok = ctx.alloc_binding()?;
                // Insert 2 instructions before `jump_idx` for the `then` arm and push 2 at end for `else`.
                let then_skip = jump_idx + 2;
                for ins in &mut acc.instructions {
                    ins.shift_jumps(2, jump_idx + 1);
                }
                acc.instructions.insert(
                    jump_idx,
                    Instruction::BranchCondition {
                        condition: Box::new(EngineConditionExpr::BoundBool(ts)),
                        destination: then_skip,
                    },
                );
                acc.instructions.insert(
                    jump_idx + 1,
                    Instruction::BindEnv {
                        binding: merged_ok,
                        value: Box::new(ExecValue::Bool(true)),
                    },
                );
                jump_idx += 2;
                let else_skip = acc.instructions.len() + 2;
                acc.push(Instruction::BranchCondition {
                    condition: Box::new(EngineConditionExpr::BoundBool(es)),
                    destination: else_skip,
                });
                acc.push(Instruction::BindEnv {
                    binding: merged_ok,
                    value: Box::new(ExecValue::Bool(true)),
                });
                let new_after_else = acc.instructions.len();
                if let Some(Instruction::Jump { destination }) = acc.instructions.get_mut(jump_idx)
                {
                    *destination = new_after_else;
                }
                for ins in &mut acc.instructions {
                    ins.shift_jumps(1, branch_idx);
                }
                acc.instructions.insert(
                    branch_idx,
                    Instruction::BindEnv {
                        binding: merged_ok,
                        value: Box::new(ExecValue::Bool(false)),
                    },
                );
                ctx.last_succeeded_binding = Some(merged_ok);
            }
            _ => {}
        }
        let then_new_moved = then_moved.filter(|&s| Some(s) != prev_moved);
        let else_new_moved = else_moved.filter(|&s| Some(s) != prev_moved);
        if let (Some(s), None) | (None, Some(s)) = (then_new_moved, else_new_moved) {
            for ins in &mut acc.instructions {
                ins.shift_jumps(1, branch_idx);
            }
            acc.instructions.insert(
                branch_idx,
                Instruction::BindEnv {
                    binding: s,
                    value: Box::new(ExecValue::Objects(Vec::new())),
                },
            );
            ctx.last_moved_binding = Some(s);
        }
        Ok(())
    })();
    ctx.inside_control_flow_depth = prev_cf_depth;
    ctx.prior_compare_diff = prev_prior_compare_diff;
    ctx.self_antecedent = prev_self;
    ctx.attached_host_antecedent = prev_attached_host;
    res
}

fn value_expr_safe_for_resolution_condition(expr: &EngineValueExpr) -> bool {
    !matches!(
        expr,
        EngineValueExpr::ObjectMatches {
            subject: MatchObjectRef::MovedLibraryCard
                | MatchObjectRef::DestructionTarget
                | MatchObjectRef::DiscardedCard
                | MatchObjectRef::RevealedTop,
            ..
        } | EngineValueExpr::EventValue(
            EventValueKind::SelectedGraveyardExileCreatures
                | EventValueKind::LastSacrificeSucceeded
        )
    )
}

fn lower_if_previous(
    succeeded: bool,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if body.is_empty() {
        return Err(LoweringError::Unsupported("v2:if-previous-empty-body"));
    }
    let cond = if let Some(binding) = ctx.last_succeeded_binding {
        if succeeded {
            EngineConditionExpr::BoundBool(binding)
        } else {
            EngineConditionExpr::Not(Box::new(EngineConditionExpr::BoundBool(binding)))
        }
    } else if last_instruction_sets_action_succeeded(acc.instructions.last()) {
        EngineConditionExpr::Compare {
            left: Box::new(EngineValueExpr::event(EventValueKind::LastActionSucceeded)),
            op: if succeeded {
                Comparison::GreaterOrEqual
            } else {
                Comparison::Equal
            },
            right: Box::new(EngineValueExpr::literal(if succeeded { 1 } else { 0 })),
        }
    } else {
        return Err(LoweringError::Unsupported(
            "v2:if-previous-without-prior-binding",
        ));
    };
    let branch_idx = acc.instructions.len();
    acc.push(Instruction::BranchCondition {
        condition: Box::new(cond),
        destination: 0,
    });
    lower_effects_into(body, acc, ctx)?;
    let after_body = acc.instructions.len();
    if let Some(Instruction::BranchCondition { destination, .. }) =
        acc.instructions.get_mut(branch_idx)
    {
        *destination = after_body;
    }
    Ok(())
}

fn last_instruction_sets_action_succeeded(ins: Option<&Instruction>) -> bool {
    match ins {
        Some(Instruction::StackOp(spec)) => {
            matches!(
                spec.op,
                StackOpKind::Counter { .. } | StackOpKind::ImmediateCast(_)
            )
        }
        Some(Instruction::MutatePlayer(spec)) => matches!(
            spec.op,
            EnginePlayerMutation::Counter { pay: true, .. }
                | EnginePlayerMutation::Behold { .. }
                | EnginePlayerMutation::KeywordAction(
                    PlayerKeywordAction::Blight { .. }
                        | PlayerKeywordAction::CollectEvidence { .. }
                )
        ),
        Some(Instruction::AdjustLife(spec)) => matches!(spec.op, EngineLifeOp::Pay(_)),
        Some(Instruction::ZoneOp(spec)) => !matches!(spec.source, ObjectQuery::Empty),
        Some(Instruction::MutateObject(_)) => true,
        Some(Instruction::PromptChoice(spec)) => matches!(
            spec.domain,
            PromptDomain::Objects { .. } | PromptDomain::Number { .. }
        ),
        Some(Instruction::DrawCards(_) | Instruction::SearchLibrary { .. }) => true,
        _ => false,
    }
}

fn lower_reflexive_trigger(
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let tagged_antecedent = if ctx.last_moved_binding.is_none()
        && ctx.delayed_tag_key.is_none()
        && body_uses_object_anaphora(body)
    {
        outer_antecedent_query_for_delayed(acc, ctx)
    } else {
        None
    };
    let sub_body = if let Some((outer_query, outer_zone)) = tagged_antecedent {
        let tag_slot = ctx.alloc_binding()?;
        let tag_key = TagKey::Label(format!("v2:reflexive:{}", tag_slot.0));
        acc.push(Instruction::SetObjectTag {
            query: Box::new(outer_query),
            key: tag_key.clone(),
            value: Some(TagValue::Unit),
        });
        let prev_tag = ctx.delayed_tag_key.replace((tag_key.clone(), outer_zone));
        let prev_has_obj = ctx.has_object_target;
        ctx.has_object_target = false;
        let res = lower_effect_body(body, ctx);
        ctx.delayed_tag_key = prev_tag;
        ctx.has_object_target = prev_has_obj;
        let mut inner = res?;
        inner.instructions.push(Instruction::SetObjectTag {
            query: Box::new(ObjectQuery::Tagged {
                key: tag_key.clone(),
                value: Some(TagValue::Unit),
                zone: None,
                filter: None,
            }),
            key: tag_key,
            value: None,
        });
        inner
    } else {
        lower_effect_body(body, ctx)?
    };
    if let Some(ok_binding) = ctx.last_succeeded_binding {
        let after_emit = acc.instructions.len() + 2;
        acc.push(Instruction::BranchCondition {
            condition: Box::new(EngineConditionExpr::BoundBool(ok_binding)),
            destination: after_emit,
        });
    }
    acc.push(Instruction::EmitReflexiveTrigger {
        body: Box::new(sub_body),
    });
    Ok(())
}

fn lower_unless(
    body: &[v2::Effect],
    payer: Option<v2::PlayerRef>,
    cost: Option<&v2::Cost>,
    cond: Option<&v2::ConditionExpr>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if body.is_empty() {
        return Err(LoweringError::Unsupported("v2:unless-empty-body"));
    }
    match (cost, cond) {
        (None, Some(cond_expr)) => {
            if let Some((pay_player, pay_cost)) = extract_player_pays_cost_condition(cond_expr) {
                return lower_unless(body, Some(pay_player), Some(&pay_cost), None, acc, ctx);
            }
            let lowered = condition::lower_condition_expr(cond_expr, ctx)?;
            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::Not(Box::new(lowered))),
                destination: 0,
            });
            lower_effects_into(body, acc, ctx)?;
            let after_body = acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                acc.instructions.get_mut(branch_idx)
            {
                *destination = after_body;
            }
            Ok(())
        }
        (Some(cost_ir), None) => {
            if !ctx.in_loop_player
                && let Some(group) = extract_body_multi_player_group(body)
                && matches!(payer, Some(p) if p == v2::PlayerRef::ThatPlayer || p == group)
            {
                let mut rewritten_body = body.to_vec();
                for sub in &mut rewritten_body {
                    rewrite_loop_effect(sub, group);
                }
                let selector = atoms::lower_player_ref(group, acc, ctx)?;
                let prev_loop = ctx.in_loop_player;
                ctx.in_loop_player = true;
                let loop_res = (|| {
                    let mut sub_acc = BodyAcc::new();
                    lower_unless(
                        &rewritten_body,
                        Some(v2::PlayerRef::ThatPlayer),
                        Some(cost_ir),
                        None,
                        &mut sub_acc,
                        ctx,
                    )?;
                    sub_acc.into_body()
                })();
                ctx.in_loop_player = prev_loop;
                let sub_body = loop_res?;
                acc.push(Instruction::ForEachPlayerQuery {
                    selector: Box::new(selector),
                    bind_player: BindingId::LOOP_PLAYER,
                    body: Box::new(sub_body),
                });
                return Ok(());
            }

            // Pre-register an explicit target player/opponent payer before lowering `body`
            // so `body` can reference `ThatPlayer` (e.g. Rhystic Syphon).
            if let Some(p @ (v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent)) = payer {
                let bt = if p == v2::PlayerRef::TargetOpponent {
                    BodyTarget::SINGLE_OPPONENT
                } else {
                    BodyTarget::SINGLE_PLAYER
                };
                acc.register_target(bt, v2::TargetCount::Exact(1))?;
                ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            }

            // Lower `body` directly into `acc` (then drain the newly appended instructions)
            // so both single-target registration and Single->MultiTarget upgrades (e.g. Withdraw)
            // rewrite any earlier `Targets` references in `acc` before resolving `payer`.
            let pre_len = acc.instructions.len();
            lower_effects_into(body, acc, ctx)?;
            let mut body_ins: Vec<Instruction> = acc.instructions.drain(pre_len..).collect();
            if pre_len > 0 {
                let shift = -(isize::try_from(pre_len).unwrap_or(0));
                for ins in &mut body_ins {
                    ins.shift_jumps(shift, pre_len);
                }
            }
            let mut body_acc = BodyAcc::new();
            body_acc.instructions = body_ins;

            if let Some(offer_actor @ (v2::PlayerRef::AnyPlayer | v2::PlayerRef::AnyOpponent)) =
                payer
            {
                let players = if offer_actor == v2::PlayerRef::AnyPlayer {
                    AffectedPlayers::EachPlayer
                } else {
                    AffectedPlayers::EachOpponent
                };
                let declined_body = ExecutableBody::new(BodyTarget::None, body_acc.instructions);
                if matches!(cost_ir, v2::Cost::Mana(_) | v2::Cost::ScaledMana { .. })
                    && !is_energy_only_mana_cost(cost_ir)
                {
                    let (fixed, extra_generic) = zone_op::lower_unless_mana_cost(cost_ir, ctx)?;
                    let mut cost_ins = Vec::with_capacity(1 + declined_body.instructions.len());
                    let after_declined = 1 + declined_body.instructions.len();
                    cost_ins.push(Instruction::PromptChoice(Box::new(
                        PromptChoiceSpec::offer_dynamic_mana_payment(
                            ResolvingPlayer::LoopPlayer,
                            fixed,
                            extra_generic,
                            after_declined,
                            1,
                        ),
                    )));
                    for mut ins in declined_body.instructions.clone() {
                        ins.shift_jumps(1, 0);
                        cost_ins.push(ins);
                    }
                    acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                        PlayerSelector::Group(players),
                        EnginePlayerMutation::OfferAnyPlayer {
                            cost_body: Box::new(ExecutableBody::new(BodyTarget::None, cost_ins)),
                            paid_body: Box::new(ExecutableBody::new(BodyTarget::None, Vec::new())),
                            declined_body: Some(Box::new(declined_body)),
                        },
                    ))));
                    return Ok(());
                }
                let cost_effs = [v2::Effect::MutatePlayer {
                    player: v2::PlayerRef::ThatPlayer,
                    mutation: v2::PlayerMutation::PayCost(cost_ir.clone()),
                    duration: v2::Duration::Instant,
                }];
                let cost_body = lower_offer_sub_body(&cost_effs, true, acc, ctx)?;
                if cost_body.instructions.is_empty() {
                    return Err(LoweringError::Unsupported("v2:unless-pay-non-mana-cost"));
                }
                acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    PlayerSelector::Group(players),
                    EnginePlayerMutation::OfferAnyPlayer {
                        cost_body: Box::new(cost_body),
                        paid_body: Box::new(ExecutableBody::new(BodyTarget::None, Vec::new())),
                        declined_body: Some(Box::new(declined_body)),
                    },
                ))));
                return Ok(());
            }

            if matches!(cost_ir, v2::Cost::Mana(_) | v2::Cost::ScaledMana { .. })
                && !is_energy_only_mana_cost(cost_ir)
            {
                let (options, extra_generic) =
                    zone_op::lower_unless_mana_cost_options(cost_ir, ctx)?;
                let bound_ctrl_selector = if matches!(acc.target, BodyTarget::MultiTarget(_))
                    && matches!(payer, Some(v2::PlayerRef::ItsController) | None)
                    && let Some(slot) = ctx.last_moved_binding
                {
                    Some(PlayerSelector::ControllersOf(Box::new(ObjectQuery::Bound(
                        slot,
                    ))))
                } else {
                    None
                };
                let payer_rp = if bound_ctrl_selector.is_some() {
                    ResolvingPlayer::Controller
                } else {
                    match payer {
                        Some(p) => atoms::lower_resolving_player(p, acc, ctx)?,
                        None => ResolvingPlayer::TargetController,
                    }
                };
                let paid_slot = ctx.alloc_binding()?;
                if options.len() == 1 {
                    let fixed = options.into_iter().next().unwrap_or_else(ManaCost::free);
                    acc.push(Instruction::BindEnv {
                        binding: paid_slot,
                        value: Box::new(ExecValue::Bool(false)),
                    });
                    let prompt_idx = acc.instructions.len();
                    let paid_start = prompt_idx + 1;
                    let body_start = prompt_idx + 3;
                    let mut prompt = PromptChoiceSpec::offer_dynamic_mana_payment(
                        payer_rp,
                        fixed,
                        extra_generic,
                        paid_start,
                        body_start,
                    );
                    if let Some(sel) = bound_ctrl_selector {
                        prompt.chooser = sel;
                    }
                    acc.push(Instruction::PromptChoice(Box::new(prompt)));
                    acc.push(Instruction::BindEnv {
                        binding: paid_slot,
                        value: Box::new(ExecValue::Bool(true)),
                    });
                    let jump_idx = acc.instructions.len();
                    acc.push(Instruction::Jump { destination: 0 });
                    splice_untargeted_instructions(acc, body_acc.instructions);
                    let after_body = acc.instructions.len();
                    if let Some(Instruction::Jump { destination }) =
                        acc.instructions.get_mut(jump_idx)
                    {
                        *destination = after_body;
                    }
                } else {
                    emit_hybrid_mana_payment_choice(
                        payer_rp,
                        options,
                        extra_generic,
                        paid_slot,
                        acc,
                        ctx,
                    )?;
                    let branch_idx = acc.instructions.len();
                    acc.push(Instruction::BranchCondition {
                        condition: Box::new(EngineConditionExpr::Not(Box::new(
                            EngineConditionExpr::BoundBool(paid_slot),
                        ))),
                        destination: 0,
                    });
                    splice_untargeted_instructions(acc, body_acc.instructions);
                    let after_body = acc.instructions.len();
                    if let Some(Instruction::BranchCondition { destination, .. }) =
                        acc.instructions.get_mut(branch_idx)
                    {
                        *destination = after_body;
                    }
                }
                ctx.last_succeeded_binding = Some(paid_slot);
                return Ok(());
            }

            if matches!(cost_ir, v2::Cost::Or(_, _)) {
                let mut alts = Vec::new();
                flatten_cost_or(cost_ir, &mut alts);
                let payer_v2 = payer.unwrap_or(if acc.target_set {
                    v2::PlayerRef::ItsController
                } else {
                    v2::PlayerRef::You
                });
                let payer_rp = atoms::lower_resolving_player(payer_v2, acc, ctx)?;
                let paid_slot = ctx.alloc_binding()?;
                let mut labels = Vec::with_capacity(alts.len() + 1);
                let mut option_branches = Vec::with_capacity(alts.len() + 1);
                for alt_cost in &alts {
                    if matches!(alt_cost, v2::Cost::Mana(_) | v2::Cost::ScaledMana { .. })
                        && !is_energy_only_mana_cost(alt_cost)
                    {
                        let (options, extra_generic) =
                            zone_op::lower_unless_mana_cost_options(alt_cost, ctx)?;
                        for opt_cost in options {
                            labels.push(format!("Pay option {}", labels.len() + 1));
                            option_branches.push(ExecutableBody::new(
                                BodyTarget::None,
                                vec![
                                    Instruction::PromptChoice(Box::new(
                                        PromptChoiceSpec::offer_dynamic_mana_payment(
                                            payer_rp,
                                            opt_cost,
                                            extra_generic.clone(),
                                            1,
                                            2,
                                        ),
                                    )),
                                    Instruction::BindEnv {
                                        binding: paid_slot,
                                        value: Box::new(ExecValue::Bool(true)),
                                    },
                                ],
                            ));
                        }
                    } else {
                        labels.push(format!("Pay option {}", labels.len() + 1));
                        let branch_body = lower_unless_or_option_branch(
                            payer_v2, payer_rp, alt_cost, paid_slot, acc, ctx,
                        )?;
                        option_branches.push(branch_body);
                    }
                }
                labels.push("Decline".to_string());
                option_branches.push(ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::BindEnv {
                        binding: paid_slot,
                        value: Box::new(ExecValue::Bool(false)),
                    }],
                ));
                let bind_to = ctx.alloc_binding()?;
                acc.push(Instruction::BindEnv {
                    binding: paid_slot,
                    value: Box::new(ExecValue::Bool(false)),
                });
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: PlayerSelector::Resolving(payer_rp),
                    domain: PromptDomain::Options {
                        labels,
                        min: 1,
                        max: 1,
                        allow_repeat: false,
                        secret: false,
                        exclude_used_on_source: false,
                        dynamic_count: None,
                    },
                    category: ChoiceCategory::Generic,
                    bind_to,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches,
                })));
                let branch_idx = acc.instructions.len();
                acc.push(Instruction::BranchCondition {
                    condition: Box::new(EngineConditionExpr::Not(Box::new(
                        EngineConditionExpr::BoundBool(paid_slot),
                    ))),
                    destination: 0,
                });
                splice_untargeted_instructions(acc, body_acc.instructions);
                let after_body = acc.instructions.len();
                if let Some(Instruction::BranchCondition { destination, .. }) =
                    acc.instructions.get_mut(branch_idx)
                {
                    *destination = after_body;
                }
                ctx.last_succeeded_binding = Some(paid_slot);
                return Ok(());
            }

            // Non-mana unless cost (`Sacrifice`, `Discard`, `PayLife`, `RemoveCounters`, etc.).
            let payer_v2 = payer.unwrap_or(if acc.target_set {
                v2::PlayerRef::ItsController
            } else {
                v2::PlayerRef::You
            });
            let payer_rp = atoms::lower_resolving_player(payer_v2, acc, ctx)?;
            let prev_succeeded = ctx.last_succeeded_binding;
            let mut cost_acc = acc.clone();
            cost_acc.instructions.clear();
            mutation::lower_player_mutation(
                payer_v2,
                &v2::PlayerMutation::PayCost(cost_ir.clone()),
                &v2::Duration::Instant,
                &mut cost_acc,
                ctx,
            )?;
            if cost_acc.instructions.is_empty() {
                return Err(LoweringError::Unsupported("v2:unless-pay-non-mana-cost"));
            }
            validate_optional_slice(&cost_acc.instructions)?;
            if !acc.target_set && cost_acc.target_set {
                acc.target = cost_acc.target;
                acc.target_set = true;
                acc.target_bounds = cost_acc.target_bounds;
                acc.up_to_one = cost_acc.up_to_one;
                acc.x_target_count = cost_acc.x_target_count;
                acc.up_to_x_target_count = cost_acc.up_to_x_target_count;
            }

            let cost_len = cost_acc.instructions.len();
            let (paid_slot, append_true_bind) = if ctx.last_succeeded_binding != prev_succeeded
                && let Some(ok_slot) = ctx.last_succeeded_binding
            {
                (ok_slot, false)
            } else {
                (ctx.alloc_binding()?, true)
            };

            acc.push(Instruction::BindEnv {
                binding: paid_slot,
                value: Box::new(ExecValue::Bool(false)),
            });
            acc.push(Instruction::OptionalSequence {
                chooser: payer_rp,
                instructions: if append_true_bind {
                    cost_len + 1
                } else {
                    cost_len
                },
            });
            splice_untargeted_instructions(acc, cost_acc.instructions);
            if append_true_bind {
                acc.push(Instruction::BindEnv {
                    binding: paid_slot,
                    value: Box::new(ExecValue::Bool(true)),
                });
            }

            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::Not(Box::new(
                    EngineConditionExpr::BoundBool(paid_slot),
                ))),
                destination: 0,
            });
            splice_untargeted_instructions(acc, body_acc.instructions);
            let after_body = acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                acc.instructions.get_mut(branch_idx)
            {
                *destination = after_body;
            }
            ctx.last_succeeded_binding = Some(paid_slot);
            Ok(())
        }
        _ => Err(LoweringError::Unsupported("v2:unless-ambiguous-clause")),
    }
}

fn flatten_cost_or<'a>(cost: &'a v2::Cost, out: &mut Vec<&'a v2::Cost>) {
    if let v2::Cost::Or(a, b) = cost {
        flatten_cost_or(a, out);
        flatten_cost_or(b, out);
    } else {
        out.push(cost);
    }
}

fn lower_unless_or_option_branch(
    payer_v2: v2::PlayerRef,
    payer_rp: ResolvingPlayer,
    alt_cost: &v2::Cost,
    paid_slot: BindingId,
    outer_acc: &BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ExecutableBody> {
    if matches!(alt_cost, v2::Cost::Mana(_) | v2::Cost::ScaledMana { .. })
        && !is_energy_only_mana_cost(alt_cost)
    {
        let (fixed, extra_generic) = zone_op::lower_unless_mana_cost(alt_cost, ctx)?;
        return Ok(ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::PromptChoice(Box::new(PromptChoiceSpec::offer_dynamic_mana_payment(
                    payer_rp,
                    fixed,
                    extra_generic,
                    1,
                    2,
                ))),
                Instruction::BindEnv {
                    binding: paid_slot,
                    value: Box::new(ExecValue::Bool(true)),
                },
            ],
        ));
    }
    if let v2::Cost::PayLife(life_expr) = alt_cost {
        let mut temp_acc = outer_acc.clone();
        temp_acc.instructions.clear();
        register_value_expr_player_targets(life_expr, &mut temp_acc, ctx)?;
        if temp_acc.target != outer_acc.target {
            return Err(LoweringError::Unsupported("v2:unless-pay-non-mana-cost"));
        }
        let life_amt = value::lower_value_expr(life_expr, ctx)?;
        return Ok(ExecutableBody::new(
            BodyTarget::None,
            vec![
                Instruction::BranchCondition {
                    condition: Box::new(EngineConditionExpr::Compare {
                        left: Box::new(EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerLife(
                            payer_rp,
                        ))),
                        op: Comparison::GreaterOrEqual,
                        right: Box::new(life_amt.clone()),
                    }),
                    destination: 3,
                },
                Instruction::AdjustLife(Box::new(AdjustLifeSpec::pay(
                    PlayerSelector::Resolving(payer_rp),
                    life_amt,
                ))),
                Instruction::BindEnv {
                    binding: paid_slot,
                    value: Box::new(ExecValue::Bool(true)),
                },
            ],
        ));
    }

    let prev_succeeded = ctx.last_succeeded_binding;
    let mut b_acc = outer_acc.clone();
    b_acc.instructions.clear();
    mutation::lower_player_mutation(
        payer_v2,
        &v2::PlayerMutation::PayCost(alt_cost.clone()),
        &v2::Duration::Instant,
        &mut b_acc,
        ctx,
    )?;
    if b_acc.instructions.is_empty() || b_acc.target != outer_acc.target {
        return Err(LoweringError::Unsupported("v2:unless-pay-non-mana-cost"));
    }
    if ctx.last_succeeded_binding != prev_succeeded
        && let Some(ok_id) = ctx.last_succeeded_binding
    {
        let skip = b_acc.instructions.len() + 2;
        b_acc.push(Instruction::BranchCondition {
            condition: Box::new(EngineConditionExpr::BoundBool(ok_id)),
            destination: skip,
        });
        b_acc.push(Instruction::BindEnv {
            binding: paid_slot,
            value: Box::new(ExecValue::Bool(true)),
        });
    } else {
        b_acc.push(Instruction::BindEnv {
            binding: paid_slot,
            value: Box::new(ExecValue::Bool(true)),
        });
    }
    ctx.last_succeeded_binding = prev_succeeded;
    Ok(ExecutableBody::new(BodyTarget::None, b_acc.instructions))
}

fn extract_mana_and_life_unless_pair<'a>(
    unless: &'a [v2::Effect],
    payer_v2: v2::PlayerRef,
) -> Option<(&'a v2::Cost, &'a v2::ValueExpr)> {
    let [e1, e2] = unless else {
        return None;
    };
    let as_mana = |e: &'a v2::Effect| match e {
        v2::Effect::MutatePlayer {
            player,
            mutation:
                v2::PlayerMutation::PayCost(cost @ (v2::Cost::Mana(_) | v2::Cost::ScaledMana { .. })),
            duration,
        } if (*player == payer_v2 || *player == v2::PlayerRef::ThatPlayer)
            && matches!(duration, v2::Duration::Instant | v2::Duration::Permanent)
            && !is_energy_only_mana_cost(cost) =>
        {
            Some(cost)
        }
        _ => None,
    };
    let as_life = |e: &'a v2::Effect| match e {
        v2::Effect::MutatePlayer {
            player,
            mutation: v2::PlayerMutation::PayCost(v2::Cost::PayLife(amt)),
            duration,
        } if (*player == payer_v2 || *player == v2::PlayerRef::ThatPlayer)
            && matches!(duration, v2::Duration::Instant | v2::Duration::Permanent) =>
        {
            Some(amt)
        }
        v2::Effect::AdjustLife {
            player,
            amount,
            op: v2::LifeOp::Lose,
        } if *player == payer_v2 || *player == v2::PlayerRef::ThatPlayer => Some(amount),
        _ => None,
    };
    if let (Some(mc), Some(la)) = (as_mana(e1), as_life(e2)) {
        Some((mc, la))
    } else if let (Some(la), Some(mc)) = (as_life(e1), as_mana(e2)) {
        Some((mc, la))
    } else {
        None
    }
}

fn infer_unless_effect_actor(
    unless: &[v2::Effect],
    has_prior_object_antecedent: bool,
) -> Option<v2::PlayerRef> {
    for eff in unless {
        match eff {
            v2::Effect::ZoneOp { actor, .. }
            | v2::Effect::CopyObject { actor, .. }
            | v2::Effect::Optional { actor, .. } => return Some(*actor),
            v2::Effect::MutatePlayer { player, .. } | v2::Effect::AdjustLife { player, .. } => {
                return Some(*player);
            }
            v2::Effect::PromptChoice { chooser, .. } => return Some(*chooser),
            v2::Effect::DealDamage { source, target, .. } => match target {
                v2::SubjectRef::Player(p) => return Some(*p),
                v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them)
                    if !has_prior_object_antecedent
                        && matches!(
                            source,
                            v2::SubjectRef::SelfObject
                                | v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)
                        ) =>
                {
                    return Some(v2::PlayerRef::AnyPlayer);
                }
                _ => {}
            },
            _ => {}
        }
    }
    None
}

fn lower_unless_effect(
    body: &[v2::Effect],
    unless: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if body.is_empty() || unless.is_empty() {
        return Err(LoweringError::Unsupported("v2:unless-empty-body"));
    }
    // Per-player unless over a multi-player group (e.g. Nicol Bolas, the Deceiver; Polygraph Orb:
    // "Each opponent loses 3 life unless they sacrifice a nonland permanent or discard a card.").
    if !ctx.in_loop_player
        && let Some(group) = extract_body_multi_player_group(body)
        && effects_reference_that_player(unless)
    {
        let mut rewritten_body = body.to_vec();
        for sub in &mut rewritten_body {
            rewrite_loop_effect(sub, group);
        }
        let mut rewritten_unless = unless.to_vec();
        rewrite_unless_branch_chooser_to_that_player(&mut rewritten_unless);
        let selector = atoms::lower_player_ref(group, acc, ctx)?;
        let prev_loop = ctx.in_loop_player;
        ctx.in_loop_player = true;
        let loop_res = (|| {
            let mut sub_acc = BodyAcc::new();
            lower_unless_effect(&rewritten_body, &rewritten_unless, &mut sub_acc, ctx)?;
            sub_acc.into_body()
        })();
        ctx.in_loop_player = prev_loop;
        let sub_body = loop_res?;
        acc.push(Instruction::ForEachPlayerQuery {
            selector: Box::new(selector),
            bind_player: BindingId::LOOP_PLAYER,
            body: Box::new(sub_body),
        });
        return Ok(());
    }
    // Lower `body` into a staging accumulator first so any target on `body` (e.g.
    // "Counter target spell unless its controller exiles all cards from their graveyard")
    // is registered before resolving the payer in `unless`.
    let mut body_acc = acc.clone();
    body_acc.instructions.clear();
    lower_effects_into(body, &mut body_acc, ctx)?;
    if !acc.target_set && body_acc.target_set {
        acc.target = body_acc.target;
        acc.target_set = true;
        acc.target_bounds = body_acc.target_bounds;
        acc.up_to_one = body_acc.up_to_one;
        acc.x_target_count = body_acc.x_target_count;
        acc.up_to_x_target_count = body_acc.up_to_x_target_count;
        sync_ctx_target_flags(acc, ctx);
        if matches!(acc.target, BodyTarget::Player { .. }) {
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
        }
    }

    let has_prior_obj = (acc.target_set && atoms::target_is_object_like(&acc.target))
        || ctx.last_moved_binding.is_some();
    let is_player_target = acc.target_set && matches!(acc.target, BodyTarget::Player { .. });
    let payer_v2 =
        infer_unless_effect_actor(unless, has_prior_obj).unwrap_or(if is_player_target {
            v2::PlayerRef::ThatPlayer
        } else if acc.target_set {
            v2::PlayerRef::ItsController
        } else {
            v2::PlayerRef::You
        });
    let rewritten_unless_owned: Vec<v2::Effect>;
    let unless: &[v2::Effect] = if is_player_target {
        rewritten_unless_owned = unless
            .iter()
            .map(|e| match e {
                v2::Effect::DealDamage {
                    source,
                    target: v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them | v2::AnaphoraRef::It),
                    amount,
                    divided_by,
                } => v2::Effect::DealDamage {
                    source: source.clone(),
                    target: v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer),
                    amount: amount.clone(),
                    divided_by: *divided_by,
                },
                other => other.clone(),
            })
            .collect();
        &rewritten_unless_owned
    } else {
        unless
    };
    if matches!(
        payer_v2,
        v2::PlayerRef::AnyPlayer | v2::PlayerRef::AnyOpponent
    ) {
        return lower_offer_any_player(payer_v2, unless, None, Some(body), acc, ctx);
    }
    let payer_rp = atoms::lower_resolving_player(payer_v2, acc, ctx)?;

    // Atomic compound "unless <player> pays <mana> and <N> life" (e.g. Mundungu):
    // check CR 119.4 life availability before offering mana payment so partial payment cannot occur.
    if let Some((mana_cost, life_expr)) = extract_mana_and_life_unless_pair(unless, payer_v2) {
        let (options, extra_generic) = zone_op::lower_unless_mana_cost_options(mana_cost, ctx)?;
        register_value_expr_player_targets(life_expr, acc, ctx)?;
        let life_amt = value::lower_value_expr(life_expr, ctx)?;
        let paid_slot = ctx.alloc_binding()?;
        acc.push(Instruction::BindEnv {
            binding: paid_slot,
            value: Box::new(ExecValue::Bool(false)),
        });
        let life_check_idx = acc.instructions.len();
        acc.push(Instruction::BranchCondition {
            condition: Box::new(EngineConditionExpr::Compare {
                left: Box::new(EngineValueExpr::PlayerStat(PlayerStatExpr::PlayerLife(
                    payer_rp,
                ))),
                op: Comparison::GreaterOrEqual,
                right: Box::new(life_amt.clone()),
            }),
            destination: 0,
        });
        if options.len() == 1 {
            let fixed = options.into_iter().next().unwrap_or_else(ManaCost::free);
            let mana_idx = acc.instructions.len();
            acc.push(Instruction::PromptChoice(Box::new(
                PromptChoiceSpec::offer_dynamic_mana_payment(
                    payer_rp,
                    fixed,
                    extra_generic,
                    mana_idx + 1,
                    0,
                ),
            )));
            acc.push(Instruction::AdjustLife(Box::new(AdjustLifeSpec::pay(
                PlayerSelector::Resolving(payer_rp),
                life_amt,
            ))));
            acc.push(Instruction::BindEnv {
                binding: paid_slot,
                value: Box::new(ExecValue::Bool(true)),
            });
            let jump_idx = acc.instructions.len();
            acc.push(Instruction::Jump { destination: 0 });
            let body_start = acc.instructions.len();
            splice_untargeted_instructions(acc, body_acc.instructions);
            let after_body = acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                acc.instructions.get_mut(life_check_idx)
            {
                *destination = body_start;
            }
            if let Some(Instruction::PromptChoice(spec)) = acc.instructions.get_mut(mana_idx)
                && let Some((_, _, declined_dest)) = spec.as_mana_payment_mut()
            {
                *declined_dest = body_start;
            }
            if let Some(Instruction::Jump { destination }) = acc.instructions.get_mut(jump_idx) {
                *destination = after_body;
            }
        } else {
            let mana_paid_slot = ctx.alloc_binding()?;
            emit_hybrid_mana_payment_choice(
                payer_rp,
                options,
                extra_generic,
                mana_paid_slot,
                acc,
                ctx,
            )?;
            let pay_life_branch = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::BoundBool(mana_paid_slot)),
                destination: pay_life_branch + 3,
            });
            acc.push(Instruction::AdjustLife(Box::new(AdjustLifeSpec::pay(
                PlayerSelector::Resolving(payer_rp),
                life_amt,
            ))));
            acc.push(Instruction::BindEnv {
                binding: paid_slot,
                value: Box::new(ExecValue::Bool(true)),
            });
            let after_cost = acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                acc.instructions.get_mut(life_check_idx)
            {
                *destination = after_cost;
            }
            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::Not(Box::new(
                    EngineConditionExpr::BoundBool(paid_slot),
                ))),
                destination: 0,
            });
            splice_untargeted_instructions(acc, body_acc.instructions);
            let after_body = acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                acc.instructions.get_mut(branch_idx)
            {
                *destination = after_body;
            }
        }
        ctx.last_succeeded_binding = Some(paid_slot);
        return Ok(());
    }

    let prev_succeeded = ctx.last_succeeded_binding;
    let mut unless_acc = acc.clone();
    unless_acc.instructions.clear();
    lower_effects_into(unless, &mut unless_acc, ctx)?;
    if unless_acc.instructions.is_empty() {
        return Err(LoweringError::Unsupported("v2:effect-unless-effect"));
    }
    validate_optional_slice(&unless_acc.instructions)?;
    if !acc.target_set && unless_acc.target_set {
        acc.target = unless_acc.target;
        acc.target_set = true;
        acc.target_bounds = unless_acc.target_bounds;
        acc.up_to_one = unless_acc.up_to_one;
        acc.x_target_count = unless_acc.x_target_count;
        acc.up_to_x_target_count = unless_acc.up_to_x_target_count;
    }

    let cost_len = unless_acc.instructions.len();
    let (paid_slot, append_true_bind) = if ctx.last_succeeded_binding != prev_succeeded
        && let Some(ok_slot) = ctx.last_succeeded_binding
    {
        (ok_slot, false)
    } else {
        (ctx.alloc_binding()?, true)
    };

    acc.push(Instruction::BindEnv {
        binding: paid_slot,
        value: Box::new(ExecValue::Bool(false)),
    });
    acc.push(Instruction::OptionalSequence {
        chooser: payer_rp,
        instructions: if append_true_bind {
            cost_len + 1
        } else {
            cost_len
        },
    });
    splice_untargeted_instructions(acc, unless_acc.instructions);
    if append_true_bind {
        acc.push(Instruction::BindEnv {
            binding: paid_slot,
            value: Box::new(ExecValue::Bool(true)),
        });
    }

    let branch_idx = acc.instructions.len();
    acc.push(Instruction::BranchCondition {
        condition: Box::new(EngineConditionExpr::Not(Box::new(
            EngineConditionExpr::BoundBool(paid_slot),
        ))),
        destination: 0,
    });
    splice_untargeted_instructions(acc, body_acc.instructions);
    let after_body = acc.instructions.len();
    if let Some(Instruction::BranchCondition { destination, .. }) =
        acc.instructions.get_mut(branch_idx)
    {
        *destination = after_body;
    }
    ctx.last_succeeded_binding = Some(paid_slot);
    Ok(())
}

fn resolving_player_for_body_target(target: &BodyTarget) -> Option<ResolvingPlayer> {
    match target {
        BodyTarget::Player { .. } => Some(ResolvingPlayer::TargetPlayer),
        BodyTarget::Spell { .. } => Some(ResolvingPlayer::TargetSpellController),
        BodyTarget::Object {
            zone:
                TargetZone::OwnGraveyard | TargetZone::AnyGraveyard { .. } | TargetZone::Exile { .. },
            ..
        } => Some(ResolvingPlayer::TargetOwner),
        BodyTarget::Object { .. }
        | BodyTarget::SpellOrPermanent { .. }
        | BodyTarget::AnyTarget(_) => Some(ResolvingPlayer::TargetController),
        _ => None,
    }
}

fn lower_for_each_over_query(
    query: ObjectQuery,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let bind_item = if ctx.in_loop_object.is_none() {
        BindingId::LOOP_OBJECT
    } else {
        ctx.alloc_binding()?
    };
    let prev_obj = ctx.in_loop_object;
    let prev_player_target = ctx.last_player_target;
    let has_owner = effects_mention_its_owner(body);
    let has_ctrl = effects_mention_its_controller(body);
    if has_owner || has_ctrl {
        if has_owner && has_ctrl {
            return Err(LoweringError::Unsupported(
                "v2:player:unbound-object-controller",
            ));
        }
        if ctx.in_loop_player {
            return Err(LoweringError::Unsupported(if has_owner {
                "v2:player:unbound-object-owner"
            } else {
                "v2:player:unbound-object-controller"
            }));
        }
        let loop_player_sel = if has_owner {
            PlayerSelector::OwnersOf(Box::new(ObjectQuery::Bound(bind_item)))
        } else {
            PlayerSelector::ControllersOf(Box::new(ObjectQuery::Bound(bind_item)))
        };
        let from_ref = if has_owner {
            v2::PlayerRef::ItsOwner
        } else {
            v2::PlayerRef::ItsController
        };
        let mut rewritten_body = body.to_vec();
        for eff in &mut rewritten_body {
            rewrite_loop_effect(eff, from_ref);
        }
        ctx.in_loop_object = Some(bind_item);
        // Do not leak an outer target into `last_player_target` while lowering a loop body
        // that refers to each looped object's controller or owner.
        ctx.last_player_target = None;
        let prev_loop = ctx.in_loop_player;
        ctx.in_loop_player = true;
        let retry_res = lower_effect_body(&rewritten_body, ctx);
        ctx.in_loop_player = prev_loop;
        ctx.in_loop_object = prev_obj;
        ctx.last_player_target = prev_player_target;
        let inner_body = retry_res?;
        let sub_body = ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::ForEachPlayerQuery {
                selector: Box::new(loop_player_sel),
                bind_player: BindingId::LOOP_PLAYER,
                body: Box::new(inner_body),
            }],
        );
        acc.push(Instruction::ForEach {
            query: Box::new(query),
            bind_item,
            body: Box::new(sub_body),
        });
        return Ok(());
    }
    if acc.target_set
        && ctx.last_player_target.is_none()
        && !ctx.in_loop_player
        && let Some(rp) = resolving_player_for_body_target(&acc.target)
    {
        ctx.last_player_target = Some(rp);
    }
    ctx.in_loop_object = Some(bind_item);
    let prev_loop_diff = ctx.prior_compare_diff.take();
    if let ObjectQuery::ZoneScan { filter: qf, .. }
    | ObjectQuery::Filtered { filter: qf, .. }
    | ObjectQuery::BoundFiltered { filter: qf, .. } = &query
        && qf
            .clauses()
            .0
            .flags
            .contains(spellwake_engine::program::ObjectFilterFlags::POWER_GREATER_THAN_BASE)
    {
        ctx.prior_compare_diff = Some((
            EngineValueExpr::ObjectStat {
                subject: ValueObjectRef::BoundObject(bind_item),
                stat: ObjectStatKind::Power,
            },
            EngineValueExpr::ObjectStat {
                subject: ValueObjectRef::BoundObject(bind_item),
                stat: ObjectStatKind::BasePower,
            },
        ));
    }
    let snap = CtxFlowSnapshot::capture(ctx);
    let sub_body_res = lower_effect_body(body, ctx);
    ctx.prior_compare_diff = prev_loop_diff;
    let sub_body = match sub_body_res {
        Ok(b) => b,
        Err(
            err @ LoweringError::Unsupported(
                "v2:player:unbound-that-player"
                | "v2:player:unbound-object-controller"
                | "v2:player:unbound-object-owner",
            ),
        ) if !ctx.in_loop_player && ctx.last_player_target.is_none() => {
            snap.restore(ctx);
            let use_owner = matches!(
                err,
                LoweringError::Unsupported("v2:player:unbound-object-owner")
            );
            let loop_player_sel = if use_owner {
                PlayerSelector::OwnersOf(Box::new(ObjectQuery::Bound(bind_item)))
            } else {
                PlayerSelector::ControllersOf(Box::new(ObjectQuery::Bound(bind_item)))
            };
            let from_ref = if use_owner {
                v2::PlayerRef::ItsOwner
            } else {
                v2::PlayerRef::ItsController
            };
            let mut rewritten_body = body.to_vec();
            for eff in &mut rewritten_body {
                rewrite_loop_effect(eff, from_ref);
            }
            let prev_loop = ctx.in_loop_player;
            ctx.in_loop_player = true;
            let retry_res = lower_effect_body(&rewritten_body, ctx);
            ctx.in_loop_player = prev_loop;
            let inner_body = match retry_res {
                Ok(b) => b,
                Err(e) => {
                    ctx.in_loop_object = prev_obj;
                    ctx.last_player_target = prev_player_target;
                    return Err(e);
                }
            };
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::ForEachPlayerQuery {
                    selector: Box::new(loop_player_sel),
                    bind_player: BindingId::LOOP_PLAYER,
                    body: Box::new(inner_body),
                }],
            )
        }
        Err(e) => {
            ctx.in_loop_object = prev_obj;
            ctx.last_player_target = prev_player_target;
            return Err(e);
        }
    };
    ctx.in_loop_object = prev_obj;
    ctx.last_player_target = prev_player_target;
    acc.push(Instruction::ForEach {
        query: Box::new(query),
        bind_item,
        body: Box::new(sub_body),
    });
    Ok(())
}

fn lower_for_each(
    over: &v2::ForEachDomain,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match over {
        v2::ForEachDomain::Player(player_ref) => {
            let selector = lower_player_selector(*player_ref, acc, ctx)?;
            let inherit_outer_target = acc.target_set
                && atoms::target_is_object_like(&acc.target)
                && ctx.last_moved_binding.is_none()
                && body_uses_object_anaphora(body);
            let mut sub_acc = BodyAcc::new();
            if inherit_outer_target {
                sub_acc.target = acc.target.clone();
                sub_acc.target_set = true;
            }
            let prev = ctx.in_loop_player;
            ctx.in_loop_player = true;
            let body_res = lower_effects_into(body, &mut sub_acc, ctx);
            ctx.in_loop_player = prev;
            body_res?;
            if inherit_outer_target {
                sub_acc.target = BodyTarget::None;
                sub_acc.target_set = false;
            } else if sub_acc.target_set
                && let Some(affected) = map_group_player_ref_to_affected(*player_ref)
                && try_lift_per_player_target_loop(affected, acc, &mut sub_acc, ctx)?
            {
                return Ok(());
            }
            let mut sub_body = sub_acc.into_body()?;
            if sub_body.instructions.len() == 1
                && let Some(Instruction::PromptChoice(spec)) = sub_body.instructions.first_mut()
                && let PromptDomain::Objects {
                    ref mut append_bindings,
                    ..
                } = spec.domain
            {
                *append_bindings = true;
                acc.push(Instruction::BindEnv {
                    binding: spec.bind_to,
                    value: Box::new(ExecValue::Objects(Vec::new())),
                });
                if let Some(unchosen_slot) = spec.bind_unchosen {
                    acc.push(Instruction::BindEnv {
                        binding: unchosen_slot,
                        value: Box::new(ExecValue::Objects(Vec::new())),
                    });
                }
            }
            acc.push(Instruction::ForEachPlayerQuery {
                selector: Box::new(selector),
                bind_player: BindingId::LOOP_PLAYER,
                body: Box::new(sub_body),
            });
            Ok(())
        }
        v2::ForEachDomain::Object(obj_filter) => {
            if try_lower_for_each_moved_controller_tokens(obj_filter, body, acc, ctx)? {
                return Ok(());
            }
            let has_bindable_prior = ctx.last_moved_binding.is_some()
                && obj_filter.zones.is_empty()
                && obj_filter.predicates.iter().any(|p| {
                    matches!(p, v2::FilterPredicate::AmongPriorCards)
                        || matches!(
                            p,
                            v2::FilterPredicate::AffectedByPriorAction(k)
                                if zone_op::is_bindable_prior_action(*k)
                                    || matches!(*k, v2::PriorActionKind::DestroyedThisWay)
                        )
                });
            let is_prior_card_group = ctx.last_moved_binding.is_some()
                && obj_filter.zones.is_empty()
                && obj_filter.any_card
                && !obj_filter.any_permanent
                && obj_filter.predicates.is_empty();
            let bound_src_slot = if has_bindable_prior || is_prior_card_group {
                ctx.last_moved_binding
            } else {
                None
            };
            let prior_library_owner = bound_src_slot
                .and_then(|slot| find_bound_library_zone_owner(&acc.instructions, slot));
            let query = if let Some(src_slot) = bound_src_slot {
                let mut cleaned = obj_filter.clone();
                cleaned.predicates.retain(|p| {
                    !matches!(p, v2::FilterPredicate::AmongPriorCards)
                        && !matches!(
                            p,
                            v2::FilterPredicate::AffectedByPriorAction(k)
                                if zone_op::is_bindable_prior_action(*k)
                                    || matches!(*k, v2::PriorActionKind::DestroyedThisWay)
                        )
                });
                register_filter_player_targets(&cleaned, acc, ctx)?;
                let ef = filter::lower_object_filter(&cleaned, ctx)?;
                ObjectQuery::BoundFiltered {
                    binding: src_slot,
                    filter: Box::new(ef),
                }
            } else {
                register_filter_player_targets(obj_filter, acc, ctx)?;
                let clear_in_place_moved =
                    ctx.last_moved_binding.is_some_and(|slot| {
                        binding_origin_is_in_place_mutation(&acc.instructions, slot)
                    }) && zone_op::filter_has_attached_to_anaphora(obj_filter, false);
                let prev_moved = ctx.last_moved_binding;
                if clear_in_place_moved {
                    ctx.last_moved_binding = None;
                }
                let ef_res = filter::lower_object_filter(obj_filter, ctx);
                if clear_in_place_moved {
                    ctx.last_moved_binding = prev_moved;
                }
                let ef = ef_res?;
                let zone = if obj_filter.zones.is_empty() {
                    QueryZone::Battlefield
                } else if obj_filter.zones.len() == 1 {
                    atoms::lower_zone_ref(obj_filter.zones[0], acc, ctx)?
                } else {
                    return Err(LoweringError::Unsupported("v2:for-each-multi-zone"));
                };
                ObjectQuery::zone(zone, ef)
            };
            lower_for_each_over_query(query, body, acc, ctx)?;
            if let (Some(src_slot), Some(lib_owner)) = (bound_src_slot, prior_library_owner) {
                let rest_slot = ctx.alloc_binding()?;
                let mut rest_spec = ZoneOpSpec::move_all(
                    ObjectQuery::Intersect(
                        Box::new(ObjectQuery::Bound(src_slot)),
                        Box::new(ObjectQuery::zone(
                            QueryZone::Library(Box::new(lib_owner)),
                            EngineObjectFilter::any(),
                        )),
                    ),
                    EngineZoneDest::None,
                );
                rest_spec.bind_moved = Some(rest_slot);
                acc.push(Instruction::ZoneOp(Box::new(rest_spec)));
                ctx.last_unchosen_binding = Some(rest_slot);
            }
            Ok(())
        }
        v2::ForEachDomain::Count(expr) | v2::ForEachDomain::EachUnitOfValue(expr) => {
            if value_expr_uses_damage_prevented_this_way(expr) {
                return Err(LoweringError::Unsupported(
                    "v2:prevent-damage-followup-loop",
                ));
            }
            register_value_expr_player_targets(expr, acc, ctx)?;
            let count = value::lower_value_expr(expr, ctx)?;
            if let [
                v2::Effect::MutatePlayer {
                    player,
                    mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::FlipCoin),
                    duration: v2::Duration::Instant,
                },
            ] = body
            {
                let rp = atoms::lower_resolving_player(*player, acc, ctx)?;
                ctx.bindings.last_coin_flip_count = Some(count.clone());
                acc.push(Instruction::MutatePlayer(Box::new(
                    MutatePlayerSpec::flip_coins(
                        rp,
                        spellwake_engine::program::CoinFlipMode::Count(count),
                        None,
                        None,
                        None,
                    ),
                )));
                return Ok(());
            }
            let prev_player_target = ctx.last_player_target;
            if acc.target_set
                && ctx.last_player_target.is_none()
                && !ctx.in_loop_player
                && let Some(rp) = resolving_player_for_body_target(&acc.target)
            {
                ctx.last_player_target = Some(rp);
            }
            let inherit_outer_target = acc.target_set
                && atoms::target_is_object_like(&acc.target)
                && ctx.last_moved_binding.is_none()
                && body_uses_object_anaphora(body);
            let mut sub_acc = BodyAcc::new();
            if inherit_outer_target {
                sub_acc.target = acc.target.clone();
                sub_acc.target_set = true;
            }
            let body_res = lower_effects_into(body, &mut sub_acc, ctx);
            ctx.last_player_target = prev_player_target;
            body_res?;
            if inherit_outer_target {
                sub_acc.target = BodyTarget::None;
                sub_acc.target_set = false;
            } else if sub_acc.target_set
                && sub_acc.target_bounds.is_none()
                && !sub_acc.up_to_one
                && !sub_acc.x_target_count
                && !sub_acc.up_to_x_target_count
            {
                acc.register_target(sub_acc.target, v2::TargetCount::Exact(1))?;
                sync_ctx_target_flags(acc, ctx);
                if matches!(acc.target, BodyTarget::Player { .. }) {
                    ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                }
                sub_acc.target = BodyTarget::None;
                sub_acc.target_set = false;
            }
            if !acc.target_set
                && sub_acc.target_set
                && sub_acc.up_to_one
                && sub_acc.target_bounds.is_none()
                && !sub_acc.x_target_count
                && !sub_acc.up_to_x_target_count
                && let BodyTarget::Object { zone, filter } = sub_acc.target.clone()
            {
                let slot_bid = ctx.alloc_binding()?;
                let slot = TargetSlotSpec::new(
                    SingleTargetKind::Object { zone, filter },
                    TargetBound::Fixed(0),
                    TargetBound::Dynamic(Box::new(count)),
                    slot_bid,
                );
                acc.register_target(
                    BodyTarget::MultiTarget(Box::new(MultiTargetSpec::new(vec![slot]))),
                    v2::TargetCount::Exact(1),
                )?;
                sync_ctx_target_flags(acc, ctx);
                sub_acc.target = BodyTarget::None;
                sub_acc.target_set = false;
                sub_acc.up_to_one = false;
                remap_targets_query_in_instructions(&mut sub_acc.instructions, slot_bid);
                acc.instructions.extend(sub_acc.instructions);
                return Ok(());
            }
            let sub_body = sub_acc.into_body()?;
            acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec::counted(
                count, sub_body,
            ))));
            if matches!(
                body,
                [v2::Effect::MutatePlayer {
                    mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::ManifestDread),
                    ..
                }]
            ) {
                let moved_slot = ctx.alloc_binding()?;
                let mut bind_spec =
                    ZoneOpSpec::move_all(ObjectQuery::LastMoved, EngineZoneDest::None);
                bind_spec.bind_moved = Some(moved_slot);
                acc.push(Instruction::ZoneOp(Box::new(bind_spec)));
                ctx.last_moved_binding = Some(moved_slot);
            }
            Ok(())
        }
        v2::ForEachDomain::PlayersMatching(subj) => {
            lower_for_each_players_matching(subj, body, acc, ctx)
        }
        v2::ForEachDomain::EachPlayerWhoCant(_) => {
            Err(LoweringError::Unsupported("v2:for-each-player-who-cant"))
        }
        v2::ForEachDomain::EachPlayerWhoDoes(_) => {
            Err(LoweringError::Unsupported("v2:for-each-player-who-does"))
        }
        v2::ForEachDomain::GraveyardWith(_) => {
            Err(LoweringError::Unsupported("v2:for-each-graveyard-with"))
        }
        v2::ForEachDomain::ColorAmong(f) => lower_for_each_color_among(f, body, acc, ctx),
        v2::ForEachDomain::CardType => lower_for_each_card_type(body, acc, ctx),
        v2::ForEachDomain::EachOpponentWithCondition(cond) => {
            if condition::scan_condition_player_target(cond).is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:for-each-opponent-with-condition",
                ));
            }
            let (group_ref, affected) =
                if condition_references_player(cond, v2::PlayerRef::EachPlayer) {
                    (v2::PlayerRef::EachPlayer, AffectedPlayers::EachPlayer)
                } else {
                    (v2::PlayerRef::EachOpponent, AffectedPlayers::EachOpponent)
                };
            let mut rewritten_cond = cond.clone();
            rewrite_loop_condition(&mut rewritten_cond, group_ref);
            let mut rewritten_body = body.to_vec();
            for eff in &mut rewritten_body {
                rewrite_loop_effect(eff, group_ref);
            }
            let guarded = v2::Effect::BranchCondition {
                condition: rewritten_cond,
                then_body: rewritten_body,
                else_body: Vec::new(),
            };
            let prev_loop = ctx.in_loop_player;
            let prev_moved = ctx.last_moved_binding;
            ctx.in_loop_player = true;
            let sub_res = lower_effect_body(std::slice::from_ref(&guarded), ctx);
            ctx.in_loop_player = prev_loop;
            let mut sub_body = sub_res?;
            if sub_body.target != BodyTarget::None {
                ctx.last_moved_binding = prev_moved;
                return Err(LoweringError::Unsupported(
                    "v2:for-each-opponent-with-condition",
                ));
            }
            if let Some(iter_slot) = ctx.last_moved_binding
                && ctx.last_moved_binding != prev_moved
            {
                let old_len = sub_body.instructions.len();
                let outer_branch_idx = sub_body
                    .instructions
                    .iter()
                    .take_while(|ins| {
                        matches!(
                            ins,
                            Instruction::BindEnv { .. } | Instruction::BranchCondition { .. }
                        )
                    })
                    .position(|ins| {
                        matches!(
                            ins,
                            Instruction::BranchCondition { destination, .. }
                                if *destination == old_len
                        )
                    });
                if let Some(branch_idx) = outer_branch_idx {
                    let accum_slot = ctx.alloc_binding()?;
                    acc.push(Instruction::BindEnv {
                        binding: accum_slot,
                        value: Box::new(ExecValue::Objects(Vec::new())),
                    });
                    for ins in &mut sub_body.instructions {
                        ins.shift_jumps(1, 0);
                    }
                    sub_body.instructions.insert(
                        0,
                        Instruction::BindEnv {
                            binding: iter_slot,
                            value: Box::new(ExecValue::Objects(Vec::new())),
                        },
                    );
                    let mut union_spec = ZoneOpSpec::move_all(
                        ObjectQuery::Union(vec![
                            ObjectQuery::Bound(accum_slot),
                            ObjectQuery::Bound(iter_slot),
                        ]),
                        EngineZoneDest::None,
                    );
                    union_spec.bind_moved = Some(accum_slot);
                    sub_body
                        .instructions
                        .push(Instruction::ZoneOp(Box::new(union_spec)));
                    let new_end = sub_body.instructions.len();
                    if let Some(Instruction::BranchCondition { destination, .. }) =
                        sub_body.instructions.get_mut(branch_idx + 1)
                    {
                        *destination = new_end;
                    }
                    ctx.last_moved_binding = Some(accum_slot);
                }
            }
            acc.push(Instruction::ForEachPlayerQuery {
                selector: Box::new(PlayerSelector::Group(affected)),
                bind_player: BindingId::LOOP_PLAYER,
                body: Box::new(sub_body),
            });
            Ok(())
        }
        v2::ForEachDomain::TargetObjects { count, filter } => {
            let target_subj = v2::SubjectRef::TargetObject {
                filter: filter.clone(),
                count: *count,
                another: false,
            };
            let (bt, tc) = atoms::lower_subject_to_target(&target_subj, ctx)?;
            acc.register_target(bt, tc)?;
            sync_ctx_target_flags(acc, ctx);
            lower_for_each_over_query(ObjectQuery::Targets, body, acc, ctx)
        }
        v2::ForEachDomain::VoteFor(label) => {
            let idx = ctx
                .lookup_vote_option_label(label)
                .ok_or(LoweringError::Unsupported("v2:for-each-vote-for"))?;
            let inherit_outer_target = acc.target_set
                && atoms::target_is_object_like(&acc.target)
                && ctx.last_moved_binding.is_none()
                && body_uses_object_anaphora(body);
            let mut sub_acc = BodyAcc::new();
            if inherit_outer_target {
                sub_acc.target = acc.target.clone();
                sub_acc.target_set = true;
            }
            lower_effects_into(body, &mut sub_acc, ctx)?;
            if inherit_outer_target {
                sub_acc.target = BodyTarget::None;
                sub_acc.target_set = false;
            }
            let sub_body = sub_acc.into_body()?;
            acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec::counted(
                EngineValueExpr::EventValue(EventValueKind::VoteCount(idx)),
                sub_body,
            ))));
            Ok(())
        }
        v2::ForEachDomain::VoteReceived(_) => {
            Err(LoweringError::Unsupported("v2:for-each-vote-received"))
        }
        v2::ForEachDomain::DieResultValue(_) => {
            Err(LoweringError::Unsupported("v2:for-each-die-result-value"))
        }
        v2::ForEachDomain::DieResultParity { .. } => {
            Err(LoweringError::Unsupported("v2:for-each-die-result-parity"))
        }
        v2::ForEachDomain::DistinctDieResult => Err(LoweringError::Unsupported(
            "v2:for-each-distinct-die-result",
        )),
        v2::ForEachDomain::ColorPair => Err(LoweringError::Unsupported("v2:for-each-color-pair")),
        v2::ForEachDomain::ColoredManaSymbolIn(_) => Err(LoweringError::Unsupported(
            "v2:for-each-colored-mana-symbol",
        )),
        v2::ForEachDomain::CoinFlipOutcome { won } => {
            let count_expr = if *won {
                EngineValueExpr::EventValue(EventValueKind::CoinFlipsWon)
            } else if let Some(total) = ctx.bindings.last_coin_flip_count.clone() {
                EngineValueExpr::Sub(
                    Box::new(total),
                    Box::new(EngineValueExpr::EventValue(EventValueKind::CoinFlipsWon)),
                )
            } else {
                return Err(LoweringError::Unsupported("v2:for-each-coin-flip-outcome"));
            };
            let inherit_outer_target = acc.target_set
                && atoms::target_is_object_like(&acc.target)
                && ctx.last_moved_binding.is_none()
                && body_uses_object_anaphora(body);
            let mut sub_acc = BodyAcc::new();
            if inherit_outer_target {
                sub_acc.target = acc.target.clone();
                sub_acc.target_set = true;
            }
            lower_effects_into(body, &mut sub_acc, ctx)?;
            if inherit_outer_target {
                sub_acc.target = BodyTarget::None;
                sub_acc.target_set = false;
            }
            let sub_body = sub_acc.into_body()?;
            acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec::counted(
                count_expr, sub_body,
            ))));
            Ok(())
        }
        v2::ForEachDomain::CardMovedToZoneThisWay { .. } => Err(LoweringError::Unsupported(
            "v2:for-each-card-moved-to-zone-this-way",
        )),
        v2::ForEachDomain::PlayerBeingAttacked { .. } => Err(LoweringError::Unsupported(
            "v2:for-each-player-being-attacked",
        )),
        v2::ForEachDomain::CounterPutThisTurn { .. } => Err(LoweringError::Unsupported(
            "v2:for-each-counter-put-this-turn",
        )),
        v2::ForEachDomain::NonlandCardType => {
            Err(LoweringError::Unsupported("v2:for-each-nonland-card-type"))
        }
        v2::ForEachDomain::CardTypeAmong(_) => {
            Err(LoweringError::Unsupported("v2:for-each-card-type-among"))
        }
        v2::ForEachDomain::AdditionalManaPaid(_) => Err(LoweringError::Unsupported(
            "v2:for-each-additional-mana-paid",
        )),
        v2::ForEachDomain::KindOfCounterOn(subj) => {
            mutation::lower_for_each_kind_of_counter_on(subj, body, acc, ctx)
        }
        v2::ForEachDomain::BasicLandTypeAmong(_) => Err(LoweringError::Unsupported(
            "v2:for-each-basic-land-type-among",
        )),
        v2::ForEachDomain::PermanentType => Err(LoweringError::Unsupported(
            "v2:stage4c:for-each-permanent-type",
        )),
        v2::ForEachDomain::DifferentPowerAmong(_) => Err(LoweringError::Unsupported(
            "v2:stage4c:for-each-different-power-among",
        )),
        v2::ForEachDomain::ExcessOverYourFilter { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:for-each-excess-over-your-filter",
        )),
        v2::ForEachDomain::PlayerWhoChoseOption(_) => Err(LoweringError::Unsupported(
            "v2:stage4c:for-each-player-who-chose-option",
        )),
        v2::ForEachDomain::OpponentWhoDidntDiscard { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:for-each-opponent-who-didnt-discard",
        )),
        v2::ForEachDomain::CardLessThanDrawn { .. } => Err(LoweringError::Unsupported(
            "v2:stage4c:for-each-card-less-than-drawn",
        )),
        v2::ForEachDomain::ColoredManaSymbolInSubjectCost { .. } => Err(
            LoweringError::Unsupported("v2:stage4c:for-each-colored-mana-symbol-in-subject-cost"),
        ),
        v2::ForEachDomain::ManaGroupSpentToCastSpell(_) => Err(LoweringError::Unsupported(
            "v2:stage4c:for-each-mana-group-spent-to-cast-spell",
        )),
        v2::ForEachDomain::OtherDieResult => Err(LoweringError::Unsupported(
            "v2:stage4c:for-each-other-die-result",
        )),
        v2::ForEachDomain::ManaInActivationCost => Err(LoweringError::Unsupported(
            "v2:stage4c:for-each-mana-in-activation-cost",
        )),
        v2::ForEachDomain::CreatureWithVotes => Err(LoweringError::Unsupported(
            "v2:stage4c:for-each-creature-with-votes",
        )),
    }
}

fn extract_excluded_player_from_condition(cond: &v2::ConditionExpr) -> Option<v2::PlayerRef> {
    let v2::ConditionExpr::SubjectMatches { subject, filter } = cond else {
        return None;
    };
    if !matches!(
        subject.as_ref(),
        v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
    ) {
        return None;
    }
    let [v2::FilterPredicate::Exclude(excl_subj)] = filter.predicates.as_slice() else {
        return None;
    };
    let v2::SubjectRef::Player(excl_player) = excl_subj.as_ref() else {
        return None;
    };
    let mut stripped = (**filter).clone();
    stripped.predicates.clear();
    if stripped != v2::ObjectFilter::default() {
        return None;
    }
    Some(*excl_player)
}

fn map_group_player_ref_to_affected(player: v2::PlayerRef) -> Option<AffectedPlayers> {
    match player {
        v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => Some(AffectedPlayers::EachPlayer),
        v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent => {
            Some(AffectedPlayers::EachOpponent)
        }
        v2::PlayerRef::EachOtherPlayer => Some(AffectedPlayers::EachOtherPlayer),
        _ => None,
    }
}

fn lower_for_each_players_with_condition(
    player: v2::PlayerRef,
    cond: &v2::ConditionExpr,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if ctx.has_prior_damage
        && matches!(player, v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer)
        && let v2::ConditionExpr::SubjectMatches {
            subject: cond_subj,
            filter: cond_flt,
        } = cond
        && matches!(
            cond_subj.as_ref(),
            v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
        )
        && cond_flt.flags.is_empty()
        && cond_flt.predicates.as_slice()
            == [v2::FilterPredicate::AffectedByPriorAction(
                v2::PriorActionKind::DealtDamageThisWay,
            )]
        && cond_flt.any_types.is_empty()
        && cond_flt.all_types.is_empty()
        && cond_flt.forbidden_types.is_empty()
        && cond_flt.subtypes.is_empty()
        && cond_flt.controller.is_none()
        && cond_flt.zones.is_empty()
    {
        return lower_for_each_over_player_selector(
            player,
            PlayerSelector::Bound(BindingId::LAST_DAMAGED_PLAYERS),
            body,
            acc,
            ctx,
        );
    }
    if let Some(excl_player) = extract_excluded_player_from_condition(cond) {
        let Some(affected) = map_group_player_ref_to_affected(player) else {
            return Err(LoweringError::Unsupported("v2:for-each-players-matching"));
        };
        if affected == AffectedPlayers::EachPlayer && excl_player == v2::PlayerRef::You {
            return lower_for_each_over_player_selector(
                player,
                PlayerSelector::Group(AffectedPlayers::EachOtherPlayer),
                body,
                acc,
                ctx,
            );
        }
        let excluded_sel = lower_player_selector(excl_player, acc, ctx)?;
        return lower_for_each_players_excluding(player, affected, excluded_sel, body, acc, ctx);
    }

    if condition::scan_condition_player_target(cond).is_some() {
        return Err(LoweringError::Unsupported("v2:for-each-players-matching"));
    }
    let selector = if let Some(affected) = map_group_player_ref_to_affected(player) {
        PlayerSelector::Group(affected)
    } else {
        lower_player_selector(player, acc, ctx)?
    };
    let mut rewritten_cond = cond.clone();
    rewrite_loop_condition(&mut rewritten_cond, player);
    let mut rewritten_body = body.to_vec();
    for eff in &mut rewritten_body {
        rewrite_loop_effect(eff, player);
    }
    let guarded = v2::Effect::BranchCondition {
        condition: rewritten_cond,
        then_body: rewritten_body,
        else_body: Vec::new(),
    };
    let inherit_outer_target = acc.target_set
        && atoms::target_is_object_like(&acc.target)
        && ctx.last_moved_binding.is_none()
        && body_uses_object_anaphora(std::slice::from_ref(&guarded));
    let mut sub_acc = BodyAcc::new();
    if inherit_outer_target {
        sub_acc.target = acc.target.clone();
        sub_acc.target_set = true;
    }
    let prev_loop = ctx.in_loop_player;
    let prev_moved = ctx.last_moved_binding;
    ctx.in_loop_player = true;
    let sub_res = lower_effects_into(std::slice::from_ref(&guarded), &mut sub_acc, ctx);
    ctx.in_loop_player = prev_loop;
    sub_res?;
    if inherit_outer_target {
        sub_acc.target = BodyTarget::None;
        sub_acc.target_set = false;
    }
    let mut sub_body = sub_acc.into_body()?;
    if sub_body.target != BodyTarget::None {
        ctx.last_moved_binding = prev_moved;
        return Err(LoweringError::Unsupported("v2:for-each-players-matching"));
    }
    if let Some(iter_slot) = ctx.last_moved_binding
        && ctx.last_moved_binding != prev_moved
    {
        let old_len = sub_body.instructions.len();
        let outer_branch_idx = sub_body
            .instructions
            .iter()
            .take_while(|ins| {
                matches!(
                    ins,
                    Instruction::BindEnv { .. } | Instruction::BranchCondition { .. }
                )
            })
            .position(|ins| {
                matches!(
                    ins,
                    Instruction::BranchCondition { destination, .. } if *destination == old_len
                )
            });
        if let Some(branch_idx) = outer_branch_idx {
            let accum_slot = ctx.alloc_binding()?;
            acc.push(Instruction::BindEnv {
                binding: accum_slot,
                value: Box::new(ExecValue::Objects(Vec::new())),
            });
            for ins in &mut sub_body.instructions {
                ins.shift_jumps(1, 0);
            }
            sub_body.instructions.insert(
                0,
                Instruction::BindEnv {
                    binding: iter_slot,
                    value: Box::new(ExecValue::Objects(Vec::new())),
                },
            );
            let mut union_spec = ZoneOpSpec::move_all(
                ObjectQuery::Union(vec![
                    ObjectQuery::Bound(accum_slot),
                    ObjectQuery::Bound(iter_slot),
                ]),
                EngineZoneDest::None,
            );
            union_spec.bind_moved = Some(accum_slot);
            sub_body
                .instructions
                .push(Instruction::ZoneOp(Box::new(union_spec)));
            let new_end = sub_body.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                sub_body.instructions.get_mut(branch_idx + 1)
            {
                *destination = new_end;
            }
            ctx.last_moved_binding = Some(accum_slot);
        }
    }
    acc.push(Instruction::ForEachPlayerQuery {
        selector: Box::new(selector),
        bind_player: BindingId::LOOP_PLAYER,
        body: Box::new(sub_body),
    });
    Ok(())
}

fn lower_for_each_over_player_selector(
    group_ref: v2::PlayerRef,
    selector: PlayerSelector,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let mut rewritten_body = body.to_vec();
    for eff in &mut rewritten_body {
        rewrite_loop_effect(eff, group_ref);
    }
    let inherit_outer_target = acc.target_set
        && atoms::target_is_object_like(&acc.target)
        && ctx.last_moved_binding.is_none()
        && body_uses_object_anaphora(&rewritten_body);
    let mut sub_acc = BodyAcc::new();
    if inherit_outer_target {
        sub_acc.target = acc.target.clone();
        sub_acc.target_set = true;
    }
    let prev_loop = ctx.in_loop_player;
    ctx.in_loop_player = true;
    let body_res = lower_effects_into(&rewritten_body, &mut sub_acc, ctx);
    ctx.in_loop_player = prev_loop;
    body_res?;
    if inherit_outer_target {
        sub_acc.target = BodyTarget::None;
        sub_acc.target_set = false;
    }
    let sub_body = sub_acc.into_body()?;
    if sub_body.target != BodyTarget::None {
        return Err(LoweringError::Unsupported("v2:for-each-players-matching"));
    }
    acc.push(Instruction::ForEachPlayerQuery {
        selector: Box::new(selector),
        bind_player: BindingId::LOOP_PLAYER,
        body: Box::new(sub_body),
    });
    Ok(())
}

fn lower_for_each_players_excluding(
    group_ref: v2::PlayerRef,
    affected: AffectedPlayers,
    excluded_sel: PlayerSelector,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let mut rewritten_body = body.to_vec();
    for eff in &mut rewritten_body {
        rewrite_loop_effect(eff, group_ref);
    }
    let track_slot = ctx.alloc_binding()?;
    let excl_key = StateTrackKeySpec {
        scope: StateTrackScope::Player(Box::new(PlayerSelector::Resolving(
            ResolvingPlayer::LoopPlayer,
        ))),
        name: format!("v2:excl_player:{}", track_slot.0),
    };
    let excl_set_key = StateTrackKeySpec {
        scope: StateTrackScope::Player(Box::new(excluded_sel)),
        name: excl_key.name.clone(),
    };
    let excl_clear_key = StateTrackKeySpec {
        scope: StateTrackScope::Player(Box::new(PlayerSelector::Group(
            AffectedPlayers::EachPlayer,
        ))),
        name: excl_key.name.clone(),
    };

    let inherit_outer_target = acc.target_set
        && atoms::target_is_object_like(&acc.target)
        && ctx.last_moved_binding.is_none()
        && body_uses_object_anaphora(&rewritten_body);
    let mut sub_acc = BodyAcc::new();
    if inherit_outer_target {
        sub_acc.target = acc.target.clone();
        sub_acc.target_set = true;
    }
    let prev_loop = ctx.in_loop_player;
    let prev_moved = ctx.last_moved_binding;
    ctx.in_loop_player = true;
    let body_res = lower_effects_into(&rewritten_body, &mut sub_acc, ctx);
    ctx.in_loop_player = prev_loop;
    body_res?;
    if inherit_outer_target {
        sub_acc.target = BodyTarget::None;
        sub_acc.target_set = false;
    }
    if sub_acc.target_set {
        ctx.last_moved_binding = prev_moved;
        return Err(LoweringError::Unsupported("v2:for-each-players-matching"));
    }
    let mut sub_body = sub_acc.into_body()?;

    let guard_skip_dest = sub_body.instructions.len() + 1;
    for ins in &mut sub_body.instructions {
        ins.shift_jumps(1, 0);
    }
    sub_body.instructions.insert(
        0,
        Instruction::BranchCondition {
            condition: Box::new(EngineConditionExpr::Compare {
                left: Box::new(EngineValueExpr::StateTrackInt(Box::new(excl_key))),
                op: Comparison::Equal,
                right: Box::new(EngineValueExpr::literal(0)),
            }),
            destination: guard_skip_dest,
        },
    );

    if let Some(iter_slot) = ctx.last_moved_binding
        && ctx.last_moved_binding != prev_moved
    {
        let accum_slot = ctx.alloc_binding()?;
        acc.push(Instruction::BindEnv {
            binding: accum_slot,
            value: Box::new(ExecValue::Objects(Vec::new())),
        });
        for ins in &mut sub_body.instructions {
            ins.shift_jumps(1, 0);
        }
        sub_body.instructions.insert(
            0,
            Instruction::BindEnv {
                binding: iter_slot,
                value: Box::new(ExecValue::Objects(Vec::new())),
            },
        );
        let mut union_spec = ZoneOpSpec::move_all(
            ObjectQuery::Union(vec![
                ObjectQuery::Bound(accum_slot),
                ObjectQuery::Bound(iter_slot),
            ]),
            EngineZoneDest::None,
        );
        union_spec.bind_moved = Some(accum_slot);
        sub_body
            .instructions
            .push(Instruction::ZoneOp(Box::new(union_spec)));
        let new_end = sub_body.instructions.len();
        if let Some(Instruction::BranchCondition { destination, .. }) =
            sub_body.instructions.get_mut(1)
        {
            *destination = new_end;
        }
        ctx.last_moved_binding = Some(accum_slot);
    }

    acc.push(Instruction::UpdateStateTrack {
        key: Box::new(excl_clear_key.clone()),
        op: StateTrackOp::Clear,
    });
    acc.push(Instruction::UpdateStateTrack {
        key: Box::new(excl_set_key),
        op: StateTrackOp::SetInt(Box::new(EngineValueExpr::literal(1))),
    });
    acc.push(Instruction::ForEachPlayerQuery {
        selector: Box::new(PlayerSelector::Group(affected)),
        bind_player: BindingId::LOOP_PLAYER,
        body: Box::new(sub_body),
    });
    acc.push(Instruction::UpdateStateTrack {
        key: Box::new(excl_clear_key),
        op: StateTrackOp::Clear,
    });
    Ok(())
}

fn lower_for_each_players_matching(
    subj: &v2::SubjectRef,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match subj {
        v2::SubjectRef::Player(p) => lower_for_each(&v2::ForEachDomain::Player(*p), body, acc, ctx),
        v2::SubjectRef::TargetPlayer {
            opponent_only,
            count,
        } if matches!(count, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1)) => {
            acc.register_target(
                BodyTarget::Player {
                    opponents_only: *opponent_only,
                },
                *count,
            )?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            lower_for_each_over_player_selector(
                if *opponent_only {
                    v2::PlayerRef::TargetOpponent
                } else {
                    v2::PlayerRef::TargetPlayer
                },
                PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer),
                body,
                acc,
                ctx,
            )
        }
        v2::SubjectRef::PlayerWithCondition { player, condition } => {
            lower_for_each_players_with_condition(*player, condition, body, acc, ctx)
        }
        v2::SubjectRef::PlayerWhoControls {
            player,
            filter,
            min_count,
        } => {
            let mut cond_filter = (**filter).clone();
            if cond_filter.controller.is_none() {
                cond_filter.controller = Some(ast::ControllerRelation::ThatPlayer);
            }
            let cond = v2::ConditionExpr::Compare {
                lhs: Box::new(v2::ValueExpr::Count(Box::new(cond_filter))),
                op: ast::CompareOp::Ge,
                rhs: Box::new(v2::ValueExpr::Const(i32::from(*min_count))),
            };
            lower_for_each_players_with_condition(*player, &cond, body, acc, ctx)
        }
        v2::SubjectRef::PlayersDealtCombatDamageBy {
            player: v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent,
            source,
            ..
        } if source.predicates.contains(&v2::FilterPredicate::NamedSelf)
            || source.flags.is_empty() =>
        {
            let slot = ctx.alloc_binding()?;
            acc.register_multi_slot(TargetSlotSpec::single(
                SingleTargetKind::PlayerFiltered(
                    PlayerTargetFilter::DealtCombatDamageBySourceThisTurn,
                ),
                slot,
            ))?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            lower_for_each_over_player_selector(
                v2::PlayerRef::TargetPlayer,
                PlayerSelector::Group(AffectedPlayers::BoundSlot(slot)),
                body,
                acc,
                ctx,
            )
        }
        v2::SubjectRef::Anaphora(v2::AnaphoraRef::Them) => {
            if let BodyTarget::MultiTarget(spec) = &acc.target
                && let Some(slot) = spec.slots.iter().rev().find_map(|s| {
                    matches!(
                        s.kind,
                        SingleTargetKind::Player { .. } | SingleTargetKind::PlayerFiltered(_)
                    )
                    .then_some(s.bind_to)
                })
            {
                lower_for_each_over_player_selector(
                    v2::PlayerRef::ThatPlayer,
                    PlayerSelector::Group(AffectedPlayers::BoundSlot(slot)),
                    body,
                    acc,
                    ctx,
                )
            } else if acc.target_set && matches!(acc.target, BodyTarget::Player { .. }) {
                lower_for_each_over_player_selector(
                    v2::PlayerRef::ThatPlayer,
                    PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer),
                    body,
                    acc,
                    ctx,
                )
            } else {
                Err(LoweringError::Unsupported("v2:for-each-players-matching"))
            }
        }
        v2::SubjectRef::PlayerOtherThanController {
            player: v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent,
            of,
        } => {
            let filter = if matches!(of.as_ref(), v2::SubjectRef::SelfObject) {
                PlayerTargetFilter::ExcludeRelated
            } else {
                PlayerTargetFilter::ExcludeTriggerController
            };
            let slot = ctx.alloc_binding()?;
            acc.register_multi_slot(TargetSlotSpec::single(
                SingleTargetKind::PlayerFiltered(filter),
                slot,
            ))?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            lower_for_each_over_player_selector(
                v2::PlayerRef::TargetPlayer,
                PlayerSelector::Group(AffectedPlayers::BoundSlot(slot)),
                body,
                acc,
                ctx,
            )
        }
        v2::SubjectRef::PlayerOtherThanController { player, of } => {
            let Some(affected) = map_group_player_ref_to_affected(*player) else {
                return Err(LoweringError::Unsupported("v2:for-each-players-matching"));
            };
            if matches!(of.as_ref(), v2::SubjectRef::SelfObject) {
                if affected == AffectedPlayers::EachPlayer {
                    return lower_for_each_over_player_selector(
                        *player,
                        PlayerSelector::Group(AffectedPlayers::EachOtherPlayer),
                        body,
                        acc,
                        ctx,
                    );
                }
                return lower_for_each_players_excluding(
                    *player,
                    affected,
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    body,
                    acc,
                    ctx,
                );
            }
            let excluded_sel = if subject_is_attached_host(of) {
                PlayerSelector::Resolving(ResolvingPlayer::AttachedHostController)
            } else if matches!(of.as_ref(), v2::SubjectRef::Anaphora(_)) {
                if let Ok(rp) =
                    atoms::lower_resolving_player(v2::PlayerRef::ItsController, acc, ctx)
                {
                    PlayerSelector::Resolving(rp)
                } else if let Some(slot) = ctx.last_moved_binding {
                    PlayerSelector::ControllersOf(Box::new(ObjectQuery::Bound(slot)))
                } else {
                    let q = atoms::lower_subject_to_query(of, acc, ctx)?;
                    PlayerSelector::ControllersOf(Box::new(q))
                }
            } else {
                let q = atoms::lower_subject_to_query(of, acc, ctx)?;
                PlayerSelector::ControllersOf(Box::new(q))
            };
            lower_for_each_players_excluding(*player, affected, excluded_sel, body, acc, ctx)
        }
        _ => Err(LoweringError::Unsupported("v2:for-each-players-matching")),
    }
}

fn value_expr_reads_moved_anaphora(expr: &v2::ValueExpr) -> bool {
    match expr {
        v2::ValueExpr::ObjectStat { subject, .. }
        | v2::ValueExpr::CounterCount { subject, .. }
        | v2::ValueExpr::ColorCount(subject) => matches!(
            subject.as_ref(),
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::ExiledObject
                    | v2::AnaphoraRef::TheExiledCard
                    | v2::AnaphoraRef::SacrificedObject
                    | v2::AnaphoraRef::DestroyedObject
                    | v2::AnaphoraRef::DiscardedObject
            )
        ),
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            value_expr_reads_moved_anaphora(a) || value_expr_reads_moved_anaphora(b)
        }
        v2::ValueExpr::Div { expr, .. } => value_expr_reads_moved_anaphora(expr),
        _ => false,
    }
}

fn value_expr_mentions_var(expr: &v2::ValueExpr, var: v2::VarName) -> bool {
    match expr {
        v2::ValueExpr::Var(v) => *v == var,
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            value_expr_mentions_var(a, var) || value_expr_mentions_var(b, var)
        }
        v2::ValueExpr::Div { expr, .. } => value_expr_mentions_var(expr, var),
        _ => false,
    }
}

fn value_expr_uses_damage_prevented_this_way(expr: &v2::ValueExpr) -> bool {
    match expr {
        v2::ValueExpr::PriorActionCount(v2::PriorActionKind::DamagePreventedThisWay) => true,
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            value_expr_uses_damage_prevented_this_way(a)
                || value_expr_uses_damage_prevented_this_way(b)
        }
        v2::ValueExpr::Div { expr, .. } => value_expr_uses_damage_prevented_this_way(expr),
        _ => false,
    }
}

fn lower_amass_stat_value_expr(expr: &v2::ValueExpr) -> Option<EngineValueExpr> {
    if let v2::ValueExpr::ObjectStat { subject, stat } = expr
        && matches!(
            subject.as_ref(),
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject
                    | v2::AnaphoraRef::ThatToken
            )
        )
    {
        return Some(EngineValueExpr::ObjectStat {
            subject: ValueObjectRef::LastAmassedArmy,
            stat: atoms::lower_stat_kind(*stat),
        });
    }
    None
}

fn mana_spec_mentions_var(spec: &v2::ManaSpec, var: v2::VarName) -> bool {
    match spec {
        v2::ManaSpec::AnyColor { amount, .. }
        | v2::ManaSpec::ColorFromDomain { amount, .. }
        | v2::ManaSpec::AnyCombination { amount, .. }
        | v2::ManaSpec::DifferentColors(amount)
        | v2::ManaSpec::ChosenColor(amount)
        | v2::ManaSpec::ThatColor(amount)
        | v2::ManaSpec::AnyCombinationOfSubjectColors { amount, .. }
        | v2::ManaSpec::DistinctColorsEach {
            count_per_color: amount,
            ..
        } => value_expr_mentions_var(amount, var),
        v2::ManaSpec::Either(a, b) => {
            mana_spec_mentions_var(a, var) || mana_spec_mentions_var(b, var)
        }
        v2::ManaSpec::Scaled { base, scale } => {
            mana_spec_mentions_var(base, var) || value_expr_mentions_var(scale, var)
        }
        v2::ManaSpec::Exact(_)
        | v2::ManaSpec::Choice(_)
        | v2::ManaSpec::EqualToObjectManaCost(_)
        | v2::ManaSpec::CircledColors
        | v2::ManaSpec::LastNotedMana { .. } => false,
    }
}

fn effects_mention_var(effects: &[v2::Effect], var: v2::VarName) -> bool {
    effects.iter().any(|eff| match eff {
        v2::Effect::MutatePlayer {
            mutation: v2::PlayerMutation::AddMana(spec),
            ..
        } => mana_spec_mentions_var(spec, var),
        v2::Effect::AdjustLife { amount, .. } | v2::Effect::DealDamage { amount, .. } => {
            value_expr_mentions_var(amount, var)
        }
        v2::Effect::ZoneOp { count, .. } | v2::Effect::EntersTappedAndAttacking { count, .. } => {
            count
                .as_ref()
                .is_some_and(|c| value_expr_mentions_var(&c.count, var))
        }
        v2::Effect::PutCardUnderLibraryTop { depth, count, .. } => {
            value_expr_mentions_var(depth, var)
                || count
                    .as_ref()
                    .is_some_and(|c| value_expr_mentions_var(&c.count, var))
        }
        v2::Effect::DefineVariable { expr, .. } => value_expr_mentions_var(expr, var),
        v2::Effect::CreateToken { count, .. } => value_expr_mentions_var(count, var),
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ScopedDuration { body, .. } => effects_mention_var(body, var),
        _ => false,
    })
}

fn lower_bind_variable(
    var: v2::VarName,
    expr: &v2::ValueExpr,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match var {
        v2::VarName::X => {
            // Amass wrapped inside `BindVariable` (e.g. Surrounded by Orcs: "Amass Orcs 3, then
            // target player mills X cards, where X is the amassed Army's power."). Execute Amass
            // first and bind X via `ValueObjectRef::LastAmassedArmy`.
            if let Some(amass_val) = lower_amass_stat_value_expr(expr)
                && let Some(
                    first @ v2::Effect::MutatePlayer {
                        mutation: v2::PlayerMutation::Amass { amount, .. },
                        ..
                    },
                ) = body.first()
                && !value_expr_mentions_var(amount, var)
            {
                lower_step_with_target_dispatch(first, acc, ctx)?;
                acc.push(Instruction::MutatePlayer(Box::new(
                    MutatePlayerSpec::bind_resolution_x(amass_val),
                )));
                return lower_effects_into(&body[1..], acc, ctx);
            }
            // Amass emitted immediately before `BindVariable` (e.g. Foray of Orcs: "Amass Orcs 2.
            // When you do, deal X damage to target creature an opponent controls, where X is the
            // amassed Army's power.").
            if !acc.target_set
                && !ctx.in_trigger
                && let Some(amass_val) = lower_amass_stat_value_expr(expr)
                && (ctx.last_amassed_army
                    || acc.instructions.iter().rev().any(|ins| {
                        matches!(
                            ins,
                            Instruction::MutatePlayer(spec)
                                if matches!(
                                    spec.op,
                                    EnginePlayerMutation::KeywordAction(
                                        PlayerKeywordAction::Amass { .. }
                                    )
                                )
                        )
                    }))
            {
                acc.push(Instruction::MutatePlayer(Box::new(
                    MutatePlayerSpec::bind_resolution_x(amass_val),
                )));
                return lower_effects_into(body, acc, ctx);
            }
            // Two-target `DealDamage` with `where X is its power` (e.g. Self-Destruct: "Target
            // creature you control deals X damage to any target, where X is its power. [Then that
            // creature deals X damage to itself.]").
            if !acc.target_set
                && ctx.last_moved_binding.is_none()
                && ctx.in_loop_object.is_none()
                && let v2::ValueExpr::ObjectStat {
                    subject: stat_subj,
                    stat: ast::StatKind::Power,
                } = expr
                && is_prior_target_anaphora(stat_subj)
                && let Some(v2::Effect::DealDamage {
                    source: src @ v2::SubjectRef::TargetObject { .. },
                    target: tgt,
                    amount: v2::ValueExpr::Var(v2::VarName::X),
                    divided_by: None,
                }) = body.first()
                && is_direct_target_subject(tgt)
            {
                if body.len() == 1 {
                    let inlined = v2::Effect::DealDamage {
                        source: src.clone(),
                        target: tgt.clone(),
                        amount: expr.clone(),
                        divided_by: None,
                    };
                    return lower_step_with_target_dispatch(&inlined, acc, ctx);
                }
                if body.len() == 2
                    && let v2::Effect::DealDamage {
                        source: s2,
                        target: t2,
                        amount: v2::ValueExpr::Var(v2::VarName::X),
                        divided_by: None,
                    } = &body[1]
                    && is_prior_target_anaphora(s2)
                    && is_prior_target_anaphora(t2)
                    && let Ok((dealer_bt, dealer_tc)) = atoms::lower_subject_to_target(src, ctx)
                    && dealer_bt.guarantees_creature()
                    && matches!(
                        dealer_tc,
                        v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1)
                    )
                    && let Ok((recip_bt, recip_tc)) = atoms::lower_subject_to_target(tgt, ctx)
                    && matches!(
                        recip_bt,
                        BodyTarget::Object {
                            zone: TargetZone::Battlefield,
                            ..
                        } | BodyTarget::Player { .. }
                            | BodyTarget::AnyTarget(_)
                    )
                    && matches!(
                        recip_tc,
                        v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1)
                    )
                    && dealer_bt != recip_bt
                {
                    let mut c1 = BodyAcc::new();
                    c1.register_target(dealer_bt, dealer_tc)?;
                    c1.push(Instruction::MutateObject(Box::new(
                        MutateObjectSpec::remember_permanent_target(),
                    )));
                    c1.push(Instruction::MutatePlayer(Box::new(
                        MutatePlayerSpec::bind_resolution_x(EngineValueExpr::ObjectStat {
                            subject: ValueObjectRef::TargetObject,
                            stat: ObjectStatKind::Power,
                        }),
                    )));
                    let mut c2 = BodyAcc::new();
                    c2.register_target(recip_bt, recip_tc)?;
                    c2.push(Instruction::MutateObject(Box::new(
                        MutateObjectSpec::remember_permanent_target(),
                    )));
                    let b1 = c1.into_body()?;
                    let mut b2 = c2.into_body()?;
                    if fixed_clause_binds_first_target_controller(&b1)
                        && !(ctx.in_trigger && ctx.trigger_has_participant)
                        && !subject_has_another_target(tgt)
                    {
                        rewrite_related_player_to_first_target_controller(&mut b2);
                    }
                    acc.push(Instruction::FixedTargetClause(Box::new(b1)));
                    acc.push(Instruction::FixedTargetClause(Box::new(b2)));
                    acc.push(Instruction::DealDamage(Box::new(
                        DealDamageSpec::creature_power_to_other(false),
                    )));
                    acc.push(Instruction::DealDamage(Box::new(DealDamageSpec::new(
                        DamageSourceQuery::Objects(ObjectQuery::LinkedTarget { index: 0 }),
                        DamageTargetQuery::Objects(ObjectQuery::LinkedTarget { index: 0 }),
                        DamageAmountSpec::Expr(EngineValueExpr::EventValue(
                            EventValueKind::ChosenX,
                        )),
                    ))));
                    sync_ctx_target_flags(acc, ctx);
                    return Ok(());
                }
                sync_ctx_target_flags(acc, ctx);
            }
            // Carry bound X across a delayed step trigger via a player state track
            // (e.g. Plasm Capture: "Counter target spell. At the beginning of your next first main
            // phase, add X mana in any combination of colors, where X is that spell's mana value.").
            if let [
                v2::Effect::DelayedTrigger {
                    trigger: v2::DelayedTriggerKind::Step { step, owner },
                    body: delayed_body,
                },
            ] = body
                && effects_mention_var(delayed_body, v2::VarName::X)
                && !body_uses_object_anaphora(delayed_body)
            {
                let engine_step = atoms::lower_step_target(*step);
                let (own_step_only, step_owner, skip_current_turn) =
                    lower_delayed_step_owner(*owner, delayed_body, acc, ctx)?;
                register_value_expr_player_targets(expr, acc, ctx)?;
                let val = value::lower_value_expr(expr, ctx)?;
                let slot = ctx.alloc_binding()?;
                let track_key = StateTrackKeySpec {
                    scope: StateTrackScope::Player(Box::new(PlayerSelector::Resolving(
                        ResolvingPlayer::Controller,
                    ))),
                    name: format!("v2:delayed_x:{}", slot.0),
                };
                acc.push(Instruction::UpdateStateTrack {
                    key: Box::new(track_key.clone()),
                    op: StateTrackOp::AddInt(Box::new(val)),
                });
                let prev_has_obj = ctx.has_object_target;
                let prev_in_trig = ctx.in_trigger;
                let prev_last_moved = ctx.last_moved_binding;
                let prev_last_player = ctx.last_player_target;
                ctx.has_object_target = false;
                ctx.in_trigger = false;
                ctx.last_moved_binding = None;
                if step_owner.is_some() {
                    ctx.last_player_target = Some(ResolvingPlayer::ActivePlayer);
                }
                let mut sub_acc = BodyAcc::new();
                sub_acc.push(Instruction::MutatePlayer(Box::new(
                    MutatePlayerSpec::bind_resolution_x(EngineValueExpr::StateTrackInt(Box::new(
                        track_key.clone(),
                    ))),
                )));
                let inner_res = lower_effects_into(delayed_body, &mut sub_acc, ctx);
                ctx.has_object_target = prev_has_obj;
                ctx.in_trigger = prev_in_trig;
                ctx.last_moved_binding = prev_last_moved;
                ctx.last_player_target = prev_last_player;
                inner_res?;
                sub_acc.push(Instruction::UpdateStateTrack {
                    key: Box::new(track_key),
                    op: StateTrackOp::Clear,
                });
                let sub_body = sub_acc.into_body()?;
                acc.push(Instruction::ScheduleDelayedStepTrigger {
                    step: engine_step,
                    own_step_only,
                    step_owner,
                    skip_current_turn,
                    body: Box::new(sub_body),
                });
                return Ok(());
            }
            // When `v2` wraps `"Exile/Sacrifice/Destroy ... where X is the exiled/sacrificed/destroyed
            // object's <stat>, then ..."` with `BindVariable` around the moving action itself,
            // execute the independent leading move first so `last_moved_binding` is populated
            // before evaluating `expr` into `X`.
            if value_expr_reads_moved_anaphora(expr)
                && let Some(
                    first @ v2::Effect::ZoneOp {
                        op:
                            v2::ZoneOpKind::Exile { .. }
                            | v2::ZoneOpKind::Sacrifice
                            | v2::ZoneOpKind::Destroy { .. }
                            | v2::ZoneOpKind::Discard { .. },
                        count,
                        ..
                    },
                ) = body.first()
                && count
                    .as_ref()
                    .is_none_or(|c| !value_expr_mentions_var(&c.count, var))
            {
                lower_step_with_target_dispatch(first, acc, ctx)?;
                register_value_expr_player_targets(expr, acc, ctx)?;
                let val = value::lower_value_expr(expr, ctx)?;
                acc.push(Instruction::MutatePlayer(Box::new(
                    MutatePlayerSpec::bind_resolution_x(val),
                )));
                return lower_effects_into(&body[1..], acc, ctx);
            }
            // Pre-register a single direct target from `body` when `expr` references that target
            // via anaphora (e.g. Fatal Frenzy: "Until end of turn, target creature you control
            // gains trample and gets +X/+0, where X is its power.", or Rethink: "Counter target
            // spell unless its controller pays {X}, where X is its mana value.").
            if !acc.target_set
                && ctx.last_moved_binding.is_none()
                && ctx.in_loop_object.is_none()
                && value_expr_mentions_anaphora(expr)
                && let Some(target_subj) = find_first_direct_target(body)
                && let Ok((bt, tc)) = atoms::lower_subject_to_target(target_subj, ctx)
                && !(matches!(bt, BodyTarget::Spell { .. })
                    && matches!(tc, v2::TargetCount::UpTo(1)))
            {
                acc.register_target(bt, tc)?;
                sync_ctx_target_flags(acc, ctx);
                if matches!(acc.target, BodyTarget::Player { .. }) {
                    ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                }
            }
            sync_ctx_target_flags(acc, ctx);
            register_value_expr_player_targets(expr, acc, ctx)?;
            let val = value::lower_value_expr(expr, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(
                MutatePlayerSpec::bind_resolution_x(val),
            )));
            lower_effects_into(body, acc, ctx)
        }
        v2::VarName::Y => Err(LoweringError::Unsupported("v2:bind-variable-y")),
    }
}

fn subject_uses_prior_objects(s: &v2::SubjectRef) -> bool {
    match s {
        v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::It
            | v2::AnaphoraRef::Them
            | v2::AnaphoraRef::ThatCreature
            | v2::AnaphoraRef::ThatPermanent
            | v2::AnaphoraRef::ThatCard
            | v2::AnaphoraRef::ThatToken
            | v2::AnaphoraRef::ThatLand
            | v2::AnaphoraRef::ThatObject
            | v2::AnaphoraRef::ThoseCreatures
            | v2::AnaphoraRef::ThosePermanents
            | v2::AnaphoraRef::ThoseCards
            | v2::AnaphoraRef::ThoseTokens
            | v2::AnaphoraRef::TheExiledCard
            | v2::AnaphoraRef::ExiledObject
            | v2::AnaphoraRef::DiscardedObject
            | v2::AnaphoraRef::SacrificedObject
            | v2::AnaphoraRef::DestroyedObject
            | v2::AnaphoraRef::RevealedCard
            | v2::AnaphoraRef::SameTarget,
        )
        | v2::SubjectRef::OneOfThem(_) => true,
        v2::SubjectRef::Counted { filter, .. }
        | v2::SubjectRef::Group(filter)
        | v2::SubjectRef::Each(filter)
        | v2::SubjectRef::All(filter) => filter.predicates.iter().any(|p| {
            matches!(
                p,
                v2::FilterPredicate::AmongPriorCards
                    | v2::FilterPredicate::AffectedByPriorAction(_)
            )
        }),
        v2::SubjectRef::Compound(parts) => parts.iter().any(subject_uses_prior_objects),
        _ => false,
    }
}

fn body_uses_object_anaphora(effects: &[v2::Effect]) -> bool {
    effects.iter().any(|eff| match eff {
        v2::Effect::ZoneOp { subject, .. }
        | v2::Effect::MutateObject { subject, .. }
        | v2::Effect::CopyObject { subject, .. } => subject_uses_prior_objects(subject),
        v2::Effect::CreateToken {
            spec: v2::TokenSpec::CopyOf { source, .. },
            ..
        } => subject_uses_prior_objects(source),
        v2::Effect::MutatePlayer {
            mutation: v2::PlayerMutation::GrantPlayPermission { subject, .. },
            ..
        } => subject_uses_prior_objects(subject),
        v2::Effect::DealDamage { source, target, .. } => {
            subject_uses_prior_objects(source) || subject_uses_prior_objects(target)
        }
        v2::Effect::PromptChoice { kind, .. } => match kind {
            v2::ChoiceKind::ChooseObject(subj)
            | v2::ChoiceKind::ChooseKeywordAndGrant { subject: subj, .. }
            | v2::ChoiceKind::ChooseCounterFromList { subject: subj, .. } => {
                subject_uses_prior_objects(subj)
            }
            v2::ChoiceKind::ChooseBranch(branches)
            | v2::ChoiceKind::VillainousChoice { options: branches } => {
                branches.iter().any(|b| body_uses_object_anaphora(b))
            }
            v2::ChoiceKind::Modal { modes, .. } => {
                modes.iter().any(|m| body_uses_object_anaphora(&m.body))
            }
            _ => false,
        },
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ReflexiveTrigger(body)
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::StartingWith { body, .. }
        | v2::Effect::ForEach { body, .. }
        | v2::Effect::Unless { body, .. }
        | v2::Effect::DelayedTrigger { body, .. } => body_uses_object_anaphora(body),
        v2::Effect::UnlessEffect { body, unless } => {
            body_uses_object_anaphora(body) || body_uses_object_anaphora(unless)
        }
        v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } => {
            cond_mentions_anaphora(condition)
                || body_uses_object_anaphora(then_body)
                || body_uses_object_anaphora(else_body)
        }
        _ => false,
    })
}

fn infer_zone_dest_query_zone(
    dest: &EngineZoneDest,
) -> Option<spellwake_engine::toolbox::QueryZone> {
    use spellwake_engine::toolbox::QueryZone;
    match dest {
        EngineZoneDest::Battlefield { .. } => Some(QueryZone::Battlefield),
        EngineZoneDest::Exile { .. } => Some(QueryZone::Exile),
        EngineZoneDest::Graveyard { .. } => Some(QueryZone::Graveyard(Box::new(
            PlayerSelector::Group(AffectedPlayers::EachPlayer),
        ))),
        EngineZoneDest::Hand
        | EngineZoneDest::Library { .. }
        | EngineZoneDest::None
        | EngineZoneDest::RevealOnly
        | EngineZoneDest::LookOnly { .. }
        | EngineZoneDest::Delayed(_)
        | EngineZoneDest::SwapZones { .. } => None,
    }
}

fn infer_binding_query_zone(
    acc: &BodyAcc,
    binding: BindingId,
) -> Option<spellwake_engine::toolbox::QueryZone> {
    use spellwake_engine::toolbox::QueryZone;
    for ins in acc.instructions.iter().rev() {
        match ins {
            Instruction::ZoneOp(spec) if spec.bind_moved == Some(binding) => {
                return infer_zone_dest_query_zone(&spec.destination);
            }
            Instruction::MutateObject(spec) if spec.bind_mutated == Some(binding) => {
                return Some(QueryZone::Battlefield);
            }
            _ => {}
        }
    }
    None
}

fn outer_antecedent_query_for_delayed(
    acc: &BodyAcc,
    ctx: &LowerCtx<'_>,
) -> Option<(ObjectQuery, Option<spellwake_engine::toolbox::QueryZone>)> {
    use spellwake_engine::toolbox::QueryZone;
    if let Some(binding) = ctx.in_loop_object {
        return Some((
            ObjectQuery::Bound(binding),
            infer_binding_query_zone(acc, binding),
        ));
    }
    if let Some(binding) = ctx.last_moved_binding {
        return Some((
            ObjectQuery::Bound(binding),
            infer_binding_query_zone(acc, binding),
        ));
    }
    for ins in acc.instructions.iter().rev() {
        match ins {
            Instruction::CreateTokens { .. } => {
                return Some((ObjectQuery::CreatedTokens, Some(QueryZone::Battlefield)));
            }
            Instruction::MutateObject(spec) => {
                if let Some(binding) = spec.bind_mutated {
                    return Some((ObjectQuery::Bound(binding), Some(QueryZone::Battlefield)));
                }
                if matches!(
                    spec.op,
                    EngineObjectMutation::TokenAttach(TokenAttachOp::CreateCopy(_))
                ) {
                    return Some((ObjectQuery::CreatedTokens, Some(QueryZone::Battlefield)));
                }
                if matches!(
                    spec.selection,
                    spellwake_engine::toolbox::ZoneSelection::All
                ) && !matches!(spec.source, ObjectQuery::Empty)
                {
                    return Some((spec.source.clone(), Some(QueryZone::Battlefield)));
                }
                break;
            }
            Instruction::ZoneOp(spec) => {
                let z = infer_zone_dest_query_zone(&spec.destination);
                if let Some(binding) = spec.bind_moved {
                    return Some((ObjectQuery::Bound(binding), z));
                }
                return Some((ObjectQuery::LastMoved, z));
            }
            Instruction::ApplyContinuous(spec) => {
                if let Some(sel) = &spec.selector
                    && !matches!(sel, ObjectQuery::Empty)
                {
                    return Some((sel.clone(), Some(QueryZone::Battlefield)));
                }
            }
            Instruction::SearchLibrary { filter } => {
                let z = match filter.destination {
                    SearchDestination::Battlefield { .. } => Some(QueryZone::Battlefield),
                    SearchDestination::Exile { .. } => Some(QueryZone::Exile),
                    SearchDestination::Graveyard => Some(QueryZone::Graveyard(Box::new(
                        PlayerSelector::Group(AffectedPlayers::EachPlayer),
                    ))),
                    SearchDestination::Hand
                    | SearchDestination::LibraryTop
                    | SearchDestination::SplitBattlefieldTappedAndHand
                    | SearchDestination::HandOrBattlefieldIfCreatureDied
                    | SearchDestination::SplitHandAndGraveyard
                    | SearchDestination::BindOnly => None,
                };
                return Some((ObjectQuery::LastMoved, z));
            }
            _ => {}
        }
    }
    if acc.target_set
        && matches!(
            acc.target,
            BodyTarget::Object { .. } | BodyTarget::AnyTarget(_)
        )
    {
        let z = match &acc.target {
            BodyTarget::Object {
                zone: TargetZone::Battlefield,
                ..
            } => Some(QueryZone::Battlefield),
            BodyTarget::Object {
                zone: TargetZone::OwnGraveyard | TargetZone::AnyGraveyard { .. },
                ..
            } => Some(QueryZone::Graveyard(Box::new(PlayerSelector::Group(
                AffectedPlayers::EachPlayer,
            )))),
            BodyTarget::Object {
                zone: TargetZone::Exile { .. },
                ..
            } => Some(QueryZone::Exile),
            _ => None,
        };
        return Some((ObjectQuery::Targets, z));
    }
    if ctx.in_trigger {
        return Some((ObjectQuery::TriggerSubject, None));
    }
    if ctx.self_antecedent {
        return Some((ObjectQuery::Source, Some(QueryZone::Battlefield)));
    }
    None
}

fn delayed_body_moves_under_its_owner(body: &[v2::Effect]) -> bool {
    body.iter().any(|eff| match eff {
        v2::Effect::ZoneOp {
            to:
                Some(v2::ZoneDest {
                    under_control: Some(v2::ZoneOwner::ItsOwner),
                    ..
                }),
            ..
        } => true,
        v2::Effect::Optional { body: inner, .. }
        | v2::Effect::ScopedDuration { body: inner, .. }
        | v2::Effect::Unless { body: inner, .. }
        | v2::Effect::IfPrevious { body: inner, .. }
        | v2::Effect::BindVariable { body: inner, .. } => delayed_body_moves_under_its_owner(inner),
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            delayed_body_moves_under_its_owner(then_body)
                || delayed_body_moves_under_its_owner(else_body)
        }
        _ => false,
    })
}

fn lower_delayed_step_owner(
    owner: v2::StepOwner,
    delayed_body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &LowerCtx<'_>,
) -> LowerResult<(bool, Option<ResolvingPlayer>, bool)> {
    match owner {
        v2::StepOwner::Your | v2::StepOwner::YourNext => Ok((true, None, false)),
        v2::StepOwner::Next | v2::StepOwner::Each | v2::StepOwner::The => Ok((false, None, false)),
        v2::StepOwner::NextTurn => Ok((false, None, true)),
        v2::StepOwner::ThatCombat => Ok((true, None, false)),
        v2::StepOwner::ThatTurn => {
            if acc.target_set && matches!(acc.target, BodyTarget::Player { .. }) {
                Ok((false, Some(ResolvingPlayer::TargetPlayer), true))
            } else {
                Ok((true, None, true))
            }
        }
        v2::StepOwner::DefendingPlayer => {
            Ok((false, Some(ResolvingPlayer::DefendingPlayer), false))
        }
        v2::StepOwner::EnchantedController => {
            Ok((false, Some(ResolvingPlayer::AttachedHostController), false))
        }
        v2::StepOwner::ChosenPlayer => Ok((false, Some(ResolvingPlayer::ChosenPlayer), false)),
        v2::StepOwner::ThatPlayer => {
            let rp = if acc.target_set && matches!(acc.target, BodyTarget::Player { .. }) {
                ResolvingPlayer::TargetPlayer
            } else if ctx.in_trigger && ctx.trigger_has_participant {
                ResolvingPlayer::UniqueRelatedPlayer
            } else if delayed_body_moves_under_its_owner(delayed_body) {
                if acc.target_set && atoms::target_is_object_like(&acc.target) {
                    ResolvingPlayer::TargetOwner
                } else if ctx.in_trigger && !ctx.self_antecedent {
                    ResolvingPlayer::TriggerSubjectOwner
                } else {
                    ResolvingPlayer::SourceOwner
                }
            } else {
                atoms::lower_resolving_player(v2::PlayerRef::ThatPlayer, acc, ctx)
                    .map_err(|_| LoweringError::Unsupported("v2:delayed-trigger-step-owner"))?
            };
            Ok((false, Some(rp), false))
        }
        v2::StepOwner::EachPlayer
        | v2::StepOwner::EachOpponent
        | v2::StepOwner::EachOtherPlayer => {
            Err(LoweringError::Unsupported("v2:delayed-trigger-step-owner"))
        }
    }
}

fn lower_delayed_trigger(
    delayed: &v2::DelayedTriggerKind,
    body: &[v2::Effect],
    explicit_expiry: Option<ResolvedDuration>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match delayed {
        v2::DelayedTriggerKind::Step { step, owner } => {
            if explicit_expiry.is_some() {
                return Err(LoweringError::Unsupported(
                    "v2:delayed-step-trigger-with-scoped-duration",
                ));
            }
            // If `DelayedTrigger(Step, [BindVariable(X, expr_reading_outer_target, inner)])`
            // wraps a target-dependent X binding (e.g. Plasm Capture), evaluate `expr` now into a
            // player state track and restore X when the delayed step trigger resolves.
            if let [
                v2::Effect::BindVariable {
                    var: v2::VarName::X,
                    expr,
                    body: inner_body,
                },
            ] = body
                && acc.target_set
                && value_expr_mentions_anaphora(expr)
                && effects_mention_var(inner_body, v2::VarName::X)
                && !body_uses_object_anaphora(inner_body)
            {
                let rewritten = v2::Effect::DelayedTrigger {
                    trigger: delayed.clone(),
                    body: inner_body.clone(),
                };
                return lower_bind_variable(v2::VarName::X, expr, &[rewritten], acc, ctx);
            }
            let engine_step = atoms::lower_step_target(*step);
            let (own_step_only, step_owner, skip_current_turn) =
                lower_delayed_step_owner(*owner, body, acc, ctx)?;
            let tagged_antecedent = if body_uses_object_anaphora(body) {
                outer_antecedent_query_for_delayed(acc, ctx)
            } else {
                None
            };
            let prev_last_player = ctx.last_player_target;
            let prev_in_trig_outer = ctx.in_trigger;
            if step_owner.is_some() {
                ctx.last_player_target = Some(ResolvingPlayer::ActivePlayer);
                ctx.in_trigger = false;
            }
            let sub_body_res = if let Some((outer_query, outer_zone)) = tagged_antecedent {
                let tag_slot = ctx.alloc_binding()?;
                let tag_key = TagKey::Label(format!("v2:delayed:{}", tag_slot.0));
                acc.push(Instruction::SetObjectTag {
                    query: Box::new(outer_query),
                    key: tag_key.clone(),
                    value: Some(TagValue::Unit),
                });
                let prev_tag = ctx.delayed_tag_key.replace((tag_key.clone(), outer_zone));
                let prev_has_obj = ctx.has_object_target;
                let prev_in_trig = ctx.in_trigger;
                let prev_last_moved = ctx.last_moved_binding;
                ctx.has_object_target = false;
                ctx.in_trigger = false;
                ctx.last_moved_binding = None;
                let res = lower_effect_body(body, ctx);
                ctx.delayed_tag_key = prev_tag;
                ctx.has_object_target = prev_has_obj;
                ctx.in_trigger = prev_in_trig;
                ctx.last_moved_binding = prev_last_moved;
                res.map(|mut inner| {
                    inner.instructions.push(Instruction::SetObjectTag {
                        query: Box::new(ObjectQuery::Tagged {
                            key: tag_key,
                            value: Some(TagValue::Unit),
                            zone: None,
                            filter: None,
                        }),
                        key: TagKey::Label(format!("v2:delayed:{}", tag_slot.0)),
                        value: None,
                    });
                    inner
                })
            } else {
                lower_effect_body(body, ctx)
            };
            ctx.last_player_target = prev_last_player;
            ctx.in_trigger = prev_in_trig_outer;
            let sub_body = sub_body_res?;
            acc.push(Instruction::ScheduleDelayedStepTrigger {
                step: engine_step,
                own_step_only,
                step_owner,
                skip_current_turn,
                body: Box::new(sub_body),
            });
            Ok(())
        }
        v2::DelayedTriggerKind::Event(trig_spec) => {
            lower_delayed_event_trigger(trig_spec, false, None, body, explicit_expiry, acc, ctx)
        }
        v2::DelayedTriggerKind::NextAction { player, event } => {
            if matches!(
                player,
                v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
            ) {
                return Err(LoweringError::Unsupported(
                    "v2:delayed-trigger-next-action-target-player",
                ));
            }
            let trig_spec = v2::TriggerSpec {
                events: vec![(**event).clone()],
                intervening_if: None,
            };
            lower_delayed_event_trigger(
                &trig_spec,
                true,
                Some(ResolvedDuration::NoStatedDuration),
                body,
                explicit_expiry,
                acc,
                ctx,
            )
        }
        v2::DelayedTriggerKind::WhenExcessDamageDealt { .. } => Err(LoweringError::Unsupported(
            "v2:delayed-trigger-excess-damage",
        )),
        v2::DelayedTriggerKind::WhenDamagePrevented => Err(LoweringError::Unsupported(
            "v2:delayed-trigger-damage-prevented",
        )),
        v2::DelayedTriggerKind::WhenCounterRemovedThisWay { .. } => Err(
            LoweringError::Unsupported("v2:delayed-trigger-counter-removed-this-way"),
        ),
        v2::DelayedTriggerKind::WhenStatBecomesThisWay { .. } => Err(LoweringError::Unsupported(
            "v2:delayed-trigger-stat-becomes-this-way",
        )),
    }
}

fn hoist_delayed_trigger_target(
    trig_spec: &v2::TriggerSpec,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<v2::TriggerSpec>> {
    if acc.target_set || trig_spec.events.len() != 1 {
        return Ok(None);
    }
    let mut cloned = trig_spec.clone();
    let ev = &mut cloned.events[0];
    let slot: Option<&mut v2::SubjectRef> = match ev {
        v2::TriggerEvent::ZoneChange { subject, .. }
        | v2::TriggerEvent::Dies { subject }
        | v2::TriggerEvent::PermanentSacrificed { subject, .. }
        | v2::TriggerEvent::BecomesTarget { subject, .. }
        | v2::TriggerEvent::CounterPlaced { subject, .. }
        | v2::TriggerEvent::CounterEvent { subject, .. }
        | v2::TriggerEvent::LastCounterRemoved { subject, .. }
        | v2::TriggerEvent::Blocks { subject, .. }
        | v2::TriggerEvent::BecomesBlocked { subject, .. }
        | v2::TriggerEvent::DealtDamage { subject, .. }
        | v2::TriggerEvent::BecomesAttached { subject, .. }
        | v2::TriggerEvent::SubjectState { subject, .. }
        | v2::TriggerEvent::LoseControl { subject, .. } => Some(subject),
        v2::TriggerEvent::Attacks {
            subject: Some(subject),
            ..
        } => Some(subject),
        v2::TriggerEvent::DealsDamage {
            source: Some(source),
            ..
        } if matches!(source, v2::SubjectRef::TargetObject { .. }) => Some(source),
        _ => None,
    };
    let Some(subj_slot) = slot else {
        return Ok(None);
    };
    let v2::SubjectRef::TargetObject { count, .. } = subj_slot else {
        return Ok(None);
    };
    if !matches!(count, v2::TargetCount::Exact(1)) {
        return Ok(None);
    }
    let (bt, tc) = atoms::lower_subject_to_target(subj_slot, ctx)?;
    if !matches!(
        bt,
        BodyTarget::Object {
            zone: TargetZone::Battlefield,
            ..
        }
    ) {
        return Ok(None);
    }
    acc.register_target(bt, tc)?;
    ctx.has_object_target = true;
    *subj_slot = v2::SubjectRef::Anaphora(v2::AnaphoraRef::It);
    Ok(Some(cloned))
}

fn lower_delayed_event_trigger(
    trig_spec: &v2::TriggerSpec,
    force_once: bool,
    default_expiry_override: Option<ResolvedDuration>,
    body: &[v2::Effect],
    explicit_expiry: Option<ResolvedDuration>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let hoisted_spec = hoist_delayed_trigger_target(trig_spec, acc, ctx)?;
    let trig_spec = hoisted_spec.as_ref().unwrap_or(trig_spec);
    let is_target_anaphora = |subj: &v2::SubjectRef| {
        matches!(
            subj,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject
            )
        )
    };
    let bind_target = acc.target_set
        && matches!(
            acc.target,
            BodyTarget::Object {
                zone: TargetZone::Battlefield,
                ..
            } | BodyTarget::AnyTarget(_)
        )
        && !trig_spec.events.is_empty()
        && trig_spec.events.iter().all(|ev| match ev {
            v2::TriggerEvent::ZoneChange { subject, .. }
            | v2::TriggerEvent::Dies { subject }
            | v2::TriggerEvent::PermanentSacrificed { subject, .. }
            | v2::TriggerEvent::BecomesTarget { subject, .. }
            | v2::TriggerEvent::CounterPlaced { subject, .. }
            | v2::TriggerEvent::CounterEvent { subject, .. }
            | v2::TriggerEvent::LastCounterRemoved { subject, .. }
            | v2::TriggerEvent::Blocks { subject, .. }
            | v2::TriggerEvent::BecomesBlocked { subject, .. }
            | v2::TriggerEvent::DealtDamage { subject, .. }
            | v2::TriggerEvent::BecomesAttached { subject, .. }
            | v2::TriggerEvent::SubjectState { subject, .. }
            | v2::TriggerEvent::LoseControl { subject, .. } => is_target_anaphora(subject),
            v2::TriggerEvent::Attacks {
                subject: Some(subject),
                ..
            } => is_target_anaphora(subject),
            v2::TriggerEvent::DealsDamage { source, target, .. } => {
                source.as_ref().is_some_and(is_target_anaphora)
                    || target.as_ref().is_some_and(is_target_anaphora)
            }
            _ => false,
        });
    let tagged_antecedent = if !bind_target && body_uses_object_anaphora(body) {
        outer_antecedent_query_for_delayed(acc, ctx)
    } else {
        None
    };
    let prev_in_trig = ctx.in_trigger;
    let prev_is_spell_cast = ctx.trigger_is_spell_cast;
    let prev_has_obj_target = ctx.has_object_target;
    let prev_tag = ctx.delayed_tag_key.clone();
    let prev_last_moved = ctx.last_moved_binding;
    if let Some((outer_query, outer_zone)) = tagged_antecedent {
        let tag_slot = ctx.alloc_binding()?;
        let tag_key = TagKey::Label(format!("v2:delayed:{}", tag_slot.0));
        acc.push(Instruction::SetObjectTag {
            query: Box::new(ObjectQuery::Tagged {
                key: tag_key.clone(),
                value: Some(TagValue::Unit),
                zone: None,
                filter: None,
            }),
            key: tag_key.clone(),
            value: None,
        });
        acc.push(Instruction::SetObjectTag {
            query: Box::new(outer_query),
            key: tag_key.clone(),
            value: Some(TagValue::Unit),
        });
        ctx.delayed_tag_key = Some((tag_key, outer_zone));
        ctx.has_object_target = false;
        ctx.last_moved_binding = None;
    }
    ctx.in_trigger = true;
    if bind_target {
        ctx.has_object_target = false;
    }
    ctx.trigger_is_spell_cast = !trig_spec.events.is_empty()
        && trig_spec
            .events
            .iter()
            .all(|ev| matches!(ev, v2::TriggerEvent::SpellCast { .. }));
    let lowered = trigger::lower_trigger_events(trig_spec, ctx);
    let sub_body_res = lower_effect_body(body, ctx);
    ctx.in_trigger = prev_in_trig;
    ctx.trigger_is_spell_cast = prev_is_spell_cast;
    ctx.has_object_target = prev_has_obj_target;
    ctx.delayed_tag_key = prev_tag;
    ctx.last_moved_binding = prev_last_moved;

    let (mut specs, _grouping, intervening) = lowered?;
    let sub_body = sub_body_res?;
    if let Some(cond) = intervening {
        let cond_expr = EngineConditionExpr::Compare {
            left: Box::new(cond.left),
            op: cond.comparison,
            right: Box::new(cond.right),
        };
        for spec in &mut specs {
            *spec = spec.clone().only_if_rechecked(cond_expr.clone());
        }
    }
    if specs.is_empty() {
        return Err(LoweringError::Unsupported("v2:delayed-event-trigger-empty"));
    }
    let is_lose_control = !trig_spec.events.is_empty()
        && trig_spec
            .events
            .iter()
            .all(|ev| matches!(ev, v2::TriggerEvent::LoseControl { .. }));
    let expires = explicit_expiry.unwrap_or_else(|| {
        default_expiry_override.unwrap_or(if is_lose_control {
            ResolvedDuration::NoStatedDuration
        } else {
            ResolvedDuration::UntilEndOfTurn
        })
    });
    for spec in specs {
        acc.push(Instruction::ScheduleDelayedEventTrigger {
            trigger: Box::new(spec),
            body: Box::new(sub_body.clone()),
            expires: expires.clone(),
            once: force_once || is_lose_control,
            bind_target,
        });
    }
    Ok(())
}

/// Whether `eff` is a one-shot action that, when wrapped in `ScopedDuration(UntilEndOfCombat)`,
/// represents an "at end of combat" delayed triggered ability (e.g. Clockwork Dragon, Teferi's Veil,
/// Wicker Warcrawler, Ultra Magnus, Fickle Efreet).
fn is_one_shot_end_of_combat_effect(eff: &v2::Effect) -> bool {
    match eff {
        v2::Effect::MutateObject {
            mutation,
            duration: v2::Duration::Instant | v2::Duration::Permanent,
            ..
        } => matches!(
            mutation,
            v2::ObjectMutation::PutCounters { .. }
                | v2::ObjectMutation::RemoveCounters { .. }
                | v2::ObjectMutation::AddChosenCounter
                | v2::ObjectMutation::RemoveChosenCounter
                | v2::ObjectMutation::StateAction(
                    v2::ObjectStateAction::PhaseOut
                        | v2::ObjectStateAction::Transform
                        | v2::ObjectStateAction::TurnFaceUp
                        | v2::ObjectStateAction::TurnFaceDown
                )
        ),
        v2::Effect::MutatePlayer {
            mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::FlipCoin),
            duration: v2::Duration::Instant | v2::Duration::Permanent,
            ..
        } => true,
        _ => false,
    }
}

fn lower_scoped_duration(
    outer_duration: &v2::Duration,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if body.is_empty() {
        return Err(LoweringError::Unsupported("v2:scoped-duration-empty"));
    }
    if body.len() > 1 {
        let mut idx = 0;
        while idx < body.len() {
            if is_face_down_exile_look_at_for_you(&body[idx])
                && instructions_end_with_face_down_exile_for_controller(&acc.instructions)
                && (is_while_exiled_duration(outer_duration)
                    || body
                        .get(idx + 1)
                        .is_some_and(|next| extract_grant_play_permission(next).is_some()))
            {
                idx += 1;
                continue;
            }
            if let Some((player, cast_only, subject, free, inner_dur)) =
                extract_grant_play_permission(&body[idx])
                && body.get(idx + 1).is_some_and(is_spend_mana_as_any_type)
            {
                let effective = effective_grant_play_duration(outer_duration, inner_dur)?;
                lower_scoped_grant_play_permission(
                    player, cast_only, subject, free, true, effective, acc, ctx,
                )?;
                idx += 2;
                continue;
            }
            if matches!(
                &body[idx],
                v2::Effect::CopyObject { .. }
                    | v2::Effect::Optional { .. }
                    | v2::Effect::DelayedTrigger { .. }
                    | v2::Effect::BranchCondition { .. }
                    | v2::Effect::IfPrevious { .. }
                    | v2::Effect::ForEach { .. }
            ) && body
                .get(idx + 1)
                .is_some_and(|next| extract_copy_retarget_player(next).is_some())
            {
                let prev_len = acc.instructions.len();
                let wrapped = v2::Effect::ScopedDuration {
                    duration: outer_duration.clone(),
                    body: vec![body[idx].clone()],
                };
                lower_step_with_target_dispatch(&wrapped, acc, ctx)?;
                if is_copy_retarget_followup_matching(
                    &body[idx + 1],
                    &body[idx],
                    &acc.instructions[prev_len..],
                ) {
                    idx += 2;
                    continue;
                }
                idx += 1;
                continue;
            }
            let wrapped = v2::Effect::ScopedDuration {
                duration: outer_duration.clone(),
                body: vec![body[idx].clone()],
            };
            lower_step_with_target_dispatch(&wrapped, acc, ctx)?;
            idx += 1;
        }
        return Ok(());
    }
    for eff in body {
        if is_face_down_exile_look_at_for_you(eff)
            && is_while_exiled_duration(outer_duration)
            && instructions_end_with_face_down_exile_for_controller(&acc.instructions)
        {
            continue;
        }
        if try_lower_scoped_library_top_look(eff, outer_duration, acc, ctx)? {
            continue;
        }
        if *outer_duration == v2::Duration::UntilEndOfCombat
            && is_one_shot_end_of_combat_effect(eff)
        {
            lower_delayed_trigger(
                &v2::DelayedTriggerKind::Step {
                    step: ast::TurnStepAst::EndOfCombat,
                    owner: v2::StepOwner::Next,
                },
                std::slice::from_ref(eff),
                None,
                acc,
                ctx,
            )?;
            continue;
        }
        match eff {
            v2::Effect::MutateObject {
                subject,
                mutation: obj_mut,
                duration: inner_dur,
            } => {
                let effective = merge_scoped_duration(outer_duration, inner_dur)?;
                if try_lower_player_object_mutation(subject, obj_mut, effective, acc, ctx)? {
                    continue;
                }
                if let Some(normalized) = normalize_double_pt_mutation(subject, obj_mut) {
                    lower_object_mutation_clean_grant_ctx(
                        subject,
                        &normalized,
                        effective,
                        acc,
                        ctx,
                    )?;
                } else {
                    lower_object_mutation_clean_grant_ctx(subject, obj_mut, effective, acc, ctx)?;
                }
            }
            v2::Effect::MutatePlayer {
                player,
                mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::KeepManaAcrossSteps),
                duration: inner_dur,
            } => {
                let effective = merge_scoped_duration(outer_duration, inner_dur)?;
                if matches!(
                    effective,
                    v2::Duration::UntilEndOfTurn | v2::Duration::UntilEndOfCombat
                ) && wrap_recent_add_mana_retained(
                    *player,
                    *effective == v2::Duration::UntilEndOfCombat,
                    acc,
                    ctx,
                )? {
                    // Retroactively upgraded the preceding `AddMana` in this body to
                    // `RetainedUntilCleanup` or `RetainedUntilEndOfCombat`.
                } else {
                    return Err(LoweringError::Unsupported(
                        "v2:player-action-keep-mana-across-steps",
                    ));
                }
            }
            v2::Effect::MutatePlayer {
                player,
                mutation:
                    v2::PlayerMutation::GrantPlayPermission {
                        cast_only,
                        subject,
                        free,
                    },
                duration: inner_dur,
            } => {
                let effective = effective_grant_play_duration(outer_duration, inner_dur)?;
                lower_scoped_grant_play_permission(
                    *player, *cast_only, subject, *free, false, effective, acc, ctx,
                )?;
            }
            v2::Effect::MutatePlayer {
                player,
                mutation: player_mut,
                duration: inner_dur,
            } => {
                let effective = merge_scoped_duration(outer_duration, inner_dur)?;
                mutation::lower_player_mutation(*player, player_mut, effective, acc, ctx)?;
            }
            v2::Effect::ApplyContinuous {
                effect,
                duration: inner_dur,
            } => {
                let effective = merge_scoped_duration(outer_duration, inner_dur)?;
                if *effective == v2::Duration::Instant
                    && try_lower_instant_zone_cast_permission(effect, acc, ctx)?
                {
                    continue;
                }
                let dur = atoms::lower_duration_with_ctx(effective, ctx)?;
                if try_lower_temp_library_top_play(effect, dur.clone(), acc, ctx)? {
                    continue;
                }
                static_ability::lower_temporary_static(effect, dur, acc, ctx)?;
            }
            v2::Effect::ApplyReplacement {
                replacement: repl,
                duration: inner_dur,
            } => {
                let effective = merge_scoped_duration(outer_duration, inner_dur)?;
                let dur = atoms::lower_duration_with_ctx(effective, ctx)?;
                let prev_len = acc.instructions.len();
                replacement::lower_temporary_replacement(repl, dur, acc, ctx)?;
                rewrite_last_moved_exile_replacement(repl, acc, prev_len, ctx)?;
            }
            v2::Effect::PreventDamage {
                amount,
                combat_only,
                source,
                target,
                duration: inner_dur,
            } => {
                let effective = merge_scoped_duration(outer_duration, inner_dur)?;
                lower_prevent_damage(
                    amount.as_ref(),
                    *combat_only,
                    source.as_ref(),
                    target.as_ref(),
                    effective,
                    acc,
                    ctx,
                )?;
            }
            v2::Effect::DelayedTrigger {
                trigger: dt,
                body: inner_body,
            } => {
                let dur = atoms::lower_duration_with_ctx(outer_duration, ctx)?;
                lower_delayed_trigger(dt, inner_body, Some(dur), acc, ctx)?;
            }
            v2::Effect::ZoneOp {
                actor,
                op:
                    v2::ZoneOpKind::Exile {
                        face_down,
                        counters: None,
                    },
                subject,
                from,
                to,
                modifiers,
                except,
                count,
            } if *outer_duration == v2::Duration::UntilSourceLeaves => {
                zone_op::lower_exile_until_source_leaves(
                    *actor,
                    *face_down,
                    subject,
                    from,
                    to.as_ref(),
                    modifiers,
                    except.as_deref(),
                    count.as_ref(),
                    acc,
                    ctx,
                )?;
            }
            v2::Effect::ZoneOp {
                actor,
                op:
                    op @ (v2::ZoneOpKind::Destroy { .. }
                    | v2::ZoneOpKind::Exile { counters: None, .. }
                    | v2::ZoneOpKind::Sacrifice
                    | v2::ZoneOpKind::Move),
                subject,
                from,
                to,
                modifiers,
                except,
                count: None,
            } if *outer_duration == v2::Duration::UntilEndOfCombat => {
                lower_delayed_end_of_combat_zone_op(
                    *actor,
                    op,
                    subject,
                    from,
                    to.as_ref(),
                    modifiers,
                    except.as_deref(),
                    acc,
                    ctx,
                )?;
            }
            v2::Effect::PromptChoice { chooser, kind } => match kind {
                v2::ChoiceKind::ChooseBranch(branches)
                    if !branches.is_empty() && branches.iter().all(|b| !b.is_empty()) =>
                {
                    let wrapped = branches
                        .iter()
                        .map(|b| {
                            vec![v2::Effect::ScopedDuration {
                                duration: outer_duration.clone(),
                                body: b.clone(),
                            }]
                        })
                        .collect();
                    lower_prompt_choice(
                        *chooser,
                        &v2::ChoiceKind::ChooseBranch(wrapped),
                        acc,
                        ctx,
                    )?;
                }
                v2::ChoiceKind::VillainousChoice { options }
                    if !options.is_empty() && options.iter().all(|b| !b.is_empty()) =>
                {
                    let wrapped = options
                        .iter()
                        .map(|b| {
                            vec![v2::Effect::ScopedDuration {
                                duration: outer_duration.clone(),
                                body: b.clone(),
                            }]
                        })
                        .collect();
                    lower_prompt_choice(
                        *chooser,
                        &v2::ChoiceKind::VillainousChoice { options: wrapped },
                        acc,
                        ctx,
                    )?;
                }
                v2::ChoiceKind::Modal { count, modes }
                    if !modes.is_empty() && modes.iter().all(|m| !m.body.is_empty()) =>
                {
                    let wrapped = modes
                        .iter()
                        .map(|m| v2::ModalMode {
                            body: vec![v2::Effect::ScopedDuration {
                                duration: outer_duration.clone(),
                                body: m.body.clone(),
                            }],
                        })
                        .collect();
                    lower_prompt_choice(
                        *chooser,
                        &v2::ChoiceKind::Modal {
                            count: *count,
                            modes: wrapped,
                        },
                        acc,
                        ctx,
                    )?;
                }
                v2::ChoiceKind::ChooseKeywordAndGrant {
                    subject,
                    keywords,
                    duration: inner_dur,
                } => {
                    let effective = merge_scoped_duration(outer_duration, inner_dur)?;
                    lower_prompt_choice(
                        *chooser,
                        &v2::ChoiceKind::ChooseKeywordAndGrant {
                            subject: subject.clone(),
                            keywords: keywords.clone(),
                            duration: effective.clone(),
                        },
                        acc,
                        ctx,
                    )?;
                }
                v2::ChoiceKind::ChooseObject(_) | v2::ChoiceKind::ChooseCharacteristic(_)
                    if matches!(
                        outer_duration,
                        v2::Duration::UntilEndOfTurn
                            | v2::Duration::UntilEndOfCombat
                            | v2::Duration::UntilYourNextTurn
                            | v2::Duration::UntilEndOfNextTurn
                            | v2::Duration::UntilYourNextEndStep
                            | v2::Duration::UntilYourNextUpkeep
                    ) =>
                {
                    lower_prompt_choice(*chooser, kind, acc, ctx)?;
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:scoped-duration-inner-unsupported",
                    ));
                }
            },
            v2::Effect::Unless {
                body: unless_body,
                payer: _,
                cost: Some(cost),
                condition: None,
            } if try_lower_scoped_combat_tax(outer_duration, unless_body, cost, acc, ctx)? => {}
            v2::Effect::BranchCondition {
                condition: cond,
                then_body,
                else_body,
            } => {
                let wrapped_then = if then_body.is_empty() {
                    Vec::new()
                } else {
                    vec![v2::Effect::ScopedDuration {
                        duration: outer_duration.clone(),
                        body: then_body.clone(),
                    }]
                };
                let wrapped_else = if else_body.is_empty() {
                    Vec::new()
                } else {
                    vec![v2::Effect::ScopedDuration {
                        duration: outer_duration.clone(),
                        body: else_body.clone(),
                    }]
                };
                lower_branch_condition(cond, &wrapped_then, &wrapped_else, acc, ctx)?;
            }
            v2::Effect::Optional {
                actor,
                body: inner_body,
            } => {
                if let Some((player, cast_only, subject, free, inner_dur)) =
                    extract_grant_play_permission(eff)
                {
                    let effective = effective_grant_play_duration(outer_duration, inner_dur)?;
                    lower_scoped_grant_play_permission(
                        player, cast_only, subject, free, false, effective, acc, ctx,
                    )?;
                    continue;
                }
                if *actor == v2::PlayerRef::You
                    && let [
                        v2::Effect::ApplyContinuous {
                            effect,
                            duration: inner_dur,
                        },
                    ] = inner_body.as_slice()
                    && is_temp_library_top_play_candidate(effect)
                {
                    let effective = merge_scoped_duration(outer_duration, inner_dur)?;
                    let dur = atoms::lower_duration_with_ctx(effective, ctx)?;
                    if try_lower_temp_library_top_play(effect, dur, acc, ctx)? {
                        continue;
                    }
                }
                let wrapped = vec![v2::Effect::ScopedDuration {
                    duration: outer_duration.clone(),
                    body: inner_body.clone(),
                }];
                lower_optional(*actor, &wrapped, acc, ctx)?;
            }
            v2::Effect::ForEach {
                over,
                body: inner_body,
            } => {
                let wrapped = vec![v2::Effect::ScopedDuration {
                    duration: outer_duration.clone(),
                    body: inner_body.clone(),
                }];
                lower_for_each(over, &wrapped, acc, ctx)?;
            }
            v2::Effect::BindVariable {
                var,
                expr,
                body: inner_body,
            } => {
                let wrapped = vec![v2::Effect::ScopedDuration {
                    duration: outer_duration.clone(),
                    body: inner_body.clone(),
                }];
                lower_bind_variable(*var, expr, &wrapped, acc, ctx)?;
            }
            v2::Effect::StartingWith {
                player,
                body: inner_body,
            } => {
                let wrapped = vec![v2::Effect::ScopedDuration {
                    duration: outer_duration.clone(),
                    body: inner_body.clone(),
                }];
                lower_starting_with(*player, &wrapped, acc, ctx)?;
            }
            v2::Effect::IfPrevious {
                succeeded,
                body: inner_body,
            } => {
                let wrapped = vec![v2::Effect::ScopedDuration {
                    duration: outer_duration.clone(),
                    body: inner_body.clone(),
                }];
                lower_if_previous(*succeeded, &wrapped, acc, ctx)?;
            }
            v2::Effect::ReflexiveTrigger(inner_body) => {
                let wrapped = vec![v2::Effect::ScopedDuration {
                    duration: outer_duration.clone(),
                    body: inner_body.clone(),
                }];
                lower_reflexive_trigger(&wrapped, acc, ctx)?;
            }
            v2::Effect::ScopedDuration {
                duration: inner_dur,
                body: inner_body,
            } => {
                let effective = merge_scoped_duration(outer_duration, inner_dur)?;
                lower_scoped_duration(effective, inner_body, acc, ctx)?;
            }
            v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::Exile { counters: None, .. },
                ..
            } if matches!(
                outer_duration,
                v2::Duration::ForAsLongAs(cond)
                    if matches!(
                        cond.as_ref(),
                        v2::ConditionExpr::Not(inner)
                            if matches!(
                                inner.as_ref(),
                                v2::ConditionExpr::PlayerCheck {
                                    player: v2::PlayerRef::AnyOpponent | v2::PlayerRef::EachOpponent,
                                    kind: v2::PlayerConditionKind::IsMonarch,
                                }
                            )
                    )
            ) =>
            {
                let before_len = acc.instructions.len();
                lower_one_effect(eff, acc, ctx)?;
                let mut attached = false;
                for ins in &mut acc.instructions[before_len..] {
                    if let Instruction::ZoneOp(spec) = ins
                        && let EngineZoneDest::Exile { delayed_return, .. } = &mut spec.destination
                        && delayed_return.is_none()
                    {
                        *delayed_return = Some(
                            spellwake_engine::program::DelayedReturnTiming::UntilOpponentBecomesMonarch,
                        );
                        attached = true;
                    }
                }
                if !attached {
                    return Err(LoweringError::Unsupported(
                        "v2:scoped-duration-inner-unsupported",
                    ));
                }
            }
            v2::Effect::ZoneOp {
                op:
                    v2::ZoneOpKind::LookTop { .. }
                    | v2::ZoneOpKind::Draw
                    | v2::ZoneOpKind::Move
                    | v2::ZoneOpKind::Shuffle
                    | v2::ZoneOpKind::SearchLibrary { .. }
                    | v2::ZoneOpKind::Reveal
                    | v2::ZoneOpKind::Mill
                    | v2::ZoneOpKind::Discard { .. },
                ..
            } if matches!(
                outer_duration,
                v2::Duration::UntilEndOfTurn
                    | v2::Duration::UntilEndOfCombat
                    | v2::Duration::UntilYourNextTurn
                    | v2::Duration::UntilEndOfNextTurn
                    | v2::Duration::UntilYourNextEndStep
                    | v2::Duration::UntilYourNextUpkeep
            ) =>
            {
                lower_one_effect(eff, acc, ctx)?;
            }
            _ => {
                return Err(LoweringError::Unsupported(
                    "v2:scoped-duration-inner-unsupported",
                ));
            }
        }
    }
    Ok(())
}

fn extract_grant_play_permission(
    eff: &v2::Effect,
) -> Option<(v2::PlayerRef, bool, &v2::SubjectRef, bool, &v2::Duration)> {
    match eff {
        v2::Effect::MutatePlayer {
            player,
            mutation:
                v2::PlayerMutation::GrantPlayPermission {
                    cast_only,
                    subject,
                    free,
                },
            duration,
        } => Some((*player, *cast_only, subject.as_ref(), *free, duration)),
        v2::Effect::Optional { actor, body } => {
            if let [
                v2::Effect::MutatePlayer {
                    player,
                    mutation:
                        v2::PlayerMutation::GrantPlayPermission {
                            cast_only,
                            subject,
                            free,
                        },
                    duration,
                },
            ] = body.as_slice()
                && actor == player
            {
                Some((*player, *cast_only, subject.as_ref(), *free, duration))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn is_while_exiled_duration(dur: &v2::Duration) -> bool {
    matches!(dur, v2::Duration::ForAsLongAsExiled)
        || matches!(
            dur,
            v2::Duration::ForAsLongAs(cond)
                if matches!(
                    cond.as_ref(),
                    v2::ConditionExpr::SubjectCheck {
                        kind: v2::SubjectConditionKind::RemainsExiled,
                        ..
                    } | v2::ConditionExpr::InZone {
                        zone: v2::ZoneRef {
                            zone: v2::ZoneKind::Exile,
                            ..
                        },
                        ..
                    }
                )
        )
}

fn is_face_down_exile_look_at_for_you(eff: &v2::Effect) -> bool {
    match eff {
        v2::Effect::ZoneOp {
            actor: v2::PlayerRef::You,
            op: v2::ZoneOpKind::LookAt,
            subject:
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                    | v2::AnaphoraRef::Them
                    | v2::AnaphoraRef::ThatCard
                    | v2::AnaphoraRef::ThoseCards
                    | v2::AnaphoraRef::TheExiledCard
                    | v2::AnaphoraRef::ExiledObject,
                ),
            from,
            to: None,
            modifiers,
            except: None,
            count: None,
        } => from.is_empty() && is_empty_entry_modifiers(modifiers),
        v2::Effect::Optional {
            actor: v2::PlayerRef::You,
            body,
        } if body.len() == 1 => is_face_down_exile_look_at_for_you(&body[0]),
        _ => false,
    }
}

fn instructions_end_with_face_down_exile_for_controller(instructions: &[Instruction]) -> bool {
    for ins in instructions.iter().rev() {
        match ins {
            Instruction::ZoneOp(spec) => {
                if matches!(
                    &spec.destination,
                    EngineZoneDest::Exile {
                        face_down: true,
                        viewer: Some(PlayerSelector::Resolving(ResolvingPlayer::Controller)),
                        ..
                    }
                ) {
                    return true;
                }
                if matches!(&spec.destination, EngineZoneDest::None) {
                    continue;
                }
                return false;
            }
            Instruction::ForEachPlayerQuery { body, .. } | Instruction::ForEach { body, .. } => {
                return instructions_end_with_face_down_exile_for_controller(&body.instructions);
            }
            Instruction::RepeatLoop(spec) => {
                return instructions_end_with_face_down_exile_for_controller(
                    &spec.body.instructions,
                );
            }
            Instruction::BindEnv { .. }
            | Instruction::BranchCondition { .. }
            | Instruction::OptionalSequence { .. } => continue,
            Instruction::ApplyContinuous(spec)
                if matches!(&spec.payload, ContinuousPayload::PlayPermission { .. }) =>
            {
                continue;
            }
            _ => return false,
        }
    }
    false
}

// Parameters mirror `mutation::lower_grant_play_permission` for scoped duration lowering.
#[allow(clippy::too_many_arguments)]
fn lower_scoped_grant_play_permission(
    player: v2::PlayerRef,
    cast_only: bool,
    subject: &v2::SubjectRef,
    free: bool,
    any_color: bool,
    effective: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if let Some(slot) = ctx.last_moved_binding
        && let v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) = subject
        && f.zones.is_empty()
        && (f.any_spell || f.any_card || f.any_permanent)
        && (is_while_exiled_duration(effective)
            || instructions_end_with_face_down_exile_for_controller(&acc.instructions))
    {
        let mut cleaned = (**f).clone();
        cleaned.predicates.retain(|p| {
            !matches!(
                p,
                v2::FilterPredicate::AmongPriorCards
                    | v2::FilterPredicate::AffectedByPriorAction(
                        v2::PriorActionKind::ExiledThisWay
                    )
            )
        });
        register_filter_player_targets(&cleaned, acc, ctx)?;
        let ef = filter::lower_object_filter(&cleaned, ctx)?;
        let query = if ef == EngineObjectFilter::any() {
            ObjectQuery::Bound(slot)
        } else {
            ObjectQuery::BoundFiltered {
                binding: slot,
                filter: Box::new(ef),
            }
        };
        let ps = atoms::lower_player_ref(player, acc, ctx)?;
        let impulse = atoms::lower_impulse_duration(effective)?;
        acc.push(Instruction::ApplyContinuous(Box::new(
            ApplyContinuousSpec::impulse_play_permission(
                query, ps, impulse, cast_only, free, any_color,
            ),
        )));
        return Ok(());
    }
    mutation::lower_grant_play_permission(
        player, cast_only, subject, free, any_color, effective, acc, ctx,
    )
}

fn try_lower_face_down_look_and_play(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    if !instructions_end_with_face_down_exile_for_controller(&acc.instructions) {
        return Ok(None);
    }
    let v2::Effect::Optional {
        actor: v2::PlayerRef::You,
        body,
    } = &effects[i]
    else {
        return Ok(None);
    };
    if body.len() < 2 || body.len() > 3 {
        return Ok(None);
    }
    let v2::Effect::ScopedDuration {
        duration: look_dur,
        body: look_body,
    } = &body[0]
    else {
        return Ok(None);
    };
    if look_body.len() != 1 || !is_face_down_exile_look_at_for_you(&look_body[0]) {
        return Ok(None);
    }
    let Some((v2::PlayerRef::You, cast_only, subject, free, play_dur)) =
        extract_grant_play_permission(&body[1])
    else {
        return Ok(None);
    };
    if !is_while_exiled_duration(look_dur) && look_dur != play_dur {
        return Ok(None);
    }
    let (any_color, consume_next) = if body.len() == 3 {
        if !is_spend_mana_as_any_type(&body[2]) {
            return Ok(None);
        }
        (true, false)
    } else if effects.get(i + 1).is_some_and(is_spend_mana_as_any_type) {
        (true, true)
    } else {
        (false, false)
    };
    lower_scoped_grant_play_permission(
        v2::PlayerRef::You,
        cast_only,
        subject,
        free,
        any_color,
        play_dur,
        acc,
        ctx,
    )?;
    Ok(Some(if consume_next { i + 2 } else { i + 1 }))
}

fn try_fuse_enters_tapped_followup(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    let Some(v2::Effect::ApplyReplacement {
        replacement,
        duration: v2::Duration::Instant,
    }) = effects.get(i + 1)
    else {
        return Ok(None);
    };
    if !matches!(
        replacement.as_ref(),
        v2::Replacement::EntersTapped { unless: None }
    ) {
        return Ok(None);
    }
    let fused = match &effects[i] {
        v2::Effect::CreateToken {
            controller,
            count,
            spec,
            modifiers,
        } if !modifiers.tapped => {
            let mut next_mods = modifiers.clone();
            next_mods.tapped = true;
            v2::Effect::CreateToken {
                controller: *controller,
                count: count.clone(),
                spec: spec.clone(),
                modifiers: next_mods,
            }
        }
        v2::Effect::ZoneOp {
            actor,
            op: op @ (v2::ZoneOpKind::Move | v2::ZoneOpKind::SearchLibrary { .. }),
            subject,
            from,
            to: Some(dest),
            modifiers,
            except,
            count,
        } if dest.zone == v2::ZoneKind::Battlefield && !modifiers.tapped => {
            let mut next_mods = modifiers.clone();
            next_mods.tapped = true;
            v2::Effect::ZoneOp {
                actor: *actor,
                op: op.clone(),
                subject: subject.clone(),
                from: from.clone(),
                to: Some(dest.clone()),
                modifiers: next_mods,
                except: except.clone(),
                count: count.clone(),
            }
        }
        v2::Effect::DelayedTrigger { trigger, body } => {
            let mut next_body = body.clone();
            let Some(v2::Effect::ZoneOp {
                op: v2::ZoneOpKind::Move,
                to: Some(dest),
                modifiers,
                ..
            }) = next_body.last_mut()
            else {
                return Ok(None);
            };
            if dest.zone != v2::ZoneKind::Battlefield || modifiers.tapped {
                return Ok(None);
            }
            modifiers.tapped = true;
            v2::Effect::DelayedTrigger {
                trigger: trigger.clone(),
                body: next_body,
            }
        }
        _ => return Ok(None),
    };
    lower_step_with_target_dispatch(&fused, acc, ctx)?;
    Ok(Some(i + 2))
}

fn try_lower_scoped_library_top_look(
    eff: &v2::Effect,
    outer_duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    let inner = match eff {
        v2::Effect::Optional {
            actor: v2::PlayerRef::You,
            body,
        } if body.len() == 1 => &body[0],
        other => other,
    };
    let v2::Effect::ZoneOp {
        actor: v2::PlayerRef::You,
        op: v2::ZoneOpKind::LookTop { reveal: false },
        subject: v2::SubjectRef::Player(v2::PlayerRef::You),
        from,
        to: None,
        modifiers,
        except: None,
        count,
    } = inner
    else {
        return Ok(false);
    };
    if !is_empty_entry_modifiers(modifiers) {
        return Ok(false);
    }
    let [
        v2::ZoneRef {
            zone: v2::ZoneKind::Library,
            owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
        },
    ] = from.as_slice()
    else {
        return Ok(false);
    };
    let count_is_one = count.as_ref().is_none_or(|cs| {
        !cs.up_to && !cs.any_number && value::lower_value_const(&cs.count) == Some(1)
    });
    if !count_is_one {
        return Ok(false);
    }
    let dur = atoms::lower_duration_with_ctx(outer_duration, ctx)?;
    acc.push(Instruction::ApplyContinuous(Box::new(
        ApplyContinuousSpec::temporary_rule(
            TemporaryRuleKind::temporary_static(StaticContinuousAbility::CastPermission {
                id: ctx.alloc_static_id(),
                permission: CastPermissionRule::SeeLibraryTop { public: false },
            }),
            dur,
        ),
    )));
    Ok(true)
}

fn is_temp_library_top_play_candidate(effect: &v2::StaticAbility) -> bool {
    matches!(
        effect,
        v2::StaticAbility::ZoneCastPermission {
            player: v2::PlayerRef::You,
            zone: Some(v2::ZoneRef {
                zone: v2::ZoneKind::Library,
                owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
            }),
            mode: v2::CastPermissionMode::PlayFromZone { top_only: true, .. },
            condition: None,
            ..
        }
    )
}

fn is_unconstrained_top_library_filter(f: &v2::ObjectFilter) -> bool {
    f.all_types.is_empty()
        && f.any_types.is_empty()
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.controller.is_none()
        && f.owner.is_none()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.is_empty()
        && f.predicates.is_empty()
        && !f.any_permanent
        && !f.is_ability
}

fn try_lower_temp_library_top_play(
    effect: &v2::StaticAbility,
    dur: ResolvedDuration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    let v2::StaticAbility::ZoneCastPermission {
        player: v2::PlayerRef::You,
        filter,
        subject,
        zone:
            Some(v2::ZoneRef {
                zone: v2::ZoneKind::Library,
                owner: v2::ZoneOwner::You | v2::ZoneOwner::Default,
            }),
        mode:
            v2::CastPermissionMode::PlayFromZone {
                top_only: true,
                lands,
                spells,
            },
        condition: None,
    } = effect
    else {
        return Ok(false);
    };
    if !*lands && !*spells {
        return Ok(false);
    }
    let raw_filter: Option<&v2::ObjectFilter> = match (filter, subject) {
        (None, None) => None,
        (Some(f), None) => Some(f),
        (
            None,
            Some(v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f)),
        ) => Some(f.as_ref()),
        _ => return Ok(false),
    };
    let permission = match raw_filter {
        None => {
            let matching = match (*lands, *spells) {
                (true, true) => LibraryTopPermission::All,
                (true, false) => LibraryTopPermission::Land,
                (false, true) => LibraryTopPermission::Nonland,
                (false, false) => return Ok(false),
            };
            CastPermissionRule::PlayLibraryTop(matching)
        }
        Some(f) => {
            if !f.zones.iter().all(|z| {
                z.zone == v2::ZoneKind::Library
                    && matches!(z.owner, v2::ZoneOwner::You | v2::ZoneOwner::Default)
            }) {
                return Ok(false);
            }
            let mut cleaned = f.clone();
            cleaned.zones.clear();
            if is_unconstrained_top_library_filter(&cleaned) {
                let matching = match (*lands, *spells) {
                    (true, true) => LibraryTopPermission::All,
                    (true, false) => LibraryTopPermission::Land,
                    (false, true) => LibraryTopPermission::Nonland,
                    (false, false) => return Ok(false),
                };
                CastPermissionRule::PlayLibraryTop(matching)
            } else {
                if *lands && !*spells {
                    if cleaned.any_spell {
                        return Ok(false);
                    }
                    cleaned.all_types = cleaned.all_types.union(ast::CardTypeMask::LAND);
                }
                let ef = filter::lower_object_filter(&cleaned, ctx)?;
                if ef.has_target_player() || ef.uses_target_permanent() {
                    return Ok(false);
                }
                CastPermissionRule::PlayLibraryTopMatching {
                    lands_allowed: *lands,
                    filter: Box::new(ef),
                }
            }
        }
    };
    acc.push(Instruction::ApplyContinuous(Box::new(
        ApplyContinuousSpec::temporary_rule(
            TemporaryRuleKind::temporary_static(StaticContinuousAbility::CastPermission {
                id: ctx.alloc_static_id(),
                permission,
            }),
            dur,
        ),
    )));
    Ok(true)
}

fn merge_scoped_duration<'a>(
    outer: &'a v2::Duration,
    inner: &'a v2::Duration,
) -> LowerResult<&'a v2::Duration> {
    if matches!(inner, v2::Duration::Instant | v2::Duration::Permanent)
        || inner == outer
        || (matches!(
            inner,
            v2::Duration::UntilEndOfTurn | v2::Duration::UntilEndOfCombat
        ) && matches!(
            outer,
            v2::Duration::UntilEndOfCombat
                | v2::Duration::UntilYourNextTurn
                | v2::Duration::UntilYourNextEndStep
                | v2::Duration::UntilYourNextUpkeep
                | v2::Duration::UntilEndOfNextTurn
                | v2::Duration::UntilEndOfPlayersNextTurn(_)
                | v2::Duration::UntilNextTurnOf(_)
                | v2::Duration::UntilPlayersNextEndStep(_)
                | v2::Duration::DuringNextTurnOf(_)
                | v2::Duration::ForAsLongAs(_)
                | v2::Duration::ForAsLongAsExiled
        ))
        || (matches!(outer, v2::Duration::ForAsLongAs(_))
            && matches!(
                inner,
                v2::Duration::UntilYourNextTurn
                    | v2::Duration::UntilYourNextEndStep
                    | v2::Duration::UntilYourNextUpkeep
                    | v2::Duration::UntilEndOfNextTurn
                    | v2::Duration::UntilSourceLeaves
            ))
    {
        Ok(outer)
    } else {
        Err(LoweringError::Unsupported("v2:scoped-duration-conflict"))
    }
}

// Parameters mirror the orthogonal fields of `v2::Effect::ZoneOp` and lowering accumulators.
#[allow(clippy::too_many_arguments)]
fn lower_delayed_end_of_combat_zone_op(
    actor: v2::PlayerRef,
    op: &v2::ZoneOpKind,
    subject: &v2::SubjectRef,
    from: &[v2::ZoneRef],
    to: Option<&v2::ZoneDest>,
    modifiers: &v2::EntryModifiers,
    except: Option<&v2::SubjectRef>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let destination = match op {
        v2::ZoneOpKind::Destroy { can_regenerate } => {
            if !is_empty_entry_modifiers(modifiers) {
                return Err(LoweringError::Unsupported("v2:destroy-with-modifiers"));
            }
            if let Some(dest) = to
                && dest.zone != v2::ZoneKind::Graveyard
            {
                return Err(LoweringError::Unsupported("v2:destroy-non-graveyard-dest"));
            }
            EngineZoneDest::Graveyard {
                semantics: GraveyardSemantics::Destroy {
                    allow_regenerate: *can_regenerate,
                },
            }
        }
        v2::ZoneOpKind::Sacrifice => {
            if !is_empty_entry_modifiers(modifiers) {
                return Err(LoweringError::Unsupported("v2:sacrifice-with-modifiers"));
            }
            if let Some(dest) = to
                && dest.zone != v2::ZoneKind::Graveyard
            {
                return Err(LoweringError::Unsupported(
                    "v2:sacrifice-non-graveyard-dest",
                ));
            }
            if !from.is_empty() && from.iter().any(|z| z.zone != v2::ZoneKind::Battlefield) {
                return Err(LoweringError::Unsupported(
                    "v2:sacrifice-non-battlefield-zone",
                ));
            }
            EngineZoneDest::Graveyard {
                semantics: GraveyardSemantics::Sacrifice,
            }
        }
        v2::ZoneOpKind::Exile {
            face_down,
            counters: None,
        } => {
            if modifiers.tapped
                || modifiers.attacking
                || modifiers.transformed
                || modifiers.with_counter.is_some()
                || modifiers.attached_to.is_some()
            {
                return Err(LoweringError::Unsupported("v2:exile-with-modifiers"));
            }
            if let Some(dest) = to
                && dest.zone != v2::ZoneKind::Exile
            {
                return Err(LoweringError::Unsupported("v2:exile-non-exile-dest"));
            }
            let is_face_down = *face_down || modifiers.face_down;
            EngineZoneDest::Exile {
                face_down: is_face_down,
                viewer: is_face_down
                    .then_some(PlayerSelector::Resolving(ResolvingPlayer::Controller)),
                link_to_source: false,
                delayed_return: None,
                link_group: None,
            }
        }
        v2::ZoneOpKind::Move => {
            if !is_empty_entry_modifiers(modifiers) {
                return Err(LoweringError::Unsupported("v2:eoc-move-with-modifiers"));
            }
            let Some(dest) = to else {
                return Err(LoweringError::Unsupported("v2:eoc-move-without-dest"));
            };
            match dest.zone {
                v2::ZoneKind::Hand => EngineZoneDest::Hand,
                v2::ZoneKind::Graveyard => EngineZoneDest::Graveyard {
                    semantics: GraveyardSemantics::Move,
                },
                v2::ZoneKind::Exile => EngineZoneDest::exile(),
                v2::ZoneKind::Library => {
                    let pos = match dest.library_position {
                        Some(v2::LibraryPosition::Top) | None => {
                            spellwake_engine::toolbox::LibraryOrderPos::Top
                        }
                        Some(v2::LibraryPosition::Bottom) => {
                            spellwake_engine::toolbox::LibraryOrderPos::Bottom
                        }
                        _ => {
                            return Err(LoweringError::Unsupported("v2:eoc-move-library-pos"));
                        }
                    };
                    EngineZoneDest::Library { position: pos }
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:scoped-duration-inner-unsupported",
                    ));
                }
            }
        }
        _ => {
            return Err(LoweringError::Unsupported(
                "v2:scoped-duration-inner-unsupported",
            ));
        }
    };

    register_player_ref_target(actor, acc, ctx)?;
    register_subject_filter_player_targets(subject, acc, ctx)?;

    let mut outer_query = if from.is_empty() {
        atoms::lower_subject_to_query(subject, acc, ctx)?
    } else {
        match subject {
            v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Group(f) => {
                let ef = filter::lower_object_filter(f, ctx)?;
                if from.len() == 1 {
                    ObjectQuery::zone(atoms::lower_zone_ref(from[0], acc, ctx)?, ef)
                } else {
                    let mut parts = Vec::with_capacity(from.len());
                    for z in from {
                        parts.push(ObjectQuery::zone(atoms::lower_zone_ref(*z, acc, ctx)?, ef));
                    }
                    ObjectQuery::Union(parts)
                }
            }
            other => atoms::lower_subject_to_query(other, acc, ctx)?,
        }
    };
    if let Some(exc) = except {
        let exc_q = atoms::lower_subject_to_query(exc, acc, ctx)?;
        outer_query = ObjectQuery::difference(outer_query, exc_q);
    }

    let tag_slot = ctx.alloc_binding()?;
    let tag_key = TagKey::Label(format!("v2:eoc:{}", tag_slot.0));
    acc.push(Instruction::SetObjectTag {
        query: Box::new(outer_query),
        key: tag_key.clone(),
        value: Some(TagValue::Unit),
    });

    let tagged_bf = ObjectQuery::Tagged {
        key: tag_key.clone(),
        value: Some(TagValue::Unit),
        zone: Some(QueryZone::Battlefield),
        filter: None,
    };
    let tagged_any = ObjectQuery::Tagged {
        key: tag_key.clone(),
        value: Some(TagValue::Unit),
        zone: None,
        filter: None,
    };
    let delayed_body = ExecutableBody::new(
        BodyTarget::None,
        vec![
            Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(tagged_bf, destination))),
            Instruction::SetObjectTag {
                query: Box::new(tagged_any),
                key: tag_key,
                value: None,
            },
        ],
    );
    acc.push(Instruction::ScheduleDelayedStepTrigger {
        step: spellwake_engine::turn::StepTarget::Exact(Step::EndCombat),
        own_step_only: false,
        step_owner: None,
        skip_current_turn: false,
        body: Box::new(delayed_body),
    });
    Ok(())
}

fn is_unrestricted_prior_moved_filter(f: &v2::ObjectFilter) -> bool {
    let has_moved_pred = f.predicates.iter().any(|p| {
        matches!(
            p,
            v2::FilterPredicate::AffectedByPriorAction(
                v2::PriorActionKind::ExiledThisWay
                    | v2::PriorActionKind::DestroyedThisWay
                    | v2::PriorActionKind::SacrificedThisWay
                    | v2::PriorActionKind::ReturnedThisWay
            )
        )
    });
    if !has_moved_pred || !f.zones.is_empty() {
        return false;
    }
    let only_prior_preds = f.predicates.iter().all(|p| {
        matches!(
            p,
            v2::FilterPredicate::AffectedByPriorAction(
                v2::PriorActionKind::ExiledThisWay
                    | v2::PriorActionKind::DestroyedThisWay
                    | v2::PriorActionKind::SacrificedThisWay
                    | v2::PriorActionKind::ReturnedThisWay
            )
        )
    });
    only_prior_preds
        && f.forbidden_types.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.controller.is_none()
        && f.owner.is_none()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.is_empty()
}

fn try_lower_for_each_moved_controller_tokens(
    obj_filter: &v2::ObjectFilter,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    if !is_unrestricted_prior_moved_filter(obj_filter) {
        return Ok(false);
    }
    let prior_was_zone_move = matches!(
        acc.instructions.last(),
        Some(Instruction::ZoneOp(spec))
            if matches!(
                spec.destination,
                EngineZoneDest::Graveyard { .. }
                    | EngineZoneDest::Exile { .. }
                    | EngineZoneDest::Hand
                    | EngineZoneDest::Library { .. }
            )
    );
    if !prior_was_zone_move {
        return Ok(false);
    }
    let [
        v2::Effect::CreateToken {
            controller: v2::PlayerRef::ItsController | v2::PlayerRef::ThatObjectController,
            count,
            spec,
            modifiers,
        },
    ] = body
    else {
        return Ok(false);
    };
    let mut tmp_acc = BodyAcc::new();
    token::lower_token_creation(
        v2::PlayerRef::You,
        count,
        spec,
        modifiers,
        &mut tmp_acc,
        ctx,
    )?;
    if tmp_acc.target_set || tmp_acc.instructions.is_empty() {
        return Ok(false);
    }
    let all_controller_tokens = tmp_acc.instructions.iter().all(|ins| {
        matches!(
            ins,
            Instruction::CreateTokens { creations }
                if !creations.is_empty()
                    && creations
                        .iter()
                        .all(|c| c.recipients == TokenRecipients::Controller)
        )
    });
    if !all_controller_tokens {
        return Ok(false);
    }
    for ins in &mut tmp_acc.instructions {
        if let Instruction::CreateTokens { creations } = ins {
            for c in creations {
                c.recipients = TokenRecipients::DestroyedPermanentControllers;
            }
        }
    }
    splice_untargeted_instructions(acc, tmp_acc.instructions);
    Ok(true)
}

fn lower_starting_with(
    player: v2::PlayerRef,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if matches!(player, v2::PlayerRef::ActivePlayer | v2::PlayerRef::You) {
        return lower_effects_into(body, acc, ctx);
    }
    Err(LoweringError::Unsupported("v2:effect-starting-with"))
}

fn lower_exchange_control(
    subject: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match subject {
        v2::SubjectRef::Compound(parts) if parts.len() == 2 => {
            if !acc.target_set
                && matches!(parts[0], v2::SubjectRef::TargetObject { .. })
                && matches!(parts[1], v2::SubjectRef::TargetObject { .. })
                && let Ok((bt1, tc1)) = atoms::lower_subject_to_target(&parts[0], ctx)
                && let Ok((bt2, tc2)) = atoms::lower_subject_to_target(&parts[1], ctx)
                && matches!(
                    bt1,
                    BodyTarget::Object {
                        zone: TargetZone::Battlefield,
                        ..
                    }
                )
                && matches!(
                    bt2,
                    BodyTarget::Object {
                        zone: TargetZone::Battlefield,
                        ..
                    }
                )
                && bt1 != bt2
                && matches!(tc1, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1))
                && matches!(tc2, v2::TargetCount::Exact(1) | v2::TargetCount::UpTo(1))
            {
                let mut c1 = BodyAcc::new();
                c1.register_target(bt1, tc1)?;
                c1.push(Instruction::MutateObject(Box::new(
                    MutateObjectSpec::remember_permanent_target(),
                )));
                let mut c2 = BodyAcc::new();
                c2.register_target(bt2, tc2)?;
                c2.push(Instruction::MutateObject(Box::new(
                    MutateObjectSpec::remember_permanent_target(),
                )));
                let b1 = c1.into_body()?;
                let mut b2 = c2.into_body()?;
                if fixed_clause_binds_first_target_controller(&b1)
                    && !(ctx.in_trigger && ctx.trigger_has_participant)
                    && !subject_has_another_target(&parts[1])
                {
                    rewrite_related_player_to_first_target_controller(&mut b2);
                }
                acc.push(Instruction::FixedTargetClause(Box::new(b1)));
                acc.push(Instruction::FixedTargetClause(Box::new(b2)));
                let ok = ctx.alloc_binding()?;
                let mutated = ctx.alloc_binding()?;
                let mut spec = MutateObjectSpec::exchange_control(
                    ObjectQuery::LinkedTarget { index: 0 },
                    ObjectQuery::LinkedTarget { index: 1 },
                );
                spec.bind_mutated = Some(mutated);
                spec.bind_succeeded = Some(ok);
                ctx.last_moved_binding = Some(mutated);
                ctx.last_succeeded_binding = Some(ok);
                acc.push(Instruction::MutateObject(Box::new(spec)));
                return Ok(());
            }
            let first = atoms::lower_subject_to_query(&parts[0], acc, ctx)?;
            let second = atoms::lower_subject_to_query(&parts[1], acc, ctx)?;
            let ok = ctx.alloc_binding()?;
            let mutated = ctx.alloc_binding()?;
            let mut spec = MutateObjectSpec::all(
                first,
                EngineObjectMutation::Control(ControlOp::Exchange {
                    other: Box::new(second),
                }),
            );
            spec.bind_mutated = Some(mutated);
            spec.bind_succeeded = Some(ok);
            ctx.last_moved_binding = Some(mutated);
            ctx.last_succeeded_binding = Some(ok);
            acc.push(Instruction::MutateObject(Box::new(spec)));
            Ok(())
        }
        v2::SubjectRef::TargetObject {
            filter,
            count: v2::TargetCount::Exact(2),
            another,
        } => {
            let mut cleaned = (**filter).clone();
            let mut must_differ_ctrl = false;
            let mut must_share_type = false;
            cleaned.predicates.retain(|pred| match pred {
                v2::FilterPredicate::ControlledByDifferentPlayers => {
                    must_differ_ctrl = true;
                    false
                }
                v2::FilterPredicate::SharesPropertyWith {
                    property: v2::SharedProperty::CardType | v2::SharedProperty::PermanentType,
                    reference,
                    negated: false,
                } if matches!(reference.as_ref(), v2::SubjectRef::SelfObject) => {
                    must_share_type = true;
                    false
                }
                _ => true,
            });
            if (must_differ_ctrl || must_share_type)
                && acc
                    .instructions
                    .iter()
                    .any(|ins| matches!(ins, Instruction::FixedTargetClause(_)))
            {
                return Err(LoweringError::Unsupported(
                    "v2:exchange-control-two-same-targets",
                ));
            }
            let patched = v2::SubjectRef::TargetObject {
                filter: Box::new(cleaned),
                count: v2::TargetCount::Exact(2),
                another: *another,
            };
            let (bt, tc) = atoms::lower_subject_to_target(&patched, ctx)?;
            if !matches!(
                bt,
                BodyTarget::Object {
                    zone: TargetZone::Battlefield,
                    ..
                }
            ) {
                return Err(LoweringError::Unsupported(
                    "v2:exchange-control-two-same-targets",
                ));
            }
            acc.register_target(bt, tc)?;
            sync_ctx_target_flags(acc, ctx);
            record_multi_target_constraints(must_differ_ctrl, must_share_type);
            let ok = ctx.alloc_binding()?;
            let mutated = ctx.alloc_binding()?;
            let mut spec =
                MutateObjectSpec::exchange_control(ObjectQuery::Targets, ObjectQuery::Targets);
            spec.bind_mutated = Some(mutated);
            spec.bind_succeeded = Some(ok);
            ctx.last_moved_binding = Some(mutated);
            ctx.last_succeeded_binding = Some(ok);
            acc.push(Instruction::MutateObject(Box::new(spec)));
            Ok(())
        }
        _ => Err(LoweringError::Unsupported("v2:exchange-control-subject")),
    }
}

fn normalize_double_pt_mutation(
    subject: &v2::SubjectRef,
    obj_mut: &v2::ObjectMutation,
) -> Option<v2::ObjectMutation> {
    let v2::ObjectMutation::ModifyPT {
        power,
        toughness,
        scale: Some(scale_expr),
    } = obj_mut
    else {
        return None;
    };
    let v2::ValueExpr::ObjectStat {
        subject: scale_subj,
        stat,
    } = scale_expr.as_ref()
    else {
        return None;
    };
    if scale_subj.as_ref() != subject {
        return None;
    }
    match (power, toughness, stat) {
        (v2::PtDelta::PlusX, v2::PtDelta::PlusX, ast::StatKind::Power) => {
            Some(v2::ObjectMutation::DoubleStat {
                power: true,
                toughness: true,
            })
        }
        (v2::PtDelta::PlusX, v2::PtDelta::Fixed(0), ast::StatKind::Power) => {
            Some(v2::ObjectMutation::DoubleStat {
                power: true,
                toughness: false,
            })
        }
        (v2::PtDelta::Fixed(0), v2::PtDelta::PlusX, ast::StatKind::Toughness) => {
            Some(v2::ObjectMutation::DoubleStat {
                power: false,
                toughness: true,
            })
        }
        _ => None,
    }
}

fn is_anaphoric_target_echo_filter(f: &v2::ObjectFilter) -> bool {
    f.controller.is_none()
        && f.owner.is_none()
        && f.zones.is_empty()
        && f.predicates.is_empty()
        && f.stat_bounds.is_empty()
        && f.flags.is_empty()
        && f.combat.is_none()
        && f.tapped.is_none()
        && f.token.is_none()
        && f.required_keywords.is_empty()
        && f.forbidden_keywords.is_empty()
        && f.any_colors.is_empty()
        && f.forbidden_colors.is_empty()
        && f.color_arity.is_none()
        && f.subtypes.is_empty()
        && f.forbidden_subtypes.is_empty()
        && f.required_supertypes.is_empty()
        && f.forbidden_supertypes.is_empty()
        && f.forbidden_types.is_empty()
}

fn register_player_ref_target_if_direct(
    player: v2::PlayerRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match player {
        v2::PlayerRef::TargetPlayer => {
            acc.register_target(BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1))?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
        }
        v2::PlayerRef::TargetOpponent => {
            acc.register_target(BodyTarget::SINGLE_OPPONENT, v2::TargetCount::Exact(1))?;
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
        }
        _ => {}
    }
    Ok(())
}

fn register_condition_player_targets(
    cond: &v2::ConditionExpr,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match cond {
        v2::ConditionExpr::Compare { lhs, rhs, .. } => {
            register_value_expr_player_targets(lhs, acc, ctx)?;
            register_value_expr_player_targets(rhs, acc, ctx)?;
        }
        v2::ConditionExpr::Controls { player, filter, .. } => {
            register_player_ref_target_if_direct(*player, acc, ctx)?;
            register_filter_player_targets(filter, acc, ctx)?;
        }
        v2::ConditionExpr::ControlsSubject { player, .. }
        | v2::ConditionExpr::PlayerHasCounters { player, .. }
        | v2::ConditionExpr::PlayerCheck { player, .. } => {
            register_player_ref_target_if_direct(*player, acc, ctx)?;
        }
        v2::ConditionExpr::ControlsMoreThan {
            player,
            other,
            filter,
        } => {
            register_player_ref_target_if_direct(*player, acc, ctx)?;
            register_player_ref_target_if_direct(*other, acc, ctx)?;
            register_filter_player_targets(filter, acc, ctx)?;
        }
        v2::ConditionExpr::PlayerTurnEvent { player, filter, .. } => {
            register_player_ref_target_if_direct(*player, acc, ctx)?;
            if let Some(f) = filter {
                register_filter_player_targets(f, acc, ctx)?;
            }
        }
        v2::ConditionExpr::PermanentEnteredThisTurn {
            filter, controller, ..
        } => {
            register_player_ref_target_if_direct(*controller, acc, ctx)?;
            register_filter_player_targets(filter, acc, ctx)?;
        }
        v2::ConditionExpr::SacrificedPermanentThisTurn { player, filter }
        | v2::ConditionExpr::AttackedWithFilterThisTurn { player, filter, .. }
        | v2::ConditionExpr::SacrificedCountThisTurn { player, filter, .. } => {
            register_player_ref_target_if_direct(*player, acc, ctx)?;
            register_filter_player_targets(filter, acc, ctx)?;
        }
        v2::ConditionExpr::ZoneHasCount { filter, zone, .. }
        | v2::ConditionExpr::TopCardMatches { filter, zone }
        | v2::ConditionExpr::CardsPutIntoGraveyardExcludingBattlefield { filter, zone, .. } => {
            register_zone_owner_target(zone.owner, acc, ctx)?;
            register_filter_player_targets(filter, acc, ctx)?;
        }
        v2::ConditionExpr::SubjectMatches { filter, .. }
        | v2::ConditionExpr::FilterCheck { filter, .. }
        | v2::ConditionExpr::CardsPutIntoGraveyardsThisTurn { filter, .. }
        | v2::ConditionExpr::SubjectEntersThisWay(filter) => {
            register_filter_player_targets(filter, acc, ctx)?;
        }
        v2::ConditionExpr::ValueParity { expr, .. } => {
            register_value_expr_player_targets(expr, acc, ctx)?;
        }
        v2::ConditionExpr::HasNegativePower(subject) => {
            if matches!(subject.as_ref(), v2::SubjectRef::TargetObject { .. }) {
                let (bt, tc) = atoms::lower_subject_to_target(subject, ctx)?;
                acc.register_target(bt, tc)?;
                sync_ctx_target_flags(acc, ctx);
            } else {
                register_subject_filter_player_targets(subject, acc, ctx)?;
            }
        }
        v2::ConditionExpr::CardsLeftGraveyardThisTurn { player, .. }
        | v2::ConditionExpr::RingTemptedAtLeast { player, .. }
        | v2::ConditionExpr::OpponentsOfPlayerDealtDamageThisTurn { player, .. } => {
            register_player_ref_target_if_direct(*player, acc, ctx)?;
        }
        v2::ConditionExpr::Not(inner) => {
            register_condition_player_targets(inner, acc, ctx)?;
        }
        v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
            register_condition_player_targets(a, acc, ctx)?;
            register_condition_player_targets(b, acc, ctx)?;
        }
        _ => {}
    }
    Ok(())
}

fn extract_effect_multi_player_group(eff: &v2::Effect) -> Option<v2::PlayerRef> {
    let candidate = match eff {
        v2::Effect::DealDamage {
            target: v2::SubjectRef::Player(p),
            ..
        }
        | v2::Effect::AdjustLife { player: p, .. }
        | v2::Effect::MutatePlayer { player: p, .. }
        | v2::Effect::CreateToken { controller: p, .. }
        | v2::Effect::ZoneOp { actor: p, .. } => Some(*p),
        _ => None,
    }?;
    zone_op::is_multi_player_ref(candidate).then_some(candidate)
}

fn extract_body_multi_player_group(body: &[v2::Effect]) -> Option<v2::PlayerRef> {
    let mut group: Option<v2::PlayerRef> = None;
    for eff in body {
        let g = extract_effect_multi_player_group(eff)?;
        match group {
            None => group = Some(g),
            Some(prev) if prev == g => {}
            Some(_) => return None,
        }
    }
    group
}

fn subject_references_that_player(subj: &v2::SubjectRef) -> bool {
    match subj {
        v2::SubjectRef::Player(v2::PlayerRef::ThatPlayer)
        | v2::SubjectRef::HandOf(v2::PlayerRef::ThatPlayer) => true,
        v2::SubjectRef::Each(f)
        | v2::SubjectRef::All(f)
        | v2::SubjectRef::Group(f)
        | v2::SubjectRef::Counted { filter: f, .. } => filter_references_that_player(f),
        v2::SubjectRef::Compound(parts) => parts.iter().any(subject_references_that_player),
        _ => false,
    }
}

fn filter_references_that_player(f: &v2::ObjectFilter) -> bool {
    matches!(
        f.controller,
        Some(ast::ControllerRelation::ThatPlayer | ast::ControllerRelation::OwnerThatPlayer)
    ) || matches!(
        f.owner,
        Some(ast::ControllerRelation::ThatPlayer | ast::ControllerRelation::OwnerThatPlayer)
    ) || f.zones.iter().any(|z| z.owner == v2::ZoneOwner::ThatPlayer)
        || f.predicates.iter().any(|p| match p {
            v2::FilterPredicate::OfChosenPlayer(v2::PlayerRef::ThatPlayer)
            | v2::FilterPredicate::OfPlayerChoice(v2::PlayerRef::ThatPlayer) => true,
            v2::FilterPredicate::AnyOf(subs) => subs.iter().any(filter_references_that_player),
            _ => false,
        })
}

fn effect_references_that_player(eff: &v2::Effect) -> bool {
    match eff {
        v2::Effect::ZoneOp {
            actor,
            subject,
            from,
            to,
            ..
        } => {
            *actor == v2::PlayerRef::ThatPlayer
                || subject_references_that_player(subject)
                || from.iter().any(|z| z.owner == v2::ZoneOwner::ThatPlayer)
                || to.as_ref().is_some_and(|d| {
                    d.owner == v2::ZoneOwner::ThatPlayer
                        || d.under_control == Some(v2::ZoneOwner::ThatPlayer)
                })
        }
        v2::Effect::AdjustLife { player, .. }
        | v2::Effect::MutatePlayer { player, .. }
        | v2::Effect::CreateToken {
            controller: player, ..
        } => *player == v2::PlayerRef::ThatPlayer,
        v2::Effect::DealDamage { target, .. } => subject_references_that_player(target),
        v2::Effect::MutateObject { subject, .. } => subject_references_that_player(subject),
        v2::Effect::Optional { actor, body } => {
            *actor == v2::PlayerRef::ThatPlayer || effects_reference_that_player(body)
        }
        v2::Effect::PromptChoice { chooser, kind } => {
            *chooser == v2::PlayerRef::ThatPlayer
                || match kind {
                    v2::ChoiceKind::ChooseBranch(branches)
                    | v2::ChoiceKind::VillainousChoice { options: branches } => {
                        branches.iter().any(|b| effects_reference_that_player(b))
                    }
                    _ => false,
                }
        }
        v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::Unless { body, .. } => effects_reference_that_player(body),
        v2::Effect::UnlessEffect { body, unless } => {
            effects_reference_that_player(body) || effects_reference_that_player(unless)
        }
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => effects_reference_that_player(then_body) || effects_reference_that_player(else_body),
        _ => false,
    }
}

fn effects_reference_that_player(effects: &[v2::Effect]) -> bool {
    effects.iter().any(effect_references_that_player)
}

fn rewrite_unless_branch_chooser_to_that_player(unless: &mut [v2::Effect]) {
    for eff in unless {
        if let v2::Effect::PromptChoice { chooser, kind } = eff
            && *chooser == v2::PlayerRef::You
            && let v2::ChoiceKind::ChooseBranch(branches) = kind
            && !branches.is_empty()
            && branches.iter().all(|b| effects_reference_that_player(b))
        {
            *chooser = v2::PlayerRef::ThatPlayer;
        }
    }
}

fn subject_mentions_player_pred(
    subj: &v2::SubjectRef,
    pred: &impl Fn(v2::PlayerRef) -> bool,
) -> bool {
    match subj {
        v2::SubjectRef::Player(p) | v2::SubjectRef::HandOf(p) => pred(*p),
        v2::SubjectRef::Compound(parts) => parts
            .iter()
            .any(|part| subject_mentions_player_pred(part, pred)),
        _ => false,
    }
}

fn effects_mention_its_owner(effects: &[v2::Effect]) -> bool {
    let is_owner_zone = |o: v2::ZoneOwner| {
        matches!(
            o,
            v2::ZoneOwner::ItsOwner | v2::ZoneOwner::TheirOwners | v2::ZoneOwner::ThatCreatureOwner
        )
    };
    let is_owner_player = |p: v2::PlayerRef| p == v2::PlayerRef::ItsOwner;
    effects.iter().any(|eff| match eff {
        v2::Effect::ZoneOp {
            actor,
            subject,
            from,
            ..
        } => {
            is_owner_player(*actor)
                || subject_mentions_player_pred(subject, &is_owner_player)
                || from.iter().any(|z| is_owner_zone(z.owner))
        }
        v2::Effect::DealDamage { target, .. } => {
            subject_mentions_player_pred(target, &is_owner_player)
        }
        v2::Effect::AdjustLife { player, .. }
        | v2::Effect::MutatePlayer { player, .. }
        | v2::Effect::CreateToken {
            controller: player, ..
        }
        | v2::Effect::CopyObject { actor: player, .. }
        | v2::Effect::PromptChoice {
            chooser: player, ..
        } => is_owner_player(*player),
        v2::Effect::Optional { actor, body } => {
            is_owner_player(*actor) || effects_mention_its_owner(body)
        }
        v2::Effect::Unless { body, payer, .. } => {
            payer.is_some_and(is_owner_player) || effects_mention_its_owner(body)
        }
        v2::Effect::UnlessEffect { body, unless } => {
            effects_mention_its_owner(body) || effects_mention_its_owner(unless)
        }
        v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::IfPrevious { body, .. } => effects_mention_its_owner(body),
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => effects_mention_its_owner(then_body) || effects_mention_its_owner(else_body),
        _ => false,
    })
}

fn effects_mention_its_controller(effects: &[v2::Effect]) -> bool {
    let is_ctrl = |p: v2::PlayerRef| {
        matches!(
            p,
            v2::PlayerRef::ItsController | v2::PlayerRef::ThatObjectController
        )
    };
    effects.iter().any(|eff| match eff {
        v2::Effect::ZoneOp { actor, subject, .. } => {
            is_ctrl(*actor) || subject_mentions_player_pred(subject, &is_ctrl)
        }
        v2::Effect::DealDamage { target, .. } => subject_mentions_player_pred(target, &is_ctrl),
        v2::Effect::AdjustLife { player, .. }
        | v2::Effect::MutatePlayer { player, .. }
        | v2::Effect::CreateToken {
            controller: player, ..
        }
        | v2::Effect::CopyObject { actor: player, .. }
        | v2::Effect::PromptChoice {
            chooser: player, ..
        } => is_ctrl(*player),
        v2::Effect::Optional { actor, body } => {
            is_ctrl(*actor) || effects_mention_its_controller(body)
        }
        v2::Effect::Unless { body, payer, .. } => {
            payer.is_some_and(is_ctrl) || effects_mention_its_controller(body)
        }
        v2::Effect::UnlessEffect { body, unless } => {
            effects_mention_its_controller(body) || effects_mention_its_controller(unless)
        }
        v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::IfPrevious { body, .. } => effects_mention_its_controller(body),
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => effects_mention_its_controller(then_body) || effects_mention_its_controller(else_body),
        _ => false,
    })
}

fn binding_origin_is_in_place_mutation(instructions: &[Instruction], binding: BindingId) -> bool {
    for (idx, ins) in instructions.iter().enumerate().rev() {
        match ins {
            Instruction::MutateObject(spec) if spec.bind_mutated == Some(binding) => {
                return match &spec.source {
                    ObjectQuery::Targets
                    | ObjectQuery::TriggerSubject
                    | ObjectQuery::Source
                    | ObjectQuery::AttachedHost => true,
                    ObjectQuery::Bound(prev) if *prev != binding => {
                        binding_origin_is_in_place_mutation(&instructions[..idx], *prev)
                    }
                    _ => false,
                };
            }
            Instruction::ZoneOp(spec) if spec.bind_moved == Some(binding) => return false,
            Instruction::DrawCards(spec) if spec.bind_drawn == Some(binding) => return false,
            Instruction::PromptChoice(spec) if spec.bind_to == binding => return false,
            _ => {}
        }
    }
    false
}

fn rewrite_self_target_bound_duration(duration: &v2::Duration) -> Option<v2::Duration> {
    let v2::Duration::ForAsLongAs(cond) = duration else {
        return None;
    };
    let it_ref = Box::new(v2::SubjectRef::Anaphora(v2::AnaphoraRef::It));
    match cond.as_ref() {
        v2::ConditionExpr::Compare { lhs, op, rhs } => {
            if let v2::ValueExpr::CounterCount { subject, kind } = lhs.as_ref()
                && matches!(subject.as_ref(), v2::SubjectRef::SelfObject)
                && ((matches!(op, ast::CompareOp::Ge | ast::CompareOp::Eq)
                    && matches!(rhs.as_ref(), v2::ValueExpr::Const(1)))
                    || (matches!(op, ast::CompareOp::Gt)
                        && matches!(rhs.as_ref(), v2::ValueExpr::Const(0))))
            {
                return Some(v2::Duration::ForAsLongAs(Box::new(
                    v2::ConditionExpr::Compare {
                        lhs: Box::new(v2::ValueExpr::CounterCount {
                            subject: it_ref,
                            kind: kind.clone(),
                        }),
                        op: *op,
                        rhs: rhs.clone(),
                    },
                )));
            }
            None
        }
        v2::ConditionExpr::SubjectState {
            subject,
            state: v2::ObjectStateKind::Enchanted,
        } if matches!(subject.as_ref(), v2::SubjectRef::SelfObject) => Some(
            v2::Duration::ForAsLongAs(Box::new(v2::ConditionExpr::SubjectState {
                subject: it_ref,
                state: v2::ObjectStateKind::Enchanted,
            })),
        ),
        _ => None,
    }
}

fn lower_object_mutation_clean_grant_ctx(
    subject: &v2::SubjectRef,
    obj_mut: &v2::ObjectMutation,
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if matches!(subject, v2::SubjectRef::SelfObject) {
        ctx.self_antecedent = true;
    } else if subject_is_attached_host(subject) {
        ctx.attached_host_antecedent = true;
    }
    let rewritten_self_dur = if matches!(subject, v2::SubjectRef::SelfObject) {
        if let v2::Duration::ForAsLongAs(cond) = duration
            && let Some(watched) = atoms::for_as_long_as_target_subject(cond)
            && !matches!(watched, v2::SubjectRef::SelfObject)
            && !matches!(obj_mut, v2::ObjectMutation::BecomeCopy { .. })
        {
            let refers_to_other = !matches!(watched, v2::SubjectRef::Anaphora(v2::AnaphoraRef::It))
                || (!ctx.self_antecedent && (acc.target_set || ctx.has_object_target));
            if refers_to_other {
                return Err(LoweringError::Unsupported("v2:duration:for-as-long-as"));
            }
        }
        rewrite_self_target_bound_duration(duration)
    } else {
        None
    };
    let effective_duration = rewritten_self_dur.as_ref().unwrap_or(duration);

    let is_anaphora_grant = matches!(obj_mut, v2::ObjectMutation::GrantAbility(_))
        && matches!(
            subject,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatLand
                    | v2::AnaphoraRef::ThatToken
                    | v2::AnaphoraRef::ThatObject
            )
        )
        && ctx
            .last_moved_binding
            .is_none_or(|slot| binding_origin_is_in_place_mutation(&acc.instructions, slot));
    let clear_for_target =
        is_anaphora_grant && acc.target_set && atoms::target_is_object_like(&acc.target);
    let clear_for_trigger =
        is_anaphora_grant && !acc.target_set && ctx.in_trigger && ctx.last_moved_binding.is_some();
    if clear_for_target || clear_for_trigger {
        let prev_moved = ctx.last_moved_binding;
        let prev_has_obj = ctx.has_object_target;
        ctx.last_moved_binding = None;
        if clear_for_target {
            ctx.has_object_target = false;
        }
        let res = mutation::lower_object_mutation(subject, obj_mut, effective_duration, acc, ctx);
        ctx.last_moved_binding = prev_moved;
        ctx.has_object_target = prev_has_obj;
        return res;
    }
    mutation::lower_object_mutation(subject, obj_mut, effective_duration, acc, ctx)
}

fn replacement_has_anaphora_exile_event(repl: &v2::Replacement) -> bool {
    match repl {
        v2::Replacement::Compound(items) => items.iter().any(replacement_has_anaphora_exile_event),
        v2::Replacement::EventInstead {
            event:
                v2::TriggerEvent::Dies { subject }
                | v2::TriggerEvent::ZoneChange {
                    from: Some(v2::ZoneKind::Battlefield),
                    exclude_from: None,
                    to: None,
                    subject,
                },
            ..
        } => matches!(
            subject,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject
            )
        ),
        _ => false,
    }
}

fn rewrite_last_moved_exile_replacement(
    repl: &v2::Replacement,
    acc: &mut BodyAcc,
    prev_len: usize,
    ctx: &LowerCtx<'_>,
) -> LowerResult<()> {
    let target_is_battlefield_or_any = acc.target_set
        && matches!(
            acc.target,
            BodyTarget::Object {
                zone: TargetZone::Battlefield,
                ..
            } | BodyTarget::AnyTarget(_)
        );
    if target_is_battlefield_or_any || !replacement_has_anaphora_exile_event(repl) {
        return Ok(());
    }
    let moved_to_battlefield = ctx.last_moved_binding.is_some()
        && matches!(ctx.last_zone_put, Some((v2::ZoneKind::Battlefield, _)));
    for ins in &mut acc.instructions[prev_len..] {
        if let Instruction::ApplyContinuous(spec) = ins
            && let ContinuousPayload::TemporaryRule(rule) = &mut spec.payload
            && let TemporaryRuleKind::ExileReplacement {
                subject: Some(subj),
                ..
            } = rule.as_mut()
            && **subj == EffectSubject::TargetObject
        {
            if moved_to_battlefield {
                **subj = EffectSubject::LastMoved;
            } else {
                return Err(LoweringError::Unsupported(
                    "v2:temp-exile-replacement-non-battlefield-subject",
                ));
            }
        }
    }
    Ok(())
}

fn lower_for_each_over_query_clean_attached(
    query: ObjectQuery,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let prev_obj = ctx.in_loop_object;
    let prev_has_obj = ctx.has_object_target;
    let prev_moved = ctx.last_moved_binding;
    ctx.in_loop_object = Some(BindingId::LOOP_OBJECT);
    ctx.has_object_target = false;
    ctx.last_moved_binding = None;
    let sub_res = lower_effect_body(body, ctx);
    ctx.in_loop_object = prev_obj;
    ctx.has_object_target = prev_has_obj;
    ctx.last_moved_binding = prev_moved;
    let sub_body = sub_res?;
    if sub_body.target != BodyTarget::None {
        return Err(LoweringError::Unsupported("v2:filter:pred:attached-to"));
    }
    acc.push(Instruction::ForEach {
        query: Box::new(query),
        bind_item: BindingId::LOOP_OBJECT,
        body: Box::new(sub_body),
    });
    Ok(())
}

fn is_life_loss_producer(eff: &v2::Effect) -> bool {
    matches!(
        eff,
        v2::Effect::AdjustLife {
            op: v2::LifeOp::Lose,
            ..
        } | v2::Effect::MutatePlayer {
            mutation: v2::PlayerMutation::PayCost(v2::Cost::PayLife(_)),
            ..
        }
    )
}

fn has_downstream_life_lost_consumer(effects: &[v2::Effect]) -> bool {
    for eff in effects {
        if effect_uses_life_lost_this_way(eff) {
            return true;
        }
        if is_life_loss_producer(eff) {
            break;
        }
    }
    false
}

fn value_expr_uses_life_lost_this_way(expr: &v2::ValueExpr) -> bool {
    match expr {
        v2::ValueExpr::PriorActionCount(v2::PriorActionKind::LifeLostThisWay) => true,
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            value_expr_uses_life_lost_this_way(a) || value_expr_uses_life_lost_this_way(b)
        }
        v2::ValueExpr::Div { expr: inner, .. } => value_expr_uses_life_lost_this_way(inner),
        _ => false,
    }
}

fn mana_spec_uses_life_lost_this_way(spec: &v2::ManaSpec) -> bool {
    match spec {
        v2::ManaSpec::AnyColor { amount, .. }
        | v2::ManaSpec::ColorFromDomain { amount, .. }
        | v2::ManaSpec::AnyCombination { amount, .. }
        | v2::ManaSpec::DifferentColors(amount)
        | v2::ManaSpec::ChosenColor(amount)
        | v2::ManaSpec::ThatColor(amount)
        | v2::ManaSpec::AnyCombinationOfSubjectColors { amount, .. }
        | v2::ManaSpec::DistinctColorsEach {
            count_per_color: amount,
            ..
        } => value_expr_uses_life_lost_this_way(amount),
        v2::ManaSpec::Either(a, b) => {
            mana_spec_uses_life_lost_this_way(a) || mana_spec_uses_life_lost_this_way(b)
        }
        v2::ManaSpec::Scaled { base, scale } => {
            mana_spec_uses_life_lost_this_way(base) || value_expr_uses_life_lost_this_way(scale)
        }
        v2::ManaSpec::Exact(_)
        | v2::ManaSpec::Choice(_)
        | v2::ManaSpec::EqualToObjectManaCost(_)
        | v2::ManaSpec::CircledColors
        | v2::ManaSpec::LastNotedMana { .. } => false,
    }
}

fn effect_uses_life_lost_this_way(eff: &v2::Effect) -> bool {
    match eff {
        v2::Effect::AdjustLife { amount, .. } | v2::Effect::DealDamage { amount, .. } => {
            value_expr_uses_life_lost_this_way(amount)
        }
        v2::Effect::ZoneOp { count, .. } | v2::Effect::EntersTappedAndAttacking { count, .. } => {
            count
                .as_ref()
                .is_some_and(|c| value_expr_uses_life_lost_this_way(&c.count))
        }
        v2::Effect::PutCardUnderLibraryTop { depth, count, .. } => {
            value_expr_uses_life_lost_this_way(depth)
                || count
                    .as_ref()
                    .is_some_and(|c| value_expr_uses_life_lost_this_way(&c.count))
        }
        v2::Effect::DefineVariable { expr, .. } => value_expr_uses_life_lost_this_way(expr),
        v2::Effect::CreateToken { count, spec, .. } => {
            value_expr_uses_life_lost_this_way(count)
                || matches!(
                    spec,
                    v2::TokenSpec::Creature { power, toughness, .. }
                        if power.as_ref().is_some_and(value_expr_uses_life_lost_this_way)
                            || toughness.as_ref().is_some_and(value_expr_uses_life_lost_this_way)
                )
        }
        v2::Effect::CopyObject { count, .. } => value_expr_uses_life_lost_this_way(count),
        v2::Effect::MutateObject { mutation, .. } => match mutation {
            v2::ObjectMutation::PutCounters { count, .. }
            | v2::ObjectMutation::MoveCounters { count, .. }
            | v2::ObjectMutation::DistributeCounters { count, .. } => {
                value_expr_uses_life_lost_this_way(count)
            }
            v2::ObjectMutation::RemoveCounters {
                count: Some(count), ..
            } => value_expr_uses_life_lost_this_way(count),
            v2::ObjectMutation::ModifyPT {
                scale: Some(scale), ..
            } => value_expr_uses_life_lost_this_way(scale),
            v2::ObjectMutation::SetDynamicBasePT {
                power, toughness, ..
            } => {
                value_expr_uses_life_lost_this_way(power)
                    || value_expr_uses_life_lost_this_way(toughness)
            }
            _ => false,
        },
        v2::Effect::MutatePlayer { mutation, .. } => match mutation {
            v2::PlayerMutation::AddMana(spec) => mana_spec_uses_life_lost_this_way(spec),
            v2::PlayerMutation::GainCounters { count, .. } => {
                value_expr_uses_life_lost_this_way(count)
            }
            v2::PlayerMutation::ScaledAction { amount, .. }
            | v2::PlayerMutation::Amass { amount, .. }
            | v2::PlayerMutation::Empower { amount, .. } => {
                value_expr_uses_life_lost_this_way(amount)
            }
            v2::PlayerMutation::XMaxBound(expr) => value_expr_uses_life_lost_this_way(expr),
            _ => false,
        },
        v2::Effect::BindVariable { expr, body, .. } => {
            value_expr_uses_life_lost_this_way(expr)
                || body.iter().any(effect_uses_life_lost_this_way)
        }
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            then_body.iter().any(effect_uses_life_lost_this_way)
                || else_body.iter().any(effect_uses_life_lost_this_way)
        }
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ReflexiveTrigger(body)
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::StartingWith { body, .. }
        | v2::Effect::ForEach { body, .. }
        | v2::Effect::Unless { body, .. } => body.iter().any(effect_uses_life_lost_this_way),
        v2::Effect::UnlessEffect { body, unless } => {
            body.iter().any(effect_uses_life_lost_this_way)
                || unless.iter().any(effect_uses_life_lost_this_way)
        }
        _ => false,
    }
}

fn rewrite_life_lost_in_value_expr(expr: &mut v2::ValueExpr) {
    match expr {
        v2::ValueExpr::PriorActionCount(v2::PriorActionKind::LifeLostThisWay) => {
            *expr = v2::ValueExpr::Var(v2::VarName::X);
        }
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            rewrite_life_lost_in_value_expr(a);
            rewrite_life_lost_in_value_expr(b);
        }
        v2::ValueExpr::Div { expr: inner, .. } => rewrite_life_lost_in_value_expr(inner),
        _ => {}
    }
}

fn rewrite_life_lost_in_mana_spec(spec: &mut v2::ManaSpec) {
    match spec {
        v2::ManaSpec::AnyColor { amount, .. }
        | v2::ManaSpec::ColorFromDomain { amount, .. }
        | v2::ManaSpec::AnyCombination { amount, .. }
        | v2::ManaSpec::DifferentColors(amount)
        | v2::ManaSpec::ChosenColor(amount)
        | v2::ManaSpec::ThatColor(amount)
        | v2::ManaSpec::AnyCombinationOfSubjectColors { amount, .. }
        | v2::ManaSpec::DistinctColorsEach {
            count_per_color: amount,
            ..
        } => rewrite_life_lost_in_value_expr(amount),
        v2::ManaSpec::Either(a, b) => {
            rewrite_life_lost_in_mana_spec(a);
            rewrite_life_lost_in_mana_spec(b);
        }
        v2::ManaSpec::Scaled { base, scale } => {
            rewrite_life_lost_in_mana_spec(base);
            rewrite_life_lost_in_value_expr(scale);
        }
        v2::ManaSpec::Exact(_)
        | v2::ManaSpec::Choice(_)
        | v2::ManaSpec::EqualToObjectManaCost(_)
        | v2::ManaSpec::CircledColors
        | v2::ManaSpec::LastNotedMana { .. } => {}
    }
}

fn rewrite_life_lost_in_effect(eff: &mut v2::Effect) {
    match eff {
        v2::Effect::AdjustLife { amount, .. } | v2::Effect::DealDamage { amount, .. } => {
            rewrite_life_lost_in_value_expr(amount);
        }
        v2::Effect::ZoneOp { count: Some(c), .. }
        | v2::Effect::EntersTappedAndAttacking { count: Some(c), .. } => {
            rewrite_life_lost_in_value_expr(&mut c.count);
        }
        v2::Effect::PutCardUnderLibraryTop { depth, count, .. } => {
            rewrite_life_lost_in_value_expr(depth);
            if let Some(c) = count {
                rewrite_life_lost_in_value_expr(&mut c.count);
            }
        }
        v2::Effect::DefineVariable { expr, .. } => rewrite_life_lost_in_value_expr(expr),
        v2::Effect::CreateToken { count, spec, .. } => {
            rewrite_life_lost_in_value_expr(count);
            if let v2::TokenSpec::Creature {
                power, toughness, ..
            } = spec
            {
                if let Some(p) = power {
                    rewrite_life_lost_in_value_expr(p);
                }
                if let Some(t) = toughness {
                    rewrite_life_lost_in_value_expr(t);
                }
            }
        }
        v2::Effect::CopyObject { count, .. } => rewrite_life_lost_in_value_expr(count),
        v2::Effect::MutateObject { mutation, .. } => match mutation {
            v2::ObjectMutation::PutCounters { count, .. }
            | v2::ObjectMutation::MoveCounters { count, .. }
            | v2::ObjectMutation::DistributeCounters { count, .. } => {
                rewrite_life_lost_in_value_expr(count);
            }
            v2::ObjectMutation::RemoveCounters {
                count: Some(count), ..
            } => rewrite_life_lost_in_value_expr(count),
            v2::ObjectMutation::ModifyPT {
                scale: Some(scale), ..
            } => rewrite_life_lost_in_value_expr(scale),
            v2::ObjectMutation::SetDynamicBasePT {
                power, toughness, ..
            } => {
                rewrite_life_lost_in_value_expr(power);
                rewrite_life_lost_in_value_expr(toughness);
            }
            _ => {}
        },
        v2::Effect::MutatePlayer { mutation, .. } => match mutation {
            v2::PlayerMutation::AddMana(spec) => rewrite_life_lost_in_mana_spec(spec),
            v2::PlayerMutation::GainCounters { count, .. } => {
                rewrite_life_lost_in_value_expr(count);
            }
            v2::PlayerMutation::ScaledAction { amount, .. }
            | v2::PlayerMutation::Amass { amount, .. }
            | v2::PlayerMutation::Empower { amount, .. } => {
                rewrite_life_lost_in_value_expr(amount);
            }
            v2::PlayerMutation::XMaxBound(expr) => rewrite_life_lost_in_value_expr(expr),
            _ => {}
        },
        v2::Effect::BindVariable { expr, body, .. } => {
            rewrite_life_lost_in_value_expr(expr);
            for sub in body {
                rewrite_life_lost_in_effect(sub);
            }
        }
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            for sub in then_body {
                rewrite_life_lost_in_effect(sub);
            }
            for sub in else_body {
                rewrite_life_lost_in_effect(sub);
            }
        }
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ReflexiveTrigger(body)
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::StartingWith { body, .. }
        | v2::Effect::ForEach { body, .. }
        | v2::Effect::Unless { body, .. } => {
            for sub in body {
                rewrite_life_lost_in_effect(sub);
            }
        }
        v2::Effect::UnlessEffect { body, unless } => {
            for sub in body {
                rewrite_life_lost_in_effect(sub);
            }
            for sub in unless {
                rewrite_life_lost_in_effect(sub);
            }
        }
        _ => {}
    }
}

fn cond_mentions_var(cond: &v2::ConditionExpr, var: v2::VarName) -> bool {
    match cond {
        v2::ConditionExpr::Compare { lhs, rhs, .. } => {
            value_expr_mentions_var(lhs, var) || value_expr_mentions_var(rhs, var)
        }
        v2::ConditionExpr::Not(inner) => cond_mentions_var(inner, var),
        v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
            cond_mentions_var(a, var) || cond_mentions_var(b, var)
        }
        _ => false,
    }
}

fn effect_mentions_var_deep(eff: &v2::Effect, var: v2::VarName) -> bool {
    match eff {
        v2::Effect::AdjustLife { amount, .. } | v2::Effect::DealDamage { amount, .. } => {
            value_expr_mentions_var(amount, var)
        }
        v2::Effect::ZoneOp { count, .. } => count
            .as_ref()
            .is_some_and(|c| value_expr_mentions_var(&c.count, var)),
        v2::Effect::CreateToken { count, spec, .. } => {
            value_expr_mentions_var(count, var)
                || matches!(
                    spec,
                    v2::TokenSpec::Creature { power, toughness, .. }
                        if power.as_ref().is_some_and(|p| value_expr_mentions_var(p, var))
                            || toughness.as_ref().is_some_and(|t| value_expr_mentions_var(t, var))
                )
        }
        v2::Effect::CopyObject { count, .. } => value_expr_mentions_var(count, var),
        v2::Effect::MutateObject { mutation, .. } => match mutation {
            v2::ObjectMutation::PutCounters { count, .. }
            | v2::ObjectMutation::MoveCounters { count, .. }
            | v2::ObjectMutation::DistributeCounters { count, .. } => {
                value_expr_mentions_var(count, var)
            }
            v2::ObjectMutation::RemoveCounters {
                count: Some(count), ..
            } => value_expr_mentions_var(count, var),
            v2::ObjectMutation::ModifyPT {
                power,
                toughness,
                scale,
            } => {
                (var == v2::VarName::X
                    && (matches!(power, v2::PtDelta::PlusX | v2::PtDelta::MinusX)
                        || matches!(toughness, v2::PtDelta::PlusX | v2::PtDelta::MinusX)))
                    || scale
                        .as_ref()
                        .is_some_and(|s| value_expr_mentions_var(s, var))
            }
            v2::ObjectMutation::SetDynamicBasePT {
                power, toughness, ..
            } => value_expr_mentions_var(power, var) || value_expr_mentions_var(toughness, var),
            _ => false,
        },
        v2::Effect::MutatePlayer { mutation, .. } => match mutation {
            v2::PlayerMutation::AddMana(spec) => mana_spec_mentions_var(spec, var),
            v2::PlayerMutation::GainCounters { count, .. } => value_expr_mentions_var(count, var),
            v2::PlayerMutation::ScaledAction { amount, .. }
            | v2::PlayerMutation::Amass { amount, .. }
            | v2::PlayerMutation::Empower { amount, .. } => value_expr_mentions_var(amount, var),
            v2::PlayerMutation::XMaxBound(expr) => value_expr_mentions_var(expr, var),
            _ => false,
        },
        v2::Effect::BindVariable { expr, body, .. } => {
            value_expr_mentions_var(expr, var)
                || body.iter().any(|e| effect_mentions_var_deep(e, var))
        }
        v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } => {
            cond_mentions_var(condition, var)
                || then_body.iter().any(|e| effect_mentions_var_deep(e, var))
                || else_body.iter().any(|e| effect_mentions_var_deep(e, var))
        }
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ReflexiveTrigger(body)
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::StartingWith { body, .. }
        | v2::Effect::ForEach { body, .. }
        | v2::Effect::Unless { body, .. } => body.iter().any(|e| effect_mentions_var_deep(e, var)),
        v2::Effect::UnlessEffect { body, unless } => {
            body.iter().any(|e| effect_mentions_var_deep(e, var))
                || unless.iter().any(|e| effect_mentions_var_deep(e, var))
        }
        _ => false,
    }
}

fn is_repeat_process_once_effect(eff: &v2::Effect) -> bool {
    matches!(
        eff,
        v2::Effect::MutatePlayer {
            mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::RepeatProcessOnce),
            ..
        }
    )
}

fn is_bare_repeat_process_effect(eff: &v2::Effect) -> bool {
    matches!(
        eff,
        v2::Effect::RepeatProcess {
            until: None,
            count: None,
            any_number: false,
            for_filters,
        } if for_filters.is_empty()
    )
}

fn is_repeat_process_continue_marker(eff: &v2::Effect) -> bool {
    is_repeat_process_once_effect(eff) || is_bare_repeat_process_effect(eff)
}

fn effect_has_repeat_process(eff: &v2::Effect) -> bool {
    if is_repeat_process_once_effect(eff) || matches!(eff, v2::Effect::RepeatProcess { .. }) {
        return true;
    }
    match eff {
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ReflexiveTrigger(body)
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::StartingWith { body, .. }
        | v2::Effect::ForEach { body, .. }
        | v2::Effect::Unless { body, .. } => slice_has_repeat_process(body),
        v2::Effect::UnlessEffect { body, unless } => {
            slice_has_repeat_process(body) || slice_has_repeat_process(unless)
        }
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => slice_has_repeat_process(then_body) || slice_has_repeat_process(else_body),
        _ => false,
    }
}

fn slice_has_repeat_process(effects: &[v2::Effect]) -> bool {
    effects.iter().any(effect_has_repeat_process)
}

fn subject_has_target(subj: &v2::SubjectRef, include_player_targets: bool) -> bool {
    match subj {
        v2::SubjectRef::TargetObject { .. }
        | v2::SubjectRef::AnyTarget
        | v2::SubjectRef::AnyTargetCounted { .. } => true,
        v2::SubjectRef::TargetPlayer { .. } => include_player_targets,
        v2::SubjectRef::Player(p) | v2::SubjectRef::HandOf(p) => {
            include_player_targets
                && matches!(
                    p,
                    v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
                )
        }
        v2::SubjectRef::Compound(parts) => parts
            .iter()
            .any(|p| subject_has_target(p, include_player_targets)),
        _ => false,
    }
}

fn effect_has_target(eff: &v2::Effect, include_player_targets: bool) -> bool {
    match eff {
        v2::Effect::ZoneOp {
            actor,
            subject,
            except,
            ..
        } => {
            (include_player_targets
                && matches!(
                    actor,
                    v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
                ))
                || subject_has_target(subject, include_player_targets)
                || except
                    .as_deref()
                    .is_some_and(|e| subject_has_target(e, include_player_targets))
        }
        v2::Effect::DealDamage { source, target, .. } => {
            subject_has_target(source, include_player_targets)
                || subject_has_target(target, include_player_targets)
        }
        v2::Effect::PreventDamage { source, target, .. } => {
            source
                .as_ref()
                .is_some_and(|s| subject_has_target(s, include_player_targets))
                || target
                    .as_ref()
                    .is_some_and(|t| subject_has_target(t, include_player_targets))
        }
        v2::Effect::AdjustLife { player, .. }
        | v2::Effect::MutatePlayer { player, .. }
        | v2::Effect::CreateToken {
            controller: player, ..
        } => {
            include_player_targets
                && matches!(
                    player,
                    v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
                )
        }
        v2::Effect::MutateObject { subject, .. } | v2::Effect::CopyObject { subject, .. } => {
            subject_has_target(subject, include_player_targets)
        }
        v2::Effect::PromptChoice { chooser, kind } => {
            (include_player_targets
                && matches!(
                    chooser,
                    v2::PlayerRef::TargetPlayer | v2::PlayerRef::TargetOpponent
                ))
                || match kind {
                    v2::ChoiceKind::ChooseObject(s) => {
                        subject_has_target(s, include_player_targets)
                    }
                    v2::ChoiceKind::ChooseBranch(branches) => branches.iter().any(|b| {
                        b.iter()
                            .any(|e| effect_has_target(e, include_player_targets))
                    }),
                    v2::ChoiceKind::Modal { modes, .. } => modes.iter().any(|m| {
                        m.body
                            .iter()
                            .any(|e| effect_has_target(e, include_player_targets))
                    }),
                    _ => false,
                }
        }
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ReflexiveTrigger(body)
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::StartingWith { body, .. }
        | v2::Effect::ForEach { body, .. }
        | v2::Effect::Unless { body, .. } => body
            .iter()
            .any(|e| effect_has_target(e, include_player_targets)),
        v2::Effect::UnlessEffect { body, unless } => {
            body.iter()
                .any(|e| effect_has_target(e, include_player_targets))
                || unless
                    .iter()
                    .any(|e| effect_has_target(e, include_player_targets))
        }
        v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } => {
            (include_player_targets && condition::scan_condition_player_target(condition).is_some())
                || then_body
                    .iter()
                    .any(|e| effect_has_target(e, include_player_targets))
                || else_body
                    .iter()
                    .any(|e| effect_has_target(e, include_player_targets))
        }
        _ => false,
    }
}

fn slice_has_object_target(effects: &[v2::Effect]) -> bool {
    effects.iter().any(|e| effect_has_target(e, false))
}

fn slice_has_any_target(effects: &[v2::Effect]) -> bool {
    effects.iter().any(|e| effect_has_target(e, true))
}

fn is_step_0b_finite_repeat(eff: &v2::Effect) -> bool {
    is_repeat_process_once_effect(eff)
        || matches!(
            eff,
            v2::Effect::ForEach {
                over: v2::ForEachDomain::Count(_),
                body,
            } if body.len() == 1 && is_repeat_process_once_effect(&body[0])
        )
        || matches!(
            eff,
            v2::Effect::BranchCondition {
                condition,
                then_body,
                else_body,
            } if else_body.is_empty()
                && then_body.len() == 1
                && is_repeat_process_once_effect(&then_body[0])
                && !cond_mentions_anaphora(condition)
        )
}

fn contains_bare_repeat_process(eff: &v2::Effect) -> bool {
    if is_bare_repeat_process_effect(eff) {
        return true;
    }
    match eff {
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::Unless { body, .. } => body.iter().any(contains_bare_repeat_process),
        v2::Effect::UnlessEffect { body, unless } => {
            body.iter().any(contains_bare_repeat_process)
                || unless.iter().any(contains_bare_repeat_process)
        }
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            then_body.iter().any(contains_bare_repeat_process)
                || else_body.iter().any(contains_bare_repeat_process)
        }
        _ => false,
    }
}

fn contains_repeat_continue_marker(eff: &v2::Effect) -> bool {
    if is_repeat_process_continue_marker(eff) {
        return true;
    }
    match eff {
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. }
        | v2::Effect::Unless { body, .. } => body.iter().any(contains_repeat_continue_marker),
        v2::Effect::UnlessEffect { body, unless } => {
            body.iter().any(contains_repeat_continue_marker)
                || unless.iter().any(contains_repeat_continue_marker)
        }
        v2::Effect::BranchCondition {
            then_body,
            else_body,
            ..
        } => {
            then_body.iter().any(contains_repeat_continue_marker)
                || else_body.iter().any(contains_repeat_continue_marker)
        }
        _ => false,
    }
}

fn extract_optional_any_number_repeat(eff: &v2::Effect) -> Option<v2::PlayerRef> {
    match eff {
        v2::Effect::Optional { actor, body }
            if body.len() == 1
                && matches!(
                    &body[0],
                    v2::Effect::RepeatProcess {
                        until: None,
                        count: None,
                        any_number: true,
                        for_filters,
                    } if for_filters.is_empty()
                ) =>
        {
            Some(*actor)
        }
        v2::Effect::RepeatProcess {
            until: None,
            count: None,
            any_number: true,
            for_filters,
        } if for_filters.is_empty() => Some(v2::PlayerRef::You),
        _ => None,
    }
}

fn effect_has_nested_repeat_continue(eff: &v2::Effect) -> bool {
    if is_repeat_process_continue_marker(eff)
        || is_step_0b_finite_repeat(eff)
        || extract_optional_any_number_repeat(eff).is_some()
    {
        return false;
    }
    match eff {
        v2::Effect::IfPrevious {
            succeeded: true,
            body,
        } => body.iter().any(contains_repeat_continue_marker),
        v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } => {
            let has_bare = then_body.iter().any(contains_bare_repeat_process)
                || else_body.iter().any(contains_bare_repeat_process);
            let has_anaphoric_once = else_body.is_empty()
                && cond_mentions_anaphora(condition)
                && then_body.iter().any(contains_repeat_continue_marker);
            has_bare || has_anaphoric_once
        }
        v2::Effect::Optional { body, .. }
        | v2::Effect::Unless { body, .. }
        | v2::Effect::ScopedDuration { body, .. }
        | v2::Effect::BindVariable { body, .. } => body.iter().any(contains_bare_repeat_process),
        v2::Effect::UnlessEffect { body, unless } => {
            body.iter().any(contains_bare_repeat_process)
                || unless.iter().any(contains_bare_repeat_process)
        }
        _ => false,
    }
}

fn lower_repeat_sub_body(
    process: &[v2::Effect],
    continue_slot: Option<BindingId>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ExecutableBody> {
    if process.is_empty() || slice_has_object_target(process) {
        return Err(LoweringError::Unsupported("v2:effect-repeat-process"));
    }
    let inherit_outer_player_target =
        acc.target_set && matches!(acc.target, BodyTarget::Player { .. });
    let prev_player_target = ctx.last_player_target;
    let prev_has_obj = ctx.has_object_target;
    let prev_has_spell = ctx.has_spell_target;
    let mut sub_acc = BodyAcc::new();
    if inherit_outer_player_target {
        sub_acc.target = acc.target.clone();
        sub_acc.target_set = true;
    }
    let body_res = if let Some(slot) = continue_slot {
        let _guard = RepeatContinueGuard::enter(slot);
        lower_effects_into(process, &mut sub_acc, ctx)
    } else {
        lower_effects_into(process, &mut sub_acc, ctx)
    };
    ctx.last_player_target = prev_player_target;
    ctx.has_object_target = prev_has_obj;
    ctx.has_spell_target = prev_has_spell;
    body_res?;

    if inherit_outer_player_target {
        sub_acc.target = BodyTarget::None;
        sub_acc.target_set = false;
    } else if sub_acc.target_set {
        if matches!(sub_acc.target, BodyTarget::Player { .. })
            && sub_acc.target_bounds.is_none()
            && !sub_acc.up_to_one
            && !sub_acc.x_target_count
            && !sub_acc.up_to_x_target_count
        {
            acc.register_target(sub_acc.target, v2::TargetCount::Exact(1))?;
            sync_ctx_target_flags(acc, ctx);
            ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
            sub_acc.target = BodyTarget::None;
            sub_acc.target_set = false;
        } else {
            return Err(LoweringError::Unsupported("v2:effect-repeat-process"));
        }
    }
    sub_acc.into_body()
}

fn filter_matches_template_core(f: &v2::ObjectFilter, template: &v2::ObjectFilter) -> bool {
    f.all_types == template.all_types
        && f.any_types == template.any_types
        && f.forbidden_types == template.forbidden_types
        && f.required_supertypes == template.required_supertypes
        && f.subtypes == template.subtypes
        && f.stat_bounds == template.stat_bounds
        && f.any_permanent == template.any_permanent
        && f.any_card == template.any_card
}

fn merge_repeat_filter(
    template: &v2::ObjectFilter,
    replacement: &v2::ObjectFilter,
) -> v2::ObjectFilter {
    let mut out = template.clone();
    out.all_types = replacement.all_types;
    out.any_types = replacement.any_types;
    out.forbidden_types = replacement.forbidden_types;
    out.required_supertypes = replacement.required_supertypes;
    out.forbidden_supertypes = replacement.forbidden_supertypes;
    out.subtypes = replacement.subtypes.clone();
    out.subtypes_match_any = replacement.subtypes_match_any;
    out.forbidden_subtypes = replacement.forbidden_subtypes.clone();
    out.any_permanent = replacement.any_permanent;
    out.any_card = replacement.any_card;
    out.any_spell = replacement.any_spell;
    out.is_ability = replacement.is_ability;
    if !replacement.any_colors.is_empty() || !replacement.forbidden_colors.is_empty() {
        out.any_colors = replacement.any_colors;
        out.forbidden_colors = replacement.forbidden_colors;
        out.color_arity = replacement.color_arity;
    }
    if !replacement.required_keywords.is_empty() || !replacement.forbidden_keywords.is_empty() {
        out.required_keywords = replacement.required_keywords.clone();
        out.keywords_match_any = replacement.keywords_match_any;
        out.forbidden_keywords = replacement.forbidden_keywords.clone();
    }
    if !replacement.stat_bounds.is_empty() {
        out.stat_bounds = replacement.stat_bounds.clone();
    }
    if replacement.controller.is_some() {
        out.controller = replacement.controller;
    }
    if replacement.owner.is_some() {
        out.owner = replacement.owner;
    }
    if !replacement.zones.is_empty() {
        out.zones = replacement.zones.clone();
    }
    if replacement.combat.is_some() {
        out.combat = replacement.combat;
    }
    if replacement.tapped.is_some() {
        out.tapped = replacement.tapped;
    }
    if replacement.token.is_some() {
        out.token = replacement.token;
    }
    if !replacement.flags.is_empty() {
        out.flags = out.flags.union(replacement.flags);
    }
    if !replacement.predicates.is_empty() {
        out.predicates = replacement.predicates.clone();
    }
    out
}

fn first_filter_in_subject(subj: &v2::SubjectRef) -> Option<&v2::ObjectFilter> {
    match subj {
        v2::SubjectRef::Group(f)
        | v2::SubjectRef::All(f)
        | v2::SubjectRef::Each(f)
        | v2::SubjectRef::Counted { filter: f, .. }
            if !f.is_empty() =>
        {
            Some(f.as_ref())
        }
        v2::SubjectRef::Compound(parts) => parts.iter().find_map(first_filter_in_subject),
        _ => None,
    }
}

fn find_first_repeat_template_filter(effects: &[v2::Effect]) -> Option<&v2::ObjectFilter> {
    for eff in effects {
        match eff {
            v2::Effect::ZoneOp { subject, .. } | v2::Effect::MutateObject { subject, .. } => {
                if let Some(f) = first_filter_in_subject(subject) {
                    return Some(f);
                }
            }
            v2::Effect::PromptChoice {
                kind: v2::ChoiceKind::ChooseObject(subj),
                ..
            } => {
                if let Some(f) = first_filter_in_subject(subj) {
                    return Some(f);
                }
            }
            v2::Effect::ForEach { over, body } => {
                if let v2::ForEachDomain::Object(f) = over
                    && !f.is_empty()
                {
                    return Some(f.as_ref());
                }
                if let Some(f) = find_first_repeat_template_filter(body) {
                    return Some(f);
                }
            }
            v2::Effect::Optional { body, .. }
            | v2::Effect::IfPrevious { body, .. }
            | v2::Effect::ScopedDuration { body, .. }
            | v2::Effect::BindVariable { body, .. }
            | v2::Effect::Unless { body, .. } => {
                if let Some(f) = find_first_repeat_template_filter(body) {
                    return Some(f);
                }
            }
            v2::Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } => {
                if let Some(f) = find_first_repeat_template_filter(then_body)
                    .or_else(|| find_first_repeat_template_filter(else_body))
                {
                    return Some(f);
                }
            }
            _ => {}
        }
    }
    None
}

fn substitute_filter_in_subject(
    subj: &mut v2::SubjectRef,
    template: &v2::ObjectFilter,
    replacement: &v2::ObjectFilter,
) -> usize {
    match subj {
        v2::SubjectRef::Group(f)
        | v2::SubjectRef::All(f)
        | v2::SubjectRef::Each(f)
        | v2::SubjectRef::Counted { filter: f, .. } => {
            if filter_matches_template_core(f, template) {
                **f = merge_repeat_filter(f, replacement);
                1
            } else {
                0
            }
        }
        v2::SubjectRef::Compound(parts) => parts
            .iter_mut()
            .map(|p| substitute_filter_in_subject(p, template, replacement))
            .sum(),
        _ => 0,
    }
}

fn substitute_filter_in_effects(
    effects: &mut [v2::Effect],
    template: &v2::ObjectFilter,
    replacement: &v2::ObjectFilter,
) -> usize {
    let mut replaced = 0;
    for eff in effects {
        match eff {
            v2::Effect::ZoneOp { subject, .. } | v2::Effect::MutateObject { subject, .. } => {
                replaced += substitute_filter_in_subject(subject, template, replacement);
            }
            v2::Effect::PromptChoice {
                kind: v2::ChoiceKind::ChooseObject(subj),
                ..
            } => {
                replaced += substitute_filter_in_subject(subj, template, replacement);
            }
            v2::Effect::ForEach { over, body } => {
                if let v2::ForEachDomain::Object(f) = over
                    && filter_matches_template_core(f, template)
                {
                    **f = merge_repeat_filter(f, replacement);
                    replaced += 1;
                }
                replaced += substitute_filter_in_effects(body, template, replacement);
            }
            v2::Effect::Optional { body, .. }
            | v2::Effect::IfPrevious { body, .. }
            | v2::Effect::ScopedDuration { body, .. }
            | v2::Effect::BindVariable { body, .. }
            | v2::Effect::Unless { body, .. } => {
                replaced += substitute_filter_in_effects(body, template, replacement);
            }
            v2::Effect::BranchCondition {
                then_body,
                else_body,
                ..
            } => {
                replaced += substitute_filter_in_effects(then_body, template, replacement);
                replaced += substitute_filter_in_effects(else_body, template, replacement);
            }
            _ => {}
        }
    }
    replaced
}

fn substitute_repeat_process_filter(
    process: &[v2::Effect],
    replacement: &v2::ObjectFilter,
) -> Option<Vec<v2::Effect>> {
    let template = find_first_repeat_template_filter(process)?.clone();
    let mut cloned = process.to_vec();
    let replaced = substitute_filter_in_effects(&mut cloned, &template, replacement);
    (replaced > 0).then_some(cloned)
}

fn try_lower_repeat_process_segment(
    effects: &[v2::Effect],
    start: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    // 1. Prefix counted repeat ("Repeat the following process X times. <following>").
    if let v2::Effect::RepeatProcess {
        until: None,
        count: Some(count_expr),
        any_number: false,
        for_filters,
    } = &effects[start]
        && for_filters.is_empty()
        && start + 1 < effects.len()
    {
        let following = &effects[start + 1..];
        if slice_has_repeat_process(following) {
            return Err(LoweringError::Unsupported("v2:effect-repeat-process"));
        }
        register_value_expr_player_targets(count_expr, acc, ctx)?;
        let count_val = value::lower_value_expr(count_expr, ctx)?;
        let sub_body = lower_repeat_sub_body(following, None, acc, ctx)?;
        acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec::counted(
            count_val, sub_body,
        ))));
        return Ok(Some(effects.len()));
    }

    // 2. Scan forward from `start` for the first repeat terminator in this process segment.
    for k in start..effects.len() {
        let eff = &effects[k];

        // Yield finite repeat-once patterns to step 0b so existing behavior stays intact.
        if is_step_0b_finite_repeat(eff) {
            return Ok(None);
        }

        // 2a. Optional / any-number repeat ("You may repeat this process any number of times",
        //     "That opponent may repeat this process as many times as they choose").
        if let Some(chooser_ref) = extract_optional_any_number_repeat(eff) {
            if k == start {
                return Err(LoweringError::Unsupported("v2:effect-repeat-process"));
            }
            let process = &effects[start..k];
            if slice_has_repeat_process(process) {
                return Err(LoweringError::Unsupported("v2:effect-repeat-process"));
            }
            let sub_body = lower_repeat_sub_body(process, None, acc, ctx)?;
            let chooser = lower_player_selector(chooser_ref, acc, ctx)?;
            acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec {
                body: sub_body,
                count: None,
                continue_if: None,
                check_before_first: false,
                optional_repeat_by: Some(chooser),
                reset_continue_slot: None,
                max_iterations: 256,
                completed_iterations: 0,
            })));
            return Ok(Some(k + 1));
        }

        // 2b/2c/2d. Suffix `v2::Effect::RepeatProcess` at top-level.
        if let v2::Effect::RepeatProcess {
            until,
            count,
            any_number: false,
            for_filters,
        } = eff
        {
            if k == start {
                return Err(LoweringError::Unsupported("v2:effect-repeat-process"));
            }
            let process = &effects[start..k];
            if slice_has_repeat_process(process) {
                return Err(LoweringError::Unsupported("v2:effect-repeat-process"));
            }

            // 2b. Repeat until condition ("repeat this process until <cond>").
            if let Some(until_cond) = until {
                if count.is_some() || !for_filters.is_empty() {
                    return Err(LoweringError::Unsupported("v2:effect-repeat-process"));
                }
                let sub_body = lower_repeat_sub_body(process, None, acc, ctx)?;
                if let v2::ConditionExpr::PutIntoZoneUntilFilterOrCount {
                    filter: stop_filter,
                    max_cards,
                    ..
                } = until_cond
                {
                    register_value_expr_player_targets(max_cards, acc, ctx)?;
                    let max_val = value::lower_value_expr(max_cards, ctx)?;
                    register_filter_player_targets(stop_filter, acc, ctx)?;
                    let engine_filter = filter::lower_object_filter(stop_filter, ctx)?;
                    let continue_if = EngineConditionExpr::And(vec![
                        EngineConditionExpr::NonEmpty(Box::new(ObjectQuery::LastMoved)),
                        EngineConditionExpr::Not(Box::new(EngineConditionExpr::AnyMatch {
                            query: Box::new(ObjectQuery::LastMoved),
                            filter: Box::new(engine_filter),
                        })),
                    ]);
                    acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec {
                        body: sub_body,
                        count: Some(max_val),
                        continue_if: Some(continue_if),
                        check_before_first: false,
                        optional_repeat_by: None,
                        reset_continue_slot: None,
                        max_iterations: 256,
                        completed_iterations: 0,
                    })));
                    return Ok(Some(k + 1));
                }

                register_condition_player_targets(until_cond, acc, ctx)?;
                let lowered_until = condition::lower_condition_expr(until_cond, ctx)?;
                acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec {
                    body: sub_body,
                    count: None,
                    continue_if: Some(EngineConditionExpr::Not(Box::new(lowered_until))),
                    check_before_first: false,
                    optional_repeat_by: None,
                    reset_continue_slot: None,
                    max_iterations: 256,
                    completed_iterations: 0,
                })));
                return Ok(Some(k + 1));
            }

            // 2c. Suffix counted repeat ("repeat this process N [more] times").
            if let Some(count_expr) = count {
                if !for_filters.is_empty() {
                    return Err(LoweringError::Unsupported("v2:effect-repeat-process"));
                }
                register_value_expr_player_targets(count_expr, acc, ctx)?;
                let extra_count = value::lower_value_expr(count_expr, ctx)?;
                let total_count = EngineValueExpr::Add(
                    Box::new(extra_count),
                    Box::new(EngineValueExpr::literal(1)),
                );
                let sub_body = lower_repeat_sub_body(process, None, acc, ctx)?;
                acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec::counted(
                    total_count,
                    sub_body,
                ))));
                return Ok(Some(k + 1));
            }

            // 2d. Filter-substituted repeat ("repeat this process for <f1>, <f2>, ...").
            if !for_filters.is_empty() {
                if slice_has_object_target(process) {
                    return Err(LoweringError::Unsupported("v2:effect-repeat-process"));
                }
                let mut expanded = process.to_vec();
                for replacement in for_filters {
                    let substituted = substitute_repeat_process_filter(process, replacement)
                        .ok_or(LoweringError::Unsupported("v2:effect-repeat-process"))?;
                    expanded.extend(substituted);
                }
                lower_effects_into(&expanded, acc, ctx)?;
                return Ok(Some(k + 1));
            }

            // Bare top-level unconditional `RepeatProcess` has no stop condition: fail closed.
            return Err(LoweringError::Unsupported("v2:effect-repeat-process"));
        }

        // 2e. Nested conditional repeat ("If <cond>, ... and repeat this process",
        //     "If you do, ... and repeat this process").
        if effect_has_nested_repeat_continue(eff) {
            let process = &effects[start..=k];
            let keep_going = ctx.alloc_binding()?;
            let sub_body = lower_repeat_sub_body(process, Some(keep_going), acc, ctx)?;
            acc.push(Instruction::RepeatLoop(Box::new(RepeatLoopSpec {
                body: sub_body,
                count: None,
                continue_if: Some(EngineConditionExpr::BoundBool(keep_going)),
                check_before_first: false,
                optional_repeat_by: None,
                reset_continue_slot: Some(keep_going),
                max_iterations: 256,
                completed_iterations: 0,
            })));
            return Ok(Some(k + 1));
        }
    }

    Ok(None)
}

fn condition_references_player(cond: &v2::ConditionExpr, target: v2::PlayerRef) -> bool {
    match cond {
        v2::ConditionExpr::Compare { lhs, rhs, .. } => {
            zone_op::value_expr_references_player_or_that_player(lhs, target)
                || zone_op::value_expr_references_player_or_that_player(rhs, target)
        }
        v2::ConditionExpr::Controls { player, .. }
        | v2::ConditionExpr::ControlsSubject { player, .. }
        | v2::ConditionExpr::PlayerTurnEvent { player, .. }
        | v2::ConditionExpr::PlayerHasCounters { player, .. }
        | v2::ConditionExpr::SacrificedPermanentThisTurn { player, .. }
        | v2::ConditionExpr::PlayerCheck { player, .. } => *player == target,
        v2::ConditionExpr::ControlsMoreThan { player, other, .. } => {
            *player == target || *other == target
        }
        v2::ConditionExpr::PermanentEnteredThisTurn { controller, .. } => *controller == target,
        v2::ConditionExpr::Not(inner) => condition_references_player(inner, target),
        v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
            condition_references_player(a, target) || condition_references_player(b, target)
        }
        _ => false,
    }
}

fn rewrite_loop_value_expr(expr: &mut v2::ValueExpr, from: v2::PlayerRef) {
    match expr {
        v2::ValueExpr::Count(f)
        | v2::ValueExpr::AggregateStat { filter: f, .. }
        | v2::ValueExpr::ManaSpentFromFilter(f)
        | v2::ValueExpr::DistinctCounterKinds(f)
        | v2::ValueExpr::DistinctCardTypesAmong(f) => {
            rewrite_loop_filter(f, from);
        }
        v2::ValueExpr::PlayerCounterCount { player, .. }
        | v2::ValueExpr::DomainCount(player)
        | v2::ValueExpr::PartySize(player)
        | v2::ValueExpr::PlayerStat { player, .. }
        | v2::ValueExpr::Speed(player)
        | v2::ValueExpr::CommanderCastCount(player)
        | v2::ValueExpr::DamageDealtToPlayerThisTurn(player) => {
            rewrite_loop_player_ref(player, from);
        }
        v2::ValueExpr::EventCountThisTurn {
            player: Some(p), ..
        } => rewrite_loop_player_ref(p, from),
        v2::ValueExpr::DistinctCardTypes(z) | v2::ValueExpr::DistinctManaValues(z) => {
            rewrite_loop_zone_owner(&mut z.owner, from);
        }
        v2::ValueExpr::CounterCount { subject, .. }
        | v2::ValueExpr::ColorCount(subject)
        | v2::ValueExpr::ObjectStat { subject, .. }
        | v2::ValueExpr::StatDifference(subject) => rewrite_loop_subject(subject, from),
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            rewrite_loop_value_expr(a, from);
            rewrite_loop_value_expr(b, from);
        }
        v2::ValueExpr::Div { expr: inner, .. } => rewrite_loop_value_expr(inner, from),
        _ => {}
    }
}

fn rewrite_loop_condition(cond: &mut v2::ConditionExpr, from: v2::PlayerRef) {
    match cond {
        v2::ConditionExpr::Compare { lhs, rhs, .. } => {
            rewrite_loop_value_expr(lhs, from);
            rewrite_loop_value_expr(rhs, from);
        }
        v2::ConditionExpr::Controls { player, filter, .. }
        | v2::ConditionExpr::SacrificedPermanentThisTurn { player, filter } => {
            rewrite_loop_player_ref(player, from);
            rewrite_loop_filter(filter, from);
        }
        v2::ConditionExpr::ControlsSubject { player, subject } => {
            rewrite_loop_player_ref(player, from);
            rewrite_loop_subject(subject, from);
        }
        v2::ConditionExpr::ControlsMoreThan {
            player,
            other,
            filter,
        } => {
            rewrite_loop_player_ref(player, from);
            rewrite_loop_player_ref(other, from);
            rewrite_loop_filter(filter, from);
        }
        v2::ConditionExpr::ZoneHasCount { filter, zone, .. }
        | v2::ConditionExpr::TopCardMatches { zone, filter } => {
            rewrite_loop_zone_owner(&mut zone.owner, from);
            rewrite_loop_filter(filter, from);
        }
        v2::ConditionExpr::ZoneMetric { zone, .. }
        | v2::ConditionExpr::InZone { zone, .. }
        | v2::ConditionExpr::CastFromZone { zone, .. } => {
            rewrite_loop_zone_owner(&mut zone.owner, from);
        }
        v2::ConditionExpr::PlayerTurnEvent { player, filter, .. } => {
            rewrite_loop_player_ref(player, from);
            if let Some(f) = filter {
                rewrite_loop_filter(f, from);
            }
        }
        v2::ConditionExpr::PlayerHasCounters { player, .. }
        | v2::ConditionExpr::PlayerCheck { player, .. } => {
            rewrite_loop_player_ref(player, from);
        }
        v2::ConditionExpr::PermanentEnteredThisTurn {
            filter, controller, ..
        } => {
            rewrite_loop_player_ref(controller, from);
            rewrite_loop_filter(filter, from);
        }
        v2::ConditionExpr::Not(inner) => rewrite_loop_condition(inner, from),
        v2::ConditionExpr::And(a, b) | v2::ConditionExpr::Or(a, b) => {
            rewrite_loop_condition(a, from);
            rewrite_loop_condition(b, from);
        }
        _ => {}
    }
}

fn value_expr_references_attached_anaphora(expr: &v2::ValueExpr) -> bool {
    match expr {
        v2::ValueExpr::Count(f)
        | v2::ValueExpr::AggregateStat { filter: f, .. }
        | v2::ValueExpr::DistinctCounterKinds(f)
        | v2::ValueExpr::DistinctCardTypesAmong(f) => {
            zone_op::filter_has_attached_to_anaphora(f, false)
        }
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            value_expr_references_attached_anaphora(a) || value_expr_references_attached_anaphora(b)
        }
        v2::ValueExpr::Div { expr: inner, .. } => value_expr_references_attached_anaphora(inner),
        _ => false,
    }
}

fn rewrite_attached_anaphora_in_value_expr(expr: &v2::ValueExpr) -> v2::ValueExpr {
    match expr {
        v2::ValueExpr::Count(f) => {
            v2::ValueExpr::Count(Box::new(zone_op::rewrite_attached_to_plural_anaphora(f)))
        }
        v2::ValueExpr::AggregateStat { op, stat, filter } => v2::ValueExpr::AggregateStat {
            op: *op,
            stat: *stat,
            filter: Box::new(zone_op::rewrite_attached_to_plural_anaphora(filter)),
        },
        v2::ValueExpr::Add(a, b) => v2::ValueExpr::Add(
            Box::new(rewrite_attached_anaphora_in_value_expr(a)),
            Box::new(rewrite_attached_anaphora_in_value_expr(b)),
        ),
        v2::ValueExpr::Sub(a, b) => v2::ValueExpr::Sub(
            Box::new(rewrite_attached_anaphora_in_value_expr(a)),
            Box::new(rewrite_attached_anaphora_in_value_expr(b)),
        ),
        v2::ValueExpr::Mul(a, b) => v2::ValueExpr::Mul(
            Box::new(rewrite_attached_anaphora_in_value_expr(a)),
            Box::new(rewrite_attached_anaphora_in_value_expr(b)),
        ),
        v2::ValueExpr::Div {
            expr: inner,
            denom,
            rounding,
        } => v2::ValueExpr::Div {
            expr: Box::new(rewrite_attached_anaphora_in_value_expr(inner)),
            denom: *denom,
            rounding: *rounding,
        },
        other => other.clone(),
    }
}

fn object_mutation_references_attached_anaphora(obj_mut: &v2::ObjectMutation) -> bool {
    match obj_mut {
        v2::ObjectMutation::PutCounters { count, .. }
        | v2::ObjectMutation::MoveCounters { count, .. }
        | v2::ObjectMutation::DistributeCounters { count, .. } => {
            value_expr_references_attached_anaphora(count)
        }
        v2::ObjectMutation::RemoveCounters {
            count: Some(count), ..
        } => value_expr_references_attached_anaphora(count),
        v2::ObjectMutation::ModifyPT {
            scale: Some(scale), ..
        } => value_expr_references_attached_anaphora(scale),
        v2::ObjectMutation::SetDynamicBasePT {
            power, toughness, ..
        } => {
            value_expr_references_attached_anaphora(power)
                || value_expr_references_attached_anaphora(toughness)
        }
        _ => false,
    }
}

fn rewrite_attached_anaphora_in_object_mutation(
    obj_mut: &v2::ObjectMutation,
) -> v2::ObjectMutation {
    match obj_mut {
        v2::ObjectMutation::PutCounters { kind, count } => v2::ObjectMutation::PutCounters {
            kind: kind.clone(),
            count: rewrite_attached_anaphora_in_value_expr(count),
        },
        v2::ObjectMutation::RemoveCounters {
            kind,
            count: Some(count),
            all,
        } => v2::ObjectMutation::RemoveCounters {
            kind: kind.clone(),
            count: Some(rewrite_attached_anaphora_in_value_expr(count)),
            all: *all,
        },
        v2::ObjectMutation::ModifyPT {
            power,
            toughness,
            scale: Some(scale),
        } => v2::ObjectMutation::ModifyPT {
            power: *power,
            toughness: *toughness,
            scale: Some(Box::new(rewrite_attached_anaphora_in_value_expr(scale))),
        },
        v2::ObjectMutation::SetDynamicBasePT {
            power,
            toughness,
            add_types,
            keep_existing_types,
        } => v2::ObjectMutation::SetDynamicBasePT {
            power: rewrite_attached_anaphora_in_value_expr(power),
            toughness: rewrite_attached_anaphora_in_value_expr(toughness),
            add_types: *add_types,
            keep_existing_types: *keep_existing_types,
        },
        other => other.clone(),
    }
}

fn find_bound_library_zone_owner(
    instructions: &[Instruction],
    slot: BindingId,
) -> Option<PlayerSelector> {
    for ins in instructions.iter().rev() {
        if let Instruction::ZoneOp(spec) = ins
            && spec.bind_moved == Some(slot)
            && let ObjectQuery::ZoneScan {
                zone: QueryZone::Library(owner),
                ..
            } = &spec.source
        {
            return Some((**owner).clone());
        }
    }
    None
}

fn lower_optional_as_yes_no_prompt(
    actor: v2::PlayerRef,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let chooser_rp = atoms::lower_resolving_player(actor, acc, ctx)?;
    let chooser_sel = if chooser_rp == ResolvingPlayer::TargetPlayer
        && let BodyTarget::MultiTarget(spec) = &acc.target
        && let Some(slot) = spec.slots.iter().rev().find(|s| {
            matches!(
                s.kind,
                SingleTargetKind::Player { .. }
                    | SingleTargetKind::PlayerFiltered(_)
                    | SingleTargetKind::AnyTarget(_)
            )
        }) {
        PlayerSelector::Bound(slot.bind_to)
    } else {
        PlayerSelector::Resolving(chooser_rp)
    };
    let prior_moved = ctx.last_moved_binding;
    let prior_unchosen = ctx.last_unchosen_binding;
    let prior_succeeded = ctx.last_succeeded_binding;
    let ok_slot = ctx.alloc_binding()?;

    let mut yes_acc = BodyAcc::new();
    let had_outer_target = acc.target_set;
    if had_outer_target {
        yes_acc.target = acc.target.clone();
        yes_acc.target_set = true;
        yes_acc.target_bounds = acc.target_bounds;
        yes_acc.up_to_one = acc.up_to_one;
        yes_acc.x_target_count = acc.x_target_count;
        yes_acc.up_to_x_target_count = acc.up_to_x_target_count;
    }

    ctx.inside_control_flow_depth += 1;
    let yes_res = lower_effects_into(body, &mut yes_acc, ctx);
    ctx.inside_control_flow_depth -= 1;
    yes_res?;

    if yes_acc.instructions.is_empty() {
        return Err(LoweringError::Unsupported("v2:optional-empty-body"));
    }

    if !had_outer_target && yes_acc.target_set {
        let count = if yes_acc.up_to_x_target_count {
            v2::TargetCount::UpToX
        } else if yes_acc.x_target_count {
            v2::TargetCount::VariableX
        } else if yes_acc.up_to_one {
            v2::TargetCount::UpTo(1)
        } else if let Some((lo, hi)) = yes_acc.target_bounds {
            if lo == 0 && hi == u16::MAX {
                v2::TargetCount::AnyNumber
            } else if lo == 0 {
                v2::TargetCount::UpTo(hi)
            } else if lo == hi {
                v2::TargetCount::Exact(hi)
            } else {
                v2::TargetCount::Exact(1)
            }
        } else {
            v2::TargetCount::Exact(1)
        };
        acc.register_target(yes_acc.target, count)?;
        sync_ctx_target_flags(acc, ctx);
    }
    yes_acc.target = BodyTarget::None;
    yes_acc.target_set = false;
    yes_acc.target_bounds = None;
    yes_acc.up_to_one = false;
    yes_acc.x_target_count = false;
    yes_acc.up_to_x_target_count = false;

    if ctx.last_succeeded_binding != prior_succeeded
        && let Some(b_ok) = ctx.last_succeeded_binding
    {
        let skip = yes_acc.instructions.len() + 2;
        yes_acc.push(Instruction::BranchCondition {
            condition: Box::new(EngineConditionExpr::BoundBool(b_ok)),
            destination: skip,
        });
        yes_acc.push(Instruction::BindEnv {
            binding: ok_slot,
            value: Box::new(ExecValue::Bool(true)),
        });
    } else {
        yes_acc.push(Instruction::BindEnv {
            binding: ok_slot,
            value: Box::new(ExecValue::Bool(true)),
        });
    }

    let yes_body = yes_acc.into_body()?;
    let no_body = ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::BindEnv {
            binding: ok_slot,
            value: Box::new(ExecValue::Bool(false)),
        }],
    );

    acc.push(Instruction::BindEnv {
        binding: ok_slot,
        value: Box::new(ExecValue::Bool(false)),
    });
    if let Some(mid) = ctx.last_moved_binding
        && Some(mid) != prior_moved
    {
        acc.push(Instruction::BindEnv {
            binding: mid,
            value: Box::new(ExecValue::Objects(Vec::new())),
        });
    }
    if let (Some(src), Some(uid)) = (prior_moved, ctx.last_unchosen_binding)
        && Some(uid) != prior_unchosen
    {
        let mut init_spec = ZoneOpSpec::move_all(ObjectQuery::Bound(src), EngineZoneDest::None);
        init_spec.bind_moved = Some(uid);
        acc.push(Instruction::ZoneOp(Box::new(init_spec)));
    }
    let bind_to = ctx.alloc_binding()?;
    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
        chooser: chooser_sel,
        domain: PromptDomain::Options {
            labels: vec!["Yes".to_string(), "No".to_string()],
            min: 1,
            max: 1,
            allow_repeat: false,
            secret: false,
            exclude_used_on_source: false,
            dynamic_count: None,
        },
        category: ChoiceCategory::Generic,
        bind_to,
        bind_unchosen: None,
        tag_partition: None,
        auto_resolve_trivial: false,
        option_branches: vec![yes_body, no_body],
    })));
    ctx.last_succeeded_binding = Some(ok_slot);
    Ok(())
}

fn extract_sacrifice_self_and_mana_pair<'a>(
    body: &'a [v2::Effect],
    payer_v2: v2::PlayerRef,
) -> Option<&'a v2::Cost> {
    let [e1, e2] = body else {
        return None;
    };
    let as_mana = |e: &'a v2::Effect| match e {
        v2::Effect::MutatePlayer {
            player,
            mutation:
                v2::PlayerMutation::PayCost(cost @ (v2::Cost::Mana(_) | v2::Cost::ScaledMana { .. })),
            duration,
        } if (*player == payer_v2
            || *player == v2::PlayerRef::You
            || *player == v2::PlayerRef::ThatPlayer)
            && matches!(duration, v2::Duration::Instant | v2::Duration::Permanent)
            && !is_energy_only_mana_cost(cost) =>
        {
            Some(cost)
        }
        _ => None,
    };
    let is_sac_self = |e: &v2::Effect| {
        matches!(
            e,
            v2::Effect::ZoneOp {
                actor,
                op: v2::ZoneOpKind::Sacrifice,
                subject: v2::SubjectRef::SelfObject,
                from,
                to: None,
                modifiers,
                except: None,
                count: None,
            } if (*actor == payer_v2
                || *actor == v2::PlayerRef::You
                || *actor == v2::PlayerRef::ThatPlayer)
                && from.iter().all(|z| z.zone == v2::ZoneKind::Battlefield)
                && !modifiers.tapped
                && !modifiers.attacking
                && !modifiers.face_down
                && !modifiers.transformed
                && modifiers.with_counter.is_none()
                && modifiers.attached_to.is_none()
        )
    };
    if let Some(mc) = as_mana(e1)
        && is_sac_self(e2)
    {
        return Some(mc);
    }
    if is_sac_self(e1)
        && let Some(mc) = as_mana(e2)
    {
        return Some(mc);
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn lower_optional_sacrifice_self_and_mana_payment(
    payer: v2::PlayerRef,
    mana_cost: &v2::Cost,
    paid_body: Option<&[v2::Effect]>,
    declined_body: Option<&[v2::Effect]>,
    reflexive: bool,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if ctx.is_spell_body {
        return Err(LoweringError::Unsupported(
            "v2:optional-nested-control-flow",
        ));
    }
    let (options, extra_generic) = zone_op::lower_unless_mana_cost_options(mana_cost, ctx)?;
    let payer_rp = atoms::lower_resolving_player(payer, acc, ctx)?;
    let payer_sel = PlayerSelector::Resolving(payer_rp);
    let paid_slot = ctx.alloc_binding()?;
    acc.push(Instruction::BindEnv {
        binding: paid_slot,
        value: Box::new(ExecValue::Bool(false)),
    });
    let guard_idx = acc.instructions.len();
    acc.push(Instruction::BranchCondition {
        condition: Box::new(EngineConditionExpr::NonEmpty(Box::new(ObjectQuery::zone(
            QueryZone::BattlefieldControlledBy(Box::new(payer_sel)),
            EngineObjectFilter::self_object(),
        )))),
        destination: 0,
    });
    let mut sac_spec = ZoneOpSpec::move_all(
        ObjectQuery::Source,
        EngineZoneDest::Graveyard {
            semantics: GraveyardSemantics::Sacrifice,
        },
    );
    sac_spec.bind_succeeded = Some(paid_slot);
    if options.len() == 1 {
        let fixed = options.into_iter().next().unwrap_or_else(ManaCost::free);
        let mana_idx = acc.instructions.len();
        acc.push(Instruction::PromptChoice(Box::new(
            PromptChoiceSpec::offer_dynamic_mana_payment(
                payer_rp,
                fixed,
                extra_generic,
                mana_idx + 1,
                mana_idx + 2,
            ),
        )));
        acc.push(Instruction::ZoneOp(Box::new(sac_spec)));
    } else {
        let mana_paid_slot = ctx.alloc_binding()?;
        emit_hybrid_mana_payment_choice(
            payer_rp,
            options,
            extra_generic,
            mana_paid_slot,
            acc,
            ctx,
        )?;
        let sac_branch = acc.instructions.len();
        acc.push(Instruction::BranchCondition {
            condition: Box::new(EngineConditionExpr::BoundBool(mana_paid_slot)),
            destination: sac_branch + 2,
        });
        acc.push(Instruction::ZoneOp(Box::new(sac_spec)));
    }
    let after_cost = acc.instructions.len();
    if let Some(Instruction::BranchCondition { destination, .. }) =
        acc.instructions.get_mut(guard_idx)
    {
        *destination = after_cost;
    }
    lower_optional_paid_declined_from_flag(paid_slot, paid_body, declined_body, reflexive, acc, ctx)
}

fn value_expr_uses_energy_paid_this_way(expr: &v2::ValueExpr) -> bool {
    match expr {
        v2::ValueExpr::PriorActionCount(
            v2::PriorActionKind::DealtDamageThisWay
            | v2::PriorActionKind::EnergyPaidThisWay
            | v2::PriorActionKind::ThatMany,
        ) => true,
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            value_expr_uses_energy_paid_this_way(a) || value_expr_uses_energy_paid_this_way(b)
        }
        v2::ValueExpr::Div { expr: inner, .. } => value_expr_uses_energy_paid_this_way(inner),
        _ => false,
    }
}

fn effect_uses_energy_paid_this_way(eff: &v2::Effect) -> bool {
    match eff {
        v2::Effect::DealDamage { amount, .. }
        | v2::Effect::AdjustLife { amount, .. }
        | v2::Effect::CreateToken { count: amount, .. }
        | v2::Effect::CopyObject { count: amount, .. } => {
            value_expr_uses_energy_paid_this_way(amount)
        }
        v2::Effect::ZoneOp { count, .. } => count
            .as_ref()
            .is_some_and(|cs| value_expr_uses_energy_paid_this_way(&cs.count)),
        v2::Effect::MutateObject { mutation, .. } => match mutation {
            v2::ObjectMutation::PutCounters { count, .. }
            | v2::ObjectMutation::MoveCounters { count, .. }
            | v2::ObjectMutation::DistributeCounters { count, .. } => {
                value_expr_uses_energy_paid_this_way(count)
            }
            v2::ObjectMutation::ModifyPT {
                scale: Some(scale), ..
            } => value_expr_uses_energy_paid_this_way(scale),
            _ => false,
        },
        v2::Effect::MutatePlayer {
            mutation:
                v2::PlayerMutation::GainCounters { count, .. }
                | v2::PlayerMutation::ScaledAction { amount: count, .. },
            ..
        } => value_expr_uses_energy_paid_this_way(count),
        _ => false,
    }
}

fn rewrite_energy_paid_in_value_expr(expr: &mut v2::ValueExpr) {
    match expr {
        v2::ValueExpr::PriorActionCount(
            v2::PriorActionKind::DealtDamageThisWay
            | v2::PriorActionKind::EnergyPaidThisWay
            | v2::PriorActionKind::ThatMany,
        ) => {
            *expr = v2::ValueExpr::Var(v2::VarName::X);
        }
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            rewrite_energy_paid_in_value_expr(a);
            rewrite_energy_paid_in_value_expr(b);
        }
        v2::ValueExpr::Div { expr: inner, .. } => rewrite_energy_paid_in_value_expr(inner),
        _ => {}
    }
}

fn rewrite_energy_paid_in_effect(eff: &mut v2::Effect) {
    match eff {
        v2::Effect::DealDamage { amount, .. }
        | v2::Effect::AdjustLife { amount, .. }
        | v2::Effect::CreateToken { count: amount, .. }
        | v2::Effect::CopyObject { count: amount, .. } => {
            rewrite_energy_paid_in_value_expr(amount);
        }
        v2::Effect::ZoneOp {
            count: Some(cs), ..
        } => rewrite_energy_paid_in_value_expr(&mut cs.count),
        v2::Effect::MutateObject { mutation, .. } => match mutation {
            v2::ObjectMutation::PutCounters { count, .. }
            | v2::ObjectMutation::MoveCounters { count, .. }
            | v2::ObjectMutation::DistributeCounters { count, .. } => {
                rewrite_energy_paid_in_value_expr(count);
            }
            v2::ObjectMutation::ModifyPT {
                scale: Some(scale), ..
            } => rewrite_energy_paid_in_value_expr(scale),
            _ => {}
        },
        v2::Effect::MutatePlayer {
            mutation:
                v2::PlayerMutation::GainCounters { count, .. }
                | v2::PlayerMutation::ScaledAction { amount: count, .. },
            ..
        } => rewrite_energy_paid_in_value_expr(count),
        _ => {}
    }
}

fn try_lower_pay_any_amount_energy(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<BindingId>> {
    if ctx.bound_x_slot.is_some() {
        return Ok(None);
    }
    let v2::Effect::Optional { actor, body } = &effects[i] else {
        return Ok(None);
    };
    if zone_op::is_multi_player_ref(*actor) {
        return Ok(None);
    }
    let [
        v2::Effect::MutatePlayer {
            player,
            mutation:
                v2::PlayerMutation::PayCost(v2::Cost::PayEnergy(v2::ValueExpr::Var(v2::VarName::X))),
            duration: v2::Duration::Instant | v2::Duration::Permanent,
        },
    ] = body.as_slice()
    else {
        return Ok(None);
    };
    if *player != *actor && *player != v2::PlayerRef::You {
        return Ok(None);
    }
    if !effects
        .get(i + 1)
        .is_some_and(effect_uses_energy_paid_this_way)
    {
        return Ok(None);
    }
    let rp = atoms::lower_resolving_player(*actor, acc, ctx)?;
    let ps = PlayerSelector::Resolving(rp);
    let slot = ctx.alloc_binding()?;
    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
        chooser: ps.clone(),
        domain: PromptDomain::Number {
            min: Box::new(EngineValueExpr::literal(0)),
            max: Box::new(EngineValueExpr::counters(
                CounterSubjectRef::PlayerCounter(rp, EngineCounterKind::Energy),
                Some(EngineCounterKind::Energy),
            )),
        },
        category: ChoiceCategory::Generic,
        bind_to: slot,
        bind_unchosen: None,
        tag_partition: None,
        auto_resolve_trivial: true,
        option_branches: Vec::new(),
    })));
    acc.push(Instruction::MutatePlayer(Box::new(
        MutatePlayerSpec::pay_counter(
            ps,
            EngineCounterKind::Energy,
            EngineValueExpr::BoundInt(slot),
        ),
    )));
    ctx.last_energy_paid = true;
    Ok(Some(slot))
}

fn rewrite_prevented_amount_in_value_expr(expr: &mut v2::ValueExpr) {
    match expr {
        v2::ValueExpr::PriorActionCount(
            v2::PriorActionKind::DealtDamageThisWay | v2::PriorActionKind::ThatMany,
        ) => {
            *expr = v2::ValueExpr::PriorActionCount(v2::PriorActionKind::DamagePreventedThisWay);
        }
        v2::ValueExpr::Add(a, b)
        | v2::ValueExpr::Sub(a, b)
        | v2::ValueExpr::Mul(a, b)
        | v2::ValueExpr::DifferenceBetween(a, b) => {
            rewrite_prevented_amount_in_value_expr(a);
            rewrite_prevented_amount_in_value_expr(b);
        }
        v2::ValueExpr::Div { expr: inner, .. } => rewrite_prevented_amount_in_value_expr(inner),
        _ => {}
    }
}

fn rewrite_prevented_amount_in_effects(effects: &mut [v2::Effect]) {
    for eff in effects {
        match eff {
            v2::Effect::AdjustLife { amount, .. }
            | v2::Effect::DealDamage { amount, .. }
            | v2::Effect::CreateToken { count: amount, .. }
            | v2::Effect::CopyObject { count: amount, .. } => {
                rewrite_prevented_amount_in_value_expr(amount);
            }
            v2::Effect::ZoneOp {
                count: Some(cs), ..
            } => rewrite_prevented_amount_in_value_expr(&mut cs.count),
            v2::Effect::MutateObject { mutation, .. } => match mutation {
                v2::ObjectMutation::PutCounters { count, .. }
                | v2::ObjectMutation::MoveCounters { count, .. }
                | v2::ObjectMutation::DistributeCounters { count, .. } => {
                    rewrite_prevented_amount_in_value_expr(count);
                }
                v2::ObjectMutation::ModifyPT {
                    scale: Some(scale), ..
                } => rewrite_prevented_amount_in_value_expr(scale),
                _ => {}
            },
            v2::Effect::MutatePlayer {
                mutation:
                    v2::PlayerMutation::GainCounters { count, .. }
                    | v2::PlayerMutation::ScaledAction { amount: count, .. },
                ..
            } => rewrite_prevented_amount_in_value_expr(count),
            _ => {}
        }
    }
}

fn is_supported_inline_prevent_player_selector(sel: &PlayerSelector) -> bool {
    matches!(
        sel,
        PlayerSelector::Resolving(_)
            | PlayerSelector::Fixed(_)
            | PlayerSelector::Group(
                AffectedPlayers::One(_)
                    | AffectedPlayers::EachPlayer
                    | AffectedPlayers::EachOpponent
                    | AffectedPlayers::EachOtherPlayer
            )
            | PlayerSelector::EachOtherOpponent
    )
}

fn is_supported_inline_prevent_query_zone(zone: &QueryZone) -> bool {
    match zone {
        QueryZone::Battlefield | QueryZone::Exile => true,
        QueryZone::BattlefieldControlledBy(p)
        | QueryZone::Library(p)
        | QueryZone::Graveyard(p)
        | QueryZone::Hand(p)
        | QueryZone::ExileOwnedBy(p) => is_supported_inline_prevent_player_selector(p),
        _ => false,
    }
}

fn is_supported_inline_prevent_object_query(query: &ObjectQuery) -> bool {
    use spellwake_engine::toolbox::QuerySlice;
    match query {
        ObjectQuery::Empty
        | ObjectQuery::Fixed(_)
        | ObjectQuery::Source
        | ObjectQuery::LastMoved
        | ObjectQuery::Revealed
        | ObjectQuery::Bound(_)
        | ObjectQuery::BoundFiltered { .. } => true,
        ObjectQuery::EffectSubject(subject) => matches!(
            subject.as_ref(),
            EffectSubject::AbilitySource | EffectSubject::Matching(_)
        ),
        ObjectQuery::ZoneScan { zone, slice, .. } => {
            is_supported_inline_prevent_query_zone(zone)
                && matches!(
                    slice,
                    QuerySlice::All | QuerySlice::Top(_) | QuerySlice::Bottom(_)
                )
        }
        ObjectQuery::Filtered { source, .. } | ObjectQuery::Take { source, .. } => {
            is_supported_inline_prevent_object_query(source)
        }
        ObjectQuery::Difference(a, b) | ObjectQuery::Intersect(a, b) => {
            is_supported_inline_prevent_object_query(a)
                && is_supported_inline_prevent_object_query(b)
        }
        ObjectQuery::Union(qs) => qs.iter().all(is_supported_inline_prevent_object_query),
        _ => false,
    }
}

fn is_supported_inline_prevent_condition(cond: &EngineConditionExpr) -> bool {
    match cond {
        EngineConditionExpr::Always(_)
        | EngineConditionExpr::BoundBool(_)
        | EngineConditionExpr::Resolution(_)
        | EngineConditionExpr::Compare { .. } => true,
        EngineConditionExpr::NonEmpty(q)
        | EngineConditionExpr::AllMatch { query: q, .. }
        | EngineConditionExpr::AnyMatch { query: q, .. } => {
            is_supported_inline_prevent_object_query(q)
        }
        EngineConditionExpr::Not(inner) => is_supported_inline_prevent_condition(inner),
        EngineConditionExpr::And(cs) | EngineConditionExpr::Or(cs) => {
            cs.iter().all(is_supported_inline_prevent_condition)
        }
        EngineConditionExpr::RoomDoorUnlocked(_)
        | EngineConditionExpr::ClassLevel { .. }
        | EngineConditionExpr::SelectorCount { .. }
        | EngineConditionExpr::AttachedHostMatches(_)
        | EngineConditionExpr::PreviousTurnCasts(_)
        | EngineConditionExpr::TriggeringAbilityNotMana
        | EngineConditionExpr::ControlsMeldPair
        | EngineConditionExpr::ControlsSameNameCount { .. }
        | EngineConditionExpr::AnyOpponentLostLifeAtLeast(_)
        | EngineConditionExpr::TurnDamageSources { .. } => true,
        EngineConditionExpr::HasTag { .. } | EngineConditionExpr::TargetIsPlayer => false,
    }
}

fn is_inline_prevent_followup_body_supported(body: &ExecutableBody) -> bool {
    use spellwake_engine::{
        characteristics::{StaticContinuousAbility as Sca, StaticDrawRule as Sdr},
        program::TemporaryRuleKind as Trk,
        toolbox::{ContinuousPayload as Cp, ObjectMutation, TapStateOp, ZoneDest, ZoneSelection},
    };
    if body.target != BodyTarget::None || body.instructions.is_empty() {
        return false;
    }
    body.instructions.iter().all(|ins| match ins {
        Instruction::BranchCondition { condition, .. } => {
            is_supported_inline_prevent_condition(condition)
        }
        Instruction::Jump { .. }
        | Instruction::DrawCards(_)
        | Instruction::AdjustLife(_)
        | Instruction::MutatePlayer(_)
        | Instruction::DealDamage(_) => true,
        Instruction::ZoneOp(spec) => {
            matches!(spec.selection, ZoneSelection::All)
                && is_supported_inline_prevent_object_query(&spec.source)
                && spec.bind_snapshots.is_none()
                && spec.shuffle_library.is_none()
                && match &spec.destination {
                    ZoneDest::None
                    | ZoneDest::RevealOnly
                    | ZoneDest::Graveyard { .. }
                    | ZoneDest::Hand => true,
                    ZoneDest::LookOnly { viewer } => {
                        is_supported_inline_prevent_player_selector(viewer)
                    }
                    ZoneDest::Exile {
                        delayed_return: None,
                        viewer,
                        ..
                    } => viewer
                        .as_ref()
                        .is_none_or(is_supported_inline_prevent_player_selector),
                    ZoneDest::Library { position } => matches!(
                        position,
                        LibraryOrderPos::Top
                            | LibraryOrderPos::Bottom
                            | LibraryOrderPos::BottomRandom
                            | LibraryOrderPos::NthFromTop(_)
                    ),
                    _ => false,
                }
        }
        Instruction::MutateObject(spec) => {
            matches!(spec.selection, ZoneSelection::All)
                && is_supported_inline_prevent_object_query(&spec.source)
                && matches!(
                    &spec.op,
                    ObjectMutation::Counters(
                        CounterOp::Add { .. }
                            | CounterOp::Remove { kind: Some(_), .. }
                            | CounterOp::Clear { kind: Some(_) }
                    ) | ObjectMutation::TapState(TapStateOp::Set(_))
                )
        }
        Instruction::ApplyContinuous(spec) => match &spec.payload {
            Cp::TemporaryRule(rule) => {
                matches!(rule.as_ref(), Trk::DamageCantBePrevented)
                    || matches!(
                        rule.as_ref(),
                        Trk::TemporaryStatic {
                            ability,
                            condition: None,
                            one_shot: false,
                            ..
                        } if matches!(
                            ability.as_ref(),
                            Sca::DrawRule {
                                rule: Sdr::NoMaximumHandSize,
                                ..
                            }
                        )
                    )
            }
            Cp::PlayPermission { player, .. } => {
                spec.condition.is_none()
                    && spec.as_emblem.is_none()
                    && !spec.one_shot
                    && is_supported_inline_prevent_player_selector(player)
                    && spec
                        .selector
                        .as_ref()
                        .is_some_and(is_supported_inline_prevent_object_query)
            }
            _ => false,
        },
        Instruction::CreateTokens { creations } => creations.iter().all(|c| {
            c.base_size.is_none()
                && matches!(
                    c.recipients,
                    TokenRecipients::Controller
                        | TokenRecipients::EachPlayer
                        | TokenRecipients::EachOpponent
                        | TokenRecipients::Player(_)
                )
        }),
        _ => false,
    })
}

fn lower_non_target_prevent_followup_recipient(
    target: Option<&v2::SubjectRef>,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<StaticDamageRecipient>> {
    match target {
        None => Ok(Some(StaticDamageRecipient::Any)),
        Some(v2::SubjectRef::Player(v2::PlayerRef::You)) => {
            Ok(Some(StaticDamageRecipient::Controller))
        }
        Some(v2::SubjectRef::Player(v2::PlayerRef::EachOpponent)) => {
            Ok(Some(StaticDamageRecipient::Opponents))
        }
        Some(v2::SubjectRef::Player(v2::PlayerRef::EachPlayer)) => {
            Ok(Some(StaticDamageRecipient::Players))
        }
        Some(v2::SubjectRef::SelfObject) if !ctx.is_spell_body => {
            Ok(Some(StaticDamageRecipient::SelfObject))
        }
        Some(v2::SubjectRef::Anaphora(
            v2::AnaphoraRef::EnchantedCreature
            | v2::AnaphoraRef::EnchantedPermanent
            | v2::AnaphoraRef::EquippedCreature,
        )) if !ctx.is_spell_body => Ok(Some(StaticDamageRecipient::AttachedHost)),
        Some(v2::SubjectRef::Each(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Group(f)) => {
            let ef = filter::lower_object_filter(f, ctx)?;
            if ef.has_target_player() || ef.uses_target_permanent() {
                return Ok(None);
            }
            Ok(Some(StaticDamageRecipient::MatchingPermanent(ef)))
        }
        Some(v2::SubjectRef::Compound(parts)) if parts.len() == 2 => {
            let has_you = parts
                .iter()
                .any(|p| matches!(p, v2::SubjectRef::Player(v2::PlayerRef::You)));
            let other = parts
                .iter()
                .find(|p| !matches!(p, v2::SubjectRef::Player(v2::PlayerRef::You)));
            if has_you
                && let Some(
                    v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f),
                ) = other
                && f.controller == Some(ast::ControllerRelation::You)
                && f.forbidden_types.is_empty()
                && f.subtypes.is_empty()
                && f.any_colors.is_empty()
                && f.predicates.is_empty()
                && f.flags.is_empty()
            {
                if f.any_permanent && f.all_types.is_empty() && f.any_types.is_empty() {
                    return Ok(Some(StaticDamageRecipient::ControllerOrControlledPermanent));
                }
                if (f.all_types == ast::CardTypeMask::CREATURE && f.any_types.is_empty())
                    || (f.any_types == ast::CardTypeMask::CREATURE && f.all_types.is_empty())
                {
                    return Ok(Some(StaticDamageRecipient::ControllerOrControlledCreatures));
                }
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

fn try_fuse_prevent_damage_followup(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    if let Some(next_i) = try_fuse_prevent_damage_static_followup(effects, i, acc, ctx)? {
        return Ok(Some(next_i));
    }
    try_fuse_prevent_damage_shield_followup(effects, i, acc, ctx)
}

fn fold_prevented_damage_loop_effects(
    expr: &v2::ValueExpr,
    loop_body: &[v2::Effect],
) -> Option<Vec<v2::Effect>> {
    match loop_body {
        [
            v2::Effect::CreateToken {
                controller,
                count,
                spec,
                modifiers,
            },
        ] if value::lower_value_const(count) == Some(1) => Some(vec![v2::Effect::CreateToken {
            controller: *controller,
            count: expr.clone(),
            spec: spec.clone(),
            modifiers: modifiers.clone(),
        }]),
        [
            v2::Effect::ZoneOp {
                actor,
                op,
                subject,
                from,
                to,
                modifiers,
                except,
                count: Some(cs),
            },
        ] if value::lower_value_const(&cs.count) == Some(1) => {
            let mut scaled_cs = cs.clone();
            scaled_cs.count = expr.clone();
            Some(vec![v2::Effect::ZoneOp {
                actor: *actor,
                op: op.clone(),
                subject: subject.clone(),
                from: from.clone(),
                to: to.clone(),
                modifiers: modifiers.clone(),
                except: except.clone(),
                count: Some(scaled_cs),
            }])
        }
        [v2::Effect::AdjustLife { player, amount, op }]
            if value::lower_value_const(amount) == Some(1) =>
        {
            Some(vec![v2::Effect::AdjustLife {
                player: *player,
                amount: expr.clone(),
                op: *op,
            }])
        }
        _ => None,
    }
}

fn try_fuse_prevent_damage_shield_followup(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    let v2::Effect::PreventDamage {
        amount,
        combat_only,
        source,
        target,
        duration,
    } = &effects[i]
    else {
        return Ok(None);
    };
    let Some(next_eff) = effects.get(i + 1) else {
        return Ok(None);
    };
    let is_candidate = match next_eff {
        v2::Effect::BranchCondition {
            condition:
                v2::ConditionExpr::PriorActionMatched {
                    action: v2::PriorActionKind::DamagePreventedThisWay,
                    filter,
                },
            else_body,
            ..
        } if filter.is_empty() && else_body.is_empty() => true,
        v2::Effect::ReflexiveTrigger(_) => true,
        v2::Effect::DelayedTrigger {
            trigger: v2::DelayedTriggerKind::WhenDamagePrevented,
            ..
        } => true,
        v2::Effect::ForEach {
            over: v2::ForEachDomain::Count(expr) | v2::ForEachDomain::EachUnitOfValue(expr),
            ..
        } if value_expr_uses_damage_prevented_this_way(expr) => true,
        _ => false,
    };
    if !is_candidate {
        return Ok(None);
    }

    let saved_ctx = CtxFlowSnapshot::capture(ctx);
    let mut temp_acc = BodyAcc::new();
    let lower_res = lower_prevent_damage(
        amount.as_ref(),
        *combat_only,
        source.as_ref(),
        target.as_ref(),
        duration,
        &mut temp_acc,
        ctx,
    );
    if lower_res.is_err() {
        saved_ctx.restore(ctx);
        return Ok(None);
    }
    let Ok([Instruction::ApplyContinuous(mut spec)]) =
        <[Instruction; 1]>::try_from(temp_acc.instructions)
    else {
        saved_ctx.restore(ctx);
        return Ok(None);
    };
    let ContinuousPayload::TemporaryRule(ref mut rule) = spec.payload else {
        saved_ctx.restore(ctx);
        return Ok(None);
    };
    let TemporaryRuleKind::PreventDamageShield {
        recipient,
        followup: shield_followup,
        ..
    } = rule.as_mut()
    else {
        saved_ctx.restore(ctx);
        return Ok(None);
    };
    let recipient_copy = *recipient;
    let recipient_is_permanent = matches!(
        recipient_copy,
        StaticDamageRecipient::SelfObject
            | StaticDamageRecipient::AttachedHost
            | StaticDamageRecipient::TargetObject
            | StaticDamageRecipient::BoundTarget(_)
            | StaticDamageRecipient::ControlledCreatures
            | StaticDamageRecipient::Creatures
            | StaticDamageRecipient::OpponentCreatures
            | StaticDamageRecipient::MatchingPermanent(_)
    );
    let is_counter_recipient_subj = |subj: &v2::SubjectRef| {
        matches!(
            subj,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject
            )
        ) || matches!(
            (subj, recipient_copy),
            (
                v2::SubjectRef::SelfObject,
                StaticDamageRecipient::SelfObject
            )
        )
    };

    let mut followup_target: Option<BodyTarget> = None;
    let followup: DamagePreventFollowup = match next_eff {
        v2::Effect::ForEach {
            over: v2::ForEachDomain::Count(expr) | v2::ForEachDomain::EachUnitOfValue(expr),
            body,
        } if matches!(
            expr,
            v2::ValueExpr::PriorActionCount(v2::PriorActionKind::DamagePreventedThisWay)
        ) =>
        {
            if recipient_is_permanent
                && let [
                    v2::Effect::MutateObject {
                        subject,
                        mutation:
                            v2::ObjectMutation::PutCounters {
                                kind,
                                count: v2::ValueExpr::Const(1),
                            },
                        duration: v2::Duration::Instant | v2::Duration::Permanent,
                    },
                ] = body.as_slice()
                && is_counter_recipient_subj(subject)
                && let Ok(ek) = atoms::lower_counter_kind(kind)
                && ek.is_permanent()
            {
                DamagePreventFollowup::PutCountersOnRecipient {
                    kind: ek,
                    per_prevented: true,
                }
            } else if let Some(folded) = fold_prevented_damage_loop_effects(expr, body) {
                let mut rewritten = folded;
                rewrite_prevented_amount_in_effects(&mut rewritten);
                let Ok(body) = lower_effect_body(&rewritten, ctx) else {
                    saved_ctx.restore(ctx);
                    return Ok(None);
                };
                if !is_inline_prevent_followup_body_supported(&body) {
                    saved_ctx.restore(ctx);
                    return Ok(None);
                }
                DamagePreventFollowup::InlineBody(Box::new(body))
            } else {
                saved_ctx.restore(ctx);
                return Ok(None);
            }
        }
        v2::Effect::BranchCondition { then_body, .. }
        | v2::Effect::ReflexiveTrigger(then_body)
        | v2::Effect::DelayedTrigger {
            trigger: v2::DelayedTriggerKind::WhenDamagePrevented,
            body: then_body,
        } => {
            let mut rewritten = then_body.clone();
            rewrite_prevented_amount_in_effects(&mut rewritten);
            let prev_in_trigger = ctx.in_trigger;
            ctx.in_trigger = true;
            let body_res = lower_effect_body(&rewritten, ctx);
            ctx.in_trigger = prev_in_trigger;
            let Ok(mut body) = body_res else {
                saved_ctx.restore(ctx);
                return Ok(None);
            };
            if body.target != BodyTarget::None && !temp_acc.target_set && !acc.target_set {
                followup_target = Some(std::mem::replace(&mut body.target, BodyTarget::None));
            }
            if !is_inline_prevent_followup_body_supported(&body) {
                saved_ctx.restore(ctx);
                return Ok(None);
            }
            DamagePreventFollowup::InlineBody(Box::new(body))
        }
        _ => {
            saved_ctx.restore(ctx);
            return Ok(None);
        }
    };

    if temp_acc.target_set {
        if let Err(err) = acc.register_target(temp_acc.target, v2::TargetCount::Exact(1)) {
            saved_ctx.restore(ctx);
            return Err(err);
        }
        sync_ctx_target_flags(acc, ctx);
    }
    if let Some(ft) = followup_target {
        if let Err(err) = acc.register_target(ft, v2::TargetCount::Exact(1)) {
            saved_ctx.restore(ctx);
            return Err(err);
        }
        sync_ctx_target_flags(acc, ctx);
    }
    *shield_followup = Some(Box::new(followup));
    acc.push(Instruction::ApplyContinuous(spec));
    Ok(Some(i + 2))
}

fn try_fuse_prevent_damage_static_followup(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    let v2::Effect::PreventDamage {
        amount: None,
        combat_only,
        source,
        target,
        duration,
    } = &effects[i]
    else {
        return Ok(None);
    };
    let Some(next_eff) = effects.get(i + 1) else {
        return Ok(None);
    };

    // Only trigger fusion when `next_eff` is an explicit damage-prevented followup.
    let is_prevent_followup_candidate = match next_eff {
        v2::Effect::BranchCondition {
            condition:
                v2::ConditionExpr::PriorActionMatched {
                    action: v2::PriorActionKind::DamagePreventedThisWay,
                    filter,
                },
            else_body,
            ..
        } if filter.is_empty() && else_body.is_empty() => true,
        v2::Effect::ReflexiveTrigger(_) => true,
        v2::Effect::ForEach {
            over: v2::ForEachDomain::Count(expr) | v2::ForEachDomain::EachUnitOfValue(expr),
            ..
        } if value_expr_uses_damage_prevented_this_way(expr) => true,
        v2::Effect::MutateObject {
            mutation: v2::ObjectMutation::PutCounters { count, .. },
            ..
        } if value_expr_uses_damage_prevented_this_way(count) => true,
        _ => false,
    };
    if !is_prevent_followup_candidate {
        return Ok(None);
    }

    // `StaticDamageRule::ModifyDamage` only supports filter-based sources (not ChosenSource / target).
    let (src_filter, src_ctrl) = match source {
        None => (None, PlayerRelation::AnyParticipant),
        Some(v2::SubjectRef::SelfObject) if !ctx.is_spell_body => (
            Some(EngineObjectFilter::self_object()),
            PlayerRelation::AnyParticipant,
        ),
        Some(v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f))
            if is_chosen_damage_source_filter(f, ctx).is_none() =>
        {
            let mut cleaned = (**f).clone();
            let rel = match cleaned.controller.take() {
                None => PlayerRelation::AnyParticipant,
                Some(ast::ControllerRelation::You) => PlayerRelation::Controller,
                Some(
                    ast::ControllerRelation::Opponent
                    | ast::ControllerRelation::Opponents
                    | ast::ControllerRelation::NotYou,
                ) => PlayerRelation::Opponent,
                Some(_) => return Ok(None),
            };
            let is_unconstrained = !cleaned.is_ability
                && !cleaned.any_permanent
                && !cleaned.any_spell
                && !cleaned.any_card
                && cleaned.all_types.is_empty()
                && cleaned.any_types.is_empty()
                && cleaned.forbidden_types.is_empty()
                && cleaned.required_supertypes.is_empty()
                && cleaned.forbidden_supertypes.is_empty()
                && cleaned.subtypes.is_empty()
                && cleaned.forbidden_subtypes.is_empty()
                && cleaned.any_colors.is_empty()
                && cleaned.forbidden_colors.is_empty()
                && cleaned.color_arity.is_none()
                && cleaned.controller.is_none()
                && cleaned.owner.is_none()
                && cleaned.zones.is_empty()
                && cleaned.combat.is_none()
                && cleaned.tapped.is_none()
                && cleaned.token.is_none()
                && cleaned.required_keywords.is_empty()
                && cleaned.forbidden_keywords.is_empty()
                && cleaned.stat_bounds.is_empty()
                && cleaned.flags.is_empty()
                && cleaned.predicates.is_empty();
            let ef = if is_unconstrained {
                None
            } else {
                let lowered = filter::lower_object_filter(&cleaned, ctx)?;
                if lowered.has_target_player() || lowered.uses_target_permanent() {
                    return Ok(None);
                }
                Some(lowered)
            };
            (ef, rel)
        }
        _ => return Ok(None),
    };

    let Some(recipient) = lower_non_target_prevent_followup_recipient(target.as_ref(), ctx)? else {
        return Ok(None);
    };
    let dur = match duration {
        v2::Duration::Instant => ResolvedDuration::UntilEndOfTurn,
        other => atoms::lower_duration_with_ctx(other, ctx)?,
    };

    let recipient_is_permanent = matches!(
        recipient,
        StaticDamageRecipient::SelfObject
            | StaticDamageRecipient::AttachedHost
            | StaticDamageRecipient::ControlledCreatures
            | StaticDamageRecipient::Creatures
            | StaticDamageRecipient::OpponentCreatures
            | StaticDamageRecipient::MatchingPermanent(_)
    );
    let is_counter_recipient_subj = |subj: &v2::SubjectRef| {
        matches!(
            subj,
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject
            )
        ) || matches!(
            (subj, &recipient),
            (
                v2::SubjectRef::SelfObject,
                StaticDamageRecipient::SelfObject
            )
        )
    };

    let followup: DamagePreventFollowup = match next_eff {
        v2::Effect::ForEach {
            over: v2::ForEachDomain::Count(expr) | v2::ForEachDomain::EachUnitOfValue(expr),
            body,
        } if recipient_is_permanent
            && matches!(
                expr,
                v2::ValueExpr::PriorActionCount(v2::PriorActionKind::DamagePreventedThisWay)
            ) =>
        {
            let [
                v2::Effect::MutateObject {
                    subject,
                    mutation:
                        v2::ObjectMutation::PutCounters {
                            kind,
                            count: v2::ValueExpr::Const(1),
                        },
                    duration: v2::Duration::Instant | v2::Duration::Permanent,
                },
            ] = body.as_slice()
            else {
                return Ok(None);
            };
            if !is_counter_recipient_subj(subject) {
                return Ok(None);
            }
            let ek = atoms::lower_counter_kind(kind)?;
            if !ek.is_permanent() {
                return Ok(None);
            }
            DamagePreventFollowup::PutCountersOnRecipient {
                kind: ek,
                per_prevented: true,
            }
        }
        v2::Effect::MutateObject {
            subject,
            mutation:
                v2::ObjectMutation::PutCounters {
                    kind,
                    count:
                        v2::ValueExpr::PriorActionCount(
                            v2::PriorActionKind::DamagePreventedThisWay
                            | v2::PriorActionKind::ThatMany,
                        ),
                },
            duration: v2::Duration::Instant | v2::Duration::Permanent,
        } if recipient_is_permanent && is_counter_recipient_subj(subject) => {
            let ek = atoms::lower_counter_kind(kind)?;
            if !ek.is_permanent() {
                return Ok(None);
            }
            DamagePreventFollowup::PutCountersOnRecipient {
                kind: ek,
                per_prevented: true,
            }
        }
        v2::Effect::BranchCondition {
            condition:
                v2::ConditionExpr::PriorActionMatched {
                    action: v2::PriorActionKind::DamagePreventedThisWay,
                    filter,
                },
            then_body,
            else_body,
        } if filter.is_empty() && else_body.is_empty() => {
            if let [
                v2::Effect::DealDamage {
                    source: v2::SubjectRef::SelfObject,
                    target:
                        v2::SubjectRef::Player(
                            v2::PlayerRef::ItsController | v2::PlayerRef::ThatObjectController,
                        ),
                    amount:
                        v2::ValueExpr::PriorActionCount(
                            v2::PriorActionKind::DamagePreventedThisWay
                            | v2::PriorActionKind::DealtDamageThisWay
                            | v2::PriorActionKind::ThatMany,
                        ),
                    divided_by: None,
                },
            ] = then_body.as_slice()
            {
                DamagePreventFollowup::DealPreventedToSourceController
            } else if recipient_is_permanent
                && let [
                    v2::Effect::MutateObject {
                        subject,
                        mutation:
                            v2::ObjectMutation::PutCounters {
                                kind,
                                count:
                                    v2::ValueExpr::PriorActionCount(
                                        v2::PriorActionKind::DamagePreventedThisWay
                                        | v2::PriorActionKind::DealtDamageThisWay
                                        | v2::PriorActionKind::ThatMany,
                                    ),
                            },
                        duration: v2::Duration::Instant | v2::Duration::Permanent,
                    },
                ] = then_body.as_slice()
                && is_counter_recipient_subj(subject)
            {
                let ek = atoms::lower_counter_kind(kind)?;
                if !ek.is_permanent() {
                    return Ok(None);
                }
                DamagePreventFollowup::PutCountersOnRecipient {
                    kind: ek,
                    per_prevented: true,
                }
            } else {
                let mut rewritten = then_body.clone();
                rewrite_prevented_amount_in_effects(&mut rewritten);
                let saved_ctx = CtxFlowSnapshot::capture(ctx);
                let Ok(body) = lower_effect_body(&rewritten, ctx) else {
                    saved_ctx.restore(ctx);
                    return Ok(None);
                };
                if !is_inline_prevent_followup_body_supported(&body) {
                    saved_ctx.restore(ctx);
                    return Ok(None);
                }
                DamagePreventFollowup::InlineBody(Box::new(body))
            }
        }
        v2::Effect::ReflexiveTrigger(then_body) => {
            if let [
                v2::Effect::DealDamage {
                    source: v2::SubjectRef::SelfObject,
                    target:
                        v2::SubjectRef::Player(
                            v2::PlayerRef::ItsController | v2::PlayerRef::ThatObjectController,
                        ),
                    amount:
                        v2::ValueExpr::PriorActionCount(
                            v2::PriorActionKind::DamagePreventedThisWay
                            | v2::PriorActionKind::DealtDamageThisWay
                            | v2::PriorActionKind::ThatMany,
                        ),
                    divided_by: None,
                },
            ] = then_body.as_slice()
            {
                DamagePreventFollowup::DealPreventedToSourceController
            } else {
                let mut rewritten = then_body.clone();
                rewrite_prevented_amount_in_effects(&mut rewritten);
                let saved_ctx = CtxFlowSnapshot::capture(ctx);
                let Ok(body) = lower_effect_body(&rewritten, ctx) else {
                    saved_ctx.restore(ctx);
                    return Ok(None);
                };
                if !is_inline_prevent_followup_body_supported(&body) {
                    saved_ctx.restore(ctx);
                    return Ok(None);
                }
                DamagePreventFollowup::InlineBody(Box::new(body))
            }
        }
        _ => return Ok(None),
    };

    let id = StaticAbilityId(ctx.next_static_id);
    ctx.next_static_id += 1;
    let ability = StaticContinuousAbility::DamageRule {
        id,
        rule: StaticDamageRule::ModifyDamage {
            source: src_filter,
            source_controller: src_ctrl,
            recipient,
            kind: if *combat_only {
                StaticDamageKind::CombatOnly
            } else {
                StaticDamageKind::Any
            },
            op: StaticDamageOp::PreventAndFollowup {
                mode: DamagePreventMode::All,
                followup,
            },
        },
    };
    acc.push(Instruction::ApplyContinuous(Box::new(
        ApplyContinuousSpec::temporary_rule(TemporaryRuleKind::temporary_static(ability), dur),
    )));
    Ok(Some(i + 2))
}

fn extract_max_total_power_bound(
    stat_bounds: &mut Vec<v2::StatBound>,
) -> Option<(ast::CompareOp, v2::ValueExpr)> {
    let is_sum_power = |e: &v2::ValueExpr| {
        matches!(
            e,
            v2::ValueExpr::AggregateStat {
                op: v2::AggregateOp::Sum,
                stat: ast::StatKind::Power,
                filter,
            } if filter.is_empty()
        )
    };
    let idx = stat_bounds.iter().position(|sb| {
        sb.stat == ast::StatKind::Power
            && matches!(sb.op, ast::CompareOp::Le | ast::CompareOp::Lt)
            && matches!(
                sb.value.as_ref(),
                v2::ValueExpr::Add(a, b) if is_sum_power(a) || is_sum_power(b)
            )
    })?;
    let sb = stat_bounds.remove(idx);
    let v2::ValueExpr::Add(a, b) = *sb.value else {
        return None;
    };
    let bound_val = if is_sum_power(&b) { *a } else { *b };
    Some((sb.op, bound_val))
}

fn normalize_create_aura_attached_host(acc: &mut BodyAcc, start_idx: usize) {
    let mut idx = start_idx;
    while idx < acc.instructions.len() {
        let orig_source = match &mut acc.instructions[idx] {
            Instruction::MutateObject(spec)
                if matches!(
                    spec.op,
                    EngineObjectMutation::TokenAttach(TokenAttachOp::CreateAuraAttached { .. })
                ) && spec.source.to_move_subject().is_none() =>
            {
                Some(mem::replace(&mut spec.source, ObjectQuery::LastMoved))
            }
            _ => None,
        };
        if let Some(orig) = orig_source {
            acc.instructions.insert(
                idx,
                Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(orig, EngineZoneDest::None))),
            );
            idx += 2;
        } else {
            idx += 1;
        }
    }
}

fn emit_choose_one_from_of_chosen_filter(
    cleaned: &v2::ObjectFilter,
    chooser: v2::PlayerRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<BindingId> {
    let effective_chooser = if chooser == v2::PlayerRef::AnyOpponent {
        emit_choose_any_opponent(acc, ctx)?;
        v2::PlayerRef::ChosenPlayer
    } else {
        chooser
    };
    let chooser_sel = lower_player_selector(effective_chooser, acc, ctx)?;
    register_filter_player_targets(cleaned, acc, ctx)?;
    let ef = filter::lower_object_filter(cleaned, ctx)?;
    let zone = if cleaned.zones.is_empty() {
        QueryZone::Battlefield
    } else if cleaned.zones.len() == 1 {
        atoms::lower_zone_ref(cleaned.zones[0], acc, ctx)?
    } else {
        return Err(LoweringError::Unsupported("v2:choose-object-multi-zone"));
    };
    let chosen_slot = ctx.alloc_binding()?;
    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
        chooser: chooser_sel,
        domain: PromptDomain::Objects {
            query: ObjectQuery::zone(zone, ef),
            min: Box::new(EngineValueExpr::literal(1)),
            max: Box::new(EngineValueExpr::literal(1)),
            constraint: None,
            max_total_power: None,
            hidden: false,
            append_bindings: false,
        },
        category: ChoiceCategory::Generic,
        bind_to: chosen_slot,
        bind_unchosen: None,
        tag_partition: None,
        auto_resolve_trivial: true,
        option_branches: Vec::new(),
    })));
    Ok(chosen_slot)
}

fn try_lower_mutate_of_chosen_player(
    subject: &v2::SubjectRef,
    obj_mut: &v2::ObjectMutation,
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    if ctx.in_loop_object.is_some() {
        return Ok(false);
    }
    if let v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) = subject {
        let (cleaned, maybe_chooser) = filter::split_of_chosen_player(f);
        if let Some(chooser) = maybe_chooser {
            let chosen_slot = emit_choose_one_from_of_chosen_filter(&cleaned, chooser, acc, ctx)?;
            let prev_loop_obj = ctx.in_loop_object;
            ctx.in_loop_object = Some(chosen_slot);
            let res = lower_object_mutation_clean_grant_ctx(
                &v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                obj_mut,
                duration,
                acc,
                ctx,
            );
            ctx.in_loop_object = prev_loop_obj;
            res?;
            ctx.last_moved_binding = Some(chosen_slot);
            return Ok(true);
        }
    }
    if let v2::ObjectMutation::AttachTo(host_subj) = obj_mut
        && let v2::SubjectRef::Group(f) | v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) =
            host_subj.as_ref()
        && !matches!(subject, v2::SubjectRef::Anaphora(_))
    {
        let (cleaned, maybe_chooser) = filter::split_of_chosen_player(f);
        if let Some(chooser) = maybe_chooser {
            let chosen_slot = emit_choose_one_from_of_chosen_filter(&cleaned, chooser, acc, ctx)?;
            let rewritten_mut = v2::ObjectMutation::AttachTo(Box::new(v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It,
            )));
            let prev_loop_obj = ctx.in_loop_object;
            ctx.in_loop_object = Some(chosen_slot);
            let res =
                lower_object_mutation_clean_grant_ctx(subject, &rewritten_mut, duration, acc, ctx);
            ctx.in_loop_object = prev_loop_obj;
            res?;
            ctx.last_moved_binding = Some(chosen_slot);
            return Ok(true);
        }
    }
    Ok(false)
}

fn is_graveyard_to_exile_replacement(repl: &v2::Replacement) -> bool {
    match repl {
        v2::Replacement::EventInstead { event, instead } => {
            let is_gy_event = matches!(
                event,
                v2::TriggerEvent::ZoneChange {
                    to: Some(v2::ZoneKind::Graveyard),
                    ..
                } | v2::TriggerEvent::Dies { .. }
            );
            is_gy_event
                && matches!(
                    instead.as_slice(),
                    [v2::Effect::ZoneOp {
                        op: v2::ZoneOpKind::Exile { .. },
                        ..
                    }]
                )
        }
        _ => false,
    }
}

fn set_last_immediate_cast_exile_on_graveyard(instructions: &mut [Instruction]) -> bool {
    for ins in instructions.iter_mut().rev() {
        if let Instruction::StackOp(spec) = ins
            && let StackOpKind::ImmediateCast(imm) = &mut spec.op
        {
            imm.exile_if_would_go_to_graveyard = true;
            return true;
        }
    }
    false
}

fn try_lower_instant_zone_cast_permission(
    effect: &v2::StaticAbility,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    let v2::StaticAbility::ZoneCastPermission {
        player,
        filter: perm_filter,
        subject,
        zone,
        mode,
        condition: None,
    } = effect
    else {
        return Ok(false);
    };
    let caster = lower_player_selector(*player, acc, ctx)?;
    let query = if let Some(subj) = subject {
        if let v2::SubjectRef::TargetObject {
            filter: f,
            count,
            another,
        } = subj
            && f.zones.is_empty()
            && let Some(z) = zone
        {
            let mut patched = (**f).clone();
            patched.zones.push(*z);
            let patched_subj = v2::SubjectRef::TargetObject {
                filter: Box::new(patched),
                count: *count,
                another: *another,
            };
            atoms::lower_subject_to_query(&patched_subj, acc, ctx)?
        } else {
            atoms::lower_subject_to_query(subj, acc, ctx)?
        }
    } else if let Some(flt) = perm_filter {
        let mut patched = flt.clone();
        if patched.zones.is_empty()
            && let Some(z) = zone
        {
            patched.zones.push(*z);
        }
        atoms::lower_subject_to_query(&v2::SubjectRef::Group(Box::new(patched)), acc, ctx)?
    } else {
        return Ok(false);
    };

    let (without_paying_mana_cost, allow_lands, extra_mana_cost, pay_life_equal_to_mv) = match mode
    {
        v2::CastPermissionMode::PlayFromZone { lands, .. } => (false, *lands, None, false),
        v2::CastPermissionMode::CastFromZone => (false, false, None, false),
        v2::CastPermissionMode::WithoutPaying => (true, false, None, false),
        v2::CastPermissionMode::AsThoughFlash { extra_cost } => {
            let extra = match extra_cost.as_deref() {
                None => None,
                Some(v2::Cost::Mana(mc)) => {
                    let (cost, x_cnt, hybrids) = atoms::lower_mana_cost(mc)?;
                    if x_cnt != 0 || !hybrids.is_empty() {
                        return Ok(false);
                    }
                    Some(cost)
                }
                Some(_) => return Ok(false),
            };
            (false, false, extra, false)
        }
        v2::CastPermissionMode::AlternativeCost(costs) => match costs.as_slice() {
            [
                v2::Cost::PayLife(v2::ValueExpr::ObjectStat {
                    stat: ast::StatKind::ManaValue,
                    ..
                }),
            ] => (true, false, None, true),
            [v2::Cost::Mana(mc)] => {
                let (cost, x_cnt, hybrids) = atoms::lower_mana_cost(mc)?;
                if x_cnt != 0 || !hybrids.is_empty() {
                    return Ok(false);
                }
                (true, false, Some(cost), false)
            }
            _ => return Ok(false),
        },
        v2::CastPermissionMode::OncePerTurn { .. } | v2::CastPermissionMode::FirstSpellFree => {
            return Ok(false);
        }
    };

    acc.push(Instruction::StackOp(Box::new(StackOpSpec::immediate_cast(
        ImmediateCastSpec {
            query,
            caster,
            optional: false,
            without_paying_mana_cost,
            allow_lands,
            extra_mana_cost,
            pay_life_equal_to_mv,
            exile_if_would_go_to_graveyard: false,
        },
    ))));
    Ok(true)
}

fn try_lower_optional_immediate_cast(
    actor: v2::PlayerRef,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<()>> {
    let (cast_eff, extra_mana) = match body {
        [single] => (single, None),
        [
            first,
            v2::Effect::MutatePlayer {
                player,
                mutation: v2::PlayerMutation::PayCost(v2::Cost::Mana(mc)),
                duration: v2::Duration::Instant,
            },
        ] if *player == actor => (first, Some(mc)),
        [
            v2::Effect::MutatePlayer {
                player,
                mutation: v2::PlayerMutation::PayCost(v2::Cost::Mana(mc)),
                duration: v2::Duration::Instant,
            },
            second,
        ] if *player == actor => (second, Some(mc)),
        _ => return Ok(None),
    };
    let is_instant_cast = matches!(
        cast_eff,
        v2::Effect::MutatePlayer {
            player,
            mutation: v2::PlayerMutation::GrantPlayPermission { .. },
            duration: v2::Duration::Instant,
        } if *player == actor
    ) || matches!(
        cast_eff,
        v2::Effect::ApplyContinuous {
            effect,
            duration: v2::Duration::Instant,
        } if matches!(
            effect.as_ref(),
            v2::StaticAbility::ZoneCastPermission { player, .. } if *player == actor
        )
    );
    if !is_instant_cast {
        return Ok(None);
    }
    let extra_cost = if let Some(mc) = extra_mana {
        let (cost, x_cnt, hybrids) = atoms::lower_mana_cost(mc)?;
        if x_cnt != 0 || !hybrids.is_empty() {
            return Ok(None);
        }
        Some(cost)
    } else {
        None
    };
    let prev_len = acc.instructions.len();
    lower_one_effect(cast_eff, acc, ctx)?;
    if acc.instructions.len() == prev_len + 1
        && let Some(Instruction::StackOp(spec)) = acc.instructions.last_mut()
        && let StackOpKind::ImmediateCast(imm) = &mut spec.op
    {
        imm.optional = true;
        if let Some(extra) = extra_cost {
            imm.extra_mana_cost = Some(extra);
        }
        return Ok(Some(()));
    }
    Ok(None)
}

fn mark_prompts_secret(instructions: &mut [Instruction]) {
    for ins in instructions {
        match ins {
            Instruction::PromptChoice(spec) => match &mut spec.domain {
                PromptDomain::Options { secret, .. } => *secret = true,
                PromptDomain::Objects { hidden, .. } => *hidden = true,
                _ => {}
            },
            Instruction::ForEach { body, .. } | Instruction::ForEachPlayerQuery { body, .. } => {
                mark_prompts_secret(&mut body.instructions);
            }
            Instruction::RepeatLoop(spec) => mark_prompts_secret(&mut spec.body.instructions),
            _ => {}
        }
    }
}

fn try_fuse_choose_two_creatures_sequence(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    if acc.target_set || i + 1 >= effects.len() {
        return Ok(None);
    }
    let v2::Effect::PromptChoice {
        chooser: v2::PlayerRef::You,
        kind: v2::ChoiceKind::ChooseObject(v2::SubjectRef::Compound(parts)),
    } = &effects[i]
    else {
        return Ok(None);
    };
    let [
        t0 @ v2::SubjectRef::TargetObject {
            filter: f0,
            count: v2::TargetCount::Exact(1),
            another: false,
        },
        t1 @ v2::SubjectRef::TargetObject {
            filter: f1,
            count: v2::TargetCount::Exact(1),
            ..
        },
    ] = parts.as_slice()
    else {
        return Ok(None);
    };
    if f0.controller != Some(ast::ControllerRelation::You)
        || !matches!(
            f1.controller,
            Some(
                ast::ControllerRelation::Opponent
                    | ast::ControllerRelation::Opponents
                    | ast::ControllerRelation::NotYou
            )
        )
    {
        return Ok(None);
    }
    let (bt0, _) = atoms::lower_subject_to_target(t0, ctx)?;
    let (bt1, _) = atoms::lower_subject_to_target(t1, ctx)?;
    let (Some(k0), Some(k1)) = (
        SingleTargetKind::from_body_target(&bt0),
        SingleTargetKind::from_body_target(&bt1),
    ) else {
        return Ok(None);
    };
    let s0 = ctx.alloc_binding()?;
    let s1 = ctx.alloc_binding()?;
    acc.register_multi_slot(TargetSlotSpec::single(k0, s0))?;
    acc.register_multi_slot(TargetSlotSpec::single(k1, s1))?;
    ctx.has_object_target = true;
    ctx.last_moved_binding = Some(s0);

    let mut j = i + 1;
    while j < effects.len() {
        let eff = &effects[j];
        if lower_effect_with_two_bound_slots(eff, s0, s1, acc, ctx)? {
            j += 1;
            continue;
        }
        lower_effects_into(&effects[j..j + 1], acc, ctx)?;
        j += 1;
    }
    Ok(Some(j))
}

fn is_definite_you_creature_group(subj: &v2::SubjectRef) -> bool {
    matches!(
        subj,
        v2::SubjectRef::Group(f)
            if f.controller == Some(ast::ControllerRelation::You)
                && f.any_types == ast::CardTypeMask::CREATURE
    )
}

fn is_definite_opp_creature_group(subj: &v2::SubjectRef) -> bool {
    matches!(
        subj,
        v2::SubjectRef::Group(f)
            if matches!(
                f.controller,
                Some(
                    ast::ControllerRelation::Opponent
                        | ast::ControllerRelation::Opponents
                        | ast::ControllerRelation::NotYou
                )
            ) && f.any_types == ast::CardTypeMask::CREATURE
    )
}

fn lower_effect_with_two_bound_slots(
    eff: &v2::Effect,
    s0: BindingId,
    s1: BindingId,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    match eff {
        v2::Effect::MutateObject {
            mutation: v2::ObjectMutation::Fight(_),
            duration: v2::Duration::Instant | v2::Duration::Permanent,
            ..
        } => {
            acc.push(Instruction::DealDamage(Box::new(DealDamageSpec::fight(
                ObjectQuery::Bound(s0),
                ObjectQuery::Bound(s1),
            ))));
            Ok(true)
        }
        v2::Effect::DealDamage {
            source,
            target,
            amount,
            divided_by: None,
        } if is_definite_you_creature_group(source) && is_definite_opp_creature_group(target) => {
            let dmg_amt = if matches!(
                amount,
                v2::ValueExpr::ObjectStat {
                    stat: ast::StatKind::Power,
                    ..
                }
            ) {
                DamageAmountSpec::SourcePower
            } else if let Some(e) = try_lower_source_bound_damage_expr(amount, s0, ctx) {
                DamageAmountSpec::Expr(e)
            } else {
                return Ok(false);
            };
            acc.push(Instruction::DealDamage(Box::new(DealDamageSpec::new(
                DamageSourceQuery::Objects(ObjectQuery::Bound(s0)),
                DamageTargetQuery::BoundTargets(s1),
                dmg_amt,
            ))));
            ctx.last_damage_was_self = false;
            Ok(true)
        }
        v2::Effect::MutateObject {
            subject,
            mutation,
            duration,
        } if is_definite_you_creature_group(subject) => {
            let prev = ctx.last_moved_binding;
            ctx.last_moved_binding = Some(s0);
            let res = mutation::lower_object_mutation(
                &v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                mutation,
                duration,
                acc,
                ctx,
            );
            ctx.last_moved_binding = prev;
            res?;
            Ok(true)
        }
        v2::Effect::MutateObject {
            subject,
            mutation,
            duration,
        } if is_definite_opp_creature_group(subject) => {
            let prev = ctx.last_moved_binding;
            ctx.last_moved_binding = Some(s1);
            let res = mutation::lower_object_mutation(
                &v2::SubjectRef::Anaphora(v2::AnaphoraRef::It),
                mutation,
                duration,
                acc,
                ctx,
            );
            ctx.last_moved_binding = prev;
            res?;
            Ok(true)
        }
        v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } if else_body.is_empty()
            && !then_body.is_empty()
            && then_body.iter().all(|sub| {
                matches!(
                    sub,
                    v2::Effect::MutateObject { subject, .. }
                        if is_definite_you_creature_group(subject)
                            || is_definite_opp_creature_group(subject)
                            || matches!(
                                subject,
                                v2::SubjectRef::Anaphora(v2::AnaphoraRef::It | v2::AnaphoraRef::ThatCreature)
                            )
                )
            }) =>
        {
            let prev_bound = ctx.last_moved_binding;
            ctx.last_moved_binding = Some(s0);
            let rewritten_cond = rewrite_definite_you_group_in_cond(condition);
            let eng_cond = match condition::lower_condition_expr(&rewritten_cond, ctx) {
                Ok(c) => c,
                Err(_) => {
                    ctx.last_moved_binding = prev_bound;
                    return Ok(false);
                }
            };
            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(eng_cond),
                destination: 0,
            });
            for sub in then_body {
                if !lower_effect_with_two_bound_slots(sub, s0, s1, acc, ctx)? {
                    lower_effects_into(std::slice::from_ref(sub), acc, ctx)?;
                }
            }
            let after_idx = acc.instructions.len();
            if let Some(Instruction::BranchCondition { destination, .. }) =
                acc.instructions.get_mut(branch_idx)
            {
                *destination = after_idx;
            }
            ctx.last_moved_binding = prev_bound;
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn rewrite_definite_you_group_in_cond(cond: &v2::ConditionExpr) -> v2::ConditionExpr {
    match cond {
        v2::ConditionExpr::SubjectMatches { subject, filter }
            if is_definite_you_creature_group(subject) =>
        {
            v2::ConditionExpr::SubjectMatches {
                subject: Box::new(v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)),
                filter: filter.clone(),
            }
        }
        v2::ConditionExpr::Not(inner) => {
            v2::ConditionExpr::Not(Box::new(rewrite_definite_you_group_in_cond(inner)))
        }
        v2::ConditionExpr::And(a, b) => v2::ConditionExpr::And(
            Box::new(rewrite_definite_you_group_in_cond(a)),
            Box::new(rewrite_definite_you_group_in_cond(b)),
        ),
        v2::ConditionExpr::Or(a, b) => v2::ConditionExpr::Or(
            Box::new(rewrite_definite_you_group_in_cond(a)),
            Box::new(rewrite_definite_you_group_in_cond(b)),
        ),
        other => other.clone(),
    }
}

fn try_fuse_kicker_multi_target_choose(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    if i + 1 >= effects.len() {
        return Ok(None);
    }
    let v2::Effect::PromptChoice {
        chooser: v2::PlayerRef::You,
        kind:
            v2::ChoiceKind::ChooseObject(
                subj1 @ v2::SubjectRef::TargetObject {
                    filter: f1,
                    count: v2::TargetCount::Exact(1),
                    another: false,
                },
            ),
    } = &effects[i]
    else {
        return Ok(None);
    };
    let v2::Effect::ForEach {
        over: v2::ForEachDomain::Count(v2::ValueExpr::TimesKicked),
        body,
    } = &effects[i + 1]
    else {
        return Ok(None);
    };
    let [
        v2::Effect::PromptChoice {
            chooser: v2::PlayerRef::You,
            kind:
                v2::ChoiceKind::ChooseObject(v2::SubjectRef::TargetObject {
                    filter: f2,
                    count: v2::TargetCount::Exact(1),
                    another: true,
                }),
        },
    ] = body.as_slice()
    else {
        return Ok(None);
    };
    if f1 != f2 {
        return Ok(None);
    }
    let (bt, _) = atoms::lower_subject_to_target(subj1, ctx)?;
    let Some(kind) = SingleTargetKind::from_body_target(&bt) else {
        return Ok(None);
    };
    if acc.target_set
        && !matches!(acc.target, BodyTarget::MultiTarget(_))
        && promote_acc_to_multi_target(acc, ctx)?.is_none()
    {
        return Ok(None);
    }
    let slot_id = ctx.alloc_binding()?;
    acc.register_multi_slot(TargetSlotSpec::new(
        kind,
        TargetBound::KickerCount { base: 1 },
        TargetBound::KickerCount { base: 1 },
        slot_id,
    ))?;
    ctx.has_object_target = true;
    ctx.last_moved_binding = Some(slot_id);
    Ok(Some(i + 2))
}

fn try_lower_multi_target_deal_damage(
    source: &v2::SubjectRef,
    target: &v2::SubjectRef,
    amount: &v2::ValueExpr,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    let v2::SubjectRef::TargetObject {
        filter: src_flt,
        count: src_tc,
        another: src_another,
    } = source
    else {
        return Ok(false);
    };
    let dealer_subj = if src_flt.all_types.is_empty()
        && src_flt.any_types.is_empty()
        && !src_flt.any_permanent
        && !src_flt.any_card
        && !src_flt.any_spell
        && !src_flt.subtypes.is_empty()
        && src_flt
            .subtypes
            .iter()
            .all(|s| ctx.lookup_creature_type(s).is_some())
    {
        let mut patched = (**src_flt).clone();
        patched.any_types = ast::CardTypeMask::CREATURE;
        v2::SubjectRef::TargetObject {
            filter: Box::new(patched),
            count: *src_tc,
            another: *src_another,
        }
    } else {
        source.clone()
    };

    let Ok((src_bt, src_count)) = atoms::lower_subject_to_target(&dealer_subj, ctx) else {
        return Ok(false);
    };
    let Some(src_kind) = SingleTargetKind::from_body_target(&src_bt) else {
        return Ok(false);
    };
    let (tgt_kind, tgt_count, tgt_another, same_ctrl_as_src) = match target {
        v2::SubjectRef::TargetObject {
            filter: tgt_flt,
            count: tc,
            another,
        } => {
            let mut cleaned_flt = (**tgt_flt).clone();
            let same_ctrl = cleaned_flt.controller == Some(ast::ControllerRelation::ThatPlayer);
            if same_ctrl {
                cleaned_flt.controller = None;
            }
            let cleaned_subj = v2::SubjectRef::TargetObject {
                filter: Box::new(cleaned_flt),
                count: *tc,
                another: *another,
            };
            let Ok((tbt, _)) = atoms::lower_subject_to_target(&cleaned_subj, ctx) else {
                return Ok(false);
            };
            let Some(tk) = SingleTargetKind::from_body_target(&tbt) else {
                return Ok(false);
            };
            (tk, *tc, *another, same_ctrl)
        }
        v2::SubjectRef::TargetPlayer {
            opponent_only,
            count: tc,
        } => (
            SingleTargetKind::Player {
                opponents_only: *opponent_only,
            },
            *tc,
            false,
            false,
        ),
        v2::SubjectRef::AnyTarget => (
            SingleTargetKind::SINGLE_ANY_TARGET,
            v2::TargetCount::Exact(1),
            false,
            false,
        ),
        v2::SubjectRef::AnyTargetCounted { count: tc, another } => {
            (SingleTargetKind::SINGLE_ANY_TARGET, *tc, *another, false)
        }
        _ => return Ok(false),
    };

    let (src_min, src_max) = atoms::lower_target_count_bounds(src_count)?;
    let (tgt_min, tgt_max) = atoms::lower_target_count_bounds(tgt_count)?;
    let src_slot_id = ctx.alloc_binding()?;
    let tgt_slot_id = ctx.alloc_binding()?;

    let dmg_amt = if is_power_of_source_expr(amount, source) {
        DamageAmountSpec::SourcePower
    } else if matches!(
        amount,
        v2::ValueExpr::ObjectStat {
            subject: amt_subj,
            stat: ast::StatKind::Toughness,
        } if matches!(
            amt_subj.as_ref(),
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject
                    | v2::AnaphoraRef::SameTarget
            )
        )
    ) {
        DamageAmountSpec::SourceToughness
    } else if let Some(bound_expr) = try_lower_source_bound_damage_expr(amount, src_slot_id, ctx) {
        DamageAmountSpec::Expr(bound_expr)
    } else if value::scan_value_expr_player_target(amount).is_none()
        && let Ok(expr) = value::lower_value_expr(amount, ctx)
        && !expr.uses_target()
    {
        DamageAmountSpec::Expr(expr)
    } else {
        return Ok(false);
    };
    let src_idx =
        acc.register_multi_slot(TargetSlotSpec::new(src_kind, src_min, src_max, src_slot_id))?;
    let mut tgt_slot = TargetSlotSpec::new(tgt_kind, tgt_min, tgt_max, tgt_slot_id);
    if tgt_another {
        tgt_slot = tgt_slot.with_relation(TargetSlotRelation::DistinctFromSlot(src_idx));
    }
    if same_ctrl_as_src {
        tgt_slot = tgt_slot.with_relation(TargetSlotRelation::SameControllerAsSlot(src_idx));
    }
    acc.register_multi_slot(tgt_slot)?;
    ctx.has_object_target = true;
    acc.push(Instruction::DealDamage(Box::new(DealDamageSpec::new(
        DamageSourceQuery::Objects(ObjectQuery::Bound(src_slot_id)),
        DamageTargetQuery::BoundTargets(tgt_slot_id),
        dmg_amt,
    ))));
    ctx.last_damage_was_self = false;
    Ok(true)
}

fn try_lower_anaphora_source_multi_target_deal_damage(
    source: &v2::SubjectRef,
    target: &v2::SubjectRef,
    amount: &v2::ValueExpr,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    let (tgt_kind, tgt_count, tgt_another, same_ctrl_as_src) = match target {
        v2::SubjectRef::TargetObject {
            filter: tgt_flt,
            count: tc,
            another,
        } => {
            let mut cleaned_flt = (**tgt_flt).clone();
            let same_ctrl = cleaned_flt.controller == Some(ast::ControllerRelation::ThatPlayer);
            if same_ctrl {
                cleaned_flt.controller = None;
            }
            let cleaned_subj = v2::SubjectRef::TargetObject {
                filter: Box::new(cleaned_flt),
                count: *tc,
                another: *another,
            };
            let Ok((tbt, _)) = atoms::lower_subject_to_target(&cleaned_subj, ctx) else {
                return Ok(false);
            };
            let Some(tk) = SingleTargetKind::from_body_target(&tbt) else {
                return Ok(false);
            };
            (tk, *tc, *another, same_ctrl)
        }
        v2::SubjectRef::TargetPlayer {
            opponent_only,
            count: tc,
        } => (
            SingleTargetKind::Player {
                opponents_only: *opponent_only,
            },
            *tc,
            false,
            false,
        ),
        v2::SubjectRef::AnyTarget => (
            SingleTargetKind::SINGLE_ANY_TARGET,
            v2::TargetCount::Exact(1),
            false,
            false,
        ),
        v2::SubjectRef::AnyTargetCounted { count: tc, another } => {
            (SingleTargetKind::SINGLE_ANY_TARGET, *tc, *another, false)
        }
        _ => return Ok(false),
    };

    let (tgt_min, tgt_max) = atoms::lower_target_count_bounds(tgt_count)?;
    let saved_acc = acc.clone();
    let Some((src_idx, src_slot_id)) = promote_acc_to_multi_target(acc, ctx)? else {
        return Ok(false);
    };
    if let BodyTarget::MultiTarget(spec) = &acc.target
        && spec
            .slots
            .get(usize::from(src_idx))
            .is_some_and(|s| matches!(s.kind, SingleTargetKind::Player { .. }))
    {
        *acc = saved_acc;
        return Ok(false);
    }

    let dmg_amt = if is_power_of_source_expr(amount, source) {
        DamageAmountSpec::SourcePower
    } else if matches!(
        amount,
        v2::ValueExpr::ObjectStat {
            subject: amt_subj,
            stat: ast::StatKind::Toughness,
        } if is_prior_target_anaphora(amt_subj) || amt_subj.as_ref() == source
    ) {
        DamageAmountSpec::SourceToughness
    } else if let Some(bound_expr) = try_lower_source_bound_damage_expr(amount, src_slot_id, ctx) {
        DamageAmountSpec::Expr(bound_expr)
    } else if value::scan_value_expr_player_target(amount).is_none()
        && let Ok(expr) = value::lower_value_expr(amount, ctx)
        && !expr.uses_target()
    {
        DamageAmountSpec::Expr(expr)
    } else {
        *acc = saved_acc;
        return Ok(false);
    };

    let tgt_slot_id = ctx.alloc_binding()?;
    let mut tgt_slot = TargetSlotSpec::new(tgt_kind, tgt_min, tgt_max, tgt_slot_id);
    if tgt_another {
        tgt_slot = tgt_slot.with_relation(TargetSlotRelation::DistinctFromSlot(src_idx));
    }
    if same_ctrl_as_src {
        tgt_slot = tgt_slot.with_relation(TargetSlotRelation::SameControllerAsSlot(src_idx));
    }
    if acc.register_multi_slot(tgt_slot).is_err() {
        *acc = saved_acc;
        return Ok(false);
    }
    ctx.has_object_target = true;
    acc.push(Instruction::DealDamage(Box::new(DealDamageSpec::new(
        DamageSourceQuery::Objects(ObjectQuery::Bound(src_slot_id)),
        DamageTargetQuery::BoundTargets(tgt_slot_id),
        dmg_amt,
    ))));
    ctx.last_damage_was_self = false;
    Ok(true)
}

fn try_lower_source_bound_damage_expr(
    expr: &v2::ValueExpr,
    src_slot_id: BindingId,
    ctx: &mut LowerCtx<'_>,
) -> Option<EngineValueExpr> {
    match expr {
        v2::ValueExpr::Const(n) => Some(EngineValueExpr::literal(i64::from(*n))),
        v2::ValueExpr::ObjectStat { subject, stat }
            if matches!(
                subject.as_ref(),
                v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatObject
                        | v2::AnaphoraRef::SameTarget
                ) | v2::SubjectRef::SelfObject
            ) =>
        {
            Some(EngineValueExpr::QueryAggregate {
                query: Box::new(ObjectQuery::Bound(src_slot_id)),
                op: spellwake_engine::program::QueryAggregateOp::Stat {
                    stat: atoms::lower_stat_kind(*stat),
                    op: StatAggregate::Sum,
                },
            })
        }
        v2::ValueExpr::CounterCount {
            subject,
            kind: v2::CounterKind::Loyalty,
        } if matches!(
            subject.as_ref(),
            v2::SubjectRef::Anaphora(
                v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatObject
                    | v2::AnaphoraRef::SameTarget
            ) | v2::SubjectRef::SelfObject
        ) =>
        {
            Some(EngineValueExpr::QueryAggregate {
                query: Box::new(ObjectQuery::Bound(src_slot_id)),
                op: spellwake_engine::program::QueryAggregateOp::Stat {
                    stat: ObjectStatKind::Loyalty,
                    op: StatAggregate::Sum,
                },
            })
        }
        v2::ValueExpr::Add(a, b) => Some(EngineValueExpr::Add(
            Box::new(try_lower_source_bound_damage_expr(a, src_slot_id, ctx)?),
            Box::new(try_lower_source_bound_damage_expr(b, src_slot_id, ctx)?),
        )),
        v2::ValueExpr::Sub(a, b) => Some(EngineValueExpr::Sub(
            Box::new(try_lower_source_bound_damage_expr(a, src_slot_id, ctx)?),
            Box::new(try_lower_source_bound_damage_expr(b, src_slot_id, ctx)?),
        )),
        v2::ValueExpr::Mul(a, b) => {
            if let Some(k) = value::lower_value_const(b) {
                Some(EngineValueExpr::Scale {
                    expr: Box::new(try_lower_source_bound_damage_expr(a, src_slot_id, ctx)?),
                    factor: i64::from(k).into(),
                })
            } else if let Some(k) = value::lower_value_const(a) {
                Some(EngineValueExpr::Scale {
                    expr: Box::new(try_lower_source_bound_damage_expr(b, src_slot_id, ctx)?),
                    factor: i64::from(k).into(),
                })
            } else {
                None
            }
        }
        other => {
            if value::scan_value_expr_player_target(other).is_none()
                && let Ok(lowered) = value::lower_value_expr(other, ctx)
                && !lowered.uses_target()
            {
                Some(lowered)
            } else {
                None
            }
        }
    }
}

fn try_lift_per_player_target_loop(
    affected: AffectedPlayers,
    acc: &mut BodyAcc,
    sub_acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    if !sub_acc.target_set {
        return Ok(false);
    }
    let Some(mut kind) = SingleTargetKind::from_body_target(&sub_acc.target) else {
        return Ok(false);
    };
    if let SingleTargetKind::Object { ref mut filter, .. } = kind
        && filter.any_clause(|c| {
            c.controller == ControllerFilter::RelatedPlayer
                || c.owner == ControllerFilter::RelatedPlayer
        })
    {
        *filter = filter.map_clauses(|mut c| {
            if c.controller == ControllerFilter::RelatedPlayer {
                c.controller = ControllerFilter::Any;
            }
            if c.owner == ControllerFilter::RelatedPlayer {
                c.owner = ControllerFilter::Any;
            }
            c
        });
    }
    let (min, max) = extract_acc_target_bounds(sub_acc);
    let slot_id = ctx.alloc_binding()?;
    let is_player_slot = matches!(kind, SingleTargetKind::Player { .. });
    if sub_acc.instructions.is_empty() {
        let saved_acc = acc.clone();
        if acc.target_set
            && !matches!(acc.target, BodyTarget::MultiTarget(_))
            && promote_acc_to_multi_target(acc, ctx)?.is_none()
        {
            *acc = saved_acc;
            return Ok(false);
        }
        if acc
            .register_multi_slot(
                TargetSlotSpec::new(kind, min, max, slot_id).with_per_player(affected),
            )
            .is_err()
        {
            *acc = saved_acc;
            return Ok(false);
        }
        ctx.has_object_target = !is_player_slot;
        if !is_player_slot {
            ctx.last_moved_binding = Some(slot_id);
        }
        return Ok(true);
    }
    let mut rewritten = sub_acc.instructions.clone();
    rewrite_target_refs_to_binding(&mut rewritten, slot_id, is_player_slot);
    if rewritten.iter().any(Instruction::uses_mode_target)
        || !instructions_reference_binding(&rewritten, slot_id)
        || instructions_use_loop_player(&rewritten)
    {
        return Ok(false);
    }
    let saved_acc = acc.clone();
    if acc.target_set
        && !matches!(acc.target, BodyTarget::MultiTarget(_))
        && promote_acc_to_multi_target(acc, ctx)?.is_none()
    {
        *acc = saved_acc;
        return Ok(false);
    }
    if acc
        .register_multi_slot(TargetSlotSpec::new(kind, min, max, slot_id).with_per_player(affected))
        .is_err()
    {
        *acc = saved_acc;
        return Ok(false);
    }
    extend_shifted_instructions(acc, rewritten);
    ctx.has_object_target = !is_player_slot;
    if !is_player_slot {
        ctx.last_moved_binding = Some(slot_id);
    }
    Ok(true)
}

fn extract_acc_target_bounds(acc: &BodyAcc) -> (TargetBound, TargetBound) {
    if acc.up_to_one {
        return (TargetBound::Fixed(0), TargetBound::Fixed(1));
    }
    if acc.x_target_count {
        return (TargetBound::ChosenX, TargetBound::ChosenX);
    }
    if acc.up_to_x_target_count {
        return (TargetBound::Fixed(0), TargetBound::ChosenX);
    }
    if let Some((lo, hi)) = acc.target_bounds {
        if lo == 0 && hi == u16::MAX {
            return (TargetBound::Fixed(0), TargetBound::AnyNumber);
        }
        return (TargetBound::Fixed(lo), TargetBound::Fixed(hi));
    }
    (TargetBound::Fixed(1), TargetBound::Fixed(1))
}

fn promote_acc_to_multi_target(
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<(u8, BindingId)>> {
    if let BodyTarget::MultiTarget(spec) = &acc.target {
        if let Some(last) = spec.slots.last()
            && let Ok(idx) = u8::try_from(spec.slots.len() - 1)
        {
            return Ok(Some((idx, last.bind_to)));
        }
        return Ok(None);
    }
    if !acc.target_set {
        return Ok(None);
    }
    let Some(kind) = SingleTargetKind::from_body_target(&acc.target) else {
        return Ok(None);
    };
    let (min, max) = extract_acc_target_bounds(acc);
    let slot0_id = ctx.alloc_binding()?;
    let is_player_slot = matches!(kind, SingleTargetKind::Player { .. });
    let mut rewritten = acc.instructions.clone();
    rewrite_target_refs_to_binding(&mut rewritten, slot0_id, is_player_slot);
    if rewritten.iter().any(Instruction::uses_mode_target)
        || !instructions_reference_binding(&rewritten, slot0_id)
    {
        return Ok(None);
    }
    acc.instructions = rewritten;
    acc.target = BodyTarget::multi(MultiTargetSpec::new(vec![TargetSlotSpec::new(
        kind, min, max, slot0_id,
    )]));
    acc.target_bounds = None;
    acc.up_to_one = false;
    acc.x_target_count = false;
    acc.up_to_x_target_count = false;
    Ok(Some((0, slot0_id)))
}

fn try_append_sub_acc_as_multi_slot(
    acc: &mut BodyAcc,
    sub_acc: BodyAcc,
    eff: &v2::Effect,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    let BodyTarget::MultiTarget(existing_spec) = &acc.target else {
        return Ok(false);
    };
    if !sub_acc.target_set || sub_acc.instructions.is_empty() {
        return Ok(false);
    }
    let prev_slots_len = existing_spec.slots.len();
    let prev_last_kind = existing_spec.slots.last().map(|s| s.kind);
    let prev_last_idx = prev_slots_len
        .checked_sub(1)
        .and_then(|n| u8::try_from(n).ok());

    if let BodyTarget::MultiTarget(sub_spec) = sub_acc.target {
        let mut new_slots = sub_spec.slots;
        if effect_has_another_target(eff)
            && let Some(prev_idx) = prev_last_idx
            && let Some(first_new) = new_slots.first_mut()
        {
            first_new
                .relations
                .push(TargetSlotRelation::DistinctFromSlot(prev_idx));
        }
        let saved_acc = acc.clone();
        for slot in new_slots {
            if acc.register_multi_slot(slot).is_err() {
                *acc = saved_acc;
                return Ok(false);
            }
        }
        extend_shifted_instructions(acc, sub_acc.instructions);
        return Ok(true);
    }

    let Some(mut kind) = SingleTargetKind::from_body_target(&sub_acc.target) else {
        return Ok(false);
    };
    let (min, max) = extract_acc_target_bounds(&sub_acc);
    let slot_id = ctx.alloc_binding()?;
    let is_player_slot = matches!(kind, SingleTargetKind::Player { .. });
    let mut relations = Vec::new();
    if effect_has_another_target(eff)
        && let Some(prev_idx) = prev_last_idx
    {
        relations.push(TargetSlotRelation::DistinctFromSlot(prev_idx));
    }
    if let SingleTargetKind::Object {
        zone,
        ref mut filter,
    } = kind
        && filter.any_clause(|c| {
            matches!(
                c.controller,
                ControllerFilter::RelatedPlayer
                    | ControllerFilter::TargetPlayer
                    | ControllerFilter::TargetOpponent
            )
        })
        && let Some(prev_idx) = prev_last_idx
        && let Some(prev_kind) = prev_last_kind
    {
        let clear_player_ctrl = |mut c: ObjectClause| {
            if matches!(
                c.controller,
                ControllerFilter::RelatedPlayer
                    | ControllerFilter::TargetPlayer
                    | ControllerFilter::TargetOpponent
            ) {
                c.controller = ControllerFilter::Any;
            }
            c
        };
        if zone == TargetZone::Battlefield {
            *filter = filter.map_clauses(clear_player_ctrl);
            relations.push(TargetSlotRelation::SameControllerAsSlot(prev_idx));
        } else if matches!(
            prev_kind,
            SingleTargetKind::Player { .. } | SingleTargetKind::AnyTarget(_)
        ) {
            *filter = filter.map_clauses(clear_player_ctrl);
            relations.push(TargetSlotRelation::OwnedByPlayerSlot(prev_idx));
        }
    }

    let mut rewritten = sub_acc.instructions;
    rewrite_target_refs_to_binding(&mut rewritten, slot_id, is_player_slot);
    if rewritten.iter().any(Instruction::uses_mode_target)
        || !instructions_reference_binding(&rewritten, slot_id)
    {
        return Ok(false);
    }
    let mut slot = TargetSlotSpec::new(kind, min, max, slot_id);
    for rel in relations {
        slot = slot.with_relation(rel);
    }
    if acc.register_multi_slot(slot).is_err() {
        return Ok(false);
    }
    extend_shifted_instructions(acc, rewritten);
    Ok(true)
}

/// Append instructions lowered inside an isolated `BodyAcc::new()` onto `acc`,
/// relocating all internal jump/branch destinations by `acc.instructions.len()`.
fn extend_shifted_instructions(acc: &mut BodyAcc, mut added: Vec<Instruction>) {
    if let Ok(delta) = isize::try_from(acc.instructions.len())
        && delta > 0
    {
        for ins in &mut added {
            ins.shift_jumps(delta, 0);
        }
    }
    acc.instructions.extend(added);
}

fn rewrite_target_refs_to_binding(
    instructions: &mut [Instruction],
    slot: BindingId,
    is_player_slot: bool,
) {
    for ins in instructions {
        rewrite_instruction_target_refs(ins, slot, is_player_slot);
    }
}

fn rewrite_instruction_target_refs(ins: &mut Instruction, slot: BindingId, is_player_slot: bool) {
    match ins {
        Instruction::ZoneOp(spec) => {
            rewrite_object_query_target_refs(&mut spec.source, slot, is_player_slot);
            rewrite_zone_selection_target_refs(&mut spec.selection, slot, is_player_slot);
            rewrite_zone_dest_target_refs(&mut spec.destination, slot, is_player_slot);
            if let Some(p) = &mut spec.shuffle_library {
                rewrite_player_selector_target_refs(p, slot, is_player_slot);
            }
        }
        Instruction::DrawCards(spec) => {
            rewrite_player_selector_target_refs(&mut spec.players, slot, is_player_slot);
            rewrite_value_expr_target_refs(&mut spec.amount, slot, is_player_slot);
        }
        Instruction::MutateObject(spec) => {
            rewrite_object_query_target_refs(&mut spec.source, slot, is_player_slot);
            rewrite_zone_selection_target_refs(&mut spec.selection, slot, is_player_slot);
            rewrite_object_mutation_target_refs(&mut spec.op, slot, is_player_slot);
        }
        Instruction::AdjustLife(spec) => {
            rewrite_player_selector_target_refs(&mut spec.players, slot, is_player_slot);
            match &mut spec.op {
                EngineLifeOp::Gain(v)
                | EngineLifeOp::Lose(v)
                | EngineLifeOp::Set(v)
                | EngineLifeOp::Pay(v) => rewrite_value_expr_target_refs(v, slot, is_player_slot),
                EngineLifeOp::Drain {
                    amount, gain_to, ..
                } => {
                    rewrite_value_expr_target_refs(amount, slot, is_player_slot);
                    rewrite_player_selector_target_refs(gain_to, slot, is_player_slot);
                }
                EngineLifeOp::ExchangeTotals { other } => {
                    rewrite_player_selector_target_refs(other, slot, is_player_slot);
                }
                EngineLifeOp::ExchangeWithStat { object, .. } => {
                    rewrite_object_query_target_refs(object, slot, is_player_slot);
                }
                EngineLifeOp::LoseHalf { .. } => {}
            }
        }
        Instruction::DealDamage(spec) => {
            if let DamageSourceQuery::Objects(q) = &mut spec.source {
                rewrite_object_query_target_refs(q, slot, is_player_slot);
            }
            match &mut spec.recipients {
                DamageTargetQuery::Targets | DamageTargetQuery::AnnouncedTargets { .. } => {
                    spec.recipients = DamageTargetQuery::BoundTargets(slot);
                }
                DamageTargetQuery::Objects(q) => {
                    rewrite_object_query_target_refs(q, slot, is_player_slot);
                }
                DamageTargetQuery::Players(p) => {
                    rewrite_player_selector_target_refs(p, slot, is_player_slot);
                }
                DamageTargetQuery::Both { objects, players } => {
                    rewrite_object_query_target_refs(objects, slot, is_player_slot);
                    rewrite_player_selector_target_refs(players, slot, is_player_slot);
                }
                DamageTargetQuery::Fight { first, second } => {
                    rewrite_object_query_target_refs(first, slot, is_player_slot);
                    rewrite_object_query_target_refs(second, slot, is_player_slot);
                }
                DamageTargetQuery::Divided { total, .. } => {
                    rewrite_value_expr_target_refs(total, slot, is_player_slot);
                }
                _ => {}
            }
            if let DamageAmountSpec::Expr(v) = &mut spec.amount {
                rewrite_value_expr_target_refs(v, slot, is_player_slot);
            }
        }
        Instruction::MutatePlayer(spec) => {
            rewrite_player_selector_target_refs(&mut spec.players, slot, is_player_slot);
            match &mut spec.op {
                EnginePlayerMutation::Counter { amount, .. }
                | EnginePlayerMutation::BindResolutionX(amount) => {
                    rewrite_value_expr_target_refs(amount, slot, is_player_slot);
                }
                EnginePlayerMutation::KeywordAction(PlayerKeywordAction::Amass {
                    amount, ..
                })
                | EnginePlayerMutation::KeywordAction(PlayerKeywordAction::Blight { amount })
                | EnginePlayerMutation::KeywordAction(PlayerKeywordAction::CollectEvidence {
                    minimum: amount,
                })
                | EnginePlayerMutation::KeywordAction(PlayerKeywordAction::Incubate {
                    count: amount,
                }) => {
                    rewrite_value_expr_target_refs(amount, slot, is_player_slot);
                }
                _ => {}
            }
        }
        Instruction::ApplyContinuous(spec) => {
            if let Some(q) = &mut spec.selector {
                rewrite_object_query_target_refs(q, slot, is_player_slot);
            }
            if let Some(cond) = &mut spec.condition {
                rewrite_condition_target_refs(cond, slot, is_player_slot);
            }
            if let Some(p) = &mut spec.as_emblem {
                rewrite_player_selector_target_refs(p, slot, is_player_slot);
            }
            match &mut spec.payload {
                ContinuousPayload::DynamicBoost {
                    power, toughness, ..
                } => {
                    rewrite_value_expr_target_refs(power, slot, is_player_slot);
                    rewrite_value_expr_target_refs(toughness, slot, is_player_slot);
                }
                ContinuousPayload::SkipTurns { player, count } => {
                    rewrite_player_selector_target_refs(player, slot, is_player_slot);
                    rewrite_value_expr_target_refs(count, slot, is_player_slot);
                }
                ContinuousPayload::SkipStep { player, .. } => {
                    rewrite_player_selector_target_refs(player, slot, is_player_slot);
                }
                ContinuousPayload::BecomeCopy { donor, .. } => {
                    rewrite_object_query_target_refs(donor, slot, is_player_slot);
                }
                ContinuousPayload::PlayPermission { player, .. } => {
                    rewrite_player_selector_target_refs(player, slot, is_player_slot);
                }
                _ => {}
            }
        }
        Instruction::PromptChoice(spec) => {
            rewrite_player_selector_target_refs(&mut spec.chooser, slot, is_player_slot);
            match &mut spec.domain {
                PromptDomain::Objects {
                    query, min, max, ..
                } => {
                    rewrite_object_query_target_refs(query, slot, is_player_slot);
                    rewrite_value_expr_target_refs(min, slot, is_player_slot);
                    rewrite_value_expr_target_refs(max, slot, is_player_slot);
                }
                PromptDomain::Players { selector, .. } => {
                    rewrite_player_selector_target_refs(selector, slot, is_player_slot);
                }
                PromptDomain::Number { min, max } => {
                    rewrite_value_expr_target_refs(min, slot, is_player_slot);
                    rewrite_value_expr_target_refs(max, slot, is_player_slot);
                }
                PromptDomain::Partition { query, .. } => {
                    rewrite_object_query_target_refs(query, slot, is_player_slot);
                }
                PromptDomain::ManaPayment {
                    extra_generic,
                    from_object,
                    ..
                } => {
                    rewrite_value_expr_target_refs(extra_generic, slot, is_player_slot);
                    if let Some(q) = from_object {
                        rewrite_object_query_target_refs(q, slot, is_player_slot);
                    }
                }
                _ => {}
            }
            for branch in &mut spec.option_branches {
                rewrite_target_refs_to_binding(&mut branch.instructions, slot, is_player_slot);
            }
        }
        Instruction::BranchCondition { condition, .. } => {
            rewrite_condition_target_refs(condition, slot, is_player_slot);
        }
        Instruction::ForEach { query, body, .. } => {
            rewrite_object_query_target_refs(query, slot, is_player_slot);
            rewrite_target_refs_to_binding(&mut body.instructions, slot, is_player_slot);
        }
        Instruction::ForEachPlayerQuery { selector, body, .. } => {
            rewrite_player_selector_target_refs(selector, slot, is_player_slot);
            rewrite_target_refs_to_binding(&mut body.instructions, slot, is_player_slot);
        }
        Instruction::RepeatLoop(spec) => {
            if let Some(c) = &mut spec.count {
                rewrite_value_expr_target_refs(c, slot, is_player_slot);
            }
            if let Some(cond) = &mut spec.continue_if {
                rewrite_condition_target_refs(cond, slot, is_player_slot);
            }
            if let Some(p) = &mut spec.optional_repeat_by {
                rewrite_player_selector_target_refs(p, slot, is_player_slot);
            }
            rewrite_target_refs_to_binding(&mut spec.body.instructions, slot, is_player_slot);
        }
        Instruction::SetObjectTag { query, .. } => {
            rewrite_object_query_target_refs(query, slot, is_player_slot);
        }
        Instruction::UpdateStateTrack { key, op } => {
            match &mut key.scope {
                StateTrackScope::Player(p) => {
                    rewrite_player_selector_target_refs(p, slot, is_player_slot);
                }
                StateTrackScope::Object(q) => {
                    rewrite_object_query_target_refs(q, slot, is_player_slot);
                }
                StateTrackScope::Global => {}
            }
            match op {
                StateTrackOp::SetInt(v) | StateTrackOp::AddInt(v) => {
                    rewrite_value_expr_target_refs(v, slot, is_player_slot);
                }
                StateTrackOp::SetSeat(p) => {
                    rewrite_player_selector_target_refs(p, slot, is_player_slot);
                }
                _ => {}
            }
        }
        Instruction::StackOp(spec) => {
            if spec.target == StackTargetSelector::Targeted {
                spec.target = StackTargetSelector::Bound(slot);
            }
            match &mut spec.op {
                StackOpKind::Copy {
                    count,
                    copy_controller,
                    ..
                } => {
                    rewrite_value_expr_target_refs(count, slot, is_player_slot);
                    if let Some(p) = copy_controller {
                        rewrite_player_selector_target_refs(p, slot, is_player_slot);
                    }
                }
                StackOpKind::Discover { value } => {
                    rewrite_value_expr_target_refs(value, slot, is_player_slot);
                }
                StackOpKind::ImmediateCast(imm) => {
                    rewrite_object_query_target_refs(&mut imm.query, slot, is_player_slot);
                    rewrite_player_selector_target_refs(&mut imm.caster, slot, is_player_slot);
                }
                _ => {}
            }
        }
        Instruction::CreateTokens { creations } => {
            for c in creations {
                rewrite_value_expr_target_refs(&mut c.amount, slot, is_player_slot);
            }
        }
        Instruction::ScheduleDelayedEventTrigger { body, .. }
        | Instruction::ScheduleDelayedStepTrigger { body, .. }
        | Instruction::EmitReflexiveTrigger { body }
        | Instruction::FixedTargetClause(body) => {
            rewrite_target_refs_to_binding(&mut body.instructions, slot, is_player_slot);
        }
        Instruction::SearchLibrary { .. }
        | Instruction::Jump { .. }
        | Instruction::OptionalSequence { .. }
        | Instruction::BindEnv { .. }
        | Instruction::SideDeckOp(_) => {}
    }
}

fn rewrite_object_query_target_refs(q: &mut ObjectQuery, slot: BindingId, is_player_slot: bool) {
    match q {
        ObjectQuery::Targets => {
            *q = ObjectQuery::Bound(slot);
        }
        ObjectQuery::ZoneScan {
            zone,
            filter,
            slice,
        } => {
            rewrite_query_zone_target_refs(zone, slot, is_player_slot);
            if is_player_slot && matches!(zone, QueryZone::BattlefieldControlledBy(_)) {
                **filter = filter.map_clauses(|mut c| {
                    if matches!(
                        c.controller,
                        ControllerFilter::TargetPlayer | ControllerFilter::TargetOpponent
                    ) {
                        c.controller = ControllerFilter::Any;
                    }
                    c
                });
            }
            match slice {
                QuerySlice::Top(v)
                | QuerySlice::Bottom(v)
                | QuerySlice::AllButBottom(v)
                | QuerySlice::UntilTotalManaValue(v) => {
                    rewrite_value_expr_target_refs(v, slot, is_player_slot);
                }
                QuerySlice::UntilMatch { count, .. } => {
                    rewrite_value_expr_target_refs(count, slot, is_player_slot);
                }
                QuerySlice::All => {}
            }
        }
        ObjectQuery::Filtered { source, .. } => {
            rewrite_object_query_target_refs(source, slot, is_player_slot);
        }
        ObjectQuery::Take { source, count, .. } => {
            rewrite_object_query_target_refs(source, slot, is_player_slot);
            rewrite_value_expr_target_refs(count, slot, is_player_slot);
        }
        ObjectQuery::Union(qs) => {
            for sub in qs {
                rewrite_object_query_target_refs(sub, slot, is_player_slot);
            }
        }
        ObjectQuery::Difference(a, b) | ObjectQuery::Intersect(a, b) => {
            rewrite_object_query_target_refs(a, slot, is_player_slot);
            rewrite_object_query_target_refs(b, slot, is_player_slot);
        }
        _ => {}
    }
}

fn rewrite_query_zone_target_refs(z: &mut QueryZone, slot: BindingId, is_player_slot: bool) {
    match z {
        QueryZone::BattlefieldControlledBy(p)
        | QueryZone::Hand(p)
        | QueryZone::Library(p)
        | QueryZone::Graveyard(p)
        | QueryZone::ExileOwnedBy(p)
        | QueryZone::OutsideTheGame(p) => {
            rewrite_player_selector_target_refs(p, slot, is_player_slot);
        }
        QueryZone::Battlefield
        | QueryZone::Exile
        | QueryZone::Stack
        | QueryZone::Command
        | QueryZone::AllZones => {}
    }
}

fn rewrite_player_selector_target_refs(
    p: &mut PlayerSelector,
    slot: BindingId,
    is_player_slot: bool,
) {
    match p {
        PlayerSelector::Resolving(rp) | PlayerSelector::Group(AffectedPlayers::One(rp)) => {
            if is_player_slot && *rp == ResolvingPlayer::TargetPlayer {
                *p = PlayerSelector::Bound(slot);
            } else if !is_player_slot && *rp == ResolvingPlayer::TargetController {
                *p = PlayerSelector::ControllersOf(Box::new(ObjectQuery::Bound(slot)));
            } else if !is_player_slot && *rp == ResolvingPlayer::TargetOwner {
                *p = PlayerSelector::OwnersOf(Box::new(ObjectQuery::Bound(slot)));
            }
        }
        PlayerSelector::OwnersOf(q) | PlayerSelector::ControllersOf(q) => {
            rewrite_object_query_target_refs(q, slot, is_player_slot);
        }
        PlayerSelector::Filtered { base, condition } => {
            rewrite_player_selector_target_refs(base, slot, is_player_slot);
            rewrite_condition_target_refs(condition, slot, is_player_slot);
        }
        PlayerSelector::Bound(_)
        | PlayerSelector::Fixed(_)
        | PlayerSelector::Group(_)
        | PlayerSelector::EachOtherOpponent => {}
    }
}

fn rewrite_zone_selection_target_refs(
    sel: &mut ZoneSelection,
    slot: BindingId,
    is_player_slot: bool,
) {
    match sel {
        ZoneSelection::Prompt {
            chooser, min, max, ..
        } => {
            rewrite_player_selector_target_refs(chooser, slot, is_player_slot);
            rewrite_value_expr_target_refs(min, slot, is_player_slot);
            rewrite_value_expr_target_refs(max, slot, is_player_slot);
        }
        ZoneSelection::Random { count, chooser } => {
            rewrite_value_expr_target_refs(count, slot, is_player_slot);
            rewrite_player_selector_target_refs(chooser, slot, is_player_slot);
        }
        ZoneSelection::All => {}
    }
}

fn rewrite_zone_dest_target_refs(dest: &mut EngineZoneDest, slot: BindingId, is_player_slot: bool) {
    match dest {
        EngineZoneDest::Battlefield {
            controller: ZoneController::Player(p),
            ..
        } => rewrite_player_selector_target_refs(p, slot, is_player_slot),
        EngineZoneDest::Exile {
            viewer: Some(p), ..
        } => rewrite_player_selector_target_refs(p, slot, is_player_slot),
        _ => {}
    }
}

fn rewrite_object_mutation_target_refs(
    op: &mut EngineObjectMutation,
    slot: BindingId,
    is_player_slot: bool,
) {
    match op {
        EngineObjectMutation::Counters(CounterOp::Add { amount, .. })
        | EngineObjectMutation::Counters(CounterOp::Remove { amount, .. }) => {
            rewrite_value_expr_target_refs(amount, slot, is_player_slot);
        }
        EngineObjectMutation::Counters(CounterOp::Move { to, amount, .. }) => {
            rewrite_object_query_target_refs(to, slot, is_player_slot);
            if let Some(v) = amount {
                rewrite_value_expr_target_refs(v, slot, is_player_slot);
            }
        }
        EngineObjectMutation::Attach(AttachOp::ToObject { host, .. }) => {
            rewrite_object_query_target_refs(host, slot, is_player_slot);
        }
        EngineObjectMutation::Attach(AttachOp::ToPlayer { player }) => {
            rewrite_player_selector_target_refs(player, slot, is_player_slot);
        }
        EngineObjectMutation::Control(ControlOp::Gain { controller, .. }) => {
            rewrite_player_selector_target_refs(controller, slot, is_player_slot);
        }
        EngineObjectMutation::Control(ControlOp::Exchange { other }) => {
            rewrite_object_query_target_refs(other, slot, is_player_slot);
        }
        EngineObjectMutation::Goad { by, .. } => {
            rewrite_player_selector_target_refs(by, slot, is_player_slot);
        }
        EngineObjectMutation::TokenAttach(TokenAttachOp::CreateCopy(spec)) => {
            rewrite_value_expr_target_refs(&mut spec.count, slot, is_player_slot);
        }
        _ => {}
    }
}

fn rewrite_condition_target_refs(
    cond: &mut EngineConditionExpr,
    slot: BindingId,
    is_player_slot: bool,
) {
    match cond {
        EngineConditionExpr::Compare { left, right, .. } => {
            rewrite_value_expr_target_refs(left, slot, is_player_slot);
            rewrite_value_expr_target_refs(right, slot, is_player_slot);
        }
        EngineConditionExpr::NonEmpty(q)
        | EngineConditionExpr::AllMatch { query: q, .. }
        | EngineConditionExpr::AnyMatch { query: q, .. }
        | EngineConditionExpr::HasTag { query: q, .. } => {
            rewrite_object_query_target_refs(q, slot, is_player_slot);
        }
        EngineConditionExpr::And(cs) | EngineConditionExpr::Or(cs) => {
            for c in cs {
                rewrite_condition_target_refs(c, slot, is_player_slot);
            }
        }
        EngineConditionExpr::Not(c) => rewrite_condition_target_refs(c, slot, is_player_slot),
        EngineConditionExpr::Resolution(rc) => {
            rewrite_value_expr_target_refs(&mut rc.left, slot, is_player_slot);
            rewrite_value_expr_target_refs(&mut rc.right, slot, is_player_slot);
        }
        EngineConditionExpr::Always(_)
        | EngineConditionExpr::BoundBool(_)
        | EngineConditionExpr::TargetIsPlayer
        | EngineConditionExpr::RoomDoorUnlocked(_)
        | EngineConditionExpr::ClassLevel { .. }
        | EngineConditionExpr::SelectorCount { .. }
        | EngineConditionExpr::AttachedHostMatches(_)
        | EngineConditionExpr::PreviousTurnCasts(_)
        | EngineConditionExpr::TriggeringAbilityNotMana
        | EngineConditionExpr::ControlsMeldPair
        | EngineConditionExpr::ControlsSameNameCount { .. }
        | EngineConditionExpr::AnyOpponentLostLifeAtLeast(_)
        | EngineConditionExpr::TurnDamageSources { .. } => {}
    }
}

fn rewrite_value_expr_target_refs(
    expr: &mut EngineValueExpr,
    slot: BindingId,
    is_player_slot: bool,
) {
    match expr {
        EngineValueExpr::ObjectStat { subject, .. }
            if !is_player_slot && *subject == ValueObjectRef::TargetObject =>
        {
            *subject = ValueObjectRef::BoundObject(slot);
        }
        EngineValueExpr::Count {
            zone: spellwake_engine::program::ValueZone::Battlefield,
            filter,
            controller_scope: Some(ResolvingPlayer::TargetPlayer),
        } if is_player_slot => {
            let cleaned = filter.map_clauses(|mut c| {
                if matches!(
                    c.controller,
                    ControllerFilter::TargetPlayer | ControllerFilter::TargetOpponent
                ) {
                    c.controller = ControllerFilter::Any;
                }
                c
            });
            *expr = EngineValueExpr::QueryCount(Box::new(ObjectQuery::zone(
                QueryZone::BattlefieldControlledBy(Box::new(PlayerSelector::Group(
                    AffectedPlayers::BoundSlot(slot),
                ))),
                cleaned,
            )));
        }
        EngineValueExpr::QueryCount(q) | EngineValueExpr::QueryAggregate { query: q, .. } => {
            rewrite_object_query_target_refs(q, slot, is_player_slot);
        }
        EngineValueExpr::Add(a, b) | EngineValueExpr::Sub(a, b) => {
            rewrite_value_expr_target_refs(a, slot, is_player_slot);
            rewrite_value_expr_target_refs(b, slot, is_player_slot);
        }
        EngineValueExpr::Scale { expr: inner, .. }
        | EngineValueExpr::DivConst { expr: inner, .. } => {
            rewrite_value_expr_target_refs(inner, slot, is_player_slot);
        }
        EngineValueExpr::Conditional {
            left,
            right,
            then_value,
            else_value,
            ..
        } => {
            rewrite_value_expr_target_refs(left, slot, is_player_slot);
            rewrite_value_expr_target_refs(right, slot, is_player_slot);
            rewrite_value_expr_target_refs(then_value, slot, is_player_slot);
            rewrite_value_expr_target_refs(else_value, slot, is_player_slot);
        }
        _ => {}
    }
}

fn instructions_reference_binding(instructions: &[Instruction], target_slot: BindingId) -> bool {
    instructions
        .iter()
        .any(|ins| instruction_references_binding(ins, target_slot))
}

fn instruction_references_binding(ins: &Instruction, target_slot: BindingId) -> bool {
    let check_q = |q: &ObjectQuery| object_query_references_binding(q, target_slot);
    let check_p = |p: &PlayerSelector| player_selector_references_binding(p, target_slot);
    match ins {
        Instruction::ZoneOp(spec) => {
            check_q(&spec.source)
                || spec.shuffle_library.as_ref().is_some_and(check_p)
                || match &spec.destination {
                    EngineZoneDest::Battlefield {
                        controller: ZoneController::Player(p),
                        ..
                    } => check_p(p),
                    EngineZoneDest::Exile {
                        viewer: Some(p), ..
                    } => check_p(p),
                    _ => false,
                }
        }
        Instruction::DrawCards(spec) => check_p(&spec.players),
        Instruction::MutateObject(spec) => {
            check_q(&spec.source)
                || match &spec.op {
                    EngineObjectMutation::Attach(AttachOp::ToObject { host, .. }) => check_q(host),
                    EngineObjectMutation::Attach(AttachOp::ToPlayer { player }) => check_p(player),
                    EngineObjectMutation::Control(ControlOp::Gain { controller, .. }) => {
                        check_p(controller)
                    }
                    EngineObjectMutation::Control(ControlOp::Exchange { other }) => check_q(other),
                    EngineObjectMutation::Goad { by, .. } => check_p(by),
                    EngineObjectMutation::Counters(CounterOp::Move { to, .. }) => check_q(to),
                    _ => false,
                }
        }
        Instruction::AdjustLife(spec) => {
            check_p(&spec.players)
                || match &spec.op {
                    EngineLifeOp::Drain { gain_to, .. } => check_p(gain_to),
                    EngineLifeOp::ExchangeTotals { other } => check_p(other),
                    EngineLifeOp::ExchangeWithStat { object, .. } => check_q(object),
                    _ => false,
                }
        }
        Instruction::DealDamage(spec) => {
            matches!(&spec.source, DamageSourceQuery::Objects(q) if check_q(q))
                || match &spec.recipients {
                    DamageTargetQuery::BoundTargets(id) => *id == target_slot,
                    DamageTargetQuery::Objects(q) => check_q(q),
                    DamageTargetQuery::Players(p) => check_p(p),
                    DamageTargetQuery::Both { objects, players } => {
                        check_q(objects) || check_p(players)
                    }
                    DamageTargetQuery::Fight { first, second } => check_q(first) || check_q(second),
                    _ => false,
                }
        }
        Instruction::MutatePlayer(spec) => check_p(&spec.players),
        Instruction::ApplyContinuous(spec) => {
            spec.selector.as_ref().is_some_and(check_q)
                || spec.as_emblem.as_ref().is_some_and(check_p)
                || match &spec.payload {
                    ContinuousPayload::SkipTurns { player, .. }
                    | ContinuousPayload::SkipStep { player, .. }
                    | ContinuousPayload::PlayPermission { player, .. } => check_p(player),
                    ContinuousPayload::BecomeCopy { donor, .. } => check_q(donor),
                    _ => false,
                }
        }
        Instruction::PromptChoice(spec) => {
            check_p(&spec.chooser)
                || match &spec.domain {
                    PromptDomain::Objects { query, .. } | PromptDomain::Partition { query, .. } => {
                        check_q(query)
                    }
                    PromptDomain::Players { selector, .. } => check_p(selector),
                    PromptDomain::ManaPayment {
                        from_object: Some(q),
                        ..
                    } => check_q(q),
                    _ => false,
                }
                || spec
                    .option_branches
                    .iter()
                    .any(|b| instructions_reference_binding(&b.instructions, target_slot))
        }
        Instruction::ForEach { query, body, .. } => {
            check_q(query) || instructions_reference_binding(&body.instructions, target_slot)
        }
        Instruction::ForEachPlayerQuery { selector, body, .. } => {
            check_p(selector) || instructions_reference_binding(&body.instructions, target_slot)
        }
        Instruction::RepeatLoop(spec) => {
            instructions_reference_binding(&spec.body.instructions, target_slot)
        }
        Instruction::SetObjectTag { query, .. } => check_q(query),
        Instruction::StackOp(spec) => {
            spec.target == StackTargetSelector::Bound(target_slot)
                || matches!(
                    &spec.op,
                    StackOpKind::ImmediateCast(imm)
                        if check_q(&imm.query) || check_p(&imm.caster)
                )
        }
        Instruction::ScheduleDelayedEventTrigger { body, .. }
        | Instruction::ScheduleDelayedStepTrigger { body, .. }
        | Instruction::EmitReflexiveTrigger { body }
        | Instruction::FixedTargetClause(body) => {
            instructions_reference_binding(&body.instructions, target_slot)
        }
        _ => false,
    }
}

fn object_query_references_binding(q: &ObjectQuery, target_slot: BindingId) -> bool {
    match q {
        ObjectQuery::Bound(id) | ObjectQuery::BoundFiltered { binding: id, .. } => {
            *id == target_slot
        }
        ObjectQuery::ZoneScan {
            zone:
                QueryZone::BattlefieldControlledBy(p)
                | QueryZone::Hand(p)
                | QueryZone::Library(p)
                | QueryZone::Graveyard(p)
                | QueryZone::ExileOwnedBy(p)
                | QueryZone::OutsideTheGame(p),
            ..
        } => player_selector_references_binding(p, target_slot),
        ObjectQuery::Filtered { source, .. } | ObjectQuery::Take { source, .. } => {
            object_query_references_binding(source, target_slot)
        }
        ObjectQuery::Union(qs) => qs
            .iter()
            .any(|sub| object_query_references_binding(sub, target_slot)),
        ObjectQuery::Difference(a, b) | ObjectQuery::Intersect(a, b) => {
            object_query_references_binding(a, target_slot)
                || object_query_references_binding(b, target_slot)
        }
        _ => false,
    }
}

fn player_selector_references_binding(p: &PlayerSelector, target_slot: BindingId) -> bool {
    match p {
        PlayerSelector::Bound(id) => *id == target_slot,
        PlayerSelector::OwnersOf(q) | PlayerSelector::ControllersOf(q) => {
            object_query_references_binding(q, target_slot)
        }
        PlayerSelector::Filtered { base, .. } => {
            player_selector_references_binding(base, target_slot)
        }
        _ => false,
    }
}

fn instructions_use_loop_player(instructions: &[Instruction]) -> bool {
    let uses_p = |p: &PlayerSelector| {
        matches!(
            p,
            PlayerSelector::Resolving(ResolvingPlayer::LoopPlayer)
                | PlayerSelector::Group(AffectedPlayers::One(ResolvingPlayer::LoopPlayer))
                | PlayerSelector::Bound(BindingId::LOOP_PLAYER)
        )
    };
    instructions.iter().any(|ins| match ins {
        Instruction::DrawCards(spec) => uses_p(&spec.players),
        Instruction::AdjustLife(spec) => uses_p(&spec.players),
        Instruction::MutatePlayer(spec) => uses_p(&spec.players),
        Instruction::ZoneOp(spec) => {
            spec.shuffle_library.as_ref().is_some_and(uses_p)
                || match &spec.selection {
                    ZoneSelection::Prompt { chooser, .. }
                    | ZoneSelection::Random { chooser, .. } => uses_p(chooser),
                    ZoneSelection::All => false,
                }
        }
        Instruction::PromptChoice(spec) => uses_p(&spec.chooser),
        Instruction::ForEach { body, .. } | Instruction::ForEachPlayerQuery { body, .. } => {
            instructions_use_loop_player(&body.instructions)
        }
        Instruction::RepeatLoop(spec) => instructions_use_loop_player(&spec.body.instructions),
        _ => false,
    })
}

fn extract_player_pays_cost_condition(
    cond: &v2::ConditionExpr,
) -> Option<(v2::PlayerRef, v2::Cost)> {
    match cond {
        v2::ConditionExpr::PlayerPaysCost {
            player,
            cost,
            scale: None,
        } => Some((*player, (**cost).clone())),
        v2::ConditionExpr::Or(a, b) => {
            let (p1, c1) = extract_player_pays_cost_condition(a)?;
            let (p2, c2) = extract_player_pays_cost_condition(b)?;
            if p1 != p2 {
                return None;
            }
            Some((p1, v2::Cost::Or(Box::new(c1), Box::new(c2))))
        }
        _ => None,
    }
}

fn is_excess_to_controller_replacement(eff: &v2::Effect) -> bool {
    let is_controller_ref = |to: &v2::SubjectRef| {
        matches!(
            to,
            v2::SubjectRef::Player(
                v2::PlayerRef::ThatObjectController | v2::PlayerRef::ItsController
            )
        )
    };
    let v2::Effect::ApplyReplacement { replacement, .. } = eff else {
        return false;
    };
    match replacement.as_ref() {
        v2::Replacement::DamageRule(v2::DamageReplacement::RedirectAll {
            from: v2::SubjectRef::Anaphora(v2::AnaphoraRef::ThatDamage),
            to,
        }) => is_controller_ref(to),
        v2::Replacement::ExcessDamageRedirect { target, rider, .. } => {
            rider.as_ref().is_none_or(Vec::is_empty) && is_controller_ref(target)
        }
        _ => false,
    }
}

fn extract_excess_damage_overflow_mode(eff: &v2::Effect) -> Option<bool> {
    if is_excess_to_controller_replacement(eff) {
        return Some(false);
    }
    if let v2::Effect::BranchCondition {
        condition:
            v2::ConditionExpr::HasKeyword {
                keyword: v2::KeywordKind::Trample,
                ..
            },
        then_body,
        else_body,
    } = eff
        && else_body.is_empty()
        && then_body.len() == 1
        && is_excess_to_controller_replacement(&then_body[0])
    {
        return Some(true);
    }
    None
}

fn try_fuse_deal_damage_excess(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    let Some(next) = effects.get(i + 1) else {
        return Ok(None);
    };
    let Some(require_trample) = extract_excess_damage_overflow_mode(next) else {
        return Ok(None);
    };
    let prev_len = acc.instructions.len();
    lower_step_with_target_dispatch(&effects[i], acc, ctx)?;
    if let Some(Instruction::DealDamage(spec)) = acc.instructions[prev_len..].last_mut() {
        spec.wrap_excess_to_controller(require_trample);
        return Ok(Some(i + 2));
    }
    Err(LoweringError::Unsupported(
        "v2:replacement-damage-recipient",
    ))
}

fn lower_scoped_combat_tax_cost(
    cost: &v2::Cost,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<(Option<EngineValueExpr>, Option<EngineValueExpr>)>> {
    let lower_mana_expr = |mc: &v2::ManaCost| -> Option<EngineValueExpr> {
        if mc.symbols.as_slice() == [v2::ManaSymbol::VariableX] {
            return Some(EngineValueExpr::chosen_x());
        }
        let mut generic: i64 = 0;
        for sym in &mc.symbols {
            match sym {
                v2::ManaSymbol::Generic(n) => generic += i64::from(*n),
                _ => return None,
            }
        }
        (generic > 0)
            .then(|| EngineValueExpr::Literal(spellwake_contracts::RulesInteger::from(generic)))
    };
    match cost {
        v2::Cost::Mana(mc) => Ok(lower_mana_expr(mc).map(|m| (Some(m), None))),
        v2::Cost::ScaledMana { base, scale: _ } => {
            Ok(lower_mana_expr(base).map(|m| (Some(m), None)))
        }
        v2::Cost::PayLife(val) => {
            let expr = value::lower_value_expr(val, ctx)?;
            if expr.is_world_evaluable() || expr.is_chosen_x() {
                Ok(Some((None, Some(expr))))
            } else {
                Ok(None)
            }
        }
        _ => Ok(None),
    }
}

fn try_lower_scoped_combat_tax(
    outer_duration: &v2::Duration,
    unless_body: &[v2::Effect],
    cost: &v2::Cost,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    let [
        v2::Effect::MutateObject {
            subject,
            mutation: v2::ObjectMutation::ApplyRule(rule),
            ..
        },
    ] = unless_body
    else {
        return Ok(false);
    };
    use spellwake_engine::characteristics::{
        CombatDeclarationTax, CombatTaxDefenderScope, StaticContinuousAbility, StaticPart,
        StaticParts,
    };
    let (applies_to_attack, applies_to_block, defender_scope) = match rule {
        v2::RuleRestrictionKind::CantAttack => (true, false, CombatTaxDefenderScope::Any),
        v2::RuleRestrictionKind::CantBlock => (false, true, CombatTaxDefenderScope::Any),
        v2::RuleRestrictionKind::CantAttackTarget(target) => match target.as_ref() {
            v2::SubjectRef::Player(v2::PlayerRef::You) => {
                (true, false, CombatTaxDefenderScope::TaxControllerOnly)
            }
            v2::SubjectRef::Compound(parts)
                if parts.len() == 2
                    && matches!(parts[0], v2::SubjectRef::Player(v2::PlayerRef::You)) =>
            {
                (
                    true,
                    false,
                    CombatTaxDefenderScope::TaxControllerOrPlaneswalkers,
                )
            }
            _ => return Ok(false),
        },
        _ => return Ok(false),
    };
    let Some((generic_mana, life)) = lower_scoped_combat_tax_cost(cost, ctx)? else {
        return Ok(false);
    };
    let dur = atoms::lower_duration_with_ctx(outer_duration, ctx)?;
    let selector = match subject {
        v2::SubjectRef::All(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::Group(f) => {
            filter::lower_filter_to_permanent_selector(f, false, ctx)?
        }
        _ => return Ok(false),
    };
    acc.push(Instruction::ApplyContinuous(Box::new(
        spellwake_engine::toolbox::ApplyContinuousSpec::static_rule(
            None,
            StaticContinuousAbility::Battlefield {
                id: ctx.alloc_static_id(),
                selector,
                parts: StaticParts(vec![StaticPart::CombatDeclarationTax(Box::new(
                    CombatDeclarationTax {
                        applies_to_attack,
                        applies_to_block,
                        opposing_filter: None,
                        taxes_blockers_of_self: false,
                        defender_scope,
                        generic_mana,
                        life,
                        tax_controller: None,
                        tax_source: None,
                    },
                ))]),
            },
            dur,
        ),
    )));
    Ok(true)
}

fn substitute_of_that_color_in_filter(f: &mut v2::ObjectFilter, color: ast::ColorMask) -> bool {
    let prev_len = f.predicates.len();
    f.predicates.retain(|p| {
        !matches!(
            p,
            v2::FilterPredicate::OfThatColor | v2::FilterPredicate::OfChosenColor
        )
    });
    if f.predicates.len() != prev_len {
        f.any_colors = ast::ColorMask(f.any_colors.0 | color.0);
        true
    } else {
        false
    }
}

fn lower_for_each_color_among(
    f: &v2::ObjectFilter,
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    const ALL_FIVE_COLORS: [ast::ColorMask; 5] = [
        ast::ColorMask::WHITE,
        ast::ColorMask::BLUE,
        ast::ColorMask::BLACK,
        ast::ColorMask::RED,
        ast::ColorMask::GREEN,
    ];
    if *f == v2::ObjectFilter::default() {
        // "For each color, return up to one target [creature] card of that color from your graveyard to your hand"
        // (All Suns' Dawn, Rogues' Gallery): build one 5-slot MultiTarget (W, U, B, R, G) and 5 ZoneOps.
        if !acc.target_set
            && let [
                v2::Effect::ZoneOp {
                    actor: _,
                    op: v2::ZoneOpKind::Move,
                    subject:
                        v2::SubjectRef::TargetObject {
                            filter: target_filter,
                            count: target_count,
                            another: false,
                        },
                    from,
                    to: Some(dest),
                    modifiers,
                    except: None,
                    count: zone_count,
                },
            ] = body
            && (matches!(target_count, v2::TargetCount::UpTo(1))
                || (matches!(target_count, v2::TargetCount::Exact(1))
                    && matches!(
                        zone_count,
                        Some(v2::CountSpec {
                            count: v2::ValueExpr::Const(1),
                            up_to: true,
                            any_number: false,
                        })
                    )))
            && target_filter.predicates.iter().any(|p| {
                matches!(
                    p,
                    v2::FilterPredicate::OfThatColor | v2::FilterPredicate::OfChosenColor
                )
            })
            && let Some(zone_ref) = from.first().or_else(|| target_filter.zones.first())
        {
            let target_zone = match (zone_ref.zone, zone_ref.owner) {
                (v2::ZoneKind::Graveyard, v2::ZoneOwner::You | v2::ZoneOwner::Default) => {
                    spellwake_engine::program::TargetZone::OwnGraveyard
                }
                (v2::ZoneKind::Graveyard, v2::ZoneOwner::Any) => {
                    spellwake_engine::program::TargetZone::AnyGraveyard {
                        opponents_only: false,
                    }
                }
                (v2::ZoneKind::Battlefield, _) => {
                    spellwake_engine::program::TargetZone::Battlefield
                }
                _ => return Err(LoweringError::Unsupported("v2:for-each-color-among")),
            };
            let engine_dest = atoms::lower_zone_dest(dest, modifiers, acc, ctx)?;
            let mut slots = Vec::with_capacity(5);
            let mut slot_ids = Vec::with_capacity(5);
            for color in ALL_FIVE_COLORS {
                let mut cf = target_filter.clone();
                cf.zones.clear();
                substitute_of_that_color_in_filter(&mut cf, color);
                let ef = filter::lower_object_filter(&cf, ctx)?;
                let bid = ctx.alloc_binding()?;
                slots.push(TargetSlotSpec::new(
                    SingleTargetKind::Object {
                        zone: target_zone,
                        filter: ef,
                    },
                    TargetBound::Fixed(0),
                    TargetBound::Fixed(1),
                    bid,
                ));
                slot_ids.push(bid);
            }
            acc.register_target(
                BodyTarget::MultiTarget(Box::new(MultiTargetSpec::new(slots))),
                v2::TargetCount::Exact(1),
            )?;
            sync_ctx_target_flags(acc, ctx);
            for bid in slot_ids {
                acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                    ObjectQuery::Bound(bid),
                    engine_dest.clone(),
                ))));
            }
            return Ok(());
        }
        // Non-targeting "For each color, <MutateObject on filter of that color>" (Call the Spirit Dragons):
        // unroll over W, U, B, R, G.
        if let [
            v2::Effect::MutateObject {
                subject:
                    v2::SubjectRef::Group(obj_filter)
                    | v2::SubjectRef::All(obj_filter)
                    | v2::SubjectRef::Each(obj_filter),
                mutation,
                duration,
            },
        ] = body
            && obj_filter.predicates.iter().any(|p| {
                matches!(
                    p,
                    v2::FilterPredicate::OfThatColor | v2::FilterPredicate::OfChosenColor
                )
            })
        {
            let mut unrolled = Vec::with_capacity(5);
            for color in ALL_FIVE_COLORS {
                let mut cf = obj_filter.clone();
                substitute_of_that_color_in_filter(&mut cf, color);
                let new_subj = match &body[0] {
                    v2::Effect::MutateObject {
                        subject: v2::SubjectRef::All(_),
                        ..
                    } => v2::SubjectRef::All(cf),
                    v2::Effect::MutateObject {
                        subject: v2::SubjectRef::Each(_),
                        ..
                    } => v2::SubjectRef::Each(cf),
                    _ => v2::SubjectRef::Group(cf),
                };
                unrolled.push(v2::Effect::MutateObject {
                    subject: new_subj,
                    mutation: mutation.clone(),
                    duration: duration.clone(),
                });
            }
            return lower_effects_into(&unrolled, acc, ctx);
        }
    }
    if let [
        v2::Effect::MutatePlayer {
            player,
            mutation: v2::PlayerMutation::AddMana(v2::ManaSpec::ThatColor(v2::ValueExpr::Const(1))),
            duration: v2::Duration::Instant,
        },
    ] = body
    {
        let mut cleaned = f.clone();
        let zone = if cleaned.flags.contains(v2::FilterFlags::EXILED_WITH_SELF) {
            cleaned.flags = v2::FilterFlags(cleaned.flags.0 & !v2::FilterFlags::EXILED_WITH_SELF.0);
            cleaned.zones.clear();
            spellwake_engine::program::ValueZone::LinkedExile
        } else if cleaned.zones.is_empty()
            || matches!(
                cleaned.zones.as_slice(),
                [v2::ZoneRef {
                    zone: v2::ZoneKind::Battlefield,
                    ..
                }]
            )
        {
            cleaned.zones.clear();
            spellwake_engine::program::ValueZone::Battlefield
        } else {
            return Err(LoweringError::Unsupported("v2:for-each-color-among"));
        };
        let ef = filter::lower_object_filter(&cleaned, ctx)?;
        let rp = atoms::lower_resolving_player(*player, acc, ctx)?;
        acc.push(Instruction::MutatePlayer(Box::new(
            MutatePlayerSpec::add_mana(
                rp,
                EffectManaYield::OnePerColorAmong {
                    filter: Box::new(ef),
                    zone,
                },
            ),
        )));
        return Ok(());
    }
    Err(LoweringError::Unsupported("v2:for-each-color-among"))
}

fn lower_next_time_replacement(
    _player: v2::PlayerRef,
    event: &v2::TriggerEvent,
    instead: &[v2::Effect],
    duration: &v2::Duration,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    let dur = atoms::lower_duration_with_ctx(duration, ctx)?;
    match event {
        v2::TriggerEvent::PlayerAction {
            player: ev_player,
            action,
        } => {
            let affected = match ev_player {
                v2::PlayerRef::You => AffectedPlayers::One(ResolvingPlayer::Controller),
                v2::PlayerRef::TargetPlayer => {
                    acc.register_target(BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1))?;
                    ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                    AffectedPlayers::One(ResolvingPlayer::TargetPlayer)
                }
                v2::PlayerRef::TargetOpponent => {
                    acc.register_target(BodyTarget::SINGLE_OPPONENT, v2::TargetCount::Exact(1))?;
                    ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                    AffectedPlayers::One(ResolvingPlayer::TargetPlayer)
                }
                v2::PlayerRef::EachPlayer | v2::PlayerRef::AnyPlayer => AffectedPlayers::EachPlayer,
                v2::PlayerRef::EachOpponent | v2::PlayerRef::AnyOpponent => {
                    AffectedPlayers::EachOpponent
                }
                v2::PlayerRef::EachOtherPlayer => AffectedPlayers::EachOtherPlayer,
                v2::PlayerRef::ThatPlayer if ctx.in_trigger => {
                    AffectedPlayers::One(ResolvingPlayer::ActivePlayer)
                }
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:effect-next-time-replacement",
                    ));
                }
            };
            let repl_event = match action {
                v2::PlayerTriggerKind::CardDrawn => ReplaceableEvent::Draw { player: affected },
                v2::PlayerTriggerKind::LosesGame => ReplaceableEvent::LoseGame { player: affected },
                v2::PlayerTriggerKind::Scry => ReplaceableEvent::Scry { player: affected },
                _ => {
                    return Err(LoweringError::Unsupported(
                        "v2:effect-next-time-replacement",
                    ));
                }
            };
            let mut sub_acc = BodyAcc::new();
            let prev_last_player = ctx.last_player_target;
            let prev_in_trigger = ctx.in_trigger;
            if *ev_player == v2::PlayerRef::ThatPlayer && ctx.in_trigger {
                ctx.last_player_target = Some(ResolvingPlayer::ActivePlayer);
                ctx.in_trigger = false;
            }
            let sub_res = lower_effects_into(instead, &mut sub_acc, ctx);
            ctx.in_trigger = prev_in_trigger;
            ctx.last_player_target = prev_last_player;
            sub_res?;
            let sub_had_target = sub_acc.target_set;
            if sub_had_target {
                if acc.target_set {
                    return Err(LoweringError::Unsupported(
                        "v2:effect-next-time-replacement",
                    ));
                }
                let inner_target = sub_acc.target.clone();
                acc.register_target(inner_target, v2::TargetCount::Exact(1))?;
                sync_ctx_target_flags(acc, ctx);
            }
            let sub_body = sub_acc.into_body()?;
            if !(sub_had_target
                && !sub_body.instructions.is_empty()
                && sub_body.instructions.iter().all(|ins| {
                    matches!(
                        ins,
                        Instruction::DealDamage(_)
                            | Instruction::AdjustLife(_)
                            | Instruction::DrawCards(_)
                            | Instruction::MutateObject(_)
                            | Instruction::ZoneOp(_)
                    )
                }))
                && !is_inline_replacement_body_lowerable(&sub_body)
            {
                return Err(LoweringError::Unsupported(
                    "v2:effect-next-time-replacement",
                ));
            }
            let id = ctx.alloc_static_id();
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::one_shot_event_replacement(
                        StaticContinuousAbility::EventReplacement {
                            id,
                            event: repl_event,
                            condition: None,
                            action: StaticReplacementAction::ReplaceWithBody {
                                optional: false,
                                body: Box::new(sub_body),
                            },
                        },
                    ),
                    dur,
                ),
            )));
            Ok(())
        }
        v2::TriggerEvent::DealsDamage {
            combat_only,
            source,
            target,
            ..
        } => {
            // Pattern A0: "The next time a <filter> source of your choice would deal damage to <recipient> this turn, prevent that damage."
            if let [v2::Effect::PreventDamage { amount: None, .. }] = instead
                && let Some(
                    v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f),
                ) = source.as_ref()
                && let Some(choice_filter) = is_chosen_damage_source_filter(f, ctx)
                && let Some(recipient) = lower_turn_prevention_recipient(target.as_ref(), acc, ctx)?
            {
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::prevent_damage(TurnPreventionSpec {
                        combat_only: *combat_only,
                        source: PreventionSourceSpec::ChosenSource(choice_filter),
                        recipient,
                        both_directions: false,
                    }),
                )));
                return Ok(());
            }
            // Pattern B: One-shot damage doubling or prevention for a trigger/chosen source
            // (CR 614.1, e.g. Impulsive Maneuvers, Desperate Gambit).
            let bound_src_query = match source.as_ref() {
                Some(v2::SubjectRef::Anaphora(
                    v2::AnaphoraRef::It
                    | v2::AnaphoraRef::ThatCreature
                    | v2::AnaphoraRef::ThatPermanent
                    | v2::AnaphoraRef::ThatSource,
                )) if !ctx.has_object_target => {
                    if let Some(bid) = ctx.last_moved_binding {
                        Some(ObjectQuery::Bound(bid))
                    } else if ctx.in_trigger {
                        Some(ObjectQuery::EffectSubject(Box::new(
                            EffectSubject::TriggerSubject,
                        )))
                    } else {
                        None
                    }
                }
                _ => None,
            };
            let damage_op_opt = match instead {
                [v2::Effect::PreventDamage { amount: None, .. }] if bound_src_query.is_some() => {
                    Some(spellwake_engine::characteristics::StaticDamageOp::PreventAll)
                }
                [
                    v2::Effect::DealDamage {
                        amount: v2::ValueExpr::Mul(lhs, rhs),
                        ..
                    },
                ] => match (lhs.as_ref(), rhs.as_ref()) {
                    (
                        v2::ValueExpr::Const(k),
                        v2::ValueExpr::PriorActionCount(
                            v2::PriorActionKind::DealtDamageThisWay | v2::PriorActionKind::ThatMany,
                        ),
                    )
                    | (
                        v2::ValueExpr::PriorActionCount(
                            v2::PriorActionKind::DealtDamageThisWay | v2::PriorActionKind::ThatMany,
                        ),
                        v2::ValueExpr::Const(k),
                    ) => u8::try_from(*k)
                        .ok()
                        .filter(|&v| v >= 2)
                        .map(spellwake_engine::characteristics::StaticDamageOp::Multiply),
                    _ => None,
                },
                _ => None,
            };
            if let Some(op) = damage_op_opt {
                let recipient = match target.as_ref() {
                    None => StaticDamageRecipient::Any,
                    Some(v2::SubjectRef::Player(v2::PlayerRef::You)) => {
                        StaticDamageRecipient::Controller
                    }
                    Some(v2::SubjectRef::SelfObject) => StaticDamageRecipient::SelfObject,
                    Some(v2::SubjectRef::Player(
                        v2::PlayerRef::AnyPlayer | v2::PlayerRef::EachPlayer,
                    )) => StaticDamageRecipient::Players,
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:effect-next-time-replacement",
                        ));
                    }
                };
                let src_query_or_flt: Option<(
                    Option<ObjectQuery>,
                    Option<spellwake_engine::program::ObjectFilter>,
                )> = if let Some(q) = bound_src_query {
                    Some((Some(q), None))
                } else {
                    match source.as_ref() {
                        None => Some((None, None)),
                        Some(v2::SubjectRef::Anaphora(
                            v2::AnaphoraRef::It
                            | v2::AnaphoraRef::ThatCreature
                            | v2::AnaphoraRef::ThatPermanent
                            | v2::AnaphoraRef::ThatSource,
                        )) if ctx.has_object_target => Some((
                            Some(ObjectQuery::EffectSubject(Box::new(
                                EffectSubject::TargetObject,
                            ))),
                            None,
                        )),
                        Some(v2::SubjectRef::TargetObject { .. }) => {
                            let (bt, tc) = atoms::lower_subject_to_target(
                                source.as_ref().expect("matched"),
                                ctx,
                            )?;
                            acc.register_target(bt, tc)?;
                            ctx.has_object_target = true;
                            Some((
                                Some(ObjectQuery::EffectSubject(Box::new(
                                    EffectSubject::TargetObject,
                                ))),
                                None,
                            ))
                        }
                        Some(v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f))
                            if !f
                                .predicates
                                .iter()
                                .any(|p| matches!(p, v2::FilterPredicate::OfPlayerChoice(_))) =>
                        {
                            Some((None, Some(filter::lower_object_filter(f, ctx)?)))
                        }
                        _ => None,
                    }
                };
                if let Some((selector, src_flt)) = src_query_or_flt {
                    let kind = if *combat_only {
                        spellwake_engine::characteristics::StaticDamageKind::CombatOnly
                    } else {
                        spellwake_engine::characteristics::StaticDamageKind::Any
                    };
                    let mut spec = ApplyContinuousSpec::static_rule(
                        selector,
                        StaticContinuousAbility::DamageRule {
                            id: ctx.alloc_static_id(),
                            rule:
                                spellwake_engine::characteristics::StaticDamageRule::ModifyDamage {
                                    source: src_flt,
                                    source_controller: PlayerRelation::AnyParticipant,
                                    recipient,
                                    kind,
                                    op,
                                },
                        },
                        dur,
                    );
                    spec.one_shot = true;
                    acc.push(Instruction::ApplyContinuous(Box::new(spec)));
                    return Ok(());
                }
            }

            // Pattern A: "The next time <source> would deal damage this turn, prevent that damage."
            if let [v2::Effect::PreventDamage { amount: None, .. }] = instead {
                let (source_filter, source_is_target) = match source.as_ref() {
                    None => (None, false),
                    Some(v2::SubjectRef::Anaphora(
                        v2::AnaphoraRef::It
                        | v2::AnaphoraRef::ThatCreature
                        | v2::AnaphoraRef::ThatPermanent
                        | v2::AnaphoraRef::ThatSource,
                    )) if ctx.has_object_target => (None, true),
                    Some(v2::SubjectRef::TargetObject { .. }) => {
                        let (bt, tc) =
                            atoms::lower_subject_to_target(source.as_ref().expect("matched"), ctx)?;
                        acc.register_target(bt, tc)?;
                        ctx.has_object_target = true;
                        (None, true)
                    }
                    Some(v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f))
                        if !f
                            .predicates
                            .iter()
                            .any(|p| matches!(p, v2::FilterPredicate::OfPlayerChoice(_))) =>
                    {
                        (Some(filter::lower_object_filter(f, ctx)?), false)
                    }
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:effect-next-time-replacement",
                        ));
                    }
                };
                let recipient = match target.as_ref() {
                    None => StaticDamageRecipient::Any,
                    Some(v2::SubjectRef::Player(v2::PlayerRef::You)) => {
                        StaticDamageRecipient::Controller
                    }
                    Some(v2::SubjectRef::SelfObject) => StaticDamageRecipient::SelfObject,
                    Some(v2::SubjectRef::Player(v2::PlayerRef::TargetPlayer)) => {
                        acc.register_target(BodyTarget::SINGLE_PLAYER, v2::TargetCount::Exact(1))?;
                        ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                        StaticDamageRecipient::TargetAny
                    }
                    Some(v2::SubjectRef::Player(v2::PlayerRef::TargetOpponent)) => {
                        acc.register_target(
                            BodyTarget::SINGLE_OPPONENT,
                            v2::TargetCount::Exact(1),
                        )?;
                        ctx.last_player_target = Some(ResolvingPlayer::TargetPlayer);
                        StaticDamageRecipient::TargetAny
                    }
                    Some(
                        v2::SubjectRef::Group(f) | v2::SubjectRef::Each(f) | v2::SubjectRef::All(f),
                    ) if f.zones.is_empty() => StaticDamageRecipient::MatchingPermanent(
                        filter::lower_object_filter(f, ctx)?,
                    ),
                    _ => {
                        return Err(LoweringError::Unsupported(
                            "v2:effect-next-time-replacement",
                        ));
                    }
                };
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::temporary_rule(
                        TemporaryRuleKind::PreventDamageShield {
                            amount: None,
                            source: source_filter,
                            source_chosen_color: false,
                            source_chosen_type: false,
                            source_chosen_object: false,
                            source_is_target,
                            recipient,
                            combat_only: *combat_only,
                            one_shot: true,
                            half_round_down: false,
                            divided: false,
                            followup: None,
                        },
                        dur,
                    ),
                )));
                return Ok(());
            }

            Err(LoweringError::Unsupported(
                "v2:effect-next-time-replacement",
            ))
        }
        _ => Err(LoweringError::Unsupported(
            "v2:effect-next-time-replacement",
        )),
    }
}

fn is_inline_replacement_body_lowerable(body: &ExecutableBody) -> bool {
    if body.target != BodyTarget::None || body.instructions.is_empty() {
        return false;
    }
    body.instructions.iter().all(|ins| match ins {
        Instruction::Jump { .. }
        | Instruction::BranchCondition { .. }
        | Instruction::OptionalSequence { .. }
        | Instruction::DrawCards(_)
        | Instruction::AdjustLife(_)
        | Instruction::MutatePlayer(_)
        | Instruction::SearchLibrary { .. }
        | Instruction::CreateTokens { .. }
        | Instruction::DealDamage(_)
        | Instruction::ZoneOp(_)
        | Instruction::MutateObject(_) => true,
        Instruction::ForEach { body, .. } | Instruction::ForEachPlayerQuery { body, .. } => {
            is_inline_replacement_body_lowerable(body)
        }
        Instruction::PromptChoice(spec) => spec
            .option_branches
            .iter()
            .all(is_inline_replacement_body_lowerable),
        Instruction::ApplyContinuous(spec) => matches!(
            &spec.payload,
            ContinuousPayload::PlayPermission { .. } | ContinuousPayload::TemporaryRule(_)
        ),
        _ => false,
    })
}

fn rewrite_direct_target_to_anaphora(
    eff: &v2::Effect,
    from: &v2::SubjectRef,
    to: &v2::SubjectRef,
) -> v2::Effect {
    let mut cloned = eff.clone();
    match &mut cloned {
        v2::Effect::ZoneOp { subject, .. } if subject == from => *subject = to.clone(),
        v2::Effect::MutateObject { subject, .. } if subject == from => *subject = to.clone(),
        v2::Effect::DealDamage { target, .. } if target == from => *target = to.clone(),
        v2::Effect::PromptChoice {
            kind: v2::ChoiceKind::ChooseObject(subj),
            ..
        } if subj == from => *subj = to.clone(),
        _ => {}
    }
    cloned
}

fn extract_single_keyword_from_cond(cond: &v2::ConditionExpr) -> Option<v2::KeywordKind> {
    match cond {
        v2::ConditionExpr::HasKeyword { keyword, .. } => Some(*keyword),
        v2::ConditionExpr::Controls { filter: f, .. }
        | v2::ConditionExpr::ZoneHasCount { filter: f, .. }
        | v2::ConditionExpr::SubjectMatches { filter: f, .. }
            if f.required_keywords.len() == 1 =>
        {
            Some(f.required_keywords[0])
        }
        v2::ConditionExpr::Compare { lhs, .. } => {
            if let v2::ValueExpr::Count(f) = lhs.as_ref()
                && f.required_keywords.len() == 1
            {
                Some(f.required_keywords[0])
            } else {
                None
            }
        }
        _ => None,
    }
}

fn substitute_keyword_in_cond(
    cond: &v2::ConditionExpr,
    from: v2::KeywordKind,
    to: v2::KeywordKind,
) -> v2::ConditionExpr {
    let mut c = cond.clone();
    match &mut c {
        v2::ConditionExpr::HasKeyword { keyword, .. } if *keyword == from => *keyword = to,
        v2::ConditionExpr::Controls { filter: f, .. }
        | v2::ConditionExpr::ZoneHasCount { filter: f, .. }
        | v2::ConditionExpr::SubjectMatches { filter: f, .. } => {
            for k in &mut f.required_keywords {
                if *k == from {
                    *k = to;
                }
            }
        }
        v2::ConditionExpr::Compare { lhs, .. } => {
            if let v2::ValueExpr::Count(f) = lhs.as_mut() {
                for k in &mut f.required_keywords {
                    if *k == from {
                        *k = to;
                    }
                }
            }
        }
        _ => {}
    }
    c
}

fn substitute_keyword_in_effect(
    eff: &v2::Effect,
    from: v2::KeywordKind,
    to: &v2::KeywordSpec,
) -> v2::Effect {
    let mut e = eff.clone();
    match &mut e {
        v2::Effect::MutateObject {
            mutation: v2::ObjectMutation::GrantKeywords(kws),
            ..
        } => {
            for kw in kws {
                if kw.kind == from {
                    *kw = to.clone();
                }
            }
        }
        v2::Effect::BranchCondition {
            condition,
            then_body,
            else_body,
        } => {
            *condition = substitute_keyword_in_cond(condition, from, to.kind);
            for sub in then_body {
                *sub = substitute_keyword_in_effect(sub, from, to);
            }
            for sub in else_body {
                *sub = substitute_keyword_in_effect(sub, from, to);
            }
        }
        v2::Effect::ScopedDuration { body, .. } => {
            for sub in body {
                *sub = substitute_keyword_in_effect(sub, from, to);
            }
        }
        _ => {}
    }
    e
}

fn try_expand_same_is_true_for(
    effects: &[v2::Effect],
    i: usize,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<Option<usize>> {
    if i == 0 {
        return Ok(None);
    }
    let v2::Effect::SameIsTrueFor { keywords } = &effects[i] else {
        return Ok(None);
    };
    let prev = &effects[i - 1];
    let base_kw = match prev {
        v2::Effect::BranchCondition { condition, .. } => {
            extract_single_keyword_from_cond(condition)
        }
        v2::Effect::ScopedDuration { body, .. } if body.len() == 1 => {
            if let v2::Effect::BranchCondition { condition, .. } = &body[0] {
                extract_single_keyword_from_cond(condition)
            } else {
                None
            }
        }
        _ => None,
    };
    let Some(from_kw) = base_kw else {
        return Ok(None);
    };
    for kw in keywords {
        let cloned = substitute_keyword_in_effect(prev, from_kw, kw);
        lower_step_with_target_dispatch(&cloned, acc, ctx)?;
    }
    Ok(Some(i + 1))
}

fn apply_card_type_to_filter(f: &mut v2::ObjectFilter, card_type: ast::CardTypeMask) {
    if f.any_card || f.any_permanent || (f.all_types.is_empty() && f.any_types.is_empty()) {
        f.all_types = f.all_types.union(card_type);
        f.any_card = false;
    }
    f.predicates.retain(|p| {
        !matches!(
            p,
            v2::FilterPredicate::SharesPropertyWith {
                property: v2::SharedProperty::CardType,
                ..
            }
        )
    });
    for p in &mut f.predicates {
        if let v2::FilterPredicate::AnyOf(subs) = p {
            for sub in subs {
                apply_card_type_to_filter(sub, card_type);
            }
        }
    }
}

fn apply_card_type_to_subject(subj: &mut v2::SubjectRef, card_type: ast::CardTypeMask) {
    match subj {
        v2::SubjectRef::TargetObject { filter, .. }
        | v2::SubjectRef::Counted { filter, .. }
        | v2::SubjectRef::Group(filter)
        | v2::SubjectRef::All(filter)
        | v2::SubjectRef::Each(filter) => apply_card_type_to_filter(filter, card_type),
        v2::SubjectRef::Compound(parts) => {
            for part in parts {
                apply_card_type_to_subject(part, card_type);
            }
        }
        _ => {}
    }
}

fn apply_card_type_to_effect(eff: &mut v2::Effect, card_type: ast::CardTypeMask) {
    match eff {
        v2::Effect::ZoneOp {
            subject, except, ..
        } => {
            apply_card_type_to_subject(subject, card_type);
            if let Some(ex) = except {
                apply_card_type_to_subject(ex, card_type);
            }
        }
        v2::Effect::Optional { body, .. }
        | v2::Effect::IfPrevious { body, .. }
        | v2::Effect::ScopedDuration { body, .. } => {
            for sub in body {
                apply_card_type_to_effect(sub, card_type);
            }
        }
        v2::Effect::PromptChoice {
            kind: v2::ChoiceKind::ChooseObject(subj),
            ..
        } => apply_card_type_to_subject(subj, card_type),
        _ => {}
    }
}

fn lower_for_each_card_type(
    body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    if body.is_empty() {
        return Err(LoweringError::Unsupported("v2:for-each-empty-body"));
    }
    const CARD_TYPES: [ast::CardTypeMask; 8] = [
        ast::CardTypeMask::ARTIFACT,
        ast::CardTypeMask::BATTLE,
        ast::CardTypeMask::CREATURE,
        ast::CardTypeMask::ENCHANTMENT,
        ast::CardTypeMask::INSTANT,
        ast::CardTypeMask::LAND,
        ast::CardTypeMask::PLANESWALKER,
        ast::CardTypeMask::SORCERY,
    ];
    let pool_slot = ctx.last_moved_binding;
    let mut moved_slots: Vec<BindingId> = Vec::new();
    for ct in CARD_TYPES {
        ctx.last_moved_binding = pool_slot;
        let mut unrolled: Vec<v2::Effect> = body.to_vec();
        for eff in &mut unrolled {
            apply_card_type_to_effect(eff, ct);
        }
        lower_effects_into(&unrolled, acc, ctx)?;
        if let Some(m) = ctx.last_moved_binding
            && Some(m) != pool_slot
        {
            moved_slots.push(m);
        }
    }
    if let Some(src_pool) = pool_slot
        && !moved_slots.is_empty()
    {
        let all_moved_slot = ctx.alloc_binding()?;
        let union_q = ObjectQuery::Union(moved_slots.into_iter().map(ObjectQuery::Bound).collect());
        let mut collect_spec = ZoneOpSpec::move_all(union_q, EngineZoneDest::None);
        collect_spec.bind_moved = Some(all_moved_slot);
        acc.push(Instruction::ZoneOp(Box::new(collect_spec)));

        let rest_slot = ctx.alloc_binding()?;
        let mut rest_spec = ZoneOpSpec::move_all(
            ObjectQuery::difference(
                ObjectQuery::Bound(src_pool),
                ObjectQuery::Bound(all_moved_slot),
            ),
            EngineZoneDest::None,
        );
        rest_spec.bind_moved = Some(rest_slot);
        acc.push(Instruction::ZoneOp(Box::new(rest_spec)));

        ctx.last_moved_binding = Some(all_moved_slot);
        ctx.last_unchosen_binding = Some(rest_slot);
    }
    Ok(())
}

fn remap_binding_in_object_query(q: &mut ObjectQuery, from: BindingId, to: BindingId) {
    match q {
        ObjectQuery::Bound(b) | ObjectQuery::BoundFiltered { binding: b, .. } => {
            if *b == from {
                *b = to;
            }
        }
        ObjectQuery::Union(xs) => {
            for x in xs {
                remap_binding_in_object_query(x, from, to);
            }
        }
        ObjectQuery::Intersect(a, b) | ObjectQuery::Difference(a, b) => {
            remap_binding_in_object_query(a, from, to);
            remap_binding_in_object_query(b, from, to);
        }
        _ => {}
    }
}

fn remap_binding_in_instructions(insns: &mut [Instruction], from: BindingId, to: BindingId) {
    for ins in insns.iter_mut() {
        match ins {
            Instruction::MutateObject(spec) => {
                remap_binding_in_object_query(&mut spec.source, from, to);
            }
            Instruction::ZoneOp(spec) => {
                remap_binding_in_object_query(&mut spec.source, from, to);
            }
            Instruction::ApplyContinuous(spec) => {
                if let Some(sel) = &mut spec.selector {
                    remap_binding_in_object_query(sel, from, to);
                }
            }
            Instruction::DealDamage(spec) => {
                if let spellwake_engine::toolbox::DamageTargetQuery::Objects(q) =
                    &mut spec.recipients
                {
                    remap_binding_in_object_query(q, from, to);
                }
            }
            _ => {}
        }
    }
}

fn remap_targets_query_in_object_query(q: &mut ObjectQuery, to: BindingId) {
    match q {
        ObjectQuery::Targets => *q = ObjectQuery::Bound(to),
        ObjectQuery::Union(xs) => {
            for x in xs {
                remap_targets_query_in_object_query(x, to);
            }
        }
        ObjectQuery::Intersect(a, b) | ObjectQuery::Difference(a, b) => {
            remap_targets_query_in_object_query(a, to);
            remap_targets_query_in_object_query(b, to);
        }
        _ => {}
    }
}

fn remap_targets_query_in_instructions(insns: &mut [Instruction], to: BindingId) {
    for ins in insns.iter_mut() {
        match ins {
            Instruction::ZoneOp(spec) => {
                remap_targets_query_in_object_query(&mut spec.source, to);
            }
            Instruction::MutateObject(spec) => {
                remap_targets_query_in_object_query(&mut spec.source, to);
            }
            Instruction::ApplyContinuous(spec) => {
                if let Some(sel) = &mut spec.selector {
                    remap_targets_query_in_object_query(sel, to);
                }
            }
            _ => {}
        }
    }
}
