//! Authoritative structured combat declaration query backed by `DecisionSession`.
//!
//! Preserves the backwards-compatible `canSubmit: bool` wire field while exposing
//! engine-owned structured combat constraints (reasons, Menace deficits, banding
//! validation, remaining caps, combat taxes, and legal attackers/blockers).
use super::{
    ApiState, IdentifierPath, Page, Request, Response, State, native_delivery_routes, participant,
};
use crate::{
    native_game::{
        NativeScope,
        legal_surface::{map_session_error, session_for},
    },
    player_wire::{
        PlayerAction, PlayerBasis, PlayerChoice, PlayerCommand, PlayerDomain, PlayerHandle,
        PlayerSnapshot, PlayerTarget, PlayerViewRequest, RulesCount,
    },
};
use serde::{Deserialize, Serialize};
use spellwake_engine::{
    decision_session::{CombatDeclarationDraft, CombatDeclarationReason},
    game::{DecisionReply, GameCommand},
};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Query {
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    viewer_seat_id: Uuid,
    #[serde(deserialize_with = "crate::provider_json::object")]
    command: Box<PlayerCommand>,
}

#[derive(Serialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
enum CombatReasonWire {
    DuplicateAttacker {
        attacker: PlayerHandle,
    },
    IllegalAttacker {
        attacker: PlayerHandle,
    },
    IllegalDefender {
        attacker: PlayerHandle,
        defender: PlayerTarget,
    },
    AttackerCapExceeded {
        assigned: usize,
        maximum: usize,
    },
    DefenderCapExceeded {
        defender: PlayerTarget,
        assigned: usize,
        maximum: usize,
    },
    ForbiddenAttackParity {
        forbid_odd: bool,
        assigned: usize,
    },
    AttackRequirementUnsatisfied {},
    BandInvalid {
        band_index: usize,
    },
    UnpayableCombatTax {},
    DuplicateBlocker {
        blocker: PlayerHandle,
    },
    IllegalBlocker {
        blocker: PlayerHandle,
    },
    IllegalBlockTarget {
        blocker: PlayerHandle,
        attacker: PlayerHandle,
    },
    BlockerCapExceeded {
        assigned: usize,
        maximum: usize,
    },
    AttackerBlockerCapExceeded {
        attacker: PlayerHandle,
        assigned: usize,
        maximum: usize,
    },
    MenaceDeficit {
        attacker: PlayerHandle,
        required: usize,
        assigned: usize,
    },
    StagedMinimumUnsatisfied {
        attacker: PlayerHandle,
    },
    BlockRequirementUnsatisfied {},
    InvalidDeclaration {},
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct MenaceDeficitWire {
    attacker: PlayerHandle,
    required: usize,
    assigned: usize,
    missing: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BandingWire {
    valid: bool,
    band_count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    invalid_bands: Vec<usize>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DefenderCapWire {
    defender: PlayerTarget,
    remaining: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BlockerCapWire {
    attacker: PlayerHandle,
    remaining: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RemainingCapsWire {
    #[serde(skip_serializing_if = "Option::is_none")]
    max_attackers: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_blockers: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    defender_limits: Vec<DefenderCapWire>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    blocker_limits: Vec<BlockerCapWire>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CombatTaxWire {
    generic: RulesCount,
    white_phyrexian: RulesCount,
    life: RulesCount,
    extra_cost_count: usize,
    payable: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LegalAttackerWire {
    attacker: PlayerHandle,
    defenders: Vec<PlayerTarget>,
    banding: bool,
    required: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LegalBlockerWire {
    blocker: PlayerHandle,
    attackers: Vec<PlayerHandle>,
    maximum_blocks: usize,
    required: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Confirmation {
    basis: PlayerBasis,
    viewer_seat_id: Uuid,
    request_id: Uuid,
    decision: PlayerHandle,
    can_submit: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    requires_declaration: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    reasons: Vec<CombatReasonWire>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    menace_deficits: Vec<MenaceDeficitWire>,
    #[serde(skip_serializing_if = "Option::is_none")]
    banding: Option<BandingWire>,
    #[serde(skip_serializing_if = "Option::is_none")]
    remaining_caps: Option<RemainingCapsWire>,
    #[serde(skip_serializing_if = "Option::is_none")]
    taxes: Option<CombatTaxWire>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    legal_attackers: Vec<LegalAttackerWire>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    legal_blockers: Vec<LegalBlockerWire>,
}

impl Query {
    fn valid(&self, game: Uuid) -> bool {
        self.command.basis.game_id == game
            && self.command.validate().is_ok()
            && matches!(
                &self.command.action,
                PlayerAction::Choose {
                    response: PlayerChoice::Attackers { .. } | PlayerChoice::Blockers { .. },
                    ..
                }
            )
    }

    pub(super) fn resolve(
        &self,
        snapshot: &PlayerSnapshot,
        scope: &NativeScope<'_>,
    ) -> Result<Option<Confirmation>, crate::native_game::NativeBridgeError> {
        if self.viewer_seat_id != snapshot.viewer_seat_id
            || self.viewer_seat_id != scope.viewer_seat_id()
            || self.command.basis != snapshot.basis
            || &snapshot.basis != scope.basis()
        {
            return Ok(None);
        }
        let PlayerAction::Choose { decision, response } = &self.command.action else {
            return Ok(None);
        };
        let Some(offered) = snapshot.decisions.iter().find(|d| {
            d.decision == *decision
                && d.basis == snapshot.basis
                && d.responding_seat_ids.contains(&self.viewer_seat_id)
        }) else {
            return Ok(None);
        };
        if !matches!(
            (&offered.domain, response),
            (
                PlayerDomain::Attackers { .. },
                PlayerChoice::Attackers { .. }
            ) | (PlayerDomain::Blockers { .. }, PlayerChoice::Blockers { .. })
        ) {
            return Ok(None);
        }
        let roster = snapshot
            .players
            .iter()
            .map(|p| p.seat_id)
            .collect::<Vec<_>>();
        let session = session_for(scope, snapshot);
        if offered
            .validate_response(&self.command, self.viewer_seat_id, &roster, &[])
            .is_err()
        {
            let base = session
                .query_combat_declaration(None)
                .map_err(map_session_error)?;
            return Ok(Some(build_confirmation(
                snapshot,
                scope,
                self.viewer_seat_id,
                self.command.request_id,
                decision.clone(),
                false,
                base,
                vec![CombatReasonWire::InvalidDeclaration {}],
            )));
        }
        let Ok(GameCommand::Reply { choice, .. }) = scope.translate_action(&self.command.action)
        else {
            let base = session
                .query_combat_declaration(None)
                .map_err(map_session_error)?;
            return Ok(Some(build_confirmation(
                snapshot,
                scope,
                self.viewer_seat_id,
                self.command.request_id,
                decision.clone(),
                false,
                base,
                vec![CombatReasonWire::InvalidDeclaration {}],
            )));
        };
        let eval = match &choice {
            DecisionReply::DeclareAttackers(assignments) => session
                .query_combat_declaration(Some(CombatDeclarationDraft::Attackers {
                    assignments,
                    bands: &[],
                }))
                .map_err(map_session_error)?,
            DecisionReply::DeclareBandedAttackers { attackers, bands } => session
                .query_combat_declaration(Some(CombatDeclarationDraft::Attackers {
                    assignments: attackers,
                    bands,
                }))
                .map_err(map_session_error)?,
            DecisionReply::DeclareBlockers(assignments) => session
                .query_combat_declaration(Some(CombatDeclarationDraft::Blockers { assignments }))
                .map_err(map_session_error)?,
            _ => return Ok(None),
        };
        let Some(eval) = eval else {
            return Ok(None);
        };
        let can_submit = eval.can_submit;
        Ok(Some(build_confirmation(
            snapshot,
            scope,
            self.viewer_seat_id,
            self.command.request_id,
            decision.clone(),
            can_submit,
            Some(eval),
            Vec::new(),
        )))
    }
}

#[allow(clippy::too_many_arguments)]
fn build_confirmation(
    snapshot: &PlayerSnapshot,
    scope: &NativeScope<'_>,
    viewer_seat_id: Uuid,
    request_id: Uuid,
    decision: PlayerHandle,
    can_submit: bool,
    eval: Option<spellwake_engine::decision_session::CombatDeclarationQuery>,
    extra_reasons: Vec<CombatReasonWire>,
) -> Confirmation {
    let mut reasons = extra_reasons;
    let Some(eval) = eval else {
        return Confirmation {
            basis: snapshot.basis.clone(),
            viewer_seat_id,
            request_id,
            decision,
            can_submit,
            requires_declaration: None,
            reasons,
            menace_deficits: Vec::new(),
            banding: None,
            remaining_caps: None,
            taxes: None,
            legal_attackers: Vec::new(),
            legal_blockers: Vec::new(),
        };
    };
    for r in eval.reasons {
        let mapped = match r {
            CombatDeclarationReason::DuplicateAttacker(id) => scope
                .handle_of_object(id)
                .map(|attacker| CombatReasonWire::DuplicateAttacker { attacker }),
            CombatDeclarationReason::IllegalAttacker(id) => scope
                .handle_of_object(id)
                .map(|attacker| CombatReasonWire::IllegalAttacker { attacker }),
            CombatDeclarationReason::IllegalDefender { attacker, defender } => scope
                .handle_of_object(attacker)
                .zip(scope.target_handle(defender))
                .map(|(attacker, defender)| CombatReasonWire::IllegalDefender {
                    attacker,
                    defender,
                }),
            CombatDeclarationReason::AttackerCapExceeded { assigned, maximum } => {
                Some(CombatReasonWire::AttackerCapExceeded { assigned, maximum })
            }
            CombatDeclarationReason::DefenderCapExceeded {
                defender,
                assigned,
                maximum,
            } => scope.target_handle(defender).map(|defender| {
                CombatReasonWire::DefenderCapExceeded {
                    defender,
                    assigned,
                    maximum,
                }
            }),
            CombatDeclarationReason::ForbiddenAttackParity {
                forbid_odd,
                assigned,
            } => Some(CombatReasonWire::ForbiddenAttackParity {
                forbid_odd,
                assigned,
            }),
            CombatDeclarationReason::AttackRequirementUnsatisfied => {
                Some(CombatReasonWire::AttackRequirementUnsatisfied {})
            }
            CombatDeclarationReason::BandInvalid { band_index } => {
                Some(CombatReasonWire::BandInvalid { band_index })
            }
            CombatDeclarationReason::UnpayableCombatTax => {
                Some(CombatReasonWire::UnpayableCombatTax {})
            }
            CombatDeclarationReason::DuplicateBlocker { blocker } => scope
                .handle_of_object(blocker)
                .map(|blocker| CombatReasonWire::DuplicateBlocker { blocker }),
            CombatDeclarationReason::IllegalBlocker(id) => scope
                .handle_of_object(id)
                .map(|blocker| CombatReasonWire::IllegalBlocker { blocker }),
            CombatDeclarationReason::IllegalBlockTarget { blocker, attacker } => scope
                .handle_of_object(blocker)
                .zip(scope.handle_of_object(attacker))
                .map(|(blocker, attacker)| CombatReasonWire::IllegalBlockTarget {
                    blocker,
                    attacker,
                }),
            CombatDeclarationReason::BlockerCapExceeded { assigned, maximum } => {
                Some(CombatReasonWire::BlockerCapExceeded { assigned, maximum })
            }
            CombatDeclarationReason::AttackerBlockerCapExceeded {
                attacker,
                assigned,
                maximum,
            } => scope.handle_of_object(attacker).map(|attacker| {
                CombatReasonWire::AttackerBlockerCapExceeded {
                    attacker,
                    assigned,
                    maximum,
                }
            }),
            CombatDeclarationReason::MenaceDeficit {
                attacker,
                required,
                assigned,
            } => scope
                .handle_of_object(attacker)
                .map(|attacker| CombatReasonWire::MenaceDeficit {
                    attacker,
                    required,
                    assigned,
                }),
            CombatDeclarationReason::StagedMinimumUnsatisfied { attacker } => scope
                .handle_of_object(attacker)
                .map(|attacker| CombatReasonWire::StagedMinimumUnsatisfied { attacker }),
            CombatDeclarationReason::BlockRequirementUnsatisfied => {
                Some(CombatReasonWire::BlockRequirementUnsatisfied {})
            }
        };
        if let Some(reason) = mapped {
            reasons.push(reason);
        }
    }
    let menace_deficits = eval
        .menace_deficits
        .into_iter()
        .filter_map(|m| {
            Some(MenaceDeficitWire {
                attacker: scope.handle_of_object(m.attacker)?,
                required: m.required,
                assigned: m.assigned,
                missing: m.missing,
            })
        })
        .collect();
    let banding = eval.banding.map(|b| BandingWire {
        valid: b.valid,
        band_count: b.band_count,
        invalid_bands: b.invalid_bands,
    });
    let defender_limits: Vec<_> = eval
        .remaining_caps
        .defender_limits
        .into_iter()
        .filter_map(|(t, remaining)| {
            Some(DefenderCapWire {
                defender: scope.target_handle(t)?,
                remaining,
            })
        })
        .collect();
    let blocker_limits: Vec<_> = eval
        .remaining_caps
        .blocker_limits
        .into_iter()
        .filter_map(|(id, remaining)| {
            Some(BlockerCapWire {
                attacker: scope.handle_of_object(id)?,
                remaining,
            })
        })
        .collect();
    let remaining_caps = (eval.remaining_caps.max_attackers.is_some()
        || eval.remaining_caps.max_blockers.is_some()
        || !defender_limits.is_empty()
        || !blocker_limits.is_empty())
    .then_some(RemainingCapsWire {
        max_attackers: eval.remaining_caps.max_attackers,
        max_blockers: eval.remaining_caps.max_blockers,
        defender_limits,
        blocker_limits,
    });
    let taxes = (eval.taxes.generic.is_positive()
        || eval.taxes.white_phyrexian.is_positive()
        || eval.taxes.life.is_positive()
        || eval.taxes.extra_cost_count > 0
        || !eval.taxes.payable)
        .then(|| {
            Some(CombatTaxWire {
                generic: RulesCount::try_from(String::from(eval.taxes.generic)).ok()?,
                white_phyrexian: RulesCount::try_from(String::from(eval.taxes.white_phyrexian))
                    .ok()?,
                life: RulesCount::try_from(String::from(eval.taxes.life)).ok()?,
                extra_cost_count: eval.taxes.extra_cost_count,
                payable: eval.taxes.payable,
            })
        })
        .flatten();
    let legal_attackers = eval
        .legal_attackers
        .into_iter()
        .filter_map(|a| {
            Some(LegalAttackerWire {
                attacker: scope.handle_of_object(a.attacker)?,
                defenders: a
                    .defenders
                    .into_iter()
                    .filter_map(|t| scope.target_handle(t))
                    .collect(),
                banding: a.banding,
                required: a.required,
            })
        })
        .collect();
    let legal_blockers = eval
        .legal_blockers
        .into_iter()
        .filter_map(|b| {
            Some(LegalBlockerWire {
                blocker: scope.handle_of_object(b.blocker)?,
                attackers: b
                    .attackers
                    .into_iter()
                    .filter_map(|id| scope.handle_of_object(id))
                    .collect(),
                maximum_blocks: b.maximum_blocks,
                required: b.required,
            })
        })
        .collect();
    Confirmation {
        basis: snapshot.basis.clone(),
        viewer_seat_id,
        request_id,
        decision,
        can_submit,
        requires_declaration: Some(eval.requires_declaration),
        reasons,
        menace_deficits,
        banding,
        remaining_caps,
        taxes,
        legal_attackers,
        legal_blockers,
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
    let view = PlayerViewRequest {
        game_id: page.command.basis.game_id,
        context_id: page.command.basis.context_id,
    };
    participant(state, token, view, Some(Page::Combat(page))).await
}

#[cfg(test)]
pub(crate) fn probe_test(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    body: serde_json::Value,
) -> Option<serde_json::Value> {
    let request: Query = serde_json::from_value(body).ok()?;
    if !request.valid(snapshot.basis.game_id) {
        return None;
    }
    serde_json::to_value(request.resolve(snapshot, scope).ok()??).ok()
}
