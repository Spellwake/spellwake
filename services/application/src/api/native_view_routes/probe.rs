//! Authoritative thin transport probe route backed directly by `DecisionSession`.
//!
//! Exposes engine-owned interactive queries across:
//! - Combat damage & trample allocation (`DecisionSession::query_combat_damage`)
//! - Multi-step object costs (`DecisionSession::query_object_payment_step` / `query_combat_object_cost_step`)
//! - Mana-input & restricted-lot steps (`DecisionSession::query_mana_input_step`)
//! - Staged reversible mana-tap batch planning (`DecisionSession::plan_staged_mana_commands`)
//! - Constrained target-slot step legality (`DecisionSession::query_target_slot_step`)
//! - Generic decision-choice legality check (`DecisionSession::state().advance(...)`)
//!
//! Zero MTG rules logic lives here: strictly viewer/basis correlation, opaque handle
//! translation via `NativeScope`, and delegation to `crates/engine::decision_session`.
use super::{
    ApiState, IdentifierPath, Page, Request, Response, State, native_delivery_routes, participant,
};
use crate::{
    native_game::{
        NativeBridgeError, NativeReference, NativeScope,
        legal_surface::{
            LegalActionSurface, map_session_error, native_mana_color, session_for, wire_mana_color,
        },
        translate,
    },
    player_wire::{
        CombatAllocation, ManaColor, ManaSpend, PlayerAction, PlayerBasis, PlayerCastSlotOffer,
        PlayerCommand, PlayerHandle, PlayerManaBundle, PlayerManaInput, PlayerObjectCostKind,
        PlayerPayment, PlayerRestrictedManaSpend, PlayerSnapshot, PlayerTarget, PlayerViewRequest,
        RulesCount,
    },
};
use serde::{Deserialize, Serialize};
use spellwake_engine::{
    combat::CombatDamageAssignment,
    damage::DamageRecipient,
    decision_session::{
        CastDivision, CastSlotOffer, CombatDamageReason, ObjectCostKind, ObjectCostStep, PlannedTap,
    },
    game::{DecisionReply, GameCommand, GameInput},
};
use std::collections::BTreeMap;
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct StagedTapWire {
    source: PlayerHandle,
    ability: PlayerHandle,
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Query {
    CombatDamage {
        #[serde(deserialize_with = "crate::identifiers::uuid")]
        viewer_seat_id: Uuid,
        #[serde(deserialize_with = "crate::provider_json::object")]
        basis: PlayerBasis,
        #[serde(deserialize_with = "crate::identifiers::uuid")]
        request_id: Uuid,
        decision: PlayerHandle,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        assignments: Vec<CombatAllocation>,
    },
    ObjectCost {
        #[serde(deserialize_with = "crate::identifiers::uuid")]
        viewer_seat_id: Uuid,
        #[serde(deserialize_with = "crate::provider_json::object")]
        basis: PlayerBasis,
        #[serde(deserialize_with = "crate::identifiers::uuid")]
        request_id: Uuid,
        #[serde(default)]
        source: Option<PlayerHandle>,
        #[serde(default)]
        ability: Option<PlayerHandle>,
        #[serde(default)]
        decision: Option<PlayerHandle>,
        #[serde(default)]
        offer_index: Option<usize>,
        #[serde(default)]
        selected: Vec<PlayerHandle>,
    },
    ManaStep {
        #[serde(deserialize_with = "crate::identifiers::uuid")]
        viewer_seat_id: Uuid,
        #[serde(deserialize_with = "crate::provider_json::object")]
        basis: PlayerBasis,
        #[serde(deserialize_with = "crate::identifiers::uuid")]
        request_id: Uuid,
        source: PlayerHandle,
        ability: PlayerHandle,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        selected_spend: Vec<ManaSpend>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        selected_restricted: Vec<PlayerRestrictedManaSpend>,
        #[serde(default)]
        cost_objects: Option<Vec<PlayerHandle>>,
    },
    ManaPlan {
        #[serde(deserialize_with = "crate::identifiers::uuid")]
        viewer_seat_id: Uuid,
        #[serde(deserialize_with = "crate::provider_json::object")]
        basis: PlayerBasis,
        #[serde(deserialize_with = "crate::identifiers::uuid")]
        request_id: Uuid,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        staged_taps: Vec<StagedTapWire>,
        #[serde(deserialize_with = "crate::provider_json::object")]
        action: Box<PlayerAction>,
        auto_tap: bool,
    },
    TargetStep {
        #[serde(deserialize_with = "crate::identifiers::uuid")]
        viewer_seat_id: Uuid,
        #[serde(deserialize_with = "crate::provider_json::object")]
        basis: PlayerBasis,
        #[serde(deserialize_with = "crate::identifiers::uuid")]
        request_id: Uuid,
        source: PlayerHandle,
        #[serde(default)]
        ability: Option<PlayerHandle>,
        #[serde(default)]
        cost_option_id: Option<String>,
        #[serde(default)]
        chosen_x: Option<u32>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        picked: Vec<PlayerTarget>,
    },
    DecisionCheck {
        #[serde(deserialize_with = "crate::identifiers::uuid")]
        viewer_seat_id: Uuid,
        #[serde(deserialize_with = "crate::provider_json::object")]
        basis: PlayerBasis,
        #[serde(deserialize_with = "crate::identifiers::uuid")]
        request_id: Uuid,
        #[serde(deserialize_with = "crate::provider_json::object")]
        command: Box<PlayerCommand>,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DamageAmountWire {
    source: PlayerHandle,
    amount: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TrampleDeficitWire {
    source: PlayerHandle,
    blocker: PlayerHandle,
    required: RulesCount,
    assigned: RulesCount,
    missing: RulesCount,
}

#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub(super) enum CombatDamageReasonWire {
    InvalidAmount {
        source: PlayerHandle,
    },
    IllegalSource {
        source: PlayerHandle,
    },
    IllegalRecipient {
        source: PlayerHandle,
        recipient: PlayerTarget,
    },
    DuplicateAssignment {
        source: PlayerHandle,
        recipient: PlayerTarget,
    },
    IncorrectTotal {
        source: PlayerHandle,
        expected: RulesCount,
        assigned: RulesCount,
    },
    SingleRecipientOnlyViolation {
        source: PlayerHandle,
    },
    MixedUnblockedAndOrdinaryRoute {
        source: PlayerHandle,
    },
    InsufficientTrample {
        source: PlayerHandle,
        blocker: PlayerHandle,
        required: RulesCount,
        assigned: RulesCount,
    },
}

#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub(super) enum ProbeAnswer {
    CombatDamage {
        basis: PlayerBasis,
        viewer_seat_id: Uuid,
        request_id: Uuid,
        decision: PlayerHandle,
        can_submit: bool,
        suggested_assignments: Vec<CombatAllocation>,
        assigned_totals: Vec<DamageAmountWire>,
        remaining_damage: Vec<DamageAmountWire>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        trample_deficits: Vec<TrampleDeficitWire>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        reasons: Vec<CombatDamageReasonWire>,
    },
    ObjectCost {
        basis: PlayerBasis,
        viewer_seat_id: Uuid,
        request_id: Uuid,
        complete: bool,
        can_submit: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        current_step_index: Option<usize>,
        #[serde(skip_serializing_if = "Option::is_none")]
        current_step_kind: Option<PlayerObjectCostKind>,
        #[serde(skip_serializing_if = "Option::is_none")]
        current_step_count: Option<u16>,
        remaining_in_current_step: usize,
        total_remaining: usize,
        per_step_remaining: Vec<usize>,
        legal_next_candidates: Vec<PlayerHandle>,
    },
    ManaStep {
        basis: PlayerBasis,
        viewer_seat_id: Uuid,
        request_id: Uuid,
        total_required: RulesCount,
        remaining_total: RulesCount,
        can_submit: bool,
        inputs: Vec<PlayerManaInput>,
        #[serde(skip_serializing_if = "Option::is_none")]
        output_bundle: Option<PlayerManaBundle>,
    },
    ManaPlan {
        basis: PlayerBasis,
        viewer_seat_id: Uuid,
        request_id: Uuid,
        valid: bool,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        actions: Vec<PlayerAction>,
    },
    TargetStep {
        basis: PlayerBasis,
        viewer_seat_id: Uuid,
        request_id: Uuid,
        complete: bool,
        can_submit: bool,
        remaining_min: usize,
        remaining_max: usize,
        legal_next_targets: Vec<PlayerTarget>,
    },
    DecisionCheck {
        basis: PlayerBasis,
        viewer_seat_id: Uuid,
        request_id: Uuid,
        can_submit: bool,
    },
}

fn project_recipient(scope: &NativeScope<'_>, recipient: DamageRecipient) -> Option<PlayerTarget> {
    match recipient {
        DamageRecipient::Player(seat) => Some(PlayerTarget::Seat {
            seat_id: scope.app_seat(seat)?,
        }),
        DamageRecipient::Creature(id)
        | DamageRecipient::Planeswalker(id)
        | DamageRecipient::Battle(id) => Some(PlayerTarget::Object {
            handle: scope.handle_of_object(id)?,
        }),
    }
}

fn rules_count(val: spellwake_contracts::RulesInteger) -> Option<RulesCount> {
    RulesCount::try_from(String::from(val)).ok()
}

fn wire_cost_kind(kind: ObjectCostKind) -> PlayerObjectCostKind {
    match kind {
        ObjectCostKind::Reveal => PlayerObjectCostKind::Reveal,
        ObjectCostKind::Sacrifice => PlayerObjectCostKind::Sacrifice,
        ObjectCostKind::Discard => PlayerObjectCostKind::Discard,
        ObjectCostKind::Exile => PlayerObjectCostKind::Exile,
        ObjectCostKind::Return => PlayerObjectCostKind::Return,
        ObjectCostKind::Tap => PlayerObjectCostKind::Tap,
        ObjectCostKind::Untap => PlayerObjectCostKind::Untap,
    }
}

fn native_cost_kind(kind: PlayerObjectCostKind) -> ObjectCostKind {
    match kind {
        PlayerObjectCostKind::Reveal => ObjectCostKind::Reveal,
        PlayerObjectCostKind::Sacrifice => ObjectCostKind::Sacrifice,
        PlayerObjectCostKind::Discard => ObjectCostKind::Discard,
        PlayerObjectCostKind::Exile => ObjectCostKind::Exile,
        PlayerObjectCostKind::Return => ObjectCostKind::Return,
        PlayerObjectCostKind::Tap => ObjectCostKind::Tap,
        PlayerObjectCostKind::Untap => ObjectCostKind::Untap,
    }
}

fn translate_wire_slots(
    scope: &NativeScope<'_>,
    slots: &[PlayerCastSlotOffer],
) -> Option<Vec<CastSlotOffer>> {
    slots
        .iter()
        .map(|slot| {
            let targets = slot
                .targets
                .iter()
                .map(|t| scope.target(t).ok())
                .collect::<Option<Vec<_>>>()?;
            let require_each_of = slot
                .require_each_of
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|t| scope.target(t).ok())
                        .collect::<Option<Vec<_>>>()
                })
                .collect::<Option<Vec<_>>>()?;
            let tuples = slot
                .tuples
                .iter()
                .map(|row| {
                    row.iter()
                        .map(|t| scope.target(t).ok())
                        .collect::<Option<Vec<_>>>()
                })
                .collect::<Option<Vec<_>>>()?;
            let division = match &slot.division {
                Some(div) => Some(CastDivision {
                    total: div.total.clone(),
                    maximum: div.maximum,
                    require_one_of: div
                        .require_one_of
                        .iter()
                        .map(|t| scope.target(t).ok())
                        .collect::<Option<Vec<_>>>()?,
                }),
                None => None,
            };
            Some(CastSlotOffer {
                ask: slot.ask.clone(),
                targets,
                minimum: slot.minimum,
                maximum: slot.maximum,
                group: slot.group,
                division,
                distinct_slots: slot.distinct_slots,
                require_each_of,
                tuples,
                second_target_masks: slot.second_target_masks.clone(),
                third_target_masks: slot.third_target_masks.clone(),
            })
        })
        .collect()
}

impl Query {
    fn header(&self) -> (Uuid, &PlayerBasis, Uuid) {
        match self {
            Self::CombatDamage {
                viewer_seat_id,
                basis,
                request_id,
                ..
            }
            | Self::ObjectCost {
                viewer_seat_id,
                basis,
                request_id,
                ..
            }
            | Self::ManaStep {
                viewer_seat_id,
                basis,
                request_id,
                ..
            }
            | Self::ManaPlan {
                viewer_seat_id,
                basis,
                request_id,
                ..
            }
            | Self::TargetStep {
                viewer_seat_id,
                basis,
                request_id,
                ..
            }
            | Self::DecisionCheck {
                viewer_seat_id,
                basis,
                request_id,
                ..
            } => (*viewer_seat_id, basis, *request_id),
        }
    }

    fn valid(&self, game: Uuid) -> bool {
        let (viewer_seat_id, basis, request_id) = self.header();
        if basis.game_id != game
            || basis.context_id.is_nil()
            || viewer_seat_id.is_nil()
            || request_id.is_nil()
        {
            return false;
        }
        match self {
            Self::DecisionCheck { command, .. } => {
                command.basis == *basis && command.validate().is_ok()
            }
            Self::ManaPlan {
                staged_taps,
                action,
                ..
            } => !staged_taps.is_empty() && staged_taps.len() <= 64 && action.valid(),
            _ => true,
        }
    }

    pub(super) fn resolve(
        &self,
        snapshot: &PlayerSnapshot,
        scope: &NativeScope<'_>,
        surface: Option<&LegalActionSurface>,
    ) -> Result<Option<ProbeAnswer>, NativeBridgeError> {
        let (viewer_seat_id, basis, request_id) = self.header();
        if viewer_seat_id != snapshot.viewer_seat_id
            || viewer_seat_id != scope.viewer_seat_id()
            || *basis != snapshot.basis
            || &snapshot.basis != scope.basis()
        {
            return Ok(None);
        }
        let session = session_for(scope, snapshot);
        match self {
            Self::CombatDamage {
                decision,
                assignments,
                ..
            } => {
                if !snapshot.decisions.iter().any(|d| {
                    d.decision == *decision
                        && d.basis == snapshot.basis
                        && d.responding_seat_ids.contains(&viewer_seat_id)
                }) {
                    return Ok(None);
                }
                let Some(base) = session
                    .query_combat_damage(None)
                    .map_err(map_session_error)?
                else {
                    return Ok(None);
                };
                let native_draft: Option<Vec<CombatDamageAssignment>> = if assignments.is_empty() {
                    None
                } else {
                    let mut out = Vec::with_capacity(assignments.len());
                    for row in assignments {
                        let Ok(src_id) = scope.object(&row.source) else {
                            return Ok(None);
                        };
                        let offered = base
                            .sources
                            .iter()
                            .find(|s| s.source == src_id)
                            .map(|s| s.recipients.as_slice())
                            .unwrap_or(&[]);
                        let recipient = match &row.target {
                            PlayerTarget::Seat { seat_id } => {
                                let Ok(seat) = scope.seat(*seat_id) else {
                                    return Ok(None);
                                };
                                DamageRecipient::Player(seat)
                            }
                            PlayerTarget::Object { handle } => {
                                let Ok(id) = scope.object(handle) else {
                                    return Ok(None);
                                };
                                offered
                                    .iter()
                                    .copied()
                                    .find(|r| match r {
                                        DamageRecipient::Creature(other)
                                        | DamageRecipient::Planeswalker(other)
                                        | DamageRecipient::Battle(other) => *other == id,
                                        DamageRecipient::Player(_) => false,
                                    })
                                    .unwrap_or(DamageRecipient::Creature(id))
                            }
                            PlayerTarget::Stack { .. } => return Ok(None),
                        };
                        out.push(CombatDamageAssignment {
                            source: src_id,
                            target: recipient,
                            amount: row.amount.as_rules_integer().clone(),
                        });
                    }
                    Some(out)
                };
                let eval = match native_draft.as_deref() {
                    Some(draft) => {
                        let Some(q) = session
                            .query_combat_damage(Some(draft))
                            .map_err(map_session_error)?
                        else {
                            return Ok(None);
                        };
                        q
                    }
                    None => base,
                };
                let suggested_assignments = eval
                    .suggested_assignments
                    .into_iter()
                    .filter_map(|row| {
                        Some(CombatAllocation {
                            source: scope.handle_of_object(row.source)?,
                            target: project_recipient(scope, row.target)?,
                            amount: rules_count(row.amount)?,
                        })
                    })
                    .collect();
                let (can_submit, assigned_totals, remaining_damage, trample_deficits, reasons) =
                    match eval.draft {
                        Some(d) => (
                            d.can_submit,
                            d.assigned_totals
                                .into_iter()
                                .filter_map(|(id, amt)| {
                                    Some(DamageAmountWire {
                                        source: scope.handle_of_object(id)?,
                                        amount: String::from(amt),
                                    })
                                })
                                .collect(),
                            d.remaining_damage
                                .into_iter()
                                .filter_map(|(id, amt)| {
                                    Some(DamageAmountWire {
                                        source: scope.handle_of_object(id)?,
                                        amount: String::from(amt),
                                    })
                                })
                                .collect(),
                            d.trample_deficits
                                .into_iter()
                                .filter_map(|t| {
                                    Some(TrampleDeficitWire {
                                        source: scope.handle_of_object(t.source)?,
                                        blocker: scope.handle_of_object(t.blocker)?,
                                        required: rules_count(t.required)?,
                                        assigned: rules_count(t.assigned)?,
                                        missing: rules_count(t.missing)?,
                                    })
                                })
                                .collect(),
                            d.reasons
                                .into_iter()
                                .filter_map(|r| match r {
                                    CombatDamageReason::InvalidAmount(id) => {
                                        Some(CombatDamageReasonWire::InvalidAmount {
                                            source: scope.handle_of_object(id)?,
                                        })
                                    }
                                    CombatDamageReason::IllegalSource(id) => {
                                        Some(CombatDamageReasonWire::IllegalSource {
                                            source: scope.handle_of_object(id)?,
                                        })
                                    }
                                    CombatDamageReason::IllegalRecipient { source, recipient } => {
                                        Some(CombatDamageReasonWire::IllegalRecipient {
                                            source: scope.handle_of_object(source)?,
                                            recipient: project_recipient(scope, recipient)?,
                                        })
                                    }
                                    CombatDamageReason::DuplicateAssignment {
                                        source,
                                        recipient,
                                    } => Some(CombatDamageReasonWire::DuplicateAssignment {
                                        source: scope.handle_of_object(source)?,
                                        recipient: project_recipient(scope, recipient)?,
                                    }),
                                    CombatDamageReason::IncorrectTotal {
                                        source,
                                        expected,
                                        assigned,
                                    } => Some(CombatDamageReasonWire::IncorrectTotal {
                                        source: scope.handle_of_object(source)?,
                                        expected: rules_count(expected)?,
                                        assigned: rules_count(assigned)?,
                                    }),
                                    CombatDamageReason::SingleRecipientOnlyViolation(id) => {
                                        Some(CombatDamageReasonWire::SingleRecipientOnlyViolation {
                                            source: scope.handle_of_object(id)?,
                                        })
                                    }
                                    CombatDamageReason::MixedUnblockedAndOrdinaryRoute(id) => Some(
                                        CombatDamageReasonWire::MixedUnblockedAndOrdinaryRoute {
                                            source: scope.handle_of_object(id)?,
                                        },
                                    ),
                                    CombatDamageReason::InsufficientTrample {
                                        source,
                                        blocker,
                                        required,
                                        assigned,
                                    } => Some(CombatDamageReasonWire::InsufficientTrample {
                                        source: scope.handle_of_object(source)?,
                                        blocker: scope.handle_of_object(blocker)?,
                                        required: rules_count(required)?,
                                        assigned: rules_count(assigned)?,
                                    }),
                                })
                                .collect(),
                        ),
                        None => (
                            false,
                            Vec::new(),
                            eval.sources
                                .iter()
                                .filter_map(|s| {
                                    Some(DamageAmountWire {
                                        source: scope.handle_of_object(s.source)?,
                                        amount: String::from(s.power.clone()),
                                    })
                                })
                                .collect(),
                            Vec::new(),
                            Vec::new(),
                        ),
                    };
                Ok(Some(ProbeAnswer::CombatDamage {
                    basis: snapshot.basis.clone(),
                    viewer_seat_id,
                    request_id,
                    decision: decision.clone(),
                    can_submit,
                    suggested_assignments,
                    assigned_totals,
                    remaining_damage,
                    trample_deficits,
                    reasons,
                }))
            }
            Self::ObjectCost {
                source,
                ability,
                decision,
                offer_index,
                selected,
                ..
            } => {
                let selected_ids: Vec<_> = match selected
                    .iter()
                    .map(|h| scope.object(h))
                    .collect::<Result<Vec<_>, _>>()
                {
                    Ok(ids) => ids,
                    Err(_) => return Ok(None),
                };
                let (step_query, steps) = if let Some(dec) = decision {
                    if !snapshot.decisions.iter().any(|d| {
                        d.decision == *dec
                            && d.basis == snapshot.basis
                            && d.responding_seat_ids.contains(&viewer_seat_id)
                    }) {
                        return Ok(None);
                    }
                    let Some(pair) = session
                        .query_combat_object_cost_step(&selected_ids)
                        .map_err(map_session_error)?
                    else {
                        return Ok(None);
                    };
                    pair
                } else {
                    let wire_steps: Option<Vec<ObjectCostStep>> = if let (Some(src), Some(ab)) =
                        (source, ability)
                    {
                        snapshot
                            .visible_objects
                            .iter()
                            .find(|o| o.handle == *src)
                            .and_then(|o| o.abilities.iter().find(|a| a.handle == *ab))
                            .filter(|a| !a.object_cost_steps.is_empty())
                            .and_then(|a| {
                                a.object_cost_steps
                                    .iter()
                                    .map(|st| {
                                        let cands = st
                                            .candidates
                                            .iter()
                                            .map(|h| scope.object(h).ok())
                                            .collect::<Option<Vec<_>>>()?;
                                        Some(ObjectCostStep {
                                            kind: native_cost_kind(st.kind),
                                            count: st.count,
                                            candidates: cands,
                                        })
                                    })
                                    .collect::<Option<Vec<_>>>()
                            })
                    } else if let Some(idx) = offer_index {
                        let offer = snapshot.action_offers.get(*idx);
                        offer.and_then(|o| {
                            if !o.object_cost_steps.is_empty() {
                                o.object_cost_steps
                                    .iter()
                                    .map(|st| {
                                        let cands = st
                                            .candidates
                                            .iter()
                                            .map(|h| scope.object(h).ok())
                                            .collect::<Option<Vec<_>>>()?;
                                        Some(ObjectCostStep {
                                            kind: native_cost_kind(st.kind),
                                            count: st.count,
                                            candidates: cands,
                                        })
                                    })
                                    .collect::<Option<Vec<_>>>()
                            } else if !o.object_candidates.is_empty() {
                                let count = match &o.action {
                                    PlayerAction::ActivateManaWithCostObjects {
                                        objects, ..
                                    } => objects.len(),
                                    PlayerAction::TurnFaceUp {
                                        selected_objects, ..
                                    } => selected_objects.len(),
                                    _ => 0,
                                };
                                let cands = o
                                    .object_candidates
                                    .iter()
                                    .map(|h| scope.object(h).ok())
                                    .collect::<Option<Vec<_>>>()?;
                                let kind = match &o.action {
                                    PlayerAction::TurnFaceUp { .. } if o.sacrifice_to_turn_up => {
                                        ObjectCostKind::Sacrifice
                                    }
                                    PlayerAction::TurnFaceUp { .. } => ObjectCostKind::Reveal,
                                    _ => ObjectCostKind::Tap,
                                };
                                (count > 0).then_some(vec![ObjectCostStep {
                                    kind,
                                    count: count as u16,
                                    candidates: cands,
                                }])
                            } else {
                                None
                            }
                        })
                    } else {
                        None
                    };
                    let Some(steps) = wire_steps else {
                        return Ok(None);
                    };
                    let query = session.query_object_payment_step(&steps, &selected_ids);
                    (query, steps)
                };
                let current_step = step_query.current_step_index.and_then(|idx| steps.get(idx));
                let legal_next_candidates = step_query
                    .legal_next_candidates
                    .into_iter()
                    .filter_map(|id| scope.handle_of_object(id))
                    .collect();
                Ok(Some(ProbeAnswer::ObjectCost {
                    basis: snapshot.basis.clone(),
                    viewer_seat_id,
                    request_id,
                    complete: step_query.complete,
                    can_submit: step_query.can_submit,
                    current_step_index: step_query.current_step_index,
                    current_step_kind: current_step.map(|s| wire_cost_kind(s.kind)),
                    current_step_count: current_step.map(|s| s.count),
                    remaining_in_current_step: step_query.remaining_in_current_step,
                    total_remaining: step_query.total_remaining,
                    per_step_remaining: step_query.per_step_remaining,
                    legal_next_candidates,
                }))
            }
            Self::ManaStep {
                source,
                ability,
                selected_spend,
                selected_restricted,
                cost_objects,
                ..
            } => {
                let Ok(NativeReference::ManaAbility {
                    source: native_source,
                    ability: native_ability,
                }) = scope.reference(ability)
                else {
                    return Ok(None);
                };
                if scope.object(source).ok() != Some(native_source) {
                    return Ok(None);
                }
                let mut spend_map = BTreeMap::new();
                for row in selected_spend {
                    spend_map.insert(
                        native_mana_color(row.color),
                        row.amount.as_rules_integer().clone(),
                    );
                }
                let payment_holder = PlayerPayment {
                    from_lots: BTreeMap::new(),
                    graveyard_permission: None,
                    use_granted_flashback: false,
                    exile_cast_type: None,
                    alternative_cost_source: None,
                    spend: selected_spend.clone(),
                    restricted_mana: selected_restricted.clone(),
                };
                let Ok(native_lots) = translate::translate_restricted_mana(scope, &payment_holder)
                else {
                    return Ok(None);
                };
                let native_objects = match cost_objects {
                    Some(list) => match list
                        .iter()
                        .map(|h| scope.object(h))
                        .collect::<Result<Vec<_>, _>>()
                    {
                        Ok(ids) => Some(ids),
                        Err(_) => return Ok(None),
                    },
                    None => None,
                };
                let Some(step) = session
                    .query_mana_input_step(
                        native_source,
                        native_ability,
                        &spend_map,
                        &native_lots,
                        native_objects.as_deref(),
                    )
                    .map_err(map_session_error)?
                else {
                    return Ok(None);
                };
                let inputs = step
                    .inputs
                    .into_iter()
                    .filter_map(|row| {
                        Some(PlayerManaInput {
                            color: wire_mana_color(row.color),
                            minimum: rules_count(row.minimum)?,
                            maximum: rules_count(row.maximum)?,
                            unrestricted: rules_count(row.unrestricted)?,
                            restricted: translate::project_restricted_list(scope, &row.restricted)?,
                        })
                    })
                    .collect();
                let output_bundle = step.output_bundle.and_then(|b| {
                    Some(PlayerManaBundle {
                        colors: b
                            .colors
                            .into_iter()
                            .map(wire_mana_color)
                            .collect::<Vec<ManaColor>>(),
                        minimum: rules_count(b.minimum)?,
                        maximum: rules_count(b.maximum)?,
                    })
                });
                let Some(total_required) = rules_count(step.total_required) else {
                    return Ok(None);
                };
                let Some(remaining_total) = rules_count(step.remaining_total) else {
                    return Ok(None);
                };
                Ok(Some(ProbeAnswer::ManaStep {
                    basis: snapshot.basis.clone(),
                    viewer_seat_id,
                    request_id,
                    total_required,
                    remaining_total,
                    can_submit: step.can_submit,
                    inputs,
                    output_bundle,
                }))
            }
            Self::ManaPlan {
                staged_taps,
                action,
                auto_tap,
                ..
            } => {
                let mut native_taps = Vec::with_capacity(staged_taps.len());
                for tap in staged_taps {
                    let Ok(NativeReference::ManaAbility { source, ability }) =
                        scope.reference(&tap.ability)
                    else {
                        return Ok(Some(ProbeAnswer::ManaPlan {
                            basis: snapshot.basis.clone(),
                            viewer_seat_id,
                            request_id,
                            valid: false,
                            actions: Vec::new(),
                        }));
                    };
                    if scope.object(&tap.source).ok() != Some(source) {
                        return Ok(Some(ProbeAnswer::ManaPlan {
                            basis: snapshot.basis.clone(),
                            viewer_seat_id,
                            request_id,
                            valid: false,
                            actions: Vec::new(),
                        }));
                    }
                    native_taps.push(PlannedTap {
                        source,
                        ability,
                        chosen_color: None,
                    });
                }
                let Ok(native_cmd) = scope.translate_action(action) else {
                    return Ok(Some(ProbeAnswer::ManaPlan {
                        basis: snapshot.basis.clone(),
                        viewer_seat_id,
                        request_id,
                        valid: false,
                        actions: Vec::new(),
                    }));
                };
                let planned = session
                    .plan_staged_mana_commands(&native_taps, &native_cmd, *auto_tap)
                    .map_err(map_session_error)?;
                let actions = planned
                    .and_then(|cmds| {
                        cmds.iter()
                            .map(|c| translate::command_to_action(scope, c))
                            .collect::<Option<Vec<_>>>()
                    })
                    .unwrap_or_default();
                Ok(Some(ProbeAnswer::ManaPlan {
                    basis: snapshot.basis.clone(),
                    viewer_seat_id,
                    request_id,
                    valid: !actions.is_empty(),
                    actions,
                }))
            }
            Self::TargetStep {
                source,
                ability,
                cost_option_id,
                chosen_x,
                picked,
                ..
            } => {
                let _ = surface;
                let wire_slots: Option<&[PlayerCastSlotOffer]> = if let Some(ab) = ability {
                    snapshot
                        .visible_objects
                        .iter()
                        .find(|o| o.handle == *source)
                        .and_then(|o| o.abilities.iter().find(|a| a.handle == *ab))
                        .and_then(|a| a.activation.as_ref())
                        .and_then(|act| act.slots.as_deref())
                } else {
                    let offer = snapshot
                        .cast_offers
                        .as_deref()
                        .and_then(|offers| offers.iter().find(|o| o.source == *source));
                    offer.and_then(|o| {
                        if let Some(opt_id) = cost_option_id {
                            o.cost_options
                                .as_deref()
                                .and_then(|opts| opts.iter().find(|opt| opt.id == *opt_id))
                                .and_then(|opt| opt.slots.as_deref())
                        } else if let Some(x) = chosen_x {
                            o.x_choices
                                .as_deref()
                                .and_then(|xs| xs.iter().find(|row| row.x == *x))
                                .and_then(|row| row.slots.as_deref())
                                .or(o.slots.as_deref())
                        } else {
                            o.slots.as_deref()
                        }
                    })
                };
                let Some(wire_slots) = wire_slots else {
                    return Ok(None);
                };
                let Some(native_slots) = translate_wire_slots(scope, wire_slots) else {
                    return Ok(None);
                };
                let Some(native_picked) = picked
                    .iter()
                    .map(|t| scope.target(t).ok())
                    .collect::<Option<Vec<_>>>()
                else {
                    return Ok(None);
                };
                let step = session.query_target_slot_step(&native_slots, &native_picked);
                let legal_next_targets = step
                    .legal_next_targets
                    .into_iter()
                    .filter_map(|t| scope.target_handle(t))
                    .collect();
                Ok(Some(ProbeAnswer::TargetStep {
                    basis: snapshot.basis.clone(),
                    viewer_seat_id,
                    request_id,
                    complete: step.complete,
                    can_submit: step.can_submit,
                    remaining_min: step.remaining_min,
                    remaining_max: step.remaining_max,
                    legal_next_targets,
                }))
            }
            Self::DecisionCheck { command, .. } => {
                let can_submit = match scope.translate_action(&command.action) {
                    Ok(
                        cmd @ GameCommand::Reply {
                            choice: DecisionReply::DeclareAttackers(_),
                            ..
                        }
                        | cmd @ GameCommand::Reply { .. },
                    ) => session
                        .state()
                        .advance(GameInput {
                            basis: session.state().basis().clone(),
                            actor: session.actor(),
                            command: cmd,
                        })
                        .is_ok(),
                    _ => false,
                };
                Ok(Some(ProbeAnswer::DecisionCheck {
                    basis: snapshot.basis.clone(),
                    viewer_seat_id,
                    request_id,
                    can_submit,
                }))
            }
        }
    }
}

pub(in crate::api) async fn read(
    State(state): State<ApiState>,
    path: IdentifierPath,
    request: Request,
) -> Response {
    let (token, page) = match native_delivery_routes::parse::<Query>(path, request, |q, game| {
        q.valid(game)
    })
    .await
    {
        Ok(parsed) => parsed,
        Err(response) => return *response,
    };
    let (_, basis, _) = page.header();
    let view = PlayerViewRequest {
        game_id: basis.game_id,
        context_id: basis.context_id,
    };
    participant(state, token, view, Some(Page::Probe(page))).await
}

#[cfg(test)]
pub(crate) fn decision_probe_test(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    surface: Option<&LegalActionSurface>,
    body: serde_json::Value,
) -> Option<serde_json::Value> {
    let request: Query = serde_json::from_value(body).ok()?;
    if !request.valid(snapshot.basis.game_id) {
        return None;
    }
    serde_json::to_value(request.resolve(snapshot, scope, surface).ok()??).ok()
}
