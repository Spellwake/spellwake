//! CR 702.16e and 616.1. Each color prevents its matching source contributions to one recipient.
use super::*;
use crate::{characteristics::Color, damage::DamageAttemptId, object_identity::GameObject};

impl EffectWindow {
    pub(in crate::effects) fn printed_source_colors(&self, source: &GameObject) -> BTreeSet<Color> {
        source
            .base_program(&self.programs)
            .filter(|p| !p.printed_keywords.contains(&KeywordAbility::Devoid))
            .map(Program::defined_colors)
            .unwrap_or_default()
    }

    pub(in crate::effects) fn source_colors_for_damage(
        &self,
        evaluated: &EvaluatedCharacteristics,
        source: &DamageSource,
    ) -> BTreeSet<Color> {
        if let Some(reflection) = self.current_damage_reflection(source) {
            return reflection.colors.clone();
        }
        match source {
            DamageSource::Emblem { .. } => BTreeSet::new(),
            DamageSource::Object { object, .. } => evaluated
                .get(object.id())
                .map(|c| c.current_colors.clone())
                .or_else(|| {
                    self.departed_damage_sources
                        .get(&object.id())
                        .map(|s| s.colors.clone())
                })
                .unwrap_or_else(|| self.printed_source_colors(object)),
            DamageSource::SpellCopy { entry, .. } => {
                self.stack_copy_colors(*entry).cloned().unwrap_or_default()
            }
        }
    }

    fn damage_protection_source(
        &self,
        evaluated: &EvaluatedCharacteristics,
        source: &DamageSource,
        colors: &BTreeSet<Color>,
    ) -> crate::effects::protection::ProtectionSource {
        use crate::effects::protection::ProtectionSource;

        let mut out = match source {
            DamageSource::Object { object, .. } => {
                let mut s = evaluated
                    .get(object.id())
                    .map(ProtectionSource::from)
                    .or_else(|| {
                        self.departed_damage_sources
                            .get(&object.id())
                            .map(|dep| ProtectionSource {
                                colors: dep.colors.clone(),
                                creature_subtypes: dep.creature_subtypes.clone(),
                                is_creature: dep.was_creature,
                                object_id: Some(object.id()),
                                ..Default::default()
                            })
                    })
                    .or_else(|| {
                        object
                            .base_program(&self.programs)
                            .map(ProtectionSource::from)
                    })
                    .unwrap_or_default();
                s.object_id = Some(object.id());
                s
            }
            DamageSource::SpellCopy { entry, .. } => {
                let mut s = match self.payloads.get(entry) {
                    Some(StackPayload::Instructions(payload)) => payload
                        .copiable_traits
                        .as_ref()
                        .map(ProtectionSource::from)
                        .unwrap_or_default(),
                    _ => ProtectionSource::default(),
                };
                s.is_spell = true;
                s.is_permanent = false;
                s
            }
            DamageSource::Emblem { .. } => ProtectionSource {
                is_ability: true,
                ..Default::default()
            },
        };
        out.colors = colors.clone();
        out.controller = Some(source.controller());
        if let Some(reflection) = self.current_damage_reflection(source) {
            out.creature_subtypes = reflection.creature_types.clone();
            out.is_creature = reflection.is_creature;
        }
        out
    }

    pub(super) fn protection_applications(
        &self,
        evaluated: &EvaluatedCharacteristics,
        batch: &ActiveDamageBatch,
    ) -> BTreeMap<DamageApplication, Vec<DamageAttemptId>> {
        let mut applications = BTreeMap::<_, Vec<_>>::new();
        for component in batch.components().filter(|c| c.can_prevent_damage()) {
            let attempt = component.attempt();
            let colors = self.source_colors_for_damage(evaluated, &attempt.source);
            let id = match attempt.target {
                DamageRecipient::Creature(id)
                | DamageRecipient::Planeswalker(id)
                | DamageRecipient::Battle(id) => id,
                DamageRecipient::Player(player) => {
                    for color in evaluated
                        .player_protection_colors(player)
                        .filter(|color| colors.contains(color))
                    {
                        applications
                            .entry(DamageApplication {
                                effect: DamageEffectId::Protection(color),
                                scope: DamageScope::Recipient(attempt.target),
                            })
                            .or_default()
                            .push(attempt.id);
                    }
                    let (p_card_types, p_supertypes, p_mv): (
                        BTreeSet<CardType>,
                        BTreeSet<crate::program::Supertype>,
                        Option<RulesInteger>,
                    ) = match &attempt.source {
                        DamageSource::Object { object, .. } => evaluated
                            .get(object.id())
                            .map(|s| {
                                (
                                    s.current_types.clone(),
                                    s.current_supertypes.clone(),
                                    Some(s.defined.mana_value.clone()),
                                )
                            })
                            .or_else(|| {
                                object.base_program(&self.programs).map(|p| {
                                    (
                                        p.card_types.clone(),
                                        p.supertypes.clone(),
                                        Some(p.mana_value()),
                                    )
                                })
                            })
                            .unwrap_or_default(),
                        DamageSource::SpellCopy { entry, .. } => match self.payloads.get(entry) {
                            Some(StackPayload::Instructions(p)) => p
                                .copiable_traits
                                .as_ref()
                                .map(|t| {
                                    (
                                        t.card_types.clone(),
                                        t.supertypes.clone(),
                                        Some(t.mana_value.clone()),
                                    )
                                })
                                .unwrap_or_default(),
                            _ => (BTreeSet::new(), BTreeSet::new(), None),
                        },
                        DamageSource::Emblem { .. } => (BTreeSet::new(), BTreeSet::new(), None),
                    };
                    let p_is_creature = p_card_types.contains(&CardType::Creature);
                    let player_keywords = evaluated
                        .player_granted_keywords
                        .get(&player)
                        .into_iter()
                        .flatten()
                        .map(|&kw| (None, kw))
                        .chain(
                            evaluated
                                .player_sourced_keywords
                                .get(&player)
                                .into_iter()
                                .flatten()
                                .map(|&(grant_id, kw)| (Some(grant_id), kw)),
                        )
                        .chain(
                            self.temporary_rules
                                .iter()
                                .filter_map(|active| {
                                    if active.consumed || !active.resolved_players.contains(&player)
                                    {
                                        return None;
                                    }
                                    if let crate::program::TemporaryRuleKind::PlayerGrantKeyword {
                                        keywords,
                                        ..
                                    } = &active.rule
                                    {
                                        Some(keywords.iter().map(|&kw| (None, kw)))
                                    } else {
                                        None
                                    }
                                })
                                .flatten(),
                        );
                    for (grant_id, kw) in player_keywords {
                        let matched_effect = match &kw {
                            KeywordAbility::ProtectionFromWhite
                                if colors.contains(&Color::White) =>
                            {
                                Some(DamageEffectId::Protection(Color::White))
                            }
                            KeywordAbility::ProtectionFromBlue if colors.contains(&Color::Blue) => {
                                Some(DamageEffectId::Protection(Color::Blue))
                            }
                            KeywordAbility::ProtectionFromBlack
                                if colors.contains(&Color::Black) =>
                            {
                                Some(DamageEffectId::Protection(Color::Black))
                            }
                            KeywordAbility::ProtectionFromRed if colors.contains(&Color::Red) => {
                                Some(DamageEffectId::Protection(Color::Red))
                            }
                            KeywordAbility::ProtectionFromGreen
                                if colors.contains(&Color::Green) =>
                            {
                                Some(DamageEffectId::Protection(Color::Green))
                            }
                            KeywordAbility::ProtectionFromMulticolored if colors.len() >= 2 => {
                                Some(DamageEffectId::ProtectionMulticolored)
                            }
                            KeywordAbility::ProtectionFromSubtype(sub) => {
                                let prot_source = self.damage_protection_source(
                                    evaluated,
                                    &attempt.source,
                                    &colors,
                                );
                                sub.matches(&prot_source.creature_subtypes, prot_source.is_creature)
                                    .then_some(DamageEffectId::ProtectionSubtype(*sub))
                            }
                            KeywordAbility::ProtectionFrom(quality) => {
                                let ok = match quality {
                                    crate::characteristics::ProtectionFromQuality::Everything => {
                                        true
                                    }
                                    crate::characteristics::ProtectionFromQuality::WithCounter(
                                        kind,
                                    ) => {
                                        let prot_source = self.damage_protection_source(
                                            evaluated,
                                            &attempt.source,
                                            &colors,
                                        );
                                        prot_source.is_permanent
                                            && prot_source.object_id.is_some_and(|sid| {
                                                self.counters_of_kind(sid, *kind).is_positive()
                                            })
                                    }
                                    crate::characteristics::ProtectionFromQuality::Clause(
                                        clause,
                                    ) => {
                                        let prot_source = self.damage_protection_source(
                                            evaluated,
                                            &attempt.source,
                                            &colors,
                                        );
                                        Self::protection_clause_matches(
                                            clause,
                                            &prot_source,
                                            Some(player),
                                            grant_id.and_then(|gid| evaluated.get(gid)),
                                            evaluated,
                                            Some(self),
                                        )
                                    }
                                    crate::characteristics::ProtectionFromQuality::Dynamic(dq) => {
                                        let prot_source = self.damage_protection_source(
                                            evaluated,
                                            &attempt.source,
                                            &colors,
                                        );
                                        Self::dynamic_protection_matches(
                                            *dq,
                                            &prot_source,
                                            Some(player),
                                            grant_id.and_then(|gid| evaluated.get(gid)),
                                            evaluated,
                                            Some(self),
                                        )
                                    }
                        crate::characteristics::ProtectionFromQuality::Colorless => {
                                        colors.is_empty()
                                    }
                                    crate::characteristics::ProtectionFromQuality::Monocolored => {
                                        colors.len() == 1
                                    }
                                    crate::characteristics::ProtectionFromQuality::CardType(ct) => {
                                        p_card_types.contains(ct)
                                    }
                                    crate::characteristics::ProtectionFromQuality::Player(seat) => {
                                        attempt.source.controller() == *seat
                                    }
                                    crate::characteristics::ProtectionFromQuality::ManaValueAtMost(
                                        max,
                                    ) => p_mv
                                        .as_ref()
                                        .is_some_and(|mv| *mv <= i64::from(*max).into()),
                                    crate::characteristics::ProtectionFromQuality::ManaValueAtLeast(
                                        min,
                                    ) => p_mv
                                        .as_ref()
                                        .is_some_and(|mv| *mv >= i64::from(*min).into()),
                                    crate::characteristics::ProtectionFromQuality::Snow => {
                                        p_supertypes.contains(&crate::program::Supertype::Snow)
                                    }
                                    crate::characteristics::ProtectionFromQuality::LegendaryCreatures => {
                                        p_is_creature
                                            && p_supertypes
                                                .contains(&crate::program::Supertype::Legendary)
                                    }
                                    crate::characteristics::ProtectionFromQuality::Opponents => {
                                        self.characteristics.is_opponent_of(
                                            self.window.participants(),
                                            player,
                                            attempt.source.controller(),
                                        )
                                    }
                                    crate::characteristics::ProtectionFromQuality::OpponentCreatures => {
                                        p_is_creature
                                            && self.characteristics.is_opponent_of(
                                                self.window.participants(),
                                                player,
                                                attempt.source.controller(),
                                            )
                                    }
                                };
                                ok.then_some(DamageEffectId::ProtectionFrom(*quality))
                            }
                            _ => None,
                        };
                        if let Some(effect) = matched_effect {
                            applications
                                .entry(DamageApplication {
                                    effect,
                                    scope: DamageScope::Recipient(attempt.target),
                                })
                                .or_default()
                                .push(attempt.id);
                        }
                    }
                    continue;
                }
            };
            let Some(target) = evaluated.get(id) else {
                continue;
            };
            let source_types =
                if let Some(reflection) = self.current_damage_reflection(&attempt.source) {
                    Some((&reflection.creature_types, reflection.is_creature))
                } else {
                    match &attempt.source {
                        DamageSource::Object { object, .. } => evaluated
                            .get(object.id())
                            .map(|source| (&source.current_creature_subtypes, source.is_creature()))
                            .or_else(|| {
                                self.departed_damage_sources
                                    .get(&object.id())
                                    .map(|source| (&source.creature_subtypes, source.was_creature))
                            }),
                        DamageSource::SpellCopy { entry, .. } => {
                            self.stack_copiable_creature_subtypes(*entry).zip(
                                self.stack_copiable_card_types(*entry)
                                    .map(|kinds| kinds.contains(&CardType::Creature)),
                            )
                        }
                        DamageSource::Emblem { .. } => None,
                    }
                };
            let (source_card_types, source_controller): (BTreeSet<CardType>, Option<SeatId>) =
                if let Some(reflection) = self.current_damage_reflection(&attempt.source) {
                    (
                        reflection.card_types.clone(),
                        match &reflection.source {
                            DamageSource::Emblem { controller, .. }
                            | DamageSource::Object { controller, .. }
                            | DamageSource::SpellCopy { controller, .. } => Some(*controller),
                        },
                    )
                } else {
                    match &attempt.source {
                        DamageSource::Object { object, controller } => {
                            let cts = evaluated
                                .get(object.id())
                                .map(|source| source.current_types.clone())
                                .or_else(|| {
                                    self.departed_damage_sources
                                        .get(&object.id())
                                        .map(|source| source.card_types.clone())
                                })
                                .or_else(|| {
                                    object
                                        .base_program(&self.programs)
                                        .map(|p| p.card_types.clone())
                                })
                                .unwrap_or_default();
                            (cts, Some(*controller))
                        }
                        DamageSource::SpellCopy { entry, controller } => (
                            self.stack_copiable_card_types(*entry)
                                .cloned()
                                .unwrap_or_default(),
                            Some(*controller),
                        ),
                        DamageSource::Emblem { controller, .. } => {
                            (BTreeSet::new(), Some(*controller))
                        }
                    }
                };
            for keyword in &target.keywords {
                if let KeywordAbility::ProtectionFromSubtype(quality) = keyword
                    && source_types
                        .is_some_and(|(types, creature)| quality.matches(types, creature))
                {
                    applications
                        .entry(DamageApplication {
                            effect: DamageEffectId::ProtectionSubtype(*quality),
                            scope: DamageScope::Recipient(attempt.target),
                        })
                        .or_default()
                        .push(attempt.id);
                } else if let KeywordAbility::ProtectionFrom(quality) = keyword {
                    let (source_supertypes, source_mv): (
                        BTreeSet<crate::program::Supertype>,
                        Option<RulesInteger>,
                    ) = match &attempt.source {
                        DamageSource::Object { object, .. } => evaluated
                            .get(object.id())
                            .map(|s| {
                                (
                                    s.current_supertypes.clone(),
                                    Some(s.defined.mana_value.clone()),
                                )
                            })
                            .or_else(|| {
                                object
                                    .base_program(&self.programs)
                                    .map(|p| (p.supertypes.clone(), Some(p.mana_value())))
                            })
                            .unwrap_or_default(),
                        DamageSource::SpellCopy { entry, .. } => match self.payloads.get(entry) {
                            Some(StackPayload::Instructions(p)) => p
                                .copiable_traits
                                .as_ref()
                                .map(|t| (t.supertypes.clone(), Some(t.mana_value.clone())))
                                .unwrap_or_default(),
                            _ => (BTreeSet::new(), None),
                        },
                        DamageSource::Emblem { .. } => (BTreeSet::new(), None),
                    };
                    let source_is_creature = source_card_types.contains(&CardType::Creature);
                    let matched = match quality {
                        crate::characteristics::ProtectionFromQuality::WithCounter(kind) => {
                            let prot_source =
                                self.damage_protection_source(evaluated, &attempt.source, &colors);
                            prot_source.is_permanent
                                && prot_source.object_id.is_some_and(|sid| {
                                    self.counters_of_kind(sid, *kind).is_positive()
                                })
                        }
                        crate::characteristics::ProtectionFromQuality::Clause(clause) => {
                            let prot_source =
                                self.damage_protection_source(evaluated, &attempt.source, &colors);
                            Self::protection_clause_matches(
                                clause,
                                &prot_source,
                                target.controller,
                                Some(target),
                                evaluated,
                                Some(self),
                            )
                        }
                        crate::characteristics::ProtectionFromQuality::Dynamic(dq) => {
                            let prot_source =
                                self.damage_protection_source(evaluated, &attempt.source, &colors);
                            Self::dynamic_protection_matches(
                                *dq,
                                &prot_source,
                                target.controller,
                                Some(target),
                                evaluated,
                                Some(self),
                            )
                        }
                        crate::characteristics::ProtectionFromQuality::Colorless => {
                            colors.is_empty()
                        }
                        crate::characteristics::ProtectionFromQuality::Monocolored => {
                            colors.len() == 1
                        }
                        crate::characteristics::ProtectionFromQuality::CardType(ct) => {
                            source_card_types.contains(ct)
                        }
                        crate::characteristics::ProtectionFromQuality::Everything => true,
                        crate::characteristics::ProtectionFromQuality::Player(seat) => {
                            source_controller == Some(*seat)
                        }
                        crate::characteristics::ProtectionFromQuality::ManaValueAtMost(max) => {
                            source_mv
                                .as_ref()
                                .is_some_and(|mv| *mv <= i64::from(*max).into())
                        }
                        crate::characteristics::ProtectionFromQuality::ManaValueAtLeast(min) => {
                            source_mv
                                .as_ref()
                                .is_some_and(|mv| *mv >= i64::from(*min).into())
                        }
                        crate::characteristics::ProtectionFromQuality::Snow => {
                            source_supertypes.contains(&crate::program::Supertype::Snow)
                        }
                        crate::characteristics::ProtectionFromQuality::LegendaryCreatures => {
                            source_is_creature
                                && source_supertypes.contains(&crate::program::Supertype::Legendary)
                        }
                        crate::characteristics::ProtectionFromQuality::Opponents => {
                            source_controller.is_some_and(|ctrl| {
                                target.controller.is_some_and(|owner| {
                                    self.characteristics.is_opponent_of(
                                        self.window.participants(),
                                        owner,
                                        ctrl,
                                    )
                                })
                            })
                        }
                        crate::characteristics::ProtectionFromQuality::OpponentCreatures => {
                            source_is_creature
                                && source_controller.is_some_and(|ctrl| {
                                    target.controller.is_some_and(|owner| {
                                        self.characteristics.is_opponent_of(
                                            self.window.participants(),
                                            owner,
                                            ctrl,
                                        )
                                    })
                                })
                        }
                    };
                    if matched {
                        applications
                            .entry(DamageApplication {
                                effect: DamageEffectId::ProtectionFrom(*quality),
                                scope: DamageScope::Recipient(attempt.target),
                            })
                            .or_default()
                            .push(attempt.id);
                    }
                }
            }
            if colors.len() >= 2 && target.has_keyword(KeywordAbility::ProtectionFromMulticolored) {
                applications
                    .entry(DamageApplication {
                        effect: DamageEffectId::ProtectionMulticolored,
                        scope: DamageScope::Recipient(attempt.target),
                    })
                    .or_default()
                    .push(attempt.id);
            }
            for color in colors {
                if target.protected_from_colors(&BTreeSet::from([color])) {
                    applications
                        .entry(DamageApplication {
                            effect: DamageEffectId::Protection(color),
                            scope: DamageScope::Recipient(attempt.target),
                        })
                        .or_default()
                        .push(attempt.id);
                }
            }
        }
        applications
    }

    pub(super) fn prevent_by_protection(
        &mut self,
        application: DamageApplication,
        journal: &mut DamageJournal,
        append: &mut RulesJournal,
    ) -> Result<(), EffectError> {
        let before = self.rules_snapshot(None)?;
        let batch = self.pending_damage().ok_or(EffectError::WrongDamageFrame)?;
        let eligible = self
            .protection_applications(&before.view().evaluated, batch)
            .remove(&application)
            .ok_or(DamageError::InapplicableEffect)?;
        let Some(PendingWork::Damage(work)) = &mut self.pending_work else {
            return Err(EffectError::WrongDamageFrame);
        };
        let prevention = work.batch.prevent_by_protection(application, eligible)?;
        self.emit_from(
            EventCause::DamageAdjusted {
                batch: prevention.batch,
            },
            &before,
            None,
            append,
            |_, _, _| {
                Ok(vec![RulesOccurrence::ProtectionPrevented(
                    prevention.clone(),
                )])
            },
        )?;
        journal.protections.push(prevention);
        Ok(())
    }
}
