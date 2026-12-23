//! Domain 2: Unified resolution / mid-resolution casting query under the same
//! `DecisionSession` contract as priority casting.
//!
//! Unifies Impulse, Madness, Suspend, Rebound, Cascade, Miracle, Siege, FoundSpell,
//! MatchingHand, Commander, RevealedLibrary, TargetedGraveyard, ImmediateCast,
//! WhileSearchingLibrary, Split, and Adventure casts.
use super::{DecisionSession, types::*};
use crate::{
    effects::ManaActivationResult, game::RuleFrame, mana::ManaType, object_identity::ObjectZone,
};

impl DecisionSession<'_> {
    /// Query the active resolution / mid-resolution casting offer (if any) for `self.actor`,
    /// including authoritative pre-cast mana options across visible mana abilities.
    pub fn query_resolution_cast(
        &self,
    ) -> Result<Option<ResolutionCastQuery>, DecisionSessionError> {
        let Some(pending) = self.state.pending_decision() else {
            return Ok(None);
        };
        if pending.chooser() != self.actor {
            return Ok(None);
        }
        let RuleFrame::OptionalEffect(frame) = pending.frame() else {
            return Ok(None);
        };
        let Some(offer) = frame.exile_cast() else {
            return Ok(None);
        };

        let game = self.state.execution();
        let evaluated = self.evaluated()?;
        let external_mana = game.external_mana_tap_candidates(self.actor, &evaluated);

        let mut mana_options = Vec::new();
        for card in game.window().cards().iter() {
            let id = card.id();
            if !self.is_visible(id) {
                continue;
            }
            if card.zone() != ObjectZone::Battlefield {
                continue;
            }
            let controller = evaluated
                .get(id)
                .and_then(|v| v.controller)
                .or_else(|| card.controller());
            if controller != Some(self.actor) && !external_mana.contains(&id) {
                continue;
            }
            let Some(view) = evaluated.get(id) else {
                continue;
            };
            for ability in view.mana_abilities() {
                let Ok(probe) = game.preview_cast_mana(self.actor, id, ability) else {
                    continue;
                };
                match probe.result() {
                    ManaActivationResult::Pending { frame } => {
                        let amount = rules_int_to_u32(frame.amount());
                        for &kind in frame.colors() {
                            mana_options.push(ResolutionCastManaOption {
                                source: id,
                                ability,
                                chosen_color: Some(kind),
                                produces: vec![(kind, amount)],
                            });
                        }
                    }
                    ManaActivationResult::Complete { .. } => {
                        let mut produces = Vec::new();
                        for kind in ManaType::ALL {
                            let before = rules_int_to_u32(&game.mana(self.actor, kind));
                            let after = rules_int_to_u32(&probe.state().mana(self.actor, kind));
                            if after > before {
                                produces.push((kind, after - before));
                            }
                        }
                        if !produces.is_empty() {
                            mana_options.push(ResolutionCastManaOption {
                                source: id,
                                ability,
                                chosen_color: None,
                                produces,
                            });
                        }
                    }
                    ManaActivationResult::PendingRule { .. } => {}
                }
            }
        }

        let mana_spend_policy = game.cast_mana_spend_policy(self.actor, offer.spell);

        Ok(Some(ResolutionCastQuery {
            chooser: self.actor,
            offer: offer.clone(),
            mana_options,
            mana_spend_policy,
        }))
    }
}
