//! Inline execution and optional-prompt coordination for `StaticReplacementAction::ReplaceWithBody` (CR 614.1).
use super::*;
use crate::{
    characteristics::{
        EvaluatedCharacteristics, ReplaceableEvent, StaticAbilityId, StaticContinuousAbility,
        StaticReplacementAction, WorldEvalCtx,
    },
    life::LifeAdjustment,
    occurrence::{EventCause, RulesOccurrence, StatusReason, ZoneReason},
    program::{
        AffectedPlayers, EffectSubject, ExecutableBody, Instruction, LibraryPlacement,
        ResolvingPlayer,
    },
    token::TokenRecipients,
};

type TokenReplacementCandidate<'a> = (
    Option<ObjectId>,
    StaticAbilityId,
    SeatId,
    Option<crate::program::ObjectFilter>,
    &'a StaticReplacementAction,
    Option<Program>,
    String,
);

fn is_supported_inline_player_selector(sel: &crate::toolbox::PlayerSelector) -> bool {
    matches!(
        sel,
        crate::toolbox::PlayerSelector::Resolving(_)
            | crate::toolbox::PlayerSelector::Fixed(_)
            | crate::toolbox::PlayerSelector::Bound(_)
            | crate::toolbox::PlayerSelector::Group(
                AffectedPlayers::One(_)
                    | AffectedPlayers::EachPlayer
                    | AffectedPlayers::EachOpponent
                    | AffectedPlayers::EachOtherPlayer
                    | AffectedPlayers::OpponentsOf(_)
                    | AffectedPlayers::EachPlayerExcept(_)
            )
            | crate::toolbox::PlayerSelector::EachOtherOpponent
            | crate::toolbox::PlayerSelector::EachDefendingPlayer
    )
}

fn is_supported_inline_query_zone(zone: &crate::toolbox::QueryZone) -> bool {
    match zone {
        crate::toolbox::QueryZone::Battlefield | crate::toolbox::QueryZone::Exile => true,
        crate::toolbox::QueryZone::BattlefieldControlledBy(p)
        | crate::toolbox::QueryZone::Library(p)
        | crate::toolbox::QueryZone::Graveyard(p)
        | crate::toolbox::QueryZone::Hand(p)
        | crate::toolbox::QueryZone::ExileOwnedBy(p)
        | crate::toolbox::QueryZone::OutsideTheGame(p) => is_supported_inline_player_selector(p),
        _ => false,
    }
}

fn is_supported_inline_object_query(query: &crate::toolbox::ObjectQuery) -> bool {
    match query {
        crate::toolbox::ObjectQuery::Empty
        | crate::toolbox::ObjectQuery::Fixed(_)
        | crate::toolbox::ObjectQuery::Source
        | crate::toolbox::ObjectQuery::GrantingSource
        | crate::toolbox::ObjectQuery::TriggerSubject
        | crate::toolbox::ObjectQuery::LastMoved
        | crate::toolbox::ObjectQuery::CreatedTokens
        | crate::toolbox::ObjectQuery::Revealed
        | crate::toolbox::ObjectQuery::Bound(_)
        | crate::toolbox::ObjectQuery::BoundFiltered { .. }
        | crate::toolbox::ObjectQuery::LinkedExile { .. } => true,
        crate::toolbox::ObjectQuery::EffectSubject(subject) => matches!(
            subject.as_ref(),
            EffectSubject::AbilitySource
                | EffectSubject::Matching(_)
                | EffectSubject::TriggerSubject
        ),
        crate::toolbox::ObjectQuery::ZoneScan { zone, slice, .. } => {
            is_supported_inline_query_zone(zone)
                && matches!(
                    slice,
                    crate::toolbox::QuerySlice::All
                        | crate::toolbox::QuerySlice::Top(_)
                        | crate::toolbox::QuerySlice::Bottom(_)
                        | crate::toolbox::QuerySlice::AllButBottom(_)
                )
        }
        crate::toolbox::ObjectQuery::Filtered { source, .. }
        | crate::toolbox::ObjectQuery::Take { source, .. } => {
            is_supported_inline_object_query(source)
        }
        crate::toolbox::ObjectQuery::Difference(a, b)
        | crate::toolbox::ObjectQuery::Intersect(a, b) => {
            is_supported_inline_object_query(a) && is_supported_inline_object_query(b)
        }
        crate::toolbox::ObjectQuery::Union(qs) => qs.iter().all(is_supported_inline_object_query),
        _ => false,
    }
}

fn is_supported_inline_condition(cond: &crate::toolbox::ConditionExpr) -> bool {
    match cond {
        crate::toolbox::ConditionExpr::Always(_)
        | crate::toolbox::ConditionExpr::BoundBool(_)
        | crate::toolbox::ConditionExpr::TargetIsPlayer
        | crate::toolbox::ConditionExpr::Resolution(_)
        | crate::toolbox::ConditionExpr::Compare { .. } => true,
        crate::toolbox::ConditionExpr::NonEmpty(q)
        | crate::toolbox::ConditionExpr::AllMatch { query: q, .. }
        | crate::toolbox::ConditionExpr::AnyMatch { query: q, .. } => {
            is_supported_inline_object_query(q)
        }
        crate::toolbox::ConditionExpr::Not(inner) => is_supported_inline_condition(inner),
        crate::toolbox::ConditionExpr::And(cs) | crate::toolbox::ConditionExpr::Or(cs) => {
            cs.iter().all(is_supported_inline_condition)
        }
        crate::toolbox::ConditionExpr::RoomDoorUnlocked(_)
        | crate::toolbox::ConditionExpr::ClassLevel { .. }
        | crate::toolbox::ConditionExpr::SelectorCount { .. }
        | crate::toolbox::ConditionExpr::PlayerCount { .. }
        | crate::toolbox::ConditionExpr::AttachedHostMatches(_)
        | crate::toolbox::ConditionExpr::PreviousTurnCasts(_)
        | crate::toolbox::ConditionExpr::TriggeringAbilityNotMana
        | crate::toolbox::ConditionExpr::ControlsMeldPair
        | crate::toolbox::ConditionExpr::ControlsSameNameCount { .. }
        | crate::toolbox::ConditionExpr::AnyOpponentLostLifeAtLeast(_)
        | crate::toolbox::ConditionExpr::TurnDamageSources { .. } => true,
        crate::toolbox::ConditionExpr::HasTag { .. }
        | crate::toolbox::ConditionExpr::ObjectHasBoundCounterKind { .. }
        | crate::toolbox::ConditionExpr::EachCouldExchangeBlockers { .. }
        | crate::toolbox::ConditionExpr::SpellWouldDestroy { .. }
        | crate::toolbox::ConditionExpr::AllShareCardType { .. }
        | crate::toolbox::ConditionExpr::AnyObjectHasActivatedAbility { .. } => false,
    }
}

/// Returns `true` iff every instruction in `body` is faithfully executed by
/// `EffectWindow::run_inline_replacement_body` without requiring stack/target state.
fn is_supported_inline_zone_selection(selection: &crate::toolbox::ZoneSelection) -> bool {
    match selection {
        crate::toolbox::ZoneSelection::All => true,
        crate::toolbox::ZoneSelection::Random { chooser, .. }
        | crate::toolbox::ZoneSelection::Prompt { chooser, .. } => {
            is_supported_inline_player_selector(chooser)
        }
    }
}

fn is_supported_inline_damage_recipients(recipients: &crate::toolbox::DamageTargetQuery) -> bool {
    match recipients {
        crate::toolbox::DamageTargetQuery::Objects(q) => is_supported_inline_object_query(q),
        crate::toolbox::DamageTargetQuery::Players(p) => is_supported_inline_player_selector(p),
        crate::toolbox::DamageTargetQuery::Both { objects, players } => {
            is_supported_inline_object_query(objects)
                && is_supported_inline_player_selector(players)
        }
        crate::toolbox::DamageTargetQuery::BoundTargets(_)
        | crate::toolbox::DamageTargetQuery::Targets => true,
        crate::toolbox::DamageTargetQuery::Relative(rel) => matches!(
            rel.as_ref(),
            crate::program::DamageRecipientsRef::AbilitySource
                | crate::program::DamageRecipientsRef::TriggeringObject
                | crate::program::DamageRecipientsRef::LastMoved
                | crate::program::DamageRecipientsRef::EachOtherPlayer
                | crate::program::DamageRecipientsRef::EachOtherOpponent
                | crate::program::DamageRecipientsRef::EachSourceToItself
                | crate::program::DamageRecipientsRef::EachSourceController
                | crate::program::DamageRecipientsRef::OtherCreaturesAndEachPlayer
                | crate::program::DamageRecipientsRef::Group(
                    crate::program::DamageGroup::Controller
                        | crate::program::DamageGroup::RelatedPlayer
                        | crate::program::DamageGroup::AbilitySource
                        | crate::program::DamageGroup::Opponents
                        | crate::program::DamageGroup::Creatures
                        | crate::program::DamageGroup::Players
                        | crate::program::DamageGroup::CreaturesWithoutFlying
                        | crate::program::DamageGroup::CreaturesExcept(_)
                        | crate::program::DamageGroup::CreaturesOfSubtype(_)
                        | crate::program::DamageGroup::Filtered(_)
                        | crate::program::DamageGroup::FilteredAndPlayers { .. }
                        | crate::program::DamageGroup::AffectedPlayers(_)
                )
        ),
        _ => false,
    }
}

pub(crate) fn is_inline_replacement_body_supported(body: &ExecutableBody) -> bool {
    if body.instructions.is_empty()
        || !matches!(
            body.target,
            BodyTarget::None
                | BodyTarget::AnyTarget(_)
                | BodyTarget::Player { .. }
                | BodyTarget::Object { .. }
        )
    {
        return false;
    }
    body.instructions.iter().all(|ins| match ins {
        Instruction::BranchCondition { condition, .. } => is_supported_inline_condition(condition),
        Instruction::Jump { .. }
        | Instruction::OptionalSequence { .. }
        | Instruction::AdjustLife(_)
        | Instruction::MutatePlayer(_)
        | Instruction::UpdateStateTrack { .. }
        | Instruction::EmitReflexiveTrigger { .. } => true,
        Instruction::DrawCards(spec) => spec.library_owner.is_none(),
        Instruction::SetObjectTag { query, .. } => is_supported_inline_object_query(query),
        Instruction::RepeatLoop(spec) => {
            spec.continue_if.is_none()
                && spec.optional_repeat_by.is_none()
                && is_inline_replacement_body_supported(&spec.body)
        }
        Instruction::BindEnv { value, .. } => !matches!(
            value.as_ref(),
            crate::toolbox::ExecValue::ObjectSnapshots(_)
                | crate::toolbox::ExecValue::Piles(_)
                | crate::toolbox::ExecValue::Targets(_)
        ),
        Instruction::ForEach { query, body, .. } => {
            is_supported_inline_object_query(query) && is_inline_replacement_body_supported(body)
        }
        Instruction::ForEachPlayerQuery { selector, body, .. } => {
            is_supported_inline_player_selector(selector)
                && is_inline_replacement_body_supported(body)
        }
        Instruction::PromptChoice(spec) => {
            is_supported_inline_player_selector(&spec.chooser)
                && spec
                    .option_branches
                    .iter()
                    .all(is_inline_replacement_body_supported)
                && match &spec.domain {
                    crate::toolbox::PromptDomain::Objects { query, .. } => {
                        is_supported_inline_object_query(query)
                    }
                    crate::toolbox::PromptDomain::Players { selector, .. } => {
                        is_supported_inline_player_selector(selector)
                    }
                    crate::toolbox::PromptDomain::Options { .. }
                    | crate::toolbox::PromptDomain::Number { .. }
                    | crate::toolbox::PromptDomain::Color { .. }
                    | crate::toolbox::PromptDomain::CardType { .. }
                    | crate::toolbox::PromptDomain::Subtype { .. }
                    | crate::toolbox::PromptDomain::CardName { .. } => true,
                    _ => false,
                }
        }
        Instruction::DealDamage(spec) => {
            let source_ok = match &spec.source {
                crate::toolbox::DamageSourceQuery::EntrySource => true,
                crate::toolbox::DamageSourceQuery::Objects(q) => {
                    is_supported_inline_object_query(q)
                }
            };
            source_ok && is_supported_inline_damage_recipients(&spec.recipients)
        }
        Instruction::ZoneOp(spec) => {
            is_supported_inline_zone_selection(&spec.selection)
                && is_supported_inline_object_query(&spec.source)
                && spec
                    .shuffle_library
                    .as_ref()
                    .is_none_or(is_supported_inline_player_selector)
                && match &spec.destination {
                    crate::toolbox::ZoneDest::None
                    | crate::toolbox::ZoneDest::RevealOnly
                    | crate::toolbox::ZoneDest::Graveyard { .. }
                    | crate::toolbox::ZoneDest::Hand => true,
                    crate::toolbox::ZoneDest::Battlefield {
                        controller,
                        attacking: false,
                        face_down: None,
                        attach_to,
                        ..
                    } => {
                        let ctrl_ok = match controller {
                            crate::toolbox::ZoneController::Owner => true,
                            crate::toolbox::ZoneController::Player(p) => {
                                is_supported_inline_player_selector(p)
                            }
                        };
                        ctrl_ok
                            && attach_to
                                .as_deref()
                                .is_none_or(is_supported_inline_object_query)
                    }
                    crate::toolbox::ZoneDest::LookOnly { viewer } => {
                        is_supported_inline_player_selector(viewer)
                    }
                    crate::toolbox::ZoneDest::Exile {
                        delayed_return: None,
                        viewer,
                        ..
                    } => viewer
                        .as_ref()
                        .is_none_or(is_supported_inline_player_selector),
                    crate::toolbox::ZoneDest::Library { position } => matches!(
                        position,
                        crate::toolbox::LibraryOrderPos::Top
                            | crate::toolbox::LibraryOrderPos::Bottom
                            | crate::toolbox::LibraryOrderPos::BottomRandom
                            | crate::toolbox::LibraryOrderPos::ShuffleInto
                            | crate::toolbox::LibraryOrderPos::ShuffleIntoTransformed
                            | crate::toolbox::LibraryOrderPos::NthFromTop(_)
                    ),
                    _ => false,
                }
        }
        Instruction::MutateObject(spec) => {
            is_supported_inline_zone_selection(&spec.selection)
                && is_supported_inline_object_query(&spec.source)
                && matches!(
                    &spec.op,
                    crate::toolbox::ObjectMutation::Counters(
                        crate::toolbox::CounterOp::Add { .. }
                            | crate::toolbox::CounterOp::Remove { .. }
                            | crate::toolbox::CounterOp::Clear { .. }
                    ) | crate::toolbox::ObjectMutation::TapState(crate::toolbox::TapStateOp::Set(
                        _
                    )) | crate::toolbox::ObjectMutation::Orientation(
                        crate::toolbox::OrientationOp::TurnFaceDown
                            | crate::toolbox::OrientationOp::Transform
                    ) | crate::toolbox::ObjectMutation::Regenerate
                        | crate::toolbox::ObjectMutation::RemoveAllMarkedDamage
                        | crate::toolbox::ObjectMutation::Attach(
                            crate::toolbox::AttachOp::ToObject { ability: None, .. }
                                | crate::toolbox::AttachOp::ToPlayer { .. }
                        )
                        | crate::toolbox::ObjectMutation::Control(
                            crate::toolbox::ControlOp::Gain { .. }
                        )
                        | crate::toolbox::ObjectMutation::StateMarker(
                            crate::toolbox::ObjectStateMarkerOp::PutSticker {
                                kind: crate::toolbox::StickerKind::Name
                                    | crate::toolbox::StickerKind::Art
                                    | crate::toolbox::StickerKind::Ability
                                    | crate::toolbox::StickerKind::PowerToughness,
                                ..
                            }
                            | crate::toolbox::ObjectStateMarkerOp::StoreChosenDieResults { .. },
                        )
                ) && match &spec.op {
                    crate::toolbox::ObjectMutation::Control(
                        crate::toolbox::ControlOp::Gain { controller, duration },
                    ) => {
                        is_supported_inline_player_selector(controller)
                            && matches!(
                                duration,
                                crate::characteristics::ResolvedDuration::UntilEndOfTurn
                                    | crate::characteristics::ResolvedDuration::UntilEndOfCombat
                                    | crate::characteristics::ResolvedDuration::NoStatedDuration
                                    | crate::characteristics::ResolvedDuration::WhileControllingAbilitySource
                            )
                    }
                    _ => true,
                }
        }
        Instruction::ApplyContinuous(spec) => {
            if let Some(emblem_players) = &spec.as_emblem {
                return is_supported_inline_player_selector(emblem_players)
                    && matches!(
                        &spec.payload,
                        crate::toolbox::ContinuousPayload::Emblem(_)
                            | crate::toolbox::ContinuousPayload::Static(_)
                    );
            }
            match &spec.payload {
                crate::toolbox::ContinuousPayload::BecomeCopy { donor, .. } => {
                    is_supported_inline_object_query(donor)
                }
                crate::toolbox::ContinuousPayload::ExchangeTextBox { other } => {
                    spec.condition.is_none()
                        && spec.as_emblem.is_none()
                        && !spec.one_shot
                        && spec
                            .selector
                            .as_ref()
                            .is_some_and(is_supported_inline_object_query)
                        && other
                            .as_deref()
                            .is_none_or(is_supported_inline_object_query)
                }
                crate::toolbox::ContinuousPayload::TemporaryRule(rule) => {
                    matches!(
                        rule.as_ref(),
                        crate::program::TemporaryRuleKind::DamageCantBePrevented
                            | crate::program::TemporaryRuleKind::SourceDamageCantBePrevented
                    ) || matches!(
                        rule.as_ref(),
                        crate::program::TemporaryRuleKind::TemporaryStatic {
                            condition: None,
                            one_shot: false,
                            players,
                            ..
                        } if players.is_none_or(|p| is_supported_inline_player_selector(
                            &crate::toolbox::PlayerSelector::Group(p)
                        ))
                    )
                }
                crate::toolbox::ContinuousPayload::PlayPermission { player, .. } => {
                    spec.condition.is_none()
                        && spec.as_emblem.is_none()
                        && !spec.one_shot
                        && is_supported_inline_player_selector(player)
                        && spec
                            .selector
                            .as_ref()
                            .is_some_and(is_supported_inline_object_query)
                }
                crate::toolbox::ContinuousPayload::ResolvedParts(parts_spec) => {
                    spec.condition.is_none()
                        && spec.as_emblem.is_none()
                        && !spec.one_shot
                        && matches!(
                            spec.duration,
                            crate::characteristics::ResolvedDuration::UntilEndOfTurn
                                | crate::characteristics::ResolvedDuration::NoStatedDuration
                                | crate::characteristics::ResolvedDuration::WhileControllingAbilitySource
                        )
                        && spec
                            .selector
                            .as_ref()
                            .is_some_and(is_supported_inline_object_query)
                        && !parts_spec.0.is_empty()
                        && parts_spec.0.iter().all(|part| {
                            matches!(
                                part,
                                crate::characteristics::ResolvedPartSpec::Abilities(_)
                                    | crate::characteristics::ResolvedPartSpec::Type(_)
                                    | crate::characteristics::ResolvedPartSpec::SetPT(_)
                                    | crate::characteristics::ResolvedPartSpec::SetPTExpr { .. }
                                    | crate::characteristics::ResolvedPartSpec::SetPower(_)
                                    | crate::characteristics::ResolvedPartSpec::SetToughness(_)
                                    | crate::characteristics::ResolvedPartSpec::ModifyPT(_)
                                    | crate::characteristics::ResolvedPartSpec::Color(_)
                                    | crate::characteristics::ResolvedPartSpec::BlockingRestriction(
                                        _
                                    )
                            )
                        })
                }
                _ => false,
            }
        }
        Instruction::CreateTokens { creations } => creations.iter().all(|c| {
            matches!(
                c.base_size,
                None | Some(
                    crate::token::TokenSize::AtCreation(_)
                        | crate::token::TokenSize::AtCreationPair { .. }
                        | crate::token::TokenSize::AbilitySourceCounters(_)
                )
            ) && matches!(
                c.recipients,
                TokenRecipients::Controller
                    | TokenRecipients::EachPlayer
                    | TokenRecipients::EachOpponent
                    | TokenRecipients::Player(_)
            )
        }),
        Instruction::SearchLibrary { filter } => {
            matches!(
                filter.searcher,
                ResolvingPlayer::Controller | ResolvingPlayer::UniqueRelatedPlayer
            ) && matches!(filter.source, crate::program::SearchSource::OwnLibrary)
                && filter.mana_value.is_none()
                && filter.pair_constraint.is_none()
                && filter.conjunctive_slots.is_empty()
                && matches!(
                    filter.matcher,
                    crate::program::SearchCardMatcher::Any
                        | crate::program::SearchCardMatcher::Filtered(_)
                )
                && matches!(
                    filter.destination,
                    crate::program::SearchDestination::Hand
                )
                && matches!(
                    filter.count,
                    crate::program::SearchCount::UpTo(_) | crate::program::SearchCount::Exact(_)
                )
        }
        Instruction::ScheduleDelayedEventTrigger {
            expires,
            bind_target,
            bind_player_target,
            bind_objects,
            bind_env_objects,
            ..
        } => {
            !bind_target
                && !bind_player_target
                && bind_objects
                    .as_deref()
                    .is_none_or(is_supported_inline_object_query)
                && bind_env_objects
                    .iter()
                    .all(|(_, q)| is_supported_inline_object_query(q))
                && matches!(
                    expires,
                    crate::characteristics::ResolvedDuration::NoStatedDuration
                        | crate::characteristics::ResolvedDuration::UntilEndOfTurn
                        | crate::characteristics::ResolvedDuration::UntilEndOfCombat
                        | crate::characteristics::ResolvedDuration::WhileObjectInZone { .. }
                )
        }

        _ => false,
    })
}

/// Local execution environment for an inline replacement body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct InlineReplacementEnv {
    pub(super) subject: Option<ObjectId>,
    pub(super) target: Option<TargetRef>,
    pub(super) source_emblem: Option<crate::emblem::EmblemId>,
    pub(super) bindings: BTreeMap<crate::toolbox::BindingId, Vec<ObjectId>>,
    pub(super) snapshots: BTreeMap<crate::toolbox::BindingId, Vec<crate::toolbox::ObjectSnapshot>>,
    pub(super) player_bindings: BTreeMap<crate::toolbox::BindingId, Vec<SeatId>>,
    pub(super) int_bindings: BTreeMap<crate::toolbox::BindingId, RulesInteger>,
    pub(super) bool_bindings: BTreeMap<crate::toolbox::BindingId, bool>,
    pub(super) last_moved: Vec<ObjectId>,
    pub(super) last_moved_snapshots: Vec<crate::toolbox::ObjectSnapshot>,
    pub(super) created_tokens: Vec<ObjectId>,
    pub(super) revealed: Vec<ObjectId>,
    pub(super) last_action_count: Option<usize>,
    pub(super) last_die_rolls: Vec<(u16, u16)>,
    pub(super) text_bindings: BTreeMap<crate::toolbox::BindingId, String>,
    pub(super) entry_redirect: Option<crate::program::PublicZoneDestination>,
    pub(super) tag_instance_id: Option<u64>,
    pub(super) chosen_x: Option<RulesInteger>,
    pub(super) attempted_damage: Option<RulesInteger>,
}

/// Event family eligible for body-based replacement lookup via `find_event_body_replacement`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ReplacementEventKind {
    Draw,
    Scry,
    Mill,
    Discard,
    Untap(ObjectId),
    PutCounters {
        object: Option<ObjectId>,
        kind: CounterKind,
    },
}

/// Candidate optional `ReplaceTokensWith` replacement paused for player choice (CR 614.1, 614.5).
/// One materialized token group `(owner_creator, entering_controller, count, program, enters_tapped, preset_host)`.
pub(super) type TokenGroupEntry = (SeatId, SeatId, usize, Program, bool, Option<TargetRef>);

/// One applicable `ReplaceableEvent::CreateTokens` candidate offered for CR 616.1e ordering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TokenReplacementOrderCandidate {
    pub(super) source: Option<ObjectId>,
    pub(super) ability: StaticAbilityId,
    pub(super) label: String,
}

/// Suspended multi-candidate token-creation replacement ordering (CR 616.1e/f).
#[derive(Debug, Clone)]
pub(super) struct TokenReplacementOrder {
    pub(super) chooser: SeatId,
    pub(super) candidates: Vec<TokenReplacementOrderCandidate>,
    pub(super) current_tokens: Vec<(Program, usize)>,
    pub(super) applied_keys: BTreeSet<(Option<ObjectId>, StaticAbilityId)>,
}

/// Suspended optional token-creation replacement (`ReplaceTokensWith` or `ReplaceTokensWithCopyOf`).
#[derive(Debug, Clone)]
pub(super) struct OptionalTokenReplacement {
    pub(super) source: Option<ObjectId>,
    pub(super) ability: StaticAbilityId,
    pub(super) filter: Option<crate::program::ObjectFilter>,
    pub(super) chooser: SeatId,
    pub(super) definitions: Vec<crate::token::TokenDefinition>,
    pub(super) copy_donor_program: Option<Program>,
    pub(super) current_tokens: Vec<(Program, usize)>,
    pub(super) applied_keys: BTreeSet<(Option<ObjectId>, StaticAbilityId)>,
}

/// Outcome of applying active `ReplaceableEvent::CreateTokens` replacement rules to one token creation group.
#[derive(Debug, Clone)]
pub(super) enum TokenCreationReplacementOutcome {
    /// Proceed with the (possibly replaced/scaled) token programs and counts.
    Tokens(Vec<(Program, usize)>),
    /// Replace the entire token creation event with an inline body (or skip when `None`).
    ReplacedByBody(Option<Box<EventBodyReplacement>>),
    /// Pause for an optional token-creation replacement player choice (CR 614.1, 614.5).
    OptionalReplace(Box<OptionalTokenReplacement>),
    /// Pause for CR 616.1e affected-player ordering when two or more distinct token replacements apply.
    ChooseOrder(Box<TokenReplacementOrder>),
}

/// Suspended token-creation replacement awaiting either `DecisionReply::OptionalEffect`
/// or `DecisionReply::PromptChoice` (CR 616.1e ordering).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PendingTokenReplacement {
    pub(super) attach_after_creation: Option<ObjectId>,
    pub(super) mobilize: bool,
    pub(super) replaced_groups: Vec<TokenGroupEntry>,
    pub(super) body_replacements: Vec<EventBodyReplacement>,
    pub(super) current_owner_creator: SeatId,
    pub(super) current_entering_controller: SeatId,
    pub(super) current_tokens: Vec<(Program, usize)>,
    pub(super) current_enters_tapped: bool,
    pub(super) current_preset_host: Option<TargetRef>,
    pub(super) remaining_groups: Vec<TokenGroupEntry>,
    pub(super) candidate_source: Option<ObjectId>,
    pub(super) candidate_ability: StaticAbilityId,
    pub(super) candidate_filter: Option<crate::program::ObjectFilter>,
    pub(super) chooser: SeatId,
    pub(super) definitions: Vec<crate::token::TokenDefinition>,
    pub(super) copy_donor_program: Option<Program>,
    pub(super) order_candidates: Vec<TokenReplacementOrderCandidate>,
    pub(super) applied_or_declined: BTreeSet<(Option<ObjectId>, StaticAbilityId)>,
}

/// Active replacement effect whose action executes an inline body in place of the event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EventBodyReplacement {
    pub(super) source: Option<ObjectId>,
    pub(super) ability: StaticAbilityId,
    pub(super) controller: SeatId,
    pub(super) affected_player: SeatId,
    pub(crate) optional: bool,
    pub(super) body: ExecutableBody,
}

/// Pending optional turn-beginning replacement waiting for player choice (CR 614.10).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PendingTurnReplacement {
    pub(crate) next_turn: crate::turn::TurnScheduler,
    pub(crate) active_player: SeatId,
    pub(crate) candidate: EventBodyReplacement,
    pub(crate) declined: BTreeSet<(Option<ObjectId>, StaticAbilityId)>,
}

/// One competing life-change replacement offered for CR 616.1 ordering.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct LifeReplacementOrderCandidate {
    pub(super) key: (Option<ObjectId>, StaticAbilityId),
    pub(super) label: String,
}

/// Suspended life-change replacement awaiting either a CR 616.1 ordering choice
/// (`PromptChoice` when `order_candidates` is non-empty) or `DecisionReply::OptionalEffect`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PendingLifeReplacement {
    pub(super) cause: EventCause,
    pub(super) player: SeatId,
    pub(super) adjustment: LifeAdjustment,
    pub(super) event_amount: Option<RulesInteger>,
    pub(super) candidate: Option<EventBodyReplacement>,
    pub(super) order_candidates: Vec<LifeReplacementOrderCandidate>,
    pub(super) remaining: BTreeMap<SeatId, LifeAdjustment>,
    /// Additional simultaneous life events (e.g. multiple lifelink sources in one damage batch)
    /// queued to run after the currently suspended event settles.
    pub(super) queued_events: Vec<(SeatId, LifeAdjustment)>,
    pub(super) declined: BTreeSet<(Option<ObjectId>, StaticAbilityId)>,
    pub(super) entry_object: Option<ObjectId>,
}

/// Result of inspecting active life replacements for a batch of player life adjustments.
#[derive(Debug, Default)]
pub(super) struct LifeReplacementOutcome {
    pub(super) mandatory: Vec<(EventBodyReplacement, Option<RulesInteger>)>,
    pub(super) optional: Option<(SeatId, LifeAdjustment, EventBodyReplacement)>,
    pub(super) optional_event_amount: Option<RulesInteger>,
    pub(super) order_choice: Option<(SeatId, LifeAdjustment, Vec<LifeReplacementOrderCandidate>)>,
}

impl EffectWindow {
    pub(super) fn static_parts_remove_all_abilities(
        parts: &crate::characteristics::StaticParts,
    ) -> bool {
        use crate::characteristics::{AbilityRemoval, StaticPart};
        parts.0.iter().any(|p| {
            matches!(
                p,
                StaticPart::Abilities(change) if change.removal == Some(AbilityRemoval::All)
            )
        })
    }

    pub(super) fn has_active_all_ability_removal(
        &self,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        use crate::characteristics::StaticContinuousAbility;
        let battlefield_removes = evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
            .any(|perm| {
                perm.active_battlefield_rules().any(|ab| {
                    matches!(
                        ab,
                        StaticContinuousAbility::Battlefield { parts, .. }
                            if Self::static_parts_remove_all_abilities(parts)
                    )
                })
            });
        if battlefield_removes {
            return true;
        }
        self.temporary_rules.iter().any(|active| {
            !active.consumed
                && matches!(
                    self.active_temporary_static(active, evaluated),
                    Some(StaticContinuousAbility::Battlefield { parts, .. })
                        if Self::static_parts_remove_all_abilities(parts)
                )
        })
    }

    /// CR 614.12: Determine whether active continuous effects already on the battlefield (or
    /// active temporary effects such as `Dress Down`) would remove all abilities from `object`
    /// as it enters the battlefield under `entering_ctrl`, running full layer evaluation
    /// (including Layer 4 animation such as `March of the Machines` or `Opalescence`).
    pub(super) fn prospective_entry_loses_all_abilities(
        &self,
        evaluated: &EvaluatedCharacteristics,
        object: ObjectId,
        entering_ctrl: SeatId,
    ) -> bool {
        self.prospective_entry_loses_all_abilities_with_program(
            evaluated,
            object,
            entering_ctrl,
            None,
        )
    }

    pub(super) fn prospective_entry_loses_all_abilities_with_program(
        &self,
        evaluated: &EvaluatedCharacteristics,
        object: ObjectId,
        entering_ctrl: SeatId,
        definition_override: Option<&Program>,
    ) -> bool {
        use crate::characteristics::StaticContinuousAbility;
        if !self.has_active_all_ability_removal(evaluated) {
            return false;
        }
        let Some(prospective_cards) = self.window.cards().with_prospective_battlefield_entrant(
            object,
            entering_ctrl,
            definition_override,
        ) else {
            return false;
        };
        let mut prospective_state = (*self.characteristics).clone();
        prospective_state.ensure_prospective_battlefield_timestamp(object);
        let programs_cow: std::borrow::Cow<'_, BTreeMap<CardId, Program>> = if let Some(def) =
            definition_override
            && let Some(card_id) = prospective_cards.get(object).and_then(GameObject::card_id)
        {
            let mut cloned = (*self.programs).clone();
            cloned.insert(card_id, def.clone());
            std::borrow::Cow::Owned(cloned)
        } else {
            std::borrow::Cow::Borrowed(&self.programs)
        };
        let active_plane_ids: Vec<ObjectId> = self
            .planechase
            .as_ref()
            .map(|pc| pc.active_planes().iter().map(|p| p.object_id).collect())
            .unwrap_or_default();
        let Ok(prospective_eval) = evaluate(CharacteristicWorld {
            active_player: self.window.active_player(),
            active_planes: &active_plane_ids,
            step: self.current_step,
            participants: self.window.participants(),
            life: Some(&self.life),
            entry_creature_types: &self.entry_creature_type_choices,
            mana: &self.mana,
            combat: self.combat.as_ref(),
            cards: &prospective_cards,
            programs: programs_cow.as_ref(),
            state: &prospective_state,
            vocabulary: &self.creature_vocabulary,
            name_rules: &self.name_rules,
        }) else {
            return false;
        };
        if prospective_eval
            .get(object)
            .is_some_and(|view| view.abilities.layer6_all_removed)
        {
            return true;
        }
        for active in &self.temporary_rules {
            if active.consumed {
                continue;
            }
            if let Some(StaticContinuousAbility::Battlefield {
                selector, parts, ..
            }) = self.active_temporary_static(active, evaluated)
                && Self::static_parts_remove_all_abilities(parts)
            {
                let src = active.source_object.unwrap_or(ObjectId::SENTINEL);
                if crate::characteristics::selector_matches_prospective_permanent_with_state(
                    &prospective_cards,
                    &prospective_eval,
                    src,
                    active.controller,
                    selector,
                    object,
                    &self.name_rules,
                    Some(&prospective_state),
                ) {
                    return true;
                }
            }
        }
        false
    }
    /// Check active `ReplaceableEvent::EnterBattlefield` controller-override replacements
    /// (e.g. Gather Specimens, CR 614.1c / 616.1b) for an object about to enter the battlefield
    /// under `entering_ctrl`, evaluating filters against its prospective battlefield view (CR 614.12).
    pub(super) fn entry_controller_override_for(
        &self,
        evaluated: &EvaluatedCharacteristics,
        object: ObjectId,
        entering_ctrl: SeatId,
    ) -> Result<Option<SeatId>, EffectError> {
        let Some(base_view) = evaluated.get(object) else {
            return Ok(None);
        };
        let mut prospective_view = base_view.clone();
        prospective_view.zone = ObjectZone::Battlefield;
        prospective_view.controller = Some(entering_ctrl);
        let excluded = BTreeSet::new();
        for active in &self.temporary_rules {
            let Some(ab) = self.active_temporary_static(active, evaluated) else {
                continue;
            };
            if let StaticContinuousAbility::EventReplacement {
                event:
                    ReplaceableEvent::EnterBattlefield {
                        filter,
                        opponents_only,
                    },
                condition,
                action: StaticReplacementAction::EnterUnderRuleController,
                ..
            } = ab
            {
                if *opponents_only && entering_ctrl == active.controller {
                    continue;
                }
                if let Some(cond) = condition
                    && !self.eval_static_source_condition_at(
                        evaluated,
                        cond.as_ref(),
                        active.source_object,
                        active.controller,
                        Some(entering_ctrl),
                    )
                {
                    continue;
                }
                if self.matches_object_filter(
                    *filter,
                    &prospective_view,
                    active.controller,
                    active.source_object,
                    &excluded,
                    evaluated,
                ) {
                    return Ok(Some(active.controller));
                }
            }
        }
        Ok(None)
    }

    /// Check active `ReplaceableEvent::EnterBattlefield` controller-override replacements
    /// (e.g. Gather Specimens, CR 614.1c) for a permanent just placed on the battlefield.
    pub(super) fn entry_controller_override(
        &self,
        object: ObjectId,
    ) -> Result<Option<SeatId>, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let Some(current_ctrl) = evaluated.get(object).and_then(|v| v.controller) else {
            return Ok(None);
        };
        self.entry_controller_override_for(&evaluated, object, current_ctrl)
    }

    /// Check active one-shot `ReplaceableEvent::DestroyPermanent` replacements (e.g. Pyramids).
    /// Returns `true` when destruction is replaced (e.g. marked damage removed instead).
    pub(super) fn try_replace_destroy_permanent(
        &mut self,
        object: ObjectId,
    ) -> Result<bool, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let Some(view) = evaluated.get(object) else {
            return Ok(false);
        };
        let excluded = BTreeSet::new();
        let mut matched: Option<(usize, bool)> = None;
        for (idx, active) in self.temporary_rules.iter().enumerate() {
            let Some(ab) = self.active_temporary_static(active, &evaluated) else {
                continue;
            };
            if let StaticContinuousAbility::EventReplacement {
                event:
                    ReplaceableEvent::DestroyPermanent {
                        target_only,
                        filter,
                    },
                condition,
                action: StaticReplacementAction::RemoveAllMarkedDamage,
                ..
            } = ab
            {
                if *target_only && active.target != Some(TargetRef::Object(object)) {
                    continue;
                }
                if let Some(cond) = condition
                    && !self.eval_static_source_condition_at(
                        &evaluated,
                        cond.as_ref(),
                        active.source_object,
                        active.controller,
                        view.controller,
                    )
                {
                    continue;
                }
                if !self.matches_object_filter(
                    *filter,
                    view,
                    active.controller,
                    active.source_object,
                    &excluded,
                    &evaluated,
                ) {
                    continue;
                }
                let one_shot = matches!(
                    active.rule,
                    crate::program::TemporaryRuleKind::TemporaryStatic { one_shot: true, .. }
                );
                matched = Some((idx, one_shot));
                break;
            }
        }
        if let Some((idx, one_shot)) = matched {
            if one_shot {
                self.temporary_rules[idx].consumed = true;
            }
            self.damage.remove(&object);
            self.damage_by_source.remove(&object);
            return Ok(true);
        }
        Ok(false)
    }

    /// Apply active `ReplaceableEvent::EnterBattlefield` copy replacements (e.g. Mystic Reflection)
    /// to a simultaneous entering batch of permanents/tokens, consuming a one-shot shield once per batch.
    pub(super) fn apply_entry_copy_overrides_for_batch(
        &mut self,
        objects: &[ObjectId],
    ) -> Result<(), EffectError> {
        if objects.is_empty() {
            return Ok(());
        }
        let evaluated = self.evaluated_characteristics()?;
        let excluded = BTreeSet::new();
        let mut matched: Option<(usize, bool, ObjectId, Vec<ObjectId>)> = None;
        for (idx, active) in self.temporary_rules.iter().enumerate() {
            let Some(ab) = self.active_temporary_static(active, &evaluated) else {
                continue;
            };
            if let StaticContinuousAbility::EventReplacement {
                event:
                    ReplaceableEvent::EnterBattlefield {
                        filter,
                        opponents_only,
                    },
                condition,
                action:
                    StaticReplacementAction::ReplaceTokensWithCopyOf {
                        donor,
                        optional: false,
                    },
                ..
            } = ab
            {
                let donor_id = match donor.as_ref() {
                    crate::toolbox::ObjectQuery::Targets => match active.target {
                        Some(TargetRef::Object(id)) => Some(id),
                        _ => None,
                    },
                    crate::toolbox::ObjectQuery::Source => active.source_object,
                    _ => None,
                };
                let Some(donor_id) = donor_id else {
                    continue;
                };
                if let Some(cond) = condition
                    && !self.eval_static_source_condition_at(
                        &evaluated,
                        cond.as_ref(),
                        active.source_object,
                        active.controller,
                        None,
                    )
                {
                    continue;
                }
                let affected: Vec<ObjectId> = objects
                    .iter()
                    .copied()
                    .filter(|&obj| {
                        let Some(view) = evaluated.get(obj) else {
                            return false;
                        };
                        if *opponents_only && view.controller == Some(active.controller) {
                            return false;
                        }
                        self.matches_object_filter(
                            *filter,
                            view,
                            active.controller,
                            active.source_object,
                            &excluded,
                            &evaluated,
                        )
                    })
                    .collect();
                if !affected.is_empty() {
                    let one_shot = matches!(
                        active.rule,
                        crate::program::TemporaryRuleKind::TemporaryStatic { one_shot: true, .. }
                    );
                    matched = Some((idx, one_shot, donor_id, affected));
                    break;
                }
            }
        }
        if let Some((idx, one_shot, donor_id, affected)) = matched {
            if one_shot {
                self.temporary_rules[idx].consumed = true;
            }
            if let Some(donor_prog) = self.copiable_program(donor_id).cloned() {
                let shared = std::sync::Arc::new(donor_prog);
                for obj in affected {
                    self.characteristics
                        .entry_copies
                        .insert(obj, std::sync::Arc::clone(&shared));
                }
            }
        }
        Ok(())
    }

    /// Apply active `ReplaceableEvent::EnterBattlefield` excess-sacrifice replacements
    /// (CR 614.1a, e.g. Land Equilibrium) immediately after matching permanents enter the battlefield.
    pub(super) fn apply_entry_excess_sacrifice_replacements(
        &mut self,
        entered_ids: &[ObjectId],
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if entered_ids.is_empty() {
            return Ok(());
        }
        let entered_set: BTreeSet<ObjectId> = entered_ids.iter().copied().collect();
        for &entering_id in entered_ids {
            let evaluated = self.evaluated_characteristics()?;
            let Some(entering) = evaluated.get(entering_id) else {
                continue;
            };
            if entering.zone != ObjectZone::Battlefield {
                continue;
            }
            let Some(entering_ctrl) = entering.controller else {
                continue;
            };
            let mut matching_rules: Vec<(Option<ObjectId>, SeatId, crate::program::ObjectFilter)> =
                Vec::new();
            let mut check_rule = |src: Option<ObjectId>,
                                  ctrl: SeatId,
                                  ab: &StaticContinuousAbility| {
                let StaticContinuousAbility::EventReplacement {
                    event:
                        ReplaceableEvent::EnterBattlefield {
                            filter,
                            opponents_only,
                        },
                    action: StaticReplacementAction::EnterThenSacrificeExcess { filter: sac_filter },
                    condition,
                    ..
                } = ab
                else {
                    return;
                };
                if *opponents_only && entering_ctrl == ctrl {
                    return;
                }
                if let Some(cond) = condition
                    && !self.eval_static_source_condition_at(
                        &evaluated,
                        cond.as_ref(),
                        src,
                        ctrl,
                        Some(entering_ctrl),
                    )
                {
                    return;
                }
                if !self.matches_object_filter(
                    *filter,
                    entering,
                    ctrl,
                    src,
                    &BTreeSet::new(),
                    &evaluated,
                ) {
                    return;
                }
                matching_rules.push((src, ctrl, **sac_filter));
            };
            for perm in evaluated.objects.values() {
                if perm.zone != ObjectZone::Battlefield {
                    continue;
                }
                let Some(ctrl) = perm.controller else {
                    continue;
                };
                for ab in perm.active_battlefield_rules() {
                    check_rule(Some(perm.object), ctrl, ab);
                }
            }
            for active in &self.temporary_rules {
                if active.consumed {
                    continue;
                }
                if let crate::program::TemporaryRuleKind::TemporaryStatic { ability: ab, .. } =
                    &active.rule
                {
                    check_rule(active.source_object, active.controller, ab);
                }
            }
            for (src, rule_ctrl, sac_filter) in matching_rules {
                let eval_now = self.evaluated_characteristics()?;
                let opp_before = eval_now
                    .objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Battlefield
                            && o.controller == Some(entering_ctrl)
                            && !entered_set.contains(&o.object)
                            && self.matches_object_filter(
                                sac_filter,
                                o,
                                rule_ctrl,
                                src,
                                &BTreeSet::new(),
                                &eval_now,
                            )
                    })
                    .count();
                let ctrl_count = eval_now
                    .objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Battlefield
                            && o.controller == Some(rule_ctrl)
                            && self.matches_object_filter(
                                sac_filter,
                                o,
                                rule_ctrl,
                                src,
                                &BTreeSet::new(),
                                &eval_now,
                            )
                    })
                    .count();
                if opp_before < ctrl_count {
                    continue;
                }
                let mut candidates: Vec<ObjectId> = eval_now
                    .objects
                    .values()
                    .filter(|o| {
                        o.zone == ObjectZone::Battlefield
                            && o.controller == Some(entering_ctrl)
                            && !o.cannot_be_sacrificed
                            && self.matches_object_filter(
                                sac_filter,
                                o,
                                rule_ctrl,
                                src,
                                &BTreeSet::new(),
                                &eval_now,
                            )
                    })
                    .map(|o| o.object)
                    .collect();
                if candidates.is_empty() {
                    continue;
                }
                let victim = if candidates.contains(&entering_id) {
                    entering_id
                } else {
                    candidates.sort();
                    candidates[0]
                };
                let _ = self.inline_move_object(
                    victim,
                    ObjectDestination::Graveyard,
                    ZoneReason::Sacrifice {
                        player: entering_ctrl,
                    },
                    cause.clone(),
                    append,
                )?;
            }
        }
        Ok(())
    }

    /// Apply active `ReplaceableEvent::EnterBattlefield` controller and copy replacements
    /// (e.g. Gather Specimens, Mystic Reflection) right after battlefield timestamps are registered.
    pub(super) fn apply_battlefield_entry_replacements(
        &mut self,
        objects: &[ObjectId],
    ) -> Result<(), EffectError> {
        for &id in objects {
            if let Some(override_ctrl) = self.entry_controller_override(id)? {
                self.window.set_entering_controller(id, override_ctrl)?;
            }
        }
        self.apply_entry_copy_overrides_for_batch(objects)?;
        Ok(())
    }

    pub(super) fn has_draw_body_replacement_source(&self) -> bool {
        let is_draw_body = |ab: &StaticContinuousAbility| {
            matches!(
                ab,
                StaticContinuousAbility::EventReplacement {
                    event: ReplaceableEvent::Draw { .. }
                        | ReplaceableEvent::DrawFiltered { .. }
                        | ReplaceableEvent::EnterHand { .. },
                    action: StaticReplacementAction::ReplaceWithBody { .. },
                    ..
                }
            )
        };
        self.temporary_rules.iter().any(|active| {
            !active.consumed
                && matches!(
                    &active.rule,
                    crate::program::TemporaryRuleKind::TemporaryStatic { ability: ab, .. }
                        if is_draw_body(ab)
                )
        }) || self.programs.values().any(|program| {
            program
                .continuous
                .iter()
                .chain(&program.additional_battlefield_abilities)
                .any(is_draw_body)
        })
    }

    /// Find the first active `ReplaceableEvent::BeginTurn` replacement applying to `active_player`
    /// whose condition holds and which has not already been declined for this turn-begin event
    /// (CR 614.1a / 614.10, e.g. Time Vault).
    pub(crate) fn find_begin_turn_replacement(
        &self,
        active_player: SeatId,
        declined: &BTreeSet<(Option<ObjectId>, StaticAbilityId)>,
    ) -> Result<Option<EventBodyReplacement>, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let mut matched: Option<EventBodyReplacement> = None;
        let mut check = |src: Option<ObjectId>, ctrl: SeatId, ab: &StaticContinuousAbility| {
            if matched.is_some() {
                return;
            }
            let StaticContinuousAbility::EventReplacement {
                id,
                event: ReplaceableEvent::BeginTurn { player },
                condition,
                action: StaticReplacementAction::ReplaceWithBody { optional, body },
            } = ab
            else {
                return;
            };
            let key = (src, *id);
            if declined.contains(&key) || self.active_event_replacements.contains(&key) {
                return;
            }
            let player_ok = match player {
                AffectedPlayers::One(ResolvingPlayer::Controller) => {
                    self.characteristics.is_active_seat(active_player, ctrl)
                }
                AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer => {
                    !self.characteristics.is_active_seat(active_player, ctrl)
                }
                AffectedPlayers::EachPlayer => true,
                _ => false,
            };
            if !player_ok {
                return;
            }
            let cond_ok = condition.as_deref().is_none_or(|cond| {
                self.eval_static_source_condition_at(
                    &evaluated,
                    cond,
                    src,
                    ctrl,
                    Some(active_player),
                )
            });
            if cond_ok {
                matched = Some(EventBodyReplacement {
                    source: src,
                    ability: *id,
                    controller: ctrl,
                    affected_player: active_player,
                    optional: *optional,
                    body: (**body).clone(),
                });
            }
        };
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            if let Some(ctrl) = perm.controller {
                for ab in perm.active_battlefield_rules() {
                    check(Some(perm.object), ctrl, ab);
                }
            }
        }
        for active in &self.temporary_rules {
            if !active.consumed
                && let Some(ab) = self.active_temporary_static(active, &evaluated)
            {
                check(active.source_object, active.controller, ab);
            }
        }
        Ok(matched)
    }

    pub(crate) fn suspend_begin_turn_replacement(
        &mut self,
        next_turn: crate::turn::TurnScheduler,
        active_player: SeatId,
        candidate: EventBodyReplacement,
        declined: BTreeSet<(Option<ObjectId>, StaticAbilityId)>,
    ) {
        self.pending_turn_replacement = Some(Box::new(PendingTurnReplacement {
            next_turn,
            active_player,
            candidate,
            declined,
        }));
    }

    pub(crate) fn take_deferred_turn_schedule(
        &mut self,
    ) -> Option<(crate::turn::TurnScheduler, Option<SeatId>)> {
        self.deferred_turn_schedule.take()
    }

    pub(crate) fn execute_begin_turn_replacement_now(
        &mut self,
        rep: &EventBodyReplacement,
        position: crate::turn::TurnPosition,
    ) -> Result<RulesJournal, EffectError> {
        let mut append = RulesJournal::default();
        self.execute_inline_replacement_body(rep, EventCause::StepBegan { position }, &mut append)?;
        Ok(append)
    }

    /// Whether a turn-beginning replacement decision is currently pending.
    pub(crate) fn has_pending_turn_replacement(&self) -> bool {
        self.pending_turn_replacement.is_some()
    }

    /// Pending optional decision for a suspended turn-beginning replacement, if any.
    pub(super) fn pending_turn_replacement_decision(&self) -> Option<EffectDecision> {
        let work = self.pending_turn_replacement.as_ref()?;
        Some(EffectDecision::OptionalEffect(
            OptionalEffectFrame::event_replacement(self.revision, work.candidate.affected_player),
        ))
    }

    /// Resume a suspended optional turn-beginning replacement after `DecisionReply::OptionalEffect`.
    pub(super) fn resume_turn_replacement(
        &self,
        expected: u64,
        frame: &OptionalEffectFrame,
        actor: SeatId,
        reply: DecisionReply,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_turn_replacement_decision().as_ref()
            != Some(&EffectDecision::OptionalEffect(frame.clone()))
        {
            return Err(EffectError::WrongOptionalEffectFrame);
        }
        if actor != frame.chooser() {
            return Err(EffectError::WrongChooser);
        }
        let DecisionReply::OptionalEffect(choice) = reply else {
            return Err(EffectError::WrongDecisionKind);
        };
        if !matches!(
            choice,
            OptionalEffectChoice::Take | OptionalEffectChoice::Decline
        ) {
            return Err(EffectError::IllegalOptionalEffect);
        }
        let mut next = self.clone();
        next.revision = revision;
        let Some(work) = next.pending_turn_replacement.take() else {
            return Err(EffectError::WrongOptionalEffectFrame);
        };
        let mut append = RulesJournal::default();
        let mut declined = work.declined;
        match choice {
            OptionalEffectChoice::Take => {
                next.execute_inline_replacement_body(
                    &work.candidate,
                    EventCause::StepBegan {
                        position: work.next_turn.position(),
                    },
                    &mut append,
                )?;
                next.advance_turn_order_after_skip(work.active_player)?;
                next.deferred_turn_schedule = Some((work.next_turn, None));
            }
            OptionalEffectChoice::Decline => {
                declined.insert((work.candidate.source, work.candidate.ability));
                if let Some(next_rep) =
                    next.find_begin_turn_replacement(work.active_player, &declined)?
                {
                    if next_rep.optional {
                        next.suspend_begin_turn_replacement(
                            work.next_turn,
                            work.active_player,
                            next_rep,
                            declined,
                        );
                        let frame = next
                            .pending_turn_replacement_decision()
                            .ok_or(EffectError::WrongOptionalEffectFrame)?;
                        return Ok(RuleProgress::new(
                            next,
                            RuleResult::Pending {
                                checks: CheckJournal::default(),
                                draws: DrawJournal::default(),
                                frame,
                                journal: DamageJournal::default(),
                                declarations: Vec::new(),
                                assignments: Vec::new(),
                            },
                            append,
                        ));
                    }
                    next.execute_inline_replacement_body(
                        &next_rep,
                        EventCause::StepBegan {
                            position: work.next_turn.position(),
                        },
                        &mut append,
                    )?;
                    next.advance_turn_order_after_skip(work.active_player)?;
                    next.deferred_turn_schedule = Some((work.next_turn, None));
                } else {
                    next.deferred_turn_schedule = Some((work.next_turn, Some(work.active_player)));
                }
            }
            _ => return Err(EffectError::IllegalOptionalEffect),
        }
        Ok(RuleProgress::new(
            next,
            RuleResult::Complete {
                checks: CheckJournal::default(),
                draws: DrawJournal::default(),
                completion: RuleCompletion::Resolution,
                journal: DamageJournal::default(),
                declarations: Vec::new(),
                assignments: Vec::new(),
                permanent_entry: None,
            },
            append,
        ))
    }

    /// Pending decision for a suspended life-change replacement (CR 616.1 ordering or optional).
    pub(super) fn pending_life_replacement_decision(&self) -> Option<EffectDecision> {
        let work = self.pending_life_replacement.as_ref()?;
        if !work.order_candidates.is_empty() {
            let (entry, instruction) = self
                .resolution_cursor()
                .map(|c| (c.entry, c.instruction))
                .or_else(|| self.window.resolving().map(|e| (e.id(), 0)))
                .unwrap_or((StackEntryId::entry_replacement_creator(), 0));
            return Some(EffectDecision::PromptChoice(
                crate::toolbox::PromptChoiceFrame {
                    revision: self.revision,
                    entry,
                    instruction,
                    chooser: work.player,
                    category: crate::toolbox::ChoiceCategory::Generic,
                    domain: crate::toolbox::ResolvedPromptDomain::Options {
                        labels: work
                            .order_candidates
                            .iter()
                            .map(|c| c.label.clone())
                            .collect(),
                        min: 1,
                        max: 1,
                        allow_repeat: false,
                    },
                },
            ));
        }
        let candidate = work.candidate.as_ref()?;
        Some(EffectDecision::OptionalEffect(
            OptionalEffectFrame::event_replacement(self.revision, candidate.affected_player),
        ))
    }

    /// Resume a suspended CR 616.1 life-change replacement ordering choice.
    pub(super) fn resume_life_replacement_order(
        &self,
        expected: u64,
        frame: &crate::toolbox::PromptChoiceFrame,
        actor: SeatId,
        reply: DecisionReply,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_life_replacement_decision().as_ref()
            != Some(&EffectDecision::PromptChoice(frame.clone()))
        {
            return Err(EffectError::WrongResolutionFrame);
        }
        if actor != frame.chooser() {
            return Err(EffectError::WrongChooser);
        }
        let DecisionReply::PromptChoice(crate::toolbox::PromptChoiceReply::Options(indices)) =
            reply
        else {
            return Err(EffectError::WrongDecisionKind);
        };
        if indices.len() != 1 {
            return Err(EffectError::IllegalTarget);
        }
        let chosen_idx = usize::from(indices[0]);
        let mut next = self.clone();
        next.revision = revision;
        let Some(work) = next.pending_life_replacement.take() else {
            return Err(EffectError::WrongResolutionFrame);
        };
        let Some(chosen) = work.order_candidates.get(chosen_idx).cloned() else {
            return Err(EffectError::IllegalTarget);
        };
        let mut append = RulesJournal::default();
        next.apply_forced_life_replacement_choice(*work, chosen.key, &mut append)?;
        next.finish_life_replacement_progress(append)
    }

    fn finish_life_replacement_progress(
        self,
        append: RulesJournal,
    ) -> Result<RuleProgress, EffectError> {
        if let Some(frame) = self.pending_life_replacement_decision() {
            return Ok(RuleProgress::new(
                self,
                RuleResult::Pending {
                    checks: CheckJournal::default(),
                    draws: DrawJournal::default(),
                    frame,
                    journal: DamageJournal::default(),
                    declarations: Vec::new(),
                    assignments: Vec::new(),
                },
                append,
            ));
        }
        if self.pending_work.is_none() && self.window.resolving().is_none() {
            return Ok(RuleProgress::new(
                self,
                RuleResult::Complete {
                    checks: CheckJournal::default(),
                    completion: RuleCompletion::ManaAbility,
                    journal: DamageJournal::default(),
                    declarations: Vec::new(),
                    assignments: Vec::new(),
                    permanent_entry: None,
                    draws: DrawJournal::default(),
                },
                append,
            ));
        }
        self.progress_rules(
            DamageJournal::default(),
            vec![],
            vec![],
            DrawJournal::default(),
            append,
        )
    }

    /// Resume a suspended optional life-change replacement after `DecisionReply::OptionalEffect`.
    pub(super) fn resume_life_replacement(
        &self,
        expected: u64,
        frame: &OptionalEffectFrame,
        actor: SeatId,
        reply: DecisionReply,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_life_replacement_decision().as_ref()
            != Some(&EffectDecision::OptionalEffect(frame.clone()))
        {
            return Err(EffectError::WrongOptionalEffectFrame);
        }
        if actor != frame.chooser() {
            return Err(EffectError::WrongChooser);
        }
        let DecisionReply::OptionalEffect(choice) = reply else {
            return Err(EffectError::WrongDecisionKind);
        };
        if !matches!(
            choice,
            OptionalEffectChoice::Take | OptionalEffectChoice::Decline
        ) {
            return Err(EffectError::IllegalOptionalEffect);
        }
        let mut next = self.clone();
        next.revision = revision;
        let Some(work) = next.pending_life_replacement.take() else {
            return Err(EffectError::WrongOptionalEffectFrame);
        };
        let Some(candidate) = work.candidate else {
            return Err(EffectError::WrongOptionalEffectFrame);
        };
        let mut append = RulesJournal::default();
        let life_event_amount = work.event_amount.or_else(|| match &work.adjustment {
            LifeAdjustment::Gain(a) | LifeAdjustment::Lose(a) => Some(a.clone()),
            LifeAdjustment::Set(_) => None,
        });
        if matches!(next.pending_work, Some(PendingWork::LandPlay(_))) {
            match choice {
                OptionalEffectChoice::Take => {
                    next.execute_inline_replacement_body_with_amount(
                        &candidate,
                        life_event_amount,
                        work.cause.clone(),
                        &mut append,
                    )?;
                    if let Some(PendingWork::LandPlay(land_work)) = &mut next.pending_work {
                        land_work.life_payment_settled = true;
                    }
                }
                OptionalEffectChoice::Decline => {
                    if let Some(PendingWork::LandPlay(land_work)) = &mut next.pending_work {
                        land_work
                            .declined_life_replacements
                            .insert((candidate.source, candidate.ability));
                    }
                }
                _ => return Err(EffectError::IllegalOptionalEffect),
            }
            let (state, result, more) = next.progress_land_play()?.into_parts();
            append.append(more);
            return Ok(RuleProgress::new(state, result, append));
        }
        if let Some(entry_obj) = work.entry_object {
            match choice {
                OptionalEffectChoice::Take => {
                    next.execute_inline_replacement_body_with_amount(
                        &candidate,
                        life_event_amount,
                        work.cause.clone(),
                        &mut append,
                    )?;
                    next.entry_life_payment_settled_objects.insert(entry_obj);
                }
                OptionalEffectChoice::Decline => {
                    next.entry_declined_life_replacements_by_object
                        .entry(entry_obj)
                        .or_default()
                        .insert((candidate.source, candidate.ability));
                }
                _ => return Err(EffectError::IllegalOptionalEffect),
            }
            return next.progress_rules(
                DamageJournal::default(),
                vec![],
                vec![],
                DrawJournal::default(),
                append,
            );
        }
        let mut remaining = work.remaining;
        let queued_events = work.queued_events;
        let mut declined = work.declined;
        let cause = work.cause.clone();
        match choice {
            OptionalEffectChoice::Take => {
                next.execute_inline_replacement_body_with_amount(
                    &candidate,
                    life_event_amount,
                    cause.clone(),
                    &mut append,
                )?;
            }
            OptionalEffectChoice::Decline => {
                declined.insert((candidate.source, candidate.ability));
                remaining.insert(work.player, work.adjustment);
            }
            _ => return Err(EffectError::IllegalOptionalEffect),
        }
        if !remaining.is_empty() {
            match cause.clone() {
                EventCause::Instruction { entry, instruction } => {
                    next.adjust_players_at_cut_with_declined(
                        entry,
                        instruction,
                        remaining,
                        declined,
                        &mut append,
                    )?;
                }
                other_cause => {
                    next.adjust_players_with_cause_and_declined(
                        other_cause,
                        remaining,
                        declined,
                        &mut append,
                    )?;
                }
            }
        }
        next.drain_queued_life_events(cause, queued_events, &mut append)?;
        next.finish_life_replacement_progress(append)
    }

    /// Pending decision for a suspended token-creation replacement (either CR 616.1e
    /// ordering prompt or an optional replacement choice), if any.
    pub(super) fn pending_token_replacement_decision(&self) -> Option<EffectDecision> {
        let work = self.pending_token_replacement.as_ref()?;
        if !work.order_candidates.is_empty() {
            let (entry, instruction) = self
                .resolution_cursor()
                .map(|c| (c.entry, c.instruction))
                .or_else(|| self.window.resolving().map(|e| (e.id(), 0)))?;
            return Some(EffectDecision::PromptChoice(
                crate::toolbox::PromptChoiceFrame {
                    revision: self.revision,
                    entry,
                    instruction,
                    chooser: work.chooser,
                    category: crate::toolbox::ChoiceCategory::Generic,
                    domain: crate::toolbox::ResolvedPromptDomain::Options {
                        labels: work
                            .order_candidates
                            .iter()
                            .map(|c| c.label.clone())
                            .collect(),
                        min: 1,
                        max: 1,
                        allow_repeat: false,
                    },
                },
            ));
        }
        Some(EffectDecision::OptionalEffect(
            OptionalEffectFrame::event_replacement(self.revision, work.chooser),
        ))
    }

    /// Resume a suspended CR 616.1e token-creation replacement ordering prompt.
    pub(super) fn resume_token_replacement_order(
        &self,
        expected: u64,
        frame: &crate::toolbox::PromptChoiceFrame,
        actor: SeatId,
        reply: DecisionReply,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_token_replacement_decision().as_ref()
            != Some(&EffectDecision::PromptChoice(frame.clone()))
        {
            return Err(EffectError::WrongResolutionFrame);
        }
        if actor != frame.chooser() {
            return Err(EffectError::WrongChooser);
        }
        let DecisionReply::PromptChoice(crate::toolbox::PromptChoiceReply::Options(indices)) =
            reply
        else {
            return Err(EffectError::WrongDecisionKind);
        };
        if indices.len() != 1 {
            return Err(EffectError::IllegalTarget);
        }
        let chosen_idx = usize::from(indices[0]);
        let mut next = self.clone();
        next.revision = revision;
        let Some(mut work) = next.pending_token_replacement.take() else {
            return Err(EffectError::WrongResolutionFrame);
        };
        let Some(chosen) = work.order_candidates.get(chosen_idx).cloned() else {
            return Err(EffectError::IllegalTarget);
        };
        work.order_candidates.clear();
        let current = next.evaluated_characteristics()?;
        match next.apply_token_creation_replacements_with_forced(
            &current,
            work.current_entering_controller,
            std::mem::take(&mut work.current_tokens),
            &work.applied_or_declined,
            true,
            Some((chosen.source, chosen.ability)),
        )? {
            TokenCreationReplacementOutcome::Tokens(items) => {
                work.current_tokens = items;
                work.applied_or_declined
                    .insert((chosen.source, chosen.ability));
                next.continue_token_entries_after_optional_replacement(*work)?;
            }
            TokenCreationReplacementOutcome::ReplacedByBody(body_opt) => {
                if let Some(body_rep) = body_opt {
                    work.body_replacements.push(*body_rep);
                }
                work.current_tokens.clear();
                work.applied_or_declined
                    .insert((chosen.source, chosen.ability));
                next.continue_token_entries_after_optional_replacement(*work)?;
            }
            TokenCreationReplacementOutcome::OptionalReplace(opt) => {
                let OptionalTokenReplacement {
                    source,
                    ability,
                    filter,
                    chooser,
                    definitions,
                    copy_donor_program,
                    current_tokens,
                    applied_keys,
                } = *opt;
                work.current_tokens = current_tokens;
                work.candidate_source = source;
                work.candidate_ability = ability;
                work.candidate_filter = filter;
                work.chooser = chooser;
                work.definitions = definitions;
                work.copy_donor_program = copy_donor_program;
                work.applied_or_declined = applied_keys;
                next.pending_token_replacement = Some(work);
            }
            TokenCreationReplacementOutcome::ChooseOrder(ord) => {
                work.current_tokens = ord.current_tokens;
                work.chooser = ord.chooser;
                work.order_candidates = ord.candidates;
                work.applied_or_declined = ord.applied_keys;
                next.pending_token_replacement = Some(work);
            }
        }
        next.progress_rules(
            DamageJournal::default(),
            vec![],
            vec![],
            DrawJournal::default(),
            RulesJournal::default(),
        )
    }

    /// Resume a suspended optional token-creation replacement after `DecisionReply::OptionalEffect`.
    pub(super) fn resume_token_replacement(
        &self,
        expected: u64,
        frame: &OptionalEffectFrame,
        actor: SeatId,
        reply: DecisionReply,
    ) -> Result<RuleProgress, EffectError> {
        let revision = self.next_revision(expected)?;
        if self.pending_token_replacement_decision().as_ref()
            != Some(&EffectDecision::OptionalEffect(frame.clone()))
        {
            return Err(EffectError::WrongOptionalEffectFrame);
        }
        if actor != frame.chooser() {
            return Err(EffectError::WrongChooser);
        }
        let DecisionReply::OptionalEffect(choice) = reply else {
            return Err(EffectError::WrongDecisionKind);
        };
        if !matches!(
            choice,
            OptionalEffectChoice::Take | OptionalEffectChoice::Decline
        ) {
            return Err(EffectError::IllegalOptionalEffect);
        }
        let mut next = self.clone();
        next.revision = revision;
        let Some(mut work) = next.pending_token_replacement.take() else {
            return Err(EffectError::WrongOptionalEffectFrame);
        };
        work.applied_or_declined
            .insert((work.candidate_source, work.candidate_ability));
        if choice == OptionalEffectChoice::Take {
            let mut next_tokens = Vec::with_capacity(work.current_tokens.len());
            for (prog, count) in std::mem::take(&mut work.current_tokens) {
                if count > 0
                    && work
                        .candidate_filter
                        .is_none_or(|f| Self::token_program_matches_filter(&prog, f))
                {
                    if let Some(donor_prog) = &work.copy_donor_program {
                        next_tokens.push((donor_prog.clone(), count));
                    } else {
                        for def in &work.definitions {
                            let materialized = def
                                .materialize(&next.creature_vocabulary)
                                .unwrap_or_else(|_| def.program().clone());
                            next_tokens.push((materialized, count));
                        }
                    }
                } else if count > 0 {
                    next_tokens.push((prog, count));
                }
            }
            work.current_tokens = next_tokens;
        }
        next.continue_token_entries_after_optional_replacement(*work)?;
        next.progress_rules(
            DamageJournal::default(),
            vec![],
            vec![],
            DrawJournal::default(),
            RulesJournal::default(),
        )
    }

    /// Locate the first active `ReplaceWithBody` replacement matching `kind` for `player`
    /// that has not already applied to this event (CR 614.5) or been declined.
    pub(super) fn find_event_body_replacement(
        &self,
        evaluated: &EvaluatedCharacteristics,
        kind: ReplacementEventKind,
        player: SeatId,
        excluded: &BTreeSet<(Option<ObjectId>, StaticAbilityId)>,
    ) -> Result<Option<EventBodyReplacement>, EffectError> {
        let opponents = self.opponents_of(player)?;
        let draws_so_far = self
            .cards_drawn_this_turn
            .get(&player)
            .cloned()
            .unwrap_or_else(|| 0.into());
        let is_first_draw_this_turn = !draws_so_far.is_positive();
        let draw_step_draws_so_far = self
            .characteristics
            .cards_drawn_in_draw_step_counts
            .get(&player)
            .copied()
            .unwrap_or(0);
        let is_first_in_draw_step = self.current_step == Some(crate::turn::Step::Draw)
            && draw_step_draws_so_far == 0
            && self.is_active_seat(player);
        let is_first_extra_draw_this_turn = !self
            .extra_draws_this_turn
            .get(&player)
            .cloned()
            .unwrap_or_else(|| 0.into())
            .is_positive();
        let active_player = self.window.active_player();
        let excluded_subtypes = BTreeSet::new();
        let matches_event = |event: &ReplaceableEvent,
                             src: Option<ObjectId>,
                             ctrl: SeatId|
         -> Option<AffectedPlayers> {
            match (kind, event) {
                (
                    ReplacementEventKind::Draw,
                    ReplaceableEvent::Draw { player: rel }
                    | ReplaceableEvent::EnterHand { player: rel },
                )
                | (ReplacementEventKind::Scry, ReplaceableEvent::Scry { player: rel })
                | (ReplacementEventKind::Mill, ReplaceableEvent::Mill { player: rel })
                | (ReplacementEventKind::Discard, ReplaceableEvent::Discard { player: rel }) => {
                    Some(*rel)
                }
                (
                    ReplacementEventKind::Draw,
                    ReplaceableEvent::DrawFiltered {
                        player: rel,
                        except_first_in_draw_step,
                        only_first_each_turn,
                        only_on_opponent_turn,
                    },
                ) => {
                    if *except_first_in_draw_step && *only_first_each_turn {
                        if is_first_in_draw_step
                            || !is_first_extra_draw_this_turn
                            || (*only_on_opponent_turn && !opponents.contains(&active_player))
                        {
                            None
                        } else {
                            Some(*rel)
                        }
                    } else if (*except_first_in_draw_step && is_first_in_draw_step)
                        || (*only_first_each_turn && !is_first_draw_this_turn)
                        || (*only_on_opponent_turn && !opponents.contains(&active_player))
                    {
                        None
                    } else {
                        Some(*rel)
                    }
                }
                (
                    ReplacementEventKind::Untap(obj),
                    ReplaceableEvent::Untap {
                        filter,
                        during_controllers_untap_step: false,
                    },
                ) => {
                    let obj_ok = evaluated.get(obj).is_some_and(|perm| {
                        self.matches_object_filter(
                            *filter,
                            perm,
                            ctrl,
                            src,
                            &excluded_subtypes,
                            evaluated,
                        )
                    });
                    obj_ok.then_some(AffectedPlayers::EachPlayer)
                }
                (
                    ReplacementEventKind::PutCounters {
                        object: target_obj,
                        kind: counter_kind,
                    },
                    ReplaceableEvent::PutCounters {
                        selector,
                        players,
                        kind: req_kind,
                        modular_only,
                    },
                ) => {
                    if *modular_only || req_kind.is_some_and(|req| req != counter_kind) {
                        return None;
                    }
                    match target_obj {
                        Some(obj) => {
                            let filter = (*selector)?;
                            let obj_ok = evaluated.get(obj).is_some_and(|perm| {
                                self.matches_object_filter(
                                    filter,
                                    perm,
                                    ctrl,
                                    src,
                                    &excluded_subtypes,
                                    evaluated,
                                )
                            });
                            obj_ok.then_some(AffectedPlayers::EachPlayer)
                        }
                        None => *players,
                    }
                }
                _ => None,
            }
        };
        let relation_applies = |rel: AffectedPlayers, ctrl: SeatId| match rel {
            AffectedPlayers::One(ResolvingPlayer::Controller) => player == ctrl,
            AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer => {
                opponents.contains(&ctrl)
            }
            AffectedPlayers::YourTeam => {
                crate::variants::are_teammates(&self.seat_teams, ctrl, player)
            }
            AffectedPlayers::StonedPlayers => self.is_player_stoned(player),
            AffectedPlayers::EachPlayer
            | AffectedPlayers::One(_)
            | AffectedPlayers::OpponentsOf(_)
            | AffectedPlayers::EachPlayerExcept(_) => true,
            AffectedPlayers::BoundSlot(_) => false,
        };

        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm
                .printed_text
                .continuous
                .iter()
                .chain(&perm.printed_text.additional_battlefield_abilities)
            {
                let active = perm.abilities.continuous == Some(ab.id())
                    || perm
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ab.id());
                if !active {
                    continue;
                }
                let StaticContinuousAbility::EventReplacement {
                    id,
                    event,
                    condition,
                    action: StaticReplacementAction::ReplaceWithBody { optional, body },
                } = ab
                else {
                    continue;
                };
                let key = (Some(perm.object), *id);
                if self.active_event_replacements.contains(&key) || excluded.contains(&key) {
                    continue;
                }
                let Some(rel) = matches_event(event, Some(perm.object), ctrl) else {
                    continue;
                };
                if !relation_applies(rel, ctrl) {
                    continue;
                }
                let cond_ok = condition.as_deref().is_none_or(|cond| {
                    self.eval_static_source_condition_at(
                        evaluated,
                        cond,
                        Some(perm.object),
                        ctrl,
                        Some(player),
                    )
                });
                if !cond_ok {
                    continue;
                }
                return Ok(Some(EventBodyReplacement {
                    source: Some(perm.object),
                    ability: *id,
                    controller: ctrl,
                    affected_player: player,
                    optional: *optional,
                    body: (**body).clone(),
                }));
            }
        }

        for active in &self.temporary_rules {
            let Some(ab) = self.active_temporary_static(active, evaluated) else {
                continue;
            };
            let StaticContinuousAbility::EventReplacement {
                id,
                event,
                condition,
                action: StaticReplacementAction::ReplaceWithBody { optional, body },
            } = ab
            else {
                continue;
            };
            let key = (active.source_object, *id);
            if self.active_event_replacements.contains(&key) || excluded.contains(&key) {
                continue;
            }
            let Some(rel) = matches_event(event, active.source_object, active.controller) else {
                continue;
            };
            if !relation_applies(rel, active.controller) {
                continue;
            }
            let cond_ok = condition.as_deref().is_none_or(|cond| {
                self.eval_static_source_condition_at(
                    evaluated,
                    cond,
                    active.source_object,
                    active.controller,
                    Some(player),
                )
            });
            if !cond_ok {
                continue;
            }
            return Ok(Some(EventBodyReplacement {
                source: active.source_object,
                ability: *id,
                controller: active.controller,
                affected_player: player,
                optional: *optional,
                body: (**body).clone(),
            }));
        }

        Ok(None)
    }

    /// Evaluate a static [`crate::toolbox::ConditionExpr`] against an already-evaluated characteristic cut.
    pub(super) fn eval_static_source_condition_at(
        &self,
        evaluated: &EvaluatedCharacteristics,
        condition: &crate::toolbox::ConditionExpr,
        source: Option<ObjectId>,
        controller: SeatId,
        related_player: Option<SeatId>,
    ) -> bool {
        let ctx = WorldEvalCtx {
            active_player: self.window.active_player(),
            step: self.current_step,
            participants: self.window.participants(),
            life: Some(&self.life),
            combat: self.combat.as_ref(),
            cards: self.window.cards(),
            programs: &self.programs,
            state: &self.characteristics,
            objects: &evaluated.objects,
            source: source.unwrap_or(ObjectId::SENTINEL),
            controller,
            name_rules: &self.name_rules,
            trigger_subject: None,
            related_player,
            defending_player: None,
            mana: Some(&self.mana),
        };
        crate::characteristics::eval_world_condition_expr(&ctx, condition)
    }

    /// Execute an inline replacement body without putting an object on the stack (CR 614.1),
    /// guarding `(rep.source, rep.ability)` against CR 614.5 self-reapplication.
    pub(super) fn execute_inline_replacement_body(
        &mut self,
        rep: &EventBodyReplacement,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        self.execute_inline_replacement_body_with_amount(rep, None, cause, append)
    }

    fn execute_inline_replacement_body_with_emblem(
        &mut self,
        rep: &EventBodyReplacement,
        source_emblem: Option<crate::emblem::EmblemId>,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if let Some(emblem_id) = source_emblem {
            let ekey = (emblem_id, rep.ability);
            if !self.active_emblem_replacements.insert(ekey) {
                return Ok(());
            }
            let result = self.run_inline_replacement_body_inner(
                rep,
                None,
                None,
                None,
                Some(emblem_id),
                None,
                cause,
                append,
            );
            self.active_emblem_replacements.remove(&ekey);
            result
        } else {
            let key = (rep.source, rep.ability);
            if !self.active_event_replacements.insert(key) {
                return Ok(());
            }
            let result = self.run_inline_replacement_body_inner(
                rep, None, None, None, None, None, cause, append,
            );
            self.active_event_replacements.remove(&key);
            result
        }
    }

    pub(super) fn execute_as_enters_replacement_body(
        &mut self,
        rep: &EventBodyReplacement,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(Option<crate::program::PublicZoneDestination>, bool), EffectError> {
        let key = (rep.source, rep.ability);
        if !self.active_event_replacements.insert(key) {
            return Ok((None, false));
        }
        let result =
            self.run_inline_replacement_body_with_redirect(rep, None, None, None, cause, append);
        self.active_event_replacements.remove(&key);
        result
    }

    /// Execute an inline replacement body with an optional event amount (such as damage prevented),
    /// exposing it to `EventValueKind::DamagePreventedThisWay` and `EventValueKind::LastActionCount`.
    pub(super) fn execute_inline_replacement_body_with_amount(
        &mut self,
        rep: &EventBodyReplacement,
        event_amount: Option<RulesInteger>,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        self.execute_inline_replacement_body_with_subject(rep, None, event_amount, cause, append)
    }

    pub(super) fn execute_inline_replacement_body_with_subject(
        &mut self,
        rep: &EventBodyReplacement,
        subject: Option<ObjectId>,
        event_amount: Option<RulesInteger>,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        self.execute_inline_replacement_body_with_target_and_snapshot(
            rep,
            subject,
            None,
            None,
            event_amount,
            cause,
            append,
        )
    }

    pub(super) fn execute_inline_replacement_body_with_snapshot(
        &mut self,
        rep: &EventBodyReplacement,
        subject: Option<ObjectId>,
        subject_snapshot: Option<crate::toolbox::ObjectSnapshot>,
        event_amount: Option<RulesInteger>,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        self.execute_inline_replacement_body_with_target_and_snapshot(
            rep,
            subject,
            None,
            subject_snapshot,
            event_amount,
            cause,
            append,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn execute_inline_replacement_body_with_target_and_attempted(
        &mut self,
        rep: &EventBodyReplacement,
        subject: Option<ObjectId>,
        target: Option<TargetRef>,
        event_amount: Option<RulesInteger>,
        attempted_damage: Option<RulesInteger>,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let key = (rep.source, rep.ability);
        if !self.active_event_replacements.insert(key) {
            return Ok(());
        }
        let mut resolved_target = target;
        for active in &mut self.temporary_rules {
            if !active.consumed
                && active.source_object == rep.source
                && matches!(
                    &active.rule,
                    crate::program::TemporaryRuleKind::TemporaryStatic {
                        ability: ab,
                        one_shot: true,
                        ..
                    } if ab.id() == rep.ability
                )
            {
                if resolved_target.is_none() {
                    resolved_target = active.target;
                }
                active.consumed = true;
                break;
            }
        }
        let mut inline_env = InlineReplacementEnv {
            subject,
            target: resolved_target,
            attempted_damage,
            ..InlineReplacementEnv::default()
        };
        if let Some(id) = subject {
            inline_env.last_moved.push(id);
            inline_env
                .bindings
                .insert(crate::toolbox::BindingId::LAST_MOVED, vec![id]);
        }
        let mut steps = 0usize;
        let result = self.run_inline_replacement_instructions(
            &rep.body.instructions,
            rep,
            event_amount.as_ref(),
            cause,
            append,
            &mut inline_env,
            &mut steps,
        );
        self.active_event_replacements.remove(&key);
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_inline_replacement_body_with_target_and_snapshot(
        &mut self,
        rep: &EventBodyReplacement,
        subject: Option<ObjectId>,
        target: Option<TargetRef>,
        subject_snapshot: Option<crate::toolbox::ObjectSnapshot>,
        event_amount: Option<RulesInteger>,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let key = (rep.source, rep.ability);
        if !self.active_event_replacements.insert(key) {
            return Ok(());
        }
        let mut resolved_target = target;
        for active in &mut self.temporary_rules {
            if !active.consumed
                && active.source_object == rep.source
                && matches!(
                    &active.rule,
                    crate::program::TemporaryRuleKind::TemporaryStatic {
                        ability: ab,
                        one_shot: true,
                        ..
                    } if ab.id() == rep.ability
                )
            {
                if resolved_target.is_none() {
                    resolved_target = active.target;
                }
                active.consumed = true;
                break;
            }
        }
        let result = self.run_inline_replacement_body_with_snapshot(
            rep,
            subject,
            resolved_target,
            subject_snapshot,
            event_amount.as_ref(),
            cause,
            append,
        );
        self.active_event_replacements.remove(&key);
        result
    }

    /// Check active `ReplaceableEvent::LoseGame` replacements (static, temporary, or one-shot)
    /// for `player`. Returns `Ok(true)` if the loss was replaced (and any inline replacement body
    /// executed), or `Ok(false)` if the player still loses.
    pub(super) fn try_replace_player_loss(
        &mut self,
        evaluated: &EvaluatedCharacteristics,
        player: SeatId,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<bool, EffectError> {
        let opponents = self.opponents_of(player)?;
        let relation_applies = |rel: AffectedPlayers, ctrl: SeatId| match rel {
            AffectedPlayers::One(ResolvingPlayer::Controller) => player == ctrl,
            AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer => {
                opponents.contains(&ctrl)
            }
            AffectedPlayers::YourTeam => {
                crate::variants::are_teammates(&self.seat_teams, ctrl, player)
            }
            AffectedPlayers::StonedPlayers => self.is_player_stoned(player),
            AffectedPlayers::EachPlayer
            | AffectedPlayers::One(_)
            | AffectedPlayers::OpponentsOf(_)
            | AffectedPlayers::EachPlayerExcept(_) => true,
            AffectedPlayers::BoundSlot(_) => false,
        };
        struct LoseGameReplacementMatch {
            source: Option<ObjectId>,
            emblem: Option<crate::emblem::EmblemId>,
            ability: StaticAbilityId,
            controller: SeatId,
            action: StaticReplacementAction,
            one_shot_idx: Option<usize>,
        }
        let mut found: Option<LoseGameReplacementMatch> = None;
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm
                .printed_text
                .continuous
                .iter()
                .chain(&perm.printed_text.additional_battlefield_abilities)
            {
                let active = perm.abilities.continuous == Some(ab.id())
                    || perm
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ab.id());
                if !active {
                    continue;
                }
                if let StaticContinuousAbility::EventReplacement {
                    id,
                    event: ReplaceableEvent::LoseGame { player: rel },
                    condition,
                    action,
                } = ab
                {
                    let key = (Some(perm.object), *id);
                    if self.active_event_replacements.contains(&key)
                        || !relation_applies(*rel, ctrl)
                    {
                        continue;
                    }
                    let cond_ok = condition.as_deref().is_none_or(|cond| {
                        self.eval_static_source_condition_at(
                            evaluated,
                            cond,
                            Some(perm.object),
                            ctrl,
                            Some(player),
                        )
                    });
                    if cond_ok {
                        found = Some(LoseGameReplacementMatch {
                            source: Some(perm.object),
                            emblem: None,
                            ability: *id,
                            controller: ctrl,
                            action: action.clone(),
                            one_shot_idx: None,
                        });
                        break;
                    }
                }
            }
            if found.is_some() {
                break;
            }
        }
        if found.is_none() {
            for (idx, active) in self.temporary_rules.iter().enumerate() {
                let Some(ab) = self.active_temporary_static(active, evaluated) else {
                    continue;
                };
                if let StaticContinuousAbility::EventReplacement {
                    id,
                    event: ReplaceableEvent::LoseGame { player: rel },
                    condition,
                    action,
                } = ab
                {
                    let key = (active.source_object, *id);
                    if self.active_event_replacements.contains(&key)
                        || !relation_applies(*rel, active.controller)
                    {
                        continue;
                    }
                    let cond_ok = condition.as_deref().is_none_or(|cond| {
                        self.eval_static_source_condition_at(
                            evaluated,
                            cond,
                            active.source_object,
                            active.controller,
                            Some(player),
                        )
                    });
                    if cond_ok {
                        let one_shot_idx = matches!(
                            &active.rule,
                            crate::program::TemporaryRuleKind::TemporaryStatic {
                                one_shot: true,
                                ..
                            }
                        )
                        .then_some(idx);
                        found = Some(LoseGameReplacementMatch {
                            source: active.source_object,
                            emblem: None,
                            ability: *id,
                            controller: active.controller,
                            action: action.clone(),
                            one_shot_idx,
                        });
                        break;
                    }
                }
            }
        }
        if found.is_none() {
            for (&emblem_id, emblem) in &self.characteristics.emblems {
                let crate::emblem::EmblemDefinition::Authored { continuous, .. } =
                    &emblem.definition
                else {
                    continue;
                };
                for ab in continuous {
                    if let StaticContinuousAbility::EventReplacement {
                        id,
                        event: ReplaceableEvent::LoseGame { player: rel },
                        condition,
                        action,
                    } = ab
                    {
                        let ekey = (emblem_id, *id);
                        if self.active_emblem_replacements.contains(&ekey)
                            || !relation_applies(*rel, emblem.controller)
                        {
                            continue;
                        }
                        let cond_ok = condition.as_deref().is_none_or(|cond| {
                            self.eval_static_source_condition_at(
                                evaluated,
                                cond,
                                None,
                                emblem.controller,
                                Some(player),
                            )
                        });
                        if cond_ok {
                            found = Some(LoseGameReplacementMatch {
                                source: None,
                                emblem: Some(emblem_id),
                                ability: *id,
                                controller: emblem.controller,
                                action: action.clone(),
                                one_shot_idx: None,
                            });
                            break;
                        }
                    }
                }
                if found.is_some() {
                    break;
                }
            }
        }
        let Some(LoseGameReplacementMatch {
            source,
            emblem,
            ability,
            controller,
            action,
            one_shot_idx,
        }) = found
        else {
            return Ok(false);
        };
        if let Some(idx) = one_shot_idx {
            self.temporary_rules[idx].consumed = true;
        }
        match action {
            StaticReplacementAction::Skip => Ok(true),
            StaticReplacementAction::ReplaceWithBody { body, .. } => {
                let rep = EventBodyReplacement {
                    source,
                    ability,
                    controller,
                    affected_player: player,
                    optional: false,
                    body: (*body).clone(),
                };
                self.execute_inline_replacement_body_with_emblem(&rep, emblem, cause, append)?;
                Ok(true)
            }
            StaticReplacementAction::ModifyAmount { .. }
            | StaticReplacementAction::ReplaceTokensWith { .. }
            | StaticReplacementAction::ReplaceTokensWithCopyOf { .. }
            | StaticReplacementAction::RollExtraDieIgnoreLowest
            | StaticReplacementAction::RollExtraDieIgnoreHighest
            | StaticReplacementAction::RollExtraDieIgnoreChosen
            | StaticReplacementAction::PlaneswalkLookReorder { .. }
            | StaticReplacementAction::ExchangeDieResultWithSourceBaseStat
            | StaticReplacementAction::ModifyDieRollResult { .. }
            | StaticReplacementAction::RerollDieResult { .. }
            | StaticReplacementAction::RollMultipleDiceTakeTotal { .. }
            | StaticReplacementAction::EnterUnderRuleController
            | StaticReplacementAction::EnterThenSacrificeExcess { .. }
            | StaticReplacementAction::RemoveAllMarkedDamage
            | StaticReplacementAction::ExileAndPlayWithoutPaying
            | StaticReplacementAction::FlipTwoCoinsIgnoreOne
            | StaticReplacementAction::ForceCoinFlipWin { .. }
            | StaticReplacementAction::CapPerTurn { .. }
            | StaticReplacementAction::ExileTopInstead
            | StaticReplacementAction::SearchTopN(_)
            | StaticReplacementAction::ControlSearch
            | StaticReplacementAction::NoteStatOnZoneChange { .. }
            | StaticReplacementAction::ExileSearchedCards { .. }
            | StaticReplacementAction::InvertToLifeLoss { .. }
            | StaticReplacementAction::RemoveAllCountersInstead(_)
            | StaticReplacementAction::PutCountersInstead { .. } => Ok(false),
        }
    }

    /// Evaluate active `ReplaceableEvent::CreateTokens` replacement rules (including
    /// `StaticReplacementAction::ReplaceTokensWith`, `ModifyAmount`, `Skip`, and `ReplaceWithBody`)
    /// for a single token creation group `(creator, base_count, base_program)`.
    pub(super) fn apply_token_creation_replacements(
        &self,
        evaluated: &EvaluatedCharacteristics,
        creator: SeatId,
        base_count: usize,
        base_program: &Program,
    ) -> Result<TokenCreationReplacementOutcome, EffectError> {
        if base_count == 0 {
            return Ok(TokenCreationReplacementOutcome::Tokens(Vec::new()));
        }
        self.apply_token_creation_replacements_with_excluded(
            evaluated,
            creator,
            vec![(base_program.clone(), base_count)],
            &BTreeSet::new(),
            false,
        )
    }

    /// Evaluate active `ReplaceableEvent::CreateTokens` replacement rules against a batch of
    /// `(program, count)` token pairs, skipping any `(source, ability)` keys in `excluded`
    /// (already applied or declined per CR 614.5). When `allow_optional` is `true`, multiple
    /// distinct applicable rules pause for CR 616.1e affected-player ordering, and optional
    /// replacements pause for `OptionalEffect`.
    pub(super) fn apply_token_creation_replacements_with_excluded(
        &self,
        evaluated: &EvaluatedCharacteristics,
        creator: SeatId,
        current_tokens: Vec<(Program, usize)>,
        excluded: &BTreeSet<(Option<ObjectId>, StaticAbilityId)>,
        allow_optional: bool,
    ) -> Result<TokenCreationReplacementOutcome, EffectError> {
        self.apply_token_creation_replacements_with_forced(
            evaluated,
            creator,
            current_tokens,
            excluded,
            allow_optional,
            None,
        )
    }

    fn apply_token_creation_replacements_with_forced(
        &self,
        evaluated: &EvaluatedCharacteristics,
        creator: SeatId,
        mut current_tokens: Vec<(Program, usize)>,
        excluded: &BTreeSet<(Option<ObjectId>, StaticAbilityId)>,
        allow_optional: bool,
        mut forced_next: Option<(Option<ObjectId>, StaticAbilityId)>,
    ) -> Result<TokenCreationReplacementOutcome, EffectError> {
        current_tokens.retain(|(_, count)| *count > 0);
        if current_tokens.is_empty() {
            return Ok(TokenCreationReplacementOutcome::Tokens(Vec::new()));
        }
        let opponents = self.opponents_of(creator)?;
        let relation_applies = |rel: AffectedPlayers, ctrl: SeatId| match rel {
            AffectedPlayers::One(ResolvingPlayer::Controller) => creator == ctrl,
            AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer => {
                opponents.contains(&ctrl)
            }
            AffectedPlayers::YourTeam => {
                crate::variants::are_teammates(&self.seat_teams, ctrl, creator)
            }
            AffectedPlayers::StonedPlayers => self.is_player_stoned(creator),
            AffectedPlayers::EachPlayer
            | AffectedPlayers::One(_)
            | AffectedPlayers::OpponentsOf(_)
            | AffectedPlayers::EachPlayerExcept(_) => true,
            AffectedPlayers::BoundSlot(_) => false,
        };
        let mut applied_keys: BTreeSet<(Option<ObjectId>, StaticAbilityId)> = excluded.clone();

        loop {
            current_tokens.retain(|(_, count)| *count > 0);
            if current_tokens.is_empty() {
                return Ok(TokenCreationReplacementOutcome::Tokens(Vec::new()));
            }
            let mut candidates: Vec<TokenReplacementCandidate<'_>> = Vec::new();

            for perm in evaluated
                .objects
                .values()
                .filter(|p| p.zone == ObjectZone::Battlefield)
            {
                let Some(ctrl) = perm.controller else {
                    continue;
                };
                let src = Some(perm.object);
                for ab in perm.active_battlefield_rules() {
                    let StaticContinuousAbility::EventReplacement {
                        id,
                        event:
                            ReplaceableEvent::CreateTokens {
                                player: rel,
                                filter,
                            },
                        condition,
                        action,
                    } = ab
                    else {
                        continue;
                    };
                    let key = (src, *id);
                    if self.active_event_replacements.contains(&key)
                        || applied_keys.contains(&key)
                        || !relation_applies(*rel, ctrl)
                    {
                        continue;
                    }
                    if !condition.as_deref().is_none_or(|cond| {
                        self.eval_static_source_condition_at(
                            evaluated,
                            cond,
                            src,
                            ctrl,
                            Some(creator),
                        )
                    }) {
                        continue;
                    }
                    let any_matches = current_tokens.iter().any(|(prog, count)| {
                        *count > 0
                            && filter.is_none_or(|f| Self::token_program_matches_filter(prog, f))
                    });
                    if !any_matches {
                        continue;
                    }
                    let donor_prog = match action {
                        StaticReplacementAction::Skip
                        | StaticReplacementAction::ModifyAmount { .. } => None,
                        StaticReplacementAction::ReplaceTokensWith { optional, .. } => {
                            if *optional && !allow_optional {
                                continue;
                            }
                            None
                        }
                        StaticReplacementAction::ReplaceTokensWithCopyOf { donor, optional } => {
                            if *optional && !allow_optional {
                                continue;
                            }
                            let rep = EventBodyReplacement {
                                source: src,
                                ability: *id,
                                controller: ctrl,
                                affected_player: creator,
                                optional: *optional,
                                body: ExecutableBody::new(
                                    crate::program::BodyTarget::None,
                                    Vec::new(),
                                ),
                            };
                            let empty_env = InlineReplacementEnv::default();
                            let found =
                                self.eval_inline_object_query(donor, &rep, None, &empty_env)?;
                            let Some(&donor_id) = found.first() else {
                                continue;
                            };
                            let Some(dp) = self.copiable_program(donor_id).cloned() else {
                                continue;
                            };
                            Some(dp)
                        }
                        StaticReplacementAction::ReplaceWithBody { optional, body } => {
                            if *optional || !is_inline_replacement_body_supported(body) {
                                continue;
                            }
                            None
                        }
                        _ => continue,
                    };
                    let label = perm
                        .current_names
                        .iter()
                        .next()
                        .map(|n| n.as_str().to_owned())
                        .unwrap_or_else(|| format!("Replacement #{}", id.0));
                    candidates.push((src, *id, ctrl, *filter, action, donor_prog, label));
                }
            }
            for active in &self.temporary_rules {
                let Some(ab) = self.active_temporary_static(active, evaluated) else {
                    continue;
                };
                let StaticContinuousAbility::EventReplacement {
                    id,
                    event:
                        ReplaceableEvent::CreateTokens {
                            player: rel,
                            filter,
                        },
                    condition,
                    action,
                } = ab
                else {
                    continue;
                };
                let src = active.source_object;
                let ctrl = active.controller;
                let key = (src, *id);
                if self.active_event_replacements.contains(&key)
                    || applied_keys.contains(&key)
                    || !relation_applies(*rel, ctrl)
                {
                    continue;
                }
                if !condition.as_deref().is_none_or(|cond| {
                    self.eval_static_source_condition_at(evaluated, cond, src, ctrl, Some(creator))
                }) {
                    continue;
                }
                let any_matches = current_tokens.iter().any(|(prog, count)| {
                    *count > 0 && filter.is_none_or(|f| Self::token_program_matches_filter(prog, f))
                });
                if !any_matches {
                    continue;
                }
                let donor_prog = match action {
                    StaticReplacementAction::Skip
                    | StaticReplacementAction::ModifyAmount { .. } => None,
                    StaticReplacementAction::ReplaceTokensWith { optional, .. } => {
                        if *optional && !allow_optional {
                            continue;
                        }
                        None
                    }
                    StaticReplacementAction::ReplaceTokensWithCopyOf { donor, optional } => {
                        if *optional && !allow_optional {
                            continue;
                        }
                        let rep = EventBodyReplacement {
                            source: src,
                            ability: *id,
                            controller: ctrl,
                            affected_player: creator,
                            optional: *optional,
                            body: ExecutableBody::new(crate::program::BodyTarget::None, Vec::new()),
                        };
                        let empty_env = InlineReplacementEnv::default();
                        let found = self.eval_inline_object_query(donor, &rep, None, &empty_env)?;
                        let Some(&donor_id) = found.first() else {
                            continue;
                        };
                        let Some(dp) = self.copiable_program(donor_id).cloned() else {
                            continue;
                        };
                        Some(dp)
                    }
                    StaticReplacementAction::ReplaceWithBody { optional, body } => {
                        if *optional || !is_inline_replacement_body_supported(body) {
                            continue;
                        }
                        None
                    }
                    _ => continue,
                };
                let label = src
                    .and_then(|oid| evaluated.get(oid))
                    .and_then(|p| p.current_names.iter().next())
                    .map(|n| n.as_str().to_owned())
                    .unwrap_or_else(|| format!("Replacement #{}", id.0));
                candidates.push((src, *id, ctrl, *filter, action, donor_prog, label));
            }

            if candidates.is_empty() {
                return Ok(TokenCreationReplacementOutcome::Tokens(current_tokens));
            }

            let chosen_idx = if let Some(forced_key) = forced_next.take() {
                if let Some(pos) = candidates
                    .iter()
                    .position(|(src, id, ..)| (*src, *id) == forced_key)
                {
                    pos
                } else {
                    return Ok(TokenCreationReplacementOutcome::Tokens(current_tokens));
                }
            } else if candidates.len() >= 2 && allow_optional {
                let first_action = candidates[0].4;
                let first_filter = candidates[0].3;
                let all_identical = candidates
                    .iter()
                    .all(|(_, _, _, f, a, _, _)| *f == first_filter && *a == first_action);
                if !all_identical {
                    let order_candidates = candidates
                        .into_iter()
                        .map(|(source, ability, _, _, _, _, label)| {
                            TokenReplacementOrderCandidate {
                                source,
                                ability,
                                label,
                            }
                        })
                        .collect();
                    return Ok(TokenCreationReplacementOutcome::ChooseOrder(Box::new(
                        TokenReplacementOrder {
                            chooser: creator,
                            candidates: order_candidates,
                            current_tokens,
                            applied_keys,
                        },
                    )));
                }
                0
            } else {
                0
            };

            let (src, id, ctrl, filter, action, donor_prog, _label) =
                candidates.swap_remove(chosen_idx);
            let key = (src, id);
            applied_keys.insert(key);
            match action {
                StaticReplacementAction::Skip => {
                    for (prog, count) in &mut current_tokens {
                        if filter.is_none_or(|f| Self::token_program_matches_filter(prog, f)) {
                            *count = 0;
                        }
                    }
                    current_tokens.retain(|(_, c)| *c > 0);
                    if current_tokens.is_empty() {
                        return Ok(TokenCreationReplacementOutcome::ReplacedByBody(None));
                    }
                }
                StaticReplacementAction::ModifyAmount { add, multiply } => {
                    let add_val = if let crate::program::ValueExpr::Literal(v) = add.as_ref() {
                        v.to_usize().unwrap_or(0)
                    } else {
                        let ctx = WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: self.current_step,
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &evaluated.objects,
                            source: src.unwrap_or(ObjectId::SENTINEL),
                            controller: ctrl,
                            name_rules: &self.name_rules,
                            trigger_subject: None,
                            related_player: Some(creator),
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        crate::characteristics::eval_world_value_expr(&ctx, add)
                            .max(0.into())
                            .to_usize()
                            .unwrap_or(0)
                    };
                    let mult = usize::from((*multiply).max(1));
                    for (prog, count) in &mut current_tokens {
                        if *count > 0
                            && filter.is_none_or(|f| Self::token_program_matches_filter(prog, f))
                        {
                            *count = count
                                .checked_add(add_val)
                                .and_then(|v| v.checked_mul(mult))
                                .ok_or(EffectError::TokenCapacity)?;
                        }
                    }
                }
                StaticReplacementAction::ReplaceTokensWith {
                    definitions,
                    optional,
                } => {
                    if *optional {
                        if allow_optional {
                            applied_keys.remove(&key);
                            return Ok(TokenCreationReplacementOutcome::OptionalReplace(Box::new(
                                OptionalTokenReplacement {
                                    source: src,
                                    ability: id,
                                    filter,
                                    chooser: creator,
                                    definitions: definitions.clone(),
                                    copy_donor_program: None,
                                    current_tokens,
                                    applied_keys,
                                },
                            )));
                        }
                        continue;
                    }
                    let mut next_tokens = Vec::with_capacity(current_tokens.len());
                    for (prog, count) in std::mem::take(&mut current_tokens) {
                        if count > 0
                            && filter.is_none_or(|f| Self::token_program_matches_filter(&prog, f))
                        {
                            for def in definitions {
                                let materialized = def
                                    .materialize(&self.creature_vocabulary)
                                    .unwrap_or_else(|_| def.program().clone());
                                next_tokens.push((materialized, count));
                            }
                        } else if count > 0 {
                            next_tokens.push((prog, count));
                        }
                    }
                    current_tokens = next_tokens;
                }
                StaticReplacementAction::ReplaceTokensWithCopyOf { optional, .. } => {
                    if let Some(donor_prog) = donor_prog {
                        if *optional {
                            if allow_optional {
                                applied_keys.remove(&key);
                                return Ok(TokenCreationReplacementOutcome::OptionalReplace(
                                    Box::new(OptionalTokenReplacement {
                                        source: src,
                                        ability: id,
                                        filter,
                                        chooser: creator,
                                        definitions: Vec::new(),
                                        copy_donor_program: Some(donor_prog),
                                        current_tokens,
                                        applied_keys,
                                    }),
                                ));
                            }
                            continue;
                        }
                        let mut next_tokens = Vec::with_capacity(current_tokens.len());
                        for (prog, count) in std::mem::take(&mut current_tokens) {
                            if count > 0
                                && filter
                                    .is_none_or(|f| Self::token_program_matches_filter(&prog, f))
                            {
                                next_tokens.push((donor_prog.clone(), count));
                            } else if count > 0 {
                                next_tokens.push((prog, count));
                            }
                        }
                        current_tokens = next_tokens;
                    }
                }
                StaticReplacementAction::ReplaceWithBody { optional, body }
                    if !*optional && is_inline_replacement_body_supported(body) =>
                {
                    return Ok(TokenCreationReplacementOutcome::ReplacedByBody(Some(
                        Box::new(EventBodyReplacement {
                            source: src,
                            ability: id,
                            controller: ctrl,
                            affected_player: creator,
                            optional: false,
                            body: (**body).clone(),
                        }),
                    )));
                }
                _ => {}
            }
        }
    }

    /// Adjust or skip counter placement via active `ReplaceableEvent::PutCounters` rules.
    /// Returns `Ok(None)` if the placement is skipped/replaced, or `Ok(Some(adjusted))`.
    // Counter placement replacement requires evaluated state, recipient, counter kind/amount, event cause, and journal.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_put_counters_event_replacement(
        &mut self,
        evaluated: &EvaluatedCharacteristics,
        target_object: Option<ObjectId>,
        affected_player: SeatId,
        kind: CounterKind,
        base: &RulesInteger,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<Option<RulesInteger>, EffectError> {
        self.apply_put_counters_event_replacement_with_actor(
            evaluated,
            target_object,
            affected_player,
            None,
            kind,
            base,
            false,
            cause,
            append,
        )
    }

    /// Adjust or skip counter placement via active `ReplaceableEvent::PutCounters` rules,
    /// distinguishing modular triggered ability counter placement (CR 702.43a / 614.1a).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_put_counters_event_replacement_with_origin(
        &mut self,
        evaluated: &EvaluatedCharacteristics,
        target_object: Option<ObjectId>,
        affected_player: SeatId,
        kind: CounterKind,
        base: &RulesInteger,
        from_modular: bool,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<Option<RulesInteger>, EffectError> {
        self.apply_put_counters_event_replacement_with_actor(
            evaluated,
            target_object,
            affected_player,
            None,
            kind,
            base,
            from_modular,
            cause,
            append,
        )
    }

    /// Adjust or skip counter placement via active `ReplaceableEvent::PutCounters` rules,
    /// with an optional explicit `putting_actor` (the player putting the counters, distinct from
    /// `affected_player`, who is the recipient; CR 614.1a / Vorinclex ruling 2021-02-05).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply_put_counters_event_replacement_with_actor(
        &mut self,
        evaluated: &EvaluatedCharacteristics,
        target_object: Option<ObjectId>,
        affected_player: SeatId,
        explicit_actor: Option<SeatId>,
        kind: CounterKind,
        base: &RulesInteger,
        from_modular: bool,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<Option<RulesInteger>, EffectError> {
        if !base.is_positive() {
            return Ok(Some(0.into()));
        }
        let opponents = self.opponents_of(affected_player)?;
        let putting_actor = explicit_actor
            .or_else(|| match cause {
                EventCause::Instruction { entry, .. } => self
                    .window
                    .resolving()
                    .filter(|e| e.id() == entry)
                    .or_else(|| self.window.entries().iter().find(|e| e.id() == entry))
                    .map(|e| e.controller()),
                _ => None,
            })
            .unwrap_or(affected_player);
        let actor_opponents = self.opponents_of(putting_actor)?;
        let excluded_subtypes = BTreeSet::new();
        let mut amount = base.clone();
        let mut double_actor_count: usize = 0;
        let mut halve_count: usize = 0;
        let mut skip = false;
        let mut cap_per_turn: Option<(Option<ObjectId>, u8)> = None;
        let mut body_rep: Option<EventBodyReplacement> = None;

        let mut inspect = |src: Option<ObjectId>, ctrl: SeatId, ab: &StaticContinuousAbility| {
            if target_object.is_none()
                && matches!(
                    ab,
                    StaticContinuousAbility::Modifier {
                        rule: crate::characteristics::StaticModifierRule::DoubleActorPlacedCounters,
                        ..
                    }
                )
                && putting_actor == ctrl
            {
                double_actor_count += 1;
                return;
            }
            if target_object.is_none()
                && matches!(
                    ab,
                    StaticContinuousAbility::Modifier {
                        rule: crate::characteristics::StaticModifierRule::HalveOpponentCounters,
                        ..
                    }
                )
                && actor_opponents.contains(&ctrl)
            {
                halve_count += 1;
                return;
            }
            let StaticContinuousAbility::EventReplacement {
                id,
                event:
                    ReplaceableEvent::PutCounters {
                        selector,
                        players,
                        kind: req_kind,
                        modular_only,
                    },
                condition,
                action,
            } = ab
            else {
                return;
            };
            let key = (src, *id);
            if self.active_event_replacements.contains(&key) {
                return;
            }
            if *modular_only && !from_modular {
                return;
            }
            if req_kind.is_some_and(|req| req != kind) {
                return;
            }
            let target_ok = match target_object {
                Some(obj) => selector.is_some_and(|filter| {
                    evaluated.get(obj).is_some_and(|perm| {
                        self.matches_object_filter(
                            filter,
                            perm,
                            ctrl,
                            src,
                            &excluded_subtypes,
                            evaluated,
                        )
                    })
                }),
                None => players.is_some_and(|rel| match rel {
                    AffectedPlayers::One(ResolvingPlayer::Controller) => affected_player == ctrl,
                    AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer => {
                        opponents.contains(&ctrl)
                    }
                    AffectedPlayers::YourTeam => {
                        crate::variants::are_teammates(&self.seat_teams, ctrl, affected_player)
                    }
                    AffectedPlayers::StonedPlayers => self.is_player_stoned(affected_player),
                    AffectedPlayers::EachPlayer
                    | AffectedPlayers::One(_)
                    | AffectedPlayers::OpponentsOf(_)
                    | AffectedPlayers::EachPlayerExcept(_) => true,
                    AffectedPlayers::BoundSlot(_) => false,
                }),
            };
            if !target_ok {
                return;
            }
            let cond_ok = condition.as_deref().is_none_or(|cond| {
                self.eval_static_source_condition_at(
                    evaluated,
                    cond,
                    src,
                    ctrl,
                    Some(affected_player),
                )
            });
            if !cond_ok {
                return;
            }
            match action {
                StaticReplacementAction::Skip => {
                    skip = true;
                }
                StaticReplacementAction::ModifyAmount { add, multiply } => {
                    let add_val = if let crate::program::ValueExpr::Literal(v) = add.as_ref() {
                        v.clone()
                    } else {
                        let ctx = WorldEvalCtx {
                            active_player: self.window.active_player(),
                            step: self.current_step,
                            participants: self.window.participants(),
                            life: Some(&self.life),
                            combat: self.combat.as_ref(),
                            cards: self.window.cards(),
                            programs: &self.programs,
                            state: &self.characteristics,
                            objects: &evaluated.objects,
                            source: src.unwrap_or(ObjectId::SENTINEL),
                            controller: ctrl,
                            name_rules: &self.name_rules,
                            trigger_subject: target_object,
                            related_player: Some(affected_player),
                            defending_player: None,
                            mana: Some(&self.mana),
                        };
                        crate::characteristics::eval_world_value_expr(&ctx, add)
                    };
                    amount = amount.plus(&add_val).max(0.into());
                    if *multiply > 1 {
                        amount = amount.times(&i64::from(*multiply).into());
                    }
                }
                StaticReplacementAction::ReplaceWithBody { optional, body } => {
                    if !*optional
                        && body_rep.is_none()
                        && is_inline_replacement_body_supported(body)
                    {
                        body_rep = Some(EventBodyReplacement {
                            source: src,
                            ability: *id,
                            controller: ctrl,
                            affected_player,
                            optional: false,
                            body: (**body).clone(),
                        });
                    }
                }
                StaticReplacementAction::ReplaceTokensWith { .. }
                | StaticReplacementAction::ReplaceTokensWithCopyOf { .. }
                | StaticReplacementAction::RollExtraDieIgnoreLowest
                | StaticReplacementAction::RollExtraDieIgnoreHighest
                | StaticReplacementAction::RollExtraDieIgnoreChosen
                | StaticReplacementAction::PlaneswalkLookReorder { .. }
                | StaticReplacementAction::ExchangeDieResultWithSourceBaseStat
                | StaticReplacementAction::ModifyDieRollResult { .. }
                | StaticReplacementAction::RerollDieResult { .. }
                | StaticReplacementAction::RollMultipleDiceTakeTotal { .. }
                | StaticReplacementAction::EnterUnderRuleController
                | StaticReplacementAction::EnterThenSacrificeExcess { .. }
                | StaticReplacementAction::RemoveAllMarkedDamage
                | StaticReplacementAction::ExileAndPlayWithoutPaying
                | StaticReplacementAction::FlipTwoCoinsIgnoreOne
                | StaticReplacementAction::ForceCoinFlipWin { .. }
                | StaticReplacementAction::ExileTopInstead
                | StaticReplacementAction::SearchTopN(_)
                | StaticReplacementAction::ControlSearch
                | StaticReplacementAction::NoteStatOnZoneChange { .. }
                | StaticReplacementAction::ExileSearchedCards { .. }
                | StaticReplacementAction::InvertToLifeLoss { .. }
                | StaticReplacementAction::RemoveAllCountersInstead(_)
                | StaticReplacementAction::PutCountersInstead { .. } => {}
                StaticReplacementAction::CapPerTurn { max } => {
                    cap_per_turn = Some(match cap_per_turn {
                        Some((prev_src, prev_max)) if prev_max <= *max => (prev_src, prev_max),
                        _ => (src, *max),
                    });
                }
            }
        };

        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            if let Some(ctrl) = perm.controller {
                for ab in perm.active_battlefield_rules() {
                    inspect(Some(perm.object), ctrl, ab);
                }
            }
        }
        for active in &self.temporary_rules {
            if let Some(ab) = self.active_temporary_static(active, evaluated) {
                inspect(active.source_object, active.controller, ab);
            }
        }

        let resolved_body = body_rep.or_else(|| {
            self.find_event_body_replacement(
                evaluated,
                ReplacementEventKind::PutCounters {
                    object: target_object,
                    kind,
                },
                affected_player,
                &BTreeSet::new(),
            )
            .ok()
            .flatten()
            .filter(|rep| !rep.optional && is_inline_replacement_body_supported(&rep.body))
        });
        if let Some(rep) = resolved_body {
            self.execute_inline_replacement_body_with_amount(
                &rep,
                Some(base.clone()),
                cause,
                append,
            )?;
            return Ok(None);
        }
        for _ in 0..double_actor_count {
            amount = amount.plus(&amount);
        }
        for _ in 0..halve_count {
            amount = amount.nonnegative_half_rounded_down();
        }
        if skip || !amount.is_positive() {
            return Ok(None);
        }
        if let Some((cap_src, max)) = cap_per_turn {
            let max_int = RulesInteger::from(i64::from(max));
            if amount > max_int {
                amount = max_int;
            }
            if target_object.is_none() && amount.is_positive() {
                let id = self.next_temp_rule_id;
                self.next_temp_rule_id = self.next_temp_rule_id.saturating_add(1);
                let ability = StaticContinuousAbility::Restriction {
                    id: crate::characteristics::StaticAbilityId(1),
                    rule: crate::characteristics::StaticRestriction::PreventCounters {
                        selector: None,
                        players: Some(crate::program::PlayerRelation::Controller),
                        counter_kind: Some(kind),
                        prevent_removal: false,
                        max_counters: None,
                    },
                };
                let timestamp = self.characteristics.allocate_timestamp();
                self.temporary_rules.push(super::ActiveTemporaryRule {
                    id,
                    controller: affected_player,
                    source_object: cap_src,
                    source_damage: None,
                    source_entry: None,
                    rule: crate::program::TemporaryRuleKind::temporary_static(ability),
                    duration: crate::characteristics::ResolvedDuration::UntilEndOfTurn,
                    resolved_players: BTreeSet::new(),
                    resolved_objects: BTreeSet::new(),
                    target: None,
                    second_target: None,
                    consumed: false,
                    spell_cast_baselines: BTreeMap::new(),
                    chosen_card_name: None,
                    chosen_damage_sources: None,
                    timestamp,
                });
            }
        }
        Ok(Some(amount))
    }

    /// Count active battlefield and temporary `RollDice` replacement effects applying to
    /// `roller` for regular (`planar = false`) or planar (`planar = true`) dice (CR 706.6 / 901.9)
    /// without consuming one-shot temporary rules. Returns `(ignore_lowest, ignore_highest, ignore_chosen)`.
    pub fn count_roll_dice_replacements_for(
        &self,
        roller: SeatId,
        planar: bool,
    ) -> Result<(usize, usize, usize), EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let mut ignore_lowest = 0usize;
        let mut ignore_highest = 0usize;
        let mut ignore_chosen = 0usize;
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                let StaticContinuousAbility::EventReplacement {
                    event:
                        ReplaceableEvent::RollDice {
                            player,
                            planar: rule_planar,
                            ..
                        },
                    condition,
                    action,
                    ..
                } = ab
                else {
                    continue;
                };
                if *rule_planar != planar {
                    continue;
                }
                let player_ok = match player {
                    AffectedPlayers::One(ResolvingPlayer::Controller) => roller == ctrl,
                    AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer => {
                        roller != ctrl
                    }
                    AffectedPlayers::YourTeam => {
                        crate::variants::are_teammates(&self.seat_teams, ctrl, roller)
                    }
                    AffectedPlayers::StonedPlayers => self.is_player_stoned(roller),
                    AffectedPlayers::EachPlayer
                    | AffectedPlayers::One(_)
                    | AffectedPlayers::OpponentsOf(_)
                    | AffectedPlayers::EachPlayerExcept(_) => true,
                    AffectedPlayers::BoundSlot(_) => false,
                };
                if !player_ok {
                    continue;
                }
                if let Some(cond) = condition
                    && !self.eval_static_source_condition_at(
                        &evaluated,
                        cond,
                        Some(perm.object),
                        ctrl,
                        Some(roller),
                    )
                {
                    continue;
                }
                match action {
                    StaticReplacementAction::RollExtraDieIgnoreLowest => {
                        ignore_lowest = ignore_lowest.saturating_add(1);
                    }
                    StaticReplacementAction::RollExtraDieIgnoreHighest => {
                        ignore_highest = ignore_highest.saturating_add(1);
                    }
                    StaticReplacementAction::RollExtraDieIgnoreChosen => {
                        ignore_chosen = ignore_chosen.saturating_add(1);
                    }
                    _ => {}
                }
            }
        }
        Ok((ignore_lowest, ignore_highest, ignore_chosen))
    }

    /// Count active battlefield and temporary `RollDice` + `RollExtraDieIgnoreLowest` /
    /// `RollExtraDieIgnoreHighest` / `RollExtraDieIgnoreChosen` replacement effects applying
    /// to `roller` (CR 706.6 / 901.9), consuming any one-shot temporary rules that apply.
    pub(super) fn count_roll_dice_replacements(
        &mut self,
        evaluated: &EvaluatedCharacteristics,
        roller: SeatId,
        planar: bool,
    ) -> (usize, usize, usize) {
        let mut ignore_lowest = 0usize;
        let mut ignore_highest = 0usize;
        let mut ignore_chosen = 0usize;
        let matches_rule = |src: Option<ObjectId>,
                            ctrl: SeatId,
                            target_player: Option<SeatId>,
                            ab: &StaticContinuousAbility|
         -> Option<u8> {
            let StaticContinuousAbility::EventReplacement {
                event:
                    ReplaceableEvent::RollDice {
                        player,
                        planar: rule_planar,
                        ..
                    },
                condition,
                action,
                ..
            } = ab
            else {
                return None;
            };
            if *rule_planar != planar {
                return None;
            }
            let kind = match action {
                StaticReplacementAction::RollExtraDieIgnoreLowest => 0,
                StaticReplacementAction::RollExtraDieIgnoreHighest => 1,
                StaticReplacementAction::RollExtraDieIgnoreChosen => 2,
                _ => return None,
            };
            let player_ok = match player {
                AffectedPlayers::One(ResolvingPlayer::Controller) => roller == ctrl,
                AffectedPlayers::One(ResolvingPlayer::TargetPlayer) => {
                    target_player.is_none_or(|tp| roller == tp)
                }
                AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer => roller != ctrl,
                AffectedPlayers::YourTeam => {
                    crate::variants::are_teammates(&self.seat_teams, ctrl, roller)
                }
                AffectedPlayers::StonedPlayers => self.is_player_stoned(roller),
                AffectedPlayers::EachPlayer
                | AffectedPlayers::One(_)
                | AffectedPlayers::OpponentsOf(_)
                | AffectedPlayers::EachPlayerExcept(_) => true,
                AffectedPlayers::BoundSlot(_) => false,
            };
            if !player_ok {
                return None;
            }
            if let Some(cond) = condition
                && !self.eval_static_source_condition_at(evaluated, cond, src, ctrl, Some(roller))
            {
                return None;
            }
            Some(kind)
        };
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            if let Some(ctrl) = perm.controller {
                for ab in perm.active_battlefield_rules() {
                    if let Some(kind) = matches_rule(Some(perm.object), ctrl, None, ab) {
                        match kind {
                            0 => ignore_lowest = ignore_lowest.saturating_add(1),
                            1 => ignore_highest = ignore_highest.saturating_add(1),
                            _ => ignore_chosen = ignore_chosen.saturating_add(1),
                        }
                    }
                }
            }
        }
        let mut consumed_indices = Vec::new();
        for (idx, active) in self.temporary_rules.iter().enumerate() {
            let target_player = match active.target {
                Some(TargetRef::Player(p)) => Some(p),
                _ => None,
            };
            if let Some(ab) = self.active_temporary_static(active, evaluated)
                && let Some(kind) =
                    matches_rule(active.source_object, active.controller, target_player, ab)
            {
                match kind {
                    0 => ignore_lowest = ignore_lowest.saturating_add(1),
                    1 => ignore_highest = ignore_highest.saturating_add(1),
                    _ => ignore_chosen = ignore_chosen.saturating_add(1),
                }
                if matches!(
                    active.rule,
                    crate::program::TemporaryRuleKind::TemporaryStatic { one_shot: true, .. }
                ) {
                    consumed_indices.push(idx);
                }
            }
        }
        for idx in consumed_indices.into_iter().rev() {
            self.temporary_rules.remove(idx);
        }
        (ignore_lowest, ignore_highest, ignore_chosen)
    }

    /// Collect active battlefield and temporary `RollDice` + `RollMultipleDiceTakeTotal`
    /// replacement effects applying to `roller` for a regular die with `roll_sides` sides
    /// (Unstable: The Big Idea), consuming any one-shot temporary rules that apply.
    ///
    /// Returns `extra_dice`. Each matching replacement replaces one die roll with `count` dice
    /// (adding `count - 1` extra dice) and collapses the replaced die's group into its summed total.
    pub(super) fn consume_roll_multiple_dice_take_total(
        &mut self,
        evaluated: &EvaluatedCharacteristics,
        roller: SeatId,
        roll_sides: u16,
    ) -> usize {
        let mut extra_dice = 0usize;
        let matches_rule = |src: Option<ObjectId>,
                            ctrl: SeatId,
                            target_player: Option<SeatId>,
                            ab: &StaticContinuousAbility|
         -> Option<u8> {
            let StaticContinuousAbility::EventReplacement {
                event:
                    ReplaceableEvent::RollDice {
                        player,
                        planar: false,
                        sides,
                    },
                condition,
                action: StaticReplacementAction::RollMultipleDiceTakeTotal { count },
                ..
            } = ab
            else {
                return None;
            };
            if *count <= 1 {
                return None;
            }
            if sides.is_some_and(|s| u16::from(s) != roll_sides) {
                return None;
            }
            let player_ok = match player {
                AffectedPlayers::One(ResolvingPlayer::Controller) => roller == ctrl,
                AffectedPlayers::One(ResolvingPlayer::TargetPlayer) => {
                    target_player.is_none_or(|tp| roller == tp)
                }
                AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer => roller != ctrl,
                AffectedPlayers::YourTeam => {
                    crate::variants::are_teammates(&self.seat_teams, ctrl, roller)
                }
                AffectedPlayers::StonedPlayers => self.is_player_stoned(roller),
                AffectedPlayers::EachPlayer
                | AffectedPlayers::One(_)
                | AffectedPlayers::OpponentsOf(_)
                | AffectedPlayers::EachPlayerExcept(_) => true,
                AffectedPlayers::BoundSlot(_) => false,
            };
            if !player_ok {
                return None;
            }
            if let Some(cond) = condition
                && !self.eval_static_source_condition_at(evaluated, cond, src, ctrl, Some(roller))
            {
                return None;
            }
            Some(*count)
        };
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            if let Some(ctrl) = perm.controller {
                for ab in perm.active_battlefield_rules() {
                    if let Some(count) = matches_rule(Some(perm.object), ctrl, None, ab) {
                        extra_dice = extra_dice.saturating_add(usize::from(count - 1));
                    }
                }
            }
        }
        let mut consumed_indices = Vec::new();
        for (idx, active) in self.temporary_rules.iter().enumerate() {
            let target_player = match active.target {
                Some(TargetRef::Player(p)) => Some(p),
                _ => None,
            };
            if let Some(ab) = self.active_temporary_static(active, evaluated)
                && let Some(count) =
                    matches_rule(active.source_object, active.controller, target_player, ab)
            {
                extra_dice = extra_dice.saturating_add(usize::from(count - 1));
                if matches!(
                    active.rule,
                    crate::program::TemporaryRuleKind::TemporaryStatic { one_shot: true, .. }
                ) {
                    consumed_indices.push(idx);
                }
            }
        }
        for idx in consumed_indices.into_iter().rev() {
            self.temporary_rules.remove(idx);
        }
        extra_dice
    }

    /// Collect all active battlefield and temporary `RollDice` + `RerollDieResult` static
    /// abilities applying to `roller` for a regular die with `roll_sides` sides (CR 706.5 /
    /// Unstable: Clam-I-Am) in deterministic order.
    ///
    /// Returns `(ability_id, source_id, reroller_seat, trigger_result, optional)`.
    pub(super) fn collect_die_roll_result_rerolls(
        &self,
        evaluated: &EvaluatedCharacteristics,
        roller: SeatId,
        roll_sides: u16,
    ) -> Vec<(
        crate::characteristics::StaticAbilityId,
        ObjectId,
        SeatId,
        u8,
        bool,
    )> {
        let mut out = Vec::new();
        let mut check_rule = |src: ObjectId,
                              ctrl: SeatId,
                              target_player: Option<SeatId>,
                              ab: &StaticContinuousAbility| {
            let StaticContinuousAbility::EventReplacement {
                id,
                event:
                    ReplaceableEvent::RollDice {
                        player,
                        planar: false,
                        ..
                    },
                condition,
                action:
                    StaticReplacementAction::RerollDieResult {
                        reroller,
                        result,
                        sides,
                        optional,
                    },
            } = ab
            else {
                return;
            };
            if u16::from(*sides) != roll_sides {
                return;
            }
            let player_ok = match player {
                AffectedPlayers::One(ResolvingPlayer::Controller) => roller == ctrl,
                AffectedPlayers::One(ResolvingPlayer::TargetPlayer) => {
                    target_player.is_none_or(|tp| roller == tp)
                }
                AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer => roller != ctrl,
                AffectedPlayers::YourTeam => {
                    crate::variants::are_teammates(&self.seat_teams, ctrl, roller)
                }
                AffectedPlayers::StonedPlayers => self.is_player_stoned(roller),
                AffectedPlayers::EachPlayer
                | AffectedPlayers::One(_)
                | AffectedPlayers::OpponentsOf(_)
                | AffectedPlayers::EachPlayerExcept(_) => true,
                AffectedPlayers::BoundSlot(_) => false,
            };
            if !player_ok {
                return;
            }
            if let Some(cond) = condition
                && !self.eval_static_source_condition_at(
                    evaluated,
                    cond,
                    (src != ObjectId::SENTINEL).then_some(src),
                    ctrl,
                    Some(roller),
                )
            {
                return;
            }
            let reroller_seat = match reroller {
                AffectedPlayers::One(ResolvingPlayer::Controller) => ctrl,
                AffectedPlayers::One(ResolvingPlayer::TargetPlayer) => {
                    target_player.unwrap_or(roller)
                }
                _ => roller,
            };
            out.push((*id, src, reroller_seat, *result, *optional));
        };
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            if let Some(ctrl) = perm.controller {
                for ab in perm.active_battlefield_rules() {
                    check_rule(perm.object, ctrl, None, ab);
                }
            }
        }
        for active in &self.temporary_rules {
            let target_player = match active.target {
                Some(TargetRef::Player(p)) => Some(p),
                _ => None,
            };
            if let Some(ab) = self.active_temporary_static(active, evaluated) {
                check_rule(
                    active.source_object.unwrap_or(ObjectId::SENTINEL),
                    active.controller,
                    target_player,
                    ab,
                );
            }
        }
        out
    }

    /// Inspect active battlefield and temporary `FlipCoin` replacement effects applying to
    /// `flipper` (CR 705.1 / 614.1a): returns `(thumb_count, force_win)` where `thumb_count`
    /// is the number of active `FlipTwoCoinsIgnoreOne` effects and `force_win` is true when
    /// an active `ForceCoinFlipWin` applies to this flip event.
    pub(super) fn count_coin_flip_replacements(
        &self,
        evaluated: &EvaluatedCharacteristics,
        flipper: SeatId,
    ) -> (usize, bool) {
        let already_flipped_this_turn = self
            .characteristics
            .coin_flips_this_turn
            .get(&flipper)
            .copied()
            .unwrap_or(0)
            > 0;
        let mut thumb_count = 0usize;
        let mut force_win = false;
        let check_rule = |src: Option<ObjectId>,
                          ctrl: SeatId,
                          target_player: Option<SeatId>,
                          ab: &StaticContinuousAbility,
                          thumb_count: &mut usize,
                          force_win: &mut bool| {
            let StaticContinuousAbility::EventReplacement {
                event: ReplaceableEvent::FlipCoin { player },
                condition,
                action,
                ..
            } = ab
            else {
                return;
            };
            let player_ok = match player {
                AffectedPlayers::One(ResolvingPlayer::Controller) => flipper == ctrl,
                AffectedPlayers::One(ResolvingPlayer::TargetPlayer) => {
                    target_player.is_none_or(|tp| flipper == tp)
                }
                AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer => flipper != ctrl,
                AffectedPlayers::YourTeam => {
                    crate::variants::are_teammates(&self.seat_teams, ctrl, flipper)
                }
                AffectedPlayers::StonedPlayers => self.is_player_stoned(flipper),
                AffectedPlayers::EachPlayer
                | AffectedPlayers::One(_)
                | AffectedPlayers::OpponentsOf(_)
                | AffectedPlayers::EachPlayerExcept(_) => true,
                AffectedPlayers::BoundSlot(_) => false,
            };
            if !player_ok {
                return;
            }
            if let Some(cond) = condition
                && !self.eval_static_source_condition_at(evaluated, cond, src, ctrl, Some(flipper))
            {
                return;
            }
            match action {
                StaticReplacementAction::FlipTwoCoinsIgnoreOne => {
                    *thumb_count = thumb_count.saturating_add(1);
                }
                StaticReplacementAction::ForceCoinFlipWin { first_each_turn }
                    if !*first_each_turn || !already_flipped_this_turn =>
                {
                    *force_win = true;
                }
                _ => {}
            }
        };
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            if let Some(ctrl) = perm.controller {
                for ab in perm.active_battlefield_rules() {
                    check_rule(
                        Some(perm.object),
                        ctrl,
                        None,
                        ab,
                        &mut thumb_count,
                        &mut force_win,
                    );
                }
            }
        }
        for active in &self.temporary_rules {
            let target_player = match active.target {
                Some(TargetRef::Player(p)) => Some(p),
                _ => None,
            };
            if let Some(ab) = self.active_temporary_static(active, evaluated) {
                check_rule(
                    active.source_object,
                    active.controller,
                    target_player,
                    ab,
                    &mut thumb_count,
                    &mut force_win,
                );
            }
        }
        (thumb_count, force_win)
    }

    fn value_expr_is_source_in_graveyard(expr: &crate::program::ValueExpr) -> bool {
        matches!(
            expr,
            crate::program::ValueExpr::SourceState(crate::program::SourceStateExpr::InZone(
                crate::program::SourceZoneKind::Graveyard
            ))
        )
    }

    fn condition_mentions_source_in_graveyard(cond: &crate::toolbox::ConditionExpr) -> bool {
        match cond {
            crate::toolbox::ConditionExpr::Compare { left, right, .. } => {
                Self::value_expr_is_source_in_graveyard(left)
                    || Self::value_expr_is_source_in_graveyard(right)
            }
            crate::toolbox::ConditionExpr::Resolution(rc) => {
                Self::value_expr_is_source_in_graveyard(&rc.left)
                    || Self::value_expr_is_source_in_graveyard(&rc.right)
            }
            crate::toolbox::ConditionExpr::And(items)
            | crate::toolbox::ConditionExpr::Or(items) => items
                .iter()
                .any(Self::condition_mentions_source_in_graveyard),
            _ => false,
        }
    }

    /// Find an active `ReplaceableEvent::Learn` replacement for `player` (CR 701.46 / 614.1a),
    /// scanning both battlefield permanents and graveyard cards whose static condition explicitly
    /// requires the card to be in a graveyard (CR 113.6m, e.g. Retriever Phoenix).
    pub(super) fn find_learn_replacement(
        &self,
        evaluated: &EvaluatedCharacteristics,
        player: SeatId,
    ) -> Result<Option<EventBodyReplacement>, EffectError> {
        let opponents = self.opponents_of(player)?;
        let relation_applies = |rel: AffectedPlayers, ctrl: SeatId| match rel {
            AffectedPlayers::One(ResolvingPlayer::Controller) => player == ctrl,
            AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer => {
                opponents.contains(&ctrl)
            }
            AffectedPlayers::YourTeam => {
                crate::variants::are_teammates(&self.seat_teams, ctrl, player)
            }
            AffectedPlayers::StonedPlayers => self.is_player_stoned(player),
            AffectedPlayers::EachPlayer
            | AffectedPlayers::One(_)
            | AffectedPlayers::OpponentsOf(_)
            | AffectedPlayers::EachPlayerExcept(_) => true,
            AffectedPlayers::BoundSlot(_) => false,
        };
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                if let StaticContinuousAbility::EventReplacement {
                    id,
                    event: ReplaceableEvent::Learn { player: rel },
                    condition,
                    action: StaticReplacementAction::ReplaceWithBody { optional, body },
                } = ab
                {
                    let key = (Some(perm.object), *id);
                    if self.active_event_replacements.contains(&key)
                        || !relation_applies(*rel, ctrl)
                    {
                        continue;
                    }
                    let cond_ok = condition.as_deref().is_none_or(|cond| {
                        self.eval_static_source_condition_at(
                            evaluated,
                            cond,
                            Some(perm.object),
                            ctrl,
                            Some(player),
                        )
                    });
                    if cond_ok {
                        return Ok(Some(EventBodyReplacement {
                            source: Some(perm.object),
                            ability: *id,
                            controller: ctrl,
                            affected_player: player,
                            optional: *optional,
                            body: (**body).clone(),
                        }));
                    }
                }
            }
        }
        for card in evaluated.objects.values() {
            let ObjectZone::Graveyard(owner) = card.zone else {
                continue;
            };
            for ab in card
                .printed_text
                .continuous
                .iter()
                .chain(&card.printed_text.additional_battlefield_abilities)
            {
                if let StaticContinuousAbility::EventReplacement {
                    id,
                    event: ReplaceableEvent::Learn { player: rel },
                    condition,
                    action: StaticReplacementAction::ReplaceWithBody { optional, body },
                } = ab
                {
                    let Some(cond) = condition
                        .as_deref()
                        .or_else(|| card.printed_text.static_conditions.get(id))
                    else {
                        continue;
                    };
                    if !Self::condition_mentions_source_in_graveyard(cond) {
                        continue;
                    }
                    let key = (Some(card.object), *id);
                    if self.active_event_replacements.contains(&key)
                        || !relation_applies(*rel, owner)
                    {
                        continue;
                    }
                    if self.eval_static_source_condition_at(
                        evaluated,
                        cond,
                        Some(card.object),
                        owner,
                        Some(player),
                    ) {
                        return Ok(Some(EventBodyReplacement {
                            source: Some(card.object),
                            ability: *id,
                            controller: owner,
                            affected_player: player,
                            optional: *optional,
                            body: (**body).clone(),
                        }));
                    }
                }
            }
        }
        Ok(None)
    }

    /// Find an active `ReplaceableEvent::LifeToZeroOrLess` replacement for `player`
    /// (CR 614.1a / 119.8, e.g. Enduring Angel).
    pub(super) fn find_life_to_zero_replacement(
        &self,
        evaluated: &EvaluatedCharacteristics,
        player: SeatId,
        declined: &BTreeSet<(Option<ObjectId>, StaticAbilityId)>,
    ) -> Result<Option<EventBodyReplacement>, EffectError> {
        let opponents = self.opponents_of(player)?;
        let relation_applies = |rel: AffectedPlayers, ctrl: SeatId| match rel {
            AffectedPlayers::One(ResolvingPlayer::Controller) => player == ctrl,
            AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer => {
                opponents.contains(&ctrl)
            }
            AffectedPlayers::YourTeam => {
                crate::variants::are_teammates(&self.seat_teams, ctrl, player)
            }
            AffectedPlayers::StonedPlayers => self.is_player_stoned(player),
            AffectedPlayers::EachPlayer
            | AffectedPlayers::One(_)
            | AffectedPlayers::OpponentsOf(_)
            | AffectedPlayers::EachPlayerExcept(_) => true,
            AffectedPlayers::BoundSlot(_) => false,
        };
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                if let StaticContinuousAbility::EventReplacement {
                    id,
                    event: ReplaceableEvent::LifeToZeroOrLess { player: rel },
                    condition,
                    action: StaticReplacementAction::ReplaceWithBody { optional, body },
                } = ab
                {
                    let key = (Some(perm.object), *id);
                    if self.active_event_replacements.contains(&key)
                        || declined.contains(&key)
                        || !relation_applies(*rel, ctrl)
                    {
                        continue;
                    }
                    let cond_ok = condition.as_deref().is_none_or(|cond| {
                        self.eval_static_source_condition_at(
                            evaluated,
                            cond,
                            Some(perm.object),
                            ctrl,
                            Some(player),
                        )
                    });
                    if cond_ok {
                        return Ok(Some(EventBodyReplacement {
                            source: Some(perm.object),
                            ability: *id,
                            controller: ctrl,
                            affected_player: player,
                            optional: *optional,
                            body: (**body).clone(),
                        }));
                    }
                }
            }
        }
        for active in &self.temporary_rules {
            let Some(ab) = self.active_temporary_static(active, evaluated) else {
                continue;
            };
            if let StaticContinuousAbility::EventReplacement {
                id,
                event: ReplaceableEvent::LifeToZeroOrLess { player: rel },
                condition,
                action: StaticReplacementAction::ReplaceWithBody { optional, body },
            } = ab
            {
                let key = (active.source_object, *id);
                if self.active_event_replacements.contains(&key)
                    || declined.contains(&key)
                    || !relation_applies(*rel, active.controller)
                {
                    continue;
                }
                let cond_ok = condition.as_deref().is_none_or(|cond| {
                    self.eval_static_source_condition_at(
                        evaluated,
                        cond,
                        active.source_object,
                        active.controller,
                        Some(player),
                    )
                });
                if cond_ok {
                    return Ok(Some(EventBodyReplacement {
                        source: active.source_object,
                        ability: *id,
                        controller: active.controller,
                        affected_player: player,
                        optional: *optional,
                        body: (**body).clone(),
                    }));
                }
            }
        }
        Ok(None)
    }

    /// Collect all active battlefield `ModifyDieRollResult` static abilities applying to `roller`
    /// in deterministic `ObjectId` order (CR 706.5).
    pub(super) fn collect_die_roll_result_modifiers(
        &mut self,
        evaluated: &EvaluatedCharacteristics,
        roller: SeatId,
    ) -> Vec<(
        ObjectId,
        crate::characteristics::DieRollModifyCost,
        u8,
        bool,
        bool,
    )> {
        let mut out = Vec::new();
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                let StaticContinuousAbility::EventReplacement {
                    event:
                        ReplaceableEvent::RollDice {
                            player,
                            planar: false,
                            ..
                        },
                    condition,
                    action:
                        StaticReplacementAction::ModifyDieRollResult {
                            cost,
                            delta,
                            once_each_turn,
                            reroll,
                        },
                    ..
                } = ab
                else {
                    continue;
                };
                let player_ok = match player {
                    AffectedPlayers::One(ResolvingPlayer::Controller) => roller == ctrl,
                    AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer => {
                        roller != ctrl
                    }
                    AffectedPlayers::YourTeam => {
                        crate::variants::are_teammates(&self.seat_teams, ctrl, roller)
                    }
                    AffectedPlayers::StonedPlayers => self.is_player_stoned(roller),
                    AffectedPlayers::EachPlayer
                    | AffectedPlayers::One(_)
                    | AffectedPlayers::OpponentsOf(_)
                    | AffectedPlayers::EachPlayerExcept(_) => true,
                    AffectedPlayers::BoundSlot(_) => false,
                };
                if !player_ok {
                    continue;
                }
                if let Some(cond) = condition
                    && !self.eval_static_source_condition_at(
                        evaluated,
                        cond,
                        Some(perm.object),
                        ctrl,
                        Some(roller),
                    )
                {
                    continue;
                }
                out.push((perm.object, cost.clone(), *delta, *once_each_turn, *reroll));
            }
        }
        out
    }

    /// Collect active battlefield `RollDice` + `ExchangeDieResultWithSourceBaseStat`
    /// replacement sources applying to `roller` for a regular die with `roll_sides` sides
    /// (CR 706.6 / 613.4b, e.g. Vedalken Squirrel-Whacker).
    pub(super) fn collect_die_roll_base_stat_exchanges(
        &self,
        evaluated: &EvaluatedCharacteristics,
        roller: SeatId,
        roll_sides: u16,
    ) -> Vec<ObjectId> {
        let mut out = Vec::new();
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                let StaticContinuousAbility::EventReplacement {
                    event:
                        ReplaceableEvent::RollDice {
                            player,
                            planar: false,
                            sides,
                        },
                    condition,
                    action: StaticReplacementAction::ExchangeDieResultWithSourceBaseStat,
                    ..
                } = ab
                else {
                    continue;
                };
                if sides.is_some_and(|req| u16::from(req) != roll_sides) {
                    continue;
                }
                let player_ok = match player {
                    AffectedPlayers::One(ResolvingPlayer::Controller) => roller == ctrl,
                    AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer => {
                        roller != ctrl
                    }
                    AffectedPlayers::YourTeam => {
                        crate::variants::are_teammates(&self.seat_teams, ctrl, roller)
                    }
                    AffectedPlayers::StonedPlayers => self.is_player_stoned(roller),
                    AffectedPlayers::EachPlayer
                    | AffectedPlayers::One(_)
                    | AffectedPlayers::OpponentsOf(_)
                    | AffectedPlayers::EachPlayerExcept(_) => true,
                    AffectedPlayers::BoundSlot(_) => false,
                };
                if !player_ok {
                    continue;
                }
                if let Some(cond) = condition
                    && !self.eval_static_source_condition_at(
                        evaluated,
                        cond,
                        Some(perm.object),
                        ctrl,
                        Some(roller),
                    )
                {
                    continue;
                }
                out.push(perm.object);
            }
        }
        out
    }

    /// Collect active battlefield `Planeswalk` + `PlaneswalkLookReorder` replacement effects
    /// applying to `actor` (CR 901.9 / 614.1a, e.g. Susan Foreman).
    pub(super) fn find_planeswalk_look_reorder_replacements(
        &self,
        evaluated: &EvaluatedCharacteristics,
        actor: SeatId,
    ) -> Vec<(ObjectId, u8, u8)> {
        let mut out = Vec::new();
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm.active_battlefield_rules() {
                let StaticContinuousAbility::EventReplacement {
                    event: ReplaceableEvent::Planeswalk { player },
                    condition,
                    action: StaticReplacementAction::PlaneswalkLookReorder { look, bottom },
                    ..
                } = ab
                else {
                    continue;
                };
                let player_ok = match player {
                    AffectedPlayers::One(ResolvingPlayer::Controller) => actor == ctrl,
                    AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer => {
                        actor != ctrl
                    }
                    AffectedPlayers::YourTeam => {
                        crate::variants::are_teammates(&self.seat_teams, ctrl, actor)
                    }
                    AffectedPlayers::StonedPlayers => self.is_player_stoned(actor),
                    AffectedPlayers::EachPlayer
                    | AffectedPlayers::One(_)
                    | AffectedPlayers::OpponentsOf(_)
                    | AffectedPlayers::EachPlayerExcept(_) => true,
                    AffectedPlayers::BoundSlot(_) => false,
                };
                if !player_ok {
                    continue;
                }
                if let Some(cond) = condition
                    && !self.eval_static_source_condition_at(
                        evaluated,
                        cond,
                        Some(perm.object),
                        ctrl,
                        Some(actor),
                    )
                {
                    continue;
                }
                out.push((perm.object, *look, *bottom));
            }
        }
        out
    }

    /// Evaluate active `ReplaceableEvent::CopySpell` replacements (CR 614.1 / 707.10, e.g. Twinning Staff).
    /// When `base_copies == 0`, returns `0` without applying any bonus.
    pub(super) fn copy_spell_count(
        &self,
        copier: SeatId,
        base_copies: usize,
    ) -> Result<usize, EffectError> {
        if base_copies == 0 {
            return Ok(0);
        }
        let evaluated = self.evaluated_characteristics()?;
        let mut total = base_copies;
        let mut skipped = false;
        let mut check_rule =
            |ctrl: SeatId,
             src_obj: Option<ObjectId>,
             ab: &crate::characteristics::StaticContinuousAbility| {
                let crate::characteristics::StaticContinuousAbility::EventReplacement {
                    event: crate::characteristics::ReplaceableEvent::CopySpell { player: rel },
                    condition,
                    action,
                    ..
                } = ab
                else {
                    return;
                };
                if let Some(cond) = condition
                    && !self.eval_static_source_condition_at(&evaluated, cond, src_obj, ctrl, None)
                {
                    return;
                }
                let applies = match rel {
                    crate::program::AffectedPlayers::BoundSlot(_) => false,
                    crate::program::AffectedPlayers::One(
                        crate::program::ResolvingPlayer::Controller,
                    ) => copier == ctrl,
                    crate::program::AffectedPlayers::EachOpponent
                    | crate::program::AffectedPlayers::EachOtherPlayer => copier != ctrl,
                    crate::program::AffectedPlayers::YourTeam => {
                        crate::variants::are_teammates(&self.seat_teams, ctrl, copier)
                    }
                    crate::program::AffectedPlayers::StonedPlayers => self.is_player_stoned(copier),
                    crate::program::AffectedPlayers::EachPlayer
                    | crate::program::AffectedPlayers::One(_)
                    | crate::program::AffectedPlayers::OpponentsOf(_)
                    | crate::program::AffectedPlayers::EachPlayerExcept(_) => true,
                };
                if !applies {
                    return;
                }
                match action {
                    crate::characteristics::StaticReplacementAction::Skip => {
                        skipped = true;
                    }
                    crate::characteristics::StaticReplacementAction::ModifyAmount {
                        add,
                        multiply,
                    } => {
                        if let crate::program::ValueExpr::Literal(v) = add.as_ref()
                            && let Some(u) = v.to_usize()
                        {
                            total = total.saturating_add(u);
                        }
                        if *multiply > 1 {
                            total = total.saturating_mul(usize::from(*multiply));
                        }
                    }
                    _ => {}
                }
            };
        for perm in evaluated
            .objects
            .values()
            .filter(|v| v.zone == ObjectZone::Battlefield)
        {
            let Some(ctrl) = perm.controller else {
                continue;
            };
            for ab in perm
                .printed_text
                .continuous
                .iter()
                .chain(&perm.printed_text.additional_battlefield_abilities)
            {
                let ab_active = perm.abilities.continuous == Some(ab.id())
                    || perm
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ab.id());
                if ab_active {
                    check_rule(ctrl, Some(perm.object), ab);
                }
            }
        }
        for emblem in self.emblems() {
            if let crate::emblem::EmblemDefinition::Authored { continuous, .. } = &emblem.definition
            {
                for ab in continuous {
                    check_rule(emblem.controller, None, ab);
                }
            }
        }
        for active in &self.temporary_rules {
            if active.consumed {
                continue;
            }
            if let Some(ab) = self.active_temporary_static(active, &evaluated) {
                check_rule(active.controller, active.source_object, ab);
            }
        }
        Ok(if skipped { 0 } else { total.min(64) })
    }

    /// Check active `ReplaceableEvent::CounterSpell` replacements with
    /// `StaticReplacementAction::ExileAndPlayWithoutPaying` (CR 614.1a / 701.5, e.g. Guile).
    /// Returns the controller who should receive free play permission on the exiled spell card.
    pub(super) fn counter_spell_exile_play_controller(
        &self,
        countering_controller: SeatId,
    ) -> Result<Option<SeatId>, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let mut matched: Option<SeatId> = None;
        let mut inspect = |src: Option<ObjectId>, ctrl: SeatId, ab: &StaticContinuousAbility| {
            if matched.is_some() {
                return;
            }
            let StaticContinuousAbility::EventReplacement {
                event: ReplaceableEvent::CounterSpell { source_controller },
                condition,
                action: StaticReplacementAction::ExileAndPlayWithoutPaying,
                ..
            } = ab
            else {
                return;
            };
            let player_ok = match *source_controller {
                AffectedPlayers::One(ResolvingPlayer::Controller) => countering_controller == ctrl,
                AffectedPlayers::EachOpponent => countering_controller != ctrl,
                AffectedPlayers::EachPlayer => true,
                _ => false,
            };
            if !player_ok {
                return;
            }
            let cond_ok = condition.as_deref().is_none_or(|cond| {
                self.eval_static_source_condition_at(
                    &evaluated,
                    cond,
                    src,
                    ctrl,
                    Some(countering_controller),
                )
            });
            if cond_ok {
                matched = Some(ctrl);
            }
        };
        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            if let Some(ctrl) = perm.controller {
                for ab in perm.active_battlefield_rules() {
                    inspect(Some(perm.object), ctrl, ab);
                }
            }
        }
        for active in &self.temporary_rules {
            if let Some(ab) = self.active_temporary_static(active, &evaluated) {
                inspect(active.source_object, active.controller, ab);
            }
        }
        Ok(matched)
    }

    /// Grant `player` permission to play exiled `object` without paying its mana cost.
    pub(super) fn grant_exiled_free_play(&mut self, player: SeatId, object: ObjectId) {
        self.grant_card_play_permission(CardPlayPermission {
            zone: CardPlayZone::Exile,
            object,
            player,
            duration: CardPlayDuration::WhileInZone,
            any_color: false,
            any_type: false,
            free: true,
            cast_only: false,
            one_shot_group: None,
            alt_cost: None,
            exile_if_would_go_to_graveyard: false,
            cost_reduction: None,
        });
        self.free_exiled_cards.insert((object, player));
    }

    /// Check active `ReplaceableEvent::Untap` replacements for `object`.
    /// Returns `Ok(true)` if the untap was replaced/skipped.
    pub(super) fn try_replace_untap_event(
        &mut self,
        evaluated: &EvaluatedCharacteristics,
        object: ObjectId,
        controller: SeatId,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<bool, EffectError> {
        let excluded_subtypes = BTreeSet::new();
        let mut skip = false;
        let mut remove_counter_kind: Option<CounterKind> = None;
        let mut put_counters: Option<(CounterKind, std::num::NonZeroU8)> = None;
        let mut body_rep: Option<EventBodyReplacement> = None;

        let mut inspect = |src: Option<ObjectId>, ctrl: SeatId, ab: &StaticContinuousAbility| {
            let StaticContinuousAbility::EventReplacement {
                id,
                event:
                    ReplaceableEvent::Untap {
                        filter,
                        during_controllers_untap_step,
                    },
                condition,
                action,
            } = ab
            else {
                return;
            };
            if *during_controllers_untap_step {
                return;
            }
            let key = (src, *id);
            if self.active_event_replacements.contains(&key) {
                return;
            }
            let obj_ok = evaluated.get(object).is_some_and(|perm| {
                self.matches_object_filter(*filter, perm, ctrl, src, &excluded_subtypes, evaluated)
            });
            if !obj_ok {
                return;
            }
            let cond_ok = condition.as_deref().is_none_or(|cond| {
                self.eval_static_source_condition_at(evaluated, cond, src, ctrl, Some(controller))
            });
            if !cond_ok {
                return;
            }
            match action {
                StaticReplacementAction::Skip => {
                    skip = true;
                }
                StaticReplacementAction::ReplaceWithBody { optional, body } => {
                    if !*optional
                        && body_rep.is_none()
                        && is_inline_replacement_body_supported(body)
                    {
                        body_rep = Some(EventBodyReplacement {
                            source: src,
                            ability: *id,
                            controller: ctrl,
                            affected_player: controller,
                            optional: false,
                            body: (**body).clone(),
                        });
                    }
                }
                StaticReplacementAction::ModifyAmount { .. }
                | StaticReplacementAction::ReplaceTokensWith { .. }
                | StaticReplacementAction::ReplaceTokensWithCopyOf { .. }
                | StaticReplacementAction::RollExtraDieIgnoreLowest
                | StaticReplacementAction::RollExtraDieIgnoreHighest
                | StaticReplacementAction::RollExtraDieIgnoreChosen
                | StaticReplacementAction::PlaneswalkLookReorder { .. }
                | StaticReplacementAction::ExchangeDieResultWithSourceBaseStat
                | StaticReplacementAction::ModifyDieRollResult { .. }
                | StaticReplacementAction::RerollDieResult { .. }
                | StaticReplacementAction::RollMultipleDiceTakeTotal { .. }
                | StaticReplacementAction::EnterUnderRuleController
                | StaticReplacementAction::EnterThenSacrificeExcess { .. }
                | StaticReplacementAction::RemoveAllMarkedDamage
                | StaticReplacementAction::ExileAndPlayWithoutPaying
                | StaticReplacementAction::FlipTwoCoinsIgnoreOne
                | StaticReplacementAction::ForceCoinFlipWin { .. }
                | StaticReplacementAction::CapPerTurn { .. }
                | StaticReplacementAction::ExileTopInstead
                | StaticReplacementAction::SearchTopN(_)
                | StaticReplacementAction::ControlSearch
                | StaticReplacementAction::NoteStatOnZoneChange { .. }
                | StaticReplacementAction::ExileSearchedCards { .. }
                | StaticReplacementAction::InvertToLifeLoss { .. } => {}
                StaticReplacementAction::RemoveAllCountersInstead(kind) => {
                    if remove_counter_kind.is_none()
                        && self.counters_of_kind(object, *kind).is_positive()
                    {
                        remove_counter_kind = Some(*kind);
                    }
                }
                StaticReplacementAction::PutCountersInstead { kind, count } => {
                    if put_counters.is_none() {
                        put_counters = Some((*kind, *count));
                    }
                }
            }
        };

        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            if let Some(ctrl) = perm.controller {
                for ab in perm.active_battlefield_rules() {
                    inspect(Some(perm.object), ctrl, ab);
                }
            }
        }
        for active in &self.temporary_rules {
            if let Some(ab) = self.active_temporary_static(active, evaluated) {
                inspect(active.source_object, active.controller, ab);
            }
        }

        let resolved_body = body_rep.or_else(|| {
            self.find_event_body_replacement(
                evaluated,
                ReplacementEventKind::Untap(object),
                controller,
                &BTreeSet::new(),
            )
            .ok()
            .flatten()
            .filter(|rep| !rep.optional && is_inline_replacement_body_supported(&rep.body))
        });
        if let Some(rep) = resolved_body {
            self.execute_inline_replacement_body(&rep, cause, append)?;
            return Ok(true);
        }
        if let Some(kind) = remove_counter_kind {
            if !self.permanent_counter_removal_prevented(evaluated, object, kind)
                && let Some(occ) = self.remove_all_counters_of_kind(object, kind)
            {
                let before = self.rules_snapshot(None)?;
                self.emit_from(cause, &before, None, append, |_, _, _| Ok(vec![occ]))?;
            }
            return Ok(true);
        }
        if let Some((kind, count)) = put_counters {
            self.place_divided_counters(
                kind,
                vec![(object, RulesInteger::from(i64::from(count.get())))],
                cause,
                append,
            )?;
            return Ok(true);
        }
        Ok(skip)
    }

    /// Evaluate active `ReplaceableEvent::VillainousChoice` + `ModifyAmount` replacements
    /// for `chooser` (CR 701.55 / 614.1a, e.g. The Valeyard).
    pub(super) fn apply_villainous_choice_replacements(
        &self,
        chooser: SeatId,
        base_count: u8,
    ) -> Result<u8, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let mut total_add: u16 = 0;
        let mut total_mul: u16 = 1;

        let mut inspect = |src: Option<ObjectId>, ctrl: SeatId, ab: &StaticContinuousAbility| {
            let StaticContinuousAbility::EventReplacement {
                event: ReplaceableEvent::VillainousChoice { player },
                condition,
                action: StaticReplacementAction::ModifyAmount { add, multiply },
                ..
            } = ab
            else {
                return;
            };
            let player_ok = match player {
                AffectedPlayers::One(ResolvingPlayer::Controller) => chooser == ctrl,
                AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer => chooser != ctrl,
                AffectedPlayers::YourTeam => {
                    crate::variants::are_teammates(&self.seat_teams, ctrl, chooser)
                }
                AffectedPlayers::StonedPlayers => self.is_player_stoned(chooser),
                AffectedPlayers::EachPlayer
                | AffectedPlayers::One(_)
                | AffectedPlayers::OpponentsOf(_)
                | AffectedPlayers::EachPlayerExcept(_) => true,
                AffectedPlayers::BoundSlot(_) => false,
            };
            if !player_ok {
                return;
            }
            let cond_ok = condition.as_deref().is_none_or(|cond| {
                self.eval_static_source_condition_at(&evaluated, cond, src, ctrl, Some(chooser))
            });
            if !cond_ok {
                return;
            }
            total_mul = total_mul.saturating_mul(u16::from((*multiply).max(1)));
            let add_val = if let crate::program::ValueExpr::Literal(v) = add.as_ref() {
                v.clone()
            } else {
                let ctx = WorldEvalCtx {
                    active_player: self.window.active_player(),
                    step: self.current_step,
                    participants: self.window.participants(),
                    life: Some(&self.life),
                    combat: self.combat.as_ref(),
                    cards: self.window.cards(),
                    programs: &self.programs,
                    state: &self.characteristics,
                    objects: &evaluated.objects,
                    source: src.unwrap_or(ObjectId::SENTINEL),
                    controller: ctrl,
                    name_rules: &self.name_rules,
                    trigger_subject: None,
                    related_player: Some(chooser),
                    defending_player: None,
                    mana: Some(&self.mana),
                };
                crate::characteristics::eval_world_value_expr(&ctx, add)
            };
            let inc = add_val.max(0.into()).to_usize().unwrap_or(0);
            total_add = total_add.saturating_add(u16::try_from(inc).unwrap_or(u16::MAX));
        };

        for perm in evaluated
            .objects
            .values()
            .filter(|p| p.zone == ObjectZone::Battlefield)
        {
            if let Some(ctrl) = perm.controller {
                for ab in perm.active_battlefield_rules() {
                    inspect(Some(perm.object), ctrl, ab);
                }
            }
        }
        for active in &self.temporary_rules {
            if let Some(ab) = self.active_temporary_static(active, &evaluated) {
                inspect(active.source_object, active.controller, ab);
            }
        }

        let modified = u16::from(base_count)
            .saturating_mul(total_mul)
            .saturating_add(total_add);
        Ok(u8::try_from(modified).unwrap_or(u8::MAX))
    }

    fn resolve_inline_value_expr(
        &self,
        rep: &EventBodyReplacement,
        expr: &crate::program::ValueExpr,
        event_amount: Option<&RulesInteger>,
    ) -> Result<RulesInteger, EffectError> {
        self.resolve_inline_value_expr_env(
            rep,
            expr,
            event_amount,
            &InlineReplacementEnv::default(),
        )
    }

    pub(super) fn resolve_inline_value_expr_env(
        &self,
        rep: &EventBodyReplacement,
        expr: &crate::program::ValueExpr,
        event_amount: Option<&RulesInteger>,
        inline_env: &InlineReplacementEnv,
    ) -> Result<RulesInteger, EffectError> {
        use crate::program::{EventValueKind, MatchObjectRef, ValueExpr};
        match expr {
            ValueExpr::EventValue(EventValueKind::DamagePreventedThisWay) => {
                Ok(event_amount.cloned().unwrap_or_else(|| 0.into()))
            }
            ValueExpr::EventValue(EventValueKind::DamageAttemptedThisWay) => Ok(inline_env
                .attempted_damage
                .as_ref()
                .or(event_amount)
                .cloned()
                .unwrap_or_else(|| 0.into())),
            ValueExpr::EventValue(EventValueKind::LastActionCount) => {
                if let Some(count) = inline_env.last_action_count {
                    Ok(RulesInteger::from_usize(count))
                } else if let Some(amount) = event_amount {
                    Ok(amount.clone())
                } else {
                    Ok(0.into())
                }
            }
            ValueExpr::EventValue(EventValueKind::LastActionSucceeded) => Ok(RulesInteger::from(
                i64::from(inline_env.last_action_count.is_some_and(|c| c > 0)),
            )),
            ValueExpr::Count { filter, .. } if filter.requires_in_last_moved() => {
                let evaluated = self.evaluated_characteristics()?;
                let stripped = filter.map_clauses(|mut c| {
                    c.flags = c
                        .flags
                        .without(crate::program::ObjectFilterFlags::IN_LAST_MOVED);
                    c
                });
                let excluded = BTreeSet::new();
                let count = inline_env
                    .last_moved
                    .iter()
                    .filter(|&&id| {
                        evaluated.get(id).is_some_and(|obj| {
                            self.matches_object_filter(
                                stripped,
                                obj,
                                rep.controller,
                                rep.source,
                                &excluded,
                                &evaluated,
                            )
                        })
                    })
                    .count();
                Ok(RulesInteger::from_usize(count))
            }
            ValueExpr::ObjectMatches {
                subject:
                    subject @ (MatchObjectRef::RevealedTop
                    | MatchObjectRef::MovedLibraryCard
                    | MatchObjectRef::TriggerSubject),
                filter,
            } => {
                let evaluated = self.evaluated_characteristics()?;
                let candidate = match subject {
                    MatchObjectRef::RevealedTop => inline_env.revealed.first().copied(),
                    MatchObjectRef::MovedLibraryCard => inline_env.last_moved.first().copied(),
                    MatchObjectRef::TriggerSubject => inline_env.subject,
                    _ => None,
                };
                let matched = candidate.is_some_and(|id| {
                    if evaluated.get(id).is_some() {
                        self.object_passes_filter(
                            id,
                            **filter,
                            rep.controller,
                            rep.source,
                            &evaluated,
                        )
                    } else if let Some(card) = self.window.cards().get(id)
                        && let Some(cid) = card.card_id()
                        && let Some(program) = self.programs.get(&cid)
                    {
                        let colors = program.effective_base_colors();
                        filter.any_clause(|clause| {
                            clause.any_types.matches_any(&program.card_types)
                                && clause.required_types.matches_all(&program.card_types)
                                && clause.forbidden_types.matches_none(&program.card_types)
                                && clause.required_supertypes.matches_all(&program.supertypes)
                                && clause
                                    .forbidden_supertypes
                                    .matches_none(&program.supertypes)
                                && clause.color.matches(&colors)
                        })
                    } else {
                        false
                    }
                });
                Ok(RulesInteger::from(i64::from(matched)))
            }
            ValueExpr::BoundInt(binding) => Ok(inline_env
                .int_bindings
                .get(binding)
                .cloned()
                .unwrap_or_else(|| 0.into())),
            ValueExpr::ZoneAggregate {
                zone: crate::program::ValueZone::LastMoved,
                stat,
                op,
                ..
            } => {
                let snaps = inline_env.last_moved_snapshots.as_slice();
                let vals: Vec<RulesInteger> = snaps
                    .iter()
                    .filter_map(|s| match stat {
                        crate::program::ObjectStatKind::Power
                        | crate::program::ObjectStatKind::BasePower => s.power.clone(),
                        crate::program::ObjectStatKind::Toughness
                        | crate::program::ObjectStatKind::BaseToughness => s.toughness.clone(),
                        crate::program::ObjectStatKind::ManaValue => Some(s.mana_value.clone()),
                        crate::program::ObjectStatKind::ColorCount => {
                            Some(RulesInteger::from_usize(s.colors.len()))
                        }
                        crate::program::ObjectStatKind::Loyalty => s
                            .counters
                            .get(&CounterKind::Loyalty)
                            .cloned()
                            .or_else(|| Some(0.into())),
                        _ => None,
                    })
                    .collect();
                let agg = match op {
                    crate::program::StatAggregate::Sum => vals
                        .into_iter()
                        .fold(RulesInteger::from(0), |a, b| a.plus(&b)),
                    crate::program::StatAggregate::Max => vals
                        .into_iter()
                        .max()
                        .unwrap_or_else(|| RulesInteger::from(0)),
                    crate::program::StatAggregate::Min => vals
                        .into_iter()
                        .min()
                        .unwrap_or_else(|| RulesInteger::from(0)),
                    crate::program::StatAggregate::CountDistinct => {
                        let distinct: BTreeSet<RulesInteger> = vals.into_iter().collect();
                        RulesInteger::from_usize(distinct.len())
                    }
                };
                Ok(agg)
            }
            ValueExpr::ZoneAggregate {
                zone: crate::program::ValueZone::Bound(binding),
                stat,
                op,
                ..
            } => {
                let snaps = inline_env
                    .snapshots
                    .get(binding)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let vals: Vec<RulesInteger> = snaps
                    .iter()
                    .filter_map(|s| match stat {
                        crate::program::ObjectStatKind::Power
                        | crate::program::ObjectStatKind::BasePower => s.power.clone(),
                        crate::program::ObjectStatKind::Toughness
                        | crate::program::ObjectStatKind::BaseToughness => s.toughness.clone(),
                        crate::program::ObjectStatKind::ManaValue => Some(s.mana_value.clone()),
                        crate::program::ObjectStatKind::ColorCount => {
                            Some(RulesInteger::from_usize(s.colors.len()))
                        }
                        crate::program::ObjectStatKind::Loyalty => s
                            .counters
                            .get(&CounterKind::Loyalty)
                            .cloned()
                            .or_else(|| Some(0.into())),
                        _ => None,
                    })
                    .collect();
                let agg = match op {
                    crate::program::StatAggregate::Sum => vals
                        .into_iter()
                        .fold(RulesInteger::from(0), |a, b| a.plus(&b)),
                    crate::program::StatAggregate::Max => vals
                        .into_iter()
                        .max()
                        .unwrap_or_else(|| RulesInteger::from(0)),
                    crate::program::StatAggregate::Min => vals
                        .into_iter()
                        .min()
                        .unwrap_or_else(|| RulesInteger::from(0)),
                    crate::program::StatAggregate::CountDistinct => {
                        let distinct: BTreeSet<RulesInteger> = vals.into_iter().collect();
                        RulesInteger::from_usize(distinct.len())
                    }
                };
                Ok(agg)
            }
            ValueExpr::BoundStat { binding, stat, op } => {
                let mut vals: Vec<RulesInteger> = Vec::new();
                if let Some(snaps) = inline_env.snapshots.get(binding) {
                    for s in snaps {
                        let v = match stat {
                            crate::program::ObjectStatKind::Power => s.power.clone(),
                            crate::program::ObjectStatKind::Toughness => s.toughness.clone(),
                            crate::program::ObjectStatKind::ManaValue => Some(s.mana_value.clone()),
                            crate::program::ObjectStatKind::ColorCount => {
                                Some(RulesInteger::from_usize(s.colors.len()))
                            }
                            crate::program::ObjectStatKind::BasePower => s.power.clone(),
                            crate::program::ObjectStatKind::BaseToughness => s.toughness.clone(),
                            crate::program::ObjectStatKind::Loyalty => s
                                .counters
                                .get(&CounterKind::Loyalty)
                                .cloned()
                                .or_else(|| Some(0.into())),
                            _ => None,
                        };
                        if let Some(val) = v {
                            vals.push(val);
                        }
                    }
                } else if let Some(ids) = inline_env.bindings.get(binding) {
                    let evaluated = self.evaluated_characteristics()?;
                    for &id in ids {
                        if let Some(s) = self.capture_object_snapshot(id, &evaluated) {
                            let v = match stat {
                                crate::program::ObjectStatKind::Power
                                | crate::program::ObjectStatKind::BasePower => s.power,
                                crate::program::ObjectStatKind::Toughness
                                | crate::program::ObjectStatKind::BaseToughness => s.toughness,
                                crate::program::ObjectStatKind::ManaValue => Some(s.mana_value),
                                crate::program::ObjectStatKind::ColorCount => {
                                    Some(RulesInteger::from_usize(s.colors.len()))
                                }
                                crate::program::ObjectStatKind::Loyalty => s
                                    .counters
                                    .get(&CounterKind::Loyalty)
                                    .cloned()
                                    .or_else(|| Some(0.into())),
                                _ => None,
                            };
                            if let Some(val) = v {
                                vals.push(val);
                            }
                        }
                    }
                }
                let agg = match op {
                    crate::program::StatAggregate::Sum => vals
                        .into_iter()
                        .fold(RulesInteger::from(0), |a, b| a.plus(&b)),
                    crate::program::StatAggregate::Max => vals
                        .into_iter()
                        .max()
                        .unwrap_or_else(|| RulesInteger::from(0)),
                    crate::program::StatAggregate::Min => vals
                        .into_iter()
                        .min()
                        .unwrap_or_else(|| RulesInteger::from(0)),
                    crate::program::StatAggregate::CountDistinct => {
                        let distinct: BTreeSet<RulesInteger> = vals.into_iter().collect();
                        RulesInteger::from_usize(distinct.len())
                    }
                };
                Ok(agg)
            }
            ValueExpr::Count {
                zone: crate::program::ValueZone::Bound(binding),
                filter,
                ..
            } => {
                let Some(ids) = inline_env.bindings.get(binding) else {
                    return Ok(0.into());
                };
                let evaluated = self.evaluated_characteristics()?;
                let count = ids
                    .iter()
                    .filter(|&&id| {
                        self.object_passes_filter(
                            id,
                            **filter,
                            rep.controller,
                            rep.source,
                            &evaluated,
                        )
                    })
                    .count();
                Ok(RulesInteger::from_usize(count))
            }
            ValueExpr::Count {
                zone: crate::program::ValueZone::LastMoved,
                filter,
                ..
            } => {
                let evaluated = self.evaluated_characteristics()?;
                let count = inline_env
                    .last_moved
                    .iter()
                    .filter(|&&id| {
                        self.object_passes_filter(
                            id,
                            **filter,
                            rep.controller,
                            rep.source,
                            &evaluated,
                        )
                    })
                    .count();
                Ok(RulesInteger::from_usize(count))
            }
            ValueExpr::BoundCount { binding, filter } => {
                let Some(ids) = inline_env.bindings.get(binding) else {
                    return Ok(0.into());
                };
                let count = if let Some(flt) = filter {
                    let evaluated = self.evaluated_characteristics()?;
                    ids.iter()
                        .filter(|&&id| {
                            self.object_passes_filter(
                                id,
                                **flt,
                                rep.controller,
                                rep.source,
                                &evaluated,
                            )
                        })
                        .count()
                } else {
                    ids.len()
                };
                Ok(RulesInteger::from_usize(count))
            }
            ValueExpr::QueryCount(query) => {
                let ids = self.eval_inline_object_query(query, rep, event_amount, inline_env)?;
                Ok(RulesInteger::from_usize(ids.len()))
            }
            ValueExpr::Scale { expr, factor } => Ok(self
                .resolve_inline_value_expr_env(rep, expr, event_amount, inline_env)?
                .times(factor)),
            ValueExpr::UnaryMath { expr, op } => {
                let value =
                    self.resolve_inline_value_expr_env(rep, expr, event_amount, inline_env)?;
                op.evaluate(value).ok_or(EffectError::InconsistentProgram)
            }
            ValueExpr::Add(a, b) => {
                let lhs = self.resolve_inline_value_expr_env(rep, a, event_amount, inline_env)?;
                let rhs = self.resolve_inline_value_expr_env(rep, b, event_amount, inline_env)?;
                Ok(lhs.plus(&rhs))
            }
            ValueExpr::Sub(a, b) => {
                let lhs = self.resolve_inline_value_expr_env(rep, a, event_amount, inline_env)?;
                let rhs = self.resolve_inline_value_expr_env(rep, b, event_amount, inline_env)?;
                Ok(lhs.minus(&rhs))
            }
            ValueExpr::Mul(a, b) => {
                let lhs = self.resolve_inline_value_expr_env(rep, a, event_amount, inline_env)?;
                let rhs = self.resolve_inline_value_expr_env(rep, b, event_amount, inline_env)?;
                Ok(lhs.times(&rhs))
            }
            ValueExpr::Conditional {
                left,
                comparison,
                right,
                then_value,
                else_value,
            } => {
                let lhs =
                    self.resolve_inline_value_expr_env(rep, left, event_amount, inline_env)?;
                let rhs =
                    self.resolve_inline_value_expr_env(rep, right, event_amount, inline_env)?;
                if comparison.evaluate(&lhs, &rhs) {
                    self.resolve_inline_value_expr_env(rep, then_value, event_amount, inline_env)
                } else {
                    self.resolve_inline_value_expr_env(rep, else_value, event_amount, inline_env)
                }
            }
            ValueExpr::EventValue(crate::program::EventValueKind::ChosenX) => Ok(inline_env
                .chosen_x
                .clone()
                .unwrap_or_else(|| RulesInteger::from(0))),
            _ => self.resolve_value_expr_with_source(rep.controller, expr, None, rep.source),
        }
    }

    fn resolve_inline_players(
        &self,
        sel: &crate::toolbox::PlayerSelector,
        rep: &EventBodyReplacement,
    ) -> Result<Vec<SeatId>, EffectError> {
        self.resolve_inline_players_env(sel, rep, &InlineReplacementEnv::default())
    }

    pub(super) fn resolve_inline_players_env(
        &self,
        sel: &crate::toolbox::PlayerSelector,
        rep: &EventBodyReplacement,
        inline_env: &InlineReplacementEnv,
    ) -> Result<Vec<SeatId>, EffectError> {
        match sel {
            crate::toolbox::PlayerSelector::Resolving(role)
            | crate::toolbox::PlayerSelector::Group(AffectedPlayers::One(role)) => {
                if *role == crate::program::ResolvingPlayer::LoopPlayer {
                    Ok(inline_env
                        .player_bindings
                        .get(&crate::toolbox::BindingId::LOOP_PLAYER)
                        .cloned()
                        .unwrap_or_default())
                } else {
                    Ok(vec![self.resolve_replacement_player(*role, rep)?])
                }
            }
            crate::toolbox::PlayerSelector::Fixed(seat) => Ok(vec![*seat]),
            crate::toolbox::PlayerSelector::Bound(binding) => Ok(inline_env
                .player_bindings
                .get(binding)
                .cloned()
                .unwrap_or_default()),
            crate::toolbox::PlayerSelector::Group(AffectedPlayers::EachPlayer) => {
                Ok(self.window.apnap_players()?.collect())
            }
            crate::toolbox::PlayerSelector::Group(
                AffectedPlayers::EachOpponent | AffectedPlayers::EachOtherPlayer,
            ) => Ok(self
                .window
                .apnap_players()?
                .filter(|seat| *seat != rep.controller)
                .collect()),
            crate::toolbox::PlayerSelector::EachOtherOpponent => Ok(self
                .window
                .apnap_players()?
                .filter(|seat| *seat != rep.controller && *seat != rep.affected_player)
                .collect()),
            crate::toolbox::PlayerSelector::TeamMembers { include_self } => Ok(self
                .window
                .apnap_players()?
                .filter(|&seat| {
                    (*include_self || seat != rep.controller)
                        && crate::variants::are_teammates(&self.seat_teams, rep.controller, seat)
                })
                .collect()),
            _ => Ok(Vec::new()),
        }
    }

    fn eval_inline_query_zone(
        &self,
        zone: &crate::toolbox::QueryZone,
        rep: &EventBodyReplacement,
        evaluated: &EvaluatedCharacteristics,
    ) -> Result<Vec<ObjectId>, EffectError> {
        let cards = self.window.cards();
        match zone {
            crate::toolbox::QueryZone::Battlefield => Ok(cards
                .iter()
                .filter(|obj| obj.zone() == ObjectZone::Battlefield)
                .map(GameObject::id)
                .collect()),
            crate::toolbox::QueryZone::BattlefieldControlledBy(players) => {
                let seats: BTreeSet<SeatId> = self
                    .resolve_inline_players(players, rep)?
                    .into_iter()
                    .collect();
                Ok(cards
                    .iter()
                    .filter(|obj| {
                        obj.zone() == ObjectZone::Battlefield
                            && evaluated
                                .get(obj.id())
                                .and_then(|c| c.controller)
                                .or_else(|| obj.controller())
                                .is_some_and(|c| seats.contains(&c))
                    })
                    .map(GameObject::id)
                    .collect())
            }
            crate::toolbox::QueryZone::Exile => Ok(cards
                .iter()
                .filter(|obj| obj.zone() == ObjectZone::Exile)
                .map(GameObject::id)
                .collect()),
            crate::toolbox::QueryZone::ExileOwnedBy(players) => {
                let seats: BTreeSet<SeatId> = self
                    .resolve_inline_players(players, rep)?
                    .into_iter()
                    .collect();
                Ok(cards
                    .iter()
                    .filter(|obj| obj.zone() == ObjectZone::Exile && seats.contains(&obj.owner()))
                    .map(GameObject::id)
                    .collect())
            }
            crate::toolbox::QueryZone::OutsideTheGame(players) => {
                let seats: BTreeSet<SeatId> = self
                    .resolve_inline_players(players, rep)?
                    .into_iter()
                    .collect();
                Ok(cards
                    .iter()
                    .filter(|obj| {
                        matches!(obj.zone(), ObjectZone::OutsideTheGame(owner) if seats.contains(&owner))
                    })
                    .map(GameObject::id)
                    .collect())
            }
            crate::toolbox::QueryZone::Hand(players) => {
                let seats: BTreeSet<SeatId> = self
                    .resolve_inline_players(players, rep)?
                    .into_iter()
                    .collect();
                Ok(cards
                    .iter()
                    .filter(|obj| {
                        matches!(obj.zone(), ObjectZone::Hand(_)) && seats.contains(&obj.owner())
                    })
                    .map(GameObject::id)
                    .collect())
            }
            crate::toolbox::QueryZone::Library(players) => {
                let seats = self.resolve_inline_players(players, rep)?;
                let mut out = Vec::new();
                for seat in seats {
                    out.extend(cards.library(seat).iter().copied());
                }
                Ok(out)
            }
            crate::toolbox::QueryZone::Graveyard(players) => {
                let seats = self.resolve_inline_players(players, rep)?;
                let mut out = Vec::new();
                for seat in seats {
                    out.extend(cards.graveyard(seat).iter().copied());
                }
                Ok(out)
            }
            _ => Ok(Vec::new()),
        }
    }

    pub(super) fn eval_inline_object_query(
        &self,
        query: &crate::toolbox::ObjectQuery,
        rep: &EventBodyReplacement,
        event_amount: Option<&RulesInteger>,
        inline_env: &InlineReplacementEnv,
    ) -> Result<Vec<ObjectId>, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        match query {
            crate::toolbox::ObjectQuery::Empty => Ok(Vec::new()),
            crate::toolbox::ObjectQuery::Fixed(ids) => Ok(ids
                .iter()
                .copied()
                .filter(|id| self.window.cards().get(*id).is_some())
                .collect()),
            crate::toolbox::ObjectQuery::Source | crate::toolbox::ObjectQuery::GrantingSource => {
                Ok(rep
                    .source
                    .filter(|s| self.window.cards().get(*s).is_some())
                    .into_iter()
                    .collect())
            }
            crate::toolbox::ObjectQuery::TriggerSubject => Ok(inline_env
                .subject
                .filter(|s| self.window.cards().get(*s).is_some())
                .into_iter()
                .collect()),
            crate::toolbox::ObjectQuery::LastMoved => Ok(inline_env.last_moved.clone()),
            crate::toolbox::ObjectQuery::CreatedTokens => Ok(inline_env.created_tokens.clone()),
            crate::toolbox::ObjectQuery::LastFought => Err(EffectError::InconsistentProgram),
            crate::toolbox::ObjectQuery::Revealed => Ok(inline_env.revealed.clone()),
            crate::toolbox::ObjectQuery::RevealedByPlayer(_)
            | crate::toolbox::ObjectQuery::TurnDamageSources { .. } => {
                Err(EffectError::InconsistentProgram)
            }
            crate::toolbox::ObjectQuery::Bound(b) => {
                Ok(inline_env.bindings.get(b).cloned().unwrap_or_default())
            }
            crate::toolbox::ObjectQuery::LinkedExile { group } => {
                let mut out = Vec::new();
                if let Some(src) = rep.source {
                    match group {
                        None | Some(crate::program::LinkedExileGroup::Primary) => {
                            if let Some(list) = self.characteristics.linked_exiles.get(&src) {
                                out.extend(list.iter().copied().filter(|id| {
                                    self.window
                                        .cards()
                                        .get(*id)
                                        .is_some_and(|c| c.zone() == ObjectZone::Exile)
                                }));
                            }
                            if let Some(list) = self
                                .independent_exile_links
                                .get(&(src, crate::program::LinkedExileGroup::SourceLinked))
                            {
                                for &id in list {
                                    if !out.contains(&id)
                                        && self
                                            .window
                                            .cards()
                                            .get(id)
                                            .is_some_and(|c| c.zone() == ObjectZone::Exile)
                                    {
                                        out.push(id);
                                    }
                                }
                            }
                        }
                        Some(g) => {
                            if let Some(list) = self.independent_exile_links.get(&(src, *g)) {
                                out.extend(list.iter().copied().filter(|id| {
                                    self.window
                                        .cards()
                                        .get(*id)
                                        .is_some_and(|c| c.zone() == ObjectZone::Exile)
                                }));
                            }
                        }
                    }
                }
                Ok(out)
            }
            crate::toolbox::ObjectQuery::BoundFiltered { binding, filter } => Ok(inline_env
                .bindings
                .get(binding)
                .into_iter()
                .flatten()
                .copied()
                .filter(|&id| {
                    self.object_passes_filter(id, **filter, rep.controller, rep.source, &evaluated)
                })
                .collect()),
            crate::toolbox::ObjectQuery::EffectSubject(subject) => {
                self.inline_resolve_subject(*subject.as_ref(), rep, inline_env.subject)
            }
            crate::toolbox::ObjectQuery::ZoneScan {
                zone,
                filter,
                slice,
            } => {
                let mut ids = self.eval_inline_query_zone(zone, rep, &evaluated)?;
                match slice {
                    crate::toolbox::QuerySlice::All => {}
                    crate::toolbox::QuerySlice::Top(expr) => {
                        let n = self
                            .resolve_inline_value_expr_env(rep, expr, event_amount, inline_env)?
                            .to_usize()
                            .unwrap_or(0);
                        ids.truncate(n);
                    }
                    crate::toolbox::QuerySlice::Bottom(expr) => {
                        let n = self
                            .resolve_inline_value_expr_env(rep, expr, event_amount, inline_env)?
                            .to_usize()
                            .unwrap_or(0);
                        let skip = ids.len().saturating_sub(n);
                        ids = ids.into_iter().skip(skip).collect();
                    }
                    crate::toolbox::QuerySlice::AllButBottom(expr) => {
                        let keep = self
                            .resolve_inline_value_expr_env(rep, expr, event_amount, inline_env)?
                            .to_usize()
                            .unwrap_or(0);
                        let take = ids.len().saturating_sub(keep);
                        ids.truncate(take);
                    }
                    crate::toolbox::QuerySlice::UntilMatch { .. }
                    | crate::toolbox::QuerySlice::UntilTotalManaValue(_) => {
                        return Err(EffectError::InconsistentProgram);
                    }
                }
                Ok(ids
                    .into_iter()
                    .filter(|&id| {
                        self.object_passes_filter(
                            id,
                            **filter,
                            rep.controller,
                            rep.source,
                            &evaluated,
                        )
                    })
                    .collect())
            }
            crate::toolbox::ObjectQuery::Filtered { source, filter } => {
                let ids = self.eval_inline_object_query(source, rep, event_amount, inline_env)?;
                Ok(ids
                    .into_iter()
                    .filter(|&id| {
                        self.object_passes_filter(
                            id,
                            **filter,
                            rep.controller,
                            rep.source,
                            &evaluated,
                        )
                    })
                    .collect())
            }
            crate::toolbox::ObjectQuery::Take { source, count } => {
                let mut ids =
                    self.eval_inline_object_query(source, rep, event_amount, inline_env)?;
                let n = self
                    .resolve_inline_value_expr_env(rep, count, event_amount, inline_env)?
                    .to_usize()
                    .unwrap_or(0);
                ids.truncate(n);
                Ok(ids)
            }
            crate::toolbox::ObjectQuery::Difference(left, right) => {
                let lhs = self.eval_inline_object_query(left, rep, event_amount, inline_env)?;
                let rhs: BTreeSet<ObjectId> = self
                    .eval_inline_object_query(right, rep, event_amount, inline_env)?
                    .into_iter()
                    .collect();
                Ok(lhs.into_iter().filter(|id| !rhs.contains(id)).collect())
            }
            crate::toolbox::ObjectQuery::Intersect(left, right) => {
                let lhs = self.eval_inline_object_query(left, rep, event_amount, inline_env)?;
                let rhs: BTreeSet<ObjectId> = self
                    .eval_inline_object_query(right, rep, event_amount, inline_env)?
                    .into_iter()
                    .collect();
                Ok(lhs.into_iter().filter(|id| rhs.contains(id)).collect())
            }
            crate::toolbox::ObjectQuery::Union(queries) => {
                let mut seen = BTreeSet::new();
                let mut out = Vec::new();
                for q in queries {
                    for id in self.eval_inline_object_query(q, rep, event_amount, inline_env)? {
                        if seen.insert(id) {
                            out.push(id);
                        }
                    }
                }
                Ok(out)
            }
            _ => Ok(Vec::new()),
        }
    }

    pub(super) fn eval_inline_condition(
        &self,
        cond: &crate::toolbox::ConditionExpr,
        rep: &EventBodyReplacement,
        event_amount: Option<&RulesInteger>,
        inline_env: &InlineReplacementEnv,
    ) -> Result<bool, EffectError> {
        match cond {
            crate::toolbox::ConditionExpr::Always(b) => Ok(*b),
            crate::toolbox::ConditionExpr::TargetIsPlayer => {
                if let Some(assessment) = self.window.target_assessment() {
                    return Ok(assessment.results().iter().any(|row| {
                        row.legality == crate::targets::TargetLegality::Legal
                            && matches!(row.choice.target, TargetRef::Player(_))
                    }));
                }
                if let Some(entry) = self.window.resolving() {
                    return Ok(entry
                        .targets()
                        .targets()
                        .iter()
                        .any(|t| matches!(t.choice().target, TargetRef::Player(_))));
                }
                Ok(false)
            }
            crate::toolbox::ConditionExpr::BoundBool(b) => {
                Ok(inline_env.bool_bindings.get(b).copied().unwrap_or(false))
            }
            crate::toolbox::ConditionExpr::Resolution(rc) => {
                let left =
                    self.resolve_inline_value_expr_env(rep, &rc.left, event_amount, inline_env)?;
                let right =
                    self.resolve_inline_value_expr_env(rep, &rc.right, event_amount, inline_env)?;
                Ok(rc.comparison.evaluate(&left, &right))
            }
            crate::toolbox::ConditionExpr::Compare { left, op, right } => {
                let lhs =
                    self.resolve_inline_value_expr_env(rep, left, event_amount, inline_env)?;
                let rhs =
                    self.resolve_inline_value_expr_env(rep, right, event_amount, inline_env)?;
                Ok(op.evaluate(&lhs, &rhs))
            }
            crate::toolbox::ConditionExpr::NonEmpty(q) => Ok(!self
                .eval_inline_object_query(q, rep, event_amount, inline_env)?
                .is_empty()),
            crate::toolbox::ConditionExpr::AllMatch {
                query,
                filter,
                require_non_empty,
            } => {
                let ids = self.eval_inline_object_query(query, rep, event_amount, inline_env)?;
                if ids.is_empty() {
                    return Ok(!*require_non_empty);
                }
                let evaluated = self.evaluated_characteristics()?;
                Ok(ids.into_iter().all(|id| {
                    self.object_passes_filter(id, **filter, rep.controller, rep.source, &evaluated)
                }))
            }
            crate::toolbox::ConditionExpr::AnyMatch { query, filter } => {
                let ids = self.eval_inline_object_query(query, rep, event_amount, inline_env)?;
                let evaluated = self.evaluated_characteristics()?;
                Ok(ids.into_iter().any(|id| {
                    self.object_passes_filter(id, **filter, rep.controller, rep.source, &evaluated)
                }))
            }
            crate::toolbox::ConditionExpr::Not(inner) => {
                Ok(!self.eval_inline_condition(inner, rep, event_amount, inline_env)?)
            }
            crate::toolbox::ConditionExpr::And(cs) => {
                for c in cs {
                    if !self.eval_inline_condition(c, rep, event_amount, inline_env)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            crate::toolbox::ConditionExpr::Or(cs) => {
                for c in cs {
                    if self.eval_inline_condition(c, rep, event_amount, inline_env)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            crate::toolbox::ConditionExpr::RoomDoorUnlocked(_)
            | crate::toolbox::ConditionExpr::ClassLevel { .. }
            | crate::toolbox::ConditionExpr::SelectorCount { .. }
            | crate::toolbox::ConditionExpr::PlayerCount { .. }
            | crate::toolbox::ConditionExpr::AttachedHostMatches(_)
            | crate::toolbox::ConditionExpr::PreviousTurnCasts(_)
            | crate::toolbox::ConditionExpr::TriggeringAbilityNotMana
            | crate::toolbox::ConditionExpr::ControlsMeldPair
            | crate::toolbox::ConditionExpr::ControlsSameNameCount { .. }
            | crate::toolbox::ConditionExpr::AnyOpponentLostLifeAtLeast(_)
            | crate::toolbox::ConditionExpr::TurnDamageSources { .. } => {
                let evaluated = self.evaluated_characteristics()?;
                Ok(self.eval_static_source_condition_at(
                    &evaluated,
                    cond,
                    rep.source,
                    rep.controller,
                    Some(rep.affected_player),
                ))
            }
            crate::toolbox::ConditionExpr::HasTag { .. }
            | crate::toolbox::ConditionExpr::ObjectHasBoundCounterKind { .. }
            | crate::toolbox::ConditionExpr::EachCouldExchangeBlockers { .. }
            | crate::toolbox::ConditionExpr::SpellWouldDestroy { .. }
            | crate::toolbox::ConditionExpr::AllShareCardType { .. }
            | crate::toolbox::ConditionExpr::AnyObjectHasActivatedAbility { .. } => Ok(false),
        }
    }

    fn resolve_replacement_player(
        &self,
        role: ResolvingPlayer,
        rep: &EventBodyReplacement,
    ) -> Result<SeatId, EffectError> {
        match role {
            ResolvingPlayer::Controller => Ok(rep.controller),
            ResolvingPlayer::ActivePlayer => Ok(self.window.active_player()),
            ResolvingPlayer::ChallengeDeck => self
                .characteristics
                .challenge_deck_seat
                .ok_or(EffectError::InvalidResolvingPlayer),
            ResolvingPlayer::PersonOutsideTheGame => Ok(self
                .characteristics
                .tabletop_external_chooser_seat
                .unwrap_or(rep.controller)),
            ResolvingPlayer::EnchantedPlayer | ResolvingPlayer::AttachedHostController => Ok(rep
                .source
                .and_then(|s| self.characteristics.attachments.get(&s).copied())
                .and_then(|att| match att {
                    TargetRef::Player(seat) => Some(seat),
                    TargetRef::Object(host) => self
                        .window
                        .cards()
                        .get(host)
                        .and_then(GameObject::controller),
                    TargetRef::Stack(_) => None,
                })
                .unwrap_or(rep.affected_player)),
            ResolvingPlayer::SourceChosenPlayer => Ok(rep
                .source
                .and_then(|s| self.characteristics.entry_player_choices.get(&s).copied())
                .unwrap_or(rep.affected_player)),
            ResolvingPlayer::UniqueRelatedPlayer
            | ResolvingPlayer::TargetPlayer
            | ResolvingPlayer::TargetController
            | ResolvingPlayer::TargetOwner
            | ResolvingPlayer::SourceOwner
            | ResolvingPlayer::CombatDamageSourceController
            | ResolvingPlayer::TriggerSubjectController
            | ResolvingPlayer::TriggerSubjectOwner => Ok(rep.affected_player),
            _ => Ok(rep.controller),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_inline_replacement_body_with_snapshot(
        &mut self,
        rep: &EventBodyReplacement,
        subject: Option<ObjectId>,
        target: Option<TargetRef>,
        subject_snapshot: Option<crate::toolbox::ObjectSnapshot>,
        event_amount: Option<&RulesInteger>,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        self.run_inline_replacement_body_inner(
            rep,
            subject,
            target,
            subject_snapshot,
            None,
            event_amount,
            cause,
            append,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn run_inline_replacement_body_inner(
        &mut self,
        rep: &EventBodyReplacement,
        subject: Option<ObjectId>,
        target: Option<TargetRef>,
        subject_snapshot: Option<crate::toolbox::ObjectSnapshot>,
        source_emblem: Option<crate::emblem::EmblemId>,
        event_amount: Option<&RulesInteger>,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let mut inline_env = InlineReplacementEnv {
            subject,
            target,
            source_emblem,
            ..InlineReplacementEnv::default()
        };
        if let Some(id) = subject {
            inline_env.last_moved.push(id);
            inline_env
                .bindings
                .insert(crate::toolbox::BindingId::LAST_MOVED, vec![id]);
        }
        if let Some(snapshot) = subject_snapshot {
            inline_env.snapshots.insert(
                crate::toolbox::BindingId::LAST_MOVED,
                vec![snapshot.clone()],
            );
            inline_env.last_moved_snapshots.push(snapshot);
        }
        let mut steps = 0usize;
        self.run_inline_replacement_instructions(
            &rep.body.instructions,
            rep,
            event_amount,
            cause,
            append,
            &mut inline_env,
            &mut steps,
        )
    }

    fn run_inline_replacement_body_with_redirect(
        &mut self,
        rep: &EventBodyReplacement,
        subject: Option<ObjectId>,
        target: Option<TargetRef>,
        event_amount: Option<&RulesInteger>,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(Option<crate::program::PublicZoneDestination>, bool), EffectError> {
        let mut inline_env = InlineReplacementEnv {
            subject,
            target,
            ..InlineReplacementEnv::default()
        };
        if let Some(id) = subject {
            inline_env.last_moved.push(id);
            inline_env
                .bindings
                .insert(crate::toolbox::BindingId::LAST_MOVED, vec![id]);
        }
        let mut steps = 0usize;
        self.run_inline_replacement_instructions(
            &rep.body.instructions,
            rep,
            event_amount,
            cause,
            append,
            &mut inline_env,
            &mut steps,
        )?;
        Ok((
            inline_env.entry_redirect,
            inline_env.last_action_count.is_some_and(|n| n > 0),
        ))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn run_inline_replacement_instructions(
        &mut self,
        instructions: &[Instruction],
        rep: &EventBodyReplacement,
        event_amount: Option<&RulesInteger>,
        cause: EventCause,
        append: &mut RulesJournal,
        inline_env: &mut InlineReplacementEnv,
        steps: &mut usize,
    ) -> Result<(), EffectError> {
        let synthetic_entry = match &cause {
            EventCause::Instruction { entry, .. } => *entry,
            _ => StackEntryId::entry_replacement_creator(),
        };
        let synthetic_index = match &cause {
            EventCause::Instruction { instruction, .. } => *instruction,
            _ => 0,
        };
        let mut pc = 0usize;
        let mut optional_end: Option<usize> = None;
        while pc < instructions.len() && *steps < 256 && self.won_by_effect.is_none() {
            if optional_end.is_some_and(|end| pc >= end) {
                optional_end = None;
            }
            *steps += 1;
            let instruction = instructions[pc].clone();
            match instruction {
                Instruction::Jump { destination } => {
                    pc = destination;
                    continue;
                }
                Instruction::OptionalSequence {
                    instructions: count,
                    ..
                } => {
                    optional_end = Some(pc.saturating_add(1).saturating_add(count));
                }
                Instruction::BindEnv { binding, value } => match *value {
                    crate::toolbox::ExecValue::Bool(b) => {
                        inline_env.bool_bindings.insert(binding, b);
                    }
                    crate::toolbox::ExecValue::Int(n) => {
                        inline_env.int_bindings.insert(binding, n);
                    }
                    crate::toolbox::ExecValue::Objects(objs) => {
                        inline_env.bindings.insert(binding, objs);
                    }
                    crate::toolbox::ExecValue::Players(seats) => {
                        inline_env.player_bindings.insert(binding, seats);
                    }
                    _ => {}
                },
                Instruction::ForEach {
                    query,
                    bind_item,
                    body,
                } => {
                    let items =
                        self.eval_inline_object_query(&query, rep, event_amount, inline_env)?;
                    for item in items {
                        let prev = inline_env.bindings.insert(bind_item, vec![item]);
                        self.run_inline_replacement_instructions(
                            &body.instructions,
                            rep,
                            event_amount,
                            cause.clone(),
                            append,
                            inline_env,
                            steps,
                        )?;
                        if let Some(prev_val) = prev {
                            inline_env.bindings.insert(bind_item, prev_val);
                        } else {
                            inline_env.bindings.remove(&bind_item);
                        }
                        if self.won_by_effect.is_some() || *steps >= 256 {
                            break;
                        }
                    }
                }
                Instruction::ForEachPlayerQuery {
                    selector,
                    bind_player,
                    body,
                } => {
                    let seats = self.resolve_inline_players_env(&selector, rep, inline_env)?;
                    for seat in seats {
                        let prev = inline_env.player_bindings.insert(bind_player, vec![seat]);
                        self.run_inline_replacement_instructions(
                            &body.instructions,
                            rep,
                            event_amount,
                            cause.clone(),
                            append,
                            inline_env,
                            steps,
                        )?;
                        if let Some(prev_val) = prev {
                            inline_env.player_bindings.insert(bind_player, prev_val);
                        } else {
                            inline_env.player_bindings.remove(&bind_player);
                        }
                        if self.won_by_effect.is_some() || *steps >= 256 {
                            break;
                        }
                    }
                }
                Instruction::PromptChoice(spec) => match &spec.domain {
                    crate::toolbox::PromptDomain::Objects {
                        query,
                        min,
                        max,
                        append_bindings,
                        ..
                    } => {
                        let candidates =
                            self.eval_inline_object_query(query, rep, event_amount, inline_env)?;
                        let min_n = self
                            .resolve_inline_value_expr_env(rep, min, event_amount, inline_env)?
                            .max(0.into())
                            .to_usize()
                            .unwrap_or(0);
                        let max_n = self
                            .resolve_inline_value_expr_env(rep, max, event_amount, inline_env)?
                            .max(0.into())
                            .to_usize()
                            .unwrap_or(candidates.len());
                        if let Some(end_pc) = optional_end
                            && (candidates.len() < min_n || (min_n == 0 && candidates.is_empty()))
                        {
                            inline_env.last_moved.clear();
                            inline_env.last_action_count = Some(0);
                            pc = end_pc;
                            optional_end = None;
                            continue;
                        }
                        let take_n = if min_n > 0 {
                            min_n.min(max_n)
                        } else if spec.auto_resolve_trivial {
                            0
                        } else {
                            max_n
                        }
                        .min(candidates.len());
                        let chosen = candidates[..take_n].to_vec();
                        let unchosen = candidates[take_n..].to_vec();
                        if *append_bindings {
                            inline_env
                                .bindings
                                .entry(spec.bind_to)
                                .or_default()
                                .extend(chosen);
                            if let Some(u_bind) = spec.bind_unchosen {
                                inline_env
                                    .bindings
                                    .entry(u_bind)
                                    .or_default()
                                    .extend(unchosen);
                            }
                        } else {
                            inline_env.bindings.insert(spec.bind_to, chosen);
                            if let Some(u_bind) = spec.bind_unchosen {
                                inline_env.bindings.insert(u_bind, unchosen);
                            }
                        }
                    }
                    crate::toolbox::PromptDomain::Players {
                        selector, min, max, ..
                    } => {
                        let candidates =
                            self.resolve_inline_players_env(selector, rep, inline_env)?;
                        let take_n = usize::from((*min).max(1).min(*max)).min(candidates.len());
                        let chosen = candidates[..take_n].to_vec();
                        if let Some(src) = rep.source
                            && let Some(&seat) = chosen.first()
                        {
                            self.characteristics
                                .entry_player_choices
                                .entry(src)
                                .or_insert(seat);
                        }
                        inline_env.player_bindings.insert(spec.bind_to, chosen);
                    }
                    crate::toolbox::PromptDomain::Options {
                        labels, min, max, ..
                    } => {
                        let count = usize::from(if *min > 0 {
                            (*min).min(*max)
                        } else if !spec.option_branches.is_empty() {
                            1u8.min(*max)
                        } else {
                            0
                        })
                        .min(labels.len().max(spec.option_branches.len()));
                        if let Some(src) = rep.source
                            && count > 0
                            && let Ok(choosers) =
                                self.resolve_inline_players_env(&spec.chooser, rep, inline_env)
                            && let Some(&chooser) = choosers.first()
                        {
                            self.characteristics
                                .entry_player_option_choices
                                .insert((src, chooser), 0);
                        }
                        for idx in 0..count {
                            if let Some(branch) = spec.option_branches.get(idx) {
                                self.run_inline_replacement_instructions(
                                    &branch.instructions,
                                    rep,
                                    event_amount,
                                    cause.clone(),
                                    append,
                                    inline_env,
                                    steps,
                                )?;
                            }
                        }
                    }
                    crate::toolbox::PromptDomain::Number { min, max } => {
                        let min_v =
                            self.resolve_inline_value_expr_env(rep, min, event_amount, inline_env)?;
                        let max_v =
                            self.resolve_inline_value_expr_env(rep, max, event_amount, inline_env)?;
                        let chosen = min_v.min(max_v);
                        if let Some(src) = rep.source
                            && let Some(n) = chosen.to_usize().and_then(|v| u32::try_from(v).ok())
                        {
                            self.characteristics.entry_chosen_numbers.insert(src, n);
                        }
                        inline_env.int_bindings.insert(spec.bind_to, chosen);
                    }
                    crate::toolbox::PromptDomain::Color { allowed } => {
                        let chosen = crate::characteristics::Color::ALL
                            .into_iter()
                            .find(|c| allowed.is_empty() || allowed.contains(*c))
                            .unwrap_or(crate::characteristics::Color::White);
                        if let Some(src) = rep.source {
                            self.characteristics.entry_color_choices.insert(src, chosen);
                        }
                    }
                    crate::toolbox::PromptDomain::CardType { .. } => {}
                    crate::toolbox::PromptDomain::Subtype {
                        kind, excluding, ..
                    } => match kind {
                        crate::toolbox::SubtypeChoiceKind::Creature => {
                            if let Some(src) = rep.source
                                && let Some(ct) = self
                                    .creature_vocabulary
                                    .members()
                                    .iter()
                                    .filter_map(|m| self.creature_vocabulary.resolve_label(m))
                                    .find(|id| !excluding.contains(id))
                            {
                                if self
                                    .window
                                    .cards()
                                    .get(src)
                                    .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                                {
                                    self.entry_creature_type_choices.insert(src, ct);
                                } else {
                                    self.resolution_entry_choices
                                        .insert(src, crate::land::EntryChoice::CreatureType(ct));
                                }
                            }
                        }
                        crate::toolbox::SubtypeChoiceKind::BasicLand
                        | crate::toolbox::SubtypeChoiceKind::NonbasicLand
                        | crate::toolbox::SubtypeChoiceKind::Land => {
                            if let Some(src) = rep.source {
                                let nonbasic_only =
                                    matches!(kind, crate::toolbox::SubtypeChoiceKind::NonbasicLand);
                                let basic_only =
                                    matches!(kind, crate::toolbox::SubtypeChoiceKind::BasicLand);
                                let chosen_lt = self
                                    .window
                                    .cards()
                                    .iter()
                                    .filter(|c| {
                                        c.zone() == ObjectZone::Battlefield
                                            && c.controller() == Some(rep.controller)
                                    })
                                    .filter_map(|c| c.card_id())
                                    .filter_map(|cid| self.programs.get(&cid))
                                    .flat_map(|prog| prog.land_subtypes.iter().copied())
                                    .find(|lt| {
                                        (!nonbasic_only || lt.basic().is_none())
                                            && (!basic_only || lt.basic().is_some())
                                    })
                                    .unwrap_or(if nonbasic_only {
                                        crate::land::LandType::Cave
                                    } else {
                                        crate::land::LandType::Plains
                                    });
                                self.characteristics.entry_land_types.insert(src, chosen_lt);
                                self.characteristics.entry_option_choices.insert(src, 0);
                            }
                        }
                        crate::toolbox::SubtypeChoiceKind::Planeswalker => {
                            if let Some(src) = rep.source {
                                let chosen_pw = self
                                    .window
                                    .cards()
                                    .iter()
                                    .filter(|c| {
                                        c.zone() == ObjectZone::Battlefield
                                            && c.controller() == Some(rep.controller)
                                    })
                                    .filter_map(|c| c.card_id())
                                    .filter_map(|cid| self.programs.get(&cid))
                                    .find_map(|prog| {
                                        prog.planeswalker_subtypes.iter().next().copied()
                                    })
                                    .unwrap_or(crate::program::PlaneswalkerSubtype::Ajani);
                                self.characteristics
                                    .entry_planeswalker_types
                                    .insert(src, chosen_pw);
                                self.characteristics.entry_option_choices.insert(src, 0);
                            }
                        }
                    },
                    crate::toolbox::PromptDomain::CardName { nonland_only } => {
                        if let Some(src) = rep.source {
                            let chosen_name = inline_env
                                .revealed
                                .iter()
                                .filter_map(|id| self.window.cards().get(*id))
                                .filter_map(|card| card.card_id())
                                .filter_map(|cid| self.programs.get(&cid))
                                .find(|prog| !*nonland_only || !prog.has_type(CardType::Land))
                                .and_then(|prog| {
                                    prog.names.iter().next().map(|n| n.as_str().to_owned())
                                })
                                .or_else(|| {
                                    self.programs
                                        .values()
                                        .filter(|prog| {
                                            !*nonland_only || !prog.has_type(CardType::Land)
                                        })
                                        .find_map(|prog| {
                                            prog.names.iter().next().map(|n| n.as_str().to_owned())
                                        })
                                });
                            if let Some(name) = chosen_name {
                                self.characteristics.named_cards.insert(src, name);
                            }
                        }
                    }
                    crate::toolbox::PromptDomain::YesNo { .. } => {
                        inline_env.bool_bindings.insert(spec.bind_to, false);
                    }
                    crate::toolbox::PromptDomain::Text { .. } => {}
                    _ => return Err(EffectError::InconsistentProgram),
                },
                Instruction::DealDamage(spec) => {
                    self.inline_deal_damage(
                        &spec,
                        rep,
                        event_amount,
                        inline_env,
                        synthetic_entry,
                        synthetic_index,
                        cause.clone(),
                        append,
                    )?;
                }
                Instruction::BranchCondition {
                    condition,
                    destination,
                } => {
                    if !self.eval_inline_condition(
                        condition.as_ref(),
                        rep,
                        event_amount,
                        inline_env,
                    )? {
                        pc = destination;
                        continue;
                    }
                }
                Instruction::AdjustLife(spec) => {
                    let seats = self.resolve_inline_players_env(&spec.players, rep, inline_env)?;
                    match &spec.op {
                        crate::toolbox::LifeOp::Gain(expr) => {
                            let val = self.resolve_inline_value_expr_env(
                                rep,
                                expr,
                                event_amount,
                                inline_env,
                            )?;
                            if val.is_positive() {
                                let adjustments: BTreeMap<_, _> = seats
                                    .into_iter()
                                    .map(|p| (p, LifeAdjustment::Gain(val.clone())))
                                    .collect();
                                if !adjustments.is_empty() {
                                    self.adjust_players_at_cut(
                                        synthetic_entry,
                                        synthetic_index,
                                        adjustments,
                                        append,
                                    )?;
                                }
                            }
                        }
                        crate::toolbox::LifeOp::Lose(expr) => {
                            let val = self.resolve_inline_value_expr_env(
                                rep,
                                expr,
                                event_amount,
                                inline_env,
                            )?;
                            if val.is_positive() {
                                let adjustments: BTreeMap<_, _> = seats
                                    .into_iter()
                                    .map(|p| (p, LifeAdjustment::Lose(val.clone())))
                                    .collect();
                                if !adjustments.is_empty() {
                                    self.adjust_players_at_cut(
                                        synthetic_entry,
                                        synthetic_index,
                                        adjustments,
                                        append,
                                    )?;
                                }
                            }
                        }
                        crate::toolbox::LifeOp::Set(expr) => {
                            let val = self.resolve_inline_value_expr_env(
                                rep,
                                expr,
                                event_amount,
                                inline_env,
                            )?;
                            let adjustments: BTreeMap<_, _> = seats
                                .into_iter()
                                .map(|p| (p, LifeAdjustment::Set(val.clone())))
                                .collect();
                            if !adjustments.is_empty() {
                                self.adjust_players_at_cut(
                                    synthetic_entry,
                                    synthetic_index,
                                    adjustments,
                                    append,
                                )?;
                            }
                        }
                        crate::toolbox::LifeOp::Drain {
                            amount,
                            gain_to,
                            per_loss,
                        } => {
                            let val = self.resolve_inline_value_expr_env(
                                rep,
                                amount,
                                event_amount,
                                inline_env,
                            )?;
                            if val.is_positive() {
                                let evaluated = self.evaluated_characteristics()?;
                                let cant_change = self.life_total_cant_change_players(&evaluated);
                                let loss_prohibited = self.life_loss_prohibitions();
                                let mut adjustments: BTreeMap<_, _> = BTreeMap::new();
                                let mut total_lost: RulesInteger = 0.into();
                                for p in &seats {
                                    if !cant_change.contains(p) && !loss_prohibited.contains(p) {
                                        adjustments.insert(*p, LifeAdjustment::Lose(val.clone()));
                                        total_lost = total_lost.plus(&val);
                                    }
                                }
                                let gain_amt = if *per_loss { total_lost } else { val.clone() };
                                if gain_amt.is_positive() {
                                    let gainers = self.resolve_inline_players(gain_to, rep)?;
                                    let gainers = if gainers.is_empty() {
                                        vec![rep.controller]
                                    } else {
                                        gainers
                                    };
                                    for g in gainers {
                                        adjustments
                                            .insert(g, LifeAdjustment::Gain(gain_amt.clone()));
                                    }
                                }
                                if !adjustments.is_empty() {
                                    self.adjust_players_at_cut(
                                        synthetic_entry,
                                        synthetic_index,
                                        adjustments,
                                        append,
                                    )?;
                                }
                            }
                        }
                        crate::toolbox::LifeOp::Pay(expr) => {
                            let cost = self
                                .resolve_inline_value_expr_env(rep, expr, event_amount, inline_env)?
                                .max(0.into());
                            let evaluated = self.evaluated_characteristics()?;
                            let mut total_paid = RulesInteger::from(0);
                            for seat in seats {
                                if cost.is_positive()
                                    && self.can_pay_life_at(&evaluated, seat, &cost)
                                {
                                    self.pay_life_at_cut(
                                        seat,
                                        cost.clone(),
                                        cause.clone(),
                                        None,
                                        append,
                                    )?;
                                    total_paid = total_paid.plus(&cost);
                                }
                            }
                            if let Some(src_id) = rep.source
                                && let Some(n) =
                                    total_paid.to_usize().and_then(|v| u32::try_from(v).ok())
                            {
                                self.characteristics.entry_chosen_numbers.insert(src_id, n);
                            }
                            if let Some(binding) = spec.bind_amount {
                                inline_env.int_bindings.insert(binding, total_paid.clone());
                            }
                            inline_env.last_action_count = total_paid.to_usize();
                        }
                        crate::toolbox::LifeOp::GainHalfUnits(_)
                        | crate::toolbox::LifeOp::LoseHalfUnits(_) => {
                            return Err(EffectError::InconsistentProgram);
                        }
                        _ => {}
                    }
                }
                Instruction::MutatePlayer(spec) => {
                    let seats = self.resolve_inline_players_env(&spec.players, rep, inline_env)?;
                    match &spec.op {
                        crate::toolbox::PlayerMutation::LibraryTop(
                            crate::toolbox::LibraryTopAction::Mill(amount),
                        ) => {
                            let val = self
                                .resolve_inline_value_expr_env(
                                    rep,
                                    amount,
                                    event_amount,
                                    inline_env,
                                )?
                                .max(0.into());
                            let mill_seats = if seats.is_empty() {
                                let player = spec
                                    .resolving_player()
                                    .unwrap_or(crate::program::ResolvingPlayer::Controller);
                                vec![self.resolve_replacement_player(player, rep)?]
                            } else {
                                seats
                            };
                            for seat in mill_seats {
                                self.inline_mill_player(seat, &val, cause.clone(), append)?;
                            }
                        }
                        crate::toolbox::PlayerMutation::Counter {
                            kind,
                            amount,
                            pay: false,
                        } => {
                            let val = self
                                .resolve_inline_value_expr_env(
                                    rep,
                                    amount,
                                    event_amount,
                                    inline_env,
                                )?
                                .max(0.into());
                            if val.is_positive() {
                                for seat in seats {
                                    self.inline_add_player_counter(
                                        seat,
                                        *kind,
                                        &val,
                                        cause.clone(),
                                        append,
                                    )?;
                                }
                            }
                        }
                        crate::toolbox::PlayerMutation::LoseAllCounters(kind) => {
                            for seat in seats {
                                self.remove_all_player_counters(
                                    seat,
                                    *kind,
                                    cause.clone(),
                                    append,
                                )?;
                            }
                        }
                        crate::toolbox::PlayerMutation::RemoveSourceEmblem => {
                            if let Some(emblem_id) = inline_env.source_emblem {
                                self.characteristics.emblems.remove(&emblem_id);
                            }
                        }
                        crate::toolbox::PlayerMutation::GameOutcome(
                            crate::toolbox::PlayerGameOutcome::Win,
                        ) => {
                            if let Some(&winner) = seats.first() {
                                let evaluated = self.evaluated_characteristics()?;
                                if self.window.participants().contains(&winner)
                                    && !self.player_cannot_win(&evaluated, winner)?
                                {
                                    let _ = self.record_effect_win(
                                        winner,
                                        rep.source.unwrap_or(ObjectId::SENTINEL),
                                        cause.clone(),
                                        None,
                                        append,
                                    )?;
                                }
                            }
                        }
                        crate::toolbox::PlayerMutation::GameOutcome(
                            crate::toolbox::PlayerGameOutcome::Lose,
                        ) => {
                            let evaluated = self.evaluated_characteristics()?;
                            let mut losing = BTreeSet::new();
                            for seat in seats {
                                if self.window.participants().contains(&seat)
                                    && !self.player_cannot_lose(&evaluated, seat, false)?
                                    && !self.try_replace_player_loss(
                                        &evaluated,
                                        seat,
                                        cause.clone(),
                                        append,
                                    )?
                                {
                                    losing.insert(seat);
                                }
                            }
                            if !losing.is_empty() {
                                let before = self.rules_snapshot(None)?;
                                let mut occs = Vec::with_capacity(losing.len());
                                for &seat in &losing {
                                    self.state_based_losses.insert(seat);
                                    occs.push(RulesOccurrence::PlayerLost {
                                        player: seat,
                                        reasons: [crate::occurrence::PlayerLossReason::Effect]
                                            .into(),
                                    });
                                }
                                self.emit_from(cause.clone(), &before, None, append, |_, _, _| {
                                    Ok(occs)
                                })?;
                            }
                        }
                        crate::toolbox::PlayerMutation::TurnFlow(
                            op @ (crate::toolbox::TurnFlowOp::TakeExtraTurn
                            | crate::toolbox::TurnFlowOp::TakeExtraTurnNoSchemes),
                        ) => {
                            let schemes_cant_be_set_in_motion =
                                matches!(op, crate::toolbox::TurnFlowOp::TakeExtraTurnNoSchemes);
                            if !seats.is_empty() {
                                let before = self.rules_snapshot(None)?;
                                let mut occs = Vec::with_capacity(seats.len());
                                for seat in seats {
                                    self.extra_turns.push(crate::effects::QueuedExtraTurn {
                                        seat,
                                        schemes_cant_be_set_in_motion,
                                    });
                                    occs.push(RulesOccurrence::ExtraTurnCreated { player: seat });
                                }
                                self.emit_from(cause.clone(), &before, None, append, |_, _, _| {
                                    Ok(occs)
                                })?;
                            }
                        }
                        crate::toolbox::PlayerMutation::Designation(
                            crate::toolbox::PlayerDesignationOp::BecomeMonarch,
                        ) => {
                            if let Some(&seat) = seats.first() {
                                self.become_monarch(
                                    synthetic_entry,
                                    synthetic_index,
                                    seat,
                                    append,
                                )?;
                            }
                        }
                        crate::toolbox::PlayerMutation::RandomEvent(
                            crate::toolbox::RandomEventOp::RollDie { sides, count, .. },
                        ) => {
                            let roller = seats.first().copied().unwrap_or(rep.controller);
                            let raw_n = self.resolve_inline_value_expr_env(
                                rep,
                                count,
                                event_amount,
                                inline_env,
                            )?;
                            let n = if raw_n.is_positive() {
                                raw_n.to_usize().unwrap_or(1).min(64)
                            } else {
                                0
                            };
                            if n > 0 {
                                let evaluated = self.evaluated_characteristics()?;
                                let (extra_ignore_lowest, extra_ignore_highest, _) =
                                    self.count_roll_dice_replacements(&evaluated, roller, false);
                                let total_rolls = n
                                    .saturating_add(extra_ignore_lowest)
                                    .saturating_add(extra_ignore_highest)
                                    .min(64);
                                let side_count = u64::from(sides.get());
                                let src_raw = synthetic_entry.raw();
                                let mut rolls = Vec::with_capacity(total_rolls);
                                for roll_idx in 0..total_rolls {
                                    let mut z = self.revision.wrapping_mul(0x9E37_79B9_7F4A_7C15)
                                        ^ self
                                            .current_turn_number
                                            .wrapping_mul(0xBF58_476D_1CE4_E5B9)
                                        ^ src_raw.wrapping_mul(0x94D0_49BB_1331_11EB)
                                        ^ u64::from(roller.0).wrapping_mul(0xD6E8_FEB8_6659_FD93)
                                        ^ (roll_idx as u64).wrapping_mul(0xA24B_AED4_963E_E407);
                                    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
                                    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
                                    z ^= z >> 31;
                                    let val =
                                        u16::try_from((z % side_count) + 1).unwrap_or(sides.get());
                                    rolls.push(val);
                                }
                                for _ in 0..extra_ignore_lowest {
                                    if rolls.len() <= n {
                                        break;
                                    }
                                    if let Some((min_idx, _)) =
                                        rolls.iter().enumerate().min_by_key(|&(_, &v)| v)
                                    {
                                        rolls.remove(min_idx);
                                    }
                                }
                                for _ in 0..extra_ignore_highest {
                                    if rolls.len() <= n {
                                        break;
                                    }
                                    if let Some((max_idx, _)) =
                                        rolls.iter().enumerate().max_by_key(|&(_, &v)| v)
                                    {
                                        rolls.remove(max_idx);
                                    }
                                }
                                let before = self.rules_snapshot(None)?;
                                let mut occs: Vec<RulesOccurrence> = rolls
                                    .iter()
                                    .map(|&result| RulesOccurrence::DieRolled {
                                        player: roller,
                                        sides: sides.get(),
                                        result,
                                    })
                                    .collect();
                                if !rolls.is_empty() {
                                    occs.push(RulesOccurrence::KeywordActionPerformed {
                                        player: roller,
                                        action: crate::program::PlayerTriggerAction::RolledOneOrMoreDice,
                                    });
                                }
                                self.emit_from(cause.clone(), &before, None, append, |_, _, _| {
                                    Ok(occs.clone())
                                })?;
                                inline_env
                                    .last_die_rolls
                                    .extend(rolls.iter().map(|&val| (sides.get(), val)));
                                let even_cnt = rolls.iter().filter(|&&v| v % 2 == 0).count();
                                let odd_cnt = rolls.len().saturating_sub(even_cnt);
                                self.state_tracks.set(
                                    crate::toolbox::StateTrackKey::Global(
                                        "last_roll_even_count".to_owned(),
                                    ),
                                    crate::toolbox::StateTrackValue::Int(RulesInteger::from_usize(
                                        even_cnt,
                                    )),
                                );
                                self.state_tracks.set(
                                    crate::toolbox::StateTrackKey::Global(
                                        "last_roll_odd_count".to_owned(),
                                    ),
                                    crate::toolbox::StateTrackValue::Int(RulesInteger::from_usize(
                                        odd_cnt,
                                    )),
                                );
                                for v in 1u16..=20 {
                                    let cnt = rolls.iter().filter(|&&r| r == v).count();
                                    self.state_tracks.set(
                                        crate::toolbox::StateTrackKey::Global(format!(
                                            "last_roll_value_{v}"
                                        )),
                                        crate::toolbox::StateTrackValue::Int(
                                            RulesInteger::from_usize(cnt),
                                        ),
                                    );
                                }
                                let distinct_count =
                                    rolls.iter().copied().collect::<BTreeSet<u16>>().len();
                                let rolled_doubles =
                                    i64::from(rolls.len() >= 2 && distinct_count < rolls.len());
                                self.state_tracks.set(
                                    crate::toolbox::StateTrackKey::Global(
                                        "last_roll_doubles".to_owned(),
                                    ),
                                    crate::toolbox::StateTrackValue::Int(RulesInteger::from(
                                        rolled_doubles,
                                    )),
                                );
                                for (idx, &r) in rolls.iter().enumerate() {
                                    self.state_tracks.set(
                                        crate::toolbox::StateTrackKey::Global(format!(
                                            "last_roll_index_{}",
                                            idx + 1
                                        )),
                                        crate::toolbox::StateTrackValue::Int(RulesInteger::from(
                                            i64::from(r),
                                        )),
                                    );
                                }
                            }
                        }
                        crate::toolbox::PlayerMutation::ConjureCards(conjure) => {
                            let raw_count = self.resolve_inline_value_expr_env(
                                rep,
                                &conjure.count,
                                event_amount,
                                inline_env,
                            )?;
                            let count = if raw_count.is_positive() {
                                raw_count.to_usize().unwrap_or(0)
                            } else {
                                0
                            };
                            if count > 0 && !seats.is_empty() {
                                let mut per_seat: Vec<(SeatId, Vec<crate::program::Program>)> =
                                    Vec::with_capacity(seats.len());
                                for &seat in &seats {
                                    let mut progs = Vec::new();
                                    for name in &conjure.card_names {
                                        let program = self
                                            .lookup_conjure_program(name)
                                            .ok_or(EffectError::UnknownConjureCard)?;
                                        for _ in 0..count {
                                            progs.push(program.clone());
                                        }
                                    }
                                    per_seat.push((seat, progs));
                                }
                                for (seat, progs) in per_seat {
                                    for program in progs {
                                        let is_daybound = program.nightbound_back.is_some();
                                        let max_prog_id =
                                            self.programs.keys().next_back().map_or(0, |c| c.0);
                                        let max_obj_id =
                                            self.window.cards().max_card_id().map_or(0, |c| c.0);
                                        let card_id = max_prog_id
                                            .max(max_obj_id)
                                            .checked_add(1)
                                            .map(crate::object_identity::CardId)
                                            .ok_or(EffectError::InconsistentProgram)?;
                                        let dest = match conjure.destination {
                                            crate::toolbox::ConjureDestination::Hand => {
                                                crate::object_identity::ObjectDestination::Hand
                                            }
                                            crate::toolbox::ConjureDestination::Battlefield => {
                                                crate::object_identity::ObjectDestination::Battlefield {
                                                    controller: seat,
                                                }
                                            }
                                            crate::toolbox::ConjureDestination::Graveyard => {
                                                crate::object_identity::ObjectDestination::Graveyard
                                            }
                                            crate::toolbox::ConjureDestination::Exile => {
                                                crate::object_identity::ObjectDestination::Exile
                                            }
                                            crate::toolbox::ConjureDestination::LibraryTop => {
                                                crate::object_identity::ObjectDestination::LibraryTop
                                            }
                                            crate::toolbox::ConjureDestination::LibraryBottom => {
                                                crate::object_identity::ObjectDestination::LibraryBottom
                                            }
                                        };
                                        std::sync::Arc::make_mut(&mut self.programs)
                                            .insert(card_id, program);
                                        let conjured = self.window.conjure_card(
                                            card_id,
                                            seat,
                                            dest,
                                            is_daybound,
                                        )?;
                                        if conjured.zone() == ObjectZone::Battlefield {
                                            self.characteristics
                                                .register_battlefield_entry(conjured.id())?;
                                        }
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Instruction::DrawCards(spec) => {
                    let val = self
                        .resolve_inline_value_expr_env(rep, &spec.amount, event_amount, inline_env)?
                        .max(0.into());
                    let mut drawn_ids = Vec::new();
                    if val.is_positive() {
                        let seats =
                            self.resolve_inline_players_env(&spec.players, rep, inline_env)?;
                        let effect_controller = self
                            .window
                            .resolving()
                            .map(crate::stack_window::StackEntry::controller)
                            .or(Some(rep.controller));
                        for seat in seats {
                            if self.window.participants().contains(&seat) {
                                let journal = self.draw_inline_with_collectors(
                                    seat,
                                    val.clone(),
                                    DrawOrigin::Instruction {
                                        entry: synthetic_entry,
                                        instruction: synthetic_index,
                                    },
                                    effect_controller,
                                    append,
                                )?;
                                for event in &journal.events {
                                    if let crate::draw::DrawEvent::Drawn { after, .. } = event {
                                        drawn_ids.push(after.id());
                                    }
                                }
                                self.inline_replacement_draw_events.extend(journal.events);
                            }
                        }
                    }
                    if !drawn_ids.is_empty() {
                        inline_env.last_moved.clone_from(&drawn_ids);
                    }
                    if let Some(binding) = spec.bind_drawn {
                        inline_env.bindings.insert(binding, drawn_ids);
                    }
                }
                Instruction::MutateObject(spec) => {
                    let candidates =
                        self.eval_inline_object_query(&spec.source, rep, event_amount, inline_env)?;
                    let targets = match &spec.selection {
                        crate::toolbox::ZoneSelection::All => candidates,
                        crate::toolbox::ZoneSelection::Prompt { min, max, .. } => {
                            let min_n = self
                                .resolve_inline_value_expr_env(rep, min, event_amount, inline_env)?
                                .max(0.into())
                                .to_usize()
                                .unwrap_or(0);
                            let max_n = self
                                .resolve_inline_value_expr_env(rep, max, event_amount, inline_env)?
                                .max(0.into())
                                .to_usize()
                                .unwrap_or(candidates.len());
                            let take_n = if min_n > 0 { min_n.min(max_n) } else { max_n }
                                .min(candidates.len());
                            candidates[..take_n].to_vec()
                        }
                        crate::toolbox::ZoneSelection::Random { count, .. } => {
                            let n = self
                                .resolve_inline_value_expr_env(
                                    rep,
                                    count,
                                    event_amount,
                                    inline_env,
                                )?
                                .max(0.into())
                                .to_usize()
                                .unwrap_or(0)
                                .min(candidates.len());
                            candidates[..n].to_vec()
                        }
                    };
                    match &spec.op {
                        crate::toolbox::ObjectMutation::Counters(
                            crate::toolbox::CounterOp::Add { kind, amount },
                        ) => {
                            let val = self
                                .resolve_inline_value_expr_env(
                                    rep,
                                    amount,
                                    event_amount,
                                    inline_env,
                                )?
                                .max(0.into());
                            if val.is_positive() {
                                self.inline_put_permanent_counters(
                                    &targets,
                                    rep.source,
                                    *kind,
                                    &val,
                                    cause.clone(),
                                    append,
                                )?;
                            }
                        }
                        crate::toolbox::ObjectMutation::TapState(
                            crate::toolbox::TapStateOp::Set(tapped),
                        ) => {
                            let eval_for_tap = if *tapped {
                                Some(self.evaluated_characteristics()?)
                            } else {
                                None
                            };
                            let changing: Vec<ObjectId> = targets
                                .into_iter()
                                .filter(|id| {
                                    self.window.cards().get(*id).and_then(GameObject::tapped)
                                        == Some(!*tapped)
                                        && !eval_for_tap.as_ref().is_some_and(|ev| {
                                            ev.get(*id).is_some_and(|o| {
                                                o.cant_become_tapped_except_attacking
                                            })
                                        })
                                })
                                .collect();
                            if !changing.is_empty() {
                                let before = self.rules_snapshot(None)?;
                                let occurrences = if *tapped {
                                    let (window, changes) = self
                                        .window
                                        .record_inline_replacement_status(&changing, true)?;
                                    self.window = window;
                                    occurrence_flow::status_occurrences(
                                        changes,
                                        StatusReason::Effect,
                                    )
                                } else {
                                    let mut untapping = Vec::with_capacity(changing.len());
                                    let mut stun_occurrences = Vec::new();
                                    let eval_untap = self.evaluated_characteristics()?;
                                    for id in changing {
                                        let ctrl = eval_untap
                                            .get(id)
                                            .and_then(|p| p.controller)
                                            .unwrap_or(rep.controller);
                                        if self.try_replace_untap_event(
                                            &eval_untap,
                                            id,
                                            ctrl,
                                            cause.clone(),
                                            append,
                                        )? {
                                            continue;
                                        }
                                        if self
                                            .counters_of_kind(id, CounterKind::Stun)
                                            .is_positive()
                                        {
                                            let prev = self.counters_of_kind(id, CounterKind::Stun);
                                            let after = prev.minus(&1.into());
                                            if let Some(map) = self
                                                .characteristics
                                                .named_permanent_counters_mut(CounterKind::Stun)
                                            {
                                                if after.is_positive() {
                                                    map.insert(id, after.clone());
                                                } else {
                                                    map.remove(&id);
                                                }
                                            }
                                            stun_occurrences.push(
                                                RulesOccurrence::PermanentCounterChanged {
                                                    object: id,
                                                    kind: CounterKind::Stun,
                                                    before: prev,
                                                    after,
                                                },
                                            );
                                        } else {
                                            untapping.push(id);
                                        }
                                    }
                                    let mut occs = if untapping.is_empty() {
                                        Vec::new()
                                    } else {
                                        let (window, changes) = self
                                            .window
                                            .record_inline_replacement_status(&untapping, false)?;
                                        self.window = window;
                                        occurrence_flow::status_occurrences(
                                            changes,
                                            StatusReason::Effect,
                                        )
                                    };
                                    occs.extend(stun_occurrences);
                                    occs
                                };
                                self.emit_from(cause.clone(), &before, None, append, |_, _, _| {
                                    Ok(occurrences)
                                })?;
                            }
                        }
                        crate::toolbox::ObjectMutation::Counters(
                            crate::toolbox::CounterOp::Remove { kind, amount },
                        ) => {
                            let val = self
                                .resolve_inline_value_expr_env(
                                    rep,
                                    amount,
                                    event_amount,
                                    inline_env,
                                )?
                                .max(0.into());
                            let removed = if val.is_positive() {
                                self.inline_remove_permanent_counters(
                                    &targets,
                                    *kind,
                                    Some(&val),
                                    cause.clone(),
                                    append,
                                )?
                            } else {
                                0
                            };
                            inline_env.last_action_count = Some(removed);
                        }
                        crate::toolbox::ObjectMutation::Counters(
                            crate::toolbox::CounterOp::Clear { kind },
                        ) => {
                            let removed = self.inline_remove_permanent_counters(
                                &targets,
                                *kind,
                                None,
                                cause.clone(),
                                append,
                            )?;
                            inline_env.last_action_count = Some(removed);
                        }
                        crate::toolbox::ObjectMutation::RemoveAllMarkedDamage => {
                            let mut cleared = 0usize;
                            for id in targets {
                                let had_dmg = self.damage.remove(&id).is_some();
                                self.damage_by_source.remove(&id);
                                let had_dt = self.deathtouch_damage.remove(&id);
                                if had_dmg || had_dt {
                                    cleared += 1;
                                }
                            }
                            inline_env.last_action_count = Some(cleared);
                            if let Some(binding) = spec.bind_succeeded {
                                inline_env.bool_bindings.insert(binding, cleared > 0);
                            }
                        }
                        crate::toolbox::ObjectMutation::Orientation(
                            crate::toolbox::OrientationOp::Transform,
                        ) => {
                            let transformed = self.transform_objects_with_cause(
                                None,
                                cause.clone(),
                                targets,
                                append,
                            )?;
                            inline_env.last_action_count = Some(transformed);
                            if let Some(binding) = spec.bind_succeeded {
                                inline_env.bool_bindings.insert(binding, transformed > 0);
                            }
                        }
                        crate::toolbox::ObjectMutation::Orientation(
                            crate::toolbox::OrientationOp::TurnFaceDown,
                        ) => {
                            let mut turned = 0usize;
                            for id in targets {
                                let Some(card) = self.window.cards().get(id).cloned() else {
                                    continue;
                                };
                                if card.zone() != ObjectZone::Battlefield
                                    || card.face_down().is_some()
                                    || card.is_token()
                                {
                                    continue;
                                }
                                if card
                                    .card_id()
                                    .and_then(|cid| self.programs.get(&cid))
                                    .is_some_and(|p| {
                                        p.reverse_face().is_some()
                                            || p.modal_back.is_some()
                                            || p.meld_partner.is_some()
                                    })
                                {
                                    continue;
                                }
                                self.window.set_orientation(
                                    id,
                                    Some(crate::face_down::FaceDownKind::Morph),
                                )?;
                                turned += 1;
                            }
                            inline_env.last_action_count = Some(turned);
                        }
                        crate::toolbox::ObjectMutation::Attach(
                            crate::toolbox::AttachOp::ToObject {
                                host,
                                ability: None,
                            },
                        ) => {
                            let hosts =
                                self.eval_inline_object_query(host, rep, event_amount, inline_env)?;
                            let mut attached_count = 0usize;
                            if let Some(&host_id) = hosts.first() {
                                let before = self.rules_snapshot(None)?;
                                let mut changes = Vec::new();
                                for id in targets {
                                    if let Some(occ) = self.attach_if_legal(
                                        synthetic_entry,
                                        id,
                                        TargetRef::Object(host_id),
                                    )? {
                                        changes.push(occ);
                                        attached_count += 1;
                                    }
                                }
                                if !changes.is_empty() {
                                    self.emit_from(
                                        cause.clone(),
                                        &before,
                                        None,
                                        append,
                                        |_, _, _| Ok(changes),
                                    )?;
                                }
                            }
                            inline_env.last_action_count = Some(attached_count);
                        }
                        crate::toolbox::ObjectMutation::Attach(
                            crate::toolbox::AttachOp::ToPlayer { player },
                        ) => {
                            let players =
                                self.resolve_inline_players_env(player, rep, inline_env)?;
                            let mut attached_count = 0usize;
                            if let Some(&seat) = players.first() {
                                let before = self.rules_snapshot(None)?;
                                let mut changes = Vec::new();
                                for id in targets {
                                    if let Some(occ) = self.attach_if_legal(
                                        synthetic_entry,
                                        id,
                                        TargetRef::Player(seat),
                                    )? {
                                        changes.push(occ);
                                        attached_count += 1;
                                    }
                                }
                                if !changes.is_empty() {
                                    self.emit_from(
                                        cause.clone(),
                                        &before,
                                        None,
                                        append,
                                        |_, _, _| Ok(changes),
                                    )?;
                                }
                            }
                            inline_env.last_action_count = Some(attached_count);
                        }
                        crate::toolbox::ObjectMutation::Control(
                            crate::toolbox::ControlOp::Gain {
                                controller,
                                duration,
                            },
                        ) => {
                            let new_ctrl = self
                                .resolve_inline_players_env(controller, rep, inline_env)?
                                .into_iter()
                                .next();
                            let affected: BTreeSet<ObjectId> = targets
                                .into_iter()
                                .filter(|id| {
                                    self.window
                                        .cards()
                                        .get(*id)
                                        .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                                })
                                .collect();
                            let mut changed = 0usize;
                            if let Some(seat) = new_ctrl
                                && !affected.is_empty()
                            {
                                let dur = match duration {
                                    crate::characteristics::ResolvedDuration::UntilEndOfTurn => {
                                        crate::characteristics::ResolvedDuration::UntilEndOfTurn
                                    }
                                    crate::characteristics::ResolvedDuration::UntilEndOfCombat => {
                                        crate::characteristics::ResolvedDuration::UntilEndOfCombat
                                    }
                                    crate::characteristics::ResolvedDuration::WhileControllingAbilitySource => {
                                        match rep.source.and_then(|source| {
                                            self.window
                                                .cards()
                                                .get(source)
                                                .and_then(GameObject::control_epoch)
                                                .map(|epoch| (source, epoch))
                                        }) {
                                            Some((source, epoch)) => {
                                                crate::characteristics::ResolvedDuration::WhileSourceControlled {
                                                    source,
                                                    controller: rep.controller,
                                                    epoch,
                                                }
                                            }
                                            None => crate::characteristics::ResolvedDuration::NoStatedDuration,
                                        }
                                    }
                                    _ => crate::characteristics::ResolvedDuration::NoStatedDuration,
                                };
                                changed = affected.len();
                                let before = self.rules_snapshot(None)?;
                                let effect = self.characteristics.add_effect_for_objects(
                                    synthetic_entry,
                                    affected,
                                    crate::characteristics::ResolvedParts(vec![
                                        crate::characteristics::ResolvedPart::Control(seat),
                                    ]),
                                    dur,
                                )?;
                                self.emit_from(
                                    cause.clone(),
                                    &before,
                                    None,
                                    append,
                                    |previous, current, _| {
                                        let appearances =
                                            occurrence_flow::characteristic_appearance_changes(
                                                previous,
                                                current,
                                                effect.affected.iter().copied(),
                                            )?;
                                        Ok(vec![RulesOccurrence::ContinuousEffectCreated {
                                            effect,
                                            appearances,
                                        }])
                                    },
                                )?;
                            }
                            inline_env.last_action_count = Some(changed);
                        }
                        crate::toolbox::ObjectMutation::StateMarker(
                            crate::toolbox::ObjectStateMarkerOp::PutSticker { kind, .. },
                        ) => {
                            let resolved_kind = *kind;
                            let kind_str = match resolved_kind {
                                crate::toolbox::StickerKind::Any => "any",
                                crate::toolbox::StickerKind::Name => "name",
                                crate::toolbox::StickerKind::Art => "art",
                                crate::toolbox::StickerKind::Ability => "ability",
                                crate::toolbox::StickerKind::PowerToughness => "power_toughness",
                            };
                            let before = self.rules_snapshot(None)?;
                            let mut stickered_ids: Vec<ObjectId> = Vec::new();
                            for id in targets {
                                if self.window.cards().get(id).is_some() {
                                    let sheet_card = {
                                        let deck = self.side_decks.get_mut_or_default(
                                            Some(rep.controller),
                                            crate::toolbox::SideDeckKind::Sticker,
                                        );
                                        deck.active.or_else(|| deck.advance_top())
                                    };
                                    let sticker_val =
                                        if resolved_kind == crate::toolbox::StickerKind::Name {
                                            let name = sheet_card
                                                .and_then(|cid| self.programs.get(&cid))
                                                .and_then(|prog| prog.names.iter().next())
                                                .map(|n| n.as_str().to_owned())
                                                .unwrap_or_else(|| "Name Sticker".to_owned());
                                            crate::toolbox::TagValue::Text(name)
                                        } else {
                                            crate::toolbox::TagValue::Flag(true)
                                        };
                                    if resolved_kind == crate::toolbox::StickerKind::Name
                                        && let crate::toolbox::TagValue::Text(ref name) =
                                            sticker_val
                                    {
                                        self.characteristics
                                            .name_stickers
                                            .entry(id)
                                            .or_default()
                                            .push((name.clone(), None));
                                    }
                                    self.object_tags.set(
                                        id,
                                        crate::toolbox::TagKey::Label(format!(
                                            "sticker:{kind_str}"
                                        )),
                                        sticker_val,
                                    );
                                    self.object_tags.set(
                                        id,
                                        crate::toolbox::TagKey::Label("STICKERED".to_owned()),
                                        crate::toolbox::TagValue::Flag(true),
                                    );
                                    stickered_ids.push(id);
                                }
                            }
                            if !stickered_ids.is_empty() {
                                self.emit_from(cause.clone(), &before, None, append, |_, _, _| {
                                    Ok(stickered_ids
                                        .iter()
                                        .map(|&object| RulesOccurrence::StickerPut {
                                            player: rep.controller,
                                            object,
                                            kind: resolved_kind,
                                        })
                                        .collect())
                                })?;
                            }
                            inline_env.last_action_count = Some(stickered_ids.len());
                        }
                        crate::toolbox::ObjectMutation::StateMarker(
                            crate::toolbox::ObjectStateMarkerOp::StoreChosenDieResults {
                                count,
                                choice_binding,
                            },
                        ) => {
                            let choice_text = choice_binding
                                .and_then(|slot| inline_env.text_bindings.get(&slot))
                                .map(String::as_str);
                            let chosen = super::toolbox_exec::mutate::select_chosen_die_results(
                                &inline_env.last_die_rolls,
                                usize::from(*count),
                                choice_text,
                            );
                            for id in targets {
                                self.characteristics.clear_stored_die_results(id);
                                for &(sides, val) in &chosen {
                                    self.characteristics.store_die_results(id, sides, &[val]);
                                }
                            }
                            inline_env.last_action_count = Some(chosen.len());
                        }
                        _ => {}
                    }
                }
                Instruction::ApplyContinuous(spec) => {
                    if let Some(emblem_players) = &spec.as_emblem {
                        let definition = match &spec.payload {
                            crate::toolbox::ContinuousPayload::Emblem(def) => (**def).clone(),
                            crate::toolbox::ContinuousPayload::Static(rule) => {
                                let label = spec
                                    .emblem_label
                                    .clone()
                                    .unwrap_or_else(|| "Emblem".to_owned());
                                crate::emblem::EmblemDefinition::Authored {
                                    label,
                                    continuous: vec![(**rule).clone()],
                                    static_conditions: std::collections::BTreeMap::new(),
                                    triggered: Vec::new(),
                                    activated: Vec::new(),
                                    mana: Vec::new(),
                                }
                            }
                            _ => return Err(EffectError::InconsistentProgram),
                        };
                        let seats =
                            self.resolve_inline_players_env(emblem_players, rep, inline_env)?;
                        if !seats.is_empty() {
                            let before = self.rules_snapshot(None)?;
                            let mut created = Vec::new();
                            for seat in seats {
                                let emblem = self
                                    .characteristics
                                    .create_emblem(seat, definition.clone())?;
                                created.push(RulesOccurrence::EmblemCreated { emblem });
                            }
                            self.emit_from(cause.clone(), &before, None, append, |_, _, _| {
                                Ok(created)
                            })?;
                        }
                        pc += 1;
                        continue;
                    }
                    match &spec.payload {
                        crate::toolbox::ContinuousPayload::TemporaryRule(rule) => {
                            match rule.as_ref() {
                                crate::program::TemporaryRuleKind::DamageCantBePrevented => {
                                    self.damage_state.prevention_disallowed_this_turn = true;
                                }
                                crate::program::TemporaryRuleKind::SourceDamageCantBePrevented => {
                                    if let Some(src) = rep.source {
                                        self.damage_state
                                            .unpreventable_sources_this_turn
                                            .insert(crate::damage::DamageSourceId::Object(src));
                                    }
                                }
                                crate::program::TemporaryRuleKind::TemporaryStatic {
                                    ability,
                                    condition: None,
                                    one_shot: false,
                                    ..
                                } if matches!(
                            ability.as_ref(),
                            StaticContinuousAbility::DrawRule {
                                rule: crate::characteristics::StaticDrawRule::NoMaximumHandSize,
                                ..
                            }
                        ) =>
                                {
                                    let ts = self.characteristics.allocate_timestamp();
                                    self.characteristics
                                        .no_max_hand_size_players
                                        .insert(rep.controller, ts);
                                }
                                crate::program::TemporaryRuleKind::TemporaryPlayerRestriction {
                                    players,
                                    kind:
                                        crate::program::TempPlayerRestrictionKind::RevealedCardCantBePlayed,
                                } => {
                                    let seats = self.resolve_inline_players_env(
                                        &crate::toolbox::PlayerSelector::Group(*players),
                                        rep,
                                        inline_env,
                                    )?;
                                    let objects: BTreeSet<ObjectId> = match &spec.selector {
                                        Some(query) => self
                                            .eval_inline_object_query(
                                                query,
                                                rep,
                                                event_amount,
                                                inline_env,
                                            )?
                                            .into_iter()
                                            .collect(),
                                        None => inline_env.subject.into_iter().collect(),
                                    };
                                    let duration = match &spec.duration {
                                        crate::characteristics::ResolvedDuration::UntilPlayerSelectorNextTurn(
                                            sel,
                                        ) => {
                                            let player = self
                                                .resolve_inline_players_env(sel, rep, inline_env)?
                                                .into_iter()
                                                .next()
                                                .unwrap_or(rep.affected_player);
                                            crate::characteristics::ResolvedDuration::UntilPlayerNextTurn {
                                                player,
                                                created_in_turn: self.current_turn_number,
                                            }
                                        }
                                        other => other.clone(),
                                    };
                                    let rule_id = self.next_temp_rule_id;
                                    self.next_temp_rule_id = self.next_temp_rule_id.wrapping_add(1);
                                    let timestamp = self.characteristics.allocate_timestamp();
                                    self.temporary_rules.push(super::ActiveTemporaryRule {
                                        id: rule_id,
                                        controller: rep.controller,
                                        source_object: rep.source,
                                        source_damage: None,
                                        source_entry: None,
                                        rule: (**rule).clone(),
                                        duration,
                                        resolved_players: seats.into_iter().collect(),
                                        resolved_objects: objects,
                                        target: inline_env.target,
                                        second_target: None,
                                        consumed: false,
                                        spell_cast_baselines: BTreeMap::new(),
                                        chosen_card_name: None,
                                        chosen_damage_sources: None,
                                        timestamp,
                                    });
                                }
                                crate::program::TemporaryRuleKind::TemporaryStatic {
                                    players,
                                    choose_damage_source: false,
                                    ..
                                } => {
                                    let resolved_players: BTreeSet<SeatId> = match players {
                                        Some(p) => self
                                            .resolve_inline_players_env(
                                                &crate::toolbox::PlayerSelector::Group(*p),
                                                rep,
                                                inline_env,
                                            )?
                                            .into_iter()
                                            .collect(),
                                        None => BTreeSet::new(),
                                    };
                                    let duration = match &spec.duration {
                                        crate::characteristics::ResolvedDuration::UntilControllerNextTurn => {
                                            crate::characteristics::ResolvedDuration::UntilPlayerNextTurn {
                                                player: rep.controller,
                                                created_in_turn: self.current_turn_number,
                                            }
                                        }
                                        crate::characteristics::ResolvedDuration::ThroughControllerNextTurn => {
                                            crate::characteristics::ResolvedDuration::ThroughNextTurn {
                                                player: rep.controller,
                                                created_in_turn: self.current_turn_number,
                                            }
                                        }
                                        crate::characteristics::ResolvedDuration::UntilControllerNextEndStep => {
                                            crate::characteristics::ResolvedDuration::UntilPlayerNextEndStep {
                                                player: rep.controller,
                                            }
                                        }
                                        crate::characteristics::ResolvedDuration::UntilPlayerSelectorNextTurn(
                                            sel,
                                        ) => {
                                            let player = self
                                                .resolve_inline_players_env(sel, rep, inline_env)?
                                                .into_iter()
                                                .next()
                                                .unwrap_or(rep.affected_player);
                                            crate::characteristics::ResolvedDuration::UntilPlayerNextTurn {
                                                player,
                                                created_in_turn: self.current_turn_number,
                                            }
                                        }
                                        other => other.clone(),
                                    };
                                    let rule_id = self.next_temp_rule_id;
                                    self.next_temp_rule_id = self.next_temp_rule_id.wrapping_add(1);
                                    let timestamp = self.characteristics.allocate_timestamp();
                                    self.temporary_rules.push(super::ActiveTemporaryRule {
                                        id: rule_id,
                                        controller: rep.controller,
                                        source_object: rep.source,
                                        source_damage: None,
                                        source_entry: None,
                                        rule: (**rule).clone(),
                                        duration,
                                        resolved_players,
                                        resolved_objects: BTreeSet::new(),
                                        target: inline_env.target,
                                        second_target: None,
                                        consumed: false,
                                        spell_cast_baselines: BTreeMap::new(),
                                        chosen_card_name: None,
                                        chosen_damage_sources: None,
                                        timestamp,
                                    });
                                }
                                _ => {}
                            }
                        }
                        crate::toolbox::ContinuousPayload::PlayPermission {
                            player,
                            cast_only,
                            free,
                            any_color,
                            any_type,
                            impulse_duration,
                            exile_if_would_go_to_graveyard,
                            cost_reduction,
                            owner_only,
                        } => {
                            let grantee = self
                                .resolve_inline_players(player, rep)?
                                .into_iter()
                                .next()
                                .unwrap_or(rep.controller);
                            let locked_objects = match &spec.selector {
                                Some(query) => self.eval_inline_object_query(
                                    query,
                                    rep,
                                    event_amount,
                                    inline_env,
                                )?,
                                None => Vec::new(),
                            };
                            let fallback_duration = match spec.duration {
                            crate::characteristics::ResolvedDuration::UntilEndOfTurn
                            | crate::characteristics::ResolvedDuration::UntilEndOfCombat => {
                                CardPlayDuration::ThroughTurn
                            }
                            crate::characteristics::ResolvedDuration::ThroughControllerNextTurn => {
                                CardPlayDuration::ThroughNextOwnTurn(grantee)
                            }
                            crate::characteristics::ResolvedDuration::ThroughNextTurn {
                                player,
                                ..
                            } => CardPlayDuration::ThroughNextOwnTurn(player),
                            crate::characteristics::ResolvedDuration::UntilControllerNextTurn => {
                                CardPlayDuration::UntilControllerNextTurn(grantee)
                            }
                            crate::characteristics::ResolvedDuration::UntilPlayerNextTurn {
                                player,
                                ..
                            } => CardPlayDuration::UntilControllerNextTurn(player),
                            _ => CardPlayDuration::WhileInZone,
                        };
                            for obj in locked_objects {
                                let Some(card) = self.window.cards().get(obj) else {
                                    continue;
                                };
                                if card.card_id().is_none() {
                                    continue;
                                }
                                if *owner_only
                                    && self.face_down_exile_viewer(obj).unwrap_or(card.owner())
                                        != grantee
                                {
                                    continue;
                                }
                                let zone = match card.zone() {
                                    ObjectZone::Exile => CardPlayZone::Exile,
                                    ObjectZone::Graveyard(_) => CardPlayZone::Graveyard,
                                    ObjectZone::Hand(_) => CardPlayZone::Hand,
                                    _ => continue,
                                };
                                if *cast_only
                                    && self
                                        .copiable_program(obj)
                                        .is_some_and(|program| program.has_type(CardType::Land))
                                {
                                    continue;
                                }
                                let permission = (obj, grantee);
                                if let Some(imp_dur) = impulse_duration.as_ref() {
                                    if *imp_dur
                                        == crate::program::ImpulsePlayDuration::UntilNextFromSource
                                        && zone == CardPlayZone::Exile
                                        && let Some(source) = rep.source
                                    {
                                        self.exile_play_until_next.insert(source, permission);
                                        if *free {
                                            self.free_exiled_cards.insert(permission);
                                        }
                                        continue;
                                    }
                                    let play_duration =
                                        self.map_impulse_play_duration(imp_dur.clone(), grantee);
                                    self.grant_card_play_permission(CardPlayPermission {
                                        zone,
                                        object: obj,
                                        player: grantee,
                                        duration: play_duration,
                                        any_color: *any_color,
                                        any_type: *any_type,
                                        free: *free,
                                        cast_only: *cast_only,
                                        one_shot_group: None,
                                        alt_cost: None,
                                        exile_if_would_go_to_graveyard:
                                            *exile_if_would_go_to_graveyard,
                                        cost_reduction: cost_reduction.clone(),
                                    });
                                    if *free && zone == CardPlayZone::Exile {
                                        self.free_exiled_cards.insert(permission);
                                    }
                                } else {
                                    self.grant_card_play_permission(CardPlayPermission {
                                        zone,
                                        object: obj,
                                        player: grantee,
                                        duration: fallback_duration.clone(),
                                        any_color: *any_color,
                                        any_type: *any_type,
                                        free: *free,
                                        cast_only: *cast_only,
                                        one_shot_group: None,
                                        alt_cost: None,
                                        exile_if_would_go_to_graveyard:
                                            *exile_if_would_go_to_graveyard,
                                        cost_reduction: cost_reduction.clone(),
                                    });
                                    if *free && zone == CardPlayZone::Exile {
                                        self.free_exiled_cards.insert(permission);
                                    }
                                }
                            }
                        }
                        crate::toolbox::ContinuousPayload::BecomeCopy { donor, exceptions } => {
                            let donors = self.eval_inline_object_query(
                                donor,
                                rep,
                                event_amount,
                                inline_env,
                            )?;
                            if let Some(src) = rep.source
                                && let Some(&donor_id) = donors.first()
                                && let Some(mut donor_prog) =
                                    self.copiable_program(donor_id).cloned()
                            {
                                self.apply_copy_exceptions_with_entry(
                                    &mut donor_prog,
                                    exceptions,
                                    self.copiable_program(src),
                                    None,
                                );
                                let on_battlefield = self
                                    .window
                                    .cards()
                                    .get(src)
                                    .is_some_and(|obj| obj.zone() == ObjectZone::Battlefield);
                                if on_battlefield {
                                    self.characteristics.add_effect_with_condition(
                                        crate::stack_window::StackEntryId::entry_replacement_creator(),
                                        src,
                                        None,
                                        crate::characteristics::ResolvedParts(vec![
                                            crate::characteristics::ResolvedPart::Copy(Box::new(
                                                donor_prog,
                                            )),
                                        ]),
                                        spec.duration.clone(),
                                    )?;
                                } else {
                                    self.prospective_entry_copies.insert(
                                        src,
                                        entry_copy::EntryCopyResult {
                                            definition: Arc::new(donor_prog),
                                            extra_counters: 0,
                                            extra_typed_counters: Vec::new(),
                                            on_copy_rider: None,
                                            until_end_of_turn: matches!(
                                                spec.duration,
                                                crate::characteristics::ResolvedDuration::UntilEndOfTurn
                                            ),
                                            until_turned_face_down: false,
                                        },
                                    );
                                }
                            }
                        }
                        crate::toolbox::ContinuousPayload::ExchangeTextBox { other } => {
                            let first_objs = if let Some(sel) = &spec.selector {
                                self.eval_inline_object_query(sel, rep, event_amount, inline_env)?
                            } else {
                                Vec::new()
                            };
                            let (first_id, second_id) = if let Some(other_q) = other {
                                let b = self
                                    .eval_inline_object_query(
                                        other_q,
                                        rep,
                                        event_amount,
                                        inline_env,
                                    )?
                                    .into_iter()
                                    .next();
                                (first_objs.into_iter().next(), b)
                            } else {
                                let mut iter = first_objs.into_iter();
                                (iter.next(), iter.next())
                            };
                            if let (Some(a), Some(b)) = (first_id, second_id)
                                && a != b
                            {
                                let evaluated = self.evaluated_characteristics()?;
                                let eligible = |id: ObjectId| {
                                    evaluated.get(id).filter(|o| {
                                        o.zone == ObjectZone::Battlefield || rep.source == Some(id)
                                    })
                                };
                                if let (Some(ch_a), Some(ch_b)) = (eligible(a), eligible(b)) {
                                    let snapshot_for = |id: ObjectId, ch: &crate::characteristics::ObjectCharacteristics| {
                                        if ch.zone != ObjectZone::Battlefield
                                            && rep.source == Some(id)
                                            && let Some(prosp) = self.prospective_definition(id)
                                        {
                                            crate::characteristics::TextBoxSnapshot::from_program(
                                                prosp,
                                                id,
                                                ch.abilities.card,
                                            )
                                        } else {
                                            crate::characteristics::TextBoxSnapshot::from_characteristics(ch)
                                        }
                                    };
                                    let snap_a = snapshot_for(a, ch_a);
                                    let snap_b = snapshot_for(b, ch_b);
                                    let part_a =
                                        crate::characteristics::ResolvedPart::WordTextChange(
                                            crate::characteristics::WordTextChange::ReplaceTextBox(
                                                Box::new(snap_b),
                                            ),
                                        );
                                    let part_b =
                                        crate::characteristics::ResolvedPart::WordTextChange(
                                            crate::characteristics::WordTextChange::ReplaceTextBox(
                                                Box::new(snap_a),
                                            ),
                                        );
                                    let dur = match spec.duration {
                                        crate::characteristics::ResolvedDuration::UntilEndOfTurn => {
                                            crate::characteristics::ResolvedDuration::UntilEndOfTurn
                                        }
                                        _ => crate::characteristics::ResolvedDuration::NoStatedDuration,
                                    };
                                    self.characteristics.add_effect_for_objects(
                                        synthetic_entry,
                                        [a].into(),
                                        crate::characteristics::ResolvedParts(vec![part_a]),
                                        dur.clone(),
                                    )?;
                                    self.characteristics.add_effect_for_objects(
                                        synthetic_entry,
                                        [b].into(),
                                        crate::characteristics::ResolvedParts(vec![part_b]),
                                        dur,
                                    )?;
                                }
                            }
                        }
                        crate::toolbox::ContinuousPayload::ResolvedParts(parts_spec) => {
                            let affected: BTreeSet<ObjectId> = if let Some(sel) = &spec.selector {
                                self.eval_inline_object_query(sel, rep, event_amount, inline_env)?
                                    .into_iter()
                                    .filter(|id| {
                                        Some(*id) == rep.source
                                            || self.window.cards().get(*id).is_some_and(|c| {
                                                c.zone() == ObjectZone::Battlefield
                                            })
                                    })
                                    .collect()
                            } else {
                                BTreeSet::new()
                            };
                            if !affected.is_empty() {
                                let mut parts_vec = Vec::with_capacity(parts_spec.0.len());
                                for part in &parts_spec.0 {
                                    match part {
                                        crate::characteristics::ResolvedPartSpec::Abilities(ab) => {
                                            parts_vec.push(crate::characteristics::ResolvedPart::Abilities(ab.clone()));
                                        }
                                        crate::characteristics::ResolvedPartSpec::Type(change) => {
                                            parts_vec.push(crate::characteristics::ResolvedPart::Type(
                                                crate::characteristics::TypeChange {
                                                    land_subtypes: change.land_subtypes.clone(),
                                                    supertypes: change.supertypes.clone(),
                                                    types: change.types.clone(),
                                                    subtypes: match &change.subtypes {
                                                        crate::characteristics::SubtypeOperation::Keep => {
                                                            crate::characteristics::SubtypeOperation::Keep
                                                        }
                                                        crate::characteristics::SubtypeOperation::Add(
                                                            crate::characteristics::InstructionSubtypeOperand::Literal(s),
                                                        ) => crate::characteristics::SubtypeOperation::Add(s.clone()),
                                                        crate::characteristics::SubtypeOperation::Set(
                                                            crate::characteristics::InstructionSubtypeOperand::Literal(s),
                                                        ) => crate::characteristics::SubtypeOperation::Set(s.clone()),
                                                        crate::characteristics::SubtypeOperation::Remove(s) => {
                                                            crate::characteristics::SubtypeOperation::Remove(s.clone())
                                                        }
                                                        _ => crate::characteristics::SubtypeOperation::Keep,
                                                    },
                                                },
                                            ));
                                        }
                                        crate::characteristics::ResolvedPartSpec::SetPT(pt) => {
                                            parts_vec.push(crate::characteristics::ResolvedPart::SetPT(pt.clone()));
                                        }
                                        crate::characteristics::ResolvedPartSpec::SetPTExpr {
                                            power,
                                            toughness,
                                        } => {
                                            let p = self.resolve_inline_value_expr_env(
                                                rep,
                                                power,
                                                event_amount,
                                                inline_env,
                                            )?;
                                            let t = self.resolve_inline_value_expr_env(
                                                rep,
                                                toughness,
                                                event_amount,
                                                inline_env,
                                            )?;
                                            parts_vec.push(
                                                crate::characteristics::ResolvedPart::SetPT(
                                                    crate::characteristics::PowerToughness {
                                                        power: p,
                                                        toughness: t,
                                                    },
                                                ),
                                            );
                                        }
                                        crate::characteristics::ResolvedPartSpec::SetPower(expr) => {
                                            let p = self.resolve_inline_value_expr_env(
                                                rep,
                                                expr,
                                                event_amount,
                                                inline_env,
                                            )?;
                                            parts_vec.push(
                                                crate::characteristics::ResolvedPart::SetPower(p),
                                            );
                                        }
                                        crate::characteristics::ResolvedPartSpec::SetToughness(
                                            expr,
                                        ) => {
                                            let t = self.resolve_inline_value_expr_env(
                                                rep,
                                                expr,
                                                event_amount,
                                                inline_env,
                                            )?;
                                            parts_vec.push(
                                                crate::characteristics::ResolvedPart::SetToughness(
                                                    t,
                                                ),
                                            );
                                        }
                                        crate::characteristics::ResolvedPartSpec::ModifyPT(pt) => {
                                            parts_vec.push(crate::characteristics::ResolvedPart::ModifyPT(pt.clone()));
                                        }
                                        crate::characteristics::ResolvedPartSpec::Color(c) => {
                                            parts_vec.push(crate::characteristics::ResolvedPart::Color(c.clone()));
                                        }
                                        crate::characteristics::ResolvedPartSpec::BlockingRestriction(r) => {
                                            parts_vec.push(crate::characteristics::ResolvedPart::BlockingRestriction(r.clone()));
                                        }
                                        _ => {}
                                    }
                                }
                                let parts = crate::characteristics::ResolvedParts(parts_vec);
                                let dur = match spec.duration {
                                    crate::characteristics::ResolvedDuration::UntilEndOfTurn => {
                                        crate::characteristics::ResolvedDuration::UntilEndOfTurn
                                    }
                                    crate::characteristics::ResolvedDuration::WhileControllingAbilitySource => {
                                        match rep.source.and_then(|source| {
                                            self.window
                                                .cards()
                                                .get(source)
                                                .and_then(GameObject::control_epoch)
                                                .map(|epoch| (source, epoch))
                                        }) {
                                            Some((source, epoch)) => {
                                                crate::characteristics::ResolvedDuration::WhileSourceControlled {
                                                    source,
                                                    controller: rep.controller,
                                                    epoch,
                                                }
                                            }
                                            None => crate::characteristics::ResolvedDuration::NoStatedDuration,
                                        }
                                    }
                                    _ => crate::characteristics::ResolvedDuration::NoStatedDuration,
                                };
                                let all_on_bf = affected.iter().all(|id| {
                                    self.window
                                        .cards()
                                        .get(*id)
                                        .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
                                });
                                let before = self.rules_snapshot(None)?;
                                let effect = self.characteristics.add_effect_for_objects(
                                    synthetic_entry,
                                    affected,
                                    parts,
                                    dur,
                                )?;
                                if all_on_bf {
                                    self.emit_from(
                                        cause.clone(),
                                        &before,
                                        None,
                                        append,
                                        |previous, current, _| {
                                            let appearances =
                                                occurrence_flow::characteristic_appearance_changes(
                                                    previous,
                                                    current,
                                                    effect.affected.iter().copied(),
                                                )?;
                                            Ok(vec![RulesOccurrence::ContinuousEffectCreated {
                                                effect,
                                                appearances,
                                            }])
                                        },
                                    )?;
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Instruction::EmitReflexiveTrigger { body } => {
                    let snapshot = self.rules_snapshot(None)?;
                    let appearance = rep
                        .source
                        .and_then(|source_id| {
                            snapshot.view().appearance(source_id).or_else(|| {
                                self.departed_reflexive_sources.get(&source_id).cloned()
                            })
                        })
                        .or_else(|| {
                            inline_env
                                .subject
                                .and_then(|subj| snapshot.view().appearance(subj))
                        });
                    if let Some(appearance) = appearance {
                        let instance_id = *inline_env
                            .tag_instance_id
                            .get_or_insert_with(|| self.alloc_inline_tag_instance_id());
                        let mut refl_body = body.clone();
                        refl_body.materialize_instance_tags(instance_id);
                        if let Some(subj) = inline_env.subject {
                            disambiguate_inline_delayed_tags_in_body(&mut refl_body, subj);
                        }
                        self.emit_from(cause.clone(), &snapshot, None, append, |_, _, _| {
                            Ok(vec![crate::occurrence::RulesOccurrence::ReflexiveTrigger {
                                source: Box::new(appearance.clone()),
                                controller: rep.controller,
                                body: refl_body.clone(),
                                chosen_x: inline_env
                                    .last_action_count
                                    .map(RulesInteger::from_usize)
                                    .or_else(|| event_amount.cloned()),
                                subject: inline_env.subject,
                                related_player: Some(rep.affected_player),
                            }])
                        })?;
                    }
                }
                Instruction::CreateTokens { creations } => {
                    let created = self.inline_create_tokens(
                        &creations,
                        rep,
                        event_amount,
                        cause.clone(),
                        append,
                    )?;
                    inline_env.created_tokens = created;
                }
                Instruction::ScheduleDelayedEventTrigger {
                    trigger,
                    extra_triggers,
                    grouping,
                    body,
                    expires,
                    once,
                    bind_target,
                    bind_player_target,
                    bind_objects,
                    bind_env_objects,
                } => {
                    if bind_target || bind_player_target {
                        return Err(EffectError::InconsistentProgram);
                    }
                    let bound_targets: Vec<Option<ObjectId>> =
                        if let Some(query) = bind_objects.as_deref() {
                            self.eval_inline_object_query(query, rep, event_amount, inline_env)?
                                .into_iter()
                                .map(Some)
                                .collect()
                        } else {
                            vec![None]
                        };
                    if bind_objects.is_some() && bound_targets.is_empty() {
                        pc += 1;
                        continue;
                    }
                    let mut resolved_env_objects = Vec::with_capacity(bind_env_objects.len());
                    for (slot, query) in &bind_env_objects {
                        let ids =
                            self.eval_inline_object_query(query, rep, event_amount, inline_env)?;
                        resolved_env_objects.push((*slot, ids));
                    }
                    let snapshot = self.rules_snapshot(None)?;
                    let appearance = rep
                        .source
                        .and_then(|src| snapshot.view().appearance(src))
                        .ok_or(EffectError::InconsistentProgram)?;
                    let instance_id = *inline_env
                        .tag_instance_id
                        .get_or_insert_with(|| self.alloc_inline_tag_instance_id());
                    let mut scoped_trigger = (*trigger).clone();
                    if let Some(cond) = &mut scoped_trigger.intervening_if {
                        cond.materialize_instance_tags(instance_id);
                    }
                    let mut scoped_extra = extra_triggers.clone();
                    for extra in &mut scoped_extra {
                        if let Some(cond) = &mut extra.intervening_if {
                            cond.materialize_instance_tags(instance_id);
                        }
                    }
                    let mut scoped_body = (*body).clone();
                    scoped_body.materialize_instance_tags(instance_id);
                    for bound_target in bound_targets {
                        let per_target_expires = match &expires {
                            crate::characteristics::ResolvedDuration::WhileObjectInZone {
                                zone,
                                watched: None,
                            } if bound_target.is_some() => {
                                crate::characteristics::ResolvedDuration::WhileObjectInZone {
                                    zone: *zone,
                                    watched: bound_target,
                                }
                            }
                            other => other.clone(),
                        };
                        self.triggers.delay_event_trigger_grouped(
                            appearance.clone(),
                            rep.controller,
                            scoped_trigger.clone(),
                            scoped_extra.clone(),
                            grouping,
                            scoped_body.clone(),
                            per_target_expires,
                            once,
                            bound_target,
                            None,
                            None,
                            resolved_env_objects.clone(),
                        );
                    }
                }
                Instruction::UpdateStateTrack { key, op } => {
                    let resolved_keys = if matches!(
                        &key.scope,
                        crate::toolbox::StateTrackScope::Object(q)
                            if matches!(q.as_ref(), crate::toolbox::ObjectQuery::Source)
                    ) {
                        rep.source
                            .map(|id| {
                                vec![crate::toolbox::StateTrackKey::Object(id, key.name.clone())]
                            })
                            .unwrap_or_default()
                    } else {
                        self.eval_state_track_keys(rep.controller, None, &key, None)?
                    };
                    match op {
                        crate::toolbox::StateTrackOp::SetInt(expr) => {
                            let v = self.resolve_inline_value_expr_env(
                                rep,
                                &expr,
                                event_amount,
                                inline_env,
                            )?;
                            for k in resolved_keys {
                                if let crate::toolbox::StateTrackKey::Object(id, ref name) = k {
                                    self.characteristics.set_object_state_track_int(
                                        id,
                                        name.clone(),
                                        v.clone(),
                                    );
                                }
                                self.state_tracks
                                    .set(k, crate::toolbox::StateTrackValue::Int(v.clone()));
                            }
                        }
                        crate::toolbox::StateTrackOp::AddInt(expr) => {
                            let delta = self.resolve_inline_value_expr_env(
                                rep,
                                &expr,
                                event_amount,
                                inline_env,
                            )?;
                            for k in resolved_keys {
                                if let crate::toolbox::StateTrackKey::Object(id, ref name) = k {
                                    self.characteristics.add_object_state_track_int(
                                        id,
                                        name.clone(),
                                        &delta,
                                    );
                                }
                                self.state_tracks.add_int(k, &delta);
                            }
                        }
                        crate::toolbox::StateTrackOp::SetBool(b) => {
                            for k in resolved_keys {
                                self.state_tracks
                                    .set(k, crate::toolbox::StateTrackValue::Bool(b));
                            }
                        }
                        crate::toolbox::StateTrackOp::Clear => {
                            for k in resolved_keys {
                                if let crate::toolbox::StateTrackKey::Object(id, ref name) = k {
                                    self.characteristics.clear_object_state_track_int(id, name);
                                }
                                self.state_tracks.clear(&k);
                            }
                        }
                        _ => {}
                    }
                }
                Instruction::RepeatLoop(spec) => {
                    let count = if let Some(ref c) = spec.count {
                        self.resolve_inline_value_expr(rep, c, event_amount)?
                            .to_usize()
                            .unwrap_or(0)
                    } else {
                        1
                    };
                    for _ in 0..count {
                        self.run_inline_replacement_instructions(
                            &spec.body.instructions,
                            rep,
                            event_amount,
                            cause.clone(),
                            append,
                            inline_env,
                            steps,
                        )?;
                        if self.won_by_effect.is_some() || *steps >= 256 {
                            break;
                        }
                    }
                }
                Instruction::ZoneOp(spec) => {
                    let candidates =
                        self.eval_inline_object_query(&spec.source, rep, event_amount, inline_env)?;
                    let (targets, unchosen_ids) = match &spec.selection {
                        crate::toolbox::ZoneSelection::All => (candidates, Vec::new()),
                        crate::toolbox::ZoneSelection::Prompt { min, max, .. } => {
                            let min_n = self
                                .resolve_inline_value_expr_env(rep, min, event_amount, inline_env)?
                                .max(0.into())
                                .to_usize()
                                .unwrap_or(0);
                            let max_n = self
                                .resolve_inline_value_expr_env(rep, max, event_amount, inline_env)?
                                .max(0.into())
                                .to_usize()
                                .unwrap_or(candidates.len());
                            if let Some(end_pc) = optional_end
                                && (candidates.len() < min_n
                                    || (min_n == 0 && candidates.is_empty()))
                            {
                                inline_env.last_moved.clear();
                                inline_env.last_action_count = Some(0);
                                pc = end_pc;
                                optional_end = None;
                                continue;
                            }
                            if matches!(spec.destination, crate::toolbox::ZoneDest::Exile { .. })
                                && spec.bind_succeeded.is_some()
                                && min_n > 0
                                && min_n == max_n
                                && candidates.len() < min_n
                            {
                                (Vec::new(), candidates)
                            } else {
                                let take_n = if min_n > 0 { min_n.min(max_n) } else { max_n }
                                    .min(candidates.len());
                                (candidates[..take_n].to_vec(), candidates[take_n..].to_vec())
                            }
                        }
                        crate::toolbox::ZoneSelection::Random { count, .. } => {
                            let n = self
                                .resolve_inline_value_expr_env(
                                    rep,
                                    count,
                                    event_amount,
                                    inline_env,
                                )?
                                .max(0.into())
                                .to_usize()
                                .unwrap_or(0)
                                .min(candidates.len());
                            (candidates[..n].to_vec(), candidates[n..].to_vec())
                        }
                    };
                    if let Some(src_id) = rep.source
                        && targets.contains(&src_id)
                        && self
                            .window
                            .cards()
                            .get(src_id)
                            .is_some_and(|c| c.zone() == ObjectZone::Stack)
                        && matches!(
                            spec.destination,
                            crate::toolbox::ZoneDest::Graveyard { .. }
                                | crate::toolbox::ZoneDest::Exile { .. }
                                | crate::toolbox::ZoneDest::Hand
                        )
                    {
                        inline_env.entry_redirect = Some(
                            self.zone_dest_to_public_destination(src_id, Some(&spec.destination)),
                        );
                        break;
                    }
                    let pre_move_snapshots = if !targets.is_empty() {
                        let evaluated = self.evaluated_characteristics()?;
                        targets
                            .iter()
                            .filter_map(|&id| self.capture_object_snapshot(id, &evaluated))
                            .collect::<Vec<_>>()
                    } else {
                        Vec::new()
                    };
                    if let Some(slot) = spec.bind_snapshots {
                        inline_env
                            .snapshots
                            .insert(slot, pre_move_snapshots.clone());
                    }
                    if let Some(slot) = spec.bind_moved {
                        inline_env
                            .snapshots
                            .insert(slot, pre_move_snapshots.clone());
                    }
                    inline_env.last_moved_snapshots = pre_move_snapshots;
                    let result_ids: Vec<ObjectId> = match &spec.destination {
                        crate::toolbox::ZoneDest::None => targets,
                        crate::toolbox::ZoneDest::Battlefield {
                            controller: dest_controller,
                            tapped,
                            transformed,
                            entering_counters,
                            attach_to,
                            ..
                        } => {
                            let attach_host = if let Some(attach_q) = attach_to {
                                self.eval_inline_object_query(
                                    attach_q,
                                    rep,
                                    event_amount,
                                    inline_env,
                                )?
                                .into_iter()
                                .next()
                            } else {
                                None
                            };
                            let mut moved_ids = Vec::with_capacity(targets.len());
                            for id in targets {
                                let Some(card_before) = self.window.cards().get(id).cloned() else {
                                    continue;
                                };
                                let dest_ctrl = match dest_controller {
                                    crate::toolbox::ZoneController::Owner => card_before.owner(),
                                    crate::toolbox::ZoneController::Player(sel) => self
                                        .resolve_inline_players_env(sel, rep, inline_env)?
                                        .into_iter()
                                        .next()
                                        .unwrap_or(rep.controller),
                                };
                                let reason = match card_before.zone() {
                                    ObjectZone::Hand(_) => ZoneReason::HandToBattlefield,
                                    ObjectZone::Exile => ZoneReason::ExileToBattlefield,
                                    ObjectZone::Graveyard(_) => {
                                        ZoneReason::ReturnFromGraveyardToBattlefield
                                    }
                                    ObjectZone::Library(_) => ZoneReason::LookTopToBattlefield,
                                    _ => ZoneReason::PermanentResolution,
                                };
                                let before_entry = self.rules_snapshot(None)?;
                                if let Some(moved) = self.inline_move_object(
                                    id,
                                    ObjectDestination::Battlefield {
                                        controller: dest_ctrl,
                                    },
                                    reason,
                                    cause.clone(),
                                    append,
                                )? {
                                    if *transformed {
                                        self.window.enter_transformed(moved)?;
                                    }
                                    if *tapped {
                                        self.window.enter_tapped(moved)?;
                                    }
                                    self.apply_entry_counters(
                                        &before_entry,
                                        moved,
                                        PowerToughnessCounters::default(),
                                        0,
                                    )?;
                                    if let Some(host_id) = attach_host {
                                        self.characteristics.attach(
                                            moved,
                                            TargetRef::Object(host_id),
                                            true,
                                        )?;
                                        self.queue_as_becomes_attached_choices_now(moved);
                                    }
                                    for (ckind, cexpr) in entering_counters {
                                        let cval = self
                                            .resolve_inline_value_expr_env(
                                                rep,
                                                cexpr,
                                                event_amount,
                                                inline_env,
                                            )?
                                            .max(0.into());
                                        if cval.is_positive() {
                                            self.inline_put_permanent_counters(
                                                &[moved],
                                                None,
                                                *ckind,
                                                &cval,
                                                cause.clone(),
                                                append,
                                            )?;
                                        }
                                    }
                                    moved_ids.push(moved);
                                }
                            }
                            moved_ids
                        }
                        crate::toolbox::ZoneDest::RevealOnly => {
                            let library_cards: Vec<GameObject> = targets
                                .iter()
                                .copied()
                                .filter_map(|id| {
                                    self.window
                                        .cards()
                                        .get(id)
                                        .filter(|c| matches!(c.zone(), ObjectZone::Library(_)))
                                        .cloned()
                                })
                                .collect();
                            if !library_cards.is_empty() {
                                let before = self.rules_snapshot(None)?;
                                self.emit_from(cause.clone(), &before, None, append, |_, _, _| {
                                    Ok(library_cards
                                        .iter()
                                        .cloned()
                                        .map(|object| RulesOccurrence::LibraryCardRevealed {
                                            object,
                                        })
                                        .collect())
                                })?;
                            }
                            inline_env.revealed = targets.clone();
                            targets
                        }
                        crate::toolbox::ZoneDest::LookOnly { .. } => {
                            inline_env.revealed = targets.clone();
                            targets
                        }
                        crate::toolbox::ZoneDest::Exile {
                            face_down,
                            viewer,
                            link_to_source,
                            link_group,
                            ..
                        } => {
                            let viewer_seat = if let Some(v) = viewer {
                                self.resolve_inline_players(v, rep)?
                                    .into_iter()
                                    .next()
                                    .unwrap_or(rep.controller)
                            } else {
                                rep.controller
                            };
                            let mut moved_ids = Vec::with_capacity(targets.len());
                            for id in targets {
                                if let Some(moved) = self.inline_move_object(
                                    id,
                                    ObjectDestination::Exile,
                                    ZoneReason::ExiledByEffect,
                                    cause.clone(),
                                    append,
                                )? {
                                    moved_ids.push(moved);
                                    if *face_down {
                                        self.face_down_exile.insert(moved, viewer_seat);
                                    }
                                    if *link_to_source && let Some(src) = rep.source {
                                        let linked = self
                                            .characteristics
                                            .linked_exiles
                                            .entry(src)
                                            .or_default();
                                        if !linked.contains(&moved) {
                                            linked.push(moved);
                                        }
                                        self.object_tags.set(
                                            moved,
                                            crate::toolbox::TagKey::LinkedSource(src),
                                            crate::toolbox::TagValue::Object(src),
                                        );
                                    }
                                    if let Some(group) = link_group
                                        && let Some(src) = rep.source
                                    {
                                        self.independent_exile_links
                                            .entry((src, *group))
                                            .or_default()
                                            .insert(moved);
                                    }
                                }
                            }
                            moved_ids
                        }
                        crate::toolbox::ZoneDest::Graveyard { semantics } => {
                            let evaluated = self.evaluated_characteristics()?;
                            let is_destroy = matches!(
                                semantics,
                                crate::toolbox::GraveyardSemantics::Destroy { .. }
                            );
                            let is_discard = matches!(
                                semantics,
                                crate::toolbox::GraveyardSemantics::Discard
                                    | crate::toolbox::GraveyardSemantics::DiscardCost
                            );
                            let mut moved_ids = Vec::with_capacity(targets.len());
                            let mut random_discarders = BTreeSet::new();
                            for id in targets {
                                if is_destroy
                                    && evaluated.get(id).is_some_and(|p| {
                                        p.has_keyword(KeywordAbility::Indestructible)
                                    })
                                {
                                    continue;
                                }
                                if is_discard {
                                    let discarder = self
                                        .window
                                        .cards()
                                        .get(id)
                                        .map_or(rep.affected_player, GameObject::owner);
                                    if let Some(discard_rep) = self.find_event_body_replacement(
                                        &evaluated,
                                        ReplacementEventKind::Discard,
                                        discarder,
                                        &BTreeSet::new(),
                                    )? && !discard_rep.optional
                                        && is_inline_replacement_body_supported(&discard_rep.body)
                                    {
                                        self.execute_inline_replacement_body(
                                            &discard_rep,
                                            cause.clone(),
                                            append,
                                        )?;
                                        continue;
                                    }
                                }
                                let discard_owner = if is_discard {
                                    Some(
                                        self.window
                                            .cards()
                                            .get(id)
                                            .map_or(rep.affected_player, GameObject::owner),
                                    )
                                } else {
                                    None
                                };
                                let reason = match semantics {
                                    crate::toolbox::GraveyardSemantics::Destroy { .. } => {
                                        ZoneReason::Destroyed
                                    }
                                    crate::toolbox::GraveyardSemantics::Sacrifice => {
                                        ZoneReason::Sacrifice {
                                            player: rep.controller,
                                        }
                                    }
                                    crate::toolbox::GraveyardSemantics::Discard
                                    | crate::toolbox::GraveyardSemantics::DiscardCost => {
                                        ZoneReason::Discard {
                                            player: discard_owner.unwrap_or(rep.affected_player),
                                        }
                                    }
                                    _ => ZoneReason::PutLibraryCohortIntoGraveyard,
                                };
                                if let Some(moved) = self.inline_move_object(
                                    id,
                                    ObjectDestination::Graveyard,
                                    reason,
                                    cause.clone(),
                                    append,
                                )? {
                                    if is_discard
                                        && matches!(
                                            spec.selection,
                                            crate::toolbox::ZoneSelection::Random { .. }
                                        )
                                        && let Some(owner) = discard_owner
                                    {
                                        random_discarders.insert(owner);
                                    }
                                    moved_ids.push(moved);
                                }
                            }
                            if !random_discarders.is_empty() {
                                let before = self.rules_snapshot(None)?;
                                self.emit_from(cause.clone(), &before, None, append, |_, _, _| {
                                    Ok(random_discarders
                                        .iter()
                                        .map(|&discarder| {
                                            RulesOccurrence::KeywordActionPerformed {
                                                player: discarder,
                                                action: crate::program::PlayerTriggerAction::DiscardedAtRandom,
                                            }
                                        })
                                        .collect())
                                })?;
                            }
                            if matches!(semantics, crate::toolbox::GraveyardSemantics::Sacrifice)
                                && let Some(src) = rep.source
                                && self.characteristics.entry_chosen_number(src).is_none()
                            {
                                self.characteristics
                                    .record_entry_chosen_number(src, moved_ids.len() as u32);
                            }
                            moved_ids
                        }
                        crate::toolbox::ZoneDest::Hand => {
                            let mut moved_ids = Vec::with_capacity(targets.len());
                            for id in targets {
                                if let Some(moved) = self.inline_move_object(
                                    id,
                                    ObjectDestination::Hand,
                                    ZoneReason::ReturnToOwnersHand,
                                    cause.clone(),
                                    append,
                                )? {
                                    moved_ids.push(moved);
                                }
                            }
                            moved_ids
                        }
                        crate::toolbox::ZoneDest::Library { position } => {
                            let (dest, pl) = match position {
                                crate::toolbox::LibraryOrderPos::Top => {
                                    (ObjectDestination::LibraryTop, LibraryPlacement::Top)
                                }
                                crate::toolbox::LibraryOrderPos::Bottom
                                | crate::toolbox::LibraryOrderPos::BottomRandom
                                | crate::toolbox::LibraryOrderPos::ShuffleInto
                                | crate::toolbox::LibraryOrderPos::ShuffleIntoTransformed => {
                                    (ObjectDestination::LibraryBottom, LibraryPlacement::Bottom)
                                }
                                crate::toolbox::LibraryOrderPos::NthFromTop(expr) => {
                                    let n = self
                                        .resolve_inline_value_expr_env(
                                            rep,
                                            expr,
                                            event_amount,
                                            inline_env,
                                        )?
                                        .to_usize()
                                        .unwrap_or(0);
                                    // NthFromTop is 1-based (1 = top); LibraryFromTop / FromTop are 0-based.
                                    let off = u8::try_from(n.saturating_sub(1)).unwrap_or(u8::MAX);
                                    (
                                        ObjectDestination::LibraryFromTop(off),
                                        LibraryPlacement::FromTop(off),
                                    )
                                }
                                crate::toolbox::LibraryOrderPos::ChoiceTopOrBottom { .. } => {
                                    return Err(EffectError::InconsistentProgram);
                                }
                            };
                            let mut moved_ids = Vec::with_capacity(targets.len());
                            for id in targets {
                                if let Some(moved) = self.inline_move_object(
                                    id,
                                    dest,
                                    ZoneReason::PutIntoOwnersLibrary(pl),
                                    cause.clone(),
                                    append,
                                )? {
                                    moved_ids.push(moved);
                                }
                            }
                            moved_ids
                        }
                        _ => Vec::new(),
                    };
                    if let Some((key, val)) = &spec.tag_moved {
                        let instance_id = *inline_env
                            .tag_instance_id
                            .get_or_insert_with(|| self.alloc_inline_tag_instance_id());
                        if let Some(resolved_key) =
                            key.resolve_for_context(rep.source, Some(instance_id))
                        {
                            for &id in &result_ids {
                                self.object_tags.set(id, resolved_key.clone(), val.clone());
                            }
                        }
                    }
                    inline_env.last_moved = result_ids.clone();
                    inline_env.last_action_count = Some(result_ids.len());
                    if let Some(binding) = spec.bind_moved {
                        inline_env.bindings.insert(binding, result_ids.clone());
                    }
                    if let Some(binding) = spec.bind_unchosen {
                        inline_env.bindings.insert(binding, unchosen_ids);
                    }
                    if let Some(binding) = spec.bind_succeeded {
                        inline_env
                            .bool_bindings
                            .insert(binding, !result_ids.is_empty());
                    }
                    if let Some(end_pc) = optional_end
                        && result_ids.is_empty()
                    {
                        pc = end_pc;
                        optional_end = None;
                        continue;
                    }
                }
                Instruction::SearchLibrary { filter } => {
                    let seat = match filter.searcher {
                        ResolvingPlayer::Controller => rep.controller,
                        ResolvingPlayer::UniqueRelatedPlayer => rep.affected_player,
                        _ => return Err(EffectError::InconsistentProgram),
                    };
                    let obj_filter = match &filter.matcher {
                        crate::program::SearchCardMatcher::Any => {
                            Box::new(crate::program::ObjectFilter::any())
                        }
                        crate::program::SearchCardMatcher::Filtered(f) => f.clone(),
                        _ => return Err(EffectError::InconsistentProgram),
                    };
                    let query = crate::toolbox::ObjectQuery::ZoneScan {
                        zone: crate::toolbox::QueryZone::Library(Box::new(
                            crate::toolbox::PlayerSelector::Fixed(seat),
                        )),
                        filter: obj_filter,
                        slice: crate::toolbox::QuerySlice::All,
                    };
                    let candidates =
                        self.eval_inline_object_query(&query, rep, event_amount, inline_env)?;
                    let max_n = match filter.count {
                        crate::program::SearchCount::UpTo(n) => usize::from(n),
                        crate::program::SearchCount::Exact(n) => usize::from(n.get()),
                        _ => return Err(EffectError::InconsistentProgram),
                    };
                    let take_n = max_n.min(candidates.len());
                    let mut moved_ids = Vec::with_capacity(take_n);
                    for id in candidates.into_iter().take(take_n) {
                        if let Some(moved) = self.inline_move_object(
                            id,
                            ObjectDestination::Hand,
                            ZoneReason::SearchToHand,
                            cause.clone(),
                            append,
                        )? {
                            moved_ids.push(moved);
                        }
                    }
                    // CR 701.23b: Emit authoritative SearchedLibrary once for inline search too.
                    let search_before = self.rules_snapshot(None)?;
                    self.emit_from(cause.clone(), &search_before, None, append, |_, _, _| {
                        Ok(vec![RulesOccurrence::KeywordActionPerformed {
                            player: seat,
                            action: crate::program::PlayerTriggerAction::SearchedLibrary,
                        }])
                    })?;
                    inline_env.last_moved = moved_ids.clone();
                    inline_env.last_action_count = Some(moved_ids.len());
                    if let Some(end_pc) = optional_end
                        && moved_ids.is_empty()
                    {
                        pc = end_pc;
                        optional_end = None;
                        continue;
                    }
                }
                Instruction::SetObjectTag { query, key, value } => {
                    let ids =
                        self.eval_inline_object_query(&query, rep, event_amount, inline_env)?;
                    let instance_id = *inline_env
                        .tag_instance_id
                        .get_or_insert_with(|| self.alloc_inline_tag_instance_id());
                    if let Some(resolved_key) =
                        key.resolve_for_context(rep.source, Some(instance_id))
                    {
                        let scoped_key =
                            disambiguate_inline_delayed_tag(&resolved_key, inline_env.subject);
                        for id in ids {
                            match &value {
                                Some(v) => self.object_tags.set(id, scoped_key.clone(), v.clone()),
                                None => {
                                    self.object_tags.remove(id, &scoped_key);
                                }
                            }
                        }
                    }
                }
                Instruction::ScheduleDelayedStepTrigger {
                    step,
                    own_step_only,
                    step_owner,
                    skip_current_turn,
                    expires_end_of_turn,
                    body,
                } => {
                    let snapshot = self.rules_snapshot(None)?;
                    let appearance = rep
                        .source
                        .and_then(|src| snapshot.view().appearance(src))
                        .or_else(|| {
                            inline_env
                                .subject
                                .and_then(|subj| snapshot.view().appearance(subj))
                        })
                        .ok_or(EffectError::InconsistentProgram)?;
                    let resolved_step_owner = match step_owner {
                        Some(player) => self
                            .resolve_inline_players_env(
                                &crate::toolbox::PlayerSelector::Resolving(player),
                                rep,
                                inline_env,
                            )?
                            .into_iter()
                            .next(),
                        None => None,
                    };
                    let min_turn =
                        skip_current_turn.then(|| self.current_turn_number.saturating_add(1));
                    let max_turn = expires_end_of_turn.then_some(self.current_turn_number);
                    let instance_id = *inline_env
                        .tag_instance_id
                        .get_or_insert_with(|| self.alloc_inline_tag_instance_id());
                    let mut scoped_body = *body;
                    scoped_body.materialize_instance_tags(instance_id);
                    if let Some(subj) = inline_env.subject {
                        disambiguate_inline_delayed_tags_in_body(&mut scoped_body, subj);
                    }
                    self.triggers.delay_step_body_with_owner(
                        appearance,
                        rep.controller,
                        step,
                        own_step_only,
                        resolved_step_owner,
                        min_turn,
                        max_turn,
                        Box::new(scoped_body),
                    );
                }
                _ => return Err(EffectError::InconsistentProgram),
            }
            pc += 1;
        }
        Ok(())
    }

    fn inline_resolve_subject(
        &self,
        subject: EffectSubject,
        rep: &EventBodyReplacement,
        event_subject: Option<ObjectId>,
    ) -> Result<Vec<ObjectId>, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        match subject {
            EffectSubject::AbilitySource => Ok(rep
                .source
                .filter(|id| {
                    evaluated
                        .get(*id)
                        .is_some_and(|p| p.zone == ObjectZone::Battlefield)
                })
                .into_iter()
                .collect()),
            EffectSubject::TriggerSubject => Ok(event_subject
                .filter(|id| {
                    evaluated
                        .get(*id)
                        .is_some_and(|p| p.zone == ObjectZone::Battlefield)
                })
                .into_iter()
                .collect()),

            EffectSubject::Matching(filter) => {
                let excluded = BTreeSet::new();
                Ok(evaluated
                    .objects
                    .values()
                    .filter(|p| {
                        p.zone == ObjectZone::Battlefield
                            && self.matches_object_filter(
                                filter,
                                p,
                                rep.controller,
                                rep.source,
                                &excluded,
                                &evaluated,
                            )
                    })
                    .map(|p| p.object)
                    .collect())
            }
            _ => Ok(Vec::new()),
        }
    }

    fn inline_mill_player(
        &mut self,
        player: SeatId,
        amount: &RulesInteger,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if !amount.is_positive() || !self.window.participants().contains(&player) {
            return Ok(());
        }
        let adjusted =
            self.adjusted_library_action_amount(LibraryActionKind::Mill, player, amount.clone())?;
        let count = adjusted
            .to_usize()
            .unwrap_or(usize::MAX)
            .min(self.window.cards().library(player).len());
        if count == 0 {
            return Ok(());
        }
        let cards: Vec<ObjectId> = self.window.cards().library(player)[..count].to_vec();
        for id in cards {
            self.inline_move_object(
                id,
                ObjectDestination::Graveyard,
                ZoneReason::Mill { player },
                cause.clone(),
                append,
            )?;
        }
        Ok(())
    }

    fn inline_move_object(
        &mut self,
        id: ObjectId,
        destination: ObjectDestination,
        reason: ZoneReason,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<Option<ObjectId>, EffectError> {
        if self.window.cards().get(id).is_none() {
            return Ok(None);
        }
        let before = self.rules_snapshot(None)?;
        let (window, movement) = self
            .window
            .record_inline_replacement_move(id, destination)?;
        self.window = window;
        let Some(movement) = movement else {
            return Ok(None);
        };
        let moved_id = movement.after.id();
        if movement.after.zone() == ObjectZone::Battlefield
            && movement.before.zone() != ObjectZone::Battlefield
        {
            self.characteristics
                .register_battlefield_entries(&[moved_id])?;
        }
        self.emit_from(cause, &before, None, append, |old, new, controllers| {
            Ok(vec![zone_occurrence_at(
                old,
                new,
                &movement,
                reason,
                controllers,
            )?])
        })?;
        Ok(Some(moved_id))
    }

    fn inline_remove_permanent_counters(
        &mut self,
        objects: &[ObjectId],
        kind: Option<CounterKind>,
        amount: Option<&RulesInteger>,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<usize, EffectError> {
        if objects.is_empty() || amount.is_some_and(|a| !a.is_positive()) {
            return Ok(0);
        }
        let before = self.rules_snapshot(None)?;
        let mut events = Vec::new();
        let mut total_removed = 0usize;
        for &object in objects {
            if !self
                .window
                .cards()
                .get(object)
                .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
            {
                continue;
            }
            let kinds: Vec<CounterKind> = match kind {
                Some(k) => vec![k],
                None => self
                    .characteristics
                    .present_permanent_counter_kinds(object)
                    .into_iter()
                    .collect(),
            };
            for kind in kinds {
                let current_count = self.counters_of_kind(object, kind);
                if !current_count.is_positive() {
                    continue;
                }
                let to_remove = match amount {
                    Some(cap) if cap < &current_count => cap.clone(),
                    _ => current_count.clone(),
                };
                if !to_remove.is_positive() {
                    continue;
                }
                total_removed = total_removed.saturating_add(to_remove.to_usize().unwrap_or(0));
                match kind {
                    CounterKind::PlusOne | CounterKind::MinusOne => {
                        let prev = self.characteristics.counters(object);
                        let delta = PowerToughnessCounters {
                            plus_one: if kind == CounterKind::PlusOne {
                                to_remove.clone()
                            } else {
                                0.into()
                            },
                            minus_one: if kind == CounterKind::MinusOne {
                                to_remove.clone()
                            } else {
                                0.into()
                            },
                        };
                        let after = self
                            .characteristics
                            .take_power_toughness_counters(object, &delta)
                            .map_err(|_| EffectError::InconsistentProgram)?;
                        events.push(RulesOccurrence::PermanentCounterChanged {
                            object,
                            kind,
                            before: if kind == CounterKind::PlusOne {
                                prev.plus_one
                            } else {
                                prev.minus_one
                            },
                            after: if kind == CounterKind::PlusOne {
                                after.plus_one
                            } else {
                                after.minus_one
                            },
                        });
                    }
                    other => {
                        let after = current_count.minus(&to_remove);
                        if let Some(map) = self.characteristics.named_permanent_counters_mut(other)
                        {
                            if after.is_positive() {
                                map.insert(object, after.clone());
                            } else {
                                map.remove(&object);
                                if other.keyword_counter_ability().is_some() {
                                    self.characteristics
                                        .clear_keyword_counter_grant(object, other);
                                }
                            }
                            events.push(match other {
                                CounterKind::Loyalty => RulesOccurrence::LoyaltyCountersChanged {
                                    object,
                                    before: current_count,
                                    after,
                                },
                                CounterKind::Charge => RulesOccurrence::ChargeCountersChanged {
                                    object,
                                    before: current_count,
                                    after,
                                },
                                CounterKind::Suspect => RulesOccurrence::SuspectCountersChanged {
                                    object,
                                    before: current_count,
                                    after,
                                },
                                _ => RulesOccurrence::PermanentCounterChanged {
                                    object,
                                    kind: other,
                                    before: current_count,
                                    after,
                                },
                            });
                        }
                    }
                }
            }
        }
        if !events.is_empty() {
            self.emit_from(cause, &before, None, append, |_, _, _| Ok(events))?;
        }
        Ok(total_removed)
    }

    fn inline_put_permanent_counters(
        &mut self,
        objects: &[ObjectId],
        as_enters_source: Option<ObjectId>,
        kind: CounterKind,
        amount: &RulesInteger,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if !amount.is_positive() || objects.is_empty() {
            return Ok(());
        }
        let mut on_battlefield = Vec::with_capacity(objects.len());
        for &object in objects {
            if self
                .window
                .cards()
                .get(object)
                .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
            {
                on_battlefield.push(object);
            } else if Some(object) == as_enters_source {
                self.prospective_as_enters_counters
                    .entry(object)
                    .or_default()
                    .push((kind, amount.clone()));
            }
        }
        if on_battlefield.is_empty() {
            return Ok(());
        }
        if kind == CounterKind::PlusOne {
            return self.place_plus_one_counter_amount(
                on_battlefield,
                amount.clone(),
                cause,
                append,
            );
        }
        let objects = &on_battlefield;
        let before = self.rules_snapshot(None)?;
        let mut events = Vec::new();
        for &object in objects {
            if !self
                .window
                .cards()
                .get(object)
                .is_some_and(|c| c.zone() == ObjectZone::Battlefield)
            {
                continue;
            }
            let mult = super::permanent_counters::effect_counter_multiplier(
                &before.view().evaluated,
                object,
            );
            let scaled = amount.times(&mult);
            let ctrl = before
                .view()
                .evaluated
                .get(object)
                .and_then(|p| p.controller)
                .unwrap_or_else(|| self.window.active_player());
            let Some(added) = self.apply_put_counters_event_replacement(
                &before.view().evaluated,
                Some(object),
                ctrl,
                kind,
                &scaled,
                cause.clone(),
                append,
            )?
            else {
                continue;
            };
            if !added.is_positive() {
                continue;
            }
            if kind == CounterKind::MinusOne {
                let prev = self.characteristics.counters(object);
                let delta = PowerToughnessCounters {
                    plus_one: 0.into(),
                    minus_one: added,
                };
                self.characteristics.place_counters(object, &delta)?;
                let after = self.characteristics.counters(object);
                events.push(RulesOccurrence::CountersPlaced {
                    object,
                    before: prev,
                    added: delta,
                    after,
                    before_appearance: Box::new(
                        before
                            .view()
                            .appearance(object)
                            .ok_or(EffectError::InconsistentProgram)?,
                    ),
                    after_appearance: Box::new(
                        self.rules_snapshot(None)?
                            .view()
                            .appearance(object)
                            .ok_or(EffectError::InconsistentProgram)?,
                    ),
                });
            } else if let Some(map) = self.characteristics.named_permanent_counters_mut(kind) {
                let prev = map.get(&object).cloned().unwrap_or_else(|| 0.into());
                let after = prev.plus(&added);
                map.insert(object, after.clone());
                events.push(match kind {
                    CounterKind::Charge => RulesOccurrence::ChargeCountersChanged {
                        object,
                        before: prev,
                        after,
                    },
                    CounterKind::Suspect => RulesOccurrence::SuspectCountersChanged {
                        object,
                        before: prev,
                        after,
                    },
                    _ => RulesOccurrence::PermanentCounterChanged {
                        object,
                        kind,
                        before: prev,
                        after,
                    },
                });
            }
        }
        if !events.is_empty() {
            self.emit_from(cause, &before, None, append, |_, _, _| Ok(events))?;
        }
        Ok(())
    }

    fn inline_add_player_counter(
        &mut self,
        player: SeatId,
        kind: CounterKind,
        amount: &RulesInteger,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        if !amount.is_positive() || !self.window.participants().contains(&player) {
            return Ok(());
        }
        let before = self.rules_snapshot(None)?;
        if self.player_counter_prevented(&before.view().evaluated, player, kind)? {
            return Ok(());
        }
        let Some(effective_amount) = self.apply_put_counters_event_replacement(
            &before.view().evaluated,
            None,
            player,
            kind,
            amount,
            cause.clone(),
            append,
        )?
        else {
            return Ok(());
        };
        let prev = self.player_counters_of_kind(player, kind);
        let after = prev.plus(&effective_amount);
        match kind {
            CounterKind::Poison => {
                self.set_poison_counters(player, after.clone());
            }
            CounterKind::Experience => {
                self.characteristics
                    .experience
                    .insert(player, after.clone());
            }
            other => {
                self.characteristics
                    .player_counters
                    .entry(other)
                    .or_default()
                    .insert(player, after.clone());
            }
        }
        self.emit_from(cause, &before, None, append, |_, _, _| {
            Ok(vec![RulesOccurrence::PlayerCounterChanged {
                player,
                kind,
                before: prev,
                after,
            }])
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn inline_deal_damage(
        &mut self,
        spec: &crate::toolbox::DealDamageSpec,
        rep: &EventBodyReplacement,
        event_amount: Option<&RulesInteger>,
        inline_env: &InlineReplacementEnv,
        synthetic_entry: StackEntryId,
        synthetic_index: usize,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let sources: Vec<Option<ObjectId>> = match &spec.source {
            crate::toolbox::DamageSourceQuery::EntrySource => vec![rep.source],
            crate::toolbox::DamageSourceQuery::Objects(q) => self
                .eval_inline_object_query(q, rep, event_amount, inline_env)?
                .into_iter()
                .map(Some)
                .collect(),
        };
        if sources.is_empty() {
            return Ok(());
        }
        let mut player_recipients: Vec<SeatId> = Vec::new();
        let mut object_recipients: Vec<ObjectId> = Vec::new();
        let excluded_subtypes = BTreeSet::new();
        match &spec.recipients {
            crate::toolbox::DamageTargetQuery::Objects(q) => {
                object_recipients =
                    self.eval_inline_object_query(q, rep, event_amount, inline_env)?;
            }
            crate::toolbox::DamageTargetQuery::Players(p) => {
                player_recipients = self.resolve_inline_players_env(p, rep, inline_env)?;
            }
            crate::toolbox::DamageTargetQuery::Both { objects, players } => {
                object_recipients =
                    self.eval_inline_object_query(objects, rep, event_amount, inline_env)?;
                player_recipients = self.resolve_inline_players_env(players, rep, inline_env)?;
            }
            crate::toolbox::DamageTargetQuery::Targets => match inline_env.target {
                Some(TargetRef::Object(id)) => object_recipients.push(id),
                Some(TargetRef::Player(seat)) => player_recipients.push(seat),
                _ => {}
            },
            crate::toolbox::DamageTargetQuery::BoundTargets(binding) => {
                if let Some(objs) = inline_env.bindings.get(binding) {
                    object_recipients.extend(objs.iter().copied());
                }
                if let Some(seats) = inline_env.player_bindings.get(binding) {
                    player_recipients.extend(seats.iter().copied());
                }
            }
            crate::toolbox::DamageTargetQuery::Relative(rel) => match rel.as_ref() {
                crate::program::DamageRecipientsRef::AbilitySource => {
                    if let Some(src) = rep.source {
                        object_recipients.push(src);
                    }
                }
                crate::program::DamageRecipientsRef::TriggeringObject => {
                    if let Some(subj) = inline_env.subject {
                        object_recipients.push(subj);
                    }
                }
                crate::program::DamageRecipientsRef::LastMoved => {
                    object_recipients.extend(inline_env.last_moved.iter().copied());
                }
                crate::program::DamageRecipientsRef::EachOtherPlayer
                | crate::program::DamageRecipientsRef::EachOtherOpponent => {
                    player_recipients = self
                        .window
                        .apnap_players()?
                        .filter(|s| *s != rep.controller)
                        .collect();
                }
                crate::program::DamageRecipientsRef::EachSourceToItself => {
                    object_recipients.extend(sources.iter().flatten().copied());
                }
                crate::program::DamageRecipientsRef::EachSourceController => {
                    for src in &sources {
                        let seat = src
                            .and_then(|id| evaluated.get(id).and_then(|p| p.controller))
                            .unwrap_or(rep.controller);
                        player_recipients.push(seat);
                    }
                }
                crate::program::DamageRecipientsRef::OtherCreaturesAndEachPlayer => {
                    player_recipients = self.window.apnap_players()?.collect();
                    object_recipients = evaluated
                        .objects
                        .values()
                        .filter(|p| {
                            p.zone == ObjectZone::Battlefield
                                && p.is_creature()
                                && Some(p.object) != rep.source
                        })
                        .map(|p| p.object)
                        .collect();
                }
                crate::program::DamageRecipientsRef::Group(group) => match group {
                    crate::program::DamageGroup::Controller => {
                        player_recipients.push(rep.controller);
                    }
                    crate::program::DamageGroup::RelatedPlayer => {
                        player_recipients.push(rep.affected_player);
                    }
                    crate::program::DamageGroup::AbilitySource => {
                        if let Some(src) = rep.source {
                            object_recipients.push(src);
                        }
                    }
                    crate::program::DamageGroup::Opponents => {
                        player_recipients = self
                            .window
                            .apnap_players()?
                            .filter(|s| *s != rep.controller)
                            .collect();
                    }
                    crate::program::DamageGroup::Players => {
                        player_recipients = self.window.apnap_players()?.collect();
                    }
                    crate::program::DamageGroup::Creatures => {
                        object_recipients = evaluated
                            .objects
                            .values()
                            .filter(|p| p.zone == ObjectZone::Battlefield && p.is_creature())
                            .map(|p| p.object)
                            .collect();
                    }
                    crate::program::DamageGroup::CreaturesWithoutFlying => {
                        object_recipients = evaluated
                            .objects
                            .values()
                            .filter(|p| {
                                p.zone == ObjectZone::Battlefield
                                    && p.is_creature()
                                    && !p.has_keyword(KeywordAbility::Flying)
                            })
                            .map(|p| p.object)
                            .collect();
                    }
                    crate::program::DamageGroup::CreaturesExcept(kind) => {
                        object_recipients = evaluated
                            .objects
                            .values()
                            .filter(|p| {
                                p.zone == ObjectZone::Battlefield
                                    && p.is_creature()
                                    && !p.current_creature_subtypes.contains(kind)
                            })
                            .map(|p| p.object)
                            .collect();
                    }
                    crate::program::DamageGroup::CreaturesOfSubtype(kind) => {
                        object_recipients = evaluated
                            .objects
                            .values()
                            .filter(|p| {
                                p.zone == ObjectZone::Battlefield
                                    && p.is_creature()
                                    && p.current_creature_subtypes.contains(kind)
                            })
                            .map(|p| p.object)
                            .collect();
                    }
                    crate::program::DamageGroup::Filtered(filter) => {
                        object_recipients = evaluated
                            .objects
                            .values()
                            .filter(|p| {
                                p.zone == ObjectZone::Battlefield
                                    && self.matches_object_filter(
                                        *filter,
                                        p,
                                        rep.controller,
                                        rep.source,
                                        &excluded_subtypes,
                                        &evaluated,
                                    )
                            })
                            .map(|p| p.object)
                            .collect();
                    }
                    crate::program::DamageGroup::FilteredAndPlayers { filter, players } => {
                        object_recipients = evaluated
                            .objects
                            .values()
                            .filter(|p| {
                                p.zone == ObjectZone::Battlefield
                                    && self.matches_object_filter(
                                        *filter,
                                        p,
                                        rep.controller,
                                        rep.source,
                                        &excluded_subtypes,
                                        &evaluated,
                                    )
                            })
                            .map(|p| p.object)
                            .collect();
                        player_recipients = self.resolve_inline_players_env(
                            &crate::toolbox::PlayerSelector::Group(*players),
                            rep,
                            inline_env,
                        )?;
                    }
                    crate::program::DamageGroup::AffectedPlayers(players) => {
                        player_recipients = self.resolve_inline_players_env(
                            &crate::toolbox::PlayerSelector::Group(*players),
                            rep,
                            inline_env,
                        )?;
                    }
                    _ => {}
                },
                _ => {}
            },
            _ => return Err(EffectError::InconsistentProgram),
        }

        for src_opt in sources {
            let src_view = src_opt.and_then(|id| evaluated.get(id));
            let amount = match &spec.amount {
                crate::program::DamageAmountSpec::Expr(expr) => self
                    .resolve_inline_value_expr_env(rep, expr, event_amount, inline_env)?
                    .max(0.into()),
                crate::program::DamageAmountSpec::HalfUnits(_)
                | crate::program::DamageAmountSpec::PiUnits(_) => {
                    return Err(EffectError::InconsistentProgram);
                }
                crate::program::DamageAmountSpec::SourcePower => src_view
                    .and_then(|v| v.power_toughness.as_ref())
                    .map_or_else(|| 0.into(), |pt| pt.derived.power.clone().max(0.into())),
                crate::program::DamageAmountSpec::SourceToughness => src_view
                    .and_then(|v| v.power_toughness.as_ref())
                    .map_or_else(|| 0.into(), |pt| pt.derived.toughness.clone().max(0.into())),
            };
            if !amount.is_positive() {
                continue;
            }
            let has_infect = src_view.is_some_and(|v| v.has_keyword(KeywordAbility::Infect));
            let global_wither = evaluated.objects.values().any(|perm| {
                perm.zone == ObjectZone::Battlefield && perm.has_battlefield_rule(|rule| {
                    matches!(
                        rule,
                        crate::characteristics::StaticContinuousAbility::Modifier {
                            rule: crate::characteristics::StaticModifierRule::DamageAsThoughWither,
                            ..
                        }
                    )
                })
            });
            let has_wither =
                global_wither || src_view.is_some_and(|v| v.has_keyword(KeywordAbility::Wither));
            let has_deathtouch =
                src_view.is_some_and(|v| v.has_keyword(KeywordAbility::Deathtouch));
            let src_ctrl = src_view
                .and_then(|v| v.controller)
                .unwrap_or(rep.controller);
            let has_lifelink = src_view.is_some_and(|v| v.has_keyword(KeywordAbility::Lifelink))
                || (self
                    .creature_vocabulary
                    .resolve_label("Knight")
                    .is_some_and(|knight| {
                        src_view.is_some_and(|v| v.current_creature_subtypes.contains(&knight))
                    })
                    && evaluated.objects.values().any(|perm| {
                        perm.zone == ObjectZone::Battlefield
                            && perm.controller == Some(src_ctrl)
                            && perm.has_keyword(KeywordAbility::Knightlifelink)
                    }));
            let has_squirrellink =
                src_view.is_some_and(|v| v.has_keyword(KeywordAbility::Squirrellink));
            let mut lifelink_total = RulesInteger::from(0);

            for &seat in &player_recipients {
                if !self.window.participants().contains(&seat) {
                    continue;
                }
                let player_infect = has_infect
                    || evaluated.controlled_rules(seat, |rule| {
                        matches!(
                            rule,
                            crate::characteristics::StaticContinuousAbility::Modifier {
                                rule: crate::characteristics::StaticModifierRule::DamageToControllerAsInfect,
                                ..
                            }
                        )
                    }) > 0;
                if player_infect {
                    self.inline_add_player_counter(
                        seat,
                        CounterKind::Poison,
                        &amount,
                        cause.clone(),
                        append,
                    )?;
                } else {
                    self.adjust_players_at_cut(
                        synthetic_entry,
                        synthetic_index,
                        BTreeMap::from([(seat, LifeAdjustment::Lose(amount.clone()))]),
                        append,
                    )?;
                }
                self.characteristics
                    .players_dealt_damage_this_turn
                    .insert(seat);
                if let Some(src_id) = src_opt {
                    let (source_types, source_colors, source_subtypes) = if let Some(v) = src_view {
                        let mut tm = crate::program::CardTypeMask::EMPTY;
                        for ct in &v.current_types {
                            tm = tm.with(*ct);
                        }
                        let mut cm = crate::program::ColorMask::EMPTY;
                        for c in &v.current_colors {
                            cm = cm.with(*c);
                        }
                        (tm, cm, v.current_creature_subtypes.clone())
                    } else {
                        (
                            crate::program::CardTypeMask::EMPTY,
                            crate::program::ColorMask::EMPTY,
                            BTreeSet::new(),
                        )
                    };
                    let dmg_u32 = amount
                        .to_usize()
                        .map_or(0u32, |n| u32::try_from(n).unwrap_or(u32::MAX));
                    self.characteristics.turn_damage_records.push(
                        crate::characteristics::TurnDamageRecord {
                            source: src_id,
                            source_controller: Some(src_ctrl),
                            source_owner: self
                                .window
                                .cards()
                                .get(src_id)
                                .map(GameObject::owner)
                                .or_else(|| src_view.map(|v| v.owner))
                                .or_else(|| {
                                    self.departed_damage_sources
                                        .get(&src_id)
                                        .map(|dep| dep.object.owner())
                                }),
                            source_protector: self
                                .characteristics
                                .battle_protectors
                                .get(&src_id)
                                .copied(),
                            source_types,
                            source_colors,
                            source_subtypes,
                            target_player: Some(seat),
                            target_object: None,
                            target_object_controller: None,
                            target_object_owner: None,
                            target_object_protector: None,
                            combat: false,
                            amount: dmg_u32,
                        },
                    );
                    if dmg_u32 > 0 {
                        self.characteristics
                            .record_player_damaged_by_source(src_id, seat, false);
                    }
                }
                self.characteristics
                    .players_dealt_noncombat_damage_this_turn
                    .insert(seat);
                let amt_u32 = amount
                    .to_usize()
                    .map_or(0u32, |n| u32::try_from(n).unwrap_or(u32::MAX));
                let entry_dmg = self
                    .characteristics
                    .damage_dealt_to_player_this_turn
                    .entry(seat)
                    .or_insert(0);
                *entry_dmg = entry_dmg.saturating_add(amt_u32);
                for &other in self.window.participants() {
                    if other != seat {
                        let opp_dmg = self
                            .characteristics
                            .noncombat_damage_dealt_to_opponents_this_turn
                            .entry(other)
                            .or_insert(0);
                        *opp_dmg = opp_dmg.saturating_add(amt_u32);
                    }
                }
                if let Some(history) = &mut self.damage_to_players_this_turn {
                    let total = history.entry(seat).or_insert_with(|| 0.into());
                    *total = total.plus(&amount);
                }
                lifelink_total = lifelink_total.plus(&amount);
            }

            for &obj in &object_recipients {
                let Some(target_view) = evaluated.get(obj) else {
                    continue;
                };
                if target_view.zone != ObjectZone::Battlefield {
                    continue;
                }
                if target_view.is_creature() {
                    if has_infect || has_wither {
                        self.inline_put_permanent_counters(
                            &[obj],
                            None,
                            CounterKind::MinusOne,
                            &amount,
                            cause.clone(),
                            append,
                        )?;
                    } else {
                        let marks = self.damage.entry(obj).or_insert_with(|| 0.into());
                        *marks = marks.plus(&amount);
                    }
                    if has_deathtouch {
                        self.deathtouch_damage.insert(obj);
                    }
                    if spec.exile_if_dies.is_active() {
                        self.damage_exile_until_cleanup
                            .entry(obj)
                            .or_default()
                            .insert((synthetic_entry, synthetic_index));
                    }
                } else if target_view.has_type(CardType::Planeswalker) {
                    self.inline_remove_permanent_counters(
                        &[obj],
                        Some(CounterKind::Loyalty),
                        Some(&amount),
                        cause.clone(),
                        append,
                    )?;
                    if spec.exile_if_dies.is_active() && !spec.exile_if_dies.creature_only() {
                        self.damage_exile_until_cleanup
                            .entry(obj)
                            .or_default()
                            .insert((synthetic_entry, synthetic_index));
                    }
                } else if target_view.has_type(CardType::Battle) {
                    self.inline_remove_permanent_counters(
                        &[obj],
                        Some(CounterKind::Defense),
                        Some(&amount),
                        cause.clone(),
                        append,
                    )?;
                    if spec.exile_if_dies.is_active() && !spec.exile_if_dies.creature_only() {
                        self.damage_exile_until_cleanup
                            .entry(obj)
                            .or_default()
                            .insert((synthetic_entry, synthetic_index));
                    }
                } else {
                    continue;
                }
                let taken = self
                    .characteristics
                    .object_damage_taken_this_turn
                    .entry(obj)
                    .or_insert_with(|| 0.into());
                *taken = taken.plus(&amount);
                if let Some(src_id) = src_opt {
                    self.characteristics
                        .objects_that_dealt_damage_this_turn
                        .insert(src_id);
                    self.characteristics
                        .dealt_damage_by_source_this_game
                        .entry(src_id)
                        .or_default()
                        .insert(obj);
                    let (source_types, source_colors, source_subtypes) = if let Some(v) = src_view {
                        let mut tm = crate::program::CardTypeMask::EMPTY;
                        for ct in &v.current_types {
                            tm = tm.with(*ct);
                        }
                        let mut cm = crate::program::ColorMask::EMPTY;
                        for c in &v.current_colors {
                            cm = cm.with(*c);
                        }
                        (tm, cm, v.current_creature_subtypes.clone())
                    } else {
                        (
                            crate::program::CardTypeMask::EMPTY,
                            crate::program::ColorMask::EMPTY,
                            BTreeSet::new(),
                        )
                    };
                    self.characteristics.turn_damage_records.push(
                        crate::characteristics::TurnDamageRecord {
                            source: src_id,
                            source_controller: Some(src_ctrl),
                            source_owner: self
                                .window
                                .cards()
                                .get(src_id)
                                .map(GameObject::owner)
                                .or_else(|| src_view.map(|v| v.owner))
                                .or_else(|| {
                                    self.departed_damage_sources
                                        .get(&src_id)
                                        .map(|dep| dep.object.owner())
                                }),
                            source_protector: self
                                .characteristics
                                .battle_protectors
                                .get(&src_id)
                                .copied(),
                            source_types,
                            source_colors,
                            source_subtypes,
                            target_player: None,
                            target_object: Some(obj),
                            target_object_controller: target_view.controller,
                            target_object_owner: Some(target_view.owner),
                            target_object_protector: self
                                .characteristics
                                .battle_protectors
                                .get(&obj)
                                .copied(),
                            combat: false,
                            amount: amount
                                .to_usize()
                                .map_or(0u32, |n| u32::try_from(n).unwrap_or(u32::MAX)),
                        },
                    );
                }
                lifelink_total = lifelink_total.plus(&amount);
            }

            if has_lifelink && lifelink_total.is_positive() {
                self.adjust_players_at_cut(
                    synthetic_entry,
                    synthetic_index,
                    BTreeMap::from([(src_ctrl, LifeAdjustment::Gain(lifelink_total.clone()))]),
                    append,
                )?;
            }
            if has_squirrellink
                && lifelink_total.is_positive()
                && self.window.participants().contains(&src_ctrl)
                && let Some(squirrel) = self.creature_vocabulary.resolve_label("Squirrel")
            {
                let mut sq_prog =
                    Program::creature(None, 1.into(), 1.into(), [squirrel].into_iter().collect());
                sq_prog.effect_defined_colors =
                    Some(BTreeSet::from([crate::characteristics::Color::Green]));
                if let Ok(def) = crate::token::TokenDefinition::new(
                    sq_prog,
                    crate::token::TokenName::Default {
                        ordered_subtypes: vec![crate::token::TokenSubtype::Creature(squirrel)],
                    },
                    &self.creature_vocabulary,
                ) {
                    let mut creation = crate::token::TokenCreation::one(def);
                    creation.amount = crate::program::ValueExpr::literal(
                        i64::try_from(lifelink_total.to_usize().unwrap_or(0)).unwrap_or(i64::MAX),
                    );
                    let tok_rep = EventBodyReplacement {
                        source: rep.source,
                        ability: rep.ability,
                        controller: src_ctrl,
                        affected_player: src_ctrl,
                        optional: false,
                        body: ExecutableBody::new(BodyTarget::None, Vec::new()),
                    };
                    self.inline_create_tokens(&[creation], &tok_rep, None, cause.clone(), append)?;
                }
            }
        }
        Ok(())
    }

    fn inline_create_tokens(
        &mut self,
        creations: &[crate::token::TokenCreation],
        rep: &EventBodyReplacement,
        event_amount: Option<&RulesInteger>,
        cause: EventCause,
        append: &mut RulesJournal,
    ) -> Result<Vec<ObjectId>, EffectError> {
        let before = self.rules_snapshot(None)?;
        let mut inputs = Vec::new();
        let mut tapped_flags = Vec::new();
        for creation in creations {
            let recipients = match creation.recipients {
                TokenRecipients::Controller => vec![rep.controller],
                TokenRecipients::EachPlayer => self.window.apnap_players()?.collect(),
                TokenRecipients::EachOpponent => {
                    let opponents = self.opponents_of(rep.controller)?;
                    self.window
                        .apnap_players()?
                        .filter(|s| opponents.contains(s))
                        .collect()
                }
                TokenRecipients::Player(role) => vec![self.resolve_replacement_player(role, rep)?],
                _ => vec![rep.controller],
            };
            let raw_count = self
                .resolve_inline_value_expr(rep, &creation.amount, event_amount)?
                .max(0.into())
                .to_usize()
                .unwrap_or(0);
            let chosen_color = rep.source.and_then(|src| {
                self.characteristics
                    .entry_color_choices
                    .get(&src)
                    .copied()
                    .or_else(|| self.entry_color_choices.get(&src).and_then(|m| m.color()))
            });
            let chosen_creature_type = rep
                .source
                .and_then(|src| self.entry_creature_type_choices.get(&src).copied());
            let mut base_prog = creation
                .definition
                .materialize_with_source_choices(
                    &self.creature_vocabulary,
                    chosen_color,
                    chosen_creature_type,
                )
                .unwrap_or_else(|_| creation.definition.program().clone());
            match &creation.base_size {
                None => {}
                Some(crate::token::TokenSize::AtCreation(expr)) => {
                    let size = self.resolve_inline_value_expr(rep, expr, event_amount)?;
                    if let crate::program::ProgramKind::Permanent(permanent) = &mut base_prog.kind {
                        permanent.printed_pt = Some(
                            crate::characteristics::PowerToughness {
                                power: size.clone(),
                                toughness: size,
                            }
                            .into(),
                        );
                    }
                }
                Some(crate::token::TokenSize::AtCreationPair { power, toughness }) => {
                    let p = self.resolve_inline_value_expr(rep, power, event_amount)?;
                    let t = self.resolve_inline_value_expr(rep, toughness, event_amount)?;
                    if let crate::program::ProgramKind::Permanent(permanent) = &mut base_prog.kind {
                        permanent.printed_pt = Some(
                            crate::characteristics::PowerToughness {
                                power: p,
                                toughness: t,
                            }
                            .into(),
                        );
                    }
                }
                Some(crate::token::TokenSize::AbilitySourceCounters(kind)) => {
                    if let Some(src_id) = rep.source {
                        let count = crate::characteristics::NumericExpression::Counters {
                            source: Some(src_id),
                            kind: *kind,
                        };
                        base_prog.continuous =
                            Some(StaticContinuousAbility::CharacteristicDefining {
                                id: StaticAbilityId(0),
                                parts: crate::characteristics::DefiningParts(vec![
                                    crate::characteristics::DefiningPart::PowerToughness {
                                        power: Some(Box::new(count.clone())),
                                        toughness: Some(Box::new(count)),
                                    },
                                ]),
                            });
                    }
                }
            }
            for creator in recipients {
                if !self.window.participants().contains(&creator) {
                    continue;
                }
                let replaced = self.apply_token_creation_replacements(
                    &before.view().evaluated,
                    creator,
                    raw_count,
                    &base_prog,
                )?;
                match replaced {
                    TokenCreationReplacementOutcome::ReplacedByBody(Some(body_rep)) => {
                        self.execute_inline_replacement_body(&body_rep, cause.clone(), append)?;
                    }
                    TokenCreationReplacementOutcome::ReplacedByBody(None)
                    | TokenCreationReplacementOutcome::OptionalReplace(_)
                    | TokenCreationReplacementOutcome::ChooseOrder(_) => {}
                    TokenCreationReplacementOutcome::Tokens(groups) => {
                        for (tok_prog, tok_count) in groups {
                            let adjusted = self.adjusted_token_count(
                                &before.view().evaluated,
                                creator,
                                tok_count,
                                Some(&tok_prog),
                            )?;
                            for _ in 0..adjusted {
                                inputs.push((creator, tok_prog.clone()));
                                tapped_flags.push(creation.enters_tapped);
                            }
                            if adjusted > 0 {
                                for (bonus_prog, bonus_count) in self.bonus_tokens_for_creation(
                                    &before.view().evaluated,
                                    creator,
                                    adjusted,
                                )? {
                                    for _ in 0..bonus_count {
                                        inputs.push((creator, bonus_prog.clone()));
                                        tapped_flags.push(false);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        let (window, objects) = self.window.record_event_token_creations(
            self.window.revision(),
            inputs,
            &self.creature_vocabulary,
        )?;
        self.window = window;
        let ids: Vec<ObjectId> = objects.iter().map(GameObject::id).collect();
        for (&id, &tapped) in ids.iter().zip(&tapped_flags) {
            if tapped {
                self.window.enter_tapped(id)?;
            }
        }
        self.characteristics.register_battlefield_entries(&ids)?;
        for &id in &ids {
            self.apply_entry_counters(&before, id, PowerToughnessCounters::default(), 0)?;
        }
        self.emit_from(cause, &before, None, append, |_, current, _| {
            objects
                .iter()
                .map(|object| {
                    Ok(RulesOccurrence::TokenCreated {
                        creator: object.owner(),
                        after: Box::new(
                            current
                                .appearance(object.id())
                                .ok_or(EffectError::InconsistentProgram)?,
                        ),
                    })
                })
                .collect()
        })?;
        Ok(ids)
    }

    /// Collect all active `StaticContinuousAbility::ManaReplacement` rules from battlefield
    /// permanents and active temporary static rules.
    fn collect_active_mana_replacements(
        &self,
        evaluated: &EvaluatedCharacteristics,
    ) -> Vec<(
        ObjectId,
        SeatId,
        crate::characteristics::ManaProductionReplacement,
    )> {
        use crate::characteristics::StaticContinuousAbility;
        let mut out = Vec::new();
        for permanent in evaluated.objects.values() {
            if permanent.zone != ObjectZone::Battlefield {
                continue;
            }
            let Some(ctrl) = permanent.controller else {
                continue;
            };
            for ability in permanent.active_battlefield_rules() {
                if let StaticContinuousAbility::ManaReplacement { rule, .. } = ability {
                    out.push((permanent.object, ctrl, rule.as_ref().clone()));
                }
            }
        }
        for active in &self.temporary_rules {
            if let Some(StaticContinuousAbility::ManaReplacement { rule, .. }) =
                self.active_temporary_static(active, evaluated)
            {
                out.push((
                    active.source_object.unwrap_or(ObjectId::SENTINEL),
                    active.controller,
                    (**rule).clone(),
                ));
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn mana_replacement_matches(
        &self,
        evaluated: &EvaluatedCharacteristics,
        rule_owner: (ObjectId, SeatId),
        rule: &crate::characteristics::ManaProductionReplacement,
        mana_source: ObjectId,
        sacrificed_lki: Option<&crate::characteristics::ObjectCharacteristics>,
        actor: SeatId,
        tap_mana: bool,
    ) -> bool {
        let (rule_source, rule_controller) = rule_owner;
        if rule.tap_only && !tap_mana {
            return false;
        }
        let player_ok = match rule.player {
            crate::program::PlayerRelation::Controller => actor == rule_controller,
            crate::program::PlayerRelation::Opponent => actor != rule_controller,
            crate::program::PlayerRelation::AnyParticipant => true,
        };
        if !player_ok {
            return false;
        }
        if let Some(selector) = &rule.source_filter {
            let on_battlefield = evaluated
                .get(mana_source)
                .is_some_and(|o| o.zone == ObjectZone::Battlefield);
            if !on_battlefield && let Some(lki) = sacrificed_lki {
                return crate::characteristics::selector_matches_permanent_lki(
                    self.window.cards(),
                    evaluated,
                    rule_source,
                    rule_controller,
                    selector,
                    lki,
                    &self.name_rules,
                );
            }
            return crate::characteristics::selector_matches_permanent(
                self.window.cards(),
                evaluated,
                rule_source,
                rule_controller,
                selector,
                mana_source,
                &self.name_rules,
            );
        }
        true
    }

    /// Check if an active `ManaReplacementEffect::OverrideAnyColor` applies to a fixed tap-mana
    /// production so the player can interactively choose the replacement color.
    pub(super) fn active_any_color_mana_override(
        &self,
        evaluated: &EvaluatedCharacteristics,
        mana_source: ObjectId,
        actor: SeatId,
        tap_mana: bool,
        total_amount: &RulesInteger,
    ) -> Option<bool> {
        use crate::characteristics::ManaReplacementEffect;
        for (rule_source, rule_controller, rule) in self.collect_active_mana_replacements(evaluated)
        {
            if let ManaReplacementEffect::OverrideAnyColor { override_amount } = rule.effect
                && self.mana_replacement_matches(
                    evaluated,
                    (rule_source, rule_controller),
                    &rule,
                    mana_source,
                    None,
                    actor,
                    tap_mana,
                )
                && rule
                    .min_mana
                    .is_none_or(|min| *total_amount >= RulesInteger::from(i64::from(min)))
            {
                return Some(override_amount);
            }
        }
        None
    }

    /// Returns true if an active `StaticModifierRule::AllPlayersAddMana` replacement is in effect
    /// (e.g. Mana Abundance: "If a player would add mana, instead all players add that mana.").
    pub(super) fn has_all_players_add_mana(&self, evaluated: &EvaluatedCharacteristics) -> bool {
        let is_rule = |ab: &crate::characteristics::StaticContinuousAbility| {
            matches!(
                ab,
                crate::characteristics::StaticContinuousAbility::Modifier {
                    rule: crate::characteristics::StaticModifierRule::AllPlayersAddMana,
                    ..
                }
            )
        };
        if evaluated.objects.values().any(|perm| {
            perm.zone == ObjectZone::Battlefield && perm.active_battlefield_rules().any(is_rule)
        }) {
            return true;
        }
        self.temporary_rules
            .iter()
            .filter_map(|active| self.active_temporary_static(active, evaluated))
            .any(is_rule)
    }

    /// Apply active `StaticContinuousAbility::ManaReplacement` rules to mana about to be added
    /// to a player's mana pool (CR 614.1, 106.12).
    pub(super) fn apply_mana_production_replacements(
        &self,
        evaluated: &EvaluatedCharacteristics,
        mana_source: ObjectId,
        sacrificed_lki: Option<&crate::characteristics::ObjectCharacteristics>,
        actor: SeatId,
        tap_mana: bool,
        mut produced: BTreeMap<crate::mana::ManaType, RulesInteger>,
    ) -> BTreeMap<crate::mana::ManaType, RulesInteger> {
        use crate::characteristics::ManaReplacementEffect;
        if produced.is_empty() {
            return produced;
        }
        let rules = self.collect_active_mana_replacements(evaluated);
        if rules.is_empty() {
            return produced;
        }
        for (rule_source, rule_controller, rule) in rules {
            if !self.mana_replacement_matches(
                evaluated,
                (rule_source, rule_controller),
                &rule,
                mana_source,
                sacrificed_lki,
                actor,
                tap_mana,
            ) {
                continue;
            }
            let total = produced
                .values()
                .fold(RulesInteger::from(0), |acc, n| acc.plus(n));
            if let Some(min) = rule.min_mana
                && total < RulesInteger::from(i64::from(min))
            {
                continue;
            }
            match rule.effect {
                ManaReplacementEffect::Multiply(factor) => {
                    let mult = RulesInteger::from(i64::from(factor));
                    for amount in produced.values_mut() {
                        *amount = amount.times(&mult);
                    }
                }
                ManaReplacementEffect::OverrideType {
                    mana_type,
                    override_amount,
                    colored_only,
                } => {
                    if colored_only {
                        let colourless = produced.remove(&crate::mana::ManaType::Colourless);
                        let colored_total = produced
                            .values()
                            .fold(RulesInteger::from(0), |acc, n| acc.plus(n));
                        produced.clear();
                        if let Some(c) = colourless
                            && c.is_positive()
                        {
                            produced.insert(crate::mana::ManaType::Colourless, c);
                        }
                        if colored_total.is_positive() {
                            let amt = if override_amount {
                                RulesInteger::from(1)
                            } else {
                                colored_total
                            };
                            let entry = produced.entry(mana_type).or_insert_with(|| 0.into());
                            *entry = entry.plus(&amt);
                        }
                    } else {
                        produced.clear();
                        let amt = if override_amount {
                            RulesInteger::from(1)
                        } else {
                            total
                        };
                        if amt.is_positive() {
                            produced.insert(mana_type, amt);
                        }
                    }
                }
                ManaReplacementEffect::BasicLandMap(entries) => {
                    if let Some(source_obj) = evaluated
                        .get(mana_source)
                        .filter(|o| o.zone == ObjectZone::Battlefield)
                        .or(sacrificed_lki)
                        && let Some((_, replacement_type)) = entries.iter().find(|(blt, _)| {
                            source_obj
                                .current_land_subtypes
                                .iter()
                                .any(|lt| lt.basic() == Some(*blt))
                        })
                    {
                        produced.clear();
                        if total.is_positive() {
                            produced.insert(*replacement_type, total);
                        }
                    }
                }
                ManaReplacementEffect::OverrideAnyColor { .. } => {}
                ManaReplacementEffect::OverrideChosenColor { colored_only } => {
                    let chosen = self
                        .characteristics
                        .entry_color_choices
                        .get(&rule_source)
                        .copied();
                    if let Some(color) = chosen {
                        let mana_type = match color {
                            crate::characteristics::Color::White => crate::mana::ManaType::White,
                            crate::characteristics::Color::Blue => crate::mana::ManaType::Blue,
                            crate::characteristics::Color::Black => crate::mana::ManaType::Black,
                            crate::characteristics::Color::Red => crate::mana::ManaType::Red,
                            crate::characteristics::Color::Green => crate::mana::ManaType::Green,
                        };
                        if colored_only {
                            let mut colored_total = RulesInteger::from(0);
                            let mut kept_colorless = RulesInteger::from(0);
                            for (&mt, amt) in &produced {
                                if mt == crate::mana::ManaType::Colourless {
                                    kept_colorless = kept_colorless.plus(amt);
                                } else {
                                    colored_total = colored_total.plus(amt);
                                }
                            }
                            produced.clear();
                            if kept_colorless.is_positive() {
                                produced.insert(crate::mana::ManaType::Colourless, kept_colorless);
                            }
                            if colored_total.is_positive() {
                                produced.insert(mana_type, colored_total);
                            }
                        } else {
                            produced.clear();
                            if total.is_positive() {
                                produced.insert(mana_type, total);
                            }
                        }
                    }
                }
                ManaReplacementEffect::ReplaceSpecificType { from, to } => {
                    if let Some(amt) = produced.remove(&from)
                        && amt.is_positive()
                    {
                        let entry = produced.entry(to).or_insert_with(|| RulesInteger::from(0));
                        *entry = entry.plus(&amt);
                    }
                }
            }
        }
        produced
    }
}

fn disambiguate_inline_delayed_tag(
    key: &crate::toolbox::TagKey,
    subject: Option<ObjectId>,
) -> crate::toolbox::TagKey {
    let Some(subj) = subject else {
        return key.clone();
    };
    match key {
        crate::toolbox::TagKey::Label(label)
            if label.starts_with("v2:delayed:") || label.starts_with("v2:reflexive:") =>
        {
            crate::toolbox::TagKey::Label(format!("{label}:{subj:?}"))
        }
        other => other.clone(),
    }
}

fn disambiguate_inline_delayed_tags_in_query(
    query: &mut crate::toolbox::ObjectQuery,
    subject: ObjectId,
) {
    match query {
        crate::toolbox::ObjectQuery::Tagged { key, .. } => {
            *key = disambiguate_inline_delayed_tag(key, Some(subject));
        }
        crate::toolbox::ObjectQuery::Union(parts) => {
            for part in parts {
                disambiguate_inline_delayed_tags_in_query(part, subject);
            }
        }
        crate::toolbox::ObjectQuery::Difference(left, right) => {
            disambiguate_inline_delayed_tags_in_query(left, subject);
            disambiguate_inline_delayed_tags_in_query(right, subject);
        }
        crate::toolbox::ObjectQuery::Filtered { source, .. }
        | crate::toolbox::ObjectQuery::Take { source, .. } => {
            disambiguate_inline_delayed_tags_in_query(source, subject);
        }
        crate::toolbox::ObjectQuery::Intersect(left, right) => {
            disambiguate_inline_delayed_tags_in_query(left, subject);
            disambiguate_inline_delayed_tags_in_query(right, subject);
        }
        crate::toolbox::ObjectQuery::NameExtremum { source, among, .. } => {
            disambiguate_inline_delayed_tags_in_query(source, subject);
            if let Some(a) = among {
                disambiguate_inline_delayed_tags_in_query(a, subject);
            }
        }
        _ => {}
    }
}

fn disambiguate_inline_delayed_tags_in_body(
    body: &mut crate::program::ExecutableBody,
    subject: ObjectId,
) {
    for ins in &mut body.instructions {
        match ins {
            Instruction::SetObjectTag { query, key, .. } => {
                disambiguate_inline_delayed_tags_in_query(query, subject);
                *key = disambiguate_inline_delayed_tag(key, Some(subject));
            }
            Instruction::ZoneOp(spec) => {
                disambiguate_inline_delayed_tags_in_query(&mut spec.source, subject);
            }
            Instruction::MutateObject(spec) => {
                disambiguate_inline_delayed_tags_in_query(&mut spec.source, subject);
            }
            Instruction::ForEach { query, body, .. } => {
                disambiguate_inline_delayed_tags_in_query(query, subject);
                disambiguate_inline_delayed_tags_in_body(body, subject);
            }
            Instruction::ForEachPlayerQuery { body, .. } => {
                disambiguate_inline_delayed_tags_in_body(body, subject);
            }
            Instruction::DealDamage(spec) => {
                if let crate::toolbox::DamageSourceQuery::Objects(q) = &mut spec.source {
                    disambiguate_inline_delayed_tags_in_query(q, subject);
                }
                match &mut spec.recipients {
                    crate::toolbox::DamageTargetQuery::Objects(q)
                    | crate::toolbox::DamageTargetQuery::Both { objects: q, .. } => {
                        disambiguate_inline_delayed_tags_in_query(q, subject);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
}
