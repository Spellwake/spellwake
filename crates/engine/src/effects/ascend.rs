//! The city's blessing is a permanent player designation under CR 702.131.
use super::*;
use crate::characteristics::{EvaluatedCharacteristics, ObjectCharacteristics};

impl EffectWindow {
    /// Whether this player has earned the city's blessing in this game.
    pub fn has_city_blessing(&self, player: SeatId) -> bool {
        self.characteristics.city_blessing.contains(&player)
    }

    /// Whether this player has earned an enduring story (Storied) in this game.
    pub fn has_enduring_story(&self, player: SeatId) -> bool {
        self.characteristics.has_enduring_story(player)
    }

    pub(super) fn update_city_blessing(
        &mut self,
        current: &EvaluatedCharacteristics,
    ) -> Vec<SeatId> {
        use crate::characteristics::{
            StaticContinuousAbility, StaticModifierRule, ThresholdDesignation,
        };
        let mut qualified = Vec::new();
        for &player in self.window.participants() {
            let controlled = || {
                current.objects.values().filter(|permanent| {
                    permanent.zone == ObjectZone::Battlefield
                        && permanent.controller == Some(player)
                })
            };
            if !self.has_city_blessing(player)
                && controlled().any(|permanent| {
                    permanent.has_battlefield_rule(|ability| {
                        matches!(
                            ability,
                            StaticContinuousAbility::Modifier {
                                rule: StaticModifierRule::ThresholdDesignation(
                                    ThresholdDesignation::CitysBlessing
                                ),
                                ..
                            }
                        )
                    })
                })
                && controlled().take(10).count() == 10
            {
                self.characteristics.city_blessing.insert(player);
                qualified.push(player);
            }
            if !self.has_enduring_story(player)
                && controlled().any(|permanent| {
                    permanent.has_battlefield_rule(|ability| {
                        matches!(
                            ability,
                            StaticContinuousAbility::Modifier {
                                rule: StaticModifierRule::ThresholdDesignation(
                                    ThresholdDesignation::EnduringStory
                                ),
                                ..
                            }
                        )
                    })
                })
                && controlled()
                    .filter(|permanent| {
                        permanent.has_type(crate::program::CardType::Artifact)
                            || permanent
                                .current_supertypes
                                .contains(&crate::program::Supertype::Legendary)
                            || permanent
                                .current_enchantment_subtypes
                                .contains(&crate::program::EnchantmentSubtype::Saga)
                    })
                    .take(3)
                    .count()
                    == 3
            {
                self.characteristics.grant_enduring_story(player);
            }
        }
        qualified
    }

    pub(super) fn blessing_allows_combat(
        &self,
        current: &ObjectCharacteristics,
        controller: SeatId,
    ) -> bool {
        self.has_city_blessing(controller)
            || !Self::permanent_has_restriction(current, |rule| {
                matches!(
                    rule,
                    crate::characteristics::StaticRestriction::CombatRequiresCityBlessing
                )
            })
    }
}
