//! Actual frame-to-description mapping. Private native values never become wire IDs.
use super::*;
mod trigger_text;
use spellwake_engine::{
    checks::CheckDecision,
    combat::CombatDecision,
    damage::{DamageEffectId, DamageRecipient},
    effects::{CopyTargetChoice, DamageDecision, EffectError, OptionalEffectChoice},
    game::{DecisionReply, GameCommand, GameError, GameInput, RuleFrame},
    opening::{MulliganChoice, OpeningDecision},
    targets::TargetRef,
};
fn project_mana_spend_policy(
    policy: &spellwake_engine::mana::ManaSpendPolicy,
) -> Option<PlayerManaSpendPolicy> {
    if policy.is_default() {
        return None;
    }
    let color_to_wire = |c: spellwake_engine::characteristics::Color| match c {
        spellwake_engine::characteristics::Color::White => ManaColor::White,
        spellwake_engine::characteristics::Color::Blue => ManaColor::Blue,
        spellwake_engine::characteristics::Color::Black => ManaColor::Black,
        spellwake_engine::characteristics::Color::Red => ManaColor::Red,
        spellwake_engine::characteristics::Color::Green => ManaColor::Green,
    };
    let conversions = policy
        .conversions
        .iter()
        .filter(|rule| !rule.from.is_empty())
        .map(|rule| PlayerManaSpendRule {
            from: rule.from.iter().copied().map(color_to_wire).collect(),
            to: if rule.colorless_only {
                Vec::new()
            } else {
                rule.to.iter().copied().map(color_to_wire).collect()
            },
            colorless_only: rule.colorless_only,
        })
        .collect::<Vec<_>>();
    if policy.any_color.is_none() && conversions.is_empty() {
        return None;
    }
    Some(PlayerManaSpendPolicy {
        any_color: policy.any_color,
        conversions,
    })
}

fn delayed_trigger_label(kind: spellwake_engine::occurrence::DelayedTriggerKind) -> &'static str {
    use spellwake_engine::occurrence::DelayedTriggerKind as K;
    match kind {
        K::ReturnExiled => "Return from exile",
        K::Sacrifice => "Delayed sacrifice",
        K::CopySpell => "Copy spell",
        K::CopyAbility => "Copy ability",
        K::Venture => "Venture into Undercity",
        K::DungeonRoom => "Dungeon room",
    }
}

#[test]
fn delayed_trigger_labels_are_distinct() {
    use spellwake_engine::occurrence::DelayedTriggerKind as K;
    let labels = [
        K::Sacrifice,
        K::CopySpell,
        K::CopyAbility,
        K::Venture,
        K::DungeonRoom,
        K::ReturnExiled,
    ]
    .map(delayed_trigger_label);
    assert_eq!(labels[0], "Delayed sacrifice");
    assert_eq!(
        labels
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        6
    );
}

fn scoped_damage_label(from: &str, to: &str, amount: &str, operation: &str) -> String {
    format!("{from} → {to} ({amount}) · {operation}")
}

#[test]
fn simultaneous_damage_applications_identify_the_hit() {
    for operation in ["Triple damage", "Add two damage"] {
        let first = scoped_damage_label("Healer", "Player 2", "1", operation);
        let second = scoped_damage_label("Ogre", "Player 2", "2", operation);
        assert!(first.contains("Healer") && second.contains("Ogre"));
        assert!(first.contains("Player 2") && first.contains(operation));
        assert_ne!(first, second);
    }
}

impl Projection<'_, '_> {
    fn combat_payment_domain(
        &mut self,
        cost: &spellwake_engine::combat::AttackCost,
    ) -> Result<PlayerDomain, NativeProjectionError> {
        let choices: Vec<_> = self.scope.source.attack_mana_choices().cloned().collect();
        let activations = choices
            .into_iter()
            .map(|choice| {
                let source = self
                    .visible
                    .contains(&choice.source)
                    .then(|| self.visible_object(choice.source))
                    .transpose()?;
                Ok(crate::player_wire::PlayerAttackMana {
                    id: choice.id.0,
                    source,
                    reversible: choice.reversible,
                    depends_on: choice.dependencies.iter().map(|id| id.0).collect(),
                })
            })
            .collect::<Result<_, NativeProjectionError>>()?;
        let options = self
            .scope
            .source
            .execution()
            .combat_payment_options()
            .map_err(|_| NativeProjectionError::MissingNativeValue)?;
        let domains = options
            .candidates
            .into_iter()
            .map(|ids| {
                ids.into_iter()
                    .map(|id| self.visible_object(id))
                    .collect::<Result<Vec<_>, _>>()
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(PlayerDomain::AttackCost {
            generic: quantity(&cost.generic)?,
            white_phyrexian: quantity(&cost.white_phyrexian)?,
            life_budget: options.life_budget.as_ref().map(quantity).transpose()?,
            life: cost
                .life
                .is_positive()
                .then(|| quantity(&cost.life))
                .transpose()?,
            extra_costs: combat_extra_costs(cost, Some(domains))?,
            activations,
            mana_spend: project_mana_spend_policy(
                &self
                    .scope
                    .source
                    .execution()
                    .general_mana_spend_policy(self.scope.binding.actor),
            ),
        })
    }

    fn spell_offer_domain(
        &mut self,
        offer: &spellwake_engine::effects::ExileCastOffer,
    ) -> Result<PlayerDomain, NativeProjectionError> {
        let targets = offer
            .targets
            .iter()
            .flatten()
            .map(|t| self.target(*t))
            .collect::<Result<_, _>>()?;
        let target_slots = offer
            .target_slots
            .as_ref()
            .map(|slots| {
                slots
                    .iter()
                    .map(
                        |slot| -> Result<PlayerTargetSlotDomain, NativeProjectionError> {
                            Ok(PlayerTargetSlotDomain {
                                slot_index: slot.slot_index,
                                minimum: u16::try_from(slot.minimum)
                                    .map_err(|_| NativeProjectionError::MissingNativeValue)?,
                                maximum: u16::try_from(slot.maximum)
                                    .map_err(|_| NativeProjectionError::MissingNativeValue)?,
                                targets: slot
                                    .targets
                                    .iter()
                                    .map(|t| self.target(*t))
                                    .collect::<Result<Vec<_>, _>>()?,
                                per_player_seat_id: slot
                                    .per_player_seat
                                    .map(|seat| self.app_seat(seat))
                                    .transpose()?,
                                division_total: slot.division_total.clone(),
                            })
                        },
                    )
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?;
        Ok(match offer.ability {
            spellwake_engine::effects::ExileCastAbility::Suspend => PlayerDomain::SuspendedCast {
                allows_x: offer.allows_x,
                spell: self.visible_object(offer.spell)?,
                target_slots,
                target_required: offer.targets.is_some(),
                targets,
            },
            spellwake_engine::effects::ExileCastAbility::Miracle
            | spellwake_engine::effects::ExileCastAbility::RevealedLibrary
            | spellwake_engine::effects::ExileCastAbility::TargetedGraveyard
            | spellwake_engine::effects::ExileCastAbility::Commander
            | spellwake_engine::effects::ExileCastAbility::Siege
            | spellwake_engine::effects::ExileCastAbility::FoundSpell
            | spellwake_engine::effects::ExileCastAbility::MatchingHand
            | spellwake_engine::effects::ExileCastAbility::Impulse
            | spellwake_engine::effects::ExileCastAbility::ImmediateCast
            | spellwake_engine::effects::ExileCastAbility::WhileSearchingLibrary => {
                let price = offer
                    .normal_price
                    .as_ref()
                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                let mode_labels = if offer.modes.is_some() {
                    self.spell_mode_labels(offer.spell)?
                } else {
                    Vec::new()
                };
                let modes = offer
                    .modes
                    .as_ref()
                    .map(
                        |spec| -> Result<PlayerImpulseModes, NativeProjectionError> {
                            Ok(PlayerImpulseModes {
                                entwine_index: spec.entwine_index,
                                entwine_price:
                                    spec.entwine_price
                                        .as_ref()
                                        .map(
                                            |price| -> Result<
                                                PlayerImpulsePrice,
                                                NativeProjectionError,
                                            > {
                                                Ok(PlayerImpulsePrice {
                                            x_mana_symbols: None,
                                            generic: quantity(&price.generic)?,
                                            generic_offset: None,
                                            required: price
                                                .required
                                                .iter()
                                                .map(|(&kind, amount)| {
                                                    Ok(ManaSpend {
                                                        color: mana(kind),
                                                        amount: quantity(amount)?,
                                                    })
                                                })
                                                .collect::<Result<_, NativeProjectionError>>()?,
                                        })
                                            },
                                        )
                                        .transpose()?,
                                minimum: spec.minimum,
                                maximum: spec.maximum,
                                allow_repeat: spec.allow_repeat,
                                modes: spec
                                    .modes
                                    .iter()
                                    .map(|mode| {
                                        Ok(PlayerImpulseMode {
                                            label: mode_labels
                                                .get(usize::from(mode.index))
                                                .cloned(),
                                            multiple: mode.multiple.map(|(min, max)| [min, max]),
                                            index: mode.index,
                                            target_required: mode.targets.is_some(),
                                            targets: mode
                                                .targets
                                                .iter()
                                                .flatten()
                                                .map(|target| self.target(*target))
                                                .collect::<Result<_, _>>()?,
                                        })
                                    })
                                    .collect::<Result<_, NativeProjectionError>>()?,
                            })
                        },
                    )
                    .transpose()?;
                let permanent_targets = offer
                    .permanent_targets
                    .as_ref()
                    .map(
                        |spec| -> Result<PlayerImpulsePermanentTargets, NativeProjectionError> {
                            Ok(PlayerImpulsePermanentTargets {
                                division_total: spec.division_total.clone(),
                                minimum: u16::try_from(spec.minimum)
                                    .map_err(|_| NativeProjectionError::MissingNativeValue)?,
                                maximum: u16::try_from(spec.maximum)
                                    .map_err(|_| NativeProjectionError::MissingNativeValue)?,
                                targets: spec
                                    .targets
                                    .iter()
                                    .map(|target| self.target(*target))
                                    .collect::<Result<_, _>>()?,
                            })
                        },
                    )
                    .transpose()?;
                PlayerDomain::ImpulseCast {
                    spell: self.visible_object(offer.spell)?,
                    target_slots,
                    target_required: offer.targets.is_some(),
                    targets,
                    hybrid_symbols:
                        offer
                            .hybrid_symbols
                            .iter()
                            .map(|symbol| crate::player_wire::PlayerHybridSymbol {
                                first: mana(symbol.first),
                                alternate_color: match symbol.alternative {
                                    spellwake_engine::mana::HybridAlternative::Mana(color)
                                    | spellwake_engine::mana::HybridAlternative::ManaOrTwoLife(
                                        color,
                                    ) => Some(mana(color)),
                                    spellwake_engine::mana::HybridAlternative::TwoLife
                                    | spellwake_engine::mana::HybridAlternative::TwoGeneric => None,
                                },
                                second_is_life: matches!(
                                    symbol.alternative,
                                    spellwake_engine::mana::HybridAlternative::TwoLife
                                ),
                                phyrexian: matches!(
                                    symbol.alternative,
                                    spellwake_engine::mana::HybridAlternative::ManaOrTwoLife(_)
                                ),
                            })
                            .collect(),
                    allows_x: offer.allows_x,
                    x_mana_symbols: offer.allows_x.then_some(offer.x_mana_symbols),
                    allows_alternative: offer.allows_alternative,
                    alternative_targetless: offer.alternative_targetless,
                    alternative_price: offer
                        .alternative_price
                        .as_ref()
                        .map(
                            |price| -> Result<PlayerImpulsePrice, NativeProjectionError> {
                                Ok(PlayerImpulsePrice {
                                    x_mana_symbols: offer
                                        .allows_x
                                        .then_some(offer.alternative_x_mana_symbols),
                                    generic: quantity(&price.generic)?,
                                    generic_offset: (offer.alternative_generic_offset
                                        != spellwake_contracts::RulesInteger::from(0))
                                    .then(|| offer.alternative_generic_offset.clone()),
                                    required: price
                                        .required
                                        .iter()
                                        .map(|(&kind, amount)| {
                                            Ok(ManaSpend {
                                                color: mana(kind),
                                                amount: quantity(amount)?,
                                            })
                                        })
                                        .collect::<Result<_, NativeProjectionError>>()?,
                                })
                            },
                        )
                        .transpose()?
                        .map(Box::new),
                    modes: modes.map(Box::new),
                    permanent_targets: permanent_targets.map(Box::new),
                    fixed_targets: offer
                        .fixed_targets
                        .as_ref()
                        .map(|clauses| {
                            clauses
                                .iter()
                                .map(|targets| {
                                    targets
                                        .iter()
                                        .map(|target| self.target(*target))
                                        .collect::<Result<Vec<_>, _>>()
                                })
                                .collect::<Result<Vec<_>, _>>()
                        })
                        .transpose()?,
                    generic: quantity(&price.generic)?,
                    generic_offset: (offer.generic_offset
                        != spellwake_contracts::RulesInteger::from(0))
                    .then(|| offer.generic_offset.clone()),
                    minimum_total: offer.minimum_total.as_ref().map(quantity).transpose()?,
                    required: price
                        .required
                        .iter()
                        .map(|(&kind, n)| {
                            Ok(ManaSpend {
                                color: mana(kind),
                                amount: quantity(n)?,
                            })
                        })
                        .collect::<Result<_, NativeProjectionError>>()?,
                    mana_spend: project_mana_spend_policy(
                        &self
                            .scope
                            .source
                            .execution()
                            .cast_mana_spend_policy(self.scope.binding.actor, offer.spell),
                    ),
                }
            }
            spellwake_engine::effects::ExileCastAbility::Madness => {
                let price = offer
                    .madness_price
                    .as_ref()
                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                PlayerDomain::MadnessCast {
                    allows_x: offer.allows_x,
                    x_mana_symbols: offer.allows_x.then_some(offer.x_mana_symbols),
                    spell: self.visible_object(offer.spell)?,
                    target_slots,
                    target_required: offer.targets.is_some(),
                    targets,
                    generic: quantity(&price.generic)?,
                    generic_offset: (offer.generic_offset
                        != spellwake_contracts::RulesInteger::from(0))
                    .then(|| offer.generic_offset.clone()),
                    minimum_total: offer.minimum_total.as_ref().map(quantity).transpose()?,
                    required: price
                        .required
                        .iter()
                        .map(|(&kind, n)| {
                            Ok(ManaSpend {
                                color: mana(kind),
                                amount: quantity(n)?,
                            })
                        })
                        .collect::<Result<_, NativeProjectionError>>()?,
                    mana_spend: project_mana_spend_policy(
                        &self
                            .scope
                            .source
                            .execution()
                            .cast_mana_spend_policy(self.scope.binding.actor, offer.spell),
                    ),
                }
            }
            spellwake_engine::effects::ExileCastAbility::Cascade => PlayerDomain::CascadeCast {
                allows_x: offer.allows_x,
                spell: self.visible_object(offer.spell)?,
                target_slots,
                target_required: offer.targets.is_some(),
                targets,
            },
            spellwake_engine::effects::ExileCastAbility::Rebound => PlayerDomain::ReboundCast {
                allows_x: offer.allows_x,
                spell: self.visible_object(offer.spell)?,
                target_slots,
                target_required: offer.targets.is_some(),
                targets,
            },
        })
    }
    fn entry_choice_domain(
        &mut self,
        rule: spellwake_engine::land::EntryTap,
        candidates: &[ObjectId],
        names: &[spellwake_contracts::names::EnglishCardName],
        program_labels: &[String],
    ) -> Result<(DecisionKind, PlayerDomain), NativeProjectionError> {
        Ok(match rule {
            spellwake_engine::land::EntryTap::ReadAhead { final_chapter } => (
                DecisionKind::Number,
                PlayerDomain::Number {
                    minimum: 1.into(),
                    maximum: i64::from(final_chapter).into(),
                    mana_split: None,
                    piles: None,
                },
            ),
            spellwake_engine::land::EntryTap::SiegeProtector
            | spellwake_engine::land::EntryTap::ChosenOpponentControls
            | spellwake_engine::land::EntryTap::ChooseOpponent => {
                let eligible = self
                    .scope
                    .source
                    .execution()
                    .opponents_of(self.scope.binding.actor)
                    .map_err(|_| NativeProjectionError::MissingNativeValue)?;
                let targets = eligible
                    .into_iter()
                    .map(|seat| self.target(TargetRef::Player(seat)))
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::OpponentChoice,
                    PlayerDomain::Targets { targets },
                )
            }
            spellwake_engine::land::EntryTap::ChoosePlayer => {
                let seats = self
                    .scope
                    .source
                    .execution()
                    .window()
                    .participants()
                    .to_vec();
                let targets = seats
                    .into_iter()
                    .map(|seat| self.target(TargetRef::Player(seat)))
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::OpponentChoice,
                    PlayerDomain::Targets { targets },
                )
            }
            spellwake_engine::land::EntryTap::ChooseTwoPlayers => {
                let seats = self
                    .scope
                    .source
                    .execution()
                    .window()
                    .participants()
                    .to_vec();
                let targets = seats
                    .into_iter()
                    .map(|seat| self.target(TargetRef::Player(seat)))
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::EntryPlayers,
                    PlayerDomain::TargetList {
                        secondary_targets: vec![],
                        targets,
                        minimum: count(2)?,
                        maximum: count(2)?,
                        target_slots: None,
                    },
                )
            }
            spellwake_engine::land::EntryTap::ChooseCardName
            | spellwake_engine::land::EntryTap::ChooseNonlandCardName
            | spellwake_engine::land::EntryTap::ChooseCreatureCardName
                if self.scope.source.execution().has_card_name_vocabulary() =>
            {
                (
                    DecisionKind::PromptChoice,
                    PlayerDomain::PromptChoice {
                        category: PlayerPromptCategory::Generic,
                        prompt: PlayerPromptDomain::CardName {
                            nonland_only: rule
                                == spellwake_engine::land::EntryTap::ChooseNonlandCardName,
                            creature_only: rule
                                == spellwake_engine::land::EntryTap::ChooseCreatureCardName,
                            name_filter: None,
                            suggested_name: names.first().map(|name| name.as_str().to_owned()),
                        },
                    },
                )
            }
            spellwake_engine::land::EntryTap::ChooseCardName
            | spellwake_engine::land::EntryTap::ChooseNonlandCardName
            | spellwake_engine::land::EntryTap::ChooseCreatureCardName => {
                let options = names
                    .iter()
                    .enumerate()
                    .map(|(index, name)| {
                        self.option(
                            NativeReference::CardName(spellwake_engine::land::CardNameIndex(index)),
                            name.as_str().to_owned(),
                        )
                    })
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::CardName,
                    PlayerDomain::Options {
                        options,
                        query: None,
                    },
                )
            }
            spellwake_engine::land::EntryTap::ChooseCreatureType => {
                let vocabulary = self.scope.source.execution().creature_vocabulary();
                let options = vocabulary
                    .members()
                    .iter()
                    .map(|label| {
                        let id = vocabulary
                            .resolve_label(label)
                            .ok_or(NativeProjectionError::MissingNativeValue)?;
                        self.option(NativeReference::CreatureType(id), label.clone())
                    })
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::CreatureType,
                    PlayerDomain::Options {
                        options,
                        query: None,
                    },
                )
            }
            spellwake_engine::land::EntryTap::AlwaysChooseColorExcept(excluded)
            | spellwake_engine::land::EntryTap::ChooseColorExcept(excluded) => {
                let options = spellwake_engine::mana::ManaType::ALL
                    .into_iter()
                    .filter(|color| {
                        *color != excluded && *color != spellwake_engine::mana::ManaType::Colourless
                    })
                    .map(|color| {
                        self.option(
                            NativeReference::ManaColor(color),
                            mana_label(color).to_owned(),
                        )
                    })
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::ManaColor,
                    PlayerDomain::Options {
                        options,
                        query: None,
                    },
                )
            }
            spellwake_engine::land::EntryTap::ChooseColor
            | spellwake_engine::land::EntryTap::AlwaysChooseColor => {
                let options = spellwake_engine::mana::ManaType::ALL
                    .into_iter()
                    .filter(|color| *color != spellwake_engine::mana::ManaType::Colourless)
                    .map(|color| {
                        self.option(
                            NativeReference::ManaColor(color),
                            mana_label(color).to_owned(),
                        )
                    })
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::ManaColor,
                    PlayerDomain::Options {
                        options,
                        query: None,
                    },
                )
            }
            other if other.option_labels().is_some() => {
                let labels = other.option_labels().unwrap_or(&[]);
                let options = labels
                    .iter()
                    .enumerate()
                    .map(|(idx, label)| {
                        let idx_u8 = u8::try_from(idx)
                            .map_err(|_| NativeProjectionError::MissingNativeValue)?;
                        self.option(NativeReference::OptionIndex(idx_u8), (*label).to_owned())
                    })
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::Modes,
                    PlayerDomain::Options {
                        options,
                        query: None,
                    },
                )
            }
            spellwake_engine::land::EntryTap::ChooseProgramOptions { .. } => {
                let options = program_labels
                    .iter()
                    .enumerate()
                    .map(|(idx, label)| {
                        let idx_u8 = u8::try_from(idx)
                            .map_err(|_| NativeProjectionError::MissingNativeValue)?;
                        self.option(NativeReference::OptionIndex(idx_u8), label.clone())
                    })
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::Modes,
                    PlayerDomain::Options {
                        options,
                        query: None,
                    },
                )
            }
            spellwake_engine::land::EntryTap::ChoosePermanent { optional, .. } => {
                let min = if optional || candidates.is_empty() {
                    0
                } else {
                    1
                };
                (
                    DecisionKind::EntryReveal,
                    self.objects_range(candidates, min, candidates.len().min(1))?,
                )
            }
            spellwake_engine::land::EntryTap::ChooseLinkedExileCard { .. } => {
                let min = if candidates.is_empty() { 0 } else { 1 };
                (
                    DecisionKind::EntryReveal,
                    self.objects_range(candidates, min, candidates.len().min(1))?,
                )
            }
            spellwake_engine::land::EntryTap::ChooseText(kind) => {
                use crate::player_wire::{PlayerPromptCategory, PlayerPromptDomain};
                let label = match kind {
                    spellwake_engine::land::EntryTextChoiceKind::Word => "Choose a word",
                    spellwake_engine::land::EntryTextChoiceKind::Artist => "Choose an artist",
                    spellwake_engine::land::EntryTextChoiceKind::Watermark => "Choose a watermark",
                    spellwake_engine::land::EntryTextChoiceKind::KeywordOrAbilityWord => {
                        "Choose a keyword or ability word"
                    }
                    spellwake_engine::land::EntryTextChoiceKind::PrintedCounterKind => {
                        "Choose a counter kind"
                    }
                };
                (
                    DecisionKind::PromptChoice,
                    PlayerDomain::PromptChoice {
                        category: PlayerPromptCategory::Generic,
                        prompt: PlayerPromptDomain::Text {
                            prompt: label.to_owned(),
                        },
                    },
                )
            }
            spellwake_engine::land::EntryTap::UnlessRevealHandLandType(_, _)
            | spellwake_engine::land::EntryTap::UnlessRevealHandSubtype { .. } => (
                DecisionKind::EntryReveal,
                self.objects_range(candidates, 0, candidates.len().min(1))?,
            ),
            spellwake_engine::land::EntryTap::UnlessPayLife(life) => {
                let options = vec![
                    self.option(
                        NativeReference::EntryPayLife(true),
                        format!("Pay {life} life (enter untapped)"),
                    )?,
                    self.option(
                        NativeReference::EntryPayLife(false),
                        "Decline (enter tapped)".to_owned(),
                    )?,
                ];
                (
                    DecisionKind::OptionalEffect,
                    PlayerDomain::Options {
                        options,
                        query: None,
                    },
                )
            }
            _ => return Err(NativeBridgeError::Unsupported.into()),
        })
    }
    fn option(
        &mut self,
        reference: NativeReference,
        label: String,
    ) -> Result<PlayerOption, NativeProjectionError> {
        let copy_choice = match &reference {
            NativeReference::CopyTargets(CopyTargetChoice::Retain) => {
                Some(crate::player_wire::PlayerCopyChoice::Retain)
            }
            NativeReference::CopyTargets(CopyTargetChoice::Change(target)) => {
                Some(crate::player_wire::PlayerCopyChoice::Change {
                    target: self.target(*target)?,
                })
            }
            _ => None,
        };
        Ok(PlayerOption {
            take_effect: None,
            option_object: None,
            copy_choice,
            handle: self.issue(reference)?,
            label,
        })
    }
    fn objects_domain(
        &mut self,
        ids: &[ObjectId],
        required: usize,
    ) -> Result<PlayerDomain, NativeProjectionError> {
        self.objects_range(ids, required, required)
    }
    fn objects_range(
        &mut self,
        ids: &[ObjectId],
        minimum: usize,
        maximum: usize,
    ) -> Result<PlayerDomain, NativeProjectionError> {
        let objects = ids
            .iter()
            .map(|id| self.visible_object(*id))
            .collect::<Result<_, _>>()?;
        Ok(PlayerDomain::Objects {
            prior_choices: vec![],
            prior_votes: vec![],
            objects,
            minimum: count(minimum)?,
            maximum: count(maximum)?,
            untap_constraints: None,
        })
    }
    fn object_order(&mut self, ids: &[ObjectId]) -> Result<PlayerDomain, NativeProjectionError> {
        let objects = ids
            .iter()
            .map(|id| self.visible_object(*id))
            .collect::<Result<Vec<_>, _>>()?;
        let labels = objects
            .iter()
            .map(|handle| {
                Ok(PlayerOrderLabel {
                    source_object: None,
                    oracle_text: None,
                    handle: handle.clone(),
                    label: self.object_label(handle)?,
                })
            })
            .collect::<Result<_, NativeProjectionError>>()?;
        Ok(PlayerDomain::Ordering {
            objects,
            labels,
            oldest_first: false,
        })
    }
    fn recipient(&mut self, value: DamageRecipient) -> Result<PlayerTarget, NativeProjectionError> {
        self.target(match value {
            DamageRecipient::Creature(id)
            | DamageRecipient::Planeswalker(id)
            | DamageRecipient::Battle(id) => TargetRef::Object(id),
            DamageRecipient::Player(seat) => TargetRef::Player(seat),
        })
    }
    fn target_label(&mut self, target: TargetRef) -> Result<String, NativeProjectionError> {
        let state = self.scope.source.execution();
        if let TargetRef::Stack(id) = target
            && let Some(entry) = state.window().resolving().filter(|entry| entry.id() == id)
        {
            return self
                .display
                .stack(entry, state.stack_body(id), state.execution_bindings(id));
        }
        let value = self.target(target)?;
        match value {
            PlayerTarget::Object { handle } => self.object_label(&handle),
            PlayerTarget::Stack { handle } => self
                .stack
                .iter()
                .find(|entry| entry.handle == handle)
                .map(|entry| entry.label.clone())
                .ok_or(NativeProjectionError::MissingNativeValue),
            PlayerTarget::Seat { seat_id } => self
                .scope
                .binding
                .seats
                .iter()
                .position(|entry| entry.seat_id == seat_id)
                .map(|index| format!("Player {}", index + 1))
                .ok_or(NativeProjectionError::MissingNativeValue),
        }
    }
    fn damage_source_label(
        &mut self,
        damage_source: &spellwake_engine::damage::DamageSource,
    ) -> Result<String, NativeProjectionError> {
        let source = self.scope.source;
        ensure_public_damage_source(damage_source, self.scope.binding.actor)?;
        Ok(match damage_source {
            spellwake_engine::damage::DamageSource::Object { object, .. }
                if object.face_down().is_some() =>
            {
                "a face-down source".to_owned()
            }
            spellwake_engine::damage::DamageSource::Object { object, .. } => {
                let program = source
                    .execution()
                    .copiable_program(object.id())
                    .or_else(|| {
                        object.card_id().and_then(|id| {
                            source
                                .execution()
                                .programs()
                                .find(|(key, _)| *key == id)
                                .map(|(_, program)| program)
                        })
                    });
                if let Some(program) = program {
                    self.display.object(object, program)?.characteristics.name
                } else {
                    "a source".to_owned()
                }
            }
            spellwake_engine::damage::DamageSource::SpellCopy { .. } => "a spell copy".to_owned(),
            spellwake_engine::damage::DamageSource::Emblem { emblem, .. } => {
                self.emblem_label(*emblem)?
            }
        })
    }

    fn emblem_label(
        &mut self,
        id: spellwake_engine::emblem::EmblemId,
    ) -> Result<String, NativeProjectionError> {
        use spellwake_engine::emblem::EmblemDefinition;
        let state = self.scope.source.execution();
        let emblem = state
            .emblems()
            .find(|e| e.id == id)
            .ok_or(NativeProjectionError::MissingNativeValue)?;
        let index = state
            .emblems()
            .filter(|e| e.controller == emblem.controller)
            .take_while(|e| e.id != id)
            .count()
            + 1;
        let description = match &emblem.definition {
            EmblemDefinition::UpkeepDamage { amount } => {
                format!("Upkeep damage ({})", String::from(amount.clone()))
            }
            EmblemDefinition::SpellcastDamage { amount, .. } => {
                format!("Spell damage ({})", String::from(amount.clone()))
            }
            EmblemDefinition::Authored { label, .. } => label
                .chars()
                .filter(|ch| !ch.is_control())
                .take(80)
                .collect(),
            _ => String::new(),
        };
        let controller = self.target_label(TargetRef::Player(emblem.controller))?;
        let title = format!("{controller} emblem {index}");
        Ok(if description.trim().is_empty() {
            title
        } else {
            format!("{title} - {description}")
        })
    }
    fn revealed_library_card_name(&self, id: ObjectId) -> Result<String, NativeProjectionError> {
        let state = self.scope.source.execution();
        let object = state
            .window()
            .cards()
            .get(id)
            .ok_or(NativeProjectionError::MissingNativeValue)?;
        let program = state
            .copiable_program(id)
            .ok_or(NativeProjectionError::MissingNativeValue)?;
        Ok(self.display.object(object, program)?.characteristics.name)
    }
    fn copy_probe(&self, choice: CopyTargetChoice) -> Result<bool, NativeProjectionError> {
        let source = self.scope.source;
        let pending = source
            .pending_decision()
            .ok_or(NativeProjectionError::MissingNativeValue)?;
        match source.advance(GameInput {
            basis: source.basis().clone(),
            actor: self.scope.binding.actor,
            command: GameCommand::Reply {
                decision: pending.id(),
                choice: DecisionReply::CopyTargets(choice),
            },
        }) {
            Ok(_) => Ok(true),
            Err(GameError::Effect(EffectError::IllegalTarget)) => Ok(false),
            Err(cause) => Err(NativeBridgeError::Native(Box::new(cause)).into()),
        }
    }
    fn object_selection_rules(
        &self,
        frame: &spellwake_engine::toolbox::PromptChoiceFrame,
        ids: &[ObjectId],
        handles: &[PlayerHandle],
        hidden: bool,
    ) -> Result<Vec<crate::player_wire::PlayerSelectionRule>, NativeProjectionError> {
        use crate::player_wire::PlayerSelectionRule as Rule;
        use spellwake_engine::toolbox::SelectionConstraint as Constraint;
        let state = self.scope.source.execution();
        let Some(limits) = self
            .scope
            .source
            .prompt_object_limits(frame)
            .map_err(|_| NativeProjectionError::MissingNativeValue)?
        else {
            return Ok(Vec::new());
        };
        let mana_values = |permanent: bool| {
            if hidden || !handles.iter().all(|handle| self.known.contains(handle)) {
                return Vec::new();
            }
            ids.iter()
                .map(|&id| {
                    if permanent && let Some(value) = state.permanent_mana_value(id) {
                        return Some(value);
                    }
                    self.evaluated
                        .get(id)
                        .map(|obj| obj.defined.mana_value.clone())
                })
                .collect::<Option<Vec<_>>>()
                .unwrap_or_default()
        };
        let mut rules = Vec::new();
        if let Some(constraint) = limits.constraint {
            rules.push(match constraint {
                Constraint::DistinctNames => Rule::DistinctNames,
                Constraint::DistinctPowers => Rule::DistinctPowers,
                Constraint::DistinctManaValues => Rule::DistinctManaValues {
                    values: mana_values(true),
                },
                Constraint::SharedCardType => Rule::SharedCardType,
                Constraint::DistinctCardTypes => Rule::DistinctCardTypes,
                Constraint::MinDistinctCardTypes(minimum) => Rule::MinDistinctCardTypes { minimum },
                Constraint::MaxTotalManaValue(maximum) => Rule::MaxTotalManaValue {
                    maximum,
                    values: mana_values(false),
                },
            });
        }
        if let Some(minimum) = limits.minimum_power {
            rules.push(Rule::MinTotalPower { minimum });
        }
        if let Some(maximum) = limits.maximum_power {
            rules.push(Rule::MaxTotalPower { maximum });
        }
        Ok(rules)
    }
    pub(super) fn decisions(&mut self) -> Result<Vec<PlayerDecision>, NativeProjectionError> {
        let source = self.scope.source;
        crate::native_game::clocks::supported_wait(source)?;
        let Some(pending) = source.pending_decision() else {
            return Ok(vec![]);
        };
        if pending.chooser() != self.scope.binding.actor {
            return Ok(vec![]);
        }
        let (kind, domain) = match pending.frame() {
            RuleFrame::ZoneReplacement(frame) => {
                use spellwake_engine::effects::ZoneReplacementRequest;
                let mut options = Vec::new();
                let applications = match frame.request() {
                    ZoneReplacementRequest::Devour { choices, .. }
                    | ZoneReplacementRequest::DevourGraveyardOrder { choices }
                    | ZoneReplacementRequest::Amplify { choices, .. } => {
                        let is_devour =
                            matches!(frame.request(), ZoneReplacementRequest::Devour { .. });
                        let is_amplify =
                            matches!(frame.request(), ZoneReplacementRequest::Amplify { .. });
                        let selecting = is_devour || is_amplify;
                        if selecting {
                            let done_label = if is_amplify {
                                "Finish revealing cards for amplify"
                            } else {
                                "Finish choosing creatures to sacrifice"
                            };
                            options.push(self.option(
                                NativeReference::ZoneReplacement(0),
                                done_label.to_owned(),
                            )?);
                        }
                        for (index, &id) in choices.iter().enumerate() {
                            let label = self.target_label(TargetRef::Object(id))?;
                            let label = if is_amplify {
                                format!("Reveal {label}")
                            } else if is_devour {
                                format!("Sacrifice {label}")
                            } else {
                                format!("Place {label} next in graveyard order")
                            };
                            options.push(self.option(
                                NativeReference::ZoneReplacement(index + usize::from(selecting)),
                                label,
                            )?);
                        }
                        &[]
                    }
                    ZoneReplacementRequest::EntryCopy {
                        donors,
                        battlefield_donors,
                        ..
                    } => {
                        if !donors.is_empty() {
                            options.push(self.option(
                                NativeReference::ZoneReplacement(0),
                                "Decline to copy".to_owned(),
                            )?);
                        }
                        for (index, &donor) in donors.iter().enumerate() {
                            let label = self.target_label(TargetRef::Object(donor))?;
                            options.push(self.option(
                                NativeReference::ZoneReplacement(index + 1),
                                format!("Copy {label}"),
                            )?);
                        }
                        let offset = options.len();
                        for (index, &(aura, host)) in battlefield_donors.iter().enumerate() {
                            let aura = self.target_label(TargetRef::Object(aura))?;
                            let host = self.target_label(TargetRef::Object(host))?;
                            options.push(self.option(
                                NativeReference::ZoneReplacement(index + offset),
                                format!("Copy {host} with {aura}"),
                            )?);
                        }
                        &[]
                    }
                    ZoneReplacementRequest::EntryController { opponents, .. } => {
                        for (index, seat) in opponents.iter().copied().enumerate() {
                            let label = self.target_label(TargetRef::Player(seat))?;
                            options.push(self.option(
                                NativeReference::ZoneReplacement(index),
                                format!("Enter under {label}’s control"),
                            )?);
                        }
                        &[]
                    }
                    ZoneReplacementRequest::Select { applications } => applications.as_slice(),
                    ZoneReplacementRequest::ConfirmOptional { application } => {
                        std::slice::from_ref(application)
                    }
                };
                // A hidden subject or source must never disclose an identity through a label.
                for (index, application) in applications.iter().enumerate() {
                    let subject = match self.visible_object(application.event.before()) {
                        Ok(object) => self.object_label(&object)?,
                        Err(NativeProjectionError::HiddenReference) => {
                            let id = application.event.before();
                            let authorized = self
                                .scope
                                .source
                                .execution()
                                .pending_search_entry_subjects()
                                .is_some_and(|(chooser, subjects)| {
                                    chooser == self.scope.binding.actor && subjects.contains(&id)
                                });
                            if authorized {
                                let object = self
                                    .scope
                                    .source
                                    .execution()
                                    .window()
                                    .cards()
                                    .get(id)
                                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                                let program = self
                                    .scope
                                    .source
                                    .execution()
                                    .base_program(id)
                                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                                self.display.object(object, program)?.characteristics.name
                            } else {
                                "the affected card".to_owned()
                            }
                        }
                        Err(error) => return Err(error),
                    };
                    let effect = if application.effect.created
                        == Some(spellwake_engine::effects::CreatedZoneEffect::CorpseReturn)
                    {
                        "exile the returned creature".to_owned()
                    } else if matches!(
                        application.effect.created,
                        Some(spellwake_engine::effects::CreatedZoneEffect::TemporaryLeaveExile(_))
                    ) {
                        "exile if it would leave the battlefield".to_owned()
                    } else if application.effect.madness {
                        "madness".to_owned()
                    } else if application.effect.unearth {
                        "unearth".to_owned()
                    } else {
                        match self.visible_object(application.effect.source) {
                            Ok(source) => {
                                let label = self.object_label(&source)?;
                                let description = self
                                    .scope
                                    .source
                                    .execution()
                                    .copiable_program(application.effect.source)
                                    .and_then(|program| {
                                        program.zone_replacements.iter().find(|ability| {
                                            ability.id == application.effect.ability
                                        })
                                    })
                                    .map(|ability| {
                                        format!(
                                            " ({:?} to {:?})",
                                            ability.destination, ability.replace_with
                                        )
                                    })
                                    .unwrap_or_default();
                                format!("{label}{description}")
                            }
                            Err(NativeProjectionError::HiddenReference) => {
                                "a replacement effect".to_owned()
                            }
                            Err(error) => return Err(error),
                        }
                    };
                    options.push(self.option(
                        NativeReference::ZoneReplacement(index),
                        format!("Apply {effect} to {subject}"),
                    )?);
                    if matches!(
                        frame.request(),
                        ZoneReplacementRequest::ConfirmOptional { .. }
                    ) {
                        options.push(self.option(
                            NativeReference::ZoneReplacement(1),
                            format!("Decline {effect} for {subject}"),
                        )?);
                    }
                }
                (
                    DecisionKind::ZoneReplacement,
                    PlayerDomain::Options {
                        options,
                        query: None,
                    },
                )
            }
            RuleFrame::Checks(CheckDecision::CleanupSelect(frame)) => (
                DecisionKind::Discard,
                self.objects_domain(frame.domain(), frame.required())?,
            ),
            RuleFrame::Mutation(_) => (
                DecisionKind::Number,
                PlayerDomain::Number {
                    minimum: 1.into(),
                    maximum: 2.into(),
                    mana_split: None,
                    piles: None,
                },
            ),
            RuleFrame::LibraryTop(frame) if frame.chooses_land_kind() => (
                DecisionKind::Number,
                PlayerDomain::Number {
                    minimum: 1.into(),
                    maximum: 2.into(),
                    mana_split: None,
                    piles: None,
                },
            ),
            RuleFrame::LibraryTop(frame)
                if frame.kind() == spellwake_engine::effects::LibraryChoiceKind::Search =>
            {
                use crate::player_wire::PlayerSearchGroups;
                use spellwake_engine::program::SearchPairConstraint;
                let engine = source.execution();
                let constraint = engine.search_pair_constraint(frame.entry(), frame.instruction());
                let mut name_groups = std::collections::BTreeMap::new();
                let mut power_groups = std::collections::BTreeMap::new();
                let mut groups = Vec::new();
                let mut inspected = Vec::new();
                let mut eligible = Vec::new();
                let mut entry_color_offers = Vec::new();
                let mut entry_reveal_offers = Vec::new();
                let matching: std::collections::BTreeSet<_> =
                    frame.eligible_results().iter().copied().collect();
                let library = frame.domain_top_first();
                let library_objects: std::collections::BTreeSet<_> =
                    library.iter().copied().collect();
                for id in library.iter().chain(matching.difference(&library_objects)) {
                    let physical = source
                        .execution()
                        .window()
                        .cards()
                        .get(*id)
                        .ok_or(NativeProjectionError::MissingNativeValue)?;
                    let program = source
                        .execution()
                        .copiable_program(*id)
                        .ok_or(NativeProjectionError::MissingNativeValue)?;
                    let label = self.display.object(physical, program)?.characteristics.name;
                    let label = if library_objects.contains(id) {
                        label
                    } else {
                        format!("{label} (graveyard)")
                    };
                    if matching.contains(id) {
                        let option = self.option(NativeReference::Object(*id), label.clone())?;
                        if let Some(colors) = frame.search_entry_color_options().get(id) {
                            entry_color_offers.push(PlayerSearchColorOffer {
                                object: option.handle.clone(),
                                colors: colors.iter().copied().map(mana).collect(),
                            });
                        }
                        if let Some(cards) = frame.search_entry_reveal_options().get(id) {
                            let cards = cards
                                .iter()
                                .map(|card| self.visible_object(*card))
                                .collect::<Result<Vec<_>, _>>()?;
                            entry_reveal_offers.push(PlayerSearchRevealOffer {
                                object: option.handle.clone(),
                                cards,
                            });
                        }
                        match constraint {
                            Some(SearchPairConstraint::DifferentNames) => {
                                let card = self
                                    .evaluated
                                    .get(*id)
                                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                                let mut row = Vec::new();
                                for name in
                                    engine.name_rules().comparison_forms(&card.current_names)
                                {
                                    let next = u32::try_from(name_groups.len())
                                        .map_err(|_| NativeProjectionError::InvalidSnapshot)?;
                                    row.push(*name_groups.entry(name.clone()).or_insert(next));
                                }
                                groups.push(row);
                            }
                            Some(SearchPairConstraint::DifferentPowers) => {
                                let card = self
                                    .evaluated
                                    .get(*id)
                                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                                let next = u32::try_from(power_groups.len())
                                    .map_err(|_| NativeProjectionError::InvalidSnapshot)?;
                                groups.push(
                                    card.power_toughness
                                        .as_ref()
                                        .map(|pt| {
                                            *power_groups
                                                .entry(pt.derived.power.clone())
                                                .or_insert(next)
                                        })
                                        .into_iter()
                                        .collect(),
                                );
                            }
                            _ => {}
                        }
                        eligible.push(option);
                    }
                    inspected.push(label);
                }
                (
                    DecisionKind::LibrarySearch,
                    PlayerDomain::LibrarySearch {
                        restriction: match constraint {
                            Some(SearchPairConstraint::DifferentNames) => {
                                Some(PlayerSearchGroups::DifferentNames { groups })
                            }
                            Some(SearchPairConstraint::DifferentPowers) => {
                                Some(PlayerSearchGroups::DifferentPowers { groups })
                            }
                            _ => None,
                        },
                        shared_land_type: frame.requires_shared_land_type(),
                        forest_and_plains: frame.requires_forest_and_plains(),
                        distinct_land_types: frame
                            .distinct_land_types()
                            .map(|(a, b)| [a.wire_label().to_owned(), b.wire_label().to_owned()]),
                        maximum: (frame.is_bounded_batch_search()
                            || frame.is_battlefield_batch_search())
                        .then(|| frame.search_batch_limit()),
                        mode: if frame.is_look_top() && frame.is_battlefield_batch_search() {
                            PlayerSearchMode::BattlefieldTimestampOrder
                        } else if frame.may_put_explored_card_in_graveyard() {
                            PlayerSearchMode::Explore
                        } else if frame.is_look_top() && !frame.is_bounded_batch_search() {
                            PlayerSearchMode::LookTop
                        } else if frame.is_hand_graveyard_search() {
                            PlayerSearchMode::HandGraveyard
                        } else if frame.is_exile_batch_search() {
                            PlayerSearchMode::ExileBatch
                        } else if frame.is_bounded_batch_search() {
                            PlayerSearchMode::HandBatch
                        } else if frame.offers_search_destination() {
                            PlayerSearchMode::BattlefieldOrHand
                        } else if frame.is_split_search() {
                            PlayerSearchMode::BattlefieldThenHand
                        } else if frame.is_battlefield_batch_search() {
                            PlayerSearchMode::BattlefieldTimestampOrder
                        } else {
                            PlayerSearchMode::Single
                        },
                        required: frame.requires_search_result(),
                        cast_offers: vec![],
                        entry_color_offers,
                        entry_reveal_offers,
                        inspected,
                        eligible,
                    },
                )
            }
            RuleFrame::LibraryTop(frame)
                if matches!(
                    frame.kind(),
                    spellwake_engine::effects::LibraryChoiceKind::Scry
                        | spellwake_engine::effects::LibraryChoiceKind::Surveil
                ) =>
            {
                let mut inspected = Vec::with_capacity(frame.domain_top_first().len());
                for id in frame.domain_top_first() {
                    let physical = source
                        .execution()
                        .window()
                        .cards()
                        .get(*id)
                        .ok_or(NativeProjectionError::MissingNativeValue)?;
                    let program = source
                        .execution()
                        .copiable_program(*id)
                        .ok_or(NativeProjectionError::MissingNativeValue)?;
                    let label = self.display.object(physical, program)?.characteristics.name;
                    inspected.push(self.option(NativeReference::Object(*id), label)?);
                }
                let kind = if frame.kind() == spellwake_engine::effects::LibraryChoiceKind::Scry {
                    DecisionKind::Scry
                } else {
                    DecisionKind::Surveil
                };
                (kind, PlayerDomain::LibraryTop { inspected })
            }
            RuleFrame::LibraryTop(_) => return Err(NativeBridgeError::Unsupported.into()),
            RuleFrame::ResolutionSelect(frame) => {
                let mut domain =
                    self.objects_range(frame.domain(), frame.minimum(), frame.required())?;
                if let PlayerDomain::Objects { prior_choices, .. } = &mut domain {
                    for (seat, object) in source.execution().prior_public_exile_choices() {
                        prior_choices.push(PlayerCardVote {
                            seat_id: self.app_seat(seat)?,
                            object: self.visible_object(object)?,
                        });
                    }
                }
                (DecisionKind::SelectResolution, domain)
            }
            RuleFrame::CounterReplacement(frame) => (
                DecisionKind::Number,
                PlayerDomain::Number {
                    minimum: 0.into(),
                    maximum: RulesInteger::from_usize(frame.doublers()),
                    mana_split: None,
                    piles: None,
                },
            ),
            RuleFrame::TransformOrder(f) => (
                DecisionKind::TransformOrder,
                self.object_order(f.objects())?,
            ),
            RuleFrame::UntapKeepTapped(f) => {
                let objects = f
                    .objects()
                    .iter()
                    .map(|id| self.visible_object(*id))
                    .collect::<Result<Vec<_>, _>>()?;
                let optional_objects = f
                    .optional_objects()
                    .iter()
                    .map(|id| self.visible_object(*id))
                    .collect::<Result<Vec<_>, _>>()?;
                let untap_caps = f
                    .untap_caps()
                    .iter()
                    .map(|(cands, max_u)| {
                        let candidates = cands
                            .iter()
                            .map(|id| self.visible_object(*id))
                            .collect::<Result<Vec<_>, _>>()?;
                        Ok(crate::player_wire::PlayerUntapCap {
                            candidates,
                            max_untap: count(*max_u)?,
                        })
                    })
                    .collect::<Result<Vec<_>, NativeProjectionError>>()?;
                let untap_type_choices = f
                    .untap_type_choices()
                    .iter()
                    .map(|(gov, groups)| {
                        let governed = gov
                            .iter()
                            .map(|id| self.visible_object(*id))
                            .collect::<Result<Vec<_>, _>>()?;
                        let type_groups = groups
                            .iter()
                            .map(|g| {
                                g.iter()
                                    .map(|id| self.visible_object(*id))
                                    .collect::<Result<Vec<_>, _>>()
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        Ok(crate::player_wire::PlayerUntapTypeChoice {
                            governed,
                            type_groups,
                        })
                    })
                    .collect::<Result<Vec<_>, NativeProjectionError>>()?;
                let default_keep_tapped = f
                    .sample_valid_keep_tapped()
                    .into_iter()
                    .map(|id| self.visible_object(id))
                    .collect::<Result<Vec<_>, _>>()?;
                let min_keep = f.minimum_keep_tapped();
                (
                    DecisionKind::SelectResolution,
                    PlayerDomain::Objects {
                        prior_choices: vec![],
                        prior_votes: vec![],
                        objects,
                        minimum: count(min_keep)?,
                        maximum: count(f.objects().len())?,
                        untap_constraints: Some(crate::player_wire::PlayerUntapConstraints {
                            optional_objects,
                            untap_caps,
                            untap_type_choices,
                            default_keep_tapped,
                        }),
                    },
                )
            }
            RuleFrame::LinkedReturnOrder(f) if source.execution().is_looked_graveyard_order(f) => {
                let mut objects = Vec::new();
                let mut labels = Vec::new();
                for id in f.objects() {
                    let card = source
                        .execution()
                        .window()
                        .cards()
                        .get(*id)
                        .ok_or(NativeProjectionError::MissingNativeValue)?;
                    let program = source
                        .execution()
                        .copiable_program(*id)
                        .ok_or(NativeProjectionError::MissingNativeValue)?;
                    let label = self.display.object(card, program)?.characteristics.name;
                    let option = self.option(NativeReference::Object(*id), label)?;
                    objects.push(option.handle.clone());
                    labels.push(option.into());
                }
                (
                    DecisionKind::LinkedReturnOrder,
                    PlayerDomain::Ordering {
                        objects,
                        labels,
                        oldest_first: false,
                    },
                )
            }
            RuleFrame::LinkedReturnOrder(f) => (
                DecisionKind::LinkedReturnOrder,
                self.object_order(f.objects())?,
            ),
            RuleFrame::ResolutionGraveyardOrder(frame) => (
                DecisionKind::OrderResolutionGraveyard,
                self.object_order(frame.domain())?,
            ),
            RuleFrame::OptionalEffect(frame) if frame.exile_cast().is_some() => {
                let offer = frame
                    .exile_cast()
                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                let domain = if let Some(right) = &offer.split_right {
                    PlayerDomain::SplitCast {
                        left: if offer.normal_available {
                            Some(Box::new(self.spell_offer_domain(offer)?))
                        } else {
                            None
                        },
                        right: Box::new(self.spell_offer_domain(right)?),
                    }
                } else if let Some(alternate) = &offer.adventure {
                    PlayerDomain::AdventureCast {
                        normal: if offer.normal_available {
                            Some(Box::new(self.spell_offer_domain(offer)?))
                        } else {
                            None
                        },
                        adventure: Box::new(self.spell_offer_domain(alternate)?),
                    }
                } else {
                    self.spell_offer_domain(offer)?
                };
                (DecisionKind::OptionalEffect, domain)
            }
            RuleFrame::OptionalEffect(frame) => {
                let options = frame
                    .options()
                    .iter()
                    .map(|choice| {
                        if let OptionalEffectChoice::PermanentTypeOrder(order) = choice {
                            let labels = order.map(|kind| match kind {
                                spellwake_engine::program::CardType::Artifact => "artifacts",
                                spellwake_engine::program::CardType::Creature => "creatures",
                                spellwake_engine::program::CardType::Land => "lands",
                                _ => "permanents",
                            });
                            return self.option(
                                NativeReference::OptionalEffect(*choice),
                                labels.join(", then "),
                            );
                        }
                        let mut option =
                            self.option(
                                NativeReference::OptionalEffect(*choice),
                                match choice {
                                    OptionalEffectChoice::Take if frame.rebound_or_buyback() => {
                                        if source.execution().window().resolving().is_some_and(
                                            |entry| entry.exiles_if_put_into_graveyard(),
                                        ) {
                                            "Exile the spell"
                                        } else {
                                            "Exile with rebound"
                                        }
                                    }
                                    OptionalEffectChoice::Decline if frame.rebound_or_buyback() => {
                                        "Return to hand with buyback"
                                    }
                                    OptionalEffectChoice::PermanentType(
                                        spellwake_engine::program::CardType::Artifact,
                                    ) => "Artifact",
                                    OptionalEffectChoice::PermanentType(
                                        spellwake_engine::program::CardType::Battle,
                                    ) => "Battle",
                                    OptionalEffectChoice::PermanentType(
                                        spellwake_engine::program::CardType::Creature,
                                    ) => "Creature",
                                    OptionalEffectChoice::PermanentType(
                                        spellwake_engine::program::CardType::Enchantment,
                                    ) => "Enchantment",
                                    OptionalEffectChoice::PermanentType(
                                        spellwake_engine::program::CardType::Land,
                                    ) => "Land",
                                    OptionalEffectChoice::PermanentType(
                                        spellwake_engine::program::CardType::Planeswalker,
                                    ) => "Planeswalker",
                                    OptionalEffectChoice::PermanentType(_) => {
                                        return Err(NativeProjectionError::MissingNativeValue);
                                    }
                                    OptionalEffectChoice::Take => "Take effect",
                                    OptionalEffectChoice::Decline => "Decline effect",
                                    OptionalEffectChoice::PermanentTypeOrder(_) => {
                                        return Err(NativeProjectionError::MissingNativeValue);
                                    }
                                }
                                .into(),
                            )?;
                        if !frame.rebound_or_buyback() {
                            option.take_effect = match choice {
                                OptionalEffectChoice::Take => Some(true),
                                OptionalEffectChoice::Decline => Some(false),
                                _ => None,
                            };
                        }
                        Ok(option)
                    })
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::OptionalEffect,
                    PlayerDomain::Options {
                        options,
                        query: None,
                    },
                )
            }
            RuleFrame::ResolutionPayment(frame) => {
                let cost = frame.cost();
                let spend_policy = self
                    .scope
                    .source
                    .execution()
                    .general_mana_spend_policy(frame.payer());
                let available = |kind| {
                    self.scope
                        .source
                        .execution()
                        .unrestricted_mana(frame.payer(), kind)
                };
                let allowed_color = |color: ManaType| {
                    frame.restricted_colors().is_none_or(|allowed| {
                        allowed
                            .iter()
                            .any(|&req| spend_policy.can_pay_pip(color, req))
                    })
                };
                let total = if frame.variable() {
                    ManaType::ALL
                        .into_iter()
                        .filter(|color| allowed_color(*color))
                        .fold(0.into(), |sum: spellwake_contracts::RulesInteger, kind| {
                            sum.plus(&available(kind))
                        })
                        .max(cost.total())
                } else {
                    cost.total()
                };
                let minimum_spend = cost
                    .required
                    .iter()
                    .map(|(kind, amount)| {
                        Ok(ManaSpend {
                            color: mana(*kind),
                            amount: quantity(amount)?,
                        })
                    })
                    .collect::<Result<_, NativeProjectionError>>()?;
                // Allocation bounds quote the exact cost, not current affordability.
                // A fresh pool is projected separately; native Pay owns that check.
                let maximum_spend = ManaType::ALL
                    .into_iter()
                    .filter(|color| allowed_color(*color))
                    .map(|kind| {
                        Ok(ManaSpend {
                            color: mana(kind),
                            amount: quantity(&if frame.variable() {
                                available(kind).max(cost.total())
                            } else {
                                cost.total()
                            })?,
                        })
                    })
                    .collect::<Result<_, NativeProjectionError>>()?;
                (
                    DecisionKind::ResolutionPayment,
                    PlayerDomain::Payment {
                        payer_seat_id: (frame.payer() != self.scope.binding.actor)
                            .then(|| self.app_seat(frame.payer()))
                            .transpose()?,
                        minimum_spend,
                        maximum_spend,
                        total: quantity(&total)?,
                        allow_decline: true,
                        up_to: frame.variable(),
                        mana_spend: project_mana_spend_policy(&spend_policy),
                    },
                )
            }
            RuleFrame::TimestampOrder(frame) => {
                let mut objects = vec![];
                let mut labels = vec![];
                for preview in frame.members() {
                    let label = self.display.token_preview(preview)?;
                    let handle = self.issue(NativeReference::TokenMember(preview.member))?;
                    objects.push(handle.clone());
                    labels.push(
                        PlayerOption {
                            take_effect: None,
                            handle,
                            label,
                            option_object: None,
                            copy_choice: None,
                        }
                        .into(),
                    );
                }
                (
                    DecisionKind::TimestampOrder,
                    PlayerDomain::Ordering {
                        objects,
                        labels,
                        oldest_first: false,
                    },
                )
            }
            RuleFrame::Checks(CheckDecision::CleanupDiscard(frame)) => (
                DecisionKind::Discard,
                self.objects_domain(frame.domain(), frame.required())?,
            ),
            RuleFrame::Checks(CheckDecision::BattleProtector(frame)) => {
                let targets = frame
                    .domain()
                    .iter()
                    .map(|&seat| self.target(TargetRef::Player(seat)))
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::OpponentChoice,
                    PlayerDomain::Targets { targets },
                )
            }
            RuleFrame::Checks(CheckDecision::ReturnCommanders(frame)) => (
                DecisionKind::ReturnCommanders,
                self.objects_range(frame.domain(), 0, frame.domain().len())?,
            ),
            RuleFrame::Checks(CheckDecision::GraveyardOrder(frame)) => (
                DecisionKind::OrderGraveyard,
                self.object_order(frame.domain())?,
            ),
            RuleFrame::Checks(CheckDecision::Legend(frame)) => {
                let conflicts = frame
                    .conflicts()
                    .iter()
                    .map(|conflict| {
                        Ok(LegendDomain {
                            conflict: self.issue(NativeReference::Legend(conflict.id()))?,
                            objects: conflict
                                .domain()
                                .iter()
                                .map(|id| self.visible_object(*id))
                                .collect::<Result<_, _>>()?,
                        })
                    })
                    .collect::<Result<_, NativeProjectionError>>()?;
                (DecisionKind::KeepLegend, PlayerDomain::Legend { conflicts })
            }
            RuleFrame::Triggers(frame) => {
                let mut objects = vec![];
                let mut labels = vec![];
                for id in frame.instances() {
                    if let Some(kind) = source.execution().waiting_delayed_trigger_kind(*id) {
                        let handle = self.issue(NativeReference::Trigger(*id))?;
                        objects.push(handle.clone());
                        labels.push(PlayerOrderLabel {
                            source_object: None,
                            oracle_text: None,
                            handle,
                            label: delayed_trigger_label(kind).into(),
                        });
                        continue;
                    }
                    if let Some(emblem) = source.execution().waiting_emblem_trigger(*id) {
                        let handle = self.issue(NativeReference::Trigger(*id))?;
                        objects.push(handle.clone());
                        labels.push(PlayerOrderLabel {
                            source_object: None,
                            oracle_text: None,
                            handle,
                            label: self.emblem_label(emblem)?,
                        });
                        continue;
                    }
                    if let Some((_, beneficiary)) = source.execution().waiting_monarch_trigger(*id)
                    {
                        let handle = self.issue(NativeReference::Trigger(*id))?;
                        objects.push(handle.clone());
                        labels.push(PlayerOrderLabel {
                            source_object: None,
                            oracle_text: None,
                            handle,
                            label: if beneficiary.is_some() {
                                "Combat damage: become monarch"
                            } else {
                                "Monarch: draw a card"
                            }
                            .into(),
                        });
                        continue;
                    }
                    if source.execution().waiting_speed_trigger(*id).is_some() {
                        let handle = self.issue(NativeReference::Trigger(*id))?;
                        objects.push(handle.clone());
                        labels.push(PlayerOrderLabel {
                            source_object: None,
                            oracle_text: None,
                            handle,
                            label: "Increase speed".into(),
                        });
                        continue;
                    }
                    let instance = source
                        .execution()
                        .waiting_triggers()
                        .find(|value| value.id == *id)
                        .ok_or(NativeProjectionError::MissingNativeValue)?;
                    let id_source = instance.source.object.id();
                    let hidden = instance.source.object.face_down().is_some();
                    let source_object = if !hidden && self.visible.contains(&id_source) {
                        Some(self.visible_object(id_source)?)
                    } else {
                        None
                    };
                    let label = if let Some(ref handle) = source_object {
                        self.object_label(handle)?
                    } else if hidden {
                        "Triggered ability".into()
                    } else {
                        self.display.trigger(instance)?
                    };
                    let handle = self.issue(NativeReference::Trigger(*id))?;
                    objects.push(handle.clone());
                    labels.push(PlayerOrderLabel {
                        handle,
                        label,
                        source_object,
                        oracle_text: if hidden {
                            None
                        } else {
                            instance.oracle_text().map(ToString::to_string)
                        },
                    });
                }
                (
                    DecisionKind::OrderTriggers,
                    PlayerDomain::Ordering {
                        objects,
                        labels,
                        oldest_first: source.execution().stack_resolves_oldest_first(),
                    },
                )
            }
            RuleFrame::RevealedPiles(frame) => {
                use spellwake_engine::effects::PileChoice;
                match frame.choice() {
                    PileChoice::Take { first, second } => (
                        DecisionKind::Number,
                        PlayerDomain::Number {
                            minimum: 1.into(),
                            maximum: 2.into(),
                            mana_split: None,
                            piles: Some([
                                first
                                    .iter()
                                    .map(|&id| self.visible_object(id))
                                    .collect::<Result<_, _>>()?,
                                second
                                    .iter()
                                    .map(|&id| self.visible_object(id))
                                    .collect::<Result<_, _>>()?,
                            ]),
                        },
                    ),
                    PileChoice::Divide(ids)
                    | PileChoice::BottomOrder(ids)
                    | PileChoice::GraveyardOrder(ids) => {
                        let mut options = Vec::with_capacity(ids.len());
                        for &id in ids {
                            let label = self.revealed_library_card_name(id)?;
                            options.push(self.option(NativeReference::Object(id), label)?);
                        }
                        if matches!(
                            frame.choice(),
                            PileChoice::BottomOrder(_) | PileChoice::GraveyardOrder(_)
                        ) {
                            (
                                DecisionKind::LinkedReturnOrder,
                                PlayerDomain::Ordering {
                                    oldest_first: false,
                                    objects: options
                                        .iter()
                                        .map(|option| option.handle.clone())
                                        .collect(),
                                    labels: options.into_iter().map(Into::into).collect(),
                                },
                            )
                        } else {
                            (
                                DecisionKind::LibrarySearch,
                                PlayerDomain::LibrarySearch {
                                    maximum: None,
                                    mode: PlayerSearchMode::DividePile,
                                    required: false,
                                    shared_land_type: false,
                                    restriction: None,
                                    forest_and_plains: false,
                                    distinct_land_types: None,
                                    inspected: options
                                        .iter()
                                        .map(|option| option.label.clone())
                                        .collect(),
                                    eligible: options,
                                    cast_offers: vec![],
                                    entry_color_offers: vec![],
                                    entry_reveal_offers: vec![],
                                },
                            )
                        }
                    }
                }
            }
            RuleFrame::DrawReplacement(frame) => {
                use spellwake_engine::effects::DrawReplacementDomain;
                match &frame.domain {
                    DrawReplacementDomain::Miracle { card } => {
                        let name = self.revealed_library_card_name(*card)?;
                        let options = vec![
                            self.option(
                                NativeReference::MiracleReveal(true),
                                format!("Reveal {name} for Miracle"),
                            )?,
                            self.option(
                                NativeReference::MiracleReveal(false),
                                "Draw without revealing".to_owned(),
                            )?,
                        ];
                        (
                            DecisionKind::OptionalEffect,
                            PlayerDomain::Options {
                                options,
                                query: None,
                            },
                        )
                    }
                    DrawReplacementDomain::LandKind => {
                        let options = [
                            (None, "Draw a card"),
                            (Some(true), "Land"),
                            (Some(false), "Nonland"),
                        ]
                        .into_iter()
                        .map(|(kind, label)| {
                            self.option(NativeReference::DrawLandKind(kind), label.into())
                        })
                        .collect::<Result<_, _>>()?;
                        (
                            DecisionKind::OptionalEffect,
                            PlayerDomain::Options {
                                options,
                                query: None,
                            },
                        )
                    }
                    DrawReplacementDomain::Collector(seats)
                    | DrawReplacementDomain::OpponentLibrary(seats) => {
                        let targets = seats
                            .iter()
                            .map(|&seat| self.target(TargetRef::Player(seat)))
                            .collect::<Result<_, _>>()?;
                        (
                            DecisionKind::OpponentChoice,
                            PlayerDomain::Targets { targets },
                        )
                    }
                    DrawReplacementDomain::RevealOpponentPayLife { card, life_cost } => {
                        let name = self.revealed_library_card_name(*card)?;
                        let options = vec![
                            self.option(
                                NativeReference::MiracleReveal(true),
                                format!("Pay {life_cost} life to put {name} into graveyard"),
                            )?,
                            self.option(
                                NativeReference::MiracleReveal(false),
                                "Let player draw".to_owned(),
                            )?,
                        ];
                        (
                            DecisionKind::OptionalEffect,
                            PlayerDomain::Options {
                                options,
                                query: None,
                            },
                        )
                    }
                    DrawReplacementDomain::Bottom(objects) => {
                        let labels = objects
                            .iter()
                            .map(|&id| {
                                self.option(
                                    NativeReference::Object(id),
                                    self.revealed_library_card_name(id)?,
                                )
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        (
                            DecisionKind::LinkedReturnOrder,
                            PlayerDomain::Ordering {
                                oldest_first: false,
                                objects: labels
                                    .iter()
                                    .map(|option| option.handle.clone())
                                    .collect(),
                                labels: labels.into_iter().map(Into::into).collect(),
                            },
                        )
                    }
                    DrawReplacementDomain::OrderSources(sources) => {
                        let targets = sources
                            .iter()
                            .map(|&id| self.target(TargetRef::Object(id)))
                            .collect::<Result<_, _>>()?;
                        (
                            DecisionKind::ReplacementChooser,
                            PlayerDomain::Targets { targets },
                        )
                    }
                    DrawReplacementDomain::Dredge(objects) => {
                        let mut options = vec![self.option(
                            NativeReference::DrawLandKind(None),
                            "Draw normally".to_owned(),
                        )?];
                        for &id in objects {
                            let label = format!("Dredge {}", self.revealed_library_card_name(id)?);
                            options.push(self.option(NativeReference::Object(id), label)?);
                        }
                        (
                            DecisionKind::OptionalEffect,
                            PlayerDomain::Options {
                                options,
                                query: None,
                            },
                        )
                    }
                }
            }
            RuleFrame::DamageSourceChoice(frame) => {
                let mut options = Vec::with_capacity(frame.sources().len());
                for &damage_source in frame.sources() {
                    let label = match damage_source {
                        spellwake_engine::damage::DamageSourceId::Object(id) => {
                            if let Some(object) = source.execution().window().cards().get(id) {
                                if matches!(object.zone(), ObjectZone::Library(_))
                                    || matches!(object.zone(), ObjectZone::Hand(seat) if seat != self.scope.binding.actor)
                                {
                                    return Err(NativeProjectionError::HiddenReference);
                                }
                                if object.face_down().is_some() {
                                    "a face-down source".to_owned()
                                } else {
                                    let program =
                                        source.execution().copiable_program(id).or_else(|| {
                                            object.card_id().and_then(|cid| {
                                                source
                                                    .execution()
                                                    .programs()
                                                    .find(|(key, _)| *key == cid)
                                                    .map(|(_, p)| p)
                                            })
                                        });
                                    let base = if let Some(program) = program {
                                        self.display.object(object, program)?.characteristics.name
                                    } else {
                                        "a source".to_owned()
                                    };
                                    match object.zone() {
                                        ObjectZone::Stack => format!("{base} (spell)"),
                                        ObjectZone::Command => format!("{base} (command zone)"),
                                        _ => base,
                                    }
                                }
                            } else if let Some(departed) =
                                source.execution().departed_damage_sources().get(&id)
                            {
                                if departed.object.face_down().is_some() {
                                    "a face-down source".to_owned()
                                } else {
                                    let program =
                                        source.execution().copiable_program(id).or_else(|| {
                                            departed.object.card_id().and_then(|cid| {
                                                source
                                                    .execution()
                                                    .programs()
                                                    .find(|(key, _)| *key == cid)
                                                    .map(|(_, p)| p)
                                            })
                                        });
                                    if let Some(program) = program {
                                        format!(
                                            "{} (departed source)",
                                            self.display
                                                .object(&departed.object, program)?
                                                .characteristics
                                                .name
                                        )
                                    } else {
                                        "a departed source".to_owned()
                                    }
                                }
                            } else {
                                return Err(NativeProjectionError::MissingNativeValue);
                            }
                        }
                        spellwake_engine::damage::DamageSourceId::SpellCopy(entry_id) => {
                            if let Some(name) = source
                                .execution()
                                .stack_copiable_names(entry_id)
                                .and_then(|names| names.iter().next())
                            {
                                format!("{} (spell copy)", name.as_str())
                            } else {
                                "a spell copy".to_owned()
                            }
                        }
                        spellwake_engine::damage::DamageSourceId::Emblem(id) => {
                            self.emblem_label(id)?
                        }
                    };
                    options.push(self.option(NativeReference::DamageSource(damage_source), label)?);
                }
                (
                    DecisionKind::DamageSource,
                    PlayerDomain::Options {
                        options,
                        query: None,
                    },
                )
            }
            RuleFrame::OpponentChoice(frame) => {
                let targets = frame
                    .opponents()
                    .iter()
                    .map(|seat| self.target(TargetRef::Player(*seat)))
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::OpponentChoice,
                    PlayerDomain::Targets { targets },
                )
            }
            RuleFrame::ReplacementChooser(frame) => {
                let targets = frame
                    .candidates()
                    .iter()
                    .map(|&seat| self.target(TargetRef::Player(seat)))
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::ReplacementChooser,
                    PlayerDomain::Targets { targets },
                )
            }
            RuleFrame::MyriadDefender(frame) => {
                let targets = frame
                    .defenders()
                    .map(|target| self.target(target))
                    .collect::<Result<Vec<_>, _>>()?;
                (
                    DecisionKind::MyriadDefender,
                    PlayerDomain::TargetList {
                        secondary_targets: vec![],
                        minimum: count(usize::from(!frame.may_decline()))?,
                        maximum: count(1)?,
                        targets,
                        target_slots: None,
                    },
                )
            }
            RuleFrame::ReselectAttackDefender(frame) => {
                let targets: Vec<_> = frame
                    .defenders()
                    .map(|target| self.target(target))
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::ReselectAttackDefender,
                    PlayerDomain::TargetList {
                        secondary_targets: vec![],
                        minimum: count(0)?,
                        maximum: count(targets.len().min(1))?,
                        targets,
                        target_slots: None,
                    },
                )
            }
            RuleFrame::TokenDefender(frame) => {
                let targets = frame
                    .defenders()
                    .map(|target| self.target(target))
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::TokenDefender,
                    PlayerDomain::Targets { targets },
                )
            }
            RuleFrame::TriggerTarget(frame) if frame.modal().is_some() => {
                let labels = self.trigger_text(frame.instance())?;
                let visible_source = source
                    .execution()
                    .waiting_triggers()
                    .find(|item| item.id == frame.instance())
                    .filter(|item| item.source.object.face_down().is_none())
                    .map(|item| item.source.object.id())
                    .filter(|id| self.visible.contains(id))
                    .map(|id| self.visible_object(id))
                    .transpose()?;
                let modal = frame
                    .modal()
                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                let modes = modal
                    .modes
                    .iter()
                    .map(|mode| {
                        Ok(crate::player_wire::PlayerImpulseMode {
                            label: labels.get(usize::from(mode.index)).cloned(),
                            index: mode.index,
                            target_required: mode.target_required,
                            multiple: mode.multiple.map(|(minimum, maximum)| [minimum, maximum]),
                            targets: mode
                                .targets
                                .iter()
                                .map(|target| self.target(*target))
                                .collect::<Result<_, _>>()?,
                        })
                    })
                    .collect::<Result<Vec<_>, NativeProjectionError>>()?;
                (
                    DecisionKind::Modes,
                    PlayerDomain::TriggerModes {
                        source: visible_source,
                        minimum: modal.minimum,
                        maximum: modal.maximum,
                        distinct_targets: modal.distinct_targets,
                        allow_repeat: modal.allow_repeat,
                        optional: modal.optional,
                        modes,
                    },
                )
            }
            RuleFrame::TriggerTarget(frame) if frame.ordered_any_target_bounds().is_some() => {
                let (min, max) = frame
                    .ordered_any_target_bounds()
                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                let mut limit = max.min(frame.domain().len());
                let secondary_targets = if let Some(groups) = frame.secondary_targets() {
                    limit = if groups.values().any(|choices| !choices.is_empty()) {
                        2
                    } else {
                        1
                    };
                    groups
                        .iter()
                        .map(|(primary, targets)| {
                            Ok(crate::player_wire::PlayerSecondaryTargets {
                                primary: self.target(*primary)?,
                                targets: targets
                                    .iter()
                                    .map(|target| self.target(*target))
                                    .collect::<Result<_, _>>()?,
                            })
                        })
                        .collect::<Result<Vec<_>, NativeProjectionError>>()?
                } else {
                    Vec::new()
                };
                (
                    DecisionKind::TriggerTarget,
                    PlayerDomain::TargetList {
                        targets: frame
                            .domain()
                            .iter()
                            .map(|target| self.target(*target))
                            .collect::<Result<_, _>>()?,
                        minimum: count(min)?,
                        maximum: count(limit)?,
                        secondary_targets,
                        target_slots: None,
                    },
                )
            }
            RuleFrame::TriggerTarget(frame) if frame.permanent_target_bounds().is_some() => {
                let (min, max) = frame
                    .permanent_target_bounds()
                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                let ids = frame
                    .domain()
                    .iter()
                    .map(|target| match target {
                        TargetRef::Object(object) => Ok(*object),
                        _ => Err(NativeProjectionError::MissingNativeValue),
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                (
                    DecisionKind::TriggerTarget,
                    self.objects_range(&ids, min, max.min(ids.len()))?,
                )
            }
            RuleFrame::TriggerTarget(frame) if frame.target_slots().is_some() => {
                let slots = frame
                    .target_slots()
                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                let projected_slots = slots
                    .iter()
                    .map(
                        |slot| -> Result<PlayerTargetSlotDomain, NativeProjectionError> {
                            Ok(PlayerTargetSlotDomain {
                                slot_index: slot.slot_index,
                                minimum: u16::try_from(slot.minimum)
                                    .map_err(|_| NativeProjectionError::MissingNativeValue)?,
                                maximum: u16::try_from(slot.maximum)
                                    .map_err(|_| NativeProjectionError::MissingNativeValue)?,
                                targets: slot
                                    .targets
                                    .iter()
                                    .map(|t| self.target(*t))
                                    .collect::<Result<Vec<_>, _>>()?,
                                per_player_seat_id: slot
                                    .per_player_seat
                                    .map(|seat| self.app_seat(seat))
                                    .transpose()?,
                                division_total: slot.division_total.clone(),
                            })
                        },
                    )
                    .collect::<Result<Vec<_>, _>>()?;
                let targets = frame
                    .domain()
                    .iter()
                    .map(|target| self.target(*target))
                    .collect::<Result<Vec<_>, _>>()?;
                let min_total: usize = slots.iter().map(|s| s.minimum).sum();
                let max_total: usize = slots.iter().map(|s| s.maximum).sum();
                (
                    DecisionKind::TriggerTarget,
                    PlayerDomain::TargetList {
                        targets,
                        minimum: quantity(&RulesInteger::from_usize(min_total))?,
                        maximum: quantity(&RulesInteger::from_usize(max_total))?,
                        secondary_targets: Vec::new(),
                        target_slots: Some(projected_slots),
                    },
                )
            }
            RuleFrame::TriggerTarget(frame) => {
                let targets = frame
                    .domain()
                    .iter()
                    .map(|target| self.target(*target))
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::TriggerTarget,
                    PlayerDomain::Targets { targets },
                )
            }
            RuleFrame::TokenAuraChoice(frame) => {
                let targets = frame
                    .domain()
                    .iter()
                    .map(|target| self.target(*target))
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::LinkedAuraChoice,
                    PlayerDomain::Targets { targets },
                )
            }
            RuleFrame::LinkedAuraChoice(frame) => {
                let targets = frame
                    .domain()
                    .iter()
                    .map(|target| self.target(*target))
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::LinkedAuraChoice,
                    PlayerDomain::Targets { targets },
                )
            }
            RuleFrame::Combat(CombatDecision::Attackers(frame)) if frame.payment().is_some() => {
                let cost = frame
                    .payment()
                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                (
                    DecisionKind::DeclareAttackers,
                    self.combat_payment_domain(cost)?,
                )
            }
            RuleFrame::Combat(CombatDecision::Attackers(frame)) => {
                // Delegate mandatory-attack detection to the authoritative engine
                // `DecisionSession::query_combat_declaration` instead of speculative probing.
                let staged = source.execution().has_staged_team_combat_declarations();
                let session = spellwake_engine::decision_session::DecisionSession::new(
                    source,
                    pending.chooser(),
                );
                let requires_attack = match session.query_combat_declaration(None) {
                    Ok(Some(query)) => query.requires_declaration,
                    Ok(None) => false,
                    Err(spellwake_engine::decision_session::DecisionSessionError::Native(
                        cause,
                    )) => {
                        self.scope.observe_fault(&cause);
                        false
                    }
                    Err(_) => false,
                };
                let defenders: Vec<_> = frame
                    .defenders()
                    .iter()
                    .copied()
                    .map(TargetRef::Player)
                    .chain(
                        frame
                            .planeswalkers()
                            .iter()
                            .chain(frame.battles())
                            .copied()
                            .map(TargetRef::Object),
                    )
                    .collect();
                let choices = frame
                    .eligible_attackers()
                    .iter()
                    .map(|id| {
                        let mut prices = Vec::new();
                        let mut offered = Vec::new();
                        for &target in &defenders {
                            if frame
                                .forbidden_defenders()
                                .get(id)
                                .is_some_and(|d| d.contains(&target))
                                || frame
                                    .required_attacks()
                                    .get(id)
                                    .is_some_and(|d| !d.contains(&target))
                            {
                                continue;
                            }
                            let defender = self.target(target)?;
                            if let Some(cost) = frame.attacker_cost(*id, target) {
                                prices.push(attack_price(defender.clone(), cost)?);
                            }
                            offered.push(defender);
                        }
                        Ok(AttackerDomain {
                            prices,
                            banding: frame.banding_attackers().contains(id),
                            band_qualities: frame
                                .band_qualities(*id)
                                .map(|quality| {
                                    band_quality(quality, source.execution().creature_vocabulary())
                                })
                                .collect::<Result<_, _>>()?,
                            bands_with_other: frame
                                .bands_with_other(*id)
                                .map(|quality| {
                                    band_quality(quality, source.execution().creature_vocabulary())
                                })
                                .collect::<Result<_, _>>()?,
                            attacker: self.visible_object(*id)?,
                            defenders: offered,
                        })
                    })
                    .collect::<Result<_, NativeProjectionError>>()?;
                let choices: Vec<AttackerDomain> = choices;
                let mut attack_limits = Vec::new();
                for (target, limit) in frame.remaining_defender_limits() {
                    let defender = self.target(target)?;
                    if choices
                        .iter()
                        .any(|choice| choice.defenders.contains(&defender))
                    {
                        attack_limits.push(crate::player_wire::PlayerAttackLimit {
                            defender,
                            maximum: u16::try_from(limit)
                                .map_err(|_| NativeProjectionError::MissingNativeValue)?,
                        });
                    }
                }
                let mut prices = Vec::new();
                for (&defender, cost) in frame.defender_costs() {
                    let defender = self.target(defender)?;
                    if choices
                        .iter()
                        .any(|entry| entry.defenders.contains(&defender))
                    {
                        prices.push(attack_price(defender, cost)?);
                    }
                }
                (
                    DecisionKind::DeclareAttackers,
                    PlayerDomain::Attackers {
                        staged_plan: if requires_attack {
                            source
                                .execution()
                                .attack_requirement_plan()
                                .map_err(|_| NativeProjectionError::MissingNativeValue)?
                                .into_iter()
                                .map(|(id, target)| {
                                    Ok(crate::player_wire::AttackerAssignment {
                                        attacker: self.visible_object(id)?,
                                        defender: self.target(target)?,
                                        band: None,
                                    })
                                })
                                .collect::<Result<_, NativeProjectionError>>()?
                        } else {
                            Vec::new()
                        },
                        requires_attack,
                        attack_limits,
                        prices,
                        capped_defenders: frame
                            .capped_defenders()
                            .iter()
                            .map(|&id| self.app_seat(id))
                            .collect::<Result<_, _>>()?,
                        single_attacker: frame.single_attacker(),
                        max_attackers: frame
                            .remaining_attack_limit()
                            .map(u16::try_from)
                            .transpose()
                            .map_err(|_| NativeProjectionError::MissingNativeValue)?,
                        forbid_odd_attack_count: frame.forbidden_attack_parity(),
                        allow_restart: staged,
                        choices,
                        // Under a shared cap this player can defer to an
                        // equally qualified teammate or the teammate may
                        // already have satisfied the team's requirement.
                        required: if requires_attack {
                            frame
                                .required_attacks()
                                .keys()
                                .map(|id| self.visible_object(*id))
                                .collect::<Result<_, _>>()?
                        } else {
                            Vec::new()
                        },
                    },
                )
            }
            RuleFrame::Combat(CombatDecision::Blockers(frame)) if frame.payment().is_some() => {
                let cost = frame
                    .payment()
                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                (
                    DecisionKind::DeclareBlockers,
                    self.combat_payment_domain(cost)?,
                )
            }
            RuleFrame::Combat(CombatDecision::Blockers(frame)) => {
                let mut capped = std::collections::BTreeMap::new();
                for blocker in frame.eligible_blockers() {
                    for &attacker in frame.legal_attackers(*blocker) {
                        if let Some(limit) = frame.blocker_limit(attacker) {
                            capped.insert(attacker, limit);
                        }
                    }
                }
                let mut at_most_one_blocker = Vec::new();
                let mut block_limits = Vec::new();
                for (id, limit) in capped {
                    let attacker = self.visible_object(id)?;
                    if limit == 1 {
                        at_most_one_blocker.push(attacker);
                    } else {
                        block_limits.push(crate::player_wire::BlockLimit {
                            attacker,
                            maximum: u8::try_from(limit)
                                .map_err(|_| NativeProjectionError::MissingNativeValue)?,
                        });
                    }
                }
                let staged_attackers = frame
                    .staged_attackers()
                    .map(|id| self.visible_object(id))
                    .collect::<Result<Vec<_>, _>>()?;
                let mut plan = std::collections::BTreeMap::<_, Vec<_>>::new();
                for row in frame.staged_plan() {
                    plan.entry(row.blocker)
                        .or_default()
                        .push(self.visible_object(row.attacker)?);
                }
                let staged_plan = plan
                    .into_iter()
                    .map(|(id, attackers)| {
                        Ok(crate::player_wire::BlockerAssignment {
                            blocker: self.visible_object(id)?,
                            attackers,
                        })
                    })
                    .collect::<Result<Vec<_>, NativeProjectionError>>()?;
                let minimum_if_blocked = frame
                    .group_minimums()
                    .map(|(attacker, minimum)| {
                        Ok(BlockMinimum {
                            attacker: self.visible_object(attacker)?,
                            minimum: count(minimum)?,
                        })
                    })
                    .collect::<Result<_, NativeProjectionError>>()?;
                let choices = frame
                    .eligible_blockers()
                    .iter()
                    .map(|id| {
                        Ok(BlockerDomain {
                            free_single_block: frame
                                .free_single_block()
                                .filter(|choice| choice.blocker == *id)
                                .map(|choice| self.visible_object(choice.attacker))
                                .transpose()?,
                            blocker: self.visible_object(*id)?,
                            attackers: frame
                                .legal_attackers(*id)
                                .iter()
                                .map(|id| self.visible_object(*id))
                                .collect::<Result<_, _>>()?,
                            minimum: count(0)?,
                            maximum: count(
                                frame
                                    .maximum_blocks(*id)
                                    .min(frame.legal_attackers(*id).len()),
                            )?,
                        })
                    })
                    .collect::<Result<_, NativeProjectionError>>()?;
                (
                    DecisionKind::DeclareBlockers,
                    PlayerDomain::Blockers {
                        defending_seat_id: (frame.defending_player() != frame.chooser())
                            .then(|| self.app_seat(frame.defending_player()))
                            .transpose()?,
                        single_blocker: frame.single_blocker(),
                        max_blockers: frame
                            .remaining_block_limit()
                            .map(u16::try_from)
                            .transpose()
                            .map_err(|_| NativeProjectionError::MissingNativeValue)?,
                        staged_attackers,
                        staged_plan,
                        requires_block: frame.has_satisfiable_block_requirements(),
                        allow_restart: self
                            .scope
                            .source
                            .execution()
                            .has_staged_team_combat_declarations(),
                        choices,
                        minimum_if_blocked,
                        at_most_one_blocker,
                        block_limits,
                        required: frame
                            .mandatory_blockers()
                            .map(|id| self.visible_object(id))
                            .collect::<Result<_, _>>()?,
                    },
                )
            }
            RuleFrame::Combat(CombatDecision::DamageAssignments(frame)) => {
                let sources = frame
                    .domains()
                    .iter()
                    .map(|domain| {
                        Ok(CombatDamageDomain {
                            source: self.visible_object(domain.source())?,
                            targets: domain
                                .recipients()
                                .iter()
                                .map(|target| self.recipient(*target))
                                .collect::<Result<_, _>>()?,
                            total: quantity(domain.power())?,
                            single_recipient_only: domain.single_recipient_only(),
                            alternative: domain
                                .alternative()
                                .map(|route| {
                                    Ok::<_, NativeProjectionError>(
                                        crate::player_wire::UnblockedAssignment {
                                            ordinary: route
                                                .ordinary
                                                .iter()
                                                .map(|target| self.recipient(*target))
                                                .collect::<Result<_, _>>()?,
                                            unblocked: route
                                                .unblocked
                                                .iter()
                                                .map(|target| self.recipient(*target))
                                                .collect::<Result<_, _>>()?,
                                            loyalty: route
                                                .loyalty
                                                .as_ref()
                                                .map(quantity)
                                                .transpose()?,
                                        },
                                    )
                                })
                                .transpose()?,
                            defending_object: domain
                                .alternative()
                                .map_or_else(
                                    || domain.recipients(),
                                    |route| route.ordinary.as_slice(),
                                )
                                .iter()
                                .find_map(|recipient| match recipient {
                                    DamageRecipient::Planeswalker(id)
                                    | DamageRecipient::Battle(id) => Some(self.visible_object(*id)),
                                    _ => None,
                                })
                                .transpose()?,
                            trample_lethal: domain
                                .trample_lethal()
                                .iter()
                                .map(|(&blocker, amount)| {
                                    Ok(TrampleMinimum {
                                        blocker: self.visible_object(blocker)?,
                                        amount: quantity(amount)?,
                                    })
                                })
                                .collect::<Result<_, NativeProjectionError>>()?,
                        })
                    })
                    .collect::<Result<_, NativeProjectionError>>()?;
                (
                    DecisionKind::AssignCombatDamage,
                    PlayerDomain::CombatDamage { sources },
                )
            }
            RuleFrame::Opening(OpeningDecision::Declare {
                player,
                can_mulligan,
                ..
            }) => {
                let opening = self.scope.source.opening();
                let charged = opening.map_or(0, |o| o.charged(*player));
                let free_first = opening
                    .is_some_and(|o| o.has_free_mulligan() && o.mulligans_taken(*player) == 0);
                let keep_label = if charged == 0 {
                    "Keep".to_owned()
                } else {
                    format!(
                        "Keep {}",
                        spellwake_engine::opening::HAND_SIZE.saturating_sub(charged)
                    )
                };
                let mulligan_label = if free_first {
                    "Free mulligan".to_owned()
                } else if charged == 0 {
                    "Mulligan".to_owned()
                } else {
                    format!(
                        "Mulligan to {}",
                        spellwake_engine::opening::HAND_SIZE.saturating_sub(charged + 1)
                    )
                };
                let mut options =
                    vec![self.option(NativeReference::Mulligan(MulliganChoice::Keep), keep_label)?];
                if *can_mulligan {
                    options.push(self.option(
                        NativeReference::Mulligan(MulliganChoice::Mulligan),
                        mulligan_label,
                    )?);
                    if self.scope.has_mulligan_exile_hand_draw(*player) {
                        options.push(self.option(
                            NativeReference::Mulligan(MulliganChoice::ExileHandAndDraw),
                            "Exile hand and draw".into(),
                        )?);
                    }
                }
                (
                    DecisionKind::Mulligan,
                    PlayerDomain::Options {
                        options,
                        query: None,
                    },
                )
            }
            RuleFrame::Opening(OpeningDecision::Bottom {
                count: required,
                hand,
                ..
            }) => (DecisionKind::Bottom, self.objects_domain(hand, *required)?),
            RuleFrame::Opening(OpeningDecision::Companion { eligible, .. }) => (
                DecisionKind::SelectResolution,
                self.objects_range(eligible, 0, 1)?,
            ),
            RuleFrame::Opening(OpeningDecision::PregameBattlefield { eligible, .. }) => (
                DecisionKind::SelectResolution,
                self.objects_range(eligible, 0, eligible.len())?,
            ),
            RuleFrame::Opening(OpeningDecision::PregameExile { count, hand, .. }) => (
                DecisionKind::SelectResolution,
                self.objects_domain(hand, *count)?,
            ),
            RuleFrame::CopyTargets(frame) => {
                let number = frame.target_ordinal() + 1;
                let ordering = source.execution().copy_orders_creatures(frame);
                let mut options = vec![];
                if self.copy_probe(CopyTargetChoice::Retain)? {
                    options.push(self.option(
                        NativeReference::CopyTargets(CopyTargetChoice::Retain),
                        format!("Keep original target {number}"),
                    )?);
                }
                let targets: Vec<_> = self
                    .visible
                    .iter()
                    .copied()
                    .map(TargetRef::Object)
                    .chain(
                        self.scope
                            .binding
                            .seats
                            .iter()
                            .map(|entry| TargetRef::Player(entry.native_seat)),
                    )
                    .chain(
                        source
                            .execution()
                            .window()
                            .entries()
                            .iter()
                            .chain(source.execution().window().resolving())
                            .map(|entry| TargetRef::Stack(entry.id())),
                    )
                    .collect();
                for target in targets {
                    let choice = CopyTargetChoice::Change(target);
                    if self.copy_probe(choice)? {
                        let name = self.target_label(target)?;
                        let label = if ordering {
                            format!("Put the copy targeting {name} on the stack next")
                        } else {
                            format!("Change target {number} to {name}")
                        };
                        options.push(self.option(NativeReference::CopyTargets(choice), label)?);
                    }
                }
                if options.is_empty() {
                    return Err(NativeProjectionError::MissingNativeValue);
                }
                (
                    DecisionKind::CopyTargets,
                    PlayerDomain::Options {
                        options,
                        query: None,
                    },
                )
            }
            RuleFrame::Damage(DamageDecision::Order(frame)) => {
                let mut options = vec![];
                let distinct_components = frame
                    .applications()
                    .iter()
                    .filter_map(|a| match a.scope {
                        spellwake_engine::damage::DamageScope::Component(id) => Some(id),
                        _ => None,
                    })
                    .collect::<std::collections::BTreeSet<_>>();
                for application in frame.applications() {
                    let mut label = match application.effect {
                        DamageEffectId::UntilEndOfTurn { .. } => {
                            "Apply this turn’s damage prevention".into()
                        }
                        DamageEffectId::EmblemCap {
                            source: damage_source,
                            ..
                        } => {
                            let component = source
                                .execution()
                                .pending_damage()
                                .and_then(|batch| {
                                    batch.components().find(|component| {
                                        component.attempt().source.id() == damage_source
                                    })
                                })
                                .ok_or(NativeProjectionError::MissingNativeValue)?;
                            let name = self.damage_source_label(&component.attempt().source)?;
                            format!("Prevent all but 1 damage from {name}")
                        }
                        DamageEffectId::RemovePlusOneToPreventDamage(_, _) => {
                            "Prevent the damage and remove a +1/+1 counter".into()
                        }
                        DamageEffectId::ShieldCounter(_) => {
                            "Prevent the damage and remove a shield counter".into()
                        }
                        DamageEffectId::CombatDamageToMill(_, _) => {
                            "Mill cards instead of taking this combat damage".into()
                        }
                        DamageEffectId::StaticPreventionWithExile(_, _) => {
                            "Prevent the damage and exile cards from the library".into()
                        }
                        DamageEffectId::StaticPrevention(_) => "Apply damage prevention".into(),
                        DamageEffectId::StaticDouble(id)
                        | DamageEffectId::DoubleDamageFromEquippedCreature(id)
                        | DamageEffectId::DoubleDamageToEquippedCreature(id) => {
                            format!(
                                "{} · Double the damage",
                                self.target_label(TargetRef::Object(id))?
                            )
                        }
                        DamageEffectId::StaticModify(id, rule_id) => {
                            use spellwake_engine::characteristics::{
                                StaticContinuousAbility, StaticDamageOp, StaticDamageRule,
                            };
                            let name = self.target_label(TargetRef::Object(id))?;
                            let op = self.evaluated.get(id).and_then(|object| {
                                object
                                        .printed_text
                                        .continuous
                                        .as_deref()
                                        .into_iter()
                                        .chain(
                                            &object.printed_text.additional_battlefield_abilities,
                                        )
                                        .find_map(|ability| match ability {
                                            StaticContinuousAbility::DamageRule {
                                                id,
                                                rule:
                                                    StaticDamageRule::ModifyDamage { op, .. }
                                                    | StaticDamageRule::ConditionalModifyDamage {
                                                        op, ..
                                                    },
                                            } if *id == rule_id => Some(op),
                                            _ => None,
                                        })
                            });
                            match op {
                                Some(StaticDamageOp::Add(n)) => format!("{name} · Add {n} damage"),
                                Some(StaticDamageOp::AddExpr(expr)) => match expr.as_ref() {
                                    spellwake_engine::program::ValueExpr::Literal(n) => {
                                        format!("{name} · Add {} damage", String::from(n.clone()))
                                    }
                                    _ => format!("{name} · Increase damage"),
                                },
                                Some(StaticDamageOp::Multiply(n)) => {
                                    format!("{name} · Multiply damage by {n}")
                                }
                                Some(StaticDamageOp::Subtract(n)) => {
                                    format!("{name} · Subtract {n} damage")
                                }
                                Some(StaticDamageOp::CapAt(n)) => {
                                    format!("{name} · Limit damage to {n}")
                                }
                                Some(StaticDamageOp::SetTo(n)) => {
                                    format!("{name} · Set damage to {n}")
                                }
                                Some(StaticDamageOp::PreventAll) => {
                                    format!("{name} · Prevent all damage")
                                }
                                Some(StaticDamageOp::PreventUpTo(n)) => {
                                    format!("{name} · Prevent up to {n} damage")
                                }
                                _ => format!("Apply {name}"),
                            }
                        }
                        DamageEffectId::TemporaryStaticModify(_) => {
                            "Apply temporary damage replacement".into()
                        }
                        DamageEffectId::TemporaryPrevention(_) => {
                            if let spellwake_engine::damage::DamageScope::Component(id) =
                                application.scope
                                && let Some(component) = source
                                    .execution()
                                    .pending_damage()
                                    .and_then(|batch| batch.component(id))
                            {
                                let name = self.damage_source_label(&component.attempt().source)?;
                                let amount = String::from(component.remaining().clone());
                                format!("{name} · Prevent damage ({amount} incoming)")
                            } else {
                                "Prevent damage with temporary shield".into()
                            }
                        }
                        DamageEffectId::StaticHalfPrevention { .. } => {
                            "Prevent half the damage, rounded up".into()
                        }
                        DamageEffectId::ProtectionSubtype(_)
                        | DamageEffectId::ProtectionFrom(_) => {
                            "Prevent damage from protected sources".into()
                        }
                        DamageEffectId::ProtectionMulticolored => {
                            "Prevent damage from multicolored sources".into()
                        }
                        DamageEffectId::Protection(color) => format!(
                            "Prevent damage from {} sources",
                            format!("{color:?}").to_lowercase()
                        ),
                        DamageEffectId::Prevention(id) => {
                            let effect = source
                                .execution()
                                .prevention_shield(id)
                                .ok_or(NativeProjectionError::MissingNativeValue)?;
                            format!(
                                "Prevent up to {} damage",
                                String::from(effect.remaining.clone())
                            )
                        }
                        DamageEffectId::Multiplier(id) => {
                            let effect = source
                                .execution()
                                .damage_multiplier(id)
                                .ok_or(NativeProjectionError::MissingNativeValue)?;
                            format!("Multiply damage by {}", String::from(effect.factor.clone()))
                        }
                    };
                    if distinct_components.len() > 1
                        && let spellwake_engine::damage::DamageScope::Component(id) =
                            application.scope
                        && let Some(component) = source
                            .execution()
                            .pending_damage()
                            .and_then(|batch| batch.component(id))
                    {
                        let damage_source = &component.attempt().source;
                        let mut from = self.damage_source_label(damage_source)?;
                        // Distinguish equal hits with different damage consequences.
                        // Use public evaluated characteristics, never the hidden face.
                        if let spellwake_engine::damage::DamageSource::Object { object, .. } =
                            damage_source
                            && self.visible.contains(&object.id())
                            && let Some(permanent) = self.evaluated.get(object.id())
                        {
                            use spellwake_engine::characteristics::KeywordAbility;
                            for (keyword, tag) in [
                                (KeywordAbility::Lifelink, " (lifelink)"),
                                (KeywordAbility::Infect, " (infect)"),
                                (KeywordAbility::Wither, " (wither)"),
                                (KeywordAbility::Deathtouch, " (deathtouch)"),
                            ] {
                                if permanent.has_keyword(keyword) {
                                    from.push_str(tag);
                                }
                            }
                        }
                        let amount = String::from(component.remaining().clone());
                        let to = self.target_label(match component.attempt().target {
                            DamageRecipient::Player(seat) => TargetRef::Player(seat),
                            DamageRecipient::Creature(id)
                            | DamageRecipient::Planeswalker(id)
                            | DamageRecipient::Battle(id) => TargetRef::Object(id),
                        })?;
                        label = scoped_damage_label(&from, &to, &amount, &label);
                    }
                    options.push(
                        self.option(NativeReference::DamageApplication(*application), label)?,
                    );
                }
                // Distinguish simultaneous identical events without exposing internal IDs.
                let mut counts = std::collections::BTreeMap::new();
                for option in &options {
                    *counts.entry(option.label.clone()).or_insert(0usize) += 1;
                }
                let mut seen = std::collections::BTreeMap::new();
                for option in &mut options {
                    if counts[&option.label] > 1 {
                        let position = seen.entry(option.label.clone()).or_insert(0usize);
                        *position += 1;
                        option.label = format!("{} #{}", option.label, position);
                    }
                }
                (
                    DecisionKind::DamageOrder,
                    PlayerDomain::Options {
                        options,
                        query: None,
                    },
                )
            }
            RuleFrame::Damage(DamageDecision::Allocation(frame)) => {
                let attempts = frame
                    .eligible()
                    .iter()
                    .map(|attempt| {
                        ensure_public_damage_source(attempt.source(), self.scope.binding.actor)?;
                        let face_down = matches!(attempt.source(),spellwake_engine::damage::DamageSource::Object {object,..} if object.face_down().is_some());
                        let mut label = if face_down { format!("{} damage", String::from(attempt.amount().clone())) }
                            else { self.display.prevention_attempt(attempt)? };
                        if matches!(frame.application().scope, spellwake_engine::damage::DamageScope::ControlledRecipients(_)) {
                            use spellwake_engine::damage::DamageRecipient;
                            let recipient = match attempt.target() {
                                DamageRecipient::Player(player) => TargetRef::Player(player),
                                DamageRecipient::Creature(object) | DamageRecipient::Planeswalker(object) | DamageRecipient::Battle(object) => TargetRef::Object(object),
                            };
                            label = format!("{label} to {}", self.target_label(recipient)?);
                        }
                        Ok(PreventionDomain {
                            attempt: self
                                .issue(NativeReference::DamageAttempt(attempt.attempt()))?,
                            maximum: quantity(attempt.amount())?,
                            label,
                        })
                    })
                    .collect::<Result<_, NativeProjectionError>>()?;
                (
                    DecisionKind::AllocatePrevention,
                    PlayerDomain::Prevention {
                        attempts,
                        required: quantity(frame.required())?,
                    },
                )
            }
            RuleFrame::ManaColor(frame) => {
                let options = frame
                    .colors()
                    .iter()
                    .map(|kind| {
                        self.option(
                            NativeReference::ManaColor(*kind),
                            mana_label(*kind).to_owned(),
                        )
                    })
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::ManaColor,
                    PlayerDomain::Options {
                        options,
                        query: None,
                    },
                )
            }
            RuleFrame::EntryChoice(frame) => {
                let program_labels = source
                    .execution()
                    .copiable_program(frame.object())
                    .or_else(|| source.execution().base_program(frame.object()))
                    .map_or(&[][..], |p| p.entry_choice_labels.as_slice());
                self.entry_choice_domain(
                    frame.rule(),
                    frame.eligible_reveals(),
                    frame.card_names(),
                    program_labels,
                )?
            }
            RuleFrame::TokenEntryChoice(frame) => self.entry_choice_domain(
                frame.rule(),
                frame.eligible_reveals(),
                frame.card_names(),
                frame.preview().definition.entry_choice_labels.as_slice(),
            )?,
            RuleFrame::CastRecovery(frame) => {
                let cost = frame.mana_cost();
                let minimum_spend = cost
                    .required
                    .iter()
                    .filter(|(_, amount)| amount.is_positive())
                    .map(|(kind, amount)| {
                        Ok(ManaSpend {
                            color: mana(*kind),
                            amount: quantity(amount)?,
                        })
                    })
                    .collect::<Result<_, NativeProjectionError>>()?;
                let maximum_spend = ManaType::ALL
                    .into_iter()
                    .map(|kind| {
                        Ok(ManaSpend {
                            color: mana(kind),
                            amount: quantity(&cost.total())?,
                        })
                    })
                    .collect::<Result<_, NativeProjectionError>>()?;
                (
                    DecisionKind::CastRecovery,
                    PlayerDomain::Payment {
                        payer_seat_id: (frame.payer() != self.scope.binding.actor)
                            .then(|| self.app_seat(frame.payer()))
                            .transpose()?,
                        minimum_spend,
                        maximum_spend,
                        total: quantity(&cost.total())?,
                        allow_decline: true,
                        up_to: frame.assisting(),
                        mana_spend: project_mana_spend_policy(frame.mana_spend_policy()),
                    },
                )
            }
            RuleFrame::Proliferate(frame) => (
                DecisionKind::Proliferate,
                PlayerDomain::TargetList {
                    secondary_targets: vec![],
                    targets: frame
                        .domain()
                        .keys()
                        .map(|who| self.target(*who))
                        .collect::<Result<_, _>>()?,
                    minimum: count(0)?,
                    maximum: count(frame.domain().len())?,
                    target_slots: None,
                },
            ),
            RuleFrame::ResolutionManaColor(frame) if frame.split().is_some() => {
                let (first, second, total) = frame
                    .split()
                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                (
                    DecisionKind::Number,
                    PlayerDomain::Number {
                        minimum: 0.into(),
                        maximum: total.clone(),
                        mana_split: Some([mana(first), mana(second)]),
                        piles: None,
                    },
                )
            }
            RuleFrame::ResolutionManaColor(frame) => {
                let options = frame
                    .colors()
                    .iter()
                    .map(|color| {
                        self.option(
                            NativeReference::ManaColor(*color),
                            mana_label(*color).to_owned(),
                        )
                    })
                    .collect::<Result<_, _>>()?;
                (
                    DecisionKind::ManaColor,
                    PlayerDomain::Options {
                        options,
                        query: None,
                    },
                )
            }
            RuleFrame::PromptChoice(frame) => {
                use crate::player_wire::{PlayerPromptCategory, PlayerPromptDomain};
                use spellwake_engine::toolbox::{ChoiceCategory, ResolvedPromptDomain};
                let category = match frame.category {
                    ChoiceCategory::Generic | ChoiceCategory::PlayerClassification => {
                        PlayerPromptCategory::Generic
                    }
                    ChoiceCategory::SourceChosenPermanent => {
                        PlayerPromptCategory::SourceChosenPermanent
                    }
                    ChoiceCategory::LifeRedistribution => PlayerPromptCategory::LifeRedistribution,
                    ChoiceCategory::Guess => PlayerPromptCategory::Guess,
                    ChoiceCategory::Modal => PlayerPromptCategory::Modal,
                    ChoiceCategory::VillainousChoice => PlayerPromptCategory::VillainousChoice,
                    ChoiceCategory::Dilemma => PlayerPromptCategory::Dilemma,
                    ChoiceCategory::Vote => PlayerPromptCategory::Vote,
                    ChoiceCategory::PileSplit => PlayerPromptCategory::PileSplit,
                    ChoiceCategory::Search => PlayerPromptCategory::Search,
                    ChoiceCategory::Tribute => PlayerPromptCategory::Tribute,
                    ChoiceCategory::Clash => PlayerPromptCategory::Clash,
                    ChoiceCategory::TabletopHonorSystem => {
                        PlayerPromptCategory::TabletopHonorSystem
                    }
                    ChoiceCategory::Subgame => PlayerPromptCategory::Subgame,
                    ChoiceCategory::PhysicalFlip => PlayerPromptCategory::PhysicalFlip,
                    ChoiceCategory::Custom(_) => PlayerPromptCategory::Custom,
                };
                let prompt = match &frame.domain {
                    ResolvedPromptDomain::Objects {
                        candidates,
                        min,
                        max,
                        hidden,
                    } => {
                        let handles = candidates
                            .iter()
                            .map(|id| self.visible_object(*id))
                            .collect::<Result<Vec<_>, _>>()?;
                        PlayerPromptDomain::Objects {
                            rules: self
                                .object_selection_rules(frame, candidates, &handles, *hidden)?,
                            candidates: handles,
                            minimum: count(*min)?,
                            maximum: count(*max)?,
                            hidden: *hidden,
                        }
                    }
                    ResolvedPromptDomain::Players {
                        candidates,
                        min,
                        max,
                    } => {
                        let seats = candidates
                            .iter()
                            .map(|seat| self.app_seat(*seat))
                            .collect::<Result<Vec<_>, _>>()?;
                        PlayerPromptDomain::Players {
                            seats,
                            minimum: *min,
                            maximum: *max,
                        }
                    }
                    ResolvedPromptDomain::Options {
                        labels,
                        min,
                        max,
                        allow_repeat,
                    } => {
                        let options = labels
                            .iter()
                            .enumerate()
                            .map(|(idx, label)| {
                                let i = u8::try_from(idx)
                                    .map_err(|_| NativeProjectionError::MissingNativeValue)?;
                                self.option(NativeReference::OptionIndex(i), label.clone())
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        PlayerPromptDomain::Options {
                            per_player_seat_id: if frame.category
                                == ChoiceCategory::PlayerClassification
                            {
                                let seat = source
                                    .execution()
                                    .prompt_classification_player(frame)
                                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                                Some(self.app_seat(seat)?)
                            } else {
                                None
                            },
                            options,
                            minimum: *min,
                            maximum: *max,
                            allow_repeat: *allow_repeat,
                        }
                    }
                    ResolvedPromptDomain::Number { min, max } => PlayerPromptDomain::Number {
                        minimum: min.clone(),
                        maximum: max.clone(),
                    },
                    ResolvedPromptDomain::Color { allowed } => {
                        let options = allowed
                            .iter()
                            .map(|c| {
                                self.option(
                                    NativeReference::ManaColor(*c),
                                    mana_label(*c).to_owned(),
                                )
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        PlayerPromptDomain::Options {
                            per_player_seat_id: None,
                            options,
                            minimum: 1,
                            maximum: 1,
                            allow_repeat: false,
                        }
                    }
                    ResolvedPromptDomain::CardType { allowed } => {
                        let options = allowed
                            .iter()
                            .enumerate()
                            .map(|(idx, ty)| {
                                let i = u8::try_from(idx)
                                    .map_err(|_| NativeProjectionError::MissingNativeValue)?;
                                self.option(NativeReference::OptionIndex(i), format!("{ty:?}"))
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        PlayerPromptDomain::Options {
                            per_player_seat_id: None,
                            options,
                            minimum: 1,
                            maximum: 1,
                            allow_repeat: false,
                        }
                    }
                    ResolvedPromptDomain::CreatureType { allowed } => {
                        let options = allowed
                            .iter()
                            .map(|ct| {
                                let label = self
                                    .scope
                                    .source
                                    .execution()
                                    .creature_vocabulary()
                                    .label(*ct)
                                    .unwrap_or("Creature")
                                    .to_owned();
                                self.option(NativeReference::CreatureType(*ct), label)
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        PlayerPromptDomain::Options {
                            per_player_seat_id: None,
                            options,
                            minimum: 1,
                            maximum: 1,
                            allow_repeat: false,
                        }
                    }
                    ResolvedPromptDomain::BasicLandType { allowed } => {
                        let options = allowed
                            .iter()
                            .enumerate()
                            .map(|(idx, lt)| {
                                let i = u8::try_from(idx)
                                    .map_err(|_| NativeProjectionError::MissingNativeValue)?;
                                self.option(NativeReference::OptionIndex(i), format!("{lt:?}"))
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        PlayerPromptDomain::Options {
                            per_player_seat_id: None,
                            options,
                            minimum: 1,
                            maximum: 1,
                            allow_repeat: false,
                        }
                    }
                    ResolvedPromptDomain::PlaneswalkerType { allowed } => {
                        let options = allowed
                            .iter()
                            .map(|pw| {
                                self.option(
                                    NativeReference::PlaneswalkerType(*pw),
                                    pw.label().to_owned(),
                                )
                            })
                            .collect::<Result<Vec<_>, _>>()?;
                        PlayerPromptDomain::Options {
                            per_player_seat_id: None,
                            options,
                            minimum: 1,
                            maximum: 1,
                            allow_repeat: false,
                        }
                    }
                    ResolvedPromptDomain::CardName {
                        nonland_only,
                        vocabulary,
                    } => PlayerPromptDomain::CardName {
                        nonland_only: *nonland_only,
                        creature_only: false,
                        name_filter: vocabulary.as_ref().and_then(|v| v.filter()).map(|f| {
                            let words =
                                |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect();
                            // A short exact domain lets the picker search names absent from
                            // the deck catalogue. Never advertise a truncated set as complete.
                            let allowed_names = vocabulary
                                .as_ref()
                                .map(|v| v.prompt_names(*nonland_only))
                                .filter(|names| {
                                    (f.same_cost_as_host || f.mana_value.is_some())
                                        && !names.is_empty()
                                        && names.len() <= crate::player_wire::MAX_PLAYER_ITEMS
                                        && names.iter().map(|n| n.as_str().len()).sum::<usize>()
                                            <= 32_768
                                })
                                .map(|names| {
                                    names.iter().map(|name| name.as_str().to_owned()).collect()
                                });
                            Box::new(crate::player_wire::PlayerCardNameFilter {
                                same_cost_as_host: f.same_cost_as_host,
                                allowed_names,
                                required: words(&f.required),
                                alternatives: words(&f.alternatives),
                                excluded: words(&f.excluded),
                                mana_value: f.mana_value.clone(),
                            })
                        }),
                        suggested_name: vocabulary
                            .as_ref()
                            .and_then(|v| v.prompt_names(*nonland_only).first())
                            .map(|name| name.as_str().to_owned()),
                    },
                    ResolvedPromptDomain::Partition {
                        candidates,
                        pile_count,
                        min_per_pile,
                    } => {
                        let handles = candidates
                            .iter()
                            .map(|id| self.visible_object(*id))
                            .collect::<Result<Vec<_>, _>>()?;
                        PlayerPromptDomain::Partition {
                            candidates: handles,
                            pile_count: *pile_count,
                            min_per_pile: *min_per_pile,
                        }
                    }
                    ResolvedPromptDomain::Distribute { candidates, total } => {
                        let handles = candidates
                            .iter()
                            .map(|id| self.visible_object(*id))
                            .collect::<Result<Vec<_>, _>>()?;
                        PlayerPromptDomain::Distribute {
                            candidates: handles,
                            total: *total,
                        }
                    }
                    ResolvedPromptDomain::Text { prompt } => PlayerPromptDomain::Text {
                        prompt: prompt.clone(),
                    },
                    ResolvedPromptDomain::Artist => PlayerPromptDomain::Artist,
                    ResolvedPromptDomain::ArtistExcluding(excluded) => {
                        PlayerPromptDomain::ArtistExcluding {
                            excluded: excluded.clone(),
                        }
                    }
                    ResolvedPromptDomain::Targets {
                        candidates,
                        min,
                        max,
                    } => {
                        let projected = candidates
                            .iter()
                            .map(|t| self.target(*t))
                            .collect::<Result<Vec<_>, _>>()?;
                        PlayerPromptDomain::Targets {
                            candidates: projected,
                            minimum: count(*min)?,
                            maximum: count(*max)?,
                        }
                    }
                };
                (
                    DecisionKind::PromptChoice,
                    PlayerDomain::PromptChoice { category, prompt },
                )
            }
            RuleFrame::Checks(CheckDecision::AssignSector(_)) => (
                DecisionKind::Modes,
                PlayerDomain::Options {
                    options: [(0, "Alpha"), (1, "Beta"), (2, "Gamma")]
                        .into_iter()
                        .map(|(i, label)| {
                            self.option(NativeReference::OptionIndex(i), label.into())
                        })
                        .collect::<Result<_, _>>()?,
                    query: None,
                },
            ),
            RuleFrame::OptionIndex(frame) => {
                let options = (0..frame.count())
                    .map(|idx| {
                        let label = frame
                            .labels()
                            .get(usize::from(idx))
                            .cloned()
                            .unwrap_or_else(|| format!("Option {}", usize::from(idx) + 1));
                        let mut option = self.option(NativeReference::OptionIndex(idx), label)?;
                        if let Some(&object) = frame.option_objects().get(usize::from(idx))
                            && self.visible.contains(&object)
                        {
                            option.option_object = Some(self.visible_object(object)?);
                        }
                        Ok::<_, NativeProjectionError>(option)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                (
                    DecisionKind::Modes,
                    PlayerDomain::Options {
                        options,
                        query: None,
                    },
                )
            }
            RuleFrame::CreatureType(frame) => {
                let vocabulary = source.execution().creature_vocabulary();
                if vocabulary.id() != frame.vocabulary() {
                    return Err(NativeProjectionError::MissingNativeValue);
                }
                let mut options = vec![];
                for label in vocabulary.members() {
                    let id = vocabulary
                        .resolve_label(label)
                        .ok_or(NativeProjectionError::MissingNativeValue)?;
                    if !frame.excluding().contains(&id) {
                        options
                            .push(self.option(NativeReference::CreatureType(id), label.clone())?);
                    }
                }
                (
                    DecisionKind::CreatureType,
                    PlayerDomain::Options {
                        options,
                        query: None,
                    },
                )
            }
        };
        let mut sector_subject = None;
        let subject_label = match pending.frame() {
            RuleFrame::Checks(CheckDecision::AssignSector(frame)) => {
                let [id] = frame.domain() else { return Err(NativeProjectionError::MissingNativeValue) };
                let handle = self.visible_object(*id)?;
                sector_subject = Some(handle.clone());
                Some(self.object_label(&handle)?)
            }
            RuleFrame::OptionIndex(frame) if !frame.option_objects().is_empty() => {
                Some("Choose a Ring-bearer".into())
            }
            RuleFrame::ResolutionGraveyardOrder(frame)
                if frame.destination()
                    == spellwake_engine::program::PublicZoneDestination::Library =>
            {
                Some("Order these cards from top to bottom beneath your library.".into())
            }
            RuleFrame::CreatureType(frame) if !frame.previously_named().is_empty() => {
                let vocabulary = source.execution().creature_vocabulary();
                let named = frame
                    .previously_named()
                    .iter()
                    .map(|kind| {
                        vocabulary
                            .label(*kind)
                            .ok_or(NativeProjectionError::MissingNativeValue)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                Some(format!("Previously chosen {}", named.join(", ")))
            }
            RuleFrame::DrawReplacement(frame) => Some(
                match frame.domain {
                    spellwake_engine::effects::DrawReplacementDomain::Miracle { .. } => {
                        "You may reveal the first card you draw this turn."
                    }
                    spellwake_engine::effects::DrawReplacementDomain::LandKind => {
                        "Draw normally or reveal cards until you find the chosen kind."
                    }
                    spellwake_engine::effects::DrawReplacementDomain::Collector(_) => {
                        "Choose the opponent who will share this draw."
                    }
                    spellwake_engine::effects::DrawReplacementDomain::Bottom(_) => {
                        "Order the revealed cards from top to bottom on the bottom of your library."
                    }
                    spellwake_engine::effects::DrawReplacementDomain::OpponentLibrary(_) => {
                        "Choose an opponent whose library you will exile the top card from."
                    }
                    spellwake_engine::effects::DrawReplacementDomain::RevealOpponentPayLife {
                        ..
                    } => "Pay life to put the revealed card into its owner's graveyard instead of letting it be drawn.",
                    spellwake_engine::effects::DrawReplacementDomain::OrderSources(_) => {
                        "Choose which draw replacement effect applies first."
                    }
                    spellwake_engine::effects::DrawReplacementDomain::Dredge(_) => {
                        "You may dredge a card from your graveyard instead of drawing a card."
                    }
                }
                .into(),
            ),
            RuleFrame::CounterReplacement(_) => Some(
                "Choose how many doubling effects apply before adding the extra +1/+1 counter"
                    .to_owned(),
            ),
            RuleFrame::Mutation(_) => {
                Some("Choose 1 to put the mutating spell on top, or 2 to put it underneath.".into())
            }
            RuleFrame::LibraryTop(frame) if frame.is_reveal_only() => {
                Some("You may reveal the top card of your library.".to_owned())
            }
            RuleFrame::LibraryTop(frame) if frame.chooses_land_kind() => {
                Some("Choose 1 for land or 2 for nonland.".to_owned())
            }
            RuleFrame::RevealedPiles(frame) => Some(match frame.choice() {
                spellwake_engine::effects::PileChoice::Divide(_) => {
                    "Choose cards for pile 1. The remaining cards form pile 2.".to_owned()
                }
                spellwake_engine::effects::PileChoice::BottomOrder(_) => {
                    "Order the other pile from top to bottom on the bottom of your library."
                        .to_owned()
                }
                spellwake_engine::effects::PileChoice::GraveyardOrder(_) => {
                    "Order the cards from top to bottom in your graveyard.".to_owned()
                }
                spellwake_engine::effects::PileChoice::Take { .. } => "Choose a pile.".to_owned(),
            }),
            RuleFrame::DamageSourceChoice(_) => Some("Choose a source of damage.".into()),
            RuleFrame::ReplacementChooser(_) => {
                Some("Choose a player to make the decision for the player who left.".into())
            }
            RuleFrame::Checks(CheckDecision::BattleProtector(frame)) => {
                let _ = self.visible_object(frame.battle())?;
                Some("Choose a new protector for the Siege.".into())
            }
            RuleFrame::EntryChoice(frame) => {
                let hidden_search = match self.visible_object(frame.object()) {
                    Ok(_) => false,
                    Err(NativeProjectionError::HiddenReference)
                        if source
                            .execution()
                            .pending_search_entry_subjects()
                            .is_some_and(|(chooser, subjects)| {
                                chooser == self.scope.binding.actor
                                    && subjects.contains(&frame.object())
                            }) =>
                    {
                        true
                    }
                    Err(error) => return Err(error),
                };
                let object = source
                    .execution()
                    .window()
                    .cards()
                    .get(frame.object())
                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                let program = if hidden_search {
                    source.execution().base_program(frame.object())
                } else {
                    source.execution().copiable_program(frame.object())
                }
                .ok_or(NativeProjectionError::MissingNativeValue)?;
                Some(self.display.object(object, program)?.characteristics.name)
            }
            RuleFrame::LinkedReturnOrder(frame) => Some(match frame.destination() {
                spellwake_engine::program::PublicZoneDestination::Battlefield => {
                    "Order returning permanents from earliest to latest".into()
                }
                spellwake_engine::program::PublicZoneDestination::Graveyard => {
                    "Order cards in the graveyard from top to bottom".into()
                }
                spellwake_engine::program::PublicZoneDestination::Library => {
                    "Order cards from top to bottom".into()
                }
                spellwake_engine::program::PublicZoneDestination::Hand => {
                    "Order cards returning to hand".into()
                }
                spellwake_engine::program::PublicZoneDestination::Exile => {
                    "Order exiled cards".into()
                }
                spellwake_engine::program::PublicZoneDestination::Command => {
                    "Order cards moving to the command zone".into()
                }
            }),
            RuleFrame::CastRecovery(frame) => Some(if frame.assisting() { "Contribute mana to this spell".into() } else if frame.life_cost().is_positive() {
                format!(
                    "Pay {} life to complete the cast, or abandon it",
                    String::from(frame.life_cost().clone())
                )
            } else {
                "Complete the cast or abandon it".into()
            }),
            RuleFrame::TokenEntryChoice(frame) => {
                Some(self.display.token_preview(frame.preview())?)
            }
            RuleFrame::OptionalEffect(frame) if frame.token_offer().is_some() => {
                let (amount, replies) = frame
                    .token_offer()
                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                let mut label = format!("Create {} tokens?", String::from(amount.clone()));
                for (player, accepted) in replies {
                    let result = if *accepted { "accepted" } else { "declined" };
                    label.push_str(&format!(" Seat {} {result}.", u64::from(player.0) + 1));
                }
                Some(label)
            }
            RuleFrame::TriggerTarget(frame) if frame.divides_three_damage() => Some(
                "Divide 3 damage among your targets. With 2 targets, the first takes 2 damage."
                    .into(),
            ),
            RuleFrame::Combat(CombatDecision::Blockers(frame))
                if frame.has_satisfiable_block_requirements() =>
            {
                Some("Satisfy as many blocking requirements as possible.".into())
            }
            RuleFrame::TokenAuraChoice(frame) => Some(self.display.token_preview(frame.preview())?),
            RuleFrame::LinkedAuraChoice(frame) => {
                let hidden_search = match self.visible_object(frame.object()) {
                    Ok(_) => false,
                    Err(NativeProjectionError::HiddenReference)
                        if source
                            .execution()
                            .pending_search_entry_subjects()
                            .is_some_and(|(chooser, subjects)| {
                                chooser == self.scope.binding.actor
                                    && subjects.contains(&frame.object())
                            }) =>
                    {
                        true
                    }
                    Err(error) => return Err(error),
                };
                let object = source
                    .execution()
                    .window()
                    .cards()
                    .get(frame.object())
                    .ok_or(NativeProjectionError::MissingNativeValue)?;
                let program = if hidden_search {
                    source.execution().base_program(frame.object())
                } else {
                    source.execution().copiable_program(frame.object())
                }
                .ok_or(NativeProjectionError::MissingNativeValue)?;
                Some(self.display.object(object, program)?.characteristics.name)
            }
            RuleFrame::UntapKeepTapped(_) => {
                Some("Choose permanents to keep tapped during your untap step.".into())
            }
            RuleFrame::Opening(OpeningDecision::Companion { .. }) => {
                Some("Reveal a companion".into())
            }
            RuleFrame::Opening(OpeningDecision::PregameBattlefield { .. }) => {
                Some("Choose opening-hand cards to begin the game on the battlefield.".into())
            }
            RuleFrame::Opening(OpeningDecision::PregameExile { .. }) => {
                Some("Choose card(s) from your hand to exile.".into())
            }
            _ => None,
        };
        let casting_source = match pending.frame() {
            RuleFrame::PromptChoice(frame) => source
                .execution()
                .immediate_cast_source(frame)
                .filter(|id| self.visible.contains(id))
                .map(|id| self.visible_object(id))
                .transpose()?,
            _ => None,
        };
        let copy_preview = if let RuleFrame::CopyTargets(frame) = pending.frame()
            && let Some(targets) = source.execution().copy_target_preview(frame)
            && targets.iter().all(|target| match target {
                TargetRef::Object(id) => self.visible.contains(id),
                TargetRef::Stack(id) => source
                    .execution()
                    .window()
                    .entries()
                    .iter()
                    .any(|e| e.id() == *id),
                TargetRef::Player(seat) => self
                    .scope
                    .binding
                    .seats
                    .iter()
                    .any(|s| s.native_seat == *seat),
            }) {
            Some(PlayerCopyPreview {
                source: self.issue(NativeReference::Stack(frame.original()))?,
                index: frame.target_ordinal(),
                targets: targets
                    .into_iter()
                    .map(|t| self.target(t))
                    .collect::<Result<_, _>>()?,
            })
        } else {
            None
        };
        Ok(vec![PlayerDecision {
            sector_subject,
            copy_preview,
            decision: self.issue(NativeReference::Decision(pending.id()))?,
            subject_label,
            casting_source,
            basis: self.scope.basis().clone(),
            responding_seat_ids: vec![self.scope.viewer_seat_id()],
            visibility: DecisionVisibility::RespondingSeat,
            kind,
            domain,
            deadline_at: self.metadata.deadline_at.clone(),
        }])
    }
}

fn attack_price(
    defender: PlayerTarget,
    cost: &spellwake_engine::combat::AttackCost,
) -> Result<crate::player_wire::PlayerAttackPrice, NativeProjectionError> {
    Ok(crate::player_wire::PlayerAttackPrice {
        defender,
        life: cost
            .life
            .is_positive()
            .then(|| quantity(&cost.life))
            .transpose()?,
        extra_costs: combat_extra_costs(cost, None)?,
        generic: quantity(&cost.generic)?,
        white_phyrexian: quantity(&cost.white_phyrexian)?,
    })
}

fn combat_extra_costs(
    cost: &spellwake_engine::combat::AttackCost,
    domains: Option<Vec<Vec<crate::player_wire::PlayerHandle>>>,
) -> Result<Vec<crate::player_wire::PlayerCombatExtraCost>, NativeProjectionError> {
    use crate::player_wire::PlayerCombatExtraCost;
    use spellwake_engine::activated::ExtraActivationCost;
    let mut domains = domains.map(Vec::into_iter);
    cost.extra_costs
        .iter()
        .map(|extra| {
            let candidates = domains
                .as_mut()
                .map(|rows| rows.next().ok_or(NativeProjectionError::MissingNativeValue))
                .transpose()?;
            match extra {
                ExtraActivationCost::SacrificePermanent { count, .. } => {
                    Ok(PlayerCombatExtraCost::Sacrifice {
                        candidates,
                        count: count.map_or(1, |n| n.get()),
                    })
                }
                ExtraActivationCost::BouncePermanent {
                    count: Some(count), ..
                } => Ok(PlayerCombatExtraCost::ReturnToHand {
                    candidates,
                    count: count.get(),
                }),
                ExtraActivationCost::TapPermanent { count, .. } => Ok(PlayerCombatExtraCost::Tap {
                    candidates,
                    count: count.map_or(1, |n| n.get()),
                }),
                _ => Err(NativeProjectionError::MissingNativeValue),
            }
        })
        .collect()
}

fn band_quality(
    quality: spellwake_engine::combat::BandQuality,
    vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
) -> Result<crate::player_wire::PlayerBandQuality, NativeProjectionError> {
    use crate::player_wire::PlayerBandQuality;
    use spellwake_engine::combat::BandQuality;
    Ok(match quality {
        BandQuality::LegendaryCreatures => PlayerBandQuality::LegendaryCreatures,
        BandQuality::CreaturesNamedWolvesOfTheHunt => {
            PlayerBandQuality::CreaturesNamedWolvesOfTheHunt
        }
        BandQuality::CreatureSubtype(subtype) => PlayerBandQuality::CreatureSubtype(
            vocabulary
                .label(subtype)
                .ok_or(NativeProjectionError::MissingNativeValue)?
                .to_owned(),
        ),
    })
}
