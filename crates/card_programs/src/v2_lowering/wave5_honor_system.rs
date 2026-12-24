//! Lowering for Stage 2 Lane 6: deterministic digital-native `wave5` effects and strictly
//! isolated Tabletop Honor System primitives.
//!
//! # Integrity Guardrails
//! - Black-border base-format cards (`card.required_by_base_formats == true`) MUST NEVER emit
//!   Tabletop Honor System primitives; every honor-system path calls
//!   `ctx.require_tabletop_honor_system()?` first.
//! - Zero card-name checks, zero silent clause drops, zero silent no-ops, zero write-only proxies.
//! - Any variant whose faithful engine execution is not yet built fails closed with
//!   `Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"))`.

use std::collections::BTreeSet;

use spellwake_contracts::{RulesInteger, names::EnglishCardName};
use spellwake_engine::{
    attachment::{AttachmentKind, EnchantRestriction},
    characteristics::{
        AbilityChange, BlockingRestriction, Color, PowerToughness, PrintedPowerToughness,
        ResolvedDuration, ResolvedPartSpec, ResolvedPartsSpec,
    },
    program::{
        AffectedPlayers, BodyTarget, CardType, CoinFlipMode, Comparison, DieRollMode,
        EnchantmentSubtype, EventValueKind, ExecutableBody, Instruction,
        ObjectFilter as EngineObjectFilter, PermanentDefinition, Program, ProgramKind,
        ResolvingPlayer, TriggerEvent, TriggerGrouping, TriggerPlayerScope, TriggerSpec,
        TriggeredAbility, TriggeredAbilityId, ValueExpr as EngineValueExpr,
    },
    token::{TokenCreation, TokenDefinition, TokenName, TokenRecipients, TokenSize},
    toolbox::{
        AdjustLifeSpec, ApplyContinuousSpec, ChoiceCategory, ConditionExpr as EngineConditionExpr,
        ConjureDestination, ConjureSpec, GraveyardSemantics, ImmediateCastSpec, LibraryTopAction,
        MutateObjectSpec, MutatePlayerSpec, ObjectCombatOp, ObjectMutation as EngineObjectMutation,
        ObjectQuery, PlayerGameOutcome, PlayerMutation as EnginePlayerMutation, PlayerSelector,
        PromptChoiceSpec, PromptDomain, QueryZone, RandomEventOp, StateTrackKeySpec, StateTrackOp,
        StateTrackScope, SubtypeChoiceKind, TagKey, TagValue, ZoneController,
        ZoneDest as EngineZoneDest, ZoneOpSpec, ZoneSelection,
    },
    turn::Step,
};
use spellwake_oracle_compiler::v2::ir as v2;

use crate::v2_lowering::{
    atoms,
    ctx::{BodyAcc, LowerCtx},
    effect,
    error::{LowerResult, LoweringError},
    filter, keywords, value,
};

/// Emit a strictly gated Tabletop Honor System Yes/No attestation prompt.
///
/// Binds `ExecValue::Bool(accepted)` into a fresh slot, stores it in
/// `ctx.bindings.last_tabletop_yes_no_binding`, and sets `last_action_succeeded = accepted`.
fn emit_honor_yes_no(
    chooser: PlayerSelector,
    prompt: impl Into<String>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<spellwake_engine::toolbox::BindingId> {
    ctx.require_tabletop_honor_system()?;
    let slot = ctx.alloc_binding()?;
    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
        chooser,
        domain: PromptDomain::yes_no(prompt),
        category: ChoiceCategory::TabletopHonorSystem,
        bind_to: slot,
        bind_unchosen: None,
        tag_partition: None,
        auto_resolve_trivial: false,
        option_branches: Vec::new(),
    })));
    ctx.bindings.last_tabletop_yes_no_binding = Some(slot);
    ctx.last_succeeded_binding = Some(slot);
    Ok(slot)
}

/// Emit a Tabletop Honor System conditional branch when `cond` is a strictly non-deterministic
/// physical/social condition. Returns `Ok(true)` if handled, `Ok(false)` if `cond` is not an
/// honor-system condition.
pub(crate) fn try_lower_honor_branch_condition(
    cond: &v2::ConditionExpr,
    then_body: &[v2::Effect],
    else_body: &[v2::Effect],
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<bool> {
    let controller = PlayerSelector::Resolving(ResolvingPlayer::Controller);
    let eng_cond = match cond {
        v2::ConditionExpr::ExternalObjectHasTrait(trait_kind) => {
            ctx.require_tabletop_honor_system()?;
            match trait_kind {
                v2::ExternalObjectTrait::Wings => {
                    let slot = emit_honor_yes_no(controller, "Does the toy have wings?", acc, ctx)?;
                    ctx.bindings.external_object_wings_binding = Some(slot);
                    EngineConditionExpr::BoundBool(slot)
                }
                v2::ExternalObjectTrait::Horn => {
                    let slot =
                        emit_honor_yes_no(controller, "Does the toy have a horn?", acc, ctx)?;
                    ctx.bindings.external_object_horn_binding = Some(slot);
                    EngineConditionExpr::BoundBool(slot)
                }
                v2::ExternalObjectTrait::Neither => {
                    if let (Some(w), Some(h)) = (
                        ctx.bindings.external_object_wings_binding,
                        ctx.bindings.external_object_horn_binding,
                    ) {
                        EngineConditionExpr::And(vec![
                            EngineConditionExpr::Not(Box::new(EngineConditionExpr::BoundBool(w))),
                            EngineConditionExpr::Not(Box::new(EngineConditionExpr::BoundBool(h))),
                        ])
                    } else {
                        let slot = emit_honor_yes_no(
                            controller,
                            "Does the toy have neither wings nor a horn?",
                            acc,
                            ctx,
                        )?;
                        EngineConditionExpr::BoundBool(slot)
                    }
                }
            }
        }
        v2::ConditionExpr::PlayerTouchingCards { player } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let slot = emit_honor_yes_no(
                ps,
                "Are you touching one or more of those library cards?",
                acc,
                ctx,
            )?;
            EngineConditionExpr::BoundBool(slot)
        }
        v2::ConditionExpr::BystanderLaughed => {
            ctx.require_tabletop_honor_system()?;
            let slot = emit_honor_yes_no(
                controller,
                "Did the person outside the game laugh?",
                acc,
                ctx,
            )?;
            EngineConditionExpr::BoundBool(slot)
        }
        v2::ConditionExpr::NamedCardsCorrectly => {
            ctx.require_tabletop_honor_system()?;
            let slot = emit_honor_yes_no(
                controller,
                "Did you name the exiled face-down cards correctly?",
                acc,
                ctx,
            )?;
            EngineConditionExpr::BoundBool(slot)
        }
        v2::ConditionExpr::CaughtWithOneHand { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let slot = emit_honor_yes_no(ps, "Did you catch the card with one hand?", acc, ctx)?;
            EngineConditionExpr::BoundBool(slot)
        }
        v2::ConditionExpr::PlayerSwatsTableWithinSeconds { player, seconds } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let slot = emit_honor_yes_no(
                ps,
                format!("Did you swat the table within {seconds} seconds?"),
                acc,
                ctx,
            )?;
            EngineConditionExpr::BoundBool(slot)
        }
        v2::ConditionExpr::MorePeopleInRoomOfDifferentGender { player } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let slot = emit_honor_yes_no(
                ps,
                "Are there more people in the room of a different gender than you?",
                acc,
                ctx,
            )?;
            EngineConditionExpr::BoundBool(slot)
        }
        v2::ConditionExpr::HandsTouchingAtLeast { min_hands, .. } => {
            ctx.require_tabletop_honor_system()?;
            let slot = emit_honor_yes_no(
                controller,
                format!("Are at least {min_hands} hands touching that permanent?"),
                acc,
                ctx,
            )?;
            EngineConditionExpr::BoundBool(slot)
        }
        v2::ConditionExpr::PlayerTouchingOwnHand { player, negated } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let slot = emit_honor_yes_no(
                ps,
                "Are you currently touching your hand of cards?",
                acc,
                ctx,
            )?;
            let base = EngineConditionExpr::BoundBool(slot);
            if *negated {
                EngineConditionExpr::Not(Box::new(base))
            } else {
                base
            }
        }
        v2::ConditionExpr::ArtCracksCompletelyCovered { .. } => {
            ctx.require_tabletop_honor_system()?;
            let slot = emit_honor_yes_no(
                controller,
                "Are the cracks in the card's art completely covered?",
                acc,
                ctx,
            )?;
            EngineConditionExpr::BoundBool(slot)
        }
        v2::ConditionExpr::PlayerSees { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let slot = emit_honor_yes_no(ps, "Can you physically see that object?", acc, ctx)?;
            EngineConditionExpr::BoundBool(slot)
        }
        v2::ConditionExpr::SubjectHasNoBodyPart { part, .. } => {
            ctx.require_tabletop_honor_system()?;
            let slot = emit_honor_yes_no(
                controller,
                format!("Does that permanent have no remaining {part:?}s?"),
                acc,
                ctx,
            )?;
            EngineConditionExpr::BoundBool(slot)
        }
        _ => return Ok(false),
    };

    let branch_idx = acc.instructions.len();
    acc.push(Instruction::BranchCondition {
        condition: Box::new(eng_cond),
        destination: 0,
    });
    ctx.inside_control_flow_depth += 1;
    let then_res = effect::lower_effects_into(then_body, acc, ctx);
    ctx.inside_control_flow_depth -= 1;
    then_res?;

    if else_body.is_empty() {
        let after = acc.instructions.len();
        if let Instruction::BranchCondition { destination, .. } = &mut acc.instructions[branch_idx]
        {
            *destination = after;
        }
    } else {
        let jump_idx = acc.instructions.len();
        acc.push(Instruction::Jump { destination: 0 });
        let else_start = acc.instructions.len();
        if let Instruction::BranchCondition { destination, .. } = &mut acc.instructions[branch_idx]
        {
            *destination = else_start;
        }
        ctx.inside_control_flow_depth += 1;
        let else_res = effect::lower_effects_into(else_body, acc, ctx);
        ctx.inside_control_flow_depth -= 1;
        else_res?;
        let after = acc.instructions.len();
        if let Instruction::Jump { destination } = &mut acc.instructions[jump_idx] {
            *destination = after;
        }
    }
    Ok(true)
}

/// Emit a strictly gated Tabletop Honor System freeform text input prompt.
fn emit_honor_text(
    chooser: PlayerSelector,
    prompt: impl Into<String>,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<spellwake_engine::toolbox::BindingId> {
    ctx.require_tabletop_honor_system()?;
    let slot = ctx.alloc_binding()?;
    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
        chooser,
        domain: PromptDomain::text(prompt),
        category: ChoiceCategory::TabletopHonorSystem,
        bind_to: slot,
        bind_unchosen: None,
        tag_partition: None,
        auto_resolve_trivial: false,
        option_branches: Vec::new(),
    })));
    Ok(slot)
}

/// Emit a strictly gated Tabletop Honor System numeric count input prompt.
fn emit_honor_number(
    chooser: PlayerSelector,
    min: i64,
    max: i64,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<spellwake_engine::toolbox::BindingId> {
    ctx.require_tabletop_honor_system()?;
    let slot = ctx.alloc_binding()?;
    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
        chooser,
        domain: PromptDomain::Number {
            min: Box::new(EngineValueExpr::literal(RulesInteger::from(min))),
            max: Box::new(EngineValueExpr::literal(RulesInteger::from(max))),
        },
        category: ChoiceCategory::TabletopHonorSystem,
        bind_to: slot,
        bind_unchosen: None,
        tag_partition: None,
        auto_resolve_trivial: false,
        option_branches: Vec::new(),
    })));
    ctx.bindings.last_tabletop_number_binding = Some(slot);
    ctx.has_chosen_number = true;
    Ok(slot)
}

fn vocal_action_prompt(action: &v2::VocalActionSpec) -> String {
    match action {
        v2::VocalActionSpec::SayPhrase { phrase, .. } => format!("Say \"{phrase}\""),
        v2::VocalActionSpec::SayChosenWord { whispered: true } => {
            "Whisper the chosen word".to_owned()
        }
        v2::VocalActionSpec::SayChosenWord { whispered: false } => "Say the chosen word".to_owned(),
        v2::VocalActionSpec::SayChosenSentence => "Say the chosen sentence".to_owned(),
        v2::VocalActionSpec::SayFlavorText { .. } => "Say the card's flavor text".to_owned(),
        v2::VocalActionSpec::SayMiddleName { .. } => "Say that player's middle name".to_owned(),
        v2::VocalActionSpec::ScreamPhrase { phrase } => {
            format!("Scream \"{phrase}\" at the top of your lungs")
        }
        v2::VocalActionSpec::Growl => "Growl".to_owned(),
        v2::VocalActionSpec::Apologize => "Apologize".to_owned(),
        v2::VocalActionSpec::Compliment {
            on_game_play: true, ..
        } => "Compliment that player on their game play".to_owned(),
        v2::VocalActionSpec::Compliment {
            on_game_play: false,
            ..
        } => "Compliment that player".to_owned(),
        v2::VocalActionSpec::Insult { .. } => "Insult that object".to_owned(),
    }
}

fn contest_prompt(kind: &v2::TabletopContestKind) -> &'static str {
    match kind {
        v2::TabletopContestKind::StaringContest => "Did you win the staring contest?",
        v2::TabletopContestKind::RockPaperScissorsBestOfThree => {
            "Did you win the best two-out-of-three Rock, Paper, Scissors match?"
        }
        v2::TabletopContestKind::SevenQuestions { .. } => {
            "Did you win the seven-questions guessing game?"
        }
        v2::TabletopContestKind::BreathHoldingContest => "Did you win the breath-holding contest?",
        v2::TabletopContestKind::ArmWrestle => "Did you win the arm-wrestling match?",
    }
}

fn trivia_category_label(cat: v2::TriviaCategory) -> &'static str {
    match cat {
        v2::TriviaCategory::WhiteCard => "White card",
        v2::TriviaCategory::BlueCard => "Blue card",
        v2::TriviaCategory::BlackCard => "Black card",
        v2::TriviaCategory::RedCard => "Red card",
        v2::TriviaCategory::GreenCard => "Green card",
        v2::TriviaCategory::ArtifactCard => "Artifact card",
        v2::TriviaCategory::EnchantmentCard => "Enchantment card",
        v2::TriviaCategory::InstantCard => "Instant card",
        v2::TriviaCategory::SorceryCard => "Sorcery card",
        v2::TriviaCategory::CreatureCard => "Creature card",
        v2::TriviaCategory::LandCard => "Land card",
        v2::TriviaCategory::PlaneswalkerCard => "Planeswalker card",
        v2::TriviaCategory::CreatureType => "Creature type",
        v2::TriviaCategory::Expansion => "Expansion",
        v2::TriviaCategory::NamedMechanic => "Named mechanic",
        v2::TriviaCategory::LegendaryCard => "Legendary card",
    }
}

fn conjure_dest_for_zone(zone: v2::ZoneKind) -> LowerResult<ConjureDestination> {
    match zone {
        v2::ZoneKind::Hand => Ok(ConjureDestination::Hand),
        v2::ZoneKind::Library => Ok(ConjureDestination::LibraryTop),
        v2::ZoneKind::Battlefield => Ok(ConjureDestination::Battlefield),
        v2::ZoneKind::Graveyard => Ok(ConjureDestination::Graveyard),
        v2::ZoneKind::Exile => Ok(ConjureDestination::Exile),
        _ => Err(LoweringError::Unsupported("v2:effect:wave5-unsupported")),
    }
}

fn player_ref_for_zone_owner(owner: v2::ZoneOwner, fallback: v2::PlayerRef) -> v2::PlayerRef {
    match owner {
        v2::ZoneOwner::Default => fallback,
        v2::ZoneOwner::You => v2::PlayerRef::You,
        v2::ZoneOwner::TargetPlayer => v2::PlayerRef::TargetPlayer,
        v2::ZoneOwner::TargetOpponent => v2::PlayerRef::TargetOpponent,
        v2::ZoneOwner::Opponent => v2::PlayerRef::EachOpponent,
        v2::ZoneOwner::EachPlayer => v2::PlayerRef::EachPlayer,
        // In "each opponent shuffles ... into their library", the possessive
        // refers to the actor, even when the trigger has a different controller.
        v2::ZoneOwner::ThatPlayer
            if matches!(
                fallback,
                v2::PlayerRef::EachOpponent
                    | v2::PlayerRef::EachPlayer
                    | v2::PlayerRef::EachOtherPlayer
            ) =>
        {
            fallback
        }
        v2::ZoneOwner::ThatPlayer => v2::PlayerRef::ThatPlayer,
        v2::ZoneOwner::ItsOwner | v2::ZoneOwner::ItsController => v2::PlayerRef::ItsOwner,
        _ => fallback,
    }
}

fn lower_subject_to_query(
    subject: &v2::SubjectRef,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<ObjectQuery> {
    match subject {
        v2::SubjectRef::SelfObject => Ok(ObjectQuery::Source),
        v2::SubjectRef::Anaphora(_) => {
            if let Some(slot) = ctx.last_moved_binding {
                Ok(ObjectQuery::Bound(slot))
            } else if ctx.has_object_target {
                Ok(ObjectQuery::Targets)
            } else {
                Ok(ObjectQuery::Source)
            }
        }
        v2::SubjectRef::TargetObject { .. } => {
            let (target, count) = atoms::lower_subject_to_target(subject, ctx)?;
            acc.register_target(target, count)?;
            ctx.has_object_target = true;
            Ok(ObjectQuery::Targets)
        }
        v2::SubjectRef::Group(flt) | v2::SubjectRef::All(flt) | v2::SubjectRef::Each(flt) => {
            let eng_flt = filter::lower_object_filter(flt, ctx)?;
            Ok(ObjectQuery::zone(QueryZone::Battlefield, eng_flt))
        }
        _ => Err(LoweringError::Unsupported("v2:effect:wave5-unsupported")),
    }
}

/// Lower deterministic digital-native and strictly isolated Tabletop Honor System `wave5` effects.
pub(crate) fn lower_wave5_effect(
    eff: &v2::Effect,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match eff {
        // -----------------------------------------------------------------------------------------
        // Part 1: Deterministic / Digital-Native Wave 5 Primitives (valid for all formats)
        // -----------------------------------------------------------------------------------------
        v2::Effect::NoOp => Ok(()),

        v2::Effect::TargetOnly(flt) => {
            let subj = v2::SubjectRef::TargetObject {
                count: v2::TargetCount::Exact(1),
                filter: flt.clone(),
                another: false,
            };
            let (target, count) = atoms::lower_subject_to_target(&subj, ctx)?;
            acc.register_target(target, count)?;
            ctx.has_object_target = true;
            Ok(())
        }

        v2::Effect::DestroyPlayer { player } => {
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::GameOutcome(PlayerGameOutcome::Lose),
            ))));
            Ok(())
        }

        v2::Effect::GainCoolness { player, percent } => {
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            acc.push(Instruction::UpdateStateTrack {
                key: Box::new(StateTrackKeySpec {
                    scope: StateTrackScope::Player(Box::new(ps)),
                    name: "coolness".to_owned(),
                }),
                op: StateTrackOp::AddInt(Box::new(EngineValueExpr::literal(RulesInteger::from(
                    i64::from(*percent),
                )))),
            });
            Ok(())
        }

        v2::Effect::ResetCoolness { player } => {
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            acc.push(Instruction::UpdateStateTrack {
                key: Box::new(StateTrackKeySpec {
                    scope: StateTrackScope::Player(Box::new(ps)),
                    name: "coolness".to_owned(),
                }),
                op: StateTrackOp::SetInt(Box::new(EngineValueExpr::literal(0))),
            });
            Ok(())
        }

        v2::Effect::ToggleSwitch { subject } => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            acc.push(Instruction::UpdateStateTrack {
                key: Box::new(StateTrackKeySpec {
                    scope: StateTrackScope::Object(Box::new(query)),
                    name: "switch_on".to_owned(),
                }),
                op: StateTrackOp::ToggleBool,
            });
            Ok(())
        }

        v2::Effect::MillAllButBottom { player, keep } => {
            effect::register_value_expr_player_targets(keep, acc, ctx)?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let keep_expr = value::lower_value_expr(keep, ctx)?;
            let lib_size = EngineValueExpr::QueryCount(Box::new(ObjectQuery::zone(
                QueryZone::Library(Box::new(ps.clone())),
                EngineObjectFilter::default(),
            )));
            let mill_count = EngineValueExpr::Sub(Box::new(lib_size), Box::new(keep_expr));
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::LibraryTop(LibraryTopAction::Mill(mill_count)),
            ))));
            Ok(())
        }

        v2::Effect::PutLibraryIntoHand { player } => {
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let bind_to = ctx.alloc_binding()?;
            acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec {
                source: ObjectQuery::zone(
                    QueryZone::Library(Box::new(ps)),
                    EngineObjectFilter::default(),
                ),
                selection: ZoneSelection::All,
                destination: EngineZoneDest::Hand,
                bind_moved: Some(bind_to),
                bind_snapshots: None,
                bind_unchosen: None,
                bind_succeeded: None,
                tag_moved: None,
                shuffle_library: None,
                attacking_defender: None,
                blocking_attacker: None,
                append_bindings: false,
                conditional_entering_counters: Vec::new(),
                enter_with_noted_counters: false,
                post_exile_grant: None,
                actor: None,
                require_exact_min: false,
            })));
            ctx.last_moved_binding = Some(bind_to);
            Ok(())
        }

        v2::Effect::DiscardExcessHand {
            player,
            max_hand_size,
        } => {
            effect::register_value_expr_player_targets(max_hand_size, acc, ctx)?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let limit = value::lower_value_expr(max_hand_size, ctx)?;
            let loop_slot = ctx.alloc_binding()?;
            let hand_size = EngineValueExpr::QueryCount(Box::new(ObjectQuery::zone(
                QueryZone::Hand(Box::new(PlayerSelector::Bound(loop_slot))),
                EngineObjectFilter::default(),
            )));
            let discard_amount =
                EngineValueExpr::Sub(Box::new(hand_size.clone()), Box::new(limit.clone()));
            let guard = Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::compare(
                    hand_size,
                    Comparison::Greater,
                    limit,
                )),
                destination: 2,
            };
            let discard_op = Instruction::ZoneOp(Box::new(ZoneOpSpec {
                source: ObjectQuery::zone(
                    QueryZone::Hand(Box::new(PlayerSelector::Bound(loop_slot))),
                    EngineObjectFilter::default(),
                ),
                selection: ZoneSelection::Prompt {
                    chooser: PlayerSelector::Bound(loop_slot),
                    min: Box::new(discard_amount.clone()),
                    max: Box::new(discard_amount),
                    constraint: None,
                    category: ChoiceCategory::Generic,
                    hidden: false,
                },
                destination: EngineZoneDest::Graveyard {
                    semantics: GraveyardSemantics::Discard,
                },
                bind_moved: None,
                bind_snapshots: None,
                bind_unchosen: None,
                bind_succeeded: None,
                tag_moved: None,
                shuffle_library: None,
                attacking_defender: None,
                blocking_attacker: None,
                append_bindings: false,
                conditional_entering_counters: Vec::new(),
                enter_with_noted_counters: false,
                post_exile_grant: None,
                actor: None,
                require_exact_min: false,
            }));
            acc.push(Instruction::ForEachPlayerQuery {
                selector: Box::new(ps),
                bind_player: loop_slot,
                body: Box::new(ExecutableBody::new(
                    BodyTarget::None,
                    vec![guard, discard_op],
                )),
            });
            Ok(())
        }

        v2::Effect::ExchangeLifeTotals { player_a, player_b } => {
            let pa = atoms::lower_player_ref(*player_a, acc, ctx)?;
            let pb = atoms::lower_player_ref(*player_b, acc, ctx)?;
            acc.push(Instruction::AdjustLife(Box::new(
                AdjustLifeSpec::exchange_totals(pa, pb),
            )));
            Ok(())
        }

        v2::Effect::ExchangeLifeWithStat {
            player,
            subject,
            stat,
        } => {
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let obj_q = lower_subject_to_query(subject, acc, ctx)?;
            let eng_stat = match stat {
                spellwake_oracle_compiler::ast::StatKind::Power => {
                    spellwake_engine::program::ObjectStatKind::Power
                }
                spellwake_oracle_compiler::ast::StatKind::Toughness => {
                    spellwake_engine::program::ObjectStatKind::Toughness
                }
                _ => return Err(LoweringError::Unsupported("v2:exchange-life-with-stat")),
            };
            acc.push(Instruction::AdjustLife(Box::new(AdjustLifeSpec {
                players: ps,
                op: spellwake_engine::toolbox::LifeOp::ExchangeWithStat {
                    object: Box::new(obj_q),
                    stat: eng_stat,
                },
                bind_amount: None,
            })));
            Ok(())
        }

        v2::Effect::BecomeBlockedBy { attackers, blocker } => {
            let atk_query = lower_subject_to_query(attackers, acc, ctx)?;
            let blk_query = lower_subject_to_query(blocker, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                blk_query,
                EngineObjectMutation::Combat(ObjectCombatOp::PutBlockingTarget(Box::new(
                    atk_query,
                ))),
            ))));
            Ok(())
        }

        v2::Effect::CursePlayer(player) => {
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            // Use a fresh local ID on the token's own Program rather than `ctx.alloc_triggered_id()`,
            // which resets the enclosing ability's target/binding state.
            let upkeep_loss = TriggeredAbility {
                id: TriggeredAbilityId(1),
                condition: TriggerSpec::new(TriggerEvent::StepBegan {
                    step: Step::Upkeep,
                    player: TriggerPlayerScope::EnchantedPlayer,
                }),
                grouping: TriggerGrouping::EachOccurrence,
                body: ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::lose(
                        PlayerSelector::Resolving(ResolvingPlayer::EnchantedPlayer),
                        EngineValueExpr::literal(1),
                    )))],
                ),
            };
            let mut program = Program::new(
                BTreeSet::from([CardType::Enchantment]),
                BTreeSet::new(),
                BTreeSet::new(),
                ProgramKind::Permanent(PermanentDefinition {
                    as_enters_body: None,
                    entry_tap_unless_pay_life: None,
                    x_mana_allowed_types: BTreeSet::new(),
                    x_mana_max_one_per_color: false,
                    entry_tap: None,
                    attachment: Some(AttachmentKind::aura(EnchantRestriction::Player)),
                    printed_pt: None,
                    casting_cost: None,
                }),
            );
            program
                .enchantment_subtypes
                .insert(EnchantmentSubtype::Aura);
            program
                .enchantment_subtypes
                .insert(EnchantmentSubtype::Curse);
            program.effect_defined_colors = Some(BTreeSet::from([Color::Black]));
            program.triggered.push(upkeep_loss);
            let name = TokenName::Specified(
                EnglishCardName::new("Curse".to_owned())
                    .map_err(|_| LoweringError::Unsupported("v2:effect:wave5-unsupported"))?,
            );
            let def = TokenDefinition::new(program, name, ctx.vocab)
                .map_err(|_| LoweringError::Unsupported("v2:effect:wave5-unsupported"))?;
            acc.push(Instruction::MutateObject(Box::new(
                MutateObjectSpec::create_aura_token_attached_to_player(ps, Box::new(def)),
            )));
            Ok(())
        }

        v2::Effect::RemoveFromGame { subject } => {
            let query = lower_subject_to_query(subject, acc, ctx)?;
            let bind_to = ctx.alloc_binding()?;
            acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec {
                source: query,
                selection: ZoneSelection::All,
                destination: EngineZoneDest::Exile {
                    face_down: false,
                    viewer: None,
                    link_to_source: false,
                    delayed_return: None,
                    link_group: None,
                },
                bind_moved: Some(bind_to),
                bind_snapshots: None,
                bind_unchosen: None,
                bind_succeeded: None,
                tag_moved: Some((
                    TagKey::Label("absolutely_removed_from_game".to_owned()),
                    TagValue::Flag(true),
                )),
                shuffle_library: None,
                attacking_defender: None,
                blocking_attacker: None,
                append_bindings: false,
                conditional_entering_counters: Vec::new(),
                enter_with_noted_counters: false,
                post_exile_grant: None,
                actor: None,
                require_exact_min: false,
            })));
            ctx.last_moved_binding = Some(bind_to);
            Ok(())
        }

        v2::Effect::DieBecomesCreatureToken { colors, subtype } => {
            let mut creature_subtypes = BTreeSet::new();
            if let Some(id) = ctx.vocab.resolve_label(subtype) {
                creature_subtypes.insert(id);
            }
            let mut program = Program::new(
                BTreeSet::from([CardType::Creature]),
                creature_subtypes,
                BTreeSet::new(),
                ProgramKind::Permanent(PermanentDefinition {
                    as_enters_body: None,
                    entry_tap_unless_pay_life: None,
                    x_mana_allowed_types: BTreeSet::new(),
                    x_mana_max_one_per_color: false,
                    entry_tap: None,
                    attachment: None,
                    printed_pt: Some(PrintedPowerToughness::from(PowerToughness {
                        power: RulesInteger::from(0),
                        toughness: RulesInteger::from(0),
                    })),
                    casting_cost: None,
                }),
            );
            program.effect_defined_colors = Some(atoms::lower_color_set(*colors));
            let name = TokenName::Specified(
                EnglishCardName::new("Die".to_owned())
                    .map_err(|_| LoweringError::Unsupported("v2:effect:wave5-unsupported"))?,
            );
            let def = TokenDefinition::new(program, name, ctx.vocab)
                .map_err(|_| LoweringError::Unsupported("v2:effect:wave5-unsupported"))?;
            let die_val = EngineValueExpr::EventValue(EventValueKind::LastDieRoll);
            acc.push(Instruction::CreateTokens {
                creations: vec![TokenCreation {
                    enters_tapped: false,
                    definition: def,
                    amount: EngineValueExpr::literal(1),
                    base_size: Some(TokenSize::AtCreation(die_val)),
                    recipients: TokenRecipients::Controller,
                    attacking_defender: None,
                }],
            });
            ctx.bindings.has_created_tokens = true;
            Ok(())
        }

        v2::Effect::DieRollResultBranch { min, max, body } => {
            let die_val = EngineValueExpr::EventValue(EventValueKind::LastDieRoll);
            let lower_cond = EngineConditionExpr::compare(
                die_val.clone(),
                Comparison::GreaterOrEqual,
                EngineValueExpr::literal(RulesInteger::from(i64::from(*min))),
            );
            let cond = if let Some(hi) = max {
                EngineConditionExpr::And(vec![
                    lower_cond,
                    EngineConditionExpr::compare(
                        die_val,
                        Comparison::LessOrEqual,
                        EngineValueExpr::literal(RulesInteger::from(i64::from(*hi))),
                    ),
                ])
            } else {
                lower_cond
            };
            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(cond),
                destination: 0,
            });
            ctx.inside_control_flow_depth += 1;
            let res = effect::lower_effects_into(body, acc, ctx);
            ctx.inside_control_flow_depth -= 1;
            res?;
            let after = acc.instructions.len();
            if let Instruction::BranchCondition { destination, .. } =
                &mut acc.instructions[branch_idx]
            {
                *destination = after;
            }
            Ok(())
        }

        v2::Effect::ChooseLetters { count } => {
            if *count == 0 {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            }
            for _ in 0..*count {
                let slot = ctx.alloc_binding()?;
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    domain: PromptDomain::Letter {
                        consonants_only: false,
                    },
                    category: ChoiceCategory::Generic,
                    bind_to: slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                })));
                ctx.bindings.last_chosen_letter = Some(slot);
            }
            Ok(())
        }

        v2::Effect::CreateTokenCards {
            actor,
            count,
            card_name,
            destination,
            shuffle_into,
        } => {
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            let target_player = player_ref_for_zone_owner(destination.owner, *actor);
            let ps = atoms::lower_player_ref(target_player, acc, ctx)?;
            let amount = value::lower_value_expr(count, ctx)?;
            let dest = conjure_dest_for_zone(destination.zone)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps.clone(),
                EnginePlayerMutation::ConjureCards(Box::new(ConjureSpec {
                    count: amount,
                    card_names: vec![card_name.clone()],
                    random: false,
                    destination: dest,
                    attached_to: None,
                    reveal: false,
                })),
            ))));
            if *shuffle_into && destination.zone == v2::ZoneKind::Library {
                acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec::shuffle(ps))));
            }
            Ok(())
        }

        v2::Effect::CreateCardCopy { actor, card_name } => {
            let ps = atoms::lower_player_ref(*actor, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::ConjureCards(Box::new(ConjureSpec {
                    count: EngineValueExpr::literal(1),
                    card_names: vec![card_name.clone()],
                    random: false,
                    destination: ConjureDestination::Exile,
                    attached_to: None,
                    reveal: true,
                })),
            ))));
            ctx.last_moved_binding = None;
            Ok(())
        }

        v2::Effect::ChooseRandomCardFromList { card_names, action } => {
            if card_names.is_empty() {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            }
            let controller = PlayerSelector::Resolving(ResolvingPlayer::Controller);
            match action {
                v2::RandomCardListAction::CreateTokenCopy => {
                    acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                        controller,
                        EnginePlayerMutation::ConjureCards(Box::new(ConjureSpec {
                            count: EngineValueExpr::literal(1),
                            card_names: card_names.clone(),
                            random: true,
                            destination: ConjureDestination::Battlefield,
                            attached_to: None,
                            reveal: true,
                        })),
                    ))));
                }
                v2::RandomCardListAction::CastCopy {
                    without_paying_mana_cost,
                    optional,
                } => {
                    acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                        controller.clone(),
                        EnginePlayerMutation::ConjureCards(Box::new(ConjureSpec {
                            count: EngineValueExpr::literal(1),
                            card_names: card_names.clone(),
                            random: true,
                            destination: ConjureDestination::Exile,
                            attached_to: None,
                            reveal: true,
                        })),
                    ))));
                    let mut cast_spec = ImmediateCastSpec::new(
                        ObjectQuery::LastMoved,
                        controller,
                        *optional,
                        *without_paying_mana_cost,
                        false,
                    );
                    cast_spec.copy_card = true;
                    acc.push(Instruction::StackOp(Box::new(
                        spellwake_engine::toolbox::StackOpSpec::immediate_cast(cast_spec),
                    )));
                    ctx.cast_spell_in_body = true;
                }
            }
            Ok(())
        }

        v2::Effect::PutRandomFromRandomGraveyard {
            filter: flt,
            controller,
        } => {
            let eng_flt = filter::lower_object_filter(flt, ctx)?;
            let ctrl_sel = atoms::lower_player_ref(*controller, acc, ctx)?;
            let bind_to = ctx.alloc_binding()?;
            acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec {
                source: ObjectQuery::zone(
                    QueryZone::Graveyard(Box::new(PlayerSelector::Group(
                        AffectedPlayers::EachPlayer,
                    ))),
                    eng_flt,
                ),
                selection: ZoneSelection::Random {
                    count: Box::new(EngineValueExpr::literal(1)),
                    chooser: ctrl_sel.clone(),
                },
                destination: EngineZoneDest::Battlefield {
                    controller: ZoneController::Player(Box::new(ctrl_sel)),
                    tapped: false,
                    attacking: false,
                    transformed: false,
                    face_down: None,
                    entering_counters: Vec::new(),
                    attach_to: None,
                },
                bind_moved: Some(bind_to),
                bind_snapshots: None,
                bind_unchosen: None,
                bind_succeeded: None,
                tag_moved: None,
                shuffle_library: None,
                attacking_defender: None,
                blocking_attacker: None,
                append_bindings: false,
                conditional_entering_counters: Vec::new(),
                enter_with_noted_counters: false,
                post_exile_grant: None,
                actor: None,
                require_exact_min: false,
            })));
            ctx.last_moved_binding = Some(bind_to);
            Ok(())
        }

        v2::Effect::ExileTopAsResource { player, count } => {
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let amount = value::lower_value_expr(count, ctx)?;
            let bind_to = ctx.alloc_binding()?;
            acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec {
                source: ObjectQuery::ZoneScan {
                    zone: QueryZone::Library(Box::new(ps)),
                    filter: Box::new(EngineObjectFilter::default()),
                    slice: spellwake_engine::toolbox::QuerySlice::Top(Box::new(amount)),
                },
                selection: ZoneSelection::All,
                destination: EngineZoneDest::Exile {
                    face_down: false,
                    viewer: None,
                    link_to_source: true,
                    delayed_return: None,
                    link_group: None,
                },
                bind_moved: Some(bind_to),
                bind_snapshots: None,
                bind_unchosen: None,
                bind_succeeded: None,
                tag_moved: None,
                shuffle_library: None,
                attacking_defender: None,
                blocking_attacker: None,
                append_bindings: false,
                conditional_entering_counters: Vec::new(),
                enter_with_noted_counters: false,
                post_exile_grant: None,
                actor: None,
                require_exact_min: false,
            })));
            ctx.last_moved_binding = Some(bind_to);
            Ok(())
        }

        v2::Effect::PutSourceResourcesIntoOwnersHand { count } => {
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            let amount = value::lower_value_expr(count, ctx)?;
            let bind_to = ctx.alloc_binding()?;
            acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec {
                source: ObjectQuery::LinkedExile { group: None },
                selection: ZoneSelection::Prompt {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    min: Box::new(amount.clone()),
                    max: Box::new(amount),
                    constraint: None,
                    category: ChoiceCategory::Generic,
                    hidden: false,
                },
                destination: EngineZoneDest::Hand,
                bind_moved: Some(bind_to),
                bind_snapshots: None,
                bind_unchosen: None,
                bind_succeeded: None,
                tag_moved: None,
                shuffle_library: None,
                attacking_defender: None,
                blocking_attacker: None,
                append_bindings: false,
                conditional_entering_counters: Vec::new(),
                enter_with_noted_counters: false,
                post_exile_grant: None,
                actor: None,
                require_exact_min: false,
            })));
            ctx.last_moved_binding = Some(bind_to);
            Ok(())
        }

        v2::Effect::ResolveIndicatedTableEffect => {
            let has_roll = acc.instructions.iter().any(|ins| {
                matches!(
                    ins,
                    Instruction::MutatePlayer(spec)
                        if matches!(
                            spec.op,
                            EnginePlayerMutation::RandomEvent(RandomEventOp::RollDie { .. })
                        )
                )
            });
            if !has_roll {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            }
            ctx.pending_die_table_dispatch = true;
            Ok(())
        }

        v2::Effect::SearchLibraryForIndicatedTableCard {
            player,
            reveal,
            destination,
            shuffle,
        } => {
            let has_roll = acc.instructions.iter().any(|ins| {
                matches!(
                    ins,
                    Instruction::MutatePlayer(spec)
                        if matches!(
                            spec.op,
                            EnginePlayerMutation::RandomEvent(RandomEventOp::RollDie { .. })
                        )
                )
            });
            if !has_roll {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            }
            ctx.pending_die_table_search = Some(crate::v2_lowering::ctx::DieTableSearchSpec {
                player: *player,
                reveal: *reveal,
                destination: *destination,
                shuffle: *shuffle,
            });
            Ok(())
        }

        v2::Effect::PlaneswalkTo(plane_name) => {
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                EnginePlayerMutation::PlaneswalkToNamed {
                    plane_name: plane_name.clone(),
                },
            ))));
            Ok(())
        }

        v2::Effect::ExchangeControlAndZones {
            other,
            include_permanents,
            include_hands,
            include_libraries,
            include_graveyards,
        } => {
            let other_ps = atoms::lower_player_ref(*other, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                EnginePlayerMutation::ExchangeControlAndZones {
                    other: Box::new(other_ps),
                    include_permanents: *include_permanents,
                    include_hands: *include_hands,
                    include_libraries: *include_libraries,
                    include_graveyards: *include_graveyards,
                },
            ))));
            Ok(())
        }

        v2::Effect::PlayerChoosesWhetherAttacks {
            chooser,
            creature,
            duration,
        } => {
            let chooser_ps = atoms::lower_player_ref(*chooser, acc, ctx)?;
            let query = lower_subject_to_query(creature, acc, ctx)?;
            let eng_dur = atoms::lower_duration(duration)?;
            let slot = ctx.alloc_binding()?;
            let must_attack = ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::resolved_parts(
                        query.clone(),
                        ResolvedPartsSpec(vec![ResolvedPartSpec::BlockingRestriction(
                            BlockingRestriction::MustAttackEachCombatIfAble,
                        )]),
                        eng_dur.clone(),
                    ),
                ))],
            );
            let cant_attack = ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::resolved_parts(
                        query,
                        ResolvedPartsSpec(vec![ResolvedPartSpec::BlockingRestriction(
                            BlockingRestriction::CannotAttack,
                        )]),
                        eng_dur,
                    ),
                ))],
            );
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: chooser_ps,
                domain: PromptDomain::Options {
                    labels: vec![
                        "Must attack this turn".to_owned(),
                        "Can't attack this turn".to_owned(),
                    ],
                    min: 1,
                    max: 1,
                    allow_repeat: false,
                    secret: false,
                    exclude_used_on_source: false,
                    dynamic_count: None,
                },
                category: ChoiceCategory::Generic,
                bind_to: slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: vec![must_attack, cant_attack],
            })));
            Ok(())
        }

        v2::Effect::RerollDie { .. } => {
            let sides = std::num::NonZeroU16::new(6).expect("6 is non-zero");
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                EnginePlayerMutation::RandomEvent(RandomEventOp::RollDie {
                    sides,
                    count: EngineValueExpr::literal(1),
                    mode: DieRollMode::Sum,
                    bonus: None,
                    bands: Vec::new(),
                }),
            ))));
            Ok(())
        }

        v2::Effect::ReflipCoin { .. } => {
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                EnginePlayerMutation::RandomEvent(RandomEventOp::FlipCoins {
                    mode: CoinFlipMode::Single,
                    win_body: None,
                    lose_body: None,
                    lose_destination: None,
                }),
            ))));
            Ok(())
        }

        v2::Effect::DiscardUnlessChallenged {
            target,
            discard_count,
            reveal_filter,
            reveal_count,
            challenge_fail_discard,
        } => {
            let target_ps = atoms::lower_player_ref(*target, acc, ctx)?;
            let controller = PlayerSelector::Resolving(ResolvingPlayer::Controller);
            let rev_flt = filter::lower_object_filter(reveal_filter, ctx)?;
            let choice_slot = ctx.alloc_binding()?;
            let reveal_slot = ctx.alloc_binding()?;
            let discard_normal = ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::ZoneOp(Box::new(ZoneOpSpec {
                    source: ObjectQuery::zone(
                        QueryZone::Hand(Box::new(target_ps.clone())),
                        EngineObjectFilter::default(),
                    ),
                    selection: ZoneSelection::Prompt {
                        chooser: target_ps.clone(),
                        min: Box::new(EngineValueExpr::literal(RulesInteger::from(i64::from(
                            *discard_count,
                        )))),
                        max: Box::new(EngineValueExpr::literal(RulesInteger::from(i64::from(
                            *discard_count,
                        )))),
                        constraint: None,
                        category: ChoiceCategory::Generic,
                        hidden: false,
                    },
                    destination: EngineZoneDest::Graveyard {
                        semantics: GraveyardSemantics::Discard,
                    },
                    bind_moved: None,
                    bind_snapshots: None,
                    bind_unchosen: None,
                    bind_succeeded: None,
                    tag_moved: None,
                    shuffle_library: None,
                    attacking_defender: None,
                    blocking_attacker: None,
                    append_bindings: false,
                    conditional_entering_counters: Vec::new(),
                    enter_with_noted_counters: false,
                    post_exile_grant: None,
                    actor: None,
                    require_exact_min: false,
                }))],
            );
            let challenge_body = ExecutableBody::new(
                BodyTarget::None,
                vec![
                    Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                        chooser: controller.clone(),
                        domain: PromptDomain::Objects {
                            query: ObjectQuery::zone(
                                QueryZone::Hand(Box::new(controller)),
                                rev_flt,
                            ),
                            min: Box::new(EngineValueExpr::literal(0)),
                            max: Box::new(EngineValueExpr::literal(RulesInteger::from(i64::from(
                                *reveal_count,
                            )))),
                            constraint: None,
                            max_total_power: None,
                            min_total_power: None,
                            hidden: false,
                            append_bindings: false,
                        },
                        category: ChoiceCategory::Generic,
                        bind_to: reveal_slot,
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: false,
                        option_branches: Vec::new(),
                    })),
                    Instruction::BranchCondition {
                        condition: Box::new(EngineConditionExpr::compare(
                            EngineValueExpr::QueryCount(Box::new(ObjectQuery::Bound(reveal_slot))),
                            Comparison::GreaterOrEqual,
                            EngineValueExpr::literal(RulesInteger::from(i64::from(*reveal_count))),
                        )),
                        destination: 3,
                    },
                    Instruction::ZoneOp(Box::new(ZoneOpSpec {
                        source: ObjectQuery::zone(
                            QueryZone::Hand(Box::new(target_ps.clone())),
                            EngineObjectFilter::default(),
                        ),
                        selection: ZoneSelection::Prompt {
                            chooser: target_ps.clone(),
                            min: Box::new(EngineValueExpr::literal(RulesInteger::from(i64::from(
                                *challenge_fail_discard,
                            )))),
                            max: Box::new(EngineValueExpr::literal(RulesInteger::from(i64::from(
                                *challenge_fail_discard,
                            )))),
                            constraint: None,
                            category: ChoiceCategory::Generic,
                            hidden: false,
                        },
                        destination: EngineZoneDest::Graveyard {
                            semantics: GraveyardSemantics::Discard,
                        },
                        bind_moved: None,
                        bind_snapshots: None,
                        bind_unchosen: None,
                        bind_succeeded: None,
                        tag_moved: None,
                        shuffle_library: None,
                        attacking_defender: None,
                        blocking_attacker: None,
                        append_bindings: false,
                        conditional_entering_counters: Vec::new(),
                        enter_with_noted_counters: false,
                        post_exile_grant: None,
                        actor: None,
                        require_exact_min: false,
                    })),
                ],
            );
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: target_ps,
                domain: PromptDomain::Options {
                    labels: vec!["Discard".to_owned(), "Challenge".to_owned()],
                    min: 1,
                    max: 1,
                    allow_repeat: false,
                    secret: false,
                    exclude_used_on_source: false,
                    dynamic_count: None,
                },
                category: ChoiceCategory::Generic,
                bind_to: choice_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: vec![discard_normal, challenge_body],
            })));
            Ok(())
        }

        v2::Effect::SkipFutureUpkeepDiceRollsForSource => {
            ctx.has_skip_upkeep_dice_rolls = true;
            acc.push(Instruction::UpdateStateTrack {
                key: Box::new(StateTrackKeySpec {
                    scope: StateTrackScope::Object(Box::new(ObjectQuery::Source)),
                    name: "skip_upkeep_dice_rolls".to_owned(),
                }),
                op: StateTrackOp::SetInt(Box::new(EngineValueExpr::literal(1))),
            });
            Ok(())
        }

        v2::Effect::GainBoon {
            player,
            one_time,
            trigger,
        } => {
            let mut trig_ability = (**trigger).clone();
            if *one_time && let v2::Ability::Triggered { ref mut body, .. } = trig_ability {
                body.push(v2::Effect::MutatePlayer {
                    player: v2::PlayerRef::You,
                    mutation: v2::PlayerMutation::Action(v2::PlayerActionKind::LoseSelfEmblem),
                    duration: v2::Duration::Instant,
                });
            }
            let face = v2::CompiledFaceV2 {
                name: "Boon".to_owned(),
                abilities: vec![trig_ability],
                ..Default::default()
            };
            let emblem_eff = v2::Effect::MutatePlayer {
                player: *player,
                mutation: v2::PlayerMutation::CreateEmblem(Box::new(face)),
                duration: v2::Duration::Instant,
            };
            effect::lower_effects_into(&[emblem_eff], acc, ctx)
        }

        v2::Effect::NoteDieRollTotal => {
            acc.push(Instruction::UpdateStateTrack {
                key: Box::new(StateTrackKeySpec {
                    scope: StateTrackScope::Object(Box::new(ObjectQuery::Source)),
                    name: "noted_die_roll_total".to_owned(),
                }),
                op: StateTrackOp::SetInt(Box::new(EngineValueExpr::EventValue(
                    EventValueKind::LastDieRoll,
                ))),
            });
            Ok(())
        }

        v2::Effect::SubgameWinnerKeepsStartingCard => {
            let winner_sel = PlayerSelector::SubgameWinners;
            let source = if let Some(slot) = ctx.bindings.last_subgame_starting_cards_binding {
                ObjectQuery::Bound(slot)
            } else {
                ObjectQuery::zone(
                    QueryZone::Library(Box::new(winner_sel.clone())),
                    EngineObjectFilter::default(),
                )
            };
            acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec {
                source,
                selection: ZoneSelection::Prompt {
                    chooser: winner_sel.clone(),
                    min: Box::new(EngineValueExpr::literal(0)),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint: None,
                    category: ChoiceCategory::Subgame,
                    hidden: false,
                },
                destination: EngineZoneDest::Battlefield {
                    controller: ZoneController::Player(Box::new(winner_sel)),
                    tapped: false,
                    attacking: false,
                    transformed: false,
                    face_down: None,
                    entering_counters: Vec::new(),
                    attach_to: None,
                },
                bind_moved: None,
                bind_snapshots: None,
                bind_unchosen: None,
                bind_succeeded: None,
                tag_moved: None,
                shuffle_library: None,
                attacking_defender: None,
                blocking_attacker: None,
                append_bindings: false,
                conditional_entering_counters: Vec::new(),
                enter_with_noted_counters: false,
                post_exile_grant: None,
                actor: None,
                require_exact_min: false,
            })));
            Ok(())
        }

        v2::Effect::BanCardForMatch {
            player,
            exclude_basic_lands: _,
        } => {
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let name_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps,
                domain: PromptDomain::card_name(false),
                category: ChoiceCategory::Generic,
                bind_to: name_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            let named_flt = filter::lower_object_filter(
                &v2::ObjectFilter {
                    predicates: vec![v2::FilterPredicate::OfChosenName],
                    ..Default::default()
                },
                ctx,
            )?;
            let each_player = PlayerSelector::Group(AffectedPlayers::EachPlayer);
            for zone in [
                QueryZone::Battlefield,
                QueryZone::Graveyard(Box::new(each_player.clone())),
                QueryZone::Hand(Box::new(each_player.clone())),
                QueryZone::Library(Box::new(each_player)),
            ] {
                acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec {
                    source: ObjectQuery::zone(zone, named_flt),
                    selection: ZoneSelection::All,
                    destination: EngineZoneDest::Exile {
                        face_down: false,
                        viewer: None,
                        link_to_source: false,
                        delayed_return: None,
                        link_group: None,
                    },
                    bind_moved: None,
                    bind_snapshots: None,
                    bind_unchosen: None,
                    bind_succeeded: None,
                    tag_moved: Some((
                        TagKey::Label("banned_for_match".to_owned()),
                        TagValue::Flag(true),
                    )),
                    shuffle_library: None,
                    attacking_defender: None,
                    blocking_attacker: None,
                    append_bindings: false,
                    conditional_entering_counters: Vec::new(),
                    enter_with_noted_counters: false,
                    post_exile_grant: None,
                    actor: None,
                    require_exact_min: false,
                })));
            }
            Ok(())
        }

        // -----------------------------------------------------------------------------------------
        // Part 2: Tabletop Honor System Primitives (STRICTLY isolated to !required_by_base_formats)
        // -----------------------------------------------------------------------------------------
        v2::Effect::AskPersonOutsideTheGame { prompt } => {
            ctx.require_tabletop_honor_system()?;
            let controller = PlayerSelector::Resolving(ResolvingPlayer::Controller);
            match prompt {
                v2::BystanderPromptKind::YesNoQuoted(q) => {
                    let slot = emit_honor_yes_no(
                        controller,
                        format!("Ask a person outside the game: \"{q}\""),
                        acc,
                        ctx,
                    )?;
                    ctx.bindings.last_bystander_binding = Some(slot);
                }
                v2::BystanderPromptKind::YesNoQuestion(q) => {
                    let label = match q {
                        v2::BystanderYesNoQuestion::StoryMakesSense => {
                            "Ask a person outside the game: Does the story of what will happen make sense?".to_owned()
                        }
                        v2::BystanderYesNoQuestion::LooksDangerous(_) => {
                            "Ask a person outside the game: Does that object look dangerous to them?".to_owned()
                        }
                        v2::BystanderYesNoQuestion::HighFive(_) => {
                            "Ask a person outside the game to high-five that player. Did they?".to_owned()
                        }
                    };
                    let slot = emit_honor_yes_no(controller, label, acc, ctx)?;
                    ctx.bindings.last_bystander_binding = Some(slot);
                }
                v2::BystanderPromptKind::ChooseObject { filter: flt, .. } => {
                    let eng_flt = filter::lower_object_filter(flt, ctx)?;
                    let slot = ctx.alloc_binding()?;
                    acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                        chooser: controller,
                        domain: PromptDomain::Objects {
                            query: ObjectQuery::zone(QueryZone::Battlefield, eng_flt),
                            min: Box::new(EngineValueExpr::literal(1)),
                            max: Box::new(EngineValueExpr::literal(1)),
                            constraint: None,
                            max_total_power: None,
                            min_total_power: None,
                            hidden: false,
                            append_bindings: false,
                        },
                        category: ChoiceCategory::TabletopHonorSystem,
                        bind_to: slot,
                        bind_unchosen: None,
                        tag_partition: None,
                        auto_resolve_trivial: false,
                        option_branches: Vec::new(),
                    })));
                    ctx.last_moved_binding = Some(slot);
                }
                v2::BystanderPromptKind::RateArtOnScale { min, max, .. } => {
                    emit_honor_number(controller, i64::from(*min), i64::from(*max), acc, ctx)?;
                }
                v2::BystanderPromptKind::GiveOneWordClue { .. } => {
                    emit_honor_text(
                        controller,
                        "Give a person outside the game a one-word clue not on the card",
                        acc,
                        ctx,
                    )?;
                }
                v2::BystanderPromptKind::GuessWord => {
                    let slot = emit_honor_yes_no(
                        controller,
                        "Did the person outside the game guess a word in the card's name?",
                        acc,
                        ctx,
                    )?;
                    ctx.bindings.last_bystander_binding = Some(slot);
                }
                v2::BystanderPromptKind::CallAndChooseMode => {
                    emit_honor_text(
                        controller,
                        "Call a person outside the game and record their chosen mode",
                        acc,
                        ctx,
                    )?;
                }
            }
            Ok(())
        }

        v2::Effect::PerformVocalAction {
            player,
            action,
            repeat,
        } => {
            ctx.require_tabletop_honor_system()?;
            if let Some(r) = repeat {
                effect::register_value_expr_player_targets(r, acc, ctx)?;
            }
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let prompt = format!("Did you perform: {}?", vocal_action_prompt(action));
            emit_honor_yes_no(ps, prompt, acc, ctx)?;
            Ok(())
        }

        v2::Effect::TabletopContest {
            challenger,
            opponent,
            kind,
        } => {
            ctx.require_tabletop_honor_system()?;
            if matches!(opponent, v2::PlayerRef::ItsController) && !acc.target_set {
                acc.register_target(
                    BodyTarget::Object {
                        zone: spellwake_engine::program::TargetZone::Battlefield,
                        filter: EngineObjectFilter::creature(),
                    },
                    v2::TargetCount::Exact(1),
                )?;
            }
            let ps = atoms::lower_player_ref(*challenger, acc, ctx)?;
            let opp = atoms::lower_player_ref(*opponent, acc, ctx)?;
            let slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps,
                domain: PromptDomain::yes_no_against(contest_prompt(kind), opp),
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            ctx.bindings.last_tabletop_yes_no_binding = Some(slot);
            ctx.last_succeeded_binding = Some(slot);
            Ok(())
        }

        v2::Effect::PhysicalDropCards {
            player,
            min_height_feet,
            ..
        } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(
                ps,
                format!("Drop cards from at least {min_height_feet} foot/feet. Did they succeed?"),
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::PhysicalThrowCards {
            player,
            min_distance_feet,
            ..
        } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(
                ps,
                format!("Throw card from at least {min_distance_feet} feet. Did it hit?"),
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::StackDiceOnOneAnother { player } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_number(ps, 0, 50, acc, ctx)?;
            Ok(())
        }

        v2::Effect::StackDiceOn { player, count, .. } => {
            ctx.require_tabletop_honor_system()?;
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(
                ps,
                "Did you successfully stack the dice on the permanent?",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::PhysicalJumpOver { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_number(ps, 0, 99, acc, ctx)?;
            Ok(())
        }

        v2::Effect::SpinObject { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(ps, "Spin the object on the table", acc, ctx)?;
            Ok(())
        }

        v2::Effect::RollDiceOntoSurface { player, count, .. } => {
            ctx.require_tabletop_honor_system()?;
            effect::register_value_expr_player_targets(count, acc, ctx)?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(ps, "Roll the dice onto the playing area", acc, ctx)?;
            Ok(())
        }

        v2::Effect::SayPhraseWithName {
            player,
            phrase,
            name_target,
            ..
        } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            if matches!(name_target, v2::SayNameTarget::AnyCreatureCardName) {
                let name_slot = ctx.alloc_binding()?;
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: ps.clone(),
                    domain: PromptDomain::card_name(true),
                    category: ChoiceCategory::TabletopHonorSystem,
                    bind_to: name_slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                })));
            }
            emit_honor_yes_no(
                ps,
                format!("Did you say \"{phrase}\" with the card name?"),
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::SayPhrase {
            player,
            phrase,
            yelled,
        } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let verb = if *yelled { "yell" } else { "say" };
            emit_honor_yes_no(ps, format!("Did you {verb} \"{phrase}\"?"), acc, ctx)?;
            Ok(())
        }

        v2::Effect::AnnounceCardName { player, filter } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let slot = ctx.alloc_binding()?;
            if let [z] = filter.zones.as_slice() {
                let mut stripped = filter.clone();
                stripped.zones.clear();
                let obj_filter = super::filter::lower_object_filter(&stripped, ctx)?;
                let qzone = match z.zone {
                    v2::ZoneKind::Graveyard => {
                        let owner = match z.owner {
                            v2::ZoneOwner::You | v2::ZoneOwner::Default => ps.clone(),
                            v2::ZoneOwner::Opponent => {
                                PlayerSelector::Group(AffectedPlayers::EachOpponent)
                            }
                            _ => ps.clone(),
                        };
                        QueryZone::Graveyard(Box::new(owner))
                    }
                    v2::ZoneKind::Hand => QueryZone::Hand(Box::new(ps.clone())),
                    v2::ZoneKind::Library => QueryZone::Library(Box::new(ps.clone())),
                    v2::ZoneKind::Exile => QueryZone::Exile,
                    v2::ZoneKind::Battlefield => QueryZone::Battlefield,
                    _ => QueryZone::Graveyard(Box::new(ps.clone())),
                };
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: ps,
                    domain: PromptDomain::Objects {
                        query: ObjectQuery::ZoneScan {
                            zone: qzone,
                            filter: Box::new(obj_filter),
                            slice: spellwake_engine::toolbox::QuerySlice::All,
                        },
                        min: Box::new(EngineValueExpr::literal(1)),
                        max: Box::new(EngineValueExpr::literal(1)),
                        constraint: None,
                        max_total_power: None,
                        min_total_power: None,
                        hidden: false,
                        append_bindings: false,
                    },
                    category: ChoiceCategory::TabletopHonorSystem,
                    bind_to: slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                })));
                ctx.last_moved_binding = Some(slot);
            } else {
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: ps,
                    domain: PromptDomain::card_name(true),
                    category: ChoiceCategory::TabletopHonorSystem,
                    bind_to: slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                })));
            }
            Ok(())
        }

        v2::Effect::IntroduceCard { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(
                ps,
                "Did you introduce the exiled card with a new introduction?",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::SingSongWithChosenWord { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(
                ps,
                "Did you sing a song containing the chosen word while searching and shuffling?",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::LaudObjectToOutsidePeople { player, filter } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let ef = filter::lower_object_filter(filter, ctx)?;
            let obj_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps.clone(),
                domain: PromptDomain::Objects {
                    query: ObjectQuery::zone(QueryZone::Battlefield, ef),
                    min: Box::new(EngineValueExpr::literal(1)),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint: None,
                    max_total_power: None,
                    min_total_power: None,
                    hidden: false,
                    append_bindings: false,
                },
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: obj_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            ctx.last_moved_binding = Some(obj_slot);
            emit_honor_number(ps, 0, 99, acc, ctx)?;
            Ok(())
        }

        v2::Effect::TimedAction {
            player,
            seconds,
            action,
        } => {
            ctx.require_tabletop_honor_system()?;
            if action.is_empty() {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            }
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let slot = emit_honor_yes_no(
                ps,
                format!("Complete the timed action within {seconds} seconds?"),
                acc,
                ctx,
            )?;
            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::BoundBool(slot)),
                destination: 0,
            });
            ctx.inside_control_flow_depth += 1;
            let res = effect::lower_effects_into(action, acc, ctx);
            ctx.inside_control_flow_depth -= 1;
            res?;
            let after = acc.instructions.len();
            if let Instruction::BranchCondition { destination, .. } =
                &mut acc.instructions[branch_idx]
            {
                *destination = after;
            }
            Ok(())
        }

        v2::Effect::ChooseTriviaCategory {
            chooser,
            categories,
        } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*chooser, acc, ctx)?;
            let labels: Vec<String> = categories
                .iter()
                .map(|c| trivia_category_label(*c).to_owned())
                .collect();
            let slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps,
                domain: PromptDomain::labeled_option(labels),
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            Ok(())
        }

        v2::Effect::NameFromChosenCategory { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(
                ps,
                "Did you name something from the chosen category starting with the same letter?",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::TimedArtDrawing {
            player, seconds, ..
        } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(
                ps,
                format!("Draw art for the Sketch token within {seconds} seconds"),
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::GrantKeywordIfArtFeature { target, grants } => {
            ctx.require_tabletop_honor_system()?;
            let query = lower_subject_to_query(target, acc, ctx)?;
            let controller = PlayerSelector::Resolving(ResolvingPlayer::Controller);
            for (kw, feature) in grants {
                let Some(eng_kw) = keywords::simple_keyword_ability(*kw) else {
                    return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
                };
                let slot = emit_honor_yes_no(
                    controller.clone(),
                    format!("Does the drawn art have {feature:?}?"),
                    acc,
                    ctx,
                )?;
                let branch_idx = acc.instructions.len();
                acc.push(Instruction::BranchCondition {
                    condition: Box::new(EngineConditionExpr::BoundBool(slot)),
                    destination: branch_idx + 2,
                });
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::resolved_parts(
                        query.clone(),
                        ResolvedPartsSpec(vec![ResolvedPartSpec::Abilities(AbilityChange {
                            granted_keywords: BTreeSet::from([eng_kw]),
                            ..AbilityChange::default()
                        })]),
                        ResolvedDuration::NoStatedDuration,
                    ),
                )));
            }
            Ok(())
        }

        v2::Effect::PhysicalPostureAction { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(ps, "Perform the physical posture action", acc, ctx)?;
            Ok(())
        }

        v2::Effect::BalanceOnBodyPart { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(ps, "Balance the card on the specified body part", acc, ctx)?;
            Ok(())
        }

        v2::Effect::ChooseBodyPart {
            chooser,
            owner,
            part,
        } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*chooser, acc, ctx)?;
            if *owner == v2::PlayerRef::EnchantedPlayer {
                ctx.last_player_target = Some(ResolvingPlayer::EnchantedPlayer);
            }
            emit_honor_text(ps, format!("Choose a {part:?}"), acc, ctx)?;
            Ok(())
        }

        v2::Effect::RemoveBodyPart { choices, .. } => {
            ctx.require_tabletop_honor_system()?;
            let labels: Vec<String> = choices.iter().map(|c| format!("{c:?}")).collect();
            let slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                domain: PromptDomain::labeled_option(labels),
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            Ok(())
        }

        v2::Effect::MovePermanentToTouch { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(
                ps,
                "Can you move a permanent you control to touch this enchantment and no other permanents?",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::FoldInHalf { .. } => {
            ctx.require_tabletop_honor_system()?;
            emit_honor_yes_no(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                "Fold the card in half (honor system)",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::StareDown { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(ps, "Stare down the target", acc, ctx)?;
            Ok(())
        }

        v2::Effect::FetchRealWorldItem { actor, item, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*actor, acc, ctx)?;
            emit_honor_yes_no(ps, format!("Get target {item:?} (honor system)"), acc, ctx)?;
            Ok(())
        }

        v2::Effect::PayRealWorldCosts { player, item } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(
                ps,
                format!("You pay any real-world costs for the {item:?}"),
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::TabletopHonorAction { player, prompt } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(ps, prompt.clone(), acc, ctx)?;
            Ok(())
        }

        v2::Effect::TabletopHonorExileHeadCards {
            player,
            max_count,
            prompt: _,
        } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let count_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps.clone(),
                domain: PromptDomain::Number {
                    min: Box::new(EngineValueExpr::literal(0)),
                    max: Box::new(EngineValueExpr::literal(i64::from(*max_count))),
                },
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: count_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec {
                source: ObjectQuery::ZoneScan {
                    zone: QueryZone::Library(Box::new(ps)),
                    filter: Box::new(EngineObjectFilter::default()),
                    slice: spellwake_engine::toolbox::QuerySlice::Top(Box::new(
                        EngineValueExpr::BoundInt(count_slot),
                    )),
                },
                selection: ZoneSelection::All,
                destination: EngineZoneDest::Exile {
                    face_down: false,
                    viewer: None,
                    link_to_source: false,
                    delayed_return: None,
                    link_group: None,
                },
                bind_moved: None,
                bind_snapshots: None,
                bind_unchosen: None,
                bind_succeeded: None,
                tag_moved: None,
                shuffle_library: None,
                attacking_defender: None,
                blocking_attacker: None,
                append_bindings: false,
                conditional_entering_counters: Vec::new(),
                enter_with_noted_counters: false,
                post_exile_grant: None,
                actor: None,
                require_exact_min: false,
            })));
            Ok(())
        }

        v2::Effect::TabletopHonorWishToHand { player, prompt } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let accepted = emit_honor_yes_no(ps.clone(), prompt.clone(), acc, ctx)?;
            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::BoundBool(accepted)),
                destination: 0,
            });
            let card_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps.clone(),
                domain: PromptDomain::Objects {
                    query: ObjectQuery::zone(
                        QueryZone::OutsideTheGame(Box::new(ps)),
                        EngineObjectFilter::default(),
                    ),
                    min: Box::new(EngineValueExpr::literal(0)),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint: None,
                    max_total_power: None,
                    min_total_power: None,
                    hidden: false,
                    append_bindings: false,
                },
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: card_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec {
                source: ObjectQuery::Bound(card_slot),
                selection: ZoneSelection::All,
                destination: EngineZoneDest::Hand,
                bind_moved: None,
                bind_snapshots: None,
                bind_unchosen: None,
                bind_succeeded: None,
                tag_moved: None,
                shuffle_library: None,
                attacking_defender: None,
                blocking_attacker: None,
                append_bindings: false,
                conditional_entering_counters: Vec::new(),
                enter_with_noted_counters: false,
                post_exile_grant: None,
                actor: None,
                require_exact_min: false,
            })));
            let after = acc.instructions.len();
            if let Instruction::BranchCondition { destination, .. } =
                &mut acc.instructions[branch_idx]
            {
                *destination = after;
            }
            Ok(())
        }

        v2::Effect::RequirePhysicalRepresentation { representation, .. } => {
            ctx.require_tabletop_honor_system()?;
            emit_honor_yes_no(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                format!("Maintain physical representation ({representation:?})?"),
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::SignCard { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(ps, "Sign the card (honor system)", acc, ctx)?;
            Ok(())
        }

        v2::Effect::AskYesOrNoQuestion { asker, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*asker, acc, ctx)?;
            emit_honor_text(ps, "Ask target player a yes-or-no question", acc, ctx)?;
            Ok(())
        }

        v2::Effect::AnswerTruthfullyAndAbide { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(
                ps,
                "Answer the yes-or-no question truthfully and abide by that answer if able",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::TellStatementAndNoteTruth { speaker, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*speaker, acc, ctx)?;
            emit_honor_text(ps.clone(), "Tell a statement about yourself", acc, ctx)?;
            emit_honor_yes_no(ps, "Secretly note whether the statement is true", acc, ctx)?;
            Ok(())
        }

        v2::Effect::GuessTruthValue { guesser } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*guesser, acc, ctx)?;
            let slot = emit_honor_yes_no(
                ps,
                "Did you guess the statement's truth value correctly?",
                acc,
                ctx,
            )?;
            ctx.last_guess_binding = Some(slot);
            Ok(())
        }

        v2::Effect::SayFlavorTextFromHand { player } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let card_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps.clone(),
                domain: PromptDomain::Objects {
                    query: ObjectQuery::zone(
                        QueryZone::Hand(Box::new(ps.clone())),
                        EngineObjectFilter::any(),
                    ),
                    min: Box::new(EngineValueExpr::literal(1)),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint: None,
                    max_total_power: None,
                    min_total_power: None,
                    hidden: true,
                    append_bindings: false,
                },
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: card_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            ctx.last_moved_binding = Some(card_slot);
            emit_honor_yes_no(ps, "Say the flavor text on a card in your hand", acc, ctx)?;
            Ok(())
        }

        v2::Effect::RevealCardCoveringArtist { player } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(
                ps,
                "Reveal a card in your hand, covering the artist credit",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::GuessCardAttribute { guesser, attribute } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*guesser, acc, ctx)?;
            let slot = emit_honor_yes_no(
                ps,
                format!("Did the opponent guess the card's {attribute:?} correctly?"),
                acc,
                ctx,
            )?;
            ctx.last_guess_binding = Some(slot);
            Ok(())
        }

        v2::Effect::ChooseWordOnTopLibraryCard { chooser, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*chooser, acc, ctx)?;
            emit_honor_text(ps, "Choose a word on the top card of the library", acc, ctx)?;
            Ok(())
        }

        v2::Effect::SpellChosenWord { speller } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*speller, acc, ctx)?;
            emit_honor_yes_no(
                ps,
                "Did the player spell the chosen word correctly?",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::TakePictureOf { player, target } => {
            ctx.require_tabletop_honor_system()?;
            let _ = lower_subject_to_query(target, acc, ctx)?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(
                ps,
                "Take a picture of the target with a mobile device",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::ConsultExternalWebsite { url, button_label } => {
            ctx.require_tabletop_honor_system()?;
            emit_honor_text(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                format!("Head to {url} and click {button_label}"),
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::ChoosePersonOutsideTheGame { chooser } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*chooser, acc, ctx)?;
            emit_honor_text(ps, "Choose a person outside the game", acc, ctx)?;
            Ok(())
        }

        v2::Effect::ChooseExternalObject { chooser, kind } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*chooser, acc, ctx)?;
            emit_honor_text(
                ps.clone(),
                format!("Choose a {kind:?} you own from outside the game"),
                acc,
                ctx,
            )?;
            let obj_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps.clone(),
                domain: PromptDomain::Objects {
                    query: ObjectQuery::zone(
                        QueryZone::OutsideTheGame(Box::new(ps)),
                        EngineObjectFilter::any(),
                    ),
                    min: Box::new(EngineValueExpr::literal(0)),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint: None,
                    max_total_power: None,
                    min_total_power: None,
                    hidden: false,
                    append_bindings: false,
                },
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: obj_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: true,
                option_branches: Vec::new(),
            })));
            ctx.last_moved_binding = Some(obj_slot);
            Ok(())
        }

        v2::Effect::PutArtStickerOnBalancingPole { player } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(
                ps,
                "Put an art sticker on the empty side of the balancing pole",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::BecomeTeammate { actor, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*actor, acc, ctx)?;
            emit_honor_text(
                ps,
                "A person outside the game becomes your teammate",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::ChooseUnchosenCreatureKeywordToday { chooser } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*chooser, acc, ctx)?;
            let slot = emit_honor_text(
                ps,
                "Choose a creature-printed keyword ability not yet chosen for this card today",
                acc,
                ctx,
            )?;
            ctx.bindings.last_chosen_keyword_text_binding = Some(slot);
            Ok(())
        }

        v2::Effect::LookAndRearrangeLibrary { player } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(
                ps,
                "Look at and rearrange the cards in your library (honor system)",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::OpenSealedBoosterPack { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_text(
                ps.clone(),
                "Open a sealed Magic booster pack and record the selected card(s)",
                acc,
                ctx,
            )?;
            let pack_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps.clone(),
                domain: PromptDomain::Objects {
                    query: ObjectQuery::zone(
                        QueryZone::OutsideTheGame(Box::new(ps)),
                        EngineObjectFilter::any(),
                    ),
                    min: Box::new(EngineValueExpr::literal(0)),
                    max: Box::new(EngineValueExpr::literal(15)),
                    constraint: None,
                    max_total_power: None,
                    min_total_power: None,
                    hidden: false,
                    append_bindings: false,
                },
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: pack_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: true,
                option_branches: Vec::new(),
            })));
            ctx.last_moved_binding = Some(pack_slot);
            Ok(())
        }

        v2::Effect::OpenPlotBooster { name } => {
            ctx.require_tabletop_honor_system()?;
            emit_honor_yes_no(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                format!("Open the \"{name}\" plot booster"),
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::DelayedPhysicalBalanceTrigger { body, .. } => {
            ctx.require_tabletop_honor_system()?;
            if body.is_empty() {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            }
            let slot = emit_honor_yes_no(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                "Did the balanced card fall or touch another card?",
                acc,
                ctx,
            )?;
            let branch_idx = acc.instructions.len();
            acc.push(Instruction::BranchCondition {
                condition: Box::new(EngineConditionExpr::BoundBool(slot)),
                destination: 0,
            });
            ctx.inside_control_flow_depth += 1;
            let res = effect::lower_effects_into(body, acc, ctx);
            ctx.inside_control_flow_depth -= 1;
            res?;
            let after = acc.instructions.len();
            if let Instruction::BranchCondition { destination, .. } =
                &mut acc.instructions[branch_idx]
            {
                *destination = after;
            }
            Ok(())
        }

        v2::Effect::TearIntoPieces { .. } => {
            ctx.require_tabletop_honor_system()?;
            emit_honor_yes_no(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                "Tear this card into pieces (honor system)",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::ThrowPieces {
            min_distance_feet, ..
        } => {
            ctx.require_tabletop_honor_system()?;
            let controller = PlayerSelector::Resolving(ResolvingPlayer::Controller);
            let flip_slot = ctx.alloc_binding()?;
            let touched_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: controller.clone(),
                domain: PromptDomain::Options {
                    labels: vec![
                        format!("Threw pieces from at least {min_distance_feet} feet"),
                        "Did not throw pieces".to_owned(),
                    ],
                    min: 1,
                    max: 1,
                    allow_repeat: false,
                    secret: false,
                    exclude_used_on_source: false,
                    dynamic_count: None,
                },
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: flip_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: controller.clone(),
                domain: PromptDomain::Objects {
                    query: ObjectQuery::zone(QueryZone::Battlefield, EngineObjectFilter::any()),
                    min: Box::new(EngineValueExpr::literal(0)),
                    max: Box::new(EngineValueExpr::literal(RulesInteger::from(i64::from(
                        u16::MAX,
                    )))),
                    constraint: None,
                    max_total_power: None,
                    min_total_power: None,
                    hidden: false,
                    append_bindings: false,
                },
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: touched_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                controller,
                EnginePlayerMutation::CommitPhysicalFlip {
                    turned_over_binding: flip_slot,
                    touched_binding: Some(touched_slot),
                },
            ))));
            ctx.last_moved_binding = Some(touched_slot);
            Ok(())
        }

        v2::Effect::RemovePiecesFromGame => {
            ctx.require_tabletop_honor_system()?;
            let bind_to = ctx.alloc_binding()?;
            acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec {
                source: ObjectQuery::Source,
                selection: ZoneSelection::All,
                destination: EngineZoneDest::Exile {
                    face_down: false,
                    viewer: None,
                    link_to_source: false,
                    delayed_return: None,
                    link_group: None,
                },
                bind_moved: Some(bind_to),
                bind_snapshots: None,
                bind_unchosen: None,
                bind_succeeded: None,
                tag_moved: Some((
                    TagKey::Label("absolutely_removed_from_game".to_owned()),
                    TagValue::Flag(true),
                )),
                shuffle_library: None,
                attacking_defender: None,
                blocking_attacker: None,
                append_bindings: false,
                conditional_entering_counters: Vec::new(),
                enter_with_noted_counters: false,
                post_exile_grant: None,
                actor: None,
                require_exact_min: false,
            })));
            ctx.last_moved_binding = Some(bind_to);
            Ok(())
        }

        v2::Effect::AfterTimedAction { body, .. } => {
            ctx.require_tabletop_honor_system()?;
            if body.is_empty() {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            }
            effect::lower_effects_into(body, acc, ctx)
        }

        v2::Effect::PutExternalObjectAsToken {
            player,
            object_kind,
            power,
            toughness,
            copy_characteristics,
        } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            if *copy_characteristics {
                emit_honor_text(
                    ps.clone(),
                    format!("Enter the {object_kind:?}'s name"),
                    acc,
                    ctx,
                )?;
                let color_slot = ctx.alloc_binding()?;
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: ps.clone(),
                    domain: PromptDomain::color(),
                    category: ChoiceCategory::TabletopHonorSystem,
                    bind_to: color_slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                })));
                let subtype_slot = ctx.alloc_binding()?;
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: ps,
                    domain: PromptDomain::Subtype {
                        kind: SubtypeChoiceKind::Creature,
                        excluding: BTreeSet::new(),
                        legacy_slot: None,
                    },
                    category: ChoiceCategory::TabletopHonorSystem,
                    bind_to: subtype_slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                })));
            }
            let p = i64::from(power.unwrap_or(2));
            let t = i64::from(toughness.unwrap_or(2));
            let mut creature_subtypes = BTreeSet::new();
            if let Some(id) = ctx.vocab.resolve_label("Toy") {
                creature_subtypes.insert(id);
            }
            let program = Program::new(
                BTreeSet::from([CardType::Creature]),
                creature_subtypes,
                BTreeSet::new(),
                ProgramKind::Permanent(PermanentDefinition {
                    as_enters_body: None,
                    entry_tap_unless_pay_life: None,
                    x_mana_allowed_types: BTreeSet::new(),
                    x_mana_max_one_per_color: false,
                    entry_tap: None,
                    attachment: None,
                    printed_pt: Some(PrintedPowerToughness::from(PowerToughness {
                        power: RulesInteger::from(p),
                        toughness: RulesInteger::from(t),
                    })),
                    casting_cost: None,
                }),
            );
            let name = TokenName::Specified(
                EnglishCardName::new("Toy".to_owned())
                    .map_err(|_| LoweringError::Unsupported("v2:effect:wave5-unsupported"))?,
            );
            let def = TokenDefinition::new(program, name, ctx.vocab)
                .map_err(|_| LoweringError::Unsupported("v2:effect:wave5-unsupported"))?;
            acc.push(Instruction::CreateTokens {
                creations: vec![TokenCreation {
                    enters_tapped: false,
                    definition: def,
                    amount: EngineValueExpr::literal(1),
                    base_size: None,
                    recipients: TokenRecipients::Controller,
                    attacking_defender: None,
                }],
            });
            ctx.bindings.has_created_tokens = true;
            Ok(())
        }

        v2::Effect::PutHiddenPhysicalTokensOntoBattlefield {
            player, subtypes, ..
        } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let count_slot = emit_honor_number(ps, 0, 99, acc, ctx)?;
            let mut creature_subtypes = BTreeSet::new();
            for st in subtypes {
                if let Some(id) = ctx.vocab.resolve_label(st) {
                    creature_subtypes.insert(id);
                }
            }
            let program = Program::new(
                BTreeSet::from([CardType::Artifact, CardType::Creature]),
                creature_subtypes,
                BTreeSet::new(),
                ProgramKind::Permanent(PermanentDefinition {
                    as_enters_body: None,
                    entry_tap_unless_pay_life: None,
                    x_mana_allowed_types: BTreeSet::new(),
                    x_mana_max_one_per_color: false,
                    entry_tap: None,
                    attachment: None,
                    printed_pt: Some(PrintedPowerToughness::from(PowerToughness {
                        power: RulesInteger::from(1),
                        toughness: RulesInteger::from(1),
                    })),
                    casting_cost: None,
                }),
            );
            let label = if subtypes.is_empty() {
                "Hidden Token".to_owned()
            } else {
                subtypes.join(" ")
            };
            let name = TokenName::Specified(
                EnglishCardName::new(label)
                    .map_err(|_| LoweringError::Unsupported("v2:effect:wave5-unsupported"))?,
            );
            let def = TokenDefinition::new(program, name, ctx.vocab)
                .map_err(|_| LoweringError::Unsupported("v2:effect:wave5-unsupported"))?;
            acc.push(Instruction::CreateTokens {
                creations: vec![TokenCreation {
                    enters_tapped: false,
                    definition: def,
                    amount: EngineValueExpr::BoundInt(count_slot),
                    base_size: None,
                    recipients: TokenRecipients::Controller,
                    attacking_defender: None,
                }],
            });
            ctx.bindings.has_created_tokens = true;
            Ok(())
        }

        v2::Effect::MobileDeviceEntersAsPhotocopy => {
            ctx.require_tabletop_honor_system()?;
            let copy_eff = v2::Effect::CreateToken {
                controller: v2::PlayerRef::You,
                count: v2::ValueExpr::Const(1),
                spec: v2::TokenSpec::CopyOf {
                    source: Box::new(v2::SubjectRef::Anaphora(v2::AnaphoraRef::It)),
                    exceptions: Vec::new(),
                },
                modifiers: v2::EntryModifiers::default(),
            };
            effect::lower_effects_into(&[copy_eff], acc, ctx)
        }

        v2::Effect::NameObject(_) => {
            ctx.require_tabletop_honor_system()?;
            emit_honor_text(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                "Choose a name for the object",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::NameObjects { chooser, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*chooser, acc, ctx)?;
            emit_honor_text(ps, "Name the object(s)", acc, ctx)?;
            Ok(())
        }

        v2::Effect::WriteObjectCreatureTypeOnBuddyList => {
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                EnginePlayerMutation::WriteTriggerSubjectTypeOnBuddyList,
            ))));
            Ok(())
        }

        v2::Effect::ChooseMagicSet => {
            ctx.require_tabletop_honor_system()?;
            let slot = emit_honor_text(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                "Choose a Magic set",
                acc,
                ctx,
            )?;
            ctx.bindings.last_chosen_text = Some(slot);
            Ok(())
        }

        v2::Effect::NoteFirstLetterOfArtistName => {
            ctx.require_tabletop_honor_system()?;
            let slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                domain: PromptDomain::Letter {
                    consonants_only: false,
                },
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            ctx.bindings.last_chosen_letter = Some(slot);
            Ok(())
        }

        v2::Effect::RevealDrawsUntilCard { player, .. } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            emit_honor_yes_no(
                ps,
                "Reveal each card you draw until you draw the signed card",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::TabletopRestriction(_) => {
            ctx.require_tabletop_honor_system()?;
            emit_honor_yes_no(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                "Abide by the tabletop restriction (honor system)",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::PreventAdvice { .. } => {
            ctx.require_tabletop_honor_system()?;
            emit_honor_yes_no(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                "Neither player may advise that player (honor system)",
                acc,
                ctx,
            )?;
            Ok(())
        }

        v2::Effect::ForEachPhysicalDie { body } => {
            ctx.require_tabletop_honor_system()?;
            if body.is_empty() {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            }
            effect::lower_effects_into(body, acc, ctx)
        }

        _ => lower_effect_wave5_round3(eff, acc, ctx),
    }
}

#[inline(never)]
fn lower_effect_wave5_round3(
    eff: &v2::Effect,
    acc: &mut BodyAcc,
    ctx: &mut LowerCtx<'_>,
) -> LowerResult<()> {
    match eff {
        v2::Effect::GameWinnerWinsMatch => {
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                EnginePlayerMutation::SetGameWinnerWinsMatch,
            ))));
            Ok(())
        }

        v2::Effect::RemoveOtherCommanders(player) => {
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let keep = if ctx.has_object_target {
                ObjectQuery::Targets
            } else {
                ObjectQuery::Source
            };
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::RemoveOtherCommanders {
                    keep: Box::new(keep),
                },
            ))));
            Ok(())
        }

        v2::Effect::RedistributeExiledCardsRandomlyByPriorController { .. } => {
            let Some(exiled_binding) = ctx.last_moved_binding else {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            };
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                EnginePlayerMutation::RedistributeExiledByPriorController { exiled_binding },
            ))));
            Ok(())
        }

        v2::Effect::RevealFromZoneUntil {
            actor,
            zone,
            at_random: _,
            until_filter,
        } => {
            let ps = atoms::lower_player_ref(*actor, acc, ctx)?;
            let qz = atoms::lower_zone_ref(*zone, acc, ctx)?;
            let flt = filter::lower_object_filter(until_filter, ctx)?;
            let found_slot = ctx.alloc_binding()?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::RevealRandomFromZoneUntil {
                    zone: Box::new(qz),
                    until_filter: Box::new(flt),
                    bind_found: found_slot,
                },
            ))));
            ctx.last_moved_binding = Some(found_slot);
            Ok(())
        }

        v2::Effect::Ransom(subject) => {
            let query = atoms::lower_subject_to_query(subject, acc, ctx)?;
            let exiled_slot = ctx.alloc_binding()?;
            let mut exile_spec = ZoneOpSpec::move_all(query, EngineZoneDest::exile());
            exile_spec.bind_moved = Some(exiled_slot);
            acc.push(Instruction::ZoneOp(Box::new(exile_spec)));
            let mana_cost = spellwake_engine::mana::ManaCost::generic(3.into());
            let mut ransom_rule = ApplyContinuousSpec::temporary_rule(
                spellwake_engine::program::TemporaryRuleKind::PayCostAnyTimeAsInstant {
                    players: AffectedPlayers::EachPlayer,
                    mana_cost,
                    action: spellwake_engine::program::TemporaryInstantAction::ReturnCapturedObjectToOwnersHand,
                },
                ResolvedDuration::NoStatedDuration,
            );
            ransom_rule.selector = Some(ObjectQuery::Bound(exiled_slot));
            acc.push(Instruction::ApplyContinuous(Box::new(ransom_rule)));
            ctx.last_moved_binding = Some(exiled_slot);
            Ok(())
        }

        v2::Effect::ExileHaunting {
            subject,
            target,
            duration: _,
        } => {
            let src_query = atoms::lower_subject_to_query(subject, acc, ctx)?;
            let tgt_query = atoms::lower_subject_to_query(target, acc, ctx)?;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                src_query,
                EngineObjectMutation::StateMarker(
                    spellwake_engine::toolbox::ObjectStateMarkerOp::ExileHaunting {
                        target: Box::new(tgt_query),
                    },
                ),
            ))));
            Ok(())
        }

        v2::Effect::SwitchHandWithBattlefield {
            player,
            filter,
            include_self: _,
        } => {
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let flt = filter::lower_object_filter(filter, ctx)?;
            let hand_slot = ctx.alloc_binding()?;
            let bf_slot = ctx.alloc_binding()?;
            let mut pick_hand = ZoneOpSpec::move_all(
                ObjectQuery::ZoneScan {
                    zone: QueryZone::Hand(Box::new(ps.clone())),
                    filter: Box::new(flt),
                    slice: spellwake_engine::toolbox::QuerySlice::All,
                },
                EngineZoneDest::None,
            );
            pick_hand.selection = ZoneSelection::Prompt {
                chooser: ps.clone(),
                min: Box::new(EngineValueExpr::literal(1)),
                max: Box::new(EngineValueExpr::literal(1)),
                constraint: None,
                category: ChoiceCategory::Generic,
                hidden: false,
            };
            pick_hand.bind_moved = Some(hand_slot);
            acc.push(Instruction::ZoneOp(Box::new(pick_hand)));
            let mut pick_bf = ZoneOpSpec::move_all(
                ObjectQuery::ZoneScan {
                    zone: QueryZone::BattlefieldControlledBy(Box::new(ps.clone())),
                    filter: Box::new(flt),
                    slice: spellwake_engine::toolbox::QuerySlice::All,
                },
                EngineZoneDest::None,
            );
            pick_bf.selection = ZoneSelection::Prompt {
                chooser: ps,
                min: Box::new(EngineValueExpr::literal(1)),
                max: Box::new(EngineValueExpr::literal(1)),
                constraint: None,
                category: ChoiceCategory::Generic,
                hidden: false,
            };
            pick_bf.bind_moved = Some(bf_slot);
            acc.push(Instruction::ZoneOp(Box::new(pick_bf)));
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Bound(hand_slot),
                EngineObjectMutation::StateMarker(
                    spellwake_engine::toolbox::ObjectStateMarkerOp::SwitchHandWithBattlefield {
                        battlefield_object: Box::new(ObjectQuery::Bound(bf_slot)),
                    },
                ),
            ))));
            Ok(())
        }

        v2::Effect::StoreDieRollResultOnSource => {
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::StateMarker(
                    spellwake_engine::toolbox::ObjectStateMarkerOp::StoreDieResult {
                        clear_first: false,
                        install_latest: true,
                    },
                ),
            ))));
            Ok(())
        }

        v2::Effect::UninstallAllDieResultsFromSource => {
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::StateMarker(
                    spellwake_engine::toolbox::ObjectStateMarkerOp::StoreDieResult {
                        clear_first: true,
                        install_latest: false,
                    },
                ),
            ))));
            Ok(())
        }

        v2::Effect::InstallDieRollResultOnSource => {
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::StateMarker(
                    spellwake_engine::toolbox::ObjectStateMarkerOp::StoreDieResult {
                        clear_first: false,
                        install_latest: true,
                    },
                ),
            ))));
            Ok(())
        }

        v2::Effect::PutCounterOnTrackPosition {
            counter_type,
            owner,
            position,
            reset_all,
        } => {
            let ps = match owner {
                Some(p) => atoms::lower_player_ref(*p, acc, ctx)?,
                None => PlayerSelector::Group(AffectedPlayers::EachPlayer),
            };
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::UpdateCounterTrack {
                    counter_type: counter_type.clone(),
                    steps: 0,
                    set_position: Some(position.clone()),
                    reset_all: *reset_all,
                },
            ))));
            Ok(())
        }

        v2::Effect::MoveCounterOnTrack {
            counter_type,
            owner,
            direction,
            steps,
        } => {
            let ps = match owner {
                Some(p) => atoms::lower_player_ref(*p, acc, ctx)?,
                None => PlayerSelector::Resolving(ResolvingPlayer::Controller),
            };
            let signed_steps = match direction {
                v2::CounterTrackDirection::Up | v2::CounterTrackDirection::Right => {
                    i32::from(*steps)
                }
                v2::CounterTrackDirection::Down | v2::CounterTrackDirection::Left => {
                    -i32::from(*steps)
                }
            };
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::UpdateCounterTrack {
                    counter_type: counter_type.clone(),
                    steps: signed_steps,
                    set_position: None,
                    reset_all: false,
                },
            ))));
            Ok(())
        }

        v2::Effect::ShuffleObjectsFaceDown { subjects } => {
            let mut queries = Vec::with_capacity(subjects.len());
            for s in subjects {
                queries.push(atoms::lower_subject_to_query(s, acc, ctx)?);
            }
            let combined = if queries.len() == 1 {
                queries.pop().unwrap()
            } else {
                ObjectQuery::Union(queries)
            };
            let shuffled_slot = ctx.alloc_binding()?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                EnginePlayerMutation::ShuffleObjectsFaceDown {
                    objects: Box::new(combined),
                    bind_shuffled: shuffled_slot,
                },
            ))));
            ctx.last_moved_binding = Some(shuffled_slot);
            ctx.bindings.last_shuffled_face_down_binding = Some(shuffled_slot);
            Ok(())
        }

        v2::Effect::TurnFaceDownCardsUp => {
            let query = ctx
                .bindings
                .last_shuffled_face_down_binding
                .or(ctx.last_moved_binding)
                .map(ObjectQuery::Bound)
                .unwrap_or(ObjectQuery::Source);
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                query,
                EngineObjectMutation::Orientation(
                    spellwake_engine::toolbox::OrientationOp::TurnFaceUp,
                ),
            ))));
            Ok(())
        }

        v2::Effect::CopyChapterAbility { object, chapter } => {
            let obj_query = atoms::lower_subject_to_query(object, acc, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                EnginePlayerMutation::CopySagaChapter {
                    source_object: Box::new(obj_query),
                    chapter: *chapter,
                },
            ))));
            Ok(())
        }

        v2::Effect::LicidAttachWithStatic {
            granted_static,
            end_cost,
        } => {
            let v2::Cost::Mana(mc) = end_cost else {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            };
            let (mana_cost, x_count, hybrids) = atoms::lower_mana_cost(mc)?;
            if x_count != 0 || !hybrids.is_empty() {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            }
            let granted_parts = match granted_static.as_ref() {
                v2::StaticAbility::GrantKeywords {
                    keywords,
                    condition: None,
                    ..
                } if !keywords.is_empty() => {
                    let mut kws = Vec::new();
                    for kw in keywords {
                        kws.extend(atoms::lower_keyword_abilities(kw, ctx)?);
                    }
                    ResolvedPartsSpec(vec![ResolvedPartSpec::Abilities(
                        spellwake_engine::characteristics::AbilityChange::grant_keywords(kws),
                    )])
                }
                _ => return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported")),
            };
            acc.register_target(BodyTarget::SINGLE_CREATURE, v2::TargetCount::Exact(1))?;
            ctx.has_object_target = true;
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Targets,
                EngineObjectMutation::Attach(spellwake_engine::toolbox::AttachOp::Licid {
                    end_cost: mana_cost,
                }),
            ))));
            acc.push(Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::resolved_parts(
                    ObjectQuery::Targets,
                    granted_parts,
                    ResolvedDuration::WhileTargetEnchanted,
                ),
            )));
            Ok(())
        }

        v2::Effect::AmbiguityCounterOrAddCounter { player } => {
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let choice_slot = ctx.alloc_binding()?;
            let counter_branch = ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::ScheduleDelayedEventTrigger {
                    trigger: Box::new(TriggerSpec::new(TriggerEvent::SpellCast {
                        filter: spellwake_engine::program::SpellFilter::any(),
                        caster: TriggerPlayerScope::Relation(
                            spellwake_engine::program::PlayerRelation::AnyParticipant,
                        ),
                        self_cast: false,
                        include_copy: false,
                        min_mana_value: None,
                    })),
                    extra_triggers: Vec::new(),
                    grouping: spellwake_engine::program::TriggerGrouping::EachOccurrence,
                    body: Box::new(ExecutableBody::new(
                        BodyTarget::None,
                        vec![Instruction::StackOp(Box::new(
                            spellwake_engine::toolbox::StackOpSpec {
                                target: spellwake_engine::toolbox::StackTargetSelector::Triggering,
                                op: spellwake_engine::toolbox::StackOpKind::Counter {
                                    destination:
                                        spellwake_engine::toolbox::CounterDestination::Graveyard,
                                    ward_source: false,
                                },
                            },
                        ))],
                    )),
                    expires: ResolvedDuration::NoStatedDuration,
                    once: true,
                    bind_target: false,
                    bind_player_target: false,
                    bind_objects: None,
                    bind_env_objects: Vec::new(),
                }],
            );
            let chosen_perm = ctx.alloc_binding()?;
            let mut pick_perm = ZoneOpSpec::move_all(
                ObjectQuery::ZoneScan {
                    zone: QueryZone::Battlefield,
                    filter: Box::new(EngineObjectFilter::any()),
                    slice: spellwake_engine::toolbox::QuerySlice::All,
                },
                EngineZoneDest::None,
            );
            pick_perm.selection = ZoneSelection::Prompt {
                chooser: ps.clone(),
                min: Box::new(EngineValueExpr::literal(1)),
                max: Box::new(EngineValueExpr::literal(1)),
                constraint: None,
                category: ChoiceCategory::Generic,
                hidden: false,
            };
            pick_perm.bind_moved = Some(chosen_perm);
            let add_counter_branch = ExecutableBody::new(
                BodyTarget::None,
                vec![
                    Instruction::ZoneOp(Box::new(pick_perm)),
                    Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                        ObjectQuery::Bound(chosen_perm),
                        EngineObjectMutation::Counters(
                            spellwake_engine::toolbox::CounterOp::EachKind(
                                spellwake_engine::toolbox::EachCounterKindOp::AddOneChosenPresent,
                            ),
                        ),
                    ))),
                ],
            );
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps,
                domain: PromptDomain::Options {
                    labels: vec![
                        "Counter the next spell played".to_owned(),
                        "Put an additional counter on a permanent".to_owned(),
                    ],
                    min: 0,
                    max: 1,
                    allow_repeat: false,
                    secret: false,
                    dynamic_count: None,
                    exclude_used_on_source: false,
                },
                category: ChoiceCategory::Modal,
                bind_to: choice_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: vec![counter_branch, add_counter_branch],
            })));
            Ok(())
        }

        v2::Effect::NamedCardSpellEffect { card_name } => match card_name.trim() {
            "Rampant Growth" => {
                let controller = PlayerSelector::Resolving(ResolvingPlayer::Controller);
                let basic_land = filter::lower_object_filter(
                    &v2::ObjectFilter {
                        all_types: spellwake_oracle_compiler::ast::CardTypeMask::LAND,
                        required_supertypes: spellwake_oracle_compiler::ast::SupertypeMask::BASIC,
                        ..v2::ObjectFilter::default()
                    },
                    ctx,
                )?;
                let mut search = ZoneOpSpec::move_all(
                    ObjectQuery::ZoneScan {
                        zone: QueryZone::Library(Box::new(controller.clone())),
                        filter: Box::new(basic_land),
                        slice: spellwake_engine::toolbox::QuerySlice::All,
                    },
                    EngineZoneDest::Battlefield {
                        controller: ZoneController::Player(Box::new(controller.clone())),
                        tapped: true,
                        attacking: false,
                        transformed: false,
                        face_down: None,
                        entering_counters: Vec::new(),
                        attach_to: None,
                    },
                );
                search.selection = ZoneSelection::Prompt {
                    chooser: controller.clone(),
                    min: Box::new(EngineValueExpr::literal(0)),
                    max: Box::new(EngineValueExpr::literal(1)),
                    constraint: None,
                    category: ChoiceCategory::Search,
                    hidden: false,
                };
                search.shuffle_library = Some(controller);
                acc.push(Instruction::ZoneOp(Box::new(search)));
                Ok(())
            }
            "Giant Growth" => {
                acc.register_target(BodyTarget::SINGLE_CREATURE, v2::TargetCount::Exact(1))?;
                ctx.has_object_target = true;
                acc.push(Instruction::ApplyContinuous(Box::new(
                    ApplyContinuousSpec::resolved_parts(
                        ObjectQuery::Targets,
                        ResolvedPartsSpec(vec![ResolvedPartSpec::ModifyPT(PowerToughness {
                            power: RulesInteger::from(3),
                            toughness: RulesInteger::from(3),
                        })]),
                        ResolvedDuration::UntilEndOfTurn,
                    ),
                )));
                Ok(())
            }
            "Regrowth" => {
                acc.register_target(
                    BodyTarget::Object {
                        zone: spellwake_engine::program::TargetZone::OwnGraveyard,
                        filter: EngineObjectFilter::any(),
                    },
                    v2::TargetCount::Exact(1),
                )?;
                ctx.has_object_target = true;
                acc.push(Instruction::ZoneOp(Box::new(ZoneOpSpec::move_all(
                    ObjectQuery::Targets,
                    EngineZoneDest::Hand,
                ))));
                Ok(())
            }
            _ => Err(LoweringError::Unsupported("v2:effect:wave5-unsupported")),
        },
        v2::Effect::SecretlyPutCountersOpponentGuesses {
            max_counters,
            kind,
            guesser,
        } => {
            let ek = atoms::lower_counter_kind(kind)?;
            if !ek.is_permanent() {
                return Err(LoweringError::Unsupported("v2:effect:wave5-unsupported"));
            }
            let secret_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                domain: PromptDomain::Number {
                    min: Box::new(EngineValueExpr::literal(0)),
                    max: Box::new(EngineValueExpr::literal(i64::from(*max_counters))),
                },
                category: ChoiceCategory::Generic,
                bind_to: secret_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            acc.push(Instruction::MutateObject(Box::new(
                spellwake_engine::toolbox::MutateObjectSpec::all(
                    spellwake_engine::toolbox::ObjectQuery::Source,
                    spellwake_engine::toolbox::ObjectMutation::Counters(
                        spellwake_engine::toolbox::CounterOp::Add {
                            kind: ek,
                            amount: EngineValueExpr::BoundInt(secret_slot),
                        },
                    ),
                ),
            )));
            let guesser_sel = if *guesser == v2::PlayerRef::AnyOpponent {
                let guesser_slot = ctx.alloc_binding()?;
                acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                    chooser: PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    domain: PromptDomain::Players {
                        selector: PlayerSelector::Group(AffectedPlayers::EachOpponent),
                        min: 1,
                        max: 1,
                        append_to: None,
                        random: false,
                    },
                    category: ChoiceCategory::Generic,
                    bind_to: guesser_slot,
                    bind_unchosen: None,
                    tag_partition: None,
                    auto_resolve_trivial: false,
                    option_branches: Vec::new(),
                })));
                PlayerSelector::Bound(guesser_slot)
            } else {
                atoms::lower_player_ref(*guesser, acc, ctx)?
            };
            let guess_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: guesser_sel,
                domain: PromptDomain::Number {
                    min: Box::new(EngineValueExpr::literal(0)),
                    max: Box::new(EngineValueExpr::literal(i64::from(*max_counters))),
                },
                category: ChoiceCategory::Generic,
                bind_to: guess_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            ctx.bindings.last_secret_guess_pair = Some((secret_slot, guess_slot));
            Ok(())
        }

        v2::Effect::RollAdditionalDicePer {
            player,
            sides,
            count,
        } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let sides_u16 = u16::try_from(*sides)
                .ok()
                .and_then(std::num::NonZeroU16::new)
                .ok_or(LoweringError::Unsupported("v2:effect:wave5-unsupported"))?;
            let count_expr = value::lower_value_expr(count, ctx)?;
            acc.push(Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                ps,
                EnginePlayerMutation::RandomEvent(
                    spellwake_engine::toolbox::RandomEventOp::RollDie {
                        sides: sides_u16,
                        count: count_expr,
                        mode: spellwake_engine::program::DieRollMode::Sum,
                        bonus: None,
                        bands: Vec::new(),
                    },
                ),
            ))));
            Ok(())
        }

        v2::Effect::ChooseDieResults { player, count } => {
            ctx.require_tabletop_honor_system()?;
            let ps = atoms::lower_player_ref(*player, acc, ctx)?;
            let count_u8 = u8::try_from(*count)
                .map_err(|_| LoweringError::Unsupported("v2:effect:wave5-unsupported"))?;
            let choice_slot = ctx.alloc_binding()?;
            acc.push(Instruction::PromptChoice(Box::new(PromptChoiceSpec {
                chooser: ps,
                domain: PromptDomain::Text {
                    prompt: format!(
                        "Choose {count_u8} of the rolled die results in order (1-based indices, e.g. 1,2)"
                    ),
                },
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: choice_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })));
            acc.push(Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                EngineObjectMutation::StateMarker(
                    spellwake_engine::toolbox::ObjectStateMarkerOp::StoreChosenDieResults {
                        count: count_u8,
                        choice_binding: Some(choice_slot),
                    },
                ),
            ))));
            Ok(())
        }

        // Delegate Round 4 Batch A -> Batch B -> Batch C wave5 variants; all other unimplemented
        // wave5 variants remain strictly fail-closed.
        other => match crate::v2_lowering::wave5_r4_a::lower_wave5_r4_a_effect(other, acc, ctx) {
            Err(LoweringError::Unsupported("v2:effect:wave5-unsupported")) => {
                match crate::v2_lowering::wave5_r4_b::lower_wave5_r4_b_effect(other, acc, ctx) {
                    Err(LoweringError::Unsupported("v2:effect:wave5-unsupported")) => {
                        super::wave5_r4_c::lower_wave5_r4_c_effect(other, acc, ctx)
                    }
                    res => res,
                }
            }
            res => res,
        },
    }
}
