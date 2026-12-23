//! Resolution-local choices and once-current controlled-permanent counts.
use super::*;

use crate::characteristics::world_eval::{matches_cast_spell_record, matches_zone_move_record};

impl EffectWindow {
    pub(super) fn resolve_value_expr(
        &self,
        controller: SeatId,
        expr: &crate::program::ValueExpr,
    ) -> Result<RulesInteger, EffectError> {
        self.resolve_value_expr_at(controller, expr, self.resolution_cursor())
    }
    pub(super) fn resolve_value_expr_at(
        &self,
        controller: SeatId,
        expr: &crate::program::ValueExpr,
        cursor: Option<&ResolutionCursor>,
    ) -> Result<RulesInteger, EffectError> {
        self.resolve_value_expr_with_source(controller, expr, cursor, None)
    }
    pub(super) fn read_live_object_stat(
        &self,
        id: ObjectId,
        live: &crate::characteristics::ObjectCharacteristics,
        stat: crate::program::ObjectStatKind,
    ) -> Option<RulesInteger> {
        use crate::program::ObjectStatKind;
        match stat {
            ObjectStatKind::Power => live
                .power_toughness
                .as_ref()
                .map(|pt| pt.derived.power.clone()),
            ObjectStatKind::Toughness => live
                .power_toughness
                .as_ref()
                .map(|pt| pt.derived.toughness.clone()),
            ObjectStatKind::BasePower => live
                .power_toughness
                .as_ref()
                .map(|pt| pt.base.power.clone()),
            ObjectStatKind::BaseToughness => live
                .power_toughness
                .as_ref()
                .map(|pt| pt.base.toughness.clone()),
            ObjectStatKind::ManaValue => {
                let mv = if live.zone == ObjectZone::Battlefield {
                    self.permanent_mana_value(id)
                } else {
                    self.copiable_program(id).map(Program::mana_value)
                };
                mv.or_else(|| Some(live.defined.mana_value.clone()))
            }
            ObjectStatKind::Loyalty => Some(self.counters_of_kind(id, CounterKind::Loyalty)),
            ObjectStatKind::ColorCount => Some(RulesInteger::from_usize(live.current_colors.len())),
            ObjectStatKind::MutatedCount => Some(RulesInteger::from_usize(
                self.window.cards().get(id).map_or(0, |c| c.times_mutated()),
            )),
            ObjectStatKind::Intensity => Some(RulesInteger::from(i64::from(live.intensity))),
            ObjectStatKind::TimesAttackedThisTurn => Some(RulesInteger::from(i64::from(
                self.characteristics.times_attacked_this_turn(id),
            ))),
            ObjectStatKind::EntryChosenNumber => Some(RulesInteger::from(i64::from(
                self.characteristics.entry_chosen_number(id).unwrap_or(0),
            ))),
            ObjectStatKind::ColoredManaSymbols => {
                Some(live.defined.total_colored_mana_symbols.clone())
            }
            ObjectStatKind::ManaSymbolsOfColor(color) => Some(
                live.defined
                    .colored_mana_symbols
                    .get(&color)
                    .cloned()
                    .unwrap_or_else(|| 0.into()),
            ),
            ObjectStatKind::TimesRegeneratedThisTurn => Some(RulesInteger::from(i64::from(
                self.characteristics.regenerated_this_turn(id),
            ))),
            ObjectStatKind::TotalToxic => {
                Some(live.toxic_value.clone().unwrap_or_else(|| 0.into()))
            }
            ObjectStatKind::ModesChosen => Some(RulesInteger::from_usize(
                self.characteristics
                    .spell_chosen_mode_counts
                    .get(&id)
                    .copied()
                    .unwrap_or(0),
            )),
            ObjectStatKind::HasNonKeywordAbilities => Some(RulesInteger::from(i64::from(
                live.has_non_keyword_abilities(),
            ))),
            ObjectStatKind::WordsInName => Some(RulesInteger::from_usize(
                crate::program::count_words_in_names(&live.current_names),
            )),
            ObjectStatKind::UniqueVowelsInName => Some(RulesInteger::from_usize(
                crate::program::count_unique_vowels_in_names(&live.current_names),
            )),
            ObjectStatKind::MarkedDamage => Some(
                self.battlefield_marked_damage(id)
                    .unwrap_or_else(|| 0.into()),
            ),
            other @ (ObjectStatKind::LinesOfRulesText
            | ObjectStatKind::LinesOfFlavorText
            | ObjectStatKind::CapitalLettersInRulesText
            | ObjectStatKind::PunctuationMarksInTextBox
            | ObjectStatKind::MaxNumberInTextBox
            | ObjectStatKind::RefersToAnyCounter
            | ObjectStatKind::ChecklistAllMarked
            | ObjectStatKind::TriggeredAbilityCount
            | ObjectStatKind::HasHat
            | ObjectStatKind::HeldAboveBattlefield
            | ObjectStatKind::HandsTouchingCount
            | ObjectStatKind::DiceInStack
            | ObjectStatKind::ArtCracksCovered
            | ObjectStatKind::SignaturesCount
            | ObjectStatKind::UntouchedItemsInArtCount
            | ObjectStatKind::StoredDieResultsCount
            | ObjectStatKind::StoredDieResultAt(_)
            | ObjectStatKind::BingoRowsCompleted
            | ObjectStatKind::HasRarityMask(_)) => {
                let meta = crate::characteristics::world_eval::printing_metadata_for(
                    id,
                    self.window.cards(),
                    &self.programs,
                );
                crate::characteristics::world_eval::eval_printing_or_tabletop_stat(
                    other,
                    id,
                    meta,
                    &self.characteristics,
                )
            }
            ObjectStatKind::ChosenLetterCountInName(_)
            | ObjectStatKind::SharedCardTypesWithSourceExiled
            | ObjectStatKind::SharedColorsWithSourceChosen
            | ObjectStatKind::ExcessDamageDealtThisResolution => Some(0.into()),
        }
    }

    fn read_lki_chars_stat(
        lki: &crate::characteristics::ObjectCharacteristics,
        stat: crate::program::ObjectStatKind,
    ) -> Option<RulesInteger> {
        use crate::program::ObjectStatKind;
        match stat {
            ObjectStatKind::Power => lki
                .power_toughness
                .as_ref()
                .map(|pt| pt.derived.power.clone()),
            ObjectStatKind::Toughness => lki
                .power_toughness
                .as_ref()
                .map(|pt| pt.derived.toughness.clone()),
            ObjectStatKind::BasePower => {
                lki.power_toughness.as_ref().map(|pt| pt.base.power.clone())
            }
            ObjectStatKind::BaseToughness => lki
                .power_toughness
                .as_ref()
                .map(|pt| pt.base.toughness.clone()),
            ObjectStatKind::ManaValue => Some(lki.defined.mana_value.clone()),
            ObjectStatKind::Loyalty => Some(
                lki.defined
                    .printed_loyalty
                    .clone()
                    .unwrap_or_else(|| 0.into()),
            ),
            ObjectStatKind::ColorCount => Some(RulesInteger::from_usize(lki.current_colors.len())),
            ObjectStatKind::ColoredManaSymbols => {
                Some(lki.defined.total_colored_mana_symbols.clone())
            }
            ObjectStatKind::ManaSymbolsOfColor(color) => Some(
                lki.defined
                    .colored_mana_symbols
                    .get(&color)
                    .cloned()
                    .unwrap_or_else(|| 0.into()),
            ),
            ObjectStatKind::HasNonKeywordAbilities => Some(RulesInteger::from(i64::from(
                lki.has_non_keyword_abilities(),
            ))),
            ObjectStatKind::WordsInName => Some(RulesInteger::from_usize(
                crate::program::count_words_in_names(&lki.current_names),
            )),
            ObjectStatKind::UniqueVowelsInName => Some(RulesInteger::from_usize(
                crate::program::count_unique_vowels_in_names(&lki.current_names),
            )),
            ObjectStatKind::Intensity => Some(RulesInteger::from(i64::from(lki.intensity))),
            ObjectStatKind::MutatedCount
            | ObjectStatKind::TimesAttackedThisTurn
            | ObjectStatKind::EntryChosenNumber
            | ObjectStatKind::TimesRegeneratedThisTurn
            | ObjectStatKind::SharedCardTypesWithSourceExiled
            | ObjectStatKind::SharedColorsWithSourceChosen
            | ObjectStatKind::ExcessDamageDealtThisResolution
            | ObjectStatKind::MarkedDamage
            | ObjectStatKind::ChosenLetterCountInName(_)
            | ObjectStatKind::LinesOfRulesText
            | ObjectStatKind::LinesOfFlavorText
            | ObjectStatKind::CapitalLettersInRulesText
            | ObjectStatKind::PunctuationMarksInTextBox
            | ObjectStatKind::MaxNumberInTextBox
            | ObjectStatKind::RefersToAnyCounter
            | ObjectStatKind::ChecklistAllMarked
            | ObjectStatKind::TriggeredAbilityCount
            | ObjectStatKind::HasHat
            | ObjectStatKind::HeldAboveBattlefield
            | ObjectStatKind::HandsTouchingCount
            | ObjectStatKind::DiceInStack
            | ObjectStatKind::ArtCracksCovered
            | ObjectStatKind::SignaturesCount
            | ObjectStatKind::UntouchedItemsInArtCount
            | ObjectStatKind::StoredDieResultsCount
            | ObjectStatKind::StoredDieResultAt(_)
            | ObjectStatKind::BingoRowsCompleted
            | ObjectStatKind::HasRarityMask(_)
            | ObjectStatKind::ModesChosen => Some(0.into()),
            ObjectStatKind::TotalToxic => Some(lki.toxic_value.clone().unwrap_or_else(|| 0.into())),
        }
    }

    // Internal LKI stat helper borrows optional live/LKI sources directly without wrapping.
    #[allow(clippy::too_many_arguments)]
    fn read_object_or_lki_stat(
        &self,
        id: Option<ObjectId>,
        snap: Option<&crate::toolbox::ObjectSnapshot>,
        lki: Option<&crate::characteristics::ObjectCharacteristics>,
        stat: crate::program::ObjectStatKind,
        lki_first: bool,
        evaluated: &crate::characteristics::EvaluatedCharacteristics,
    ) -> Option<RulesInteger> {
        if lki_first {
            return snap
                .and_then(|s| toolbox_exec::eval::snapshot_stat(s, stat))
                .or_else(|| lki.and_then(|c| Self::read_lki_chars_stat(c, stat)))
                .or_else(|| {
                    id.and_then(|oid| {
                        evaluated
                            .get(oid)
                            .and_then(|live| self.read_live_object_stat(oid, live, stat))
                    })
                });
        }
        if let Some(oid) = id
            && let Some(live) = evaluated.get(oid)
        {
            let left_battlefield = (snap.is_some_and(|s| s.zone == ObjectZone::Battlefield)
                || lki.is_some_and(|c| c.zone == ObjectZone::Battlefield))
                && live.zone != ObjectZone::Battlefield;
            if left_battlefield {
                return snap
                    .and_then(|s| toolbox_exec::eval::snapshot_stat(s, stat))
                    .or_else(|| lki.and_then(|c| Self::read_lki_chars_stat(c, stat)))
                    .or_else(|| self.read_live_object_stat(oid, live, stat));
            }
            return self.read_live_object_stat(oid, live, stat);
        }
        snap.and_then(|s| toolbox_exec::eval::snapshot_stat(s, stat))
            .or_else(|| lki.and_then(|c| Self::read_lki_chars_stat(c, stat)))
    }

    fn read_appearance_stat(
        &self,
        app: &crate::occurrence::SupportedAppearance,
        fallback_id: Option<ObjectId>,
        explicit_mv: Option<&RulesInteger>,
        stat: crate::program::ObjectStatKind,
        evaluated: &crate::characteristics::EvaluatedCharacteristics,
    ) -> Option<RulesInteger> {
        use crate::program::ObjectStatKind;
        match stat {
            ObjectStatKind::Power | ObjectStatKind::BasePower => app
                .current_power_toughness
                .as_ref()
                .map(|pt| pt.power.clone()),
            ObjectStatKind::Toughness | ObjectStatKind::BaseToughness => app
                .current_power_toughness
                .as_ref()
                .map(|pt| pt.toughness.clone()),
            ObjectStatKind::ManaValue => explicit_mv
                .cloned()
                .or_else(|| {
                    evaluated
                        .get(app.object.id())
                        .map(|c| c.defined.mana_value.clone())
                })
                .or_else(|| {
                    fallback_id
                        .and_then(|fid| evaluated.get(fid))
                        .map(|c| c.defined.mana_value.clone())
                })
                .or_else(|| {
                    app.object
                        .card_id()
                        .and_then(|cid| self.programs.get(&cid))
                        .map(Program::mana_value)
                }),
            ObjectStatKind::Loyalty => Some(
                app.battlefield_all_counters
                    .as_ref()
                    .and_then(|m| m.get(&CounterKind::Loyalty))
                    .cloned()
                    .unwrap_or_else(|| 0.into()),
            ),
            ObjectStatKind::ColorCount => Some(RulesInteger::from_usize(app.colors.len())),
            ObjectStatKind::Intensity => Some(RulesInteger::from(i64::from(app.intensity))),
            ObjectStatKind::MutatedCount => Some(RulesInteger::from_usize(
                self.window
                    .cards()
                    .get(app.object.id())
                    .map_or(0, |c| c.times_mutated()),
            )),
            ObjectStatKind::TimesAttackedThisTurn => Some(RulesInteger::from(i64::from(
                self.characteristics
                    .times_attacked_this_turn(app.object.id()),
            ))),
            ObjectStatKind::EntryChosenNumber => Some(RulesInteger::from(i64::from(
                self.characteristics
                    .entry_chosen_number(app.object.id())
                    .unwrap_or(0),
            ))),
            ObjectStatKind::ColoredManaSymbols => Some(
                self.copiable_program(app.object.id())
                    .map(Program::total_colored_mana_symbols)
                    .unwrap_or_else(|| 0.into()),
            ),
            ObjectStatKind::ManaSymbolsOfColor(color) => Some(
                self.copiable_program(app.object.id())
                    .and_then(|prog| prog.colored_mana_symbols().remove(&color))
                    .unwrap_or_else(|| 0.into()),
            ),
            ObjectStatKind::TimesRegeneratedThisTurn => Some(RulesInteger::from(i64::from(
                self.characteristics.regenerated_this_turn(app.object.id()),
            ))),
            ObjectStatKind::ModesChosen => Some(RulesInteger::from_usize(
                self.characteristics
                    .spell_chosen_mode_counts
                    .get(&app.object.id())
                    .copied()
                    .unwrap_or(0),
            )),
            ObjectStatKind::HasNonKeywordAbilities => {
                Some(RulesInteger::from(i64::from(app.has_non_keyword_abilities)))
            }
            ObjectStatKind::WordsInName => Some(RulesInteger::from_usize(
                crate::program::count_words_in_names(&app.current_names),
            )),
            ObjectStatKind::UniqueVowelsInName => Some(RulesInteger::from_usize(
                crate::program::count_unique_vowels_in_names(&app.current_names),
            )),
            other @ (ObjectStatKind::LinesOfRulesText
            | ObjectStatKind::LinesOfFlavorText
            | ObjectStatKind::CapitalLettersInRulesText
            | ObjectStatKind::PunctuationMarksInTextBox
            | ObjectStatKind::MaxNumberInTextBox
            | ObjectStatKind::RefersToAnyCounter
            | ObjectStatKind::ChecklistAllMarked
            | ObjectStatKind::TriggeredAbilityCount
            | ObjectStatKind::HasHat
            | ObjectStatKind::HeldAboveBattlefield
            | ObjectStatKind::HandsTouchingCount
            | ObjectStatKind::DiceInStack
            | ObjectStatKind::ArtCracksCovered
            | ObjectStatKind::SignaturesCount
            | ObjectStatKind::UntouchedItemsInArtCount
            | ObjectStatKind::StoredDieResultsCount
            | ObjectStatKind::StoredDieResultAt(_)
            | ObjectStatKind::BingoRowsCompleted
            | ObjectStatKind::HasRarityMask(_)) => {
                let meta = crate::characteristics::world_eval::printing_metadata_for(
                    app.object.id(),
                    self.window.cards(),
                    &self.programs,
                );
                crate::characteristics::world_eval::eval_printing_or_tabletop_stat(
                    other,
                    app.object.id(),
                    meta,
                    &self.characteristics,
                )
            }
            ObjectStatKind::ChosenLetterCountInName(_)
            | ObjectStatKind::TotalToxic
            | ObjectStatKind::SharedCardTypesWithSourceExiled
            | ObjectStatKind::SharedColorsWithSourceChosen
            | ObjectStatKind::ExcessDamageDealtThisResolution
            | ObjectStatKind::MarkedDamage => Some(0.into()),
        }
    }

    /// Count matching objects in a resolution-only [`ValueZone`] (`Bound`, `LastMoved`, `TriggerSubjects`).
    // Borrows resolution context directly to avoid allocating a parameter struct on value evaluation.
    #[allow(clippy::too_many_arguments)]
    fn count_resolution_zone(
        &self,
        zone: crate::program::ValueZone,
        filter: crate::program::ObjectFilter,
        controller: SeatId,
        ability_source: Option<ObjectId>,
        cursor: Option<&ResolutionCursor>,
        evaluated: &crate::characteristics::EvaluatedCharacteristics,
    ) -> usize {
        use crate::program::ValueZone;
        let cur = cursor.or_else(|| self.resolution_cursor());
        match zone {
            ValueZone::Bound(slot) => {
                let Some(c) = cur else {
                    return 0;
                };
                let objs_owned = c.env.target_objects(slot);
                let objs = objs_owned.as_slice();
                let snaps = c.env.snapshots(slot);
                if !objs.is_empty() {
                    objs.iter()
                        .enumerate()
                        .filter(|&(idx, &id)| {
                            let snap = snaps
                                .iter()
                                .find(|s| s.object == id)
                                .or_else(|| snaps.get(idx));
                            self.object_or_lki_passes_filter(
                                Some(id),
                                None,
                                snap,
                                filter,
                                controller,
                                ability_source,
                                evaluated,
                            )
                        })
                        .count()
                } else {
                    snaps
                        .iter()
                        .filter(|s| {
                            self.snapshot_matches_filter(s, filter, controller, ability_source)
                        })
                        .count()
                }
            }
            ValueZone::LastMoved => {
                let Some(c) = cur else {
                    return 0;
                };
                let objs = &c.results.last_moved_objects;
                let lkis = &c.results.last_action_lki;
                let snaps = &c.results.last_action_snapshots;
                if !objs.is_empty() {
                    objs.iter()
                        .enumerate()
                        .filter(|&(idx, &id)| {
                            let lki = lkis
                                .iter()
                                .find(|ch| ch.object == id)
                                .or_else(|| lkis.get(idx));
                            let snap = snaps
                                .iter()
                                .find(|s| s.object == id)
                                .or_else(|| snaps.get(idx));
                            self.object_or_lki_passes_filter(
                                Some(id),
                                lki,
                                snap,
                                filter,
                                controller,
                                ability_source,
                                evaluated,
                            )
                        })
                        .count()
                } else if !lkis.is_empty() || !snaps.is_empty() {
                    let len = lkis.len().max(snaps.len());
                    (0..len)
                        .filter(|&idx| {
                            self.object_or_lki_passes_filter(
                                None,
                                lkis.get(idx),
                                snaps.get(idx),
                                filter,
                                controller,
                                ability_source,
                                evaluated,
                            )
                        })
                        .count()
                } else {
                    0
                }
            }
            ValueZone::TriggerSubjects => {
                let Some(binding) = cur
                    .and_then(|c| self.execution_bindings(c.entry))
                    .and_then(|b| b.trigger.as_ref())
                else {
                    return 0;
                };
                self.count_matching_trigger_subjects(
                    &binding.causes,
                    Some(&binding.source),
                    filter,
                    controller,
                    ability_source,
                    evaluated,
                )
            }
            _ => 0,
        }
    }

    /// Shared evaluator for `ValueZone::TriggerSubjects` used identically at both trigger
    /// announcement time (`multi_target.rs` / `check_flow.rs`) and resolution time.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn count_matching_trigger_subjects(
        &self,
        causes: &crate::occurrence::TriggerCauseSet,
        source_appearance: Option<&crate::occurrence::SupportedAppearance>,
        filter: crate::program::ObjectFilter,
        controller: SeatId,
        ability_source: Option<ObjectId>,
        evaluated: &EvaluatedCharacteristics,
    ) -> usize {
        let excluded = BTreeSet::new();
        let mut count = 0usize;
        for member in causes.members() {
            match &member.related {
                crate::occurrence::TriggerRelated::DeclaredSubtypeAttackers(ids)
                | crate::occurrence::TriggerRelated::AttackGroup { creatures: ids, .. } => {
                    for &id in ids {
                        if let Some(live) = evaluated.get(id)
                            && self.matches_object_filter(
                                filter,
                                live,
                                controller,
                                ability_source,
                                &excluded,
                                evaluated,
                            )
                        {
                            count += 1;
                        }
                    }
                }
                crate::occurrence::TriggerRelated::ZoneChange { before, after } => {
                    let left_bf = before.object.zone() == ObjectZone::Battlefield
                        && after.object.zone() != ObjectZone::Battlefield;
                    let matched = if left_bf {
                        source_appearance.is_some_and(|src| {
                            filter.matches_appearance_with_teams(
                                src,
                                controller,
                                before,
                                &self.characteristics.seat_teams,
                            )
                        })
                    } else if let Some(live) = evaluated.get(after.object.id()) {
                        self.matches_object_filter(
                            filter,
                            live,
                            controller,
                            ability_source,
                            &excluded,
                            evaluated,
                        )
                    } else {
                        source_appearance.is_some_and(|src| {
                            filter.matches_appearance_with_teams(
                                src,
                                controller,
                                after,
                                &self.characteristics.seat_teams,
                            )
                        })
                    };
                    if matched {
                        count += 1;
                    }
                }
                crate::occurrence::TriggerRelated::TokenCreated { after, .. } => {
                    let matched = if let Some(live) = evaluated.get(after.object.id()) {
                        self.matches_object_filter(
                            filter,
                            live,
                            controller,
                            ability_source,
                            &excluded,
                            evaluated,
                        )
                    } else {
                        source_appearance.is_some_and(|src| {
                            filter.matches_appearance_with_teams(
                                src,
                                controller,
                                after,
                                &self.characteristics.seat_teams,
                            )
                        })
                    };
                    if matched {
                        count += 1;
                    }
                }
                crate::occurrence::TriggerRelated::Discard { before, after, .. } => {
                    let matched = if let Some(live) = evaluated.get(after.object.id()) {
                        self.matches_object_filter(
                            filter,
                            live,
                            controller,
                            ability_source,
                            &excluded,
                            evaluated,
                        )
                    } else {
                        source_appearance.is_some_and(|src| {
                            filter.matches_appearance_with_teams(
                                src,
                                controller,
                                before,
                                &self.characteristics.seat_teams,
                            )
                        })
                    };
                    if matched {
                        count += 1;
                    }
                }
                crate::occurrence::TriggerRelated::SpellCast(cast) => {
                    let matched = if let Some(live) = evaluated.get(cast.spell().object.id()) {
                        self.matches_object_filter(
                            filter,
                            live,
                            controller,
                            ability_source,
                            &excluded,
                            evaluated,
                        )
                    } else {
                        source_appearance.is_some_and(|src| {
                            filter.matches_appearance_with_teams(
                                src,
                                controller,
                                cast.spell(),
                                &self.characteristics.seat_teams,
                            )
                        })
                    };
                    if matched {
                        count += 1;
                    }
                }
                _ => {
                    if let Some(id) = member.subject_object_id()
                        && let Some(live) = evaluated.get(id)
                        && self.matches_object_filter(
                            filter,
                            live,
                            controller,
                            ability_source,
                            &excluded,
                            evaluated,
                        )
                    {
                        count += 1;
                    }
                }
            }
        }
        count
    }

    /// Collect matching object stats from a resolution-only [`ValueZone`] (`Bound`, `LastMoved`, `TriggerSubjects`).
    // Borrows resolution context directly to avoid allocating a parameter struct on stat aggregation.
    #[allow(clippy::too_many_arguments)]
    fn collect_resolution_zone_stats(
        &self,
        zone: crate::program::ValueZone,
        filter: crate::program::ObjectFilter,
        stat: crate::program::ObjectStatKind,
        controller: SeatId,
        ability_source: Option<ObjectId>,
        cursor: Option<&ResolutionCursor>,
        evaluated: &crate::characteristics::EvaluatedCharacteristics,
    ) -> Vec<RulesInteger> {
        use crate::program::ValueZone;
        let cur = cursor.or_else(|| self.resolution_cursor());
        let mut out = Vec::new();
        match zone {
            ValueZone::Bound(slot) => {
                let Some(c) = cur else {
                    return out;
                };
                let objs_owned = c.env.target_objects(slot);
                let objs = objs_owned.as_slice();
                let snaps = c.env.snapshots(slot);
                if !objs.is_empty() {
                    for (idx, &id) in objs.iter().enumerate() {
                        let snap = snaps
                            .iter()
                            .find(|s| s.object == id)
                            .or_else(|| snaps.get(idx));
                        if self.object_or_lki_passes_filter(
                            Some(id),
                            None,
                            snap,
                            filter,
                            controller,
                            ability_source,
                            evaluated,
                        ) && let Some(v) = self.read_object_or_lki_stat(
                            Some(id),
                            snap,
                            None,
                            stat,
                            false,
                            evaluated,
                        ) {
                            out.push(v);
                        }
                    }
                } else {
                    for snap in snaps {
                        if self.snapshot_matches_filter(snap, filter, controller, ability_source)
                            && let Some(v) = toolbox_exec::eval::snapshot_stat(snap, stat)
                        {
                            out.push(v);
                        }
                    }
                }
            }
            ValueZone::LastMoved => {
                let Some(c) = cur else {
                    return out;
                };
                let objs = &c.results.last_moved_objects;
                let lkis = &c.results.last_action_lki;
                let snaps = &c.results.last_action_snapshots;
                if !objs.is_empty() {
                    for (idx, &id) in objs.iter().enumerate() {
                        let lki = lkis
                            .iter()
                            .find(|ch| ch.object == id)
                            .or_else(|| lkis.get(idx));
                        let snap = snaps
                            .iter()
                            .find(|s| s.object == id)
                            .or_else(|| snaps.get(idx));
                        if self.object_or_lki_passes_filter(
                            Some(id),
                            lki,
                            snap,
                            filter,
                            controller,
                            ability_source,
                            evaluated,
                        ) && let Some(v) = self.read_object_or_lki_stat(
                            Some(id),
                            snap,
                            lki,
                            stat,
                            false,
                            evaluated,
                        ) {
                            out.push(v);
                        }
                    }
                } else if !lkis.is_empty() || !snaps.is_empty() {
                    let len = lkis.len().max(snaps.len());
                    for idx in 0..len {
                        let lki = lkis.get(idx);
                        let snap = snaps.get(idx);
                        if self.object_or_lki_passes_filter(
                            None,
                            lki,
                            snap,
                            filter,
                            controller,
                            ability_source,
                            evaluated,
                        ) && let Some(v) =
                            self.read_object_or_lki_stat(None, snap, lki, stat, false, evaluated)
                        {
                            out.push(v);
                        }
                    }
                }
            }
            ValueZone::TriggerSubjects => {
                let Some(binding) = cur
                    .and_then(|c| self.execution_bindings(c.entry))
                    .and_then(|b| b.trigger.as_ref())
                else {
                    return out;
                };
                let excluded = BTreeSet::new();
                for member in binding.causes.members() {
                    match &member.related {
                        crate::occurrence::TriggerRelated::DeclaredSubtypeAttackers(ids)
                        | crate::occurrence::TriggerRelated::AttackGroup {
                            creatures: ids, ..
                        } => {
                            for &id in ids {
                                if let Some(live) = evaluated.get(id)
                                    && self.matches_object_filter(
                                        filter,
                                        live,
                                        controller,
                                        ability_source,
                                        &excluded,
                                        evaluated,
                                    )
                                    && let Some(v) = self.read_live_object_stat(id, live, stat)
                                {
                                    out.push(v);
                                }
                            }
                        }
                        crate::occurrence::TriggerRelated::ZoneChange { before, after } => {
                            let left_bf = before.object.zone() == ObjectZone::Battlefield
                                && after.object.zone() != ObjectZone::Battlefield;
                            if left_bf {
                                if filter.matches_appearance_with_teams(
                                    &binding.source,
                                    controller,
                                    before,
                                    &self.characteristics.seat_teams,
                                ) && let Some(v) = self.read_appearance_stat(
                                    before,
                                    Some(after.object.id()),
                                    None,
                                    stat,
                                    evaluated,
                                ) {
                                    out.push(v);
                                }
                            } else if let Some(live) = evaluated.get(after.object.id()) {
                                if self.matches_object_filter(
                                    filter,
                                    live,
                                    controller,
                                    ability_source,
                                    &excluded,
                                    evaluated,
                                ) && let Some(v) =
                                    self.read_live_object_stat(after.object.id(), live, stat)
                                {
                                    out.push(v);
                                }
                            } else if filter.matches_appearance_with_teams(
                                &binding.source,
                                controller,
                                after,
                                &self.characteristics.seat_teams,
                            ) && let Some(v) = self.read_appearance_stat(
                                after,
                                Some(before.object.id()),
                                None,
                                stat,
                                evaluated,
                            ) {
                                out.push(v);
                            }
                        }
                        crate::occurrence::TriggerRelated::TokenCreated { after, .. } => {
                            if let Some(live) = evaluated.get(after.object.id()) {
                                if self.matches_object_filter(
                                    filter,
                                    live,
                                    controller,
                                    ability_source,
                                    &excluded,
                                    evaluated,
                                ) && let Some(v) =
                                    self.read_live_object_stat(after.object.id(), live, stat)
                                {
                                    out.push(v);
                                }
                            } else if filter.matches_appearance_with_teams(
                                &binding.source,
                                controller,
                                after,
                                &self.characteristics.seat_teams,
                            ) && let Some(v) =
                                self.read_appearance_stat(after, None, None, stat, evaluated)
                            {
                                out.push(v);
                            }
                        }
                        crate::occurrence::TriggerRelated::Discard { before, after, .. } => {
                            if let Some(live) = evaluated.get(after.object.id()) {
                                if self.matches_object_filter(
                                    filter,
                                    live,
                                    controller,
                                    ability_source,
                                    &excluded,
                                    evaluated,
                                ) && let Some(v) =
                                    self.read_live_object_stat(after.object.id(), live, stat)
                                {
                                    out.push(v);
                                }
                            } else if filter.matches_appearance_with_teams(
                                &binding.source,
                                controller,
                                before,
                                &self.characteristics.seat_teams,
                            ) && let Some(v) = self.read_appearance_stat(
                                before,
                                Some(after.object.id()),
                                None,
                                stat,
                                evaluated,
                            ) {
                                out.push(v);
                            }
                        }
                        crate::occurrence::TriggerRelated::SpellCast(cast) => {
                            if let Some(live) = evaluated.get(cast.spell().object.id()) {
                                if self.matches_object_filter(
                                    filter,
                                    live,
                                    controller,
                                    ability_source,
                                    &excluded,
                                    evaluated,
                                ) && let Some(v) =
                                    self.read_live_object_stat(cast.spell().object.id(), live, stat)
                                {
                                    out.push(v);
                                }
                            } else if filter.matches_appearance_with_teams(
                                &binding.source,
                                controller,
                                cast.spell(),
                                &self.characteristics.seat_teams,
                            ) && let Some(v) = self.read_appearance_stat(
                                cast.spell(),
                                None,
                                Some(cast.mana_value()),
                                stat,
                                evaluated,
                            ) {
                                out.push(v);
                            }
                        }
                        _ => {
                            if let Some(id) = member.subject_object_id()
                                && let Some(live) = evaluated.get(id)
                                && self.matches_object_filter(
                                    filter,
                                    live,
                                    controller,
                                    ability_source,
                                    &excluded,
                                    evaluated,
                                )
                                && let Some(v) = self.read_live_object_stat(id, live, stat)
                            {
                                out.push(v);
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        out
    }

    fn eval_via_world_at(
        &self,
        controller: SeatId,
        expr: &crate::program::ValueExpr,
        source_id: Option<ObjectId>,
        step_override: Option<crate::turn::Step>,
        cursor: Option<&ResolutionCursor>,
    ) -> Result<RulesInteger, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let related_player = self
            .resolving_player_identity_at(
                crate::program::ResolvingPlayer::UniqueRelatedPlayer,
                cursor,
            )
            .ok();
        let defending_player = self
            .resolving_player_identity_at(crate::program::ResolvingPlayer::DefendingPlayer, cursor)
            .ok();
        let ctx = crate::characteristics::WorldEvalCtx {
            active_player: self.window.active_player(),
            step: step_override.or(self.current_step),
            participants: self.window.participants(),
            life: Some(&self.life),
            combat: self.combat.as_ref(),
            cards: self.window.cards(),
            programs: &self.programs,
            state: &self.characteristics,
            objects: &evaluated.objects,
            source: source_id.unwrap_or(ObjectId::SENTINEL),
            controller,
            name_rules: &self.name_rules,
            trigger_subject: None,
            related_player,
            defending_player,
            mana: Some(&self.mana),
        };
        Ok(crate::characteristics::eval_world_value_expr(&ctx, expr))
    }

    pub(super) fn resolve_value_expr_with_source(
        &self,
        controller: SeatId,
        expr: &crate::program::ValueExpr,
        cursor: Option<&ResolutionCursor>,
        explicit_source: Option<ObjectId>,
    ) -> Result<RulesInteger, EffectError> {
        self.resolve_value_expr_with_source_and_step(
            controller,
            expr,
            cursor,
            explicit_source,
            None,
        )
    }

    pub(super) fn resolve_value_expr_with_source_and_step(
        &self,
        controller: SeatId,
        expr: &crate::program::ValueExpr,
        cursor: Option<&ResolutionCursor>,
        explicit_source: Option<ObjectId>,
        step_override: Option<crate::turn::Step>,
    ) -> Result<RulesInteger, EffectError> {
        self.resolve_value_expr_with_entry(
            controller,
            expr,
            cursor,
            explicit_source,
            step_override,
            None,
        )
    }

    pub(super) fn resolve_value_expr_with_entry(
        &self,
        controller: SeatId,
        expr: &crate::program::ValueExpr,
        cursor: Option<&ResolutionCursor>,
        explicit_source: Option<ObjectId>,
        step_override: Option<crate::turn::Step>,
        explicit_entry: Option<&crate::stack_window::StackEntry>,
    ) -> Result<RulesInteger, EffectError> {
        use crate::program::{
            AttachedCountKind, CounterSubjectRef, EventValueKind, MatchObjectRef, ObjectStatKind,
            PlayerStatExpr, SourceStateExpr, SubtypeFilter, ValueExpr, ValueObjectRef, ValueZone,
        };
        let resolve_ability_source = || -> Option<ObjectId> {
            if let Some(id) = explicit_source {
                return Some(id);
            }
            if let Some(binding) = cursor
                .and_then(|c| self.execution_bindings(c.entry))
                .and_then(|b| b.trigger.as_ref())
            {
                return Some(binding.source.object.id());
            }
            match self
                .window
                .resolving()
                .map(crate::stack_window::StackEntry::kind)
            {
                Some(
                    StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source },
                ) => Some(source.id()),
                Some(StackKind::CardSpell(id)) => Some(*id),
                _ => None,
            }
        };
        if let Some(value) =
            self.resolve_toolbox_value_expr(controller, expr, cursor, explicit_source)?
        {
            return Ok(value);
        }
        match expr {
            ValueExpr::Literal(value) => Ok(value.clone()),
            ValueExpr::Scale { expr, factor } => Ok(self
                .resolve_value_expr_with_entry(
                    controller,
                    expr,
                    cursor,
                    explicit_source,
                    step_override,
                    explicit_entry,
                )?
                .times(factor)),
            ValueExpr::UnaryMath { expr, op } => {
                let value = self.resolve_value_expr_with_entry(
                    controller,
                    expr,
                    cursor,
                    explicit_source,
                    step_override,
                    explicit_entry,
                )?;
                op.evaluate(value).ok_or(EffectError::InconsistentProgram)
            }
            ValueExpr::Add(a, b) => {
                let lhs = self.resolve_value_expr_with_entry(
                    controller,
                    a,
                    cursor,
                    explicit_source,
                    step_override,
                    explicit_entry,
                )?;
                let rhs = self.resolve_value_expr_with_entry(
                    controller,
                    b,
                    cursor,
                    explicit_source,
                    step_override,
                    explicit_entry,
                )?;
                Ok(lhs.plus(&rhs))
            }
            ValueExpr::Mul(a, b) => {
                let lhs = self.resolve_value_expr_with_entry(
                    controller,
                    a,
                    cursor,
                    explicit_source,
                    step_override,
                    explicit_entry,
                )?;
                let rhs = self.resolve_value_expr_with_entry(
                    controller,
                    b,
                    cursor,
                    explicit_source,
                    step_override,
                    explicit_entry,
                )?;
                Ok(lhs.times(&rhs))
            }
            ValueExpr::Sub(a, b) => {
                let lhs = self.resolve_value_expr_with_entry(
                    controller,
                    a,
                    cursor,
                    explicit_source,
                    step_override,
                    explicit_entry,
                )?;
                let rhs = self.resolve_value_expr_with_entry(
                    controller,
                    b,
                    cursor,
                    explicit_source,
                    step_override,
                    explicit_entry,
                )?;
                Ok(lhs.minus(&rhs))
            }
            ValueExpr::DomainCount(player) => {
                let seat = if *player == crate::program::ResolvingPlayer::Controller {
                    controller
                } else {
                    self.resolving_player_at(*player, cursor)?
                };
                let evaluated = self.evaluated_characteristics()?;
                let mut basic_types = BTreeSet::new();
                for p in evaluated.objects.values() {
                    if p.zone == ObjectZone::Battlefield
                        && p.controller == Some(seat)
                        && p.has_type(CardType::Land)
                    {
                        for sub in &p.current_land_subtypes {
                            if let Some(basic) = sub.basic() {
                                basic_types.insert(basic);
                            }
                        }
                    }
                }
                Ok(RulesInteger::from_usize(basic_types.len()))
            }
            ValueExpr::OpponentsCount
            | ValueExpr::Devotion(_)
            | ValueExpr::PartyCount(_)
            | ValueExpr::DistinctColors { .. }
            | ValueExpr::CountAttackingController => self.eval_via_world_at(
                controller,
                expr,
                resolve_ability_source(),
                step_override,
                cursor,
            ),
            ValueExpr::DevotionToChosenColor => {
                let mask = cursor
                    .and_then(|c| c.chosen_effect_color)
                    .and_then(crate::characteristics::Color::from_mana)
                    .map(crate::program::ColorMask::from_color)
                    .or_else(|| {
                        resolve_ability_source()
                            .map(|src| self.characteristics.entry_chosen_color_mask(src))
                            .filter(|m| !m.is_empty())
                    });
                let Some(mask) = mask else {
                    return Ok(RulesInteger::from(0));
                };
                self.eval_via_world_at(
                    controller,
                    &ValueExpr::Devotion(mask),
                    resolve_ability_source(),
                    step_override,
                    cursor,
                )
            }
            ValueExpr::CommanderStat { player, stat } => {
                let seat = if *player == crate::program::ResolvingPlayer::Controller {
                    controller
                } else {
                    self.resolving_player_at(*player, cursor)?
                };
                self.eval_via_world_at(
                    seat,
                    &ValueExpr::CommanderStat {
                        player: crate::program::ResolvingPlayer::Controller,
                        stat: *stat,
                    },
                    resolve_ability_source(),
                    step_override,
                    cursor,
                )
            }
            ValueExpr::OpponentMaxCount { zone, filter }
            | ValueExpr::OpponentMinCount { zone, filter }
            | ValueExpr::AnyPlayerMaxCount { zone, filter } => {
                let mut bound_filter = **filter;
                if let Some(slot) = bound_filter.chosen_type_slot() {
                    let selected = cursor
                        .and_then(|c| c.values.get(&slot))
                        .copied()
                        .ok_or(EffectError::InconsistentProgram)?;
                    if self.creature_vocabulary.label(selected).is_none() {
                        return Err(EffectError::InconsistentProgram);
                    }
                    bound_filter = bound_filter.bind_matching_chosen_slot(slot, selected);
                }
                let ability_source = if bound_filter.excludes_ability_source() {
                    Some(resolve_ability_source().ok_or(EffectError::InconsistentProgram)?)
                } else {
                    resolve_ability_source()
                };
                let bound_expr = match expr {
                    ValueExpr::OpponentMinCount { .. } => ValueExpr::OpponentMinCount {
                        zone: *zone,
                        filter: Box::new(bound_filter),
                    },
                    ValueExpr::AnyPlayerMaxCount { .. } => ValueExpr::AnyPlayerMaxCount {
                        zone: *zone,
                        filter: Box::new(bound_filter),
                    },
                    _ => ValueExpr::OpponentMaxCount {
                        zone: *zone,
                        filter: Box::new(bound_filter),
                    },
                };
                self.eval_via_world_at(
                    controller,
                    &bound_expr,
                    ability_source,
                    step_override,
                    cursor,
                )
            }
            ValueExpr::CountOtherSharingSourceSubtype => {
                let source = resolve_ability_source().ok_or(EffectError::InconsistentProgram)?;
                let evaluated = self.evaluated_characteristics()?;
                let subtypes = evaluated
                    .get(source)
                    .filter(|object| object.zone == ObjectZone::Battlefield)
                    .map(|object| &object.current_creature_subtypes)
                    .or_else(|| {
                        self.departed_damage_sources
                            .get(&source)
                            .map(|source| &source.creature_subtypes)
                    });
                let count = evaluated
                    .objects
                    .values()
                    .filter(|object| {
                        object.object != source
                            && object.zone == ObjectZone::Battlefield
                            && object.controller == Some(controller)
                            && object.is_creature()
                            && subtypes.is_some_and(|types| {
                                !object.current_creature_subtypes.is_disjoint(types)
                            })
                    })
                    .count();
                Ok(RulesInteger::from_usize(count))
            }
            ValueExpr::TurnEvent(query) => {
                self.resolve_turn_event_query(controller, query, cursor, resolve_ability_source())
            }
            ValueExpr::BoundInt(_)
            | ValueExpr::BoundCount { .. }
            | ValueExpr::BoundStat { .. }
            | ValueExpr::QueryCount(_)
            | ValueExpr::QueryAggregate { .. }
            | ValueExpr::StateTrackInt(_)
            | ValueExpr::ChoiceHistoryCount { .. }
            | ValueExpr::LastCountersPlaced { .. } => {
                unreachable!("handled by resolve_toolbox_value_expr")
            }
            ValueExpr::Conditional {
                left,
                comparison,
                right,
                then_value,
                else_value,
            } => {
                let lhs = self.resolve_value_expr_with_entry(
                    controller,
                    left,
                    cursor,
                    explicit_source,
                    step_override,
                    explicit_entry,
                )?;
                let rhs = self.resolve_value_expr_with_entry(
                    controller,
                    right,
                    cursor,
                    explicit_source,
                    step_override,
                    explicit_entry,
                )?;
                if comparison.evaluate(&lhs, &rhs) {
                    self.resolve_value_expr_with_entry(
                        controller,
                        then_value,
                        cursor,
                        explicit_source,
                        step_override,
                        explicit_entry,
                    )
                } else {
                    self.resolve_value_expr_with_entry(
                        controller,
                        else_value,
                        cursor,
                        explicit_source,
                        step_override,
                        explicit_entry,
                    )
                }
            }
            ValueExpr::LastActionMatchingCount(filter) => {
                let ability_source = if filter.excludes_ability_source() {
                    Some(resolve_ability_source().ok_or(EffectError::InconsistentProgram)?)
                } else {
                    resolve_ability_source()
                };
                let evaluated = self.evaluated_characteristics()?;
                let excluded = BTreeSet::new();
                if let Some(target_entry) = explicit_entry
                    && cursor.is_none()
                {
                    let matched = matches!(
                        self.payloads.get(&target_entry.id()),
                        Some(StackPayload::Instructions(payload))
                            if payload.revealed_cost_card.as_ref().is_some_and(|revealed| {
                                evaluated.get(revealed.object).is_some_and(|view| {
                                    self.matches_object_filter(
                                        **filter,
                                        view,
                                        controller,
                                        ability_source,
                                        &excluded,
                                        &evaluated,
                                    )
                                })
                            })
                    );
                    return Ok(RulesInteger::from(i64::from(matched)));
                }
                let Some(active_cursor) = cursor.or_else(|| self.resolution_cursor()) else {
                    return Ok(0.into());
                };
                if !active_cursor.results.last_action_lki.is_empty() {
                    let count = active_cursor
                        .results
                        .last_action_lki
                        .iter()
                        .filter(|o| {
                            self.matches_object_filter(
                                **filter,
                                o,
                                controller,
                                ability_source,
                                &excluded,
                                &evaluated,
                            )
                        })
                        .count();
                    return Ok(RulesInteger::from_usize(count));
                }
                if let Some(StackPayload::Instructions(payload)) =
                    self.payloads.get(&active_cursor.entry)
                {
                    if !payload.sacrificed_cost_lkis.is_empty() {
                        let count = payload
                            .sacrificed_cost_lkis
                            .iter()
                            .filter(|view| {
                                self.matches_object_filter(
                                    **filter,
                                    view,
                                    controller,
                                    ability_source,
                                    &excluded,
                                    &evaluated,
                                )
                            })
                            .count();
                        return Ok(RulesInteger::from_usize(count));
                    }
                    if !payload.tapped_cost_objects.is_empty() {
                        let count = payload
                            .tapped_cost_objects
                            .iter()
                            .filter(|&&id| {
                                evaluated.get(id).is_some_and(|view| {
                                    self.matches_object_filter(
                                        **filter,
                                        view,
                                        controller,
                                        ability_source,
                                        &excluded,
                                        &evaluated,
                                    )
                                })
                            })
                            .count();
                        return Ok(RulesInteger::from_usize(count));
                    }
                    if !payload.exiled_cost_objects.is_empty() {
                        let count = payload
                            .exiled_cost_objects
                            .iter()
                            .filter(|&&id| {
                                evaluated.get(id).is_some_and(|view| {
                                    self.matches_object_filter(
                                        **filter,
                                        view,
                                        controller,
                                        ability_source,
                                        &excluded,
                                        &evaluated,
                                    )
                                })
                            })
                            .count();
                        return Ok(RulesInteger::from_usize(count));
                    }
                    let matched = payload.revealed_cost_card.as_ref().is_some_and(|revealed| {
                        evaluated.get(revealed.object).is_some_and(|view| {
                            self.matches_object_filter(
                                **filter,
                                view,
                                controller,
                                ability_source,
                                &excluded,
                                &evaluated,
                            )
                        })
                    });
                    return Ok(RulesInteger::from(i64::from(matched)));
                }
                Ok(0.into())
            }
            ValueExpr::DistinctManaValuesInGraveyard(role) => {
                let seat = if *role == crate::program::ResolvingPlayer::Controller {
                    controller
                } else {
                    self.resolving_player_at(*role, cursor)?
                };
                let evaluated = self.evaluated_characteristics()?;
                let mut mvs = BTreeSet::new();
                for o in evaluated.objects.values() {
                    if o.zone == ObjectZone::Graveyard(seat)
                        && let Some(mv) = self.copiable_program(o.object).map(Program::mana_value)
                    {
                        mvs.insert(mv);
                    }
                }
                Ok(RulesInteger::from_usize(mvs.len()))
            }
            ValueExpr::SourceState(kind) => {
                // CR 707.10: Non-permanent spell copies (`StackKind::SpellCopy`) have no
                // `ObjectId`, but they copy cast-summary choices (`gift_promised`, `bargained`,
                // `cleaved`, `evidence_collected`, etc.) onto their `StackEntry::cast_summary()`.
                let source_id_opt = resolve_ability_source();
                let val: RulesInteger = match kind {
                    SourceStateExpr::AttackedThisTurn => {
                        let source_id = source_id_opt.ok_or(EffectError::InconsistentProgram)?;
                        i64::from(
                            self.characteristics
                                .attacked_objects_this_turn
                                .contains(&source_id)
                                || self.triggers.attacked_this_turn(source_id),
                        )
                        .into()
                    }
                    SourceStateExpr::AttackedOrBlockedThisTurn => {
                        let source_id = source_id_opt.ok_or(EffectError::InconsistentProgram)?;
                        i64::from(
                            self.characteristics
                                .attacked_objects_this_turn
                                .contains(&source_id)
                                || self
                                    .characteristics
                                    .blocked_objects_this_turn
                                    .contains(&source_id)
                                || self.triggers.attacked_this_turn(source_id),
                        )
                        .into()
                    }
                    SourceStateExpr::ManaSpentToCast
                    | SourceStateExpr::ColorsSpentToCast
                    | SourceStateExpr::ManaTypeSpentToCast(_)
                    | SourceStateExpr::ManaSpentFromTrait(_)
                    | SourceStateExpr::CastFromOutsideHand
                    | SourceStateExpr::CastFromExile
                    | SourceStateExpr::CastFromGraveyard
                    | SourceStateExpr::CastDuringMainPhase
                    | SourceStateExpr::Bargained
                    | SourceStateExpr::PaidEmergeCost
                    | SourceStateExpr::EscapeExiledCreatureHadKeyword(_)
                    | SourceStateExpr::GiftPromised
                    | SourceStateExpr::Cleaved
                    | SourceStateExpr::EvidenceCollected => {
                        let summary = source_id_opt
                            .and_then(|sid| self.characteristics.cast_summaries.get(&sid))
                            .or_else(|| {
                                self.window.resolving().and_then(|e| match e.kind() {
                                    StackKind::CardSpell(id) if source_id_opt == Some(*id) => {
                                        Some(e.cast_summary())
                                    }
                                    StackKind::SpellCopy { .. } if source_id_opt.is_none() => {
                                        Some(e.cast_summary())
                                    }
                                    _ => None,
                                })
                            });
                        match kind {
                            SourceStateExpr::ManaSpentToCast => {
                                summary.map_or_else(|| 0.into(), |s| s.total_mana.clone())
                            }
                            SourceStateExpr::ColorsSpentToCast => summary.map_or_else(
                                || 0.into(),
                                |s| RulesInteger::from_usize(s.colors_spent.len()),
                            ),
                            SourceStateExpr::ManaTypeSpentToCast(mt) => summary
                                .and_then(|s| s.mana_by_type.get(mt))
                                .cloned()
                                .unwrap_or_else(|| 0.into()),
                            SourceStateExpr::ManaSpentFromTrait(trait_kind) => summary.map_or_else(
                                || 0.into(),
                                |s| s.mana_spent_from_for_source(*trait_kind, source_id_opt),
                            ),
                            SourceStateExpr::CastFromOutsideHand => {
                                i64::from(summary.is_some_and(|s| s.cast_from_outside_hand)).into()
                            }
                            SourceStateExpr::CastFromExile => {
                                i64::from(summary.is_some_and(|s| s.cast_from_exile)).into()
                            }
                            SourceStateExpr::CastFromGraveyard => {
                                i64::from(summary.is_some_and(|s| s.cast_from_graveyard)).into()
                            }
                            SourceStateExpr::CastDuringMainPhase => {
                                i64::from(summary.is_some_and(|s| s.cast_during_own_main)).into()
                            }
                            SourceStateExpr::Bargained => {
                                i64::from(summary.is_some_and(|s| s.bargained)).into()
                            }
                            SourceStateExpr::PaidEmergeCost => {
                                i64::from(source_id_opt.is_some_and(|sid| {
                                    self.characteristics.emerge_sacrificed_pt.contains_key(&sid)
                                }))
                                .into()
                            }
                            SourceStateExpr::EscapeExiledCreatureHadKeyword(kw) => {
                                i64::from(source_id_opt.is_some_and(|sid| {
                                    self.characteristics
                                        .escape_exiled_creature_keywords
                                        .get(&sid)
                                        .is_some_and(|kws| kws.contains(kw))
                                }))
                                .into()
                            }
                            SourceStateExpr::GiftPromised => {
                                i64::from(summary.is_some_and(|s| s.gift_promised)).into()
                            }
                            SourceStateExpr::Cleaved => {
                                i64::from(summary.is_some_and(|s| s.cleaved)).into()
                            }
                            SourceStateExpr::EvidenceCollected => {
                                i64::from(summary.is_some_and(|s| s.evidence_collected)).into()
                            }
                            _ => 0.into(),
                        }
                    }
                    SourceStateExpr::ImpendingPaid => i64::from(
                        source_id_opt
                            .is_some_and(|sid| self.characteristics.impending_paid.contains(&sid)),
                    )
                    .into(),
                    SourceStateExpr::PaidAlternative => i64::from(
                        source_id_opt.is_some_and(|sid| {
                            self.characteristics.paid_alternative_objects.contains(&sid)
                                || self
                                    .characteristics
                                    .cast_summaries
                                    .get(&sid)
                                    .is_some_and(|s| s.paid_alternative)
                        }) || self.window.resolving().is_some_and(|e| match e.kind() {
                            StackKind::CardSpell(id) if source_id_opt == Some(*id) => {
                                e.paid_conditional_cost() || e.cast_summary().paid_alternative
                            }
                            StackKind::SpellCopy { .. } if source_id_opt.is_none() => {
                                e.paid_conditional_cost() || e.cast_summary().paid_alternative
                            }
                            _ => false,
                        }),
                    )
                    .into(),
                    SourceStateExpr::WasCast {
                        by_controller,
                        from_hand,
                    } => {
                        if let Some(source_id) = source_id_opt {
                            let on_stack_cast = self.window.resolving().is_some_and(
                                |e| matches!(e.kind(), StackKind::CardSpell(id) if *id == source_id),
                            );
                            let was_cast = on_stack_cast
                                || self.characteristics.cast_summaries.contains_key(&source_id)
                                || self
                                    .characteristics
                                    .cast_by_controller_objects
                                    .contains(&source_id)
                                || self
                                    .characteristics
                                    .cast_from_hand_objects
                                    .contains(&source_id);
                            let ctrl_ok = !*by_controller
                                || self
                                    .characteristics
                                    .cast_by_controller_objects
                                    .contains(&source_id)
                                || self.window.resolving().is_some_and(|e| {
                                    matches!(e.kind(), StackKind::CardSpell(id) if *id == source_id && e.controller() == controller)
                                });
                            let hand_ok = !*from_hand
                                || self
                                    .characteristics
                                    .cast_from_hand_objects
                                    .contains(&source_id)
                                || self
                                    .characteristics
                                    .cast_summaries
                                    .get(&source_id)
                                    .is_some_and(|s| !s.cast_from_outside_hand)
                                || self.window.resolving().is_some_and(|e| {
                                    matches!(e.kind(), StackKind::CardSpell(id) if *id == source_id && !e.cast_summary().cast_from_outside_hand)
                                });
                            i64::from(was_cast && ctrl_ok && hand_ok).into()
                        } else {
                            // CR 707.10: A spell copy put directly on the stack was not cast.
                            0.into()
                        }
                    }
                    SourceStateExpr::DonorControlledByController => {
                        let related = self
                            .resolving_player_at(
                                crate::program::ResolvingPlayer::UniqueRelatedPlayer,
                                cursor,
                            )
                            .ok();
                        i64::from(related == Some(controller)).into()
                    }
                    SourceStateExpr::Goaded => {
                        let source_id = source_id_opt.ok_or(EffectError::InconsistentProgram)?;
                        i64::from(
                            self.goaded
                                .get(&source_id)
                                .is_some_and(|seats| !seats.is_empty()),
                        )
                        .into()
                    }
                    SourceStateExpr::KickedIndex(idx) => i64::from(
                        source_id_opt.is_some_and(|sid| {
                            self.characteristics
                                .cast_summaries
                                .get(&sid)
                                .is_some_and(|s| s.kicker_indices_paid.contains(idx))
                        }) || self.window.resolving().is_some_and(|e| match e.kind() {
                            StackKind::CardSpell(id) if source_id_opt == Some(*id) => {
                                e.cast_summary().kicker_indices_paid.contains(idx)
                            }
                            StackKind::SpellCopy { .. } if source_id_opt.is_none() => {
                                e.cast_summary().kicker_indices_paid.contains(idx)
                            }
                            _ => false,
                        }),
                    )
                    .into(),
                    SourceStateExpr::AbilityResolvedCountThisTurn => {
                        let source_id = source_id_opt.ok_or(EffectError::InconsistentProgram)?;
                        let trigger_def = cursor
                            .and_then(|c| self.execution_bindings(c.entry))
                            .and_then(|b| b.trigger.as_ref())
                            .map(|t| t.definition);
                        let count = if let Some(def) = trigger_def {
                            self.characteristics
                                .ability_resolutions_by_trigger_this_turn
                                .get(&(source_id, def))
                                .copied()
                                .unwrap_or(0)
                        } else if let Some(StackPayload::Instructions(payload)) =
                            cursor.and_then(|c| self.payloads.get(&c.entry))
                            && let Some(origin) = &payload.activated_ability
                        {
                            self.characteristics
                                .activated_resolutions_this_turn
                                .get(&(source_id, origin.clone()))
                                .copied()
                                .unwrap_or(0)
                        } else {
                            self.characteristics
                                .ability_resolutions_by_source_this_turn
                                .get(&source_id)
                                .copied()
                                .unwrap_or(0)
                        };
                        i64::from(count).into()
                    }
                    _ => {
                        let source_id = source_id_opt.ok_or(EffectError::InconsistentProgram)?;
                        self.eval_via_world_at(
                            controller,
                            expr,
                            Some(source_id),
                            step_override,
                            cursor,
                        )?
                    }
                };
                Ok(val)
            }
            ValueExpr::Count {
                zone,
                filter,
                controller_scope,
            } => {
                let mut bound_filter = **filter;
                if let Some(slot) = bound_filter.chosen_type_slot() {
                    let selected = cursor
                        .and_then(|c| c.values.get(&slot))
                        .copied()
                        .ok_or(EffectError::InconsistentProgram)?;
                    if self.creature_vocabulary.label(selected).is_none() {
                        return Err(EffectError::InconsistentProgram);
                    }
                    bound_filter = bound_filter.bind_matching_chosen_slot(slot, selected);
                }
                let ability_source = if bound_filter.excludes_ability_source() {
                    let source =
                        resolve_ability_source().ok_or(EffectError::InconsistentProgram)?;
                    Some(source)
                } else {
                    resolve_ability_source()
                };
                let excluded = BTreeSet::new();
                match *zone {
                    ValueZone::Battlefield => {
                        if let Some(role) = controller_scope {
                            let seat = if *role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(*role, cursor)?
                            };
                            bound_filter = bound_filter.of_player(seat);
                        }
                        let evaluated = self.evaluated_characteristics()?;
                        let any_zone_last_moved = bound_filter.requires_in_last_moved();
                        let count = evaluated
                            .objects
                            .values()
                            .filter(|object| {
                                (any_zone_last_moved || object.zone == ObjectZone::Battlefield)
                                    && self.matches_object_filter(
                                        bound_filter,
                                        object,
                                        controller,
                                        ability_source,
                                        &excluded,
                                        &evaluated,
                                    )
                            })
                            .count();
                        Ok(RulesInteger::from_usize(count))
                    }
                    ValueZone::Graveyard(player_role) => {
                        let seat = if player_role == crate::program::ResolvingPlayer::Controller {
                            controller
                        } else {
                            self.resolving_player_at(player_role, cursor)?
                        };
                        if bound_filter == crate::program::ObjectFilter::any() {
                            return Ok(RulesInteger::from_usize(
                                self.window.cards().graveyard(seat).len(),
                            ));
                        }
                        let evaluated = self.evaluated_characteristics()?;
                        let count = evaluated
                            .objects
                            .values()
                            .filter(|card| {
                                card.zone == ObjectZone::Graveyard(seat)
                                    && self.matches_object_filter(
                                        bound_filter,
                                        card,
                                        controller,
                                        ability_source,
                                        &excluded,
                                        &evaluated,
                                    )
                            })
                            .count();
                        Ok(RulesInteger::from_usize(count))
                    }
                    ValueZone::Hand(player_role) => {
                        let seat = if player_role == crate::program::ResolvingPlayer::Controller {
                            controller
                        } else {
                            self.resolving_player_at(player_role, cursor)?
                        };
                        if bound_filter == crate::program::ObjectFilter::any() {
                            return Ok(RulesInteger::from_usize(
                                self.window
                                    .cards()
                                    .iter()
                                    .filter(|object| object.zone() == ObjectZone::Hand(seat))
                                    .count(),
                            ));
                        }
                        let evaluated = self.evaluated_characteristics()?;
                        let count = evaluated
                            .objects
                            .values()
                            .filter(|card| {
                                card.zone == ObjectZone::Hand(seat)
                                    && self.matches_object_filter(
                                        bound_filter,
                                        card,
                                        controller,
                                        ability_source,
                                        &excluded,
                                        &evaluated,
                                    )
                            })
                            .count();
                        Ok(RulesInteger::from_usize(count))
                    }
                    ValueZone::AllGraveyards => {
                        let evaluated = self.evaluated_characteristics()?;
                        let count = evaluated
                            .objects
                            .values()
                            .filter(|card| {
                                matches!(card.zone, ObjectZone::Graveyard(_))
                                    && self.matches_object_filter(
                                        bound_filter,
                                        card,
                                        controller,
                                        ability_source,
                                        &excluded,
                                        &evaluated,
                                    )
                            })
                            .count();
                        Ok(RulesInteger::from_usize(count))
                    }
                    ValueZone::AllHands => {
                        let evaluated = self.evaluated_characteristics()?;
                        let count = evaluated
                            .objects
                            .values()
                            .filter(|card| {
                                matches!(card.zone, ObjectZone::Hand(_))
                                    && self.matches_object_filter(
                                        bound_filter,
                                        card,
                                        controller,
                                        ability_source,
                                        &excluded,
                                        &evaluated,
                                    )
                            })
                            .count();
                        Ok(RulesInteger::from_usize(count))
                    }
                    ValueZone::OpponentsHands => {
                        let evaluated = self.evaluated_characteristics()?;
                        let opponents = self.opponents_of(controller)?;
                        let count = evaluated
                            .objects
                            .values()
                            .filter(|card| {
                                matches!(card.zone, ObjectZone::Hand(s) if opponents.contains(&s))
                                    && self.matches_object_filter(
                                        bound_filter,
                                        card,
                                        controller,
                                        ability_source,
                                        &excluded,
                                        &evaluated,
                                    )
                            })
                            .count();
                        Ok(RulesInteger::from_usize(count))
                    }
                    ValueZone::OpponentsGraveyards => {
                        let evaluated = self.evaluated_characteristics()?;
                        let opponents = self.opponents_of(controller)?;
                        let count = evaluated
                            .objects
                            .values()
                            .filter(|card| {
                                matches!(card.zone, ObjectZone::Graveyard(s) if opponents.contains(&s))
                                    && self.matches_object_filter(
                                        bound_filter,
                                        card,
                                        controller,
                                        ability_source,
                                        &excluded,
                                        &evaluated,
                                    )
                            })
                            .count();
                        Ok(RulesInteger::from_usize(count))
                    }
                    ValueZone::Exile(owner_role) => {
                        let req_owner = match owner_role {
                            None => None,
                            Some(crate::program::ResolvingPlayer::Controller) => Some(controller),
                            Some(role) => Some(self.resolving_player_at(role, cursor)?),
                        };
                        let evaluated = self.evaluated_characteristics()?;
                        let count = evaluated
                            .objects
                            .values()
                            .filter(|card| {
                                card.zone == ObjectZone::Exile
                                    && req_owner.is_none_or(|seat| {
                                        self.window
                                            .cards()
                                            .get(card.object)
                                            .is_some_and(|obj| obj.owner() == seat)
                                    })
                                    && self.matches_object_filter(
                                        bound_filter,
                                        card,
                                        controller,
                                        ability_source,
                                        &excluded,
                                        &evaluated,
                                    )
                            })
                            .count();
                        Ok(RulesInteger::from_usize(count))
                    }
                    ValueZone::Stack => {
                        let evaluated = self.evaluated_characteristics()?;
                        let count = evaluated
                            .objects
                            .values()
                            .filter(|card| {
                                card.zone == ObjectZone::Stack
                                    && self.matches_object_filter(
                                        bound_filter,
                                        card,
                                        controller,
                                        ability_source,
                                        &excluded,
                                        &evaluated,
                                    )
                            })
                            .count();
                        Ok(RulesInteger::from_usize(count))
                    }
                    ValueZone::Command(owner_role) => {
                        let req_owner = match owner_role {
                            None => None,
                            Some(crate::program::ResolvingPlayer::Controller) => Some(controller),
                            Some(role) => Some(self.resolving_player_at(role, cursor)?),
                        };
                        let evaluated = self.evaluated_characteristics()?;
                        let count = evaluated
                            .objects
                            .values()
                            .filter(|card| {
                                card.zone == ObjectZone::Command
                                    && req_owner.is_none_or(|seat| {
                                        self.window
                                            .cards()
                                            .get(card.object)
                                            .is_some_and(|obj| obj.owner() == seat)
                                    })
                                    && self.matches_object_filter(
                                        bound_filter,
                                        card,
                                        controller,
                                        ability_source,
                                        &excluded,
                                        &evaluated,
                                    )
                            })
                            .count();
                        Ok(RulesInteger::from_usize(count))
                    }
                    ValueZone::Library(player_role) => {
                        let seat = if player_role == crate::program::ResolvingPlayer::Controller {
                            controller
                        } else {
                            self.resolving_player_at(player_role, cursor)?
                        };
                        if bound_filter == crate::program::ObjectFilter::any() {
                            return Ok(RulesInteger::from_usize(
                                self.window.cards().library(seat).len(),
                            ));
                        }
                        let evaluated = self.evaluated_characteristics()?;
                        let count = evaluated
                            .objects
                            .values()
                            .filter(|card| {
                                card.zone == ObjectZone::Library(seat)
                                    && self.matches_object_filter(
                                        bound_filter,
                                        card,
                                        controller,
                                        ability_source,
                                        &excluded,
                                        &evaluated,
                                    )
                            })
                            .count();
                        Ok(RulesInteger::from_usize(count))
                    }
                    ValueZone::LinkedExile => {
                        let Some(src) = ability_source.or_else(resolve_ability_source) else {
                            return Ok(0.into());
                        };
                        let evaluated = self.evaluated_characteristics()?;
                        let count = evaluated
                            .objects
                            .values()
                            .filter(|card| {
                                card.zone == ObjectZone::Exile
                                    && (self
                                        .characteristics
                                        .imprinted_cards
                                        .get(&src)
                                        .is_some_and(|list| list.contains(&card.object))
                                        || self
                                            .characteristics
                                            .ability_donors_in_exile
                                            .get(&src)
                                            .is_some_and(|list| list.contains(&card.object))
                                        || self.is_linked_exile_of(src, card.object))
                                    && self.matches_object_filter(
                                        bound_filter,
                                        card,
                                        controller,
                                        Some(src),
                                        &excluded,
                                        &evaluated,
                                    )
                            })
                            .count();
                        Ok(RulesInteger::from_usize(count))
                    }
                    ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                        let evaluated = self.evaluated_characteristics()?;
                        let count = self.count_resolution_zone(
                            *zone,
                            bound_filter,
                            controller,
                            ability_source,
                            cursor,
                            &evaluated,
                        );
                        Ok(RulesInteger::from_usize(count))
                    }
                }
            }
            ValueExpr::Aggregate { filter, stat, op } => {
                let ability_source = if filter.excludes_ability_source() {
                    let source =
                        resolve_ability_source().ok_or(EffectError::InconsistentProgram)?;
                    Some(source)
                } else {
                    resolve_ability_source()
                };
                let evaluated = self.evaluated_characteristics()?;
                let excluded = BTreeSet::new();
                let values = evaluated.objects.values().filter_map(|object| {
                    if object.zone != ObjectZone::Battlefield
                        || !self.matches_object_filter(
                            **filter,
                            object,
                            controller,
                            ability_source,
                            &excluded,
                            &evaluated,
                        )
                    {
                        return None;
                    }
                    self.read_live_object_stat(object.object, object, *stat)
                });
                Ok(op.evaluate(values))
            }
            ValueExpr::StickerStatTotal { filter, toughness } => {
                let ability_source = if filter.excludes_ability_source() {
                    let source =
                        resolve_ability_source().ok_or(EffectError::InconsistentProgram)?;
                    Some(source)
                } else {
                    resolve_ability_source()
                };
                let evaluated = self.evaluated_characteristics()?;
                let excluded = BTreeSet::new();
                let mut total: i64 = 0;
                for object in evaluated.objects.values() {
                    if object.zone != ObjectZone::Battlefield
                        || !self.matches_object_filter(
                            **filter,
                            object,
                            controller,
                            ability_source,
                            &excluded,
                            &evaluated,
                        )
                    {
                        continue;
                    }
                    if let Some(rows) = self.characteristics.pt_stickers.get(&object.object) {
                        for (_, pt) in rows {
                            let v = if *toughness { pt.toughness } else { pt.power };
                            total = total.saturating_add(i64::from(v));
                        }
                    }
                }
                Ok(RulesInteger::from(total))
            }
            ValueExpr::ZoneAggregate {
                zone,
                filter,
                stat,
                op,
            } => {
                let mut bound_filter = **filter;
                if let Some(slot) = bound_filter.chosen_type_slot() {
                    let selected = cursor
                        .and_then(|c| c.values.get(&slot).copied())
                        .ok_or(EffectError::InconsistentProgram)?;
                    if self.creature_vocabulary.label(selected).is_none() {
                        return Err(EffectError::InconsistentProgram);
                    }
                    bound_filter = bound_filter.bind_matching_chosen_slot(slot, selected);
                }
                let ability_source = if bound_filter.excludes_ability_source() {
                    let source =
                        resolve_ability_source().ok_or(EffectError::InconsistentProgram)?;
                    Some(source)
                } else {
                    resolve_ability_source()
                };
                let evaluated = self.evaluated_characteristics()?;
                if matches!(
                    zone,
                    ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects
                ) {
                    let values = self.collect_resolution_zone_stats(
                        *zone,
                        bound_filter,
                        *stat,
                        controller,
                        ability_source,
                        cursor,
                        &evaluated,
                    );
                    return Ok(op.evaluate(values.into_iter()));
                }
                let resolve_rp =
                    |rp: crate::program::ResolvingPlayer| -> Result<SeatId, EffectError> {
                        if rp == crate::program::ResolvingPlayer::Controller {
                            Ok(controller)
                        } else {
                            self.resolving_player_at(rp, cursor)
                        }
                    };
                let target_zones: Vec<ObjectZone> = match *zone {
                    ValueZone::Battlefield => vec![ObjectZone::Battlefield],
                    ValueZone::Graveyard(rp) => vec![ObjectZone::Graveyard(resolve_rp(rp)?)],
                    ValueZone::Hand(rp) => vec![ObjectZone::Hand(resolve_rp(rp)?)],
                    ValueZone::Library(rp) => vec![ObjectZone::Library(resolve_rp(rp)?)],
                    ValueZone::AllGraveyards => self
                        .window
                        .participants()
                        .iter()
                        .copied()
                        .map(ObjectZone::Graveyard)
                        .collect(),
                    ValueZone::AllHands => self
                        .window
                        .participants()
                        .iter()
                        .copied()
                        .map(ObjectZone::Hand)
                        .collect(),
                    ValueZone::OpponentsHands => self
                        .opponents_of(controller)?
                        .into_iter()
                        .map(ObjectZone::Hand)
                        .collect(),
                    ValueZone::OpponentsGraveyards => self
                        .opponents_of(controller)?
                        .into_iter()
                        .map(ObjectZone::Graveyard)
                        .collect(),
                    ValueZone::Exile(_) | ValueZone::LinkedExile => vec![ObjectZone::Exile],
                    ValueZone::Stack => vec![ObjectZone::Stack],
                    ValueZone::Command(_) => vec![ObjectZone::Command],
                    ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                        unreachable!("handled above")
                    }
                };
                let owner_filter = match *zone {
                    ValueZone::Exile(Some(rp)) | ValueZone::Command(Some(rp)) => {
                        Some(resolve_rp(rp)?)
                    }
                    _ => None,
                };
                let linked_only = matches!(zone, ValueZone::LinkedExile);
                let excluded = BTreeSet::new();
                let values = evaluated.objects.values().filter_map(|object| {
                    if !target_zones.contains(&object.zone) {
                        return None;
                    }
                    if let Some(req_owner) = owner_filter
                        && object.owner != req_owner
                    {
                        return None;
                    }
                    if linked_only
                        && !ability_source.is_some_and(|src| {
                            self.characteristics
                                .linked_exiles
                                .get(&src)
                                .is_some_and(|ids| ids.contains(&object.object))
                                || self
                                    .characteristics
                                    .imprinted_cards
                                    .get(&src)
                                    .is_some_and(|ids| ids.contains(&object.object))
                                || self
                                    .characteristics
                                    .ability_donors_in_exile
                                    .get(&src)
                                    .is_some_and(|ids| ids.contains(&object.object))
                        })
                    {
                        return None;
                    }
                    if !self.matches_object_filter(
                        bound_filter,
                        object,
                        controller,
                        ability_source,
                        &excluded,
                        &evaluated,
                    ) {
                        return None;
                    }
                    self.read_live_object_stat(object.object, object, *stat)
                });
                Ok(op.evaluate(values))
            }
            ValueExpr::ObjectStat { subject, stat } => match (subject, stat) {
                (ValueObjectRef::AbilitySource, stat) => {
                    let source_id =
                        resolve_ability_source().ok_or(EffectError::InconsistentProgram)?;
                    let live = self
                        .current_characteristics(source_id)?
                        .and_then(|v| self.read_live_object_stat(source_id, &v, *stat));
                    let lki = if live.is_none() {
                        if let Some(val) = self
                            .resolving_source_lki(source_id)
                            .and_then(|v| self.read_live_object_stat(source_id, v, *stat))
                        {
                            Some(val)
                        } else {
                            // CR 608.2h / 113.7a: when a triggered ability's source has left the
                            // battlefield (e.g., dies triggers referencing its power/toughness),
                            // use its last-known battlefield appearance.
                            let appearance_lki = self
                                .departed_reflexive_sources
                                .get(&source_id)
                                .map(|app| (app, None))
                                .or_else(|| {
                                    self.growth_last_known
                                        .get(&source_id)
                                        .map(|app| (app, None))
                                })
                                .or_else(|| {
                                    let trigger = cursor
                                        .and_then(|c| self.execution_bindings(c.entry))
                                        .or_else(|| {
                                            self.window
                                                .resolving()
                                                .or_else(|| self.window.checking_targets())
                                                .and_then(|e| self.execution_bindings(e.id()))
                                        })
                                        .and_then(|b| b.trigger.as_ref())?;
                                    trigger
                                        .causes
                                        .members()
                                        .iter()
                                        .find_map(|member| match &member.related {
                                            crate::occurrence::TriggerRelated::ZoneChange {
                                                before,
                                                after,
                                            } if before.object.id() == source_id => {
                                                Some((before, Some(after.object.id())))
                                            }
                                            _ => None,
                                        })
                                        .or_else(|| {
                                            (trigger.source.object.id() == source_id)
                                                .then_some((&trigger.source, None))
                                        })
                                });
                            if let Some((app, fallback_id)) = appearance_lki {
                                let evaluated = self.evaluated_characteristics()?;
                                self.read_appearance_stat(app, fallback_id, None, *stat, &evaluated)
                            } else {
                                None
                            }
                        }
                    } else {
                        None
                    };
                    Ok(live.or(lki).unwrap_or_else(|| match stat {
                            ObjectStatKind::ManaValue => self
                                .permanent_mana_value(source_id)
                                .or_else(|| {
                                    self.copiable_program(source_id).map(Program::mana_value)
                                })
                                .unwrap_or_else(|| 0.into()),
                            ObjectStatKind::Loyalty => {
                                self.counters_of_kind(source_id, CounterKind::Loyalty)
                            }
                            ObjectStatKind::MutatedCount => RulesInteger::from_usize(
                                self.window
                                    .cards()
                                    .get(source_id)
                                    .map_or(0, |c| c.times_mutated()),
                            ),
                            ObjectStatKind::Intensity => {
                                let intensity = self
                                    .window
                                    .cards()
                                    .get(source_id)
                                    .map_or(0, |obj| {
                                        let starting = self
                                            .copiable_program(source_id)
                                            .map_or(0, |p| p.starting_intensity);
                                        self.characteristics.intensity_for(
                                            obj.origin(),
                                            source_id,
                                            starting,
                                        )
                                    });
                                RulesInteger::from(i64::from(intensity))
                            }
                            ObjectStatKind::ModesChosen => RulesInteger::from_usize(
                                self.characteristics
                                    .spell_chosen_mode_counts
                                    .get(&source_id)
                                    .copied()
                                    .unwrap_or(0),
                            ),
                            ObjectStatKind::HasNonKeywordAbilities => {
                                let evaluated = self.evaluated_characteristics().ok();
                                RulesInteger::from(i64::from(
                                    evaluated
                                        .as_ref()
                                        .and_then(|e| e.objects.get(&source_id))
                                        .is_some_and(crate::characteristics::ObjectCharacteristics::has_non_keyword_abilities),
                                ))
                            }
                            ObjectStatKind::WordsInName => {
                                let evaluated = self.evaluated_characteristics().ok();
                                RulesInteger::from_usize(
                                    evaluated
                                        .as_ref()
                                        .and_then(|e| e.objects.get(&source_id))
                                        .map_or(0, |o| crate::program::count_words_in_names(&o.current_names)),
                                )
                            }
                            ObjectStatKind::UniqueVowelsInName => {
                                let evaluated = self.evaluated_characteristics().ok();
                                RulesInteger::from_usize(
                                    evaluated
                                        .as_ref()
                                        .and_then(|e| e.objects.get(&source_id))
                                        .map_or(0, |o| crate::program::count_unique_vowels_in_names(&o.current_names)),
                                )
                            }
                            other @ (ObjectStatKind::LinesOfRulesText
                            | ObjectStatKind::LinesOfFlavorText
                            | ObjectStatKind::CapitalLettersInRulesText
                            | ObjectStatKind::PunctuationMarksInTextBox
                            | ObjectStatKind::MaxNumberInTextBox
                            | ObjectStatKind::RefersToAnyCounter
            | ObjectStatKind::ChecklistAllMarked
            | ObjectStatKind::TriggeredAbilityCount
                            | ObjectStatKind::HasHat
                            | ObjectStatKind::HeldAboveBattlefield
                            | ObjectStatKind::HandsTouchingCount
        | ObjectStatKind::DiceInStack
                            | ObjectStatKind::ArtCracksCovered
                            | ObjectStatKind::SignaturesCount
                            | ObjectStatKind::UntouchedItemsInArtCount
                            | ObjectStatKind::StoredDieResultsCount
            | ObjectStatKind::StoredDieResultAt(_)
                            | ObjectStatKind::BingoRowsCompleted
                            | ObjectStatKind::HasRarityMask(_)) => {
                                let meta = crate::characteristics::world_eval::printing_metadata_for(
                                    source_id,
                                    self.window.cards(),
                                    &self.programs,
                                );
                                crate::characteristics::world_eval::eval_printing_or_tabletop_stat(
                                    *other,
                                    source_id,
                                    meta,
                                    &self.characteristics,
                                )
                                .unwrap_or_else(|| 0.into())
                            }
                            ObjectStatKind::ChosenLetterCountInName(slot) => {
                                let letter = slot
                                    .and_then(|s| cursor.and_then(|c| c.env.int(s)))
                                    .or_else(|| {
                                        self.characteristics
                                            .object_state_track_ints
                                            .get(&(source_id, "chosen_letter".to_string()))
                                    })
                                    .and_then(RulesInteger::to_usize)
                                    .and_then(crate::program::decode_chosen_letter);
                                let evaluated = self.evaluated_characteristics().ok();
                                RulesInteger::from_usize(
                                    letter
                                        .zip(evaluated.as_ref().and_then(|e| e.objects.get(&source_id)))
                                        .map_or(0, |(ch, o)| {
                                            crate::program::count_letter_occurrences_in_names(
                                                &o.current_names,
                                                ch,
                                            )
                                        }),
                                )
                            }
                            ObjectStatKind::TimesAttackedThisTurn => RulesInteger::from(i64::from(
                                self.characteristics.times_attacked_this_turn(source_id),
                            )),
                            ObjectStatKind::EntryChosenNumber => RulesInteger::from(i64::from(
                                self.characteristics
                                    .entry_chosen_number(source_id)
                                    .unwrap_or(0),
                            )),
                            ObjectStatKind::ColoredManaSymbols => self
                                .copiable_program(source_id)
                                .map(Program::total_colored_mana_symbols)
                                .unwrap_or_else(|| 0.into()),
                            ObjectStatKind::ManaSymbolsOfColor(color) => self
                                .copiable_program(source_id)
                                .and_then(|prog| prog.colored_mana_symbols().remove(color))
                                .unwrap_or_else(|| 0.into()),
                            ObjectStatKind::TimesRegeneratedThisTurn => RulesInteger::from(
                                i64::from(self.characteristics.regenerated_this_turn(source_id)),
                            ),
                            _ => 0.into(),
                        }))
                }
                (ValueObjectRef::AttachedHost, stat) => {
                    let source_id =
                        resolve_ability_source().ok_or(EffectError::InconsistentProgram)?;
                    let resolving_trigger = self.window.resolving().and_then(|e| {
                        let StackPayload::Instructions(payload) = self.payloads.get(&e.id())?
                        else {
                            return None;
                        };
                        payload.bindings.trigger.as_ref()
                    });
                    let host_id = match self.attachment_host_for_ability(source_id) {
                        Some(TargetRef::Object(id)) => Some(id),
                        _ => resolving_trigger.and_then(|trig| {
                            trig.causes.members().iter().find_map(|m| match &m.related {
                                crate::occurrence::TriggerRelated::ZoneChange {
                                    before, ..
                                } => Some(before.object.id()),
                                _ => None,
                            })
                        }),
                    };
                    let Some(host_id) = host_id else {
                        return Ok(0.into());
                    };
                    if let Some(v) = self
                        .current_characteristics(host_id)?
                        .filter(|c| c.zone == ObjectZone::Battlefield)
                        && let Some(val) = self.read_live_object_stat(host_id, &v, *stat)
                    {
                        return Ok(val);
                    }
                    // LKI fallback when the attached host has already left the battlefield (CR 608.2h).
                    if let Some(trigger) = resolving_trigger {
                        let evaluated = self.evaluated_characteristics()?;
                        for member in trigger.causes.members() {
                            if let crate::occurrence::TriggerRelated::ZoneChange { before, .. } =
                                &member.related
                                && before.object.id() == host_id
                                && let Some(val) = self.read_appearance_stat(
                                    before,
                                    Some(host_id),
                                    None,
                                    *stat,
                                    &evaluated,
                                )
                            {
                                return Ok(val);
                            }
                        }
                    }
                    Ok(self
                        .current_characteristics(host_id)?
                        .and_then(|v| self.read_live_object_stat(host_id, &v, *stat))
                        .unwrap_or_else(|| 0.into()))
                }
                (ValueObjectRef::RevealedTop, stat) => {
                    let Some(id) = cursor
                        .or_else(|| self.resolution_cursor())
                        .and_then(|c| c.results.revealed_top_card)
                    else {
                        return Ok(0.into());
                    };
                    Ok(self
                        .current_characteristics(id)?
                        .and_then(|v| self.read_live_object_stat(id, &v, *stat))
                        .unwrap_or_else(|| 0.into()))
                }
                (ValueObjectRef::LastAmassedArmy, stat) => {
                    let Some(id) = cursor
                        .or_else(|| self.resolution_cursor())
                        .and_then(|c| c.results.last_amassed_army)
                    else {
                        return Ok(0.into());
                    };
                    Ok(self
                        .current_characteristics(id)?
                        .and_then(|v| self.read_live_object_stat(id, &v, *stat))
                        .unwrap_or_else(|| 0.into()))
                }
                (ValueObjectRef::LastMoved, stat) => {
                    let Some(cur) = cursor.or_else(|| self.resolution_cursor()) else {
                        return Ok(0.into());
                    };
                    let id = cur.results.last_moved_objects.first().copied();
                    let snap = cur.results.last_action_snapshots.first();
                    let lki = cur.results.last_action_lki.first();
                    let evaluated = self.evaluated_characteristics()?;
                    Ok(self
                        .read_object_or_lki_stat(id, snap, lki, *stat, false, &evaluated)
                        .unwrap_or_else(|| 0.into()))
                }
                (ValueObjectRef::LastDestroyed, stat) => {
                    let Some(cur) = cursor.or_else(|| self.resolution_cursor()) else {
                        return Ok(0.into());
                    };
                    let id = cur
                        .results
                        .destroyed_cards_to_graveyard
                        .first()
                        .copied()
                        .or_else(|| cur.results.last_moved_objects.first().copied());
                    let snap = cur
                        .results
                        .last_destroyed_lki
                        .first()
                        .or_else(|| cur.results.last_action_snapshots.first());
                    let lki = cur.results.last_action_lki.first();
                    let evaluated = self.evaluated_characteristics()?;
                    Ok(self
                        .read_object_or_lki_stat(id, snap, lki, *stat, true, &evaluated)
                        .unwrap_or_else(|| 0.into()))
                }
                (ValueObjectRef::BoundObject(slot), stat) => {
                    let Some(cur) = cursor.or_else(|| self.resolution_cursor()) else {
                        return Ok(0.into());
                    };
                    let id = cur.env.target_objects(*slot).into_iter().next();
                    let snap = cur.env.snapshots(*slot).first();
                    let evaluated = self.evaluated_characteristics()?;
                    Ok(self
                        .read_object_or_lki_stat(id, snap, None, *stat, false, &evaluated)
                        .unwrap_or_else(|| 0.into()))
                }
                (
                    ValueObjectRef::TriggerSubject | ValueObjectRef::TriggeringSpell,
                    ObjectStatKind::SharedColorsWithSourceChosen,
                ) => {
                    let binding = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let chosen_mask = self
                        .characteristics
                        .entry_chosen_color_mask(binding.source.object.id());
                    let Some(member) = binding.causes.members().first() else {
                        return Ok(0.into());
                    };
                    if let crate::occurrence::TriggerRelated::SpellCast(spell) = &member.related {
                        let shared = spell
                            .spell()
                            .colors
                            .iter()
                            .filter(|c| chosen_mask.contains(**c))
                            .count();
                        return Ok(RulesInteger::from_usize(shared));
                    }
                    if let crate::occurrence::TriggerRelated::ZoneChange { before, after } =
                        &member.related
                        && before.object.zone() == ObjectZone::Battlefield
                        && after.object.zone() != ObjectZone::Battlefield
                    {
                        let shared = before
                            .colors
                            .iter()
                            .filter(|c| chosen_mask.contains(**c))
                            .count();
                        return Ok(RulesInteger::from_usize(shared));
                    }
                    if let Some(id) = member.subject_object_id()
                        && let Some(v) = self.current_characteristics(id)?
                    {
                        let shared = v
                            .current_colors
                            .iter()
                            .filter(|c| chosen_mask.contains(**c))
                            .count();
                        return Ok(RulesInteger::from_usize(shared));
                    }
                    Ok(0.into())
                }
                (ValueObjectRef::TriggerSubject, stat) => {
                    let binding = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let Some(member) = binding.causes.members().first() else {
                        return Ok(0.into());
                    };
                    // CR 603.10a / CR 608.2h: when a leaves-the-battlefield / dies trigger
                    // inspects the triggering object's characteristics, use its last-known
                    // battlefield information (`before`) rather than the new object in its
                    // destination zone (e.g. graveyard printed power/toughness).
                    if let crate::occurrence::TriggerRelated::ZoneChange { before, after } =
                        &member.related
                        && before.object.zone() == ObjectZone::Battlefield
                        && after.object.zone() != ObjectZone::Battlefield
                    {
                        let evaluated = self.evaluated_characteristics()?;
                        if let Some(val) = self.read_appearance_stat(
                            before,
                            Some(after.object.id()),
                            None,
                            *stat,
                            &evaluated,
                        ) {
                            return Ok(val);
                        }
                        if matches!(
                            stat,
                            ObjectStatKind::Power
                                | ObjectStatKind::BasePower
                                | ObjectStatKind::Toughness
                                | ObjectStatKind::BaseToughness
                        ) {
                            return Ok(0.into());
                        }
                    }
                    let Some(id) = member.subject_object_id() else {
                        return Ok(0.into());
                    };
                    if let Some(v) = self.current_characteristics(id)?
                        && let Some(val) = self.read_live_object_stat(id, &v, *stat)
                    {
                        return Ok(val);
                    }
                    match stat {
                        ObjectStatKind::Power | ObjectStatKind::BasePower => {
                            if let Some(lki_pt) =
                                self.characteristics.last_known_battlefield_pt.get(&id)
                            {
                                Ok(lki_pt.power.clone())
                            } else if let crate::occurrence::TriggerRelated::ZoneChange {
                                before,
                                ..
                            } = &member.related
                            {
                                Ok(before
                                    .current_power_toughness
                                    .as_ref()
                                    .map_or_else(|| 0.into(), |pt| pt.power.clone()))
                            } else {
                                Ok(0.into())
                            }
                        }
                        ObjectStatKind::Toughness | ObjectStatKind::BaseToughness => {
                            if let Some(lki_pt) =
                                self.characteristics.last_known_battlefield_pt.get(&id)
                            {
                                Ok(lki_pt.toughness.clone())
                            } else if let crate::occurrence::TriggerRelated::ZoneChange {
                                before,
                                ..
                            } = &member.related
                            {
                                Ok(before
                                    .current_power_toughness
                                    .as_ref()
                                    .map_or_else(|| 0.into(), |pt| pt.toughness.clone()))
                            } else {
                                Ok(0.into())
                            }
                        }
                        ObjectStatKind::ManaValue => Ok(self
                            .permanent_mana_value(id)
                            .or_else(|| self.copiable_program(id).map(Program::mana_value))
                            .unwrap_or_else(|| 0.into())),
                        ObjectStatKind::Loyalty => {
                            Ok(self.counters_of_kind(id, CounterKind::Loyalty))
                        }
                        ObjectStatKind::ColorCount => {
                            if let crate::occurrence::TriggerRelated::SpellCast(spell) =
                                &member.related
                            {
                                Ok(RulesInteger::from_usize(spell.spell().colors.len()))
                            } else {
                                Ok(0.into())
                            }
                        }
                        ObjectStatKind::MutatedCount => Ok(RulesInteger::from_usize(
                            self.window.cards().get(id).map_or(0, |c| c.times_mutated()),
                        )),
                        ObjectStatKind::Intensity => {
                            let intensity = self.window.cards().get(id).map_or(0, |obj| {
                                let starting = self
                                    .copiable_program(id)
                                    .map_or(0, |p| p.starting_intensity);
                                self.characteristics
                                    .intensity_for(obj.origin(), id, starting)
                            });
                            Ok(RulesInteger::from(i64::from(intensity)))
                        }
                        ObjectStatKind::TimesAttackedThisTurn => Ok(RulesInteger::from(i64::from(
                            self.characteristics.times_attacked_this_turn(id),
                        ))),
                        ObjectStatKind::EntryChosenNumber => Ok(RulesInteger::from(i64::from(
                            self.characteristics.entry_chosen_number(id).unwrap_or(0),
                        ))),
                        ObjectStatKind::ColoredManaSymbols => Ok(self
                            .copiable_program(id)
                            .map(Program::total_colored_mana_symbols)
                            .unwrap_or_else(|| 0.into())),
                        ObjectStatKind::ManaSymbolsOfColor(color) => Ok(self
                            .copiable_program(id)
                            .and_then(|prog| prog.colored_mana_symbols().remove(color))
                            .unwrap_or_else(|| 0.into())),
                        ObjectStatKind::TimesRegeneratedThisTurn => Ok(RulesInteger::from(
                            i64::from(self.characteristics.regenerated_this_turn(id)),
                        )),
                        ObjectStatKind::ModesChosen => Ok(RulesInteger::from_usize(
                            self.characteristics
                                .spell_chosen_mode_counts
                                .get(&id)
                                .copied()
                                .unwrap_or(0),
                        )),
                        ObjectStatKind::HasNonKeywordAbilities => {
                            let evaluated = self.evaluated_characteristics()?;
                            Ok(RulesInteger::from(i64::from(
                                evaluated
                                    .objects
                                    .get(&id)
                                    .is_some_and(crate::characteristics::ObjectCharacteristics::has_non_keyword_abilities),
                            )))
                        }
                        ObjectStatKind::WordsInName => {
                            let evaluated = self.evaluated_characteristics()?;
                            Ok(RulesInteger::from_usize(
                                evaluated.objects.get(&id).map_or(0, |o| {
                                    crate::program::count_words_in_names(&o.current_names)
                                }),
                            ))
                        }
                        ObjectStatKind::UniqueVowelsInName => {
                            let evaluated = self.evaluated_characteristics()?;
                            Ok(RulesInteger::from_usize(
                                evaluated.objects.get(&id).map_or(0, |o| {
                                    crate::program::count_unique_vowels_in_names(&o.current_names)
                                }),
                            ))
                        }
                        other @ (ObjectStatKind::LinesOfRulesText
                        | ObjectStatKind::LinesOfFlavorText
                        | ObjectStatKind::CapitalLettersInRulesText
                        | ObjectStatKind::PunctuationMarksInTextBox
                        | ObjectStatKind::MaxNumberInTextBox
                        | ObjectStatKind::RefersToAnyCounter
                        | ObjectStatKind::ChecklistAllMarked
                        | ObjectStatKind::TriggeredAbilityCount
                        | ObjectStatKind::HasHat
                        | ObjectStatKind::HeldAboveBattlefield
                        | ObjectStatKind::HandsTouchingCount
                        | ObjectStatKind::DiceInStack
                        | ObjectStatKind::ArtCracksCovered
                        | ObjectStatKind::SignaturesCount
                        | ObjectStatKind::UntouchedItemsInArtCount
                        | ObjectStatKind::StoredDieResultsCount
                        | ObjectStatKind::StoredDieResultAt(_)
                        | ObjectStatKind::BingoRowsCompleted
                        | ObjectStatKind::HasRarityMask(_)) => {
                            let meta = crate::characteristics::world_eval::printing_metadata_for(
                                id,
                                self.window.cards(),
                                &self.programs,
                            );
                            Ok(
                                crate::characteristics::world_eval::eval_printing_or_tabletop_stat(
                                    *other,
                                    id,
                                    meta,
                                    &self.characteristics,
                                )
                                .unwrap_or_else(|| 0.into()),
                            )
                        }
                        ObjectStatKind::ChosenLetterCountInName(slot) => {
                            let letter = slot
                                .and_then(|s| {
                                    cursor
                                        .or_else(|| self.resolution_cursor())
                                        .and_then(|c| c.env.int(s))
                                })
                                .or_else(|| {
                                    cursor
                                        .and_then(|c| {
                                            self.window
                                                .entries()
                                                .iter()
                                                .find(|e| e.id() == c.entry)
                                                .and_then(|e| match e.kind() {
                                                    StackKind::CardSpell(obj) => Some(*obj),
                                                    StackKind::ActivatedAbility {
                                                        source, ..
                                                    }
                                                    | StackKind::TriggeredAbility {
                                                        source, ..
                                                    } => Some(source.id()),
                                                    _ => None,
                                                })
                                        })
                                        .and_then(|src_id| {
                                            self.characteristics
                                                .object_state_track_ints
                                                .get(&(src_id, "chosen_letter".to_string()))
                                        })
                                })
                                .and_then(RulesInteger::to_usize)
                                .and_then(crate::program::decode_chosen_letter);
                            let evaluated = self.evaluated_characteristics()?;
                            Ok(RulesInteger::from_usize(
                                letter.zip(evaluated.objects.get(&id)).map_or(0, |(ch, o)| {
                                    crate::program::count_letter_occurrences_in_names(
                                        &o.current_names,
                                        ch,
                                    )
                                }),
                            ))
                        }
                        ObjectStatKind::MarkedDamage => Ok(self
                            .battlefield_marked_damage(id)
                            .unwrap_or_else(|| 0.into())),
                        ObjectStatKind::TotalToxic
                        | ObjectStatKind::SharedCardTypesWithSourceExiled
                        | ObjectStatKind::SharedColorsWithSourceChosen
                        | ObjectStatKind::ExcessDamageDealtThisResolution => Ok(0.into()),
                    }
                }
                (ValueObjectRef::TriggerSource, stat) => {
                    let trigger = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let id = trigger.source.object.id();
                    if *stat == ObjectStatKind::ManaValue {
                        return Ok(self
                            .permanent_mana_value(id)
                            .or_else(|| self.copiable_program(id).map(Program::mana_value))
                            .unwrap_or_else(|| 0.into()));
                    }
                    if *stat == ObjectStatKind::Loyalty {
                        return Ok(self.counters_of_kind(id, CounterKind::Loyalty));
                    }
                    if *stat == ObjectStatKind::ColorCount {
                        return Ok(self.current_characteristics(id)?.map_or_else(
                            || 0.into(),
                            |v| RulesInteger::from_usize(v.current_colors.len()),
                        ));
                    }
                    if *stat == ObjectStatKind::MarkedDamage {
                        return Ok(self
                            .battlefield_marked_damage(id)
                            .unwrap_or_else(|| 0.into()));
                    }
                    let current = self.evaluated_characteristics()?;
                    let value = if let Some(live) = current
                        .get(id)
                        .filter(|o| o.zone == ObjectZone::Battlefield)
                    {
                        live.power_toughness.as_ref().map(|pt| {
                            if *stat == ObjectStatKind::Power {
                                &pt.derived.power
                            } else {
                                &pt.derived.toughness
                            }
                        })
                    } else {
                        self.departed_reflexive_sources
                            .get(&id)
                            .unwrap_or(&trigger.source)
                            .current_power_toughness
                            .as_ref()
                            .map(|pt| {
                                if *stat == ObjectStatKind::Power {
                                    &pt.power
                                } else {
                                    &pt.toughness
                                }
                            })
                    };
                    Ok(value.cloned().unwrap_or_else(|| 0.into()).max(0.into()))
                }
                (
                    ValueObjectRef::TargetObject,
                    ObjectStatKind::Power | ObjectStatKind::Toughness,
                ) => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let bound = match self.instruction_target(entry) {
                        Ok(bound) => bound,
                        Err(_) if entry.targets().targets().is_empty() => return Ok(0.into()),
                        Err(err) => return Err(err),
                    };
                    match bound.choice().target {
                        TargetRef::Object(id) => {
                            if let Some(stats) = self
                                .current_characteristics(id)?
                                .and_then(|value| value.power_toughness)
                            {
                                Ok(if *stat == ObjectStatKind::Power {
                                    stats.derived.power
                                } else {
                                    stats.derived.toughness
                                })
                            } else if let Some(lki) = cursor
                                .or_else(|| self.resolution_cursor())
                                .and_then(|c| c.results.target_lki.get(&id))
                            {
                                let raw = if *stat == ObjectStatKind::Power {
                                    lki.power.as_ref()
                                } else {
                                    lki.toughness.as_ref()
                                };
                                raw.cloned().ok_or(EffectError::InconsistentProgram)
                            } else {
                                Err(EffectError::InconsistentProgram)
                            }
                        }
                        TargetRef::Stack(sid) => {
                            // A counter instruction can remove the targeted creature spell
                            // before the next instruction reads its power or toughness.
                            // Prefer the captured counter LKI, then fall back to a live
                            // stack spell (e.g. an uncounterable spell still on the stack)
                            // or the countered card's characteristics / printed P/T.
                            let observed = cursor
                                .or_else(|| self.resolution_cursor())
                                .filter(|c| c.results.counter_target_entry == Some(sid))
                                .and_then(|c| c.results.counter_target_lki.as_deref());
                            if let Some(stats) = observed.and_then(|o| o.power_toughness.as_ref()) {
                                return Ok(if *stat == ObjectStatKind::Power {
                                    stats.derived.power.clone()
                                } else {
                                    stats.derived.toughness.clone()
                                });
                            }
                            let stack_card = self
                                .window
                                .entries()
                                .iter()
                                .chain(self.window.resolving())
                                .find(|e| e.id() == sid)
                                .and_then(|e| self.window.spell_object(e))
                                .or_else(|| {
                                    cursor.or_else(|| self.resolution_cursor()).and_then(|c| {
                                        (c.results.counter_target_entry == Some(sid))
                                            .then_some(c.results.counter_target_card)
                                            .flatten()
                                    })
                                });
                            if let Some(id) = stack_card {
                                if let Some(stats) = self
                                    .current_characteristics(id)?
                                    .and_then(|value| value.power_toughness)
                                {
                                    return Ok(if *stat == ObjectStatKind::Power {
                                        stats.derived.power
                                    } else {
                                        stats.derived.toughness
                                    });
                                }
                                if let Some(lki) = cursor
                                    .or_else(|| self.resolution_cursor())
                                    .and_then(|c| c.results.target_lki.get(&id))
                                    && let Some(raw) = if *stat == ObjectStatKind::Power {
                                        lki.power.as_ref()
                                    } else {
                                        lki.toughness.as_ref()
                                    }
                                {
                                    return Ok(raw.clone());
                                }
                                if let Some(pt) = self
                                    .copiable_program(id)
                                    .and_then(Program::permanent)
                                    .and_then(|perm| perm.printed_pt.as_ref())
                                {
                                    return Ok(if *stat == ObjectStatKind::Power {
                                        pt.power.baseline()
                                    } else {
                                        pt.toughness.baseline()
                                    });
                                }
                            }
                            Ok(0.into())
                        }
                        TargetRef::Player(_) => Err(EffectError::InconsistentProgram),
                    }
                }
                (ValueObjectRef::TargetObject, ObjectStatKind::MarkedDamage) => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let bound = match self.instruction_target(entry) {
                        Ok(bound) => bound,
                        Err(_) if entry.targets().targets().is_empty() => return Ok(0.into()),
                        Err(err) => return Err(err),
                    };
                    let TargetRef::Object(id) = bound.choice().target else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    Ok(self
                        .battlefield_marked_damage(id)
                        .unwrap_or_else(|| 0.into()))
                }
                (ValueObjectRef::TargetObject, ObjectStatKind::ManaValue) => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let bound = match self.instruction_target(entry) {
                        Ok(bound) => bound,
                        Err(_) if entry.targets().targets().is_empty() => return Ok(0.into()),
                        Err(err) => return Err(err),
                    };
                    match bound.choice().target {
                        TargetRef::Object(id) => self
                            .permanent_mana_value(id)
                            .or_else(|| self.copiable_program(id).map(Program::mana_value))
                            .or_else(|| {
                                cursor
                                    .or_else(|| self.resolution_cursor())
                                    .and_then(|c| c.results.target_lki.get(&id))
                                    .map(|lki| lki.mana_value.clone())
                            })
                            .ok_or(EffectError::InconsistentProgram),
                        TargetRef::Stack(sid) => self
                            .entry_spell_mana_value(sid)
                            .ok_or(EffectError::InconsistentProgram),
                        TargetRef::Player(_) => Err(EffectError::InconsistentProgram),
                    }
                }
                (ValueObjectRef::TargetObject, ObjectStatKind::Loyalty) => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let bound = match self.instruction_target(entry) {
                        Ok(bound) => bound,
                        Err(_) if entry.targets().targets().is_empty() => return Ok(0.into()),
                        Err(err) => return Err(err),
                    };
                    let TargetRef::Object(id) = bound.choice().target else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    Ok(self.counters_of_kind(id, CounterKind::Loyalty))
                }
                (ValueObjectRef::TargetObject, ObjectStatKind::ColorCount) => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let bound = match self.instruction_target(entry) {
                        Ok(bound) => bound,
                        Err(_) if entry.targets().targets().is_empty() => return Ok(0.into()),
                        Err(err) => return Err(err),
                    };
                    match bound.choice().target {
                        TargetRef::Object(id) => Ok(self.current_characteristics(id)?.map_or_else(
                            || 0.into(),
                            |v| RulesInteger::from_usize(v.current_colors.len()),
                        )),
                        TargetRef::Stack(sid) => {
                            let id = self
                                .window
                                .entries()
                                .iter()
                                .find(|e| e.id() == sid)
                                .and_then(|e| match e.kind() {
                                    StackKind::CardSpell(id) => Some(*id),
                                    _ => None,
                                })
                                .ok_or(EffectError::InconsistentProgram)?;
                            Ok(self.current_characteristics(id)?.map_or_else(
                                || 0.into(),
                                |v| RulesInteger::from_usize(v.current_colors.len()),
                            ))
                        }
                        TargetRef::Player(_) => Err(EffectError::InconsistentProgram),
                    }
                }
                (
                    ValueObjectRef::TargetObject,
                    ObjectStatKind::HasNonKeywordAbilities
                    | ObjectStatKind::WordsInName
                    | ObjectStatKind::UniqueVowelsInName
                    | ObjectStatKind::ChosenLetterCountInName(_)
                    | ObjectStatKind::LinesOfRulesText
                    | ObjectStatKind::LinesOfFlavorText
                    | ObjectStatKind::CapitalLettersInRulesText
                    | ObjectStatKind::PunctuationMarksInTextBox
                    | ObjectStatKind::MaxNumberInTextBox
                    | ObjectStatKind::RefersToAnyCounter
                    | ObjectStatKind::ChecklistAllMarked
                    | ObjectStatKind::TriggeredAbilityCount
                    | ObjectStatKind::HasHat
                    | ObjectStatKind::HeldAboveBattlefield
                    | ObjectStatKind::HandsTouchingCount
                    | ObjectStatKind::DiceInStack
                    | ObjectStatKind::ArtCracksCovered
                    | ObjectStatKind::SignaturesCount
                    | ObjectStatKind::UntouchedItemsInArtCount
                    | ObjectStatKind::StoredDieResultsCount
                    | ObjectStatKind::StoredDieResultAt(_)
                    | ObjectStatKind::BingoRowsCompleted
                    | ObjectStatKind::HasRarityMask(_),
                ) => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let bound = match self.instruction_target(entry) {
                        Ok(bound) => bound,
                        Err(_) if entry.targets().targets().is_empty() => return Ok(0.into()),
                        Err(err) => return Err(err),
                    };
                    let target_id = match bound.choice().target {
                        TargetRef::Object(id) => id,
                        TargetRef::Stack(sid) => self
                            .window
                            .entries()
                            .iter()
                            .find(|e| e.id() == sid)
                            .and_then(|e| match e.kind() {
                                StackKind::CardSpell(id) => Some(*id),
                                _ => None,
                            })
                            .ok_or(EffectError::InconsistentProgram)?,
                        TargetRef::Player(_) => return Err(EffectError::InconsistentProgram),
                    };
                    let evaluated = self.evaluated_characteristics()?;
                    let live = evaluated.objects.get(&target_id);
                    let lki = cursor
                        .or_else(|| self.resolution_cursor())
                        .and_then(|c| c.results.target_lki.get(&target_id));
                    let fallback_names = self
                        .window
                        .cards()
                        .get(target_id)
                        .and_then(GameObject::card_id)
                        .and_then(|cid| self.programs.get(&cid))
                        .map(|p| &p.names);
                    let names = live
                        .map(|o| &o.current_names)
                        .or_else(|| lki.and_then(|l| l.names.as_ref()))
                        .or(fallback_names);
                    match stat {
                        ObjectStatKind::HasNonKeywordAbilities => Ok(RulesInteger::from(i64::from(
                            live.map_or_else(
                                || lki.is_some_and(|l| l.has_non_keyword_abilities),
                                crate::characteristics::ObjectCharacteristics::has_non_keyword_abilities,
                            ),
                        ))),
                        ObjectStatKind::WordsInName => Ok(RulesInteger::from_usize(
                            names.map_or(0, crate::program::count_words_in_names),
                        )),
                        ObjectStatKind::UniqueVowelsInName => Ok(RulesInteger::from_usize(
                            names.map_or(0, crate::program::count_unique_vowels_in_names),
                        )),
                        ObjectStatKind::ChosenLetterCountInName(slot) => {
                            let letter = slot
                                .and_then(|s| {
                                    cursor
                                        .or_else(|| self.resolution_cursor())
                                        .and_then(|c| c.env.int(s))
                                })
                                .or_else(|| {
                                    let src_id = match entry.kind() {
                                        StackKind::CardSpell(obj) => Some(*obj),
                                        StackKind::ActivatedAbility { source, .. }
                                        | StackKind::TriggeredAbility { source, .. } => {
                                            Some(source.id())
                                        }
                                        _ => None,
                                    }?;
                                    self.characteristics
                                        .object_state_track_ints
                                        .get(&(src_id, "chosen_letter".to_string()))
                                })
                                .and_then(RulesInteger::to_usize)
                                .and_then(crate::program::decode_chosen_letter);
                            Ok(RulesInteger::from_usize(letter.zip(names).map_or(
                                0,
                                |(ch, n)| crate::program::count_letter_occurrences_in_names(n, ch),
                            )))
                        }
                        ObjectStatKind::TriggeredAbilityCount => Ok(RulesInteger::from_usize(
                            live.map_or(0, |o| o.printed_text.triggered.len()),
                        )),
                        other => {
                            let meta = crate::characteristics::world_eval::printing_metadata_for(
                                target_id,
                                self.window.cards(),
                                &self.programs,
                            );
                            crate::characteristics::world_eval::eval_printing_or_tabletop_stat(
                                *other,
                                target_id,
                                meta,
                                &self.characteristics,
                            )
                            .ok_or(EffectError::InconsistentProgram)
                        }
                    }
                }
                (
                    ValueObjectRef::DyingSource | ValueObjectRef::DyingCreature,
                    ObjectStatKind::Power | ObjectStatKind::Toughness,
                ) => {
                    let binding = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let [cause] = binding.causes.members() else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let crate::occurrence::TriggerRelated::ZoneChange { before, .. } =
                        &cause.related
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let raw = before.current_power_toughness.as_ref().map_or_else(
                        || 0.into(),
                        |pt| {
                            if *stat == ObjectStatKind::Power {
                                pt.power.clone()
                            } else {
                                pt.toughness.clone()
                            }
                        },
                    );
                    Ok(raw.max(0.into()))
                }
                (
                    ValueObjectRef::EnteringPermanent,
                    ObjectStatKind::Power
                    | ObjectStatKind::Toughness
                    | ObjectStatKind::ManaValue
                    | ObjectStatKind::ColorCount,
                ) => {
                    let binding = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let [cause] = binding.causes.members() else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let after = match &cause.related {
                        crate::occurrence::TriggerRelated::ZoneChange { after, .. }
                        | crate::occurrence::TriggerRelated::TokenCreated { after, .. } => after,
                        _ => return Err(EffectError::InconsistentProgram),
                    };
                    let id = after.object.id();
                    if *stat == ObjectStatKind::ManaValue {
                        return Ok(self
                            .permanent_mana_value(id)
                            .or_else(|| self.copiable_program(id).map(Program::mana_value))
                            .unwrap_or_else(|| 0.into()));
                    }
                    if *stat == ObjectStatKind::ColorCount {
                        return Ok(self.current_characteristics(id)?.map_or_else(
                            || 0.into(),
                            |v| RulesInteger::from_usize(v.current_colors.len()),
                        ));
                    }
                    if *stat == ObjectStatKind::MarkedDamage {
                        return Ok(self
                            .battlefield_marked_damage(id)
                            .unwrap_or_else(|| 0.into()));
                    }
                    let evaluated = self.evaluated_characteristics()?;
                    let raw = evaluated
                        .get(id)
                        .and_then(|o| o.power_toughness.as_ref())
                        .map(|pt| {
                            if *stat == ObjectStatKind::Power {
                                pt.derived.power.clone()
                            } else {
                                pt.derived.toughness.clone()
                            }
                        })
                        .or_else(|| {
                            after.current_power_toughness.as_ref().map(|pt| {
                                if *stat == ObjectStatKind::Power {
                                    pt.power.clone()
                                } else {
                                    pt.toughness.clone()
                                }
                            })
                        })
                        .unwrap_or_else(|| 0.into());
                    Ok(raw.max(0.into()))
                }
                (ValueObjectRef::DestructionTarget, ObjectStatKind::Toughness) => Ok(cursor
                    .and_then(|c| c.results.destruction_target_toughness.clone())
                    .unwrap_or_else(|| 0.into())
                    .max(0.into())),
                (
                    ValueObjectRef::LastSacrificedCreature,
                    ObjectStatKind::Power | ObjectStatKind::Toughness,
                ) => Ok(cursor
                    .and_then(|c| c.results.last_sacrificed_creature.as_ref())
                    .map_or_else(
                        || 0.into(),
                        |stats| {
                            let value = if *stat == ObjectStatKind::Power {
                                &stats.power
                            } else {
                                &stats.toughness
                            };
                            value.clone().max(0.into())
                        },
                    )),
                (
                    ValueObjectRef::SacrificedCreature,
                    ObjectStatKind::Power | ObjectStatKind::Toughness,
                ) => {
                    let entry = cursor.ok_or(EffectError::WrongResolutionFrame)?.entry;
                    let Some(StackPayload::Instructions(payload)) = self.payloads.get(&entry)
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let fallback_emerge = explicit_source
                        .or_else(|| {
                            self.window
                                .entries()
                                .iter()
                                .find(|e| e.id() == entry)
                                .and_then(|e| match e.kind() {
                                    StackKind::TriggeredAbility { source }
                                    | StackKind::ActivatedAbility { source } => Some(source.id()),
                                    StackKind::CardSpell(id) => Some(*id),
                                    _ => None,
                                })
                        })
                        .and_then(|src| self.characteristics.emerge_sacrificed_pt.get(&src));
                    let value = if *stat == ObjectStatKind::Power {
                        payload
                            .sacrificed_creature_power
                            .as_ref()
                            .or_else(|| fallback_emerge.map(|(p, _)| p))
                    } else {
                        payload
                            .sacrificed_creature_toughness
                            .as_ref()
                            .or_else(|| fallback_emerge.map(|(_, t)| t))
                    };
                    if let Some(v) = value {
                        Ok(v.clone().max(0.into()))
                    } else if let Some(lki) = payload.sacrificed_lki.as_deref() {
                        Ok(Self::read_lki_chars_stat(lki, *stat)
                            .unwrap_or_else(|| 0.into())
                            .max(0.into()))
                    } else {
                        Err(EffectError::InconsistentProgram)
                    }
                }
                (
                    ValueObjectRef::SacrificedPermanent | ValueObjectRef::SacrificedCreature,
                    stat,
                ) => {
                    let entry = cursor.ok_or(EffectError::WrongResolutionFrame)?.entry;
                    let Some(StackPayload::Instructions(payload)) = self.payloads.get(&entry)
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    if *stat == ObjectStatKind::ManaValue
                        && let Some(mv) = payload.sacrificed_permanent_mana_value.as_ref()
                    {
                        return Ok(mv.clone().max(0.into()));
                    }
                    if let Some(lki) = payload.sacrificed_lki.as_deref() {
                        let meta = crate::characteristics::world_eval::printing_metadata_for(
                            lki.object,
                            self.window.cards(),
                            &self.programs,
                        );
                        if let Some(val) =
                            crate::characteristics::world_eval::eval_printing_or_tabletop_stat(
                                *stat,
                                lki.object,
                                meta,
                                &self.characteristics,
                            )
                        {
                            return Ok(val);
                        }
                        if let Some(val) = Self::read_lki_chars_stat(lki, *stat) {
                            return Ok(val);
                        }
                    }
                    Err(EffectError::InconsistentProgram)
                }
                (ValueObjectRef::ReturnedCostObject, stat) => {
                    let snap = self
                        .window
                        .resolving()
                        .and_then(|e| e.cast_summary().returned_cost_lki.as_deref())
                        .or_else(|| {
                            explicit_source
                                .or_else(|| {
                                    self.window
                                        .resolving()
                                        .and_then(|e| self.entry_source_object(Some(e)))
                                })
                                .and_then(|sid| self.characteristics.cast_summaries.get(&sid))
                                .and_then(|s| s.returned_cost_lki.as_deref())
                        });
                    let Some(snap) = snap else {
                        return Ok(0.into());
                    };
                    let val = match stat {
                        ObjectStatKind::ManaValue => snap.mana_value.clone(),
                        ObjectStatKind::Power | ObjectStatKind::BasePower => {
                            snap.power.clone().unwrap_or_else(|| 0.into())
                        }
                        ObjectStatKind::Toughness | ObjectStatKind::BaseToughness => {
                            snap.toughness.clone().unwrap_or_else(|| 0.into())
                        }
                        ObjectStatKind::ColorCount => {
                            RulesInteger::from(i64::from(snap.colors.bits().count_ones()))
                        }
                        ObjectStatKind::Loyalty => snap
                            .counters
                            .get(&CounterKind::Loyalty)
                            .cloned()
                            .unwrap_or_else(|| 0.into()),
                        _ => 0.into(),
                    };
                    Ok(val)
                }
                (ValueObjectRef::ExiledCostCreature, ObjectStatKind::Power) => {
                    let entry = cursor.ok_or(EffectError::WrongResolutionFrame)?.entry;
                    let Some(StackPayload::Instructions(payload)) = self.payloads.get(&entry)
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let Some((_object, last_power)) = &payload.exiled_cost_creature else {
                        return Ok(0.into());
                    };
                    Ok(last_power.clone().max(0.into()))
                }
                (ValueObjectRef::ExiledCostCreature, ObjectStatKind::ManaValue) => {
                    let entry = cursor.ok_or(EffectError::WrongResolutionFrame)?.entry;
                    let Some(StackPayload::Instructions(payload)) = self.payloads.get(&entry)
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let Some((object, _)) = &payload.exiled_cost_creature else {
                        return Ok(0.into());
                    };
                    let mv = payload
                        .exiled_cost_mana_value
                        .clone()
                        .or_else(|| self.copiable_program(*object).map(Program::mana_value))
                        .unwrap_or_else(|| 0.into());
                    Ok(mv.max(0.into()))
                }
                (ValueObjectRef::RevealedCostCard, ObjectStatKind::Power) => {
                    let entry = cursor.ok_or(EffectError::WrongResolutionFrame)?.entry;
                    let Some(StackPayload::Instructions(payload)) = self.payloads.get(&entry)
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let Some(cost) = &payload.revealed_cost_card else {
                        return Ok(0.into());
                    };
                    let power = self
                        .current_characteristics(cost.object)?
                        .and_then(|card| card.power_toughness.map(|stats| stats.derived.power))
                        .unwrap_or_else(|| cost.last_power.clone());
                    Ok(power.max(0.into()))
                }
                (ValueObjectRef::RevealedCostCard, ObjectStatKind::ManaValue) => {
                    let entry = cursor.ok_or(EffectError::WrongResolutionFrame)?.entry;
                    let Some(StackPayload::Instructions(payload)) = self.payloads.get(&entry)
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let Some(cost) = &payload.revealed_cost_card else {
                        return Ok(0.into());
                    };
                    Ok(cost.mana_value.clone().max(0.into()))
                }
                (ValueObjectRef::DiscardedCostCard, stat) => {
                    let entry = cursor.ok_or(EffectError::WrongResolutionFrame)?.entry;
                    let Some(StackPayload::Instructions(payload)) = self.payloads.get(&entry)
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let Some((mana_value, lki)) = &payload.discarded_cost_card else {
                        return Ok(0.into());
                    };
                    let value = match stat {
                        ObjectStatKind::ManaValue => mana_value.clone(),
                        ObjectStatKind::Power => lki
                            .power_toughness
                            .as_ref()
                            .map(|stats| stats.derived.power.clone())
                            .unwrap_or_else(|| 0.into()),
                        ObjectStatKind::Toughness => lki
                            .power_toughness
                            .as_ref()
                            .map(|stats| stats.derived.toughness.clone())
                            .unwrap_or_else(|| 0.into()),
                        ObjectStatKind::BasePower => lki
                            .power_toughness
                            .as_ref()
                            .map(|stats| stats.base.power.clone())
                            .unwrap_or_else(|| 0.into()),
                        ObjectStatKind::BaseToughness => lki
                            .power_toughness
                            .as_ref()
                            .map(|stats| stats.base.toughness.clone())
                            .unwrap_or_else(|| 0.into()),
                        ObjectStatKind::ColorCount => {
                            RulesInteger::from_usize(lki.current_colors.len())
                        }
                        _ => 0.into(),
                    };
                    Ok(value.max(0.into()))
                }
                (ValueObjectRef::TriggeringSpell, ObjectStatKind::ManaValue) => {
                    let binding = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let [cause] = binding.causes.members() else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let crate::occurrence::TriggerRelated::SpellCast(spell) = &cause.related else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    Ok(spell.mana_value().clone())
                }
                (ValueObjectRef::TriggeringSpell, ObjectStatKind::ColorCount) => {
                    let binding = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let [cause] = binding.causes.members() else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let crate::occurrence::TriggerRelated::SpellCast(spell) = &cause.related else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    Ok(RulesInteger::from_usize(spell.spell().colors.len()))
                }
                (
                    ValueObjectRef::TriggeringSpell,
                    ObjectStatKind::WordsInName
                    | ObjectStatKind::UniqueVowelsInName
                    | ObjectStatKind::ChosenLetterCountInName(_)
                    | ObjectStatKind::LinesOfRulesText
                    | ObjectStatKind::LinesOfFlavorText
                    | ObjectStatKind::CapitalLettersInRulesText
                    | ObjectStatKind::PunctuationMarksInTextBox
                    | ObjectStatKind::MaxNumberInTextBox
                    | ObjectStatKind::RefersToAnyCounter
                    | ObjectStatKind::ChecklistAllMarked
                    | ObjectStatKind::TriggeredAbilityCount
                    | ObjectStatKind::HasHat
                    | ObjectStatKind::HeldAboveBattlefield
                    | ObjectStatKind::HandsTouchingCount
                    | ObjectStatKind::DiceInStack
                    | ObjectStatKind::ArtCracksCovered
                    | ObjectStatKind::SignaturesCount
                    | ObjectStatKind::UntouchedItemsInArtCount
                    | ObjectStatKind::StoredDieResultsCount
                    | ObjectStatKind::StoredDieResultAt(_)
                    | ObjectStatKind::BingoRowsCompleted
                    | ObjectStatKind::HasRarityMask(_),
                ) => {
                    let binding = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let [cause] = binding.causes.members() else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let crate::occurrence::TriggerRelated::SpellCast(spell) = &cause.related else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let names = &spell.spell().current_names;
                    match stat {
                        ObjectStatKind::WordsInName => Ok(RulesInteger::from_usize(
                            crate::program::count_words_in_names(names),
                        )),
                        ObjectStatKind::UniqueVowelsInName => Ok(RulesInteger::from_usize(
                            crate::program::count_unique_vowels_in_names(names),
                        )),
                        ObjectStatKind::ChosenLetterCountInName(slot) => {
                            let letter = slot
                                .and_then(|s| {
                                    cursor
                                        .or_else(|| self.resolution_cursor())
                                        .and_then(|c| c.env.int(s))
                                })
                                .or_else(|| {
                                    self.characteristics.object_state_track_ints.get(&(
                                        binding.source.object.id(),
                                        "chosen_letter".to_string(),
                                    ))
                                })
                                .and_then(RulesInteger::to_usize)
                                .and_then(crate::program::decode_chosen_letter);
                            Ok(RulesInteger::from_usize(letter.map_or(0, |ch| {
                                crate::program::count_letter_occurrences_in_names(names, ch)
                            })))
                        }
                        other => {
                            let spell_id = spell.spell().object.id();
                            let meta = crate::characteristics::world_eval::printing_metadata_for(
                                spell_id,
                                self.window.cards(),
                                &self.programs,
                            );
                            crate::characteristics::world_eval::eval_printing_or_tabletop_stat(
                                *other,
                                spell_id,
                                meta,
                                &self.characteristics,
                            )
                            .ok_or(EffectError::InconsistentProgram)
                        }
                    }
                }
                (ValueObjectRef::FinalSaga, ObjectStatKind::ManaValue) => {
                    let binding = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let [cause] = binding.causes.members() else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let crate::occurrence::TriggerRelated::FinalSagaChapter { mana_value, .. } =
                        &cause.related
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    Ok(mana_value.clone())
                }
                _ => Err(EffectError::InconsistentProgram),
            },
            ValueExpr::CounterCount { subject, kind } => match subject {
                CounterSubjectRef::GrantingSource => {
                    let granting_id = explicit_entry
                        .or_else(|| self.window.resolving())
                        .map(|entry| entry.id())
                        .and_then(|eid| self.payloads.get(&eid))
                        .and_then(|payload| match payload {
                            StackPayload::Instructions(p) => p.activated_ability.as_ref(),
                            _ => None,
                        })
                        .and_then(crate::characteristics::ActivationOriginPath::granting_object)
                        .or(explicit_source)
                        .or_else(|| {
                            self.entry_source_object(
                                explicit_entry.or_else(|| self.window.resolving()),
                            )
                        });
                    if let Some(id) = granting_id {
                        if self.window.cards().get(id).is_some() {
                            return Ok(match kind {
                                Some(k) => self.counters_of_kind(id, *k),
                                None => self.characteristics.total_permanent_counters(id),
                            });
                        }
                        if let Some(app) = self.departed_reflexive_sources.get(&id) {
                            return Ok(match kind {
                                Some(CounterKind::PlusOne) => app
                                    .battlefield_counters
                                    .as_ref()
                                    .map_or_else(|| 0.into(), |c| c.plus_one.clone()),
                                Some(other) => app
                                    .battlefield_all_counters
                                    .as_ref()
                                    .and_then(|map| map.get(other))
                                    .cloned()
                                    .unwrap_or_else(|| 0.into()),
                                None => app
                                    .battlefield_total_counters
                                    .clone()
                                    .unwrap_or_else(|| 0.into()),
                            });
                        }
                    }
                    Ok(0.into())
                }
                CounterSubjectRef::AbilitySource => {
                    if let Some(source_id) = explicit_source {
                        if self.window.cards().get(source_id).is_some() {
                            return Ok(match kind {
                                Some(k) => self.counters_of_kind(source_id, *k),
                                None => self.characteristics.total_permanent_counters(source_id),
                            });
                        }
                        if let Some(app) = self.departed_reflexive_sources.get(&source_id) {
                            return Ok(match kind {
                                Some(CounterKind::PlusOne) => app
                                    .battlefield_counters
                                    .as_ref()
                                    .map_or_else(|| 0.into(), |c| c.plus_one.clone()),
                                Some(other) => app
                                    .battlefield_all_counters
                                    .as_ref()
                                    .and_then(|map| map.get(other))
                                    .cloned()
                                    .unwrap_or_else(|| 0.into()),
                                None => app
                                    .battlefield_total_counters
                                    .clone()
                                    .unwrap_or_else(|| 0.into()),
                            });
                        }
                        if let Some(res_entry) = explicit_entry.or_else(|| self.window.resolving())
                            && self.entry_source_object(Some(res_entry)) == Some(source_id)
                        {
                            return self.source_counter_value_at_resolution(res_entry, *kind);
                        }
                        return Ok(match kind {
                            Some(k) => self.counters_of_kind(source_id, *k),
                            None => self.characteristics.total_permanent_counters(source_id),
                        });
                    }
                    let entry = explicit_entry
                        .or_else(|| self.window.resolving())
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    self.source_counter_value_at_resolution(entry, *kind)
                }
                CounterSubjectRef::TargetObject => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let TargetRef::Object(id) = self.instruction_target(entry)?.choice().target
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let on_battlefield = self
                        .evaluated_characteristics()?
                        .get(id)
                        .is_some_and(|object| object.zone == ObjectZone::Battlefield);
                    if !on_battlefield
                        && let Some(snap) = cursor.and_then(|c| {
                            c.results.last_destroyed_lki.iter().find(|s| s.object == id)
                        })
                    {
                        return Ok(match kind {
                            Some(k) => snap.counters.get(k).cloned().unwrap_or_else(|| 0.into()),
                            None => snap
                                .counters
                                .values()
                                .fold(RulesInteger::from(0), |acc, v| acc.plus(v)),
                        });
                    }
                    Ok(match kind {
                        Some(k) => self.counters_of_kind(id, *k),
                        None => self.characteristics.total_permanent_counters(id),
                    })
                }
                CounterSubjectRef::TriggerSource => {
                    let trigger = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let id = trigger.source.object.id();
                    if self
                        .evaluated_characteristics()?
                        .get(id)
                        .is_some_and(|object| object.zone == ObjectZone::Battlefield)
                    {
                        return Ok(match kind {
                            Some(k) => self.counters_of_kind(id, *k),
                            None => self.characteristics.total_permanent_counters(id),
                        });
                    }
                    let appearance = self
                        .departed_reflexive_sources
                        .get(&id)
                        .unwrap_or(&trigger.source);
                    Ok(match kind {
                        Some(CounterKind::PlusOne) => appearance
                            .battlefield_counters
                            .as_ref()
                            .map_or_else(|| 0.into(), |c| c.plus_one.clone()),
                        Some(other) => appearance
                            .battlefield_all_counters
                            .as_ref()
                            .and_then(|map| map.get(other))
                            .cloned()
                            .unwrap_or_else(|| 0.into()),
                        None => appearance
                            .battlefield_total_counters
                            .clone()
                            .unwrap_or_else(|| 0.into()),
                    })
                }
                CounterSubjectRef::DyingSource => {
                    let binding = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    match binding.causes.members() {
                        [member] => match &member.related {
                            crate::occurrence::TriggerRelated::ZoneChange { before, .. }
                                if before.object.id() == binding.source.object.id() =>
                            {
                                Ok(match kind {
                                    None => before
                                        .battlefield_total_counters
                                        .clone()
                                        .unwrap_or_else(|| 0.into()),
                                    Some(CounterKind::PlusOne) => before
                                        .battlefield_counters
                                        .as_ref()
                                        .map_or_else(|| 0.into(), |c| c.plus_one.clone()),
                                    Some(other) => before
                                        .battlefield_all_counters
                                        .as_ref()
                                        .and_then(|map| map.get(other))
                                        .cloned()
                                        .unwrap_or_else(|| 0.into()),
                                })
                            }
                            _ => Err(EffectError::InconsistentProgram),
                        },
                        _ => Err(EffectError::InconsistentProgram),
                    }
                }
                CounterSubjectRef::AttachedHost => {
                    let source_id =
                        resolve_ability_source().ok_or(EffectError::InconsistentProgram)?;
                    let Some(TargetRef::Object(host_id)) =
                        self.attachment_host_for_ability(source_id)
                    else {
                        return Ok(0.into());
                    };
                    Ok(match kind {
                        Some(k) => self.counters_of_kind(host_id, *k),
                        None => self.characteristics.total_permanent_counters(host_id),
                    })
                }
                CounterSubjectRef::TriggerSubject => {
                    let binding = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let Some(member) = binding.causes.members().first() else {
                        return Ok(0.into());
                    };
                    let Some(id) = member.subject_object_id() else {
                        return Ok(0.into());
                    };
                    let on_battlefield = self
                        .evaluated_characteristics()?
                        .get(id)
                        .is_some_and(|object| object.zone == ObjectZone::Battlefield);
                    if !on_battlefield
                        && let crate::occurrence::TriggerRelated::ZoneChange { before, .. } =
                            &member.related
                        && before.object.zone() == ObjectZone::Battlefield
                    {
                        return Ok(match kind {
                            Some(CounterKind::PlusOne) => before
                                .battlefield_counters
                                .as_ref()
                                .map_or_else(|| 0.into(), |c| c.plus_one.clone()),
                            Some(other) => before
                                .battlefield_all_counters
                                .as_ref()
                                .and_then(|map| map.get(other))
                                .cloned()
                                .unwrap_or_else(|| 0.into()),
                            None => before
                                .battlefield_total_counters
                                .clone()
                                .unwrap_or_else(|| 0.into()),
                        });
                    }
                    Ok(match kind {
                        Some(k) => self.counters_of_kind(id, *k),
                        None => self.characteristics.total_permanent_counters(id),
                    })
                }
                CounterSubjectRef::ControllerExperience => Ok(self.experience_counters(controller)),
                CounterSubjectRef::ControllerEnergy => {
                    Ok(self.player_counters_of_kind(controller, CounterKind::Energy))
                }
                CounterSubjectRef::ControllerPoison => Ok(self.poison_counters(controller)),
                CounterSubjectRef::PlayerCounter(role, counter_kind) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    Ok(self.player_counters_of_kind(seat, *counter_kind))
                }
            },
            ValueExpr::AttachedCount(kind) => match kind {
                AttachedCountKind::EquipmentOnSource
                | AttachedCountKind::AurasAndEquipmentOnSource => {
                    let both = matches!(kind, AttachedCountKind::AurasAndEquipmentOnSource);
                    let binding = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let source = binding.source.object.id();
                    let current = self.evaluated_characteristics()?;
                    if current
                        .get(source)
                        .is_some_and(|p| p.zone == ObjectZone::Battlefield)
                    {
                        Ok(if both {
                            current.auras_and_equipment_attached_to(source)
                        } else {
                            current.equipment_attached_to(source)
                        })
                    } else {
                        Ok(self.departed_damage_sources.get(&source).map_or_else(
                            || 0.into(),
                            |p| {
                                if both {
                                    p.attached_auras_and_equipment.clone()
                                } else {
                                    p.attached_equipment.clone()
                                }
                            },
                        ))
                    }
                }
                AttachedCountKind::CursesOnRelatedPlayer => {
                    let player = self.resolving_player_at(
                        crate::program::ResolvingPlayer::UniqueRelatedPlayer,
                        cursor,
                    )?;
                    let world = self.evaluated_characteristics()?;
                    let count = world
                        .objects
                        .values()
                        .filter(|object| {
                            object.zone == ObjectZone::Battlefield
                                && object.attached_to == Some(TargetRef::Player(player))
                                && object
                                    .current_enchantment_subtypes
                                    .contains(&crate::program::EnchantmentSubtype::Curse)
                        })
                        .count();
                    Ok(RulesInteger::from_usize(count))
                }
                AttachedCountKind::MatchingOnHost {
                    host,
                    filter,
                    exclude_source,
                } => {
                    let source_id = resolve_ability_source();
                    let host_id = match host {
                        ValueObjectRef::AbilitySource => source_id,
                        ValueObjectRef::AttachedHost => {
                            source_id.and_then(|sid| match self.attachment_host_for_ability(sid) {
                                Some(TargetRef::Object(hid)) => Some(hid),
                                _ => None,
                            })
                        }
                        ValueObjectRef::TriggerSubject => cursor
                            .and_then(|c| self.execution_bindings(c.entry))
                            .and_then(|b| b.trigger.as_ref())
                            .and_then(|t| t.causes.members().first())
                            .and_then(|m| m.subject_object_id()),
                        _ => None,
                    };
                    let Some(hid) = host_id else {
                        return Ok(0.into());
                    };
                    let world = self.evaluated_characteristics()?;
                    let mut count = 0usize;
                    for (&oid, object) in &world.objects {
                        if object.zone == ObjectZone::Battlefield
                            && object.attached_to == Some(TargetRef::Object(hid))
                            && (!*exclude_source || Some(oid) != source_id)
                            && self.matches_object_filter(
                                **filter,
                                object,
                                controller,
                                source_id,
                                &BTreeSet::new(),
                                &world,
                            )
                        {
                            count += 1;
                        }
                    }
                    Ok(RulesInteger::from_usize(count))
                }
            },
            ValueExpr::PlayerStat(stat) => match stat {
                PlayerStatExpr::ControllerLife => self
                    .life
                    .get(controller)
                    .cloned()
                    .ok_or(EffectError::InconsistentProgram),
                PlayerStatExpr::PlayerLife(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    self.life
                        .get(seat)
                        .cloned()
                        .ok_or(EffectError::InconsistentProgram)
                }
                PlayerStatExpr::CrimesCommittedThisTurn(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    Ok(i64::from(
                        self.characteristics
                            .crimes_committed_this_turn
                            .get(&seat)
                            .copied()
                            .unwrap_or(0),
                    )
                    .into())
                }
                PlayerStatExpr::LandsCanProduceColor { player, color } => {
                    let seat = if *player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*player, cursor)?
                    };
                    let mut players = BTreeSet::new();
                    players.insert(seat);
                    let mana_type = match color {
                        crate::characteristics::Color::White => ManaType::White,
                        crate::characteristics::Color::Blue => ManaType::Blue,
                        crate::characteristics::Color::Black => ManaType::Black,
                        crate::characteristics::Color::Red => ManaType::Red,
                        crate::characteristics::Color::Green => ManaType::Green,
                    };
                    let producible = self.land_colors_for_players(&players)?;
                    Ok(i64::from(producible.contains(&mana_type)).into())
                }
                PlayerStatExpr::PlayerSpeed(players) => {
                    let seats: Vec<SeatId> = match *players {
                        crate::program::AffectedPlayers::BoundSlot(slot) => cursor
                            .map(|c| c.env.players(slot).to_vec())
                            .unwrap_or_default(),
                        crate::program::AffectedPlayers::One(role) => {
                            let seat = if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            };
                            vec![seat]
                        }
                        crate::program::AffectedPlayers::EachPlayer => {
                            self.window.participants().to_vec()
                        }
                        crate::program::AffectedPlayers::EachOtherPlayer => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| p != controller)
                            .collect(),
                        crate::program::AffectedPlayers::YourTeam => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| {
                                crate::variants::are_teammates(self.seat_teams(), controller, p)
                            })
                            .collect(),
                        crate::program::AffectedPlayers::StonedPlayers => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| self.is_player_stoned(p))
                            .collect(),
                        crate::program::AffectedPlayers::EachOpponent => {
                            self.opponents_of(controller)?
                        }
                        crate::program::AffectedPlayers::OpponentsOf(role) => {
                            let base = if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            };
                            self.opponents_of(base)?
                        }
                        crate::program::AffectedPlayers::EachPlayerExcept(role) => {
                            let base = if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            };
                            self.window
                                .participants()
                                .iter()
                                .copied()
                                .filter(|&p| p != base)
                                .collect()
                        }
                    };
                    let max_speed = seats
                        .into_iter()
                        .map(|seat| self.characteristics.speed.get(&seat).copied().unwrap_or(0))
                        .max()
                        .unwrap_or(0);
                    Ok(i64::from(max_speed).into())
                }
                PlayerStatExpr::PlayerHandSize(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    Ok(RulesInteger::from_usize(
                        self.window
                            .cards()
                            .iter()
                            .filter(|o| o.zone() == ObjectZone::Hand(seat))
                            .count(),
                    ))
                }
                PlayerStatExpr::PlayerLibrarySize(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    Ok(RulesInteger::from_usize(
                        self.window.cards().library(seat).len(),
                    ))
                }
                PlayerStatExpr::PlayerGraveyardSize(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    Ok(RulesInteger::from_usize(
                        self.window
                            .cards()
                            .iter()
                            .filter(|o| o.zone() == ObjectZone::Graveyard(seat))
                            .count(),
                    ))
                }
                PlayerStatExpr::ControllerLifeAboveStarting => {
                    let starting = self
                        .life
                        .starting_total(controller)
                        .ok_or(EffectError::InvalidResolvingPlayer)?;
                    let current = self
                        .life
                        .get(controller)
                        .ok_or(EffectError::InvalidResolvingPlayer)?;
                    Ok(current.minus(starting))
                }
                PlayerStatExpr::PlayerCardsDrawnThisTurn(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    Ok(self
                        .cards_drawn_this_turn
                        .get(&seat)
                        .cloned()
                        .unwrap_or_else(|| 0.into()))
                }
                PlayerStatExpr::CommanderCastCount(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    Ok(self
                        .characteristics
                        .commander_casts_by_seat
                        .get(&seat)
                        .cloned()
                        .unwrap_or_else(|| 0.into()))
                }
                PlayerStatExpr::PlayerIsActivePlayer(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    Ok(i64::from(self.is_active_seat(seat)).into())
                }
                PlayerStatExpr::LastCoinFlipOutcome(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    let val = cursor
                        .and_then(|c| c.results.last_coin_flip_by_player.get(&seat).copied())
                        .map_or(-1_i64, i64::from);
                    Ok(val.into())
                }
                PlayerStatExpr::DiscardedSharedCardTypeWithController(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    let shared = cursor.is_some_and(|c| {
                        let Some(ctrl_types) = c.results.discarded_types_by_player.get(&controller)
                        else {
                            return false;
                        };
                        let Some(seat_types) = c.results.discarded_types_by_player.get(&seat)
                        else {
                            return false;
                        };
                        seat_types.iter().any(|t| ctrl_types.contains(t))
                    });
                    Ok(i64::from(shared).into())
                }
                PlayerStatExpr::AttackedBySourceLastCombat(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    let source_id = self
                        .window
                        .resolving()
                        .and_then(|entry| match entry.kind() {
                            crate::stack_window::StackKind::CardSpell(id) => Some(*id),
                            crate::stack_window::StackKind::ActivatedAbility { source }
                            | crate::stack_window::StackKind::TriggeredAbility { source } => {
                                Some(source.id())
                            }
                            crate::stack_window::StackKind::Speed
                            | crate::stack_window::StackKind::Monarch
                            | crate::stack_window::StackKind::DelayedCopy { .. }
                            | crate::stack_window::StackKind::Emblem { .. }
                            | crate::stack_window::StackKind::SpellCopy { .. } => None,
                        });
                    let attacked = source_id.is_some_and(|src| {
                        self.characteristics
                            .last_combat_attacked_player_by_controller
                            .get(&controller)
                            .and_then(|map| map.get(&src))
                            == Some(&seat)
                    });
                    Ok(i64::from(attacked).into())
                }
                PlayerStatExpr::StartingLife(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    self.life
                        .starting_total(seat)
                        .cloned()
                        .ok_or(EffectError::InvalidResolvingPlayer)
                }
                PlayerStatExpr::TrackedStat(role, stat) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    let evaluated_names = matches!(
                        stat,
                        crate::program::TrackedPlayerStat::SpellsCastWithSourceNameThisGame
                    )
                    .then(|| {
                        let src = resolve_ability_source()?;
                        let eval = self.evaluated_characteristics().ok()?;
                        eval.get(src).map(|o| o.current_names.clone())
                    })
                    .flatten();
                    Ok(
                        crate::characteristics::world_eval::eval_tracked_player_stat(
                            &self.characteristics,
                            self.window.cards(),
                            self.window.participants(),
                            controller,
                            seat,
                            evaluated_names.as_ref(),
                            *stat,
                            Some(&self.mana),
                        ),
                    )
                }
                PlayerStatExpr::CreaturesDiedThisTurn => Ok(self.creatures_died_this_turn.clone()),
                PlayerStatExpr::LandsEnteredThisTurn(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    Ok(i64::from(
                        self.characteristics
                            .lands_entered_this_turn
                            .get(&seat)
                            .copied()
                            .unwrap_or(0),
                    )
                    .into())
                }
                PlayerStatExpr::OtherSpellsCastThisTurn => {
                    let total = self
                        .characteristics
                        .spells_cast_this_turn
                        .get(&controller)
                        .copied()
                        .unwrap_or(0);
                    let self_on_stack = u16::from(self.window.resolving().is_some_and(|entry| {
                        entry.controller() == controller
                            && matches!(entry.kind(), StackKind::CardSpell(_))
                    }));
                    Ok(i64::from(total.saturating_sub(self_on_stack)).into())
                }
                PlayerStatExpr::SpellsCastMatchingThisTurn {
                    players,
                    filter,
                    from_zone,
                }
                | PlayerStatExpr::SpellsCastBeforeTriggerMatchingThisTurn {
                    players,
                    filter,
                    from_zone,
                } => {
                    let before_trigger_obj = if matches!(
                        stat,
                        PlayerStatExpr::SpellsCastBeforeTriggerMatchingThisTurn { .. }
                    ) {
                        cursor
                            .and_then(|c| self.execution_bindings(c.entry))
                            .and_then(|b| b.trigger.as_ref())
                            .and_then(|t| t.causes.members().first())
                            .and_then(|m| match &m.related {
                                crate::occurrence::TriggerRelated::SpellCast(cast) => {
                                    Some(cast.spell().object.id())
                                }
                                _ => None,
                            })
                    } else {
                        None
                    };
                    let seats = match *players {
                        crate::program::AffectedPlayers::BoundSlot(slot) => cursor
                            .map(|c| c.env.players(slot).to_vec())
                            .unwrap_or_default(),
                        crate::program::AffectedPlayers::One(role) => {
                            vec![if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            }]
                        }
                        crate::program::AffectedPlayers::EachPlayer => {
                            self.window.participants().to_vec()
                        }
                        crate::program::AffectedPlayers::EachOtherPlayer => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| p != controller)
                            .collect(),
                        crate::program::AffectedPlayers::YourTeam => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| {
                                crate::variants::are_teammates(self.seat_teams(), controller, p)
                            })
                            .collect(),
                        crate::program::AffectedPlayers::StonedPlayers => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| self.is_player_stoned(p))
                            .collect(),
                        crate::program::AffectedPlayers::EachOpponent => {
                            self.opponents_of(controller)?
                        }
                        crate::program::AffectedPlayers::OpponentsOf(role) => {
                            let base = if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            };
                            self.opponents_of(base)?
                        }
                        crate::program::AffectedPlayers::EachPlayerExcept(role) => {
                            let base = if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            };
                            self.window
                                .participants()
                                .iter()
                                .copied()
                                .filter(|&p| p != base)
                                .collect()
                        }
                    };
                    let before_trigger_seq = before_trigger_obj.and_then(|trig_obj| {
                        self.characteristics
                            .cast_spells_this_turn
                            .values()
                            .flatten()
                            .find(|rec| rec.object == trig_obj)
                            .map(|rec| rec.cast_seq)
                    });
                    let mut count = 0usize;
                    for seat in seats {
                        if let Some(records) = self.characteristics.cast_spells_this_turn.get(&seat)
                        {
                            count += records
                                .iter()
                                .filter(|rec| {
                                    before_trigger_seq.is_none_or(|seq| rec.cast_seq < seq)
                                })
                                .filter(|rec| {
                                    matches_cast_spell_record(
                                        **filter,
                                        rec,
                                        *from_zone,
                                        resolve_ability_source(),
                                    )
                                })
                                .count();
                        }
                    }
                    Ok(RulesInteger::from_usize(count))
                }
                PlayerStatExpr::ActivatedGraveyardAbilityThisTurn(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    Ok(i64::from(
                        self.characteristics
                            .activated_graveyard_ability_this_turn
                            .contains(&seat),
                    )
                    .into())
                }
                PlayerStatExpr::PlayerLifeLostLastTurn(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    Ok(self
                        .characteristics
                        .life_lost_last_turn
                        .get(&seat)
                        .cloned()
                        .unwrap_or_else(|| 0.into()))
                }
                PlayerStatExpr::CardsDrawnLastTurn(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    Ok(i64::from(
                        self.characteristics
                            .cards_drawn_last_turn
                            .get(&seat)
                            .copied()
                            .unwrap_or(0),
                    )
                    .into())
                }
                PlayerStatExpr::CastSpellSinceControllerLastTurnEnded(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    let cast = self
                        .characteristics
                        .spells_cast_since_last_turn_ended
                        .get(&controller)
                        .is_some_and(|casters| casters.contains(&seat));
                    Ok(i64::from(cast).into())
                }
                PlayerStatExpr::AnyOpponentCastSpellSinceControllerLastTurnEnded => {
                    let teams = self.seat_teams();
                    let cast = self
                        .characteristics
                        .spells_cast_since_last_turn_ended
                        .get(&controller)
                        .is_some_and(|casters| {
                            self.window.participants().iter().any(|&p| {
                                p != controller
                                    && !crate::variants::are_teammates(teams, controller, p)
                                    && casters.contains(&p)
                            })
                        });
                    Ok(i64::from(cast).into())
                }
                PlayerStatExpr::OpponentMinLife => {
                    let teams = self.seat_teams();
                    let min_life = self
                        .window
                        .participants()
                        .iter()
                        .copied()
                        .filter(|&p| {
                            p != controller && !crate::variants::are_teammates(teams, controller, p)
                        })
                        .filter_map(|p| self.life.get(p))
                        .min()
                        .cloned()
                        .unwrap_or_else(|| 0.into());
                    Ok(min_life)
                }
                PlayerStatExpr::PlaneswalkedToSourceThisTurn(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    let walked = resolve_ability_source().is_some_and(|source_id| {
                        self.characteristics
                            .planeswalked_to_this_turn
                            .contains(&(seat, source_id))
                    });
                    Ok(i64::from(walked).into())
                }
                PlayerStatExpr::GraveyardArrivalsMatchingThisTurn {
                    filter,
                    from_battlefield_only,
                    controller: ctrl_role,
                } => {
                    let req_ctrl = match ctrl_role {
                        None => None,
                        Some(role) => {
                            Some(if *role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(*role, cursor)?
                            })
                        }
                    };
                    let opp_vec = self.opponents_of(controller)?;
                    let count = self
                        .characteristics
                        .cards_put_into_graveyard_this_turn
                        .iter()
                        .filter(|rec| {
                            (!*from_battlefield_only || rec.from_battlefield)
                                && req_ctrl.is_none_or(|seat| {
                                    rec.previous_controller == Some(seat)
                                        || (rec.previous_controller.is_none() && rec.owner == seat)
                                })
                                && matches_zone_move_record(
                                    **filter,
                                    rec,
                                    controller,
                                    &opp_vec,
                                    &self.seat_teams,
                                )
                        })
                        .count();
                    Ok(RulesInteger::from_usize(count))
                }
                PlayerStatExpr::ActivePlayerCount => {
                    Ok(RulesInteger::from_usize(self.window.participants().len()))
                }
                PlayerStatExpr::EmblemCount(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    let count = self
                        .characteristics
                        .emblems
                        .values()
                        .filter(|e| e.controller == seat)
                        .count();
                    Ok(RulesInteger::from_usize(count))
                }
                PlayerStatExpr::HasMaxHandSizeOtherThan { player, size } => {
                    let seat = if *player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*player, cursor)?
                    };
                    let effective = self.effective_max_hand_size(seat)?;
                    Ok(RulesInteger::from(i64::from(
                        effective != Some(usize::from(*size)),
                    )))
                }
                PlayerStatExpr::ControlsAllAlphabetLetters(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    let evaluated = self.evaluated_characteristics()?;
                    let mut mask = 0u32;
                    for o in evaluated.objects.values() {
                        if o.zone == ObjectZone::Battlefield && o.controller == Some(seat) {
                            mask |= crate::program::alphabet_letter_mask(&o.current_names);
                            if mask == (1u32 << 26) - 1 {
                                return Ok(1.into());
                            }
                        }
                    }
                    Ok(RulesInteger::from(i64::from(mask == (1u32 << 26) - 1)))
                }
                PlayerStatExpr::MaxSimultaneousDistinctStackSourcesThisTurn => {
                    Ok(RulesInteger::from(i64::from(
                        self.window.max_distinct_stack_sources_this_turn(),
                    )))
                }
                PlayerStatExpr::TurnsTakenThisGame(players) => {
                    let seats: BTreeSet<SeatId> = match *players {
                        crate::program::AffectedPlayers::BoundSlot(slot) => cursor
                            .map(|c| c.env.players(slot).iter().copied().collect())
                            .unwrap_or_default(),
                        crate::program::AffectedPlayers::One(role) => {
                            let seat = if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            };
                            [seat].into_iter().collect()
                        }
                        crate::program::AffectedPlayers::EachPlayer => {
                            self.window.participants().iter().copied().collect()
                        }
                        crate::program::AffectedPlayers::EachOtherPlayer => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| p != controller)
                            .collect(),
                        crate::program::AffectedPlayers::YourTeam => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| {
                                crate::variants::are_teammates(self.seat_teams(), controller, p)
                            })
                            .collect(),
                        crate::program::AffectedPlayers::StonedPlayers => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| self.is_player_stoned(p))
                            .collect(),
                        crate::program::AffectedPlayers::EachOpponent => {
                            self.opponents_of(controller)?.into_iter().collect()
                        }
                        crate::program::AffectedPlayers::OpponentsOf(role) => {
                            let base = if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            };
                            self.opponents_of(base)?.into_iter().collect()
                        }
                        crate::program::AffectedPlayers::EachPlayerExcept(role) => {
                            let base = if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            };
                            self.window
                                .participants()
                                .iter()
                                .copied()
                                .filter(|&p| p != base)
                                .collect()
                        }
                    };
                    let total: u64 = seats
                        .into_iter()
                        .map(|seat| {
                            u64::from(
                                self.characteristics
                                    .turns_started_by_seat
                                    .get(&seat)
                                    .copied()
                                    .unwrap_or(0),
                            )
                        })
                        .sum();
                    Ok(i64::try_from(total).unwrap_or(i64::MAX).into())
                }
                PlayerStatExpr::DistinctNonCreatureSubtypesInZone(zone) => {
                    let evaluated = self.evaluated_characteristics()?;
                    let target_zones: Vec<ObjectZone> = match *zone {
                        ValueZone::Battlefield => vec![ObjectZone::Battlefield],
                        ValueZone::Graveyard(rp) => {
                            let s = if rp == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(rp, cursor)?
                            };
                            vec![ObjectZone::Graveyard(s)]
                        }
                        ValueZone::Hand(rp) => {
                            let s = if rp == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(rp, cursor)?
                            };
                            vec![ObjectZone::Hand(s)]
                        }
                        ValueZone::Library(rp) => {
                            let s = if rp == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(rp, cursor)?
                            };
                            vec![ObjectZone::Library(s)]
                        }
                        ValueZone::AllGraveyards => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .map(ObjectZone::Graveyard)
                            .collect(),
                        ValueZone::AllHands => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .map(ObjectZone::Hand)
                            .collect(),
                        ValueZone::OpponentsHands => self
                            .opponents_of(controller)?
                            .into_iter()
                            .map(ObjectZone::Hand)
                            .collect(),
                        ValueZone::OpponentsGraveyards => self
                            .opponents_of(controller)?
                            .into_iter()
                            .map(ObjectZone::Graveyard)
                            .collect(),
                        ValueZone::Exile(_) | ValueZone::LinkedExile => vec![ObjectZone::Exile],
                        ValueZone::Stack => vec![ObjectZone::Stack],
                        ValueZone::Command(_) => vec![ObjectZone::Command],
                        ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                            Vec::new()
                        }
                    };
                    let owner_filter = match *zone {
                        ValueZone::Exile(Some(rp)) | ValueZone::Command(Some(rp)) => {
                            Some(if rp == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(rp, cursor)?
                            })
                        }
                        _ => None,
                    };
                    let linked_source = if matches!(zone, ValueZone::LinkedExile) {
                        self.window.resolving().and_then(|e| match e.kind() {
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => Some(source.id()),
                            StackKind::CardSpell(id) => Some(*id),
                            _ => None,
                        })
                    } else {
                        None
                    };
                    let mut distinct = BTreeSet::new();
                    for o in evaluated.objects.values() {
                        if !target_zones.contains(&o.zone) {
                            continue;
                        }
                        if let Some(req_owner) = owner_filter
                            && o.owner != req_owner
                        {
                            continue;
                        }
                        if matches!(zone, ValueZone::LinkedExile)
                            && !linked_source.is_some_and(|src| {
                                self.characteristics
                                    .linked_exiles
                                    .get(&src)
                                    .is_some_and(|ids| ids.contains(&o.object))
                            })
                        {
                            continue;
                        }
                        crate::characteristics::world_eval::collect_non_creature_subtypes(
                            o,
                            &mut distinct,
                        );
                    }
                    Ok(RulesInteger::from_usize(distinct.len()))
                }
                PlayerStatExpr::GraveyardDistinctCardTypes(players) => {
                    let seats: BTreeSet<SeatId> = match *players {
                        crate::program::AffectedPlayers::BoundSlot(slot) => cursor
                            .map(|c| c.env.players(slot).iter().copied().collect())
                            .unwrap_or_default(),
                        crate::program::AffectedPlayers::One(role) => {
                            let seat = if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            };
                            [seat].into_iter().collect()
                        }
                        crate::program::AffectedPlayers::EachPlayer => {
                            self.window.participants().iter().copied().collect()
                        }
                        crate::program::AffectedPlayers::EachOtherPlayer => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| p != controller)
                            .collect(),
                        crate::program::AffectedPlayers::YourTeam => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| {
                                crate::variants::are_teammates(self.seat_teams(), controller, p)
                            })
                            .collect(),
                        crate::program::AffectedPlayers::StonedPlayers => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| self.is_player_stoned(p))
                            .collect(),
                        crate::program::AffectedPlayers::EachOpponent => {
                            self.opponents_of(controller)?.into_iter().collect()
                        }
                        crate::program::AffectedPlayers::OpponentsOf(role) => {
                            let base = if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            };
                            self.opponents_of(base)?.into_iter().collect()
                        }
                        crate::program::AffectedPlayers::EachPlayerExcept(role) => {
                            let base = if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            };
                            self.window
                                .participants()
                                .iter()
                                .copied()
                                .filter(|&p| p != base)
                                .collect()
                        }
                    };
                    let evaluated = self.evaluated_characteristics()?;
                    let mut types = BTreeSet::new();
                    for obj in evaluated.objects.values().filter(|o| {
                        matches!(o.zone, ObjectZone::Graveyard(owner) if seats.contains(&owner))
                    }) {
                        types.extend(obj.current_types.iter().copied());
                    }
                    Ok(RulesInteger::from_usize(types.len()))
                }
                PlayerStatExpr::SacrificedMatchingThisTurn { players, filter } => {
                    let seats = match *players {
                        crate::program::AffectedPlayers::BoundSlot(slot) => cursor
                            .map(|c| c.env.players(slot).to_vec())
                            .unwrap_or_default(),
                        crate::program::AffectedPlayers::One(role) => {
                            vec![if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            }]
                        }
                        crate::program::AffectedPlayers::EachPlayer => {
                            self.window.participants().to_vec()
                        }
                        crate::program::AffectedPlayers::EachOtherPlayer => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| p != controller)
                            .collect(),
                        crate::program::AffectedPlayers::YourTeam => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| {
                                crate::variants::are_teammates(self.seat_teams(), controller, p)
                            })
                            .collect(),
                        crate::program::AffectedPlayers::StonedPlayers => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| self.is_player_stoned(p))
                            .collect(),
                        crate::program::AffectedPlayers::EachOpponent => {
                            self.opponents_of(controller)?
                        }
                        crate::program::AffectedPlayers::OpponentsOf(role) => {
                            let base = if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            };
                            self.opponents_of(base)?
                        }
                        crate::program::AffectedPlayers::EachPlayerExcept(role) => {
                            let base = if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            };
                            self.window
                                .participants()
                                .iter()
                                .copied()
                                .filter(|&p| p != base)
                                .collect()
                        }
                    };
                    let opp_vec = self.opponents_of(controller)?;
                    let mut count = 0usize;
                    for seat in seats {
                        if let Some(records) = self.characteristics.sacrificed_this_turn.get(&seat)
                        {
                            count += records
                                .iter()
                                .filter(|rec| {
                                    matches_zone_move_record(
                                        **filter,
                                        rec,
                                        controller,
                                        &opp_vec,
                                        &self.seat_teams,
                                    )
                                })
                                .count();
                        }
                    }
                    Ok(RulesInteger::from_usize(count))
                }
                PlayerStatExpr::DamageDealtThisTurn {
                    subject,
                    to_opponent_only,
                    combat_only,
                } => {
                    let target_id = match subject {
                        ValueObjectRef::AbilitySource => resolve_ability_source(),
                        ValueObjectRef::TriggerSource => cursor
                            .and_then(|c| self.execution_bindings(c.entry))
                            .and_then(|b| b.trigger.as_ref())
                            .map(|t| t.source.object.id())
                            .or_else(resolve_ability_source),
                        ValueObjectRef::AttachedHost => resolve_ability_source().and_then(|src| {
                            match self.attachment_host_for_ability(src) {
                                Some(TargetRef::Object(host)) => Some(host),
                                _ => None,
                            }
                        }),
                        ValueObjectRef::TargetObject => self
                            .window
                            .resolving()
                            .and_then(|entry| self.instruction_target(entry).ok())
                            .and_then(|bound| match bound.choice().target {
                                TargetRef::Object(id) => Some(id),
                                _ => None,
                            }),
                        ValueObjectRef::TriggerSubject
                        | ValueObjectRef::DyingSource
                        | ValueObjectRef::DyingCreature
                        | ValueObjectRef::EnteringPermanent
                        | ValueObjectRef::TriggeringSpell => cursor
                            .and_then(|c| self.execution_bindings(c.entry))
                            .and_then(|b| b.trigger.as_ref())
                            .and_then(|t| t.causes.members().first())
                            .and_then(|m| m.subject_object_id()),
                        ValueObjectRef::RevealedTop => {
                            cursor.and_then(|c| c.results.revealed_top_card)
                        }
                        ValueObjectRef::LastAmassedArmy => {
                            cursor.and_then(|c| c.results.last_amassed_army)
                        }
                        ValueObjectRef::LastMoved => cursor.and_then(|c| {
                            c.results.last_moved_objects.first().copied().or_else(|| {
                                c.results.last_action_snapshots.first().map(|s| s.object)
                            })
                        }),
                        ValueObjectRef::LastDestroyed => cursor.and_then(|c| {
                            c.results
                                .last_destroyed_lki
                                .first()
                                .map(|s| s.object)
                                .or_else(|| c.results.destroyed_cards_to_graveyard.first().copied())
                        }),
                        ValueObjectRef::BoundObject(slot) => cursor.and_then(|c| {
                            c.env
                                .objects(*slot)
                                .first()
                                .copied()
                                .or_else(|| c.env.snapshots(*slot).first().map(|s| s.object))
                        }),
                        _ => None,
                    };
                    let Some(id) = target_id else {
                        return Ok(0.into());
                    };
                    if *combat_only {
                        if !self
                            .characteristics
                            .combat_damage_dealt_to_player_this_turn
                            .contains(&id)
                        {
                            return Ok(0.into());
                        }
                        if *to_opponent_only
                            && !self
                                .characteristics
                                .damage_dealt_to_opponents_this_turn
                                .get(&id)
                                .is_some_and(|s| !s.is_empty())
                        {
                            return Ok(0.into());
                        }
                        Ok(self
                            .characteristics
                            .damage_dealt_this_turn_by
                            .get(&id)
                            .cloned()
                            .filter(RulesInteger::is_positive)
                            .unwrap_or_else(|| 1.into()))
                    } else if *to_opponent_only {
                        Ok(
                            match self
                                .characteristics
                                .damage_dealt_to_opponents_this_turn
                                .get(&id)
                            {
                                Some(opps) if !opps.is_empty() => self
                                    .characteristics
                                    .damage_dealt_this_turn_by
                                    .get(&id)
                                    .cloned()
                                    .filter(RulesInteger::is_positive)
                                    .unwrap_or_else(|| RulesInteger::from_usize(opps.len())),
                                _ => 0.into(),
                            },
                        )
                    } else {
                        Ok(self
                            .characteristics
                            .damage_dealt_this_turn_by
                            .get(&id)
                            .cloned()
                            .unwrap_or_else(|| 0.into()))
                    }
                }
                PlayerStatExpr::DamageReceivedThisTurn {
                    subject,
                    excess_only,
                } => {
                    let target_id = match subject {
                        ValueObjectRef::AbilitySource => resolve_ability_source(),
                        ValueObjectRef::TriggerSource => cursor
                            .and_then(|c| self.execution_bindings(c.entry))
                            .and_then(|b| b.trigger.as_ref())
                            .map(|t| t.source.object.id())
                            .or_else(resolve_ability_source),
                        ValueObjectRef::AttachedHost => resolve_ability_source().and_then(|src| {
                            match self.attachment_host_for_ability(src) {
                                Some(TargetRef::Object(host)) => Some(host),
                                _ => None,
                            }
                        }),
                        ValueObjectRef::TargetObject => self
                            .window
                            .resolving()
                            .and_then(|entry| self.instruction_target(entry).ok())
                            .and_then(|bound| match bound.choice().target {
                                TargetRef::Object(id) => Some(id),
                                _ => None,
                            }),
                        ValueObjectRef::TriggerSubject
                        | ValueObjectRef::DyingSource
                        | ValueObjectRef::DyingCreature
                        | ValueObjectRef::EnteringPermanent
                        | ValueObjectRef::TriggeringSpell => cursor
                            .and_then(|c| self.execution_bindings(c.entry))
                            .and_then(|b| b.trigger.as_ref())
                            .and_then(|t| t.causes.members().first())
                            .and_then(|m| m.subject_object_id()),
                        ValueObjectRef::RevealedTop => {
                            cursor.and_then(|c| c.results.revealed_top_card)
                        }
                        ValueObjectRef::LastAmassedArmy => {
                            cursor.and_then(|c| c.results.last_amassed_army)
                        }
                        ValueObjectRef::LastMoved => cursor.and_then(|c| {
                            c.results.last_moved_objects.first().copied().or_else(|| {
                                c.results.last_action_snapshots.first().map(|s| s.object)
                            })
                        }),
                        ValueObjectRef::LastDestroyed => cursor.and_then(|c| {
                            c.results
                                .last_destroyed_lki
                                .first()
                                .map(|s| s.object)
                                .or_else(|| c.results.destroyed_cards_to_graveyard.first().copied())
                        }),
                        ValueObjectRef::BoundObject(slot) => cursor.and_then(|c| {
                            c.env
                                .objects(*slot)
                                .first()
                                .copied()
                                .or_else(|| c.env.snapshots(*slot).first().map(|s| s.object))
                        }),
                        _ => None,
                    };
                    let Some(id) = target_id else {
                        return Ok(0.into());
                    };
                    if *excess_only {
                        Ok(self
                            .characteristics
                            .excess_damage_received_this_turn
                            .get(&id)
                            .cloned()
                            .unwrap_or_else(|| 0.into()))
                    } else {
                        Ok(self
                            .characteristics
                            .object_damage_taken_this_turn
                            .get(&id)
                            .cloned()
                            .or_else(|| self.battlefield_marked_damage(id))
                            .unwrap_or_else(|| 0.into()))
                    }
                }
                PlayerStatExpr::ControlsGreatestStat {
                    player,
                    filter,
                    stat,
                } => {
                    let seat = if *player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*player, cursor)?
                    };
                    let ability_source = resolve_ability_source();
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    let mut best: Option<(RulesInteger, bool)> = None;
                    for object in evaluated.objects.values() {
                        if object.zone != ObjectZone::Battlefield
                            || !self.matches_object_filter(
                                **filter,
                                object,
                                controller,
                                ability_source,
                                &excluded,
                                &evaluated,
                            )
                        {
                            continue;
                        }
                        let val = self.read_live_object_stat(object.object, object, *stat);
                        let Some(val) = val else {
                            continue;
                        };
                        let ours = object.controller == Some(seat);
                        best = Some(match best {
                            None => (val, ours),
                            Some((cur_max, cur_ours)) => match val.cmp(&cur_max) {
                                std::cmp::Ordering::Greater => (val, ours),
                                std::cmp::Ordering::Equal => (cur_max, cur_ours || ours),
                                std::cmp::Ordering::Less => (cur_max, cur_ours),
                            },
                        });
                    }
                    Ok(i64::from(best.is_some_and(|(_, ours)| ours)).into())
                }
                PlayerStatExpr::PlayerHasMostLife { player, allow_tie } => {
                    let seat = if *player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*player, cursor)?
                    };
                    if !self.window.participants().contains(&seat) {
                        return Ok(0.into());
                    }
                    let Some(own_life) = self.life.get(seat) else {
                        return Ok(0.into());
                    };
                    let is_most = self
                        .window
                        .participants()
                        .iter()
                        .copied()
                        .filter(|&other| other != seat)
                        .filter_map(|other| self.life.get(other))
                        .all(|other_life| {
                            if *allow_tie {
                                own_life >= other_life
                            } else {
                                own_life > other_life
                            }
                        });
                    Ok(i64::from(is_most).into())
                }
                PlayerStatExpr::PlayerControlsMost {
                    player,
                    zone,
                    filter,
                    allow_tie,
                } => {
                    let seat = if *player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*player, cursor)?
                    };
                    if !self.window.participants().contains(&seat) {
                        return Ok(0.into());
                    }
                    let ability_source = resolve_ability_source();
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    let count_for = |target_seat: SeatId| -> usize {
                        match *zone {
                            ValueZone::Battlefield => {
                                let scoped = filter.of_player(target_seat);
                                evaluated
                                    .objects
                                    .values()
                                    .filter(|o| {
                                        o.zone == ObjectZone::Battlefield
                                            && self.matches_object_filter(
                                                scoped,
                                                o,
                                                controller,
                                                ability_source,
                                                &excluded,
                                                &evaluated,
                                            )
                                    })
                                    .count()
                            }
                            ValueZone::Graveyard(_) => evaluated
                                .objects
                                .values()
                                .filter(|o| {
                                    o.zone == ObjectZone::Graveyard(target_seat)
                                        && self.matches_object_filter(
                                            **filter,
                                            o,
                                            controller,
                                            ability_source,
                                            &excluded,
                                            &evaluated,
                                        )
                                })
                                .count(),
                            ValueZone::Hand(_) => evaluated
                                .objects
                                .values()
                                .filter(|o| {
                                    o.zone == ObjectZone::Hand(target_seat)
                                        && self.matches_object_filter(
                                            **filter,
                                            o,
                                            controller,
                                            ability_source,
                                            &excluded,
                                            &evaluated,
                                        )
                                })
                                .count(),
                            ValueZone::Library(_) => evaluated
                                .objects
                                .values()
                                .filter(|o| {
                                    o.zone == ObjectZone::Library(target_seat)
                                        && self.matches_object_filter(
                                            **filter,
                                            o,
                                            controller,
                                            ability_source,
                                            &excluded,
                                            &evaluated,
                                        )
                                })
                                .count(),
                            ValueZone::Exile(_) => evaluated
                                .objects
                                .values()
                                .filter(|o| {
                                    o.zone == ObjectZone::Exile
                                        && o.owner == target_seat
                                        && self.matches_object_filter(
                                            **filter,
                                            o,
                                            controller,
                                            ability_source,
                                            &excluded,
                                            &evaluated,
                                        )
                                })
                                .count(),
                            ValueZone::Stack => evaluated
                                .objects
                                .values()
                                .filter(|o| {
                                    o.zone == ObjectZone::Stack
                                        && self.matches_object_filter(
                                            **filter,
                                            o,
                                            controller,
                                            ability_source,
                                            &excluded,
                                            &evaluated,
                                        )
                                })
                                .count(),
                            ValueZone::Command(_) => evaluated
                                .objects
                                .values()
                                .filter(|o| {
                                    o.zone == ObjectZone::Command
                                        && o.owner == target_seat
                                        && self.matches_object_filter(
                                            **filter,
                                            o,
                                            controller,
                                            ability_source,
                                            &excluded,
                                            &evaluated,
                                        )
                                })
                                .count(),
                            ValueZone::AllGraveyards => evaluated
                                .objects
                                .values()
                                .filter(|o| {
                                    matches!(o.zone, ObjectZone::Graveyard(_))
                                        && self.matches_object_filter(
                                            **filter,
                                            o,
                                            controller,
                                            ability_source,
                                            &excluded,
                                            &evaluated,
                                        )
                                })
                                .count(),
                            ValueZone::AllHands => evaluated
                                .objects
                                .values()
                                .filter(|o| {
                                    matches!(o.zone, ObjectZone::Hand(_))
                                        && self.matches_object_filter(
                                            **filter,
                                            o,
                                            controller,
                                            ability_source,
                                            &excluded,
                                            &evaluated,
                                        )
                                })
                                .count(),
                            ValueZone::OpponentsHands => evaluated
                                .objects
                                .values()
                                .filter(|o| {
                                    matches!(o.zone, ObjectZone::Hand(s) if self.characteristics.is_opponent_of(self.window.participants(), seat, s))
                                        && self.matches_object_filter(
                                            **filter,
                                            o,
                                            controller,
                                            ability_source,
                                            &excluded,
                                            &evaluated,
                                        )
                                })
                                .count(),
                            ValueZone::OpponentsGraveyards => evaluated
                                .objects
                                .values()
                                .filter(|o| {
                                    matches!(o.zone, ObjectZone::Graveyard(s) if self.characteristics.is_opponent_of(self.window.participants(), seat, s))
                                        && self.matches_object_filter(
                                            **filter,
                                            o,
                                            controller,
                                            ability_source,
                                            &excluded,
                                            &evaluated,
                                        )
                                })
                                .count(),
                            ValueZone::LinkedExile => ability_source
                                .or_else(resolve_ability_source)
                                .map_or(0, |src| {
                                    evaluated
                                        .objects
                                        .values()
                                        .filter(|o| {
                                            o.zone == ObjectZone::Exile
                                                && (self
                                                    .characteristics
                                                    .imprinted_cards
                                                    .get(&src)
                                                    .is_some_and(|list| list.contains(&o.object))
                                                    || self
                                                        .characteristics
                                                        .ability_donors_in_exile
                                                        .get(&src)
                                                        .is_some_and(|list| {
                                                            list.contains(&o.object)
                                                        })
                                                    || self
                                                        .characteristics
                                                        .linked_exiles
                                                        .get(&src)
                                                        .is_some_and(|list| {
                                                            list.contains(&o.object)
                                                        }))
                                                && self.matches_object_filter(
                                                    **filter,
                                                    o,
                                                    controller,
                                                    Some(src),
                                                    &excluded,
                                                    &evaluated,
                                                )
                                        })
                                        .count()
                                }),
                            ValueZone::Bound(_)
                            | ValueZone::LastMoved
                            | ValueZone::TriggerSubjects => 0,
                        }
                    };
                    let own = count_for(seat);
                    let is_most = self
                        .window
                        .participants()
                        .iter()
                        .copied()
                        .filter(|&other| other != seat)
                        .all(|other| {
                            let other_count = count_for(other);
                            if *allow_tie {
                                own >= other_count
                            } else {
                                own > other_count
                            }
                        });
                    Ok(i64::from(is_most).into())
                }
                PlayerStatExpr::IsInStep { step, player } => {
                    let step_ok = step_override.or(self.current_step) == Some(*step);
                    let player_ok = match *player {
                        None => true,
                        Some(role) => {
                            let seat = if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            };
                            self.is_active_seat(seat)
                        }
                    };
                    Ok(i64::from(step_ok && player_ok).into())
                }
                PlayerStatExpr::IsInPhase { phase, player } => {
                    use crate::program::PhaseCheck;
                    use crate::turn::Step;
                    let phase_ok =
                        step_override
                            .or(self.current_step)
                            .is_some_and(|step| match phase {
                                PhaseCheck::Beginning => {
                                    matches!(step, Step::Untap | Step::Upkeep | Step::Draw)
                                }
                                PhaseCheck::Main => {
                                    matches!(step, Step::PrecombatMain | Step::PostcombatMain)
                                }
                                PhaseCheck::Combat => matches!(
                                    step,
                                    Step::BeginningCombat
                                        | Step::DeclareAttackers
                                        | Step::DeclareBlockers
                                        | Step::CombatDamage
                                        | Step::EndCombat
                                ),
                                PhaseCheck::Ending => matches!(step, Step::End | Step::Cleanup),
                            });
                    let player_ok = match *player {
                        None => true,
                        Some(role) => {
                            let seat = if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            };
                            self.is_active_seat(seat)
                        }
                    };
                    Ok(i64::from(phase_ok && player_ok).into())
                }
                PlayerStatExpr::IsStartingPlayer(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    let is_starting = self.characteristics.starting_player_seat == Some(seat);
                    Ok(i64::from(is_starting).into())
                }
                PlayerStatExpr::DraftNotedMaxNumber { player, card_name } => {
                    let seat = if *player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*player, cursor)?
                    };
                    Ok(i64::from(
                        self.characteristics
                            .draft_notes
                            .highest_noted_number(seat, card_name),
                    )
                    .into())
                }
                PlayerStatExpr::DraftRemovedCardCount { player, card_name } => {
                    let seat = if *player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*player, cursor)?
                    };
                    Ok(RulesInteger::from_usize(
                        self.characteristics
                            .draft_notes
                            .removed_from_draft_count(seat, card_name),
                    ))
                }
                PlayerStatExpr::DraftGuessedCorrectly { player, card_name } => {
                    let seat = if *player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*player, cursor)?
                    };
                    Ok(i64::from(
                        self.characteristics
                            .draft_notes
                            .guessed_correctly(seat, card_name),
                    )
                    .into())
                }
                PlayerStatExpr::DraftRemovedWithKeyword {
                    player,
                    card_name,
                    keyword,
                    creature_only,
                } => {
                    let seat = if *player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*player, cursor)?
                    };
                    Ok(i64::from(
                        self.characteristics
                            .draft_notes
                            .removed_from_draft_with_keyword(
                                seat,
                                card_name,
                                *keyword,
                                *creature_only,
                            ),
                    )
                    .into())
                }
                PlayerStatExpr::AllPoolCardsInLibraryOrCommand(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    let ok = !self
                        .characteristics
                        .draft_notes
                        .pool_has_excluded_cards(seat)
                        && !self.window.cards().iter().any(|card| {
                            card.zone() == crate::object_identity::ObjectZone::OutsideTheGame(seat)
                        });
                    Ok(i64::from(ok).into())
                }
                PlayerStatExpr::PhysicalFlipTurnedOver => {
                    let src = self
                        .window
                        .resolving()
                        .and_then(|e| match e.kind() {
                            StackKind::CardSpell(id) => Some(*id),
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => Some(source.id()),
                            _ => None,
                        })
                        .unwrap_or(ObjectId::SENTINEL);
                    let ok = self
                        .characteristics
                        .last_physical_flip_turned_over
                        .get(&src)
                        .copied()
                        .unwrap_or(false);
                    Ok(i64::from(ok).into())
                }
                PlayerStatExpr::CardsRevealedThisTurn(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    Ok(i64::from(self.cards_revealed_this_turn(seat)).into())
                }
                PlayerStatExpr::TappedPermanentThisTurn {
                    player,
                    nonland_only,
                } => {
                    let seat = if *player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*player, cursor)?
                    };
                    let tapped = if *nonland_only {
                        self.characteristics
                            .tapped_nonland_this_turn
                            .contains(&seat)
                    } else {
                        self.characteristics
                            .tapped_permanent_this_turn
                            .contains(&seat)
                    };
                    Ok(i64::from(tapped).into())
                }
                PlayerStatExpr::SinglePlayerWonMostGamesToday => Ok(i64::from(
                    crate::characteristics::world_eval::eval_single_player_won_most_games_today(
                        self.window.participants(),
                        &self.characteristics,
                    ),
                )
                .into()),
                PlayerStatExpr::CurrentSeasonIs(season) => Ok(i64::from(
                    self.characteristics.tabletop.current_season == Some(*season),
                )
                .into()),
                PlayerStatExpr::CurrentHourTwelveHour => Ok(i64::from(
                    self.characteristics
                        .tabletop
                        .current_hour_twelve
                        .unwrap_or(12),
                )
                .into()),
                PlayerStatExpr::DarkOutdoors => {
                    Ok(i64::from(self.characteristics.tabletop.dark_outdoors).into())
                }
                PlayerStatExpr::TabletopPlayerFlag {
                    player,
                    flag,
                    negated,
                } => {
                    let ok = match player {
                        Some(rp) => {
                            let seat = if *rp == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(*rp, cursor)?
                            };
                            crate::characteristics::world_eval::eval_tabletop_flag(
                                *flag,
                                seat,
                                &self.characteristics,
                            ) ^ *negated
                        }
                        None => self.window.participants().iter().any(|&seat| {
                            seat != controller
                                && (crate::characteristics::world_eval::eval_tabletop_flag(
                                    *flag,
                                    seat,
                                    &self.characteristics,
                                ) ^ *negated)
                        }),
                    };
                    Ok(i64::from(ok).into())
                }
                PlayerStatExpr::TabletopPlayerHeightComparison {
                    player,
                    other,
                    taller,
                } => {
                    let seat = if *player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*player, cursor)?
                    };
                    let other_seat = match other {
                        Some(o) if *o == crate::program::ResolvingPlayer::Controller => {
                            Some(controller)
                        }
                        Some(o) => Some(self.resolving_player_at(*o, cursor)?),
                        None => None,
                    };
                    Ok(
                        i64::from(crate::characteristics::world_eval::eval_height_comparison(
                            seat,
                            other_seat,
                            self.window.participants(),
                            *taller,
                            &self.characteristics,
                        ))
                        .into(),
                    )
                }
                PlayerStatExpr::TabletopCanSeePlayer { viewer, target } => {
                    let v = if *viewer == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*viewer, cursor)?
                    };
                    let t = if *target == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*target, cursor)?
                    };
                    Ok(
                        i64::from(self.characteristics.tabletop.can_see_seat.contains(&(v, t)))
                            .into(),
                    )
                }
                PlayerStatExpr::TabletopPlayerCount { player, metric } => {
                    let seat = if *player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*player, cursor)?
                    };
                    Ok(crate::characteristics::world_eval::eval_tabletop_metric(
                        *metric,
                        seat,
                        &self.characteristics,
                    )
                    .into())
                }
                PlayerStatExpr::FoldsOnNamedPermanent(name) => {
                    let evaluated = self.evaluated_characteristics()?;
                    let total: u32 = evaluated
                        .objects
                        .values()
                        .filter(|o| {
                            o.zone == ObjectZone::Battlefield
                                && o.current_names
                                    .iter()
                                    .any(|n| n.as_str().eq_ignore_ascii_case(name))
                        })
                        .map(|o| {
                            self.characteristics
                                .permanent_fold_counts
                                .get(&o.object)
                                .copied()
                                .unwrap_or(0)
                        })
                        .sum();
                    Ok(i64::from(total).into())
                }
                PlayerStatExpr::DeckChoiceSlotCount(slot) => {
                    if let Some(chosen_expr) = self
                        .characteristics
                        .ext
                        .deck_choice_slot_values
                        .get(&(controller, *slot))
                        .cloned()
                        && !matches!(
                            chosen_expr,
                            ValueExpr::PlayerStat(PlayerStatExpr::DeckChoiceSlotCount(_))
                        )
                    {
                        self.resolve_value_expr(controller, &chosen_expr)
                    } else {
                        Ok(0.into())
                    }
                }
                PlayerStatExpr::DieRollResultNotStoredOnSource => {
                    let src = self
                        .window
                        .resolving()
                        .and_then(|e| match e.kind() {
                            StackKind::CardSpell(id) => Some(*id),
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => Some(source.id()),
                            _ => None,
                        })
                        .unwrap_or(ObjectId::SENTINEL);
                    let rolled = cursor
                        .or_else(|| self.resolution_cursor())
                        .and_then(|c| c.results.last_die_roll.as_ref())
                        .and_then(RulesInteger::to_usize)
                        .or_else(|| {
                            self.characteristics
                                .ext
                                .last_die_roll_result
                                .map(usize::from)
                        });
                    let not_stored = rolled.is_some_and(|val| {
                        !self
                            .characteristics
                            .stored_die_results(src)
                            .iter()
                            .any(|&(_, stored)| usize::from(stored) == val)
                    });
                    Ok(i64::from(not_stored).into())
                }
                PlayerStatExpr::NotedLetterNotAlreadyNoted(slot) => {
                    let src = self
                        .window
                        .resolving()
                        .and_then(|e| match e.kind() {
                            StackKind::CardSpell(id) => Some(*id),
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => Some(source.id()),
                            _ => None,
                        })
                        .unwrap_or(ObjectId::SENTINEL);
                    let letter = slot
                        .and_then(|s| {
                            cursor
                                .or_else(|| self.resolution_cursor())
                                .and_then(|c| c.env.option_index(s))
                        })
                        .and_then(|idx| {
                            crate::toolbox::choice::ALL_LETTER_LABELS
                                .get(usize::from(idx))
                                .and_then(|l| l.as_bytes().first().copied())
                        });
                    let not_yet = letter.is_some_and(|ch| {
                        !self
                            .characteristics
                            .ext
                            .noted_letters
                            .get(&src)
                            .is_some_and(|set| set.contains(&ch.to_ascii_uppercase()))
                    });
                    Ok(i64::from(not_yet).into())
                }
                PlayerStatExpr::SharesManaValueWithUncrossedDigit => {
                    let entry = self.window.resolving();
                    let src = entry
                        .and_then(|e| match e.kind() {
                            StackKind::CardSpell(id) => Some(*id),
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => Some(source.id()),
                            _ => None,
                        })
                        .unwrap_or(ObjectId::SENTINEL);
                    let mv = cursor
                        .or_else(|| self.resolution_cursor())
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .and_then(|t| t.causes.members().first())
                        .and_then(|cause| match &cause.related {
                            crate::occurrence::TriggerRelated::SpellCast(spell) => {
                                spell.mana_value().to_usize()
                            }
                            _ => Some(0),
                        });
                    let matched =
                        mv.is_some_and(|v| {
                            v <= 9
                                && self.characteristics.chosen_digits.get(&src).is_some_and(
                                    |digits| {
                                        digits
                                            .iter()
                                            .any(|&(d, crossed)| !crossed && usize::from(d) == v)
                                    },
                                )
                        });
                    Ok(i64::from(matched).into())
                }
                PlayerStatExpr::AllChosenDigitsCrossedOut { count } => {
                    let src = self
                        .window
                        .resolving()
                        .and_then(|e| match e.kind() {
                            StackKind::CardSpell(id) => Some(*id),
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => Some(source.id()),
                            _ => None,
                        })
                        .unwrap_or(ObjectId::SENTINEL);
                    let all_crossed =
                        self.characteristics
                            .chosen_digits
                            .get(&src)
                            .is_some_and(|digits| {
                                digits.len() >= *count as usize
                                    && !digits.is_empty()
                                    && digits.iter().all(|&(_, crossed)| crossed)
                            });
                    Ok(i64::from(all_crossed).into())
                }
                PlayerStatExpr::TriggerSubjectCreatureTypeOnBuddyList => {
                    let subj_id = self
                        .window
                        .resolving()
                        .and_then(|e| self.execution_bindings(e.id()))
                        .and_then(|b| b.trigger.as_ref())
                        .and_then(|t| t.causes.members().first())
                        .and_then(|c| c.subject_object_id());
                    let on_list = if let Some(oid) = subj_id {
                        let evaluated = self.evaluated_characteristics()?;
                        evaluated.objects.get(&oid).is_some_and(|obj| {
                            obj.current_creature_subtypes
                                .iter()
                                .any(|&ct| self.is_on_buddy_list(controller, ct))
                        })
                    } else {
                        false
                    };
                    Ok(i64::from(on_list).into())
                }
                PlayerStatExpr::ObjectVisibleToOpponents => {
                    let src = self
                        .window
                        .resolving()
                        .and_then(|e| match e.kind() {
                            StackKind::CardSpell(id) => Some(*id),
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => Some(source.id()),
                            _ => None,
                        })
                        .unwrap_or(ObjectId::SENTINEL);
                    let visible = !self
                        .characteristics
                        .ext
                        .tabletop_hidden_objects
                        .contains(&src);
                    Ok(i64::from(visible).into())
                }
                PlayerStatExpr::PlayerNameStartsWithSameLetterAsBound(player, slot) => {
                    let seat = if *player == crate::program::ResolvingPlayer::Controller {
                        Some(controller)
                    } else {
                        self.resolving_player_at(*player, cursor).ok()
                    };
                    let player_first = seat
                        .and_then(|s| {
                            let skip = usize::from(
                                self.characteristics
                                    .ext
                                    .player_deleted_first_letter_counts
                                    .get(&s)
                                    .copied()
                                    .unwrap_or(0),
                            );
                            self.characteristics
                                .ext
                                .player_names
                                .get(&s)
                                .and_then(|n| n.trim().chars().nth(skip))
                        })
                        .map(|c| c.to_ascii_uppercase());
                    let bound_obj = slot
                        .and_then(|s| {
                            cursor
                                .or_else(|| self.resolution_cursor())
                                .and_then(|c| c.env.objects(s).first().copied())
                        })
                        .or_else(|| {
                            cursor
                                .or_else(|| self.resolution_cursor())
                                .and_then(|c| c.results.last_moved_objects.first().copied())
                        });
                    let obj_first = if let Some(oid) = bound_obj {
                        let evaluated = self.evaluated_characteristics()?;
                        evaluated
                            .objects
                            .get(&oid)
                            .and_then(|o| o.current_names.iter().next())
                            .and_then(|n| n.as_str().trim().chars().next())
                            .map(|c| c.to_ascii_uppercase())
                    } else {
                        None
                    };
                    let matches =
                        player_first.is_some() && obj_first.is_some() && player_first == obj_first;
                    Ok(i64::from(matches).into())
                }
                PlayerStatExpr::ObjectPrintingPredicate { subject, predicate } => {
                    let src = self
                        .window
                        .resolving()
                        .and_then(|e| match e.kind() {
                            StackKind::CardSpell(id) => Some(*id),
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => Some(source.id()),
                            _ => None,
                        })
                        .unwrap_or(ObjectId::SENTINEL);
                    let evaluated = self.evaluated_characteristics()?;
                    let subject_id: Option<ObjectId> = match subject {
                        ValueObjectRef::AbilitySource | ValueObjectRef::TriggerSource => Some(src),
                        ValueObjectRef::AttachedHost => {
                            evaluated
                                .objects
                                .get(&src)
                                .and_then(|o| match o.attached_to {
                                    Some(TargetRef::Object(id)) => Some(id),
                                    _ => None,
                                })
                        }
                        ValueObjectRef::TargetObject => self
                            .window
                            .resolving()
                            .and_then(|e| self.instruction_target(e).ok())
                            .and_then(|b| match b.choice().target {
                                TargetRef::Object(id) => Some(id),
                                TargetRef::Stack(sid) => self
                                    .window
                                    .entries()
                                    .iter()
                                    .find(|e| e.id() == sid)
                                    .and_then(|e| match e.kind() {
                                        StackKind::CardSpell(id) => Some(*id),
                                        _ => None,
                                    }),
                                TargetRef::Player(_) => None,
                            }),
                        ValueObjectRef::TriggeringSpell => cursor
                            .and_then(|c| self.execution_bindings(c.entry))
                            .and_then(|b| b.trigger.as_ref())
                            .and_then(|t| t.causes.members().first())
                            .and_then(|c| match &c.related {
                                crate::occurrence::TriggerRelated::SpellCast(spell) => {
                                    Some(spell.spell().object.id())
                                }
                                _ => None,
                            }),
                        ValueObjectRef::LastMoved => cursor
                            .or_else(|| self.resolution_cursor())
                            .and_then(|c| c.results.last_moved_objects.first().copied()),
                        _ => None,
                    };
                    let ok = subject_id.is_some_and(|oid| {
                        crate::characteristics::world_eval::eval_printing_predicate_on_object(
                            oid,
                            src,
                            controller,
                            predicate,
                            self.window.cards(),
                            &self.programs,
                            &self.characteristics,
                            &evaluated.objects,
                        )
                    });
                    Ok(i64::from(ok).into())
                }
                PlayerStatExpr::CountWatermarkAmongControlled { watermark } => {
                    let src = self
                        .window
                        .resolving()
                        .and_then(|e| match e.kind() {
                            StackKind::CardSpell(id) => Some(*id),
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => Some(source.id()),
                            _ => None,
                        })
                        .unwrap_or(ObjectId::SENTINEL);
                    let target_wm = watermark
                        .as_deref()
                        .or_else(|| self.characteristics.entry_chosen_text(src));
                    let evaluated = self.evaluated_characteristics()?;
                    let count = target_wm.map_or(0usize, |want| {
                        evaluated
                            .objects
                            .values()
                            .filter(|o| {
                                o.zone == ObjectZone::Battlefield
                                    && o.controller == Some(controller)
                                    && crate::characteristics::world_eval::printing_metadata_for(
                                        o.object,
                                        self.window.cards(),
                                        &self.programs,
                                    )
                                    .and_then(|m| m.watermark.as_deref())
                                    .is_some_and(|have| have.eq_ignore_ascii_case(want))
                            })
                            .count()
                    });
                    Ok(RulesInteger::from_usize(count))
                }
                PlayerStatExpr::ControlDistinctCreatureTypesFromList { player, subtypes } => {
                    let seat = if *player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*player, cursor)?
                    };
                    let evaluated = self.evaluated_characteristics()?;
                    let mut seen_types = BTreeSet::new();
                    let mut matching_creatures: usize = 0;
                    for obj in evaluated.objects.values() {
                        if obj.zone == ObjectZone::Battlefield
                            && obj.controller == Some(seat)
                            && obj.current_types.contains(&CardType::Creature)
                        {
                            let mut matched = false;
                            for &st in subtypes {
                                if obj.current_creature_subtypes.contains(&st) {
                                    seen_types.insert(st);
                                    matched = true;
                                }
                            }
                            if matched {
                                matching_creatures += 1;
                            }
                        }
                    }
                    Ok(RulesInteger::from_usize(
                        seen_types.len().min(matching_creatures),
                    ))
                }
                PlayerStatExpr::BoundObjectsOverlap(a, b) => {
                    let cur = cursor.or_else(|| self.resolution_cursor());
                    let overlap = cur.is_some_and(|c| {
                        let objs_a = c.env.objects(*a);
                        let objs_b = c.env.objects(*b);
                        objs_a.iter().any(|id| objs_b.contains(id))
                    });
                    Ok(i64::from(overlap).into())
                }
                PlayerStatExpr::StartingLibraryOverMinimum { player, excess } => {
                    let seat = if *player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*player, cursor)?
                    };
                    let lib = self
                        .characteristics
                        .starting_library_sizes
                        .get(&seat)
                        .copied()
                        .unwrap_or(0);
                    let over = lib
                        >= self
                            .characteristics
                            .minimum_deck_size
                            .saturating_add(usize::from(*excess));
                    Ok(i64::from(over).into())
                }
                PlayerStatExpr::HasLostGameThisMatch(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    let lost = self
                        .characteristics
                        .match_games_lost
                        .get(&seat)
                        .copied()
                        .unwrap_or(0)
                        > 0;
                    Ok(i64::from(lost).into())
                }
                PlayerStatExpr::IsWayBehind(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    let behind = if self.characteristics.way_behind_this_turn.contains(&seat) {
                        true
                    } else {
                        let evaluated = self.evaluated_characteristics()?;
                        crate::characteristics::world_eval::is_seat_currently_way_behind(
                            seat,
                            self.window.participants(),
                            Some(&self.life),
                            &evaluated.objects,
                            self.window.cards(),
                            &self.seat_teams,
                        )
                    };
                    Ok(i64::from(behind).into())
                }
                PlayerStatExpr::IsAfraidOf {
                    player,
                    source_player,
                } => {
                    let victim = if *player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*player, cursor)?
                    };
                    let scary = if *source_player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*source_player, cursor)?
                    };
                    let afraid = !crate::variants::are_teammates(&self.seat_teams, victim, scary)
                        && self
                            .characteristics
                            .players_afraid_of_this_turn
                            .contains(&(victim, scary));
                    Ok(i64::from(afraid).into())
                }
                PlayerStatExpr::AttackedMatchingThisTurn { players, filter } => {
                    let seats = match *players {
                        crate::program::AffectedPlayers::BoundSlot(slot) => cursor
                            .map(|c| c.env.players(slot).to_vec())
                            .unwrap_or_default(),
                        crate::program::AffectedPlayers::One(role) => {
                            vec![if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            }]
                        }
                        crate::program::AffectedPlayers::EachPlayer => {
                            self.window.participants().to_vec()
                        }
                        crate::program::AffectedPlayers::EachOtherPlayer => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| p != controller)
                            .collect(),
                        crate::program::AffectedPlayers::YourTeam => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| {
                                crate::variants::are_teammates(self.seat_teams(), controller, p)
                            })
                            .collect(),
                        crate::program::AffectedPlayers::StonedPlayers => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| self.is_player_stoned(p))
                            .collect(),
                        crate::program::AffectedPlayers::EachOpponent => {
                            self.opponents_of(controller)?
                        }
                        crate::program::AffectedPlayers::OpponentsOf(role) => {
                            let base = if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            };
                            self.opponents_of(base)?
                        }
                        crate::program::AffectedPlayers::EachPlayerExcept(role) => {
                            let base = if role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(role, cursor)?
                            };
                            self.window
                                .participants()
                                .iter()
                                .copied()
                                .filter(|&p| p != base)
                                .collect()
                        }
                    };
                    let opp_vec = self.opponents_of(controller)?;
                    let mut count = 0usize;
                    for seat in seats {
                        if let Some(records) =
                            self.characteristics.attacked_records_this_turn.get(&seat)
                        {
                            count += records
                                .iter()
                                .filter(|rec| {
                                    matches_zone_move_record(
                                        **filter,
                                        rec,
                                        controller,
                                        &opp_vec,
                                        &self.seat_teams,
                                    )
                                })
                                .count();
                        }
                    }
                    Ok(RulesInteger::from_usize(count))
                }
                PlayerStatExpr::ControlledDistinctCreaturePowers(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*role, cursor)?
                    };
                    let evaluated = self.evaluated_characteristics()?;
                    let powers: BTreeSet<RulesInteger> = evaluated
                        .objects
                        .values()
                        .filter(|o| {
                            o.zone == ObjectZone::Battlefield
                                && o.controller == Some(seat)
                                && o.has_type(CardType::Creature)
                        })
                        .filter_map(|o| {
                            o.power_toughness
                                .as_ref()
                                .map(|pt| pt.derived.power.clone())
                        })
                        .collect();
                    Ok(RulesInteger::from_usize(powers.len()))
                }
                PlayerStatExpr::ControlledDistinctNames { player, filter } => {
                    let seat = if *player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*player, cursor)?
                    };
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    let ability_source = self.window.resolving().and_then(|e| match e.kind() {
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => Some(source.id()),
                        StackKind::CardSpell(id) => Some(*id),
                        _ => None,
                    });
                    let mut distinct_groups: Vec<&spellwake_contracts::names::ObjectNames> =
                        Vec::new();
                    for o in evaluated.objects.values() {
                        if o.zone == ObjectZone::Battlefield
                            && o.controller == Some(seat)
                            && self.matches_object_filter(
                                **filter,
                                o,
                                controller,
                                ability_source,
                                &excluded,
                                &evaluated,
                            )
                            && !distinct_groups
                                .iter()
                                .any(|prev| self.name_rules.shares_name(prev, &o.current_names))
                        {
                            distinct_groups.push(&o.current_names);
                        }
                    }
                    Ok(RulesInteger::from_usize(distinct_groups.len()))
                }
                PlayerStatExpr::FilteredEnteredThisTurn { player, filter } => {
                    let seat = if *player == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        self.resolving_player_at(*player, cursor)?
                    };
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    let ability_source = self.window.resolving().and_then(|e| match e.kind() {
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => Some(source.id()),
                        StackKind::CardSpell(id) => Some(*id),
                        _ => None,
                    });
                    let count = evaluated
                        .objects
                        .values()
                        .filter(|o| {
                            o.zone == ObjectZone::Battlefield
                                && o.controller == Some(seat)
                                && self
                                    .characteristics
                                    .entered_objects_this_turn
                                    .contains(&o.object)
                                && self.matches_object_filter(
                                    **filter,
                                    o,
                                    controller,
                                    ability_source,
                                    &excluded,
                                    &evaluated,
                                )
                        })
                        .count();
                    Ok(RulesInteger::from_usize(count))
                }
                PlayerStatExpr::FilteredCounterTotal { filter, kind } => {
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    let ability_source = self.window.resolving().and_then(|e| match e.kind() {
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => Some(source.id()),
                        StackKind::CardSpell(id) => Some(*id),
                        _ => None,
                    });
                    let mut total = RulesInteger::from(0);
                    for (&id, obj) in &evaluated.objects {
                        if obj.zone == ObjectZone::Battlefield
                            && self.matches_object_filter(
                                **filter,
                                obj,
                                controller,
                                ability_source,
                                &excluded,
                                &evaluated,
                            )
                        {
                            let c = match kind {
                                Some(k) => self.characteristics.permanent_counter_count(id, *k),
                                None => self.characteristics.total_permanent_counters(id),
                            };
                            total = total.plus(&c);
                        }
                    }
                    Ok(total)
                }
                PlayerStatExpr::DistinctManaValuesMatching { zone, filter } => {
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    let ability_source = self.window.resolving().and_then(|e| match e.kind() {
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => Some(source.id()),
                        StackKind::CardSpell(id) => Some(*id),
                        _ => None,
                    });
                    if matches!(
                        zone,
                        ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects
                    ) {
                        let mvs = self.collect_resolution_zone_stats(
                            *zone,
                            **filter,
                            ObjectStatKind::ManaValue,
                            controller,
                            ability_source,
                            cursor,
                            &evaluated,
                        );
                        let distinct: BTreeSet<RulesInteger> = mvs.into_iter().collect();
                        return Ok(RulesInteger::from_usize(distinct.len()));
                    }
                    let resolve_rp =
                        |rp: crate::program::ResolvingPlayer| -> Result<SeatId, EffectError> {
                            if rp == crate::program::ResolvingPlayer::Controller {
                                Ok(controller)
                            } else {
                                self.resolving_player_at(rp, cursor)
                            }
                        };
                    let target_zones: Vec<ObjectZone> = match zone {
                        ValueZone::Battlefield => vec![ObjectZone::Battlefield],
                        ValueZone::Graveyard(rp) => {
                            vec![ObjectZone::Graveyard(resolve_rp(*rp)?)]
                        }
                        ValueZone::Hand(rp) => {
                            vec![ObjectZone::Hand(resolve_rp(*rp)?)]
                        }
                        ValueZone::Library(rp) => {
                            vec![ObjectZone::Library(resolve_rp(*rp)?)]
                        }
                        ValueZone::AllGraveyards => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .map(ObjectZone::Graveyard)
                            .collect(),
                        ValueZone::AllHands => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .map(ObjectZone::Hand)
                            .collect(),
                        ValueZone::OpponentsHands => self
                            .opponents_of(controller)?
                            .into_iter()
                            .map(ObjectZone::Hand)
                            .collect(),
                        ValueZone::OpponentsGraveyards => self
                            .opponents_of(controller)?
                            .into_iter()
                            .map(ObjectZone::Graveyard)
                            .collect(),
                        ValueZone::Exile(_) | ValueZone::LinkedExile => vec![ObjectZone::Exile],
                        ValueZone::Stack => vec![ObjectZone::Stack],
                        ValueZone::Command(_) => vec![ObjectZone::Command],
                        ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                            unreachable!("handled above")
                        }
                    };
                    let owner_filter = match zone {
                        ValueZone::Exile(Some(rp)) | ValueZone::Command(Some(rp)) => {
                            Some(resolve_rp(*rp)?)
                        }
                        _ => None,
                    };
                    let linked_only = matches!(zone, ValueZone::LinkedExile);
                    let mut distinct: BTreeSet<RulesInteger> = BTreeSet::new();
                    for o in evaluated.objects.values() {
                        if !target_zones.contains(&o.zone) {
                            continue;
                        }
                        if let Some(req_owner) = owner_filter
                            && o.owner != req_owner
                        {
                            continue;
                        }
                        if linked_only
                            && !ability_source.is_some_and(|src| {
                                self.characteristics
                                    .linked_exiles
                                    .get(&src)
                                    .is_some_and(|ids| ids.contains(&o.object))
                            })
                        {
                            continue;
                        }
                        if !self.matches_object_filter(
                            **filter,
                            o,
                            controller,
                            ability_source,
                            &excluded,
                            &evaluated,
                        ) {
                            continue;
                        }
                        let mv = if o.zone == ObjectZone::Battlefield {
                            self.permanent_mana_value(o.object)
                        } else {
                            self.copiable_program(o.object).map(Program::mana_value)
                        };
                        if let Some(mv) = mv {
                            distinct.insert(mv);
                        }
                    }
                    Ok(RulesInteger::from_usize(distinct.len()))
                }
                PlayerStatExpr::DistinctCardTypesMatching { zone, filter } => {
                    let evaluated = self.evaluated_characteristics()?;
                    let excluded = BTreeSet::new();
                    let ability_source = self.window.resolving().and_then(|e| match e.kind() {
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => Some(source.id()),
                        StackKind::CardSpell(id) => Some(*id),
                        _ => None,
                    });
                    if matches!(
                        zone,
                        ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects
                    ) {
                        let cur = cursor.or_else(|| self.resolution_cursor());
                        let mut distinct: BTreeSet<CardType> = BTreeSet::new();
                        match *zone {
                            ValueZone::Bound(slot) => {
                                if let Some(c) = cur {
                                    let objs_owned = c.env.target_objects(slot);
                                    let objs = objs_owned.as_slice();
                                    let snaps = c.env.snapshots(slot);
                                    if !objs.is_empty() {
                                        for (idx, &id) in objs.iter().enumerate() {
                                            let snap = snaps
                                                .iter()
                                                .find(|s| s.object == id)
                                                .or_else(|| snaps.get(idx));
                                            if self.object_or_lki_passes_filter(
                                                Some(id),
                                                None,
                                                snap,
                                                **filter,
                                                controller,
                                                ability_source,
                                                &evaluated,
                                            ) {
                                                if let Some(live) = evaluated.get(id)
                                                    && !(snap.is_some_and(|s| {
                                                        s.zone == ObjectZone::Battlefield
                                                    }) && live.zone != ObjectZone::Battlefield)
                                                {
                                                    distinct
                                                        .extend(live.current_types.iter().copied());
                                                } else if let Some(s) = snap {
                                                    distinct.extend(s.card_types.iter().copied());
                                                }
                                            }
                                        }
                                    } else {
                                        for s in snaps {
                                            if self.snapshot_matches_filter(
                                                s,
                                                **filter,
                                                controller,
                                                ability_source,
                                            ) {
                                                distinct.extend(s.card_types.iter().copied());
                                            }
                                        }
                                    }
                                }
                            }
                            ValueZone::LastMoved => {
                                if let Some(c) = cur {
                                    let objs = &c.results.last_moved_objects;
                                    let lkis = &c.results.last_action_lki;
                                    let snaps = &c.results.last_action_snapshots;
                                    let len = objs.len().max(lkis.len()).max(snaps.len());
                                    for idx in 0..len {
                                        let id = objs.get(idx).copied();
                                        let lki = id
                                            .and_then(|oid| lkis.iter().find(|ch| ch.object == oid))
                                            .or_else(|| lkis.get(idx));
                                        let snap = id
                                            .and_then(|oid| snaps.iter().find(|s| s.object == oid))
                                            .or_else(|| snaps.get(idx));
                                        if self.object_or_lki_passes_filter(
                                            id,
                                            lki,
                                            snap,
                                            **filter,
                                            controller,
                                            ability_source,
                                            &evaluated,
                                        ) {
                                            if let Some(oid) = id
                                                && let Some(live) = evaluated.get(oid)
                                                && !((lki.is_some_and(|ch| {
                                                    ch.zone == ObjectZone::Battlefield
                                                }) || snap.is_some_and(|s| {
                                                    s.zone == ObjectZone::Battlefield
                                                })) && live.zone != ObjectZone::Battlefield)
                                            {
                                                distinct.extend(live.current_types.iter().copied());
                                            } else if let Some(ch) = lki {
                                                distinct.extend(ch.current_types.iter().copied());
                                            } else if let Some(s) = snap {
                                                distinct.extend(s.card_types.iter().copied());
                                            }
                                        }
                                    }
                                }
                            }
                            ValueZone::TriggerSubjects => {
                                if let Some(binding) = cur
                                    .and_then(|c| self.execution_bindings(c.entry))
                                    .and_then(|b| b.trigger.as_ref())
                                {
                                    for member in binding.causes.members() {
                                        match &member.related {
                                            crate::occurrence::TriggerRelated::DeclaredSubtypeAttackers(ids)
                                            | crate::occurrence::TriggerRelated::AttackGroup {
                                                creatures: ids,
                                                ..
                                            } => {
                                                for &id in ids {
                                                    if let Some(live) = evaluated.get(id)
                                                        && self.matches_object_filter(
                                                            **filter,
                                                            live,
                                                            controller,
                                                            ability_source,
                                                            &excluded,
                                                            &evaluated,
                                                        )
                                                    {
                                                        distinct.extend(
                                                            live.current_types.iter().copied(),
                                                        );
                                                    }
                                                }
                                            }
                                            crate::occurrence::TriggerRelated::ZoneChange {
                                                before,
                                                after,
                                            } => {
                                                let left_bf =
                                                    before.object.zone() == ObjectZone::Battlefield
                                                        && after.object.zone()
                                                            != ObjectZone::Battlefield;
                                                if left_bf {
                                                    if filter.matches_appearance_with_teams(
                                                        &binding.source,
                                                        controller,
                                                        before,
                                                        &self.characteristics.seat_teams,
                                                    ) {
                                                        distinct
                                                            .extend(before.types.iter().copied());
                                                    }
                                                } else if let Some(live) =
                                                    evaluated.get(after.object.id())
                                                {
                                                    if self.matches_object_filter(
                                                        **filter,
                                                        live,
                                                        controller,
                                                        ability_source,
                                                        &excluded,
                                                        &evaluated,
                                                    ) {
                                                        distinct.extend(
                                                            live.current_types.iter().copied(),
                                                        );
                                                    }
                                                } else if filter.matches_appearance_with_teams(
                                                    &binding.source,
                                                    controller,
                                                    after,
                                                    &self.characteristics.seat_teams,
                                                ) {
                                                    distinct.extend(after.types.iter().copied());
                                                }
                                            }
                                            crate::occurrence::TriggerRelated::TokenCreated {
                                                after,
                                                ..
                                            } => {
                                                if let Some(live) = evaluated.get(after.object.id())
                                                {
                                                    if self.matches_object_filter(
                                                        **filter,
                                                        live,
                                                        controller,
                                                        ability_source,
                                                        &excluded,
                                                        &evaluated,
                                                    ) {
                                                        distinct.extend(
                                                            live.current_types.iter().copied(),
                                                        );
                                                    }
                                                } else if filter.matches_appearance_with_teams(
                                                    &binding.source,
                                                    controller,
                                                    after,
                                                    &self.characteristics.seat_teams,
                                                ) {
                                                    distinct.extend(after.types.iter().copied());
                                                }
                                            }
                                            crate::occurrence::TriggerRelated::Discard {
                                                before,
                                                after,
                                                ..
                                            } => {
                                                if let Some(live) = evaluated.get(after.object.id())
                                                {
                                                    if self.matches_object_filter(
                                                        **filter,
                                                        live,
                                                        controller,
                                                        ability_source,
                                                        &excluded,
                                                        &evaluated,
                                                    ) {
                                                        distinct.extend(
                                                            live.current_types.iter().copied(),
                                                        );
                                                    }
                                                } else if filter.matches_appearance_with_teams(
                                                    &binding.source,
                                                    controller,
                                                    before,
                                                    &self.characteristics.seat_teams,
                                                ) {
                                                    distinct.extend(before.types.iter().copied());
                                                }
                                            }
                                            crate::occurrence::TriggerRelated::SpellCast(cast) => {
                                                if let Some(live) =
                                                    evaluated.get(cast.spell().object.id())
                                                {
                                                    if self.matches_object_filter(
                                                        **filter,
                                                        live,
                                                        controller,
                                                        ability_source,
                                                        &excluded,
                                                        &evaluated,
                                                    ) {
                                                        distinct.extend(
                                                            live.current_types.iter().copied(),
                                                        );
                                                    }
                                                } else if filter.matches_appearance_with_teams(
                                                    &binding.source,
                                                    controller,
                                                    cast.spell(),
                                                    &self.characteristics.seat_teams,
                                                ) {
                                                    distinct.extend(
                                                        cast.spell().types.iter().copied(),
                                                    );
                                                }
                                            }
                                            _ => {
                                                if let Some(id) = member.subject_object_id()
                                                    && let Some(live) = evaluated.get(id)
                                                    && self.matches_object_filter(
                                                        **filter,
                                                        live,
                                                        controller,
                                                        ability_source,
                                                        &excluded,
                                                        &evaluated,
                                                    )
                                                {
                                                    distinct
                                                        .extend(live.current_types.iter().copied());
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                        return Ok(RulesInteger::from_usize(distinct.len()));
                    }
                    let resolve_rp =
                        |rp: crate::program::ResolvingPlayer| -> Result<SeatId, EffectError> {
                            if rp == crate::program::ResolvingPlayer::Controller {
                                Ok(controller)
                            } else {
                                self.resolving_player_at(rp, cursor)
                            }
                        };
                    let target_zones: Vec<ObjectZone> = match zone {
                        ValueZone::Battlefield => vec![ObjectZone::Battlefield],
                        ValueZone::Graveyard(rp) => {
                            vec![ObjectZone::Graveyard(resolve_rp(*rp)?)]
                        }
                        ValueZone::Hand(rp) => {
                            vec![ObjectZone::Hand(resolve_rp(*rp)?)]
                        }
                        ValueZone::Library(rp) => {
                            vec![ObjectZone::Library(resolve_rp(*rp)?)]
                        }
                        ValueZone::AllGraveyards => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .map(ObjectZone::Graveyard)
                            .collect(),
                        ValueZone::AllHands => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .map(ObjectZone::Hand)
                            .collect(),
                        ValueZone::OpponentsHands => self
                            .opponents_of(controller)?
                            .into_iter()
                            .map(ObjectZone::Hand)
                            .collect(),
                        ValueZone::OpponentsGraveyards => self
                            .opponents_of(controller)?
                            .into_iter()
                            .map(ObjectZone::Graveyard)
                            .collect(),
                        ValueZone::Exile(_) | ValueZone::LinkedExile => vec![ObjectZone::Exile],
                        ValueZone::Stack => vec![ObjectZone::Stack],
                        ValueZone::Command(_) => vec![ObjectZone::Command],
                        ValueZone::Bound(_) | ValueZone::LastMoved | ValueZone::TriggerSubjects => {
                            unreachable!("handled above")
                        }
                    };
                    let owner_filter = match zone {
                        ValueZone::Exile(Some(rp)) | ValueZone::Command(Some(rp)) => {
                            Some(resolve_rp(*rp)?)
                        }
                        _ => None,
                    };
                    let linked_only = matches!(zone, ValueZone::LinkedExile);
                    let mut distinct: BTreeSet<CardType> = BTreeSet::new();
                    for o in evaluated.objects.values() {
                        if !target_zones.contains(&o.zone) {
                            continue;
                        }
                        if let Some(req_owner) = owner_filter
                            && o.owner != req_owner
                        {
                            continue;
                        }
                        if linked_only
                            && !ability_source.is_some_and(|src| {
                                self.characteristics
                                    .linked_exiles
                                    .get(&src)
                                    .is_some_and(|ids| ids.contains(&o.object))
                                    || self
                                        .characteristics
                                        .imprinted_cards
                                        .get(&src)
                                        .is_some_and(|ids| ids.contains(&o.object))
                                    || self
                                        .characteristics
                                        .ability_donors_in_exile
                                        .get(&src)
                                        .is_some_and(|ids| ids.contains(&o.object))
                            })
                        {
                            continue;
                        }
                        if !self.matches_object_filter(
                            **filter,
                            o,
                            controller,
                            ability_source,
                            &excluded,
                            &evaluated,
                        ) {
                            continue;
                        }
                        distinct.extend(o.current_types.iter().copied());
                    }
                    Ok(RulesInteger::from_usize(distinct.len()))
                }
                PlayerStatExpr::PlayerCounterTotal { players, kind } => {
                    let seats: Vec<SeatId> = match players {
                        crate::program::AffectedPlayers::BoundSlot(slot) => cursor
                            .map(|c| c.env.players(*slot).to_vec())
                            .unwrap_or_default(),
                        crate::program::AffectedPlayers::EachPlayer => {
                            self.window.participants().to_vec()
                        }
                        crate::program::AffectedPlayers::EachOpponent => {
                            self.opponents_of(controller)?
                        }
                        crate::program::AffectedPlayers::EachOtherPlayer => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| p != controller)
                            .collect(),
                        crate::program::AffectedPlayers::YourTeam => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| {
                                crate::variants::are_teammates(self.seat_teams(), controller, p)
                            })
                            .collect(),
                        crate::program::AffectedPlayers::StonedPlayers => self
                            .window
                            .participants()
                            .iter()
                            .copied()
                            .filter(|&p| self.is_player_stoned(p))
                            .collect(),
                        crate::program::AffectedPlayers::One(role) => {
                            let seat = if *role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(*role, cursor)?
                            };
                            vec![seat]
                        }
                        crate::program::AffectedPlayers::OpponentsOf(role) => {
                            let base = if *role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(*role, cursor)?
                            };
                            self.opponents_of(base)?
                        }
                        crate::program::AffectedPlayers::EachPlayerExcept(role) => {
                            let base = if *role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(*role, cursor)?
                            };
                            self.window
                                .participants()
                                .iter()
                                .copied()
                                .filter(|&p| p != base)
                                .collect()
                        }
                    };
                    let mut total = RulesInteger::from(0);
                    for seat in seats {
                        let count = match kind {
                            Some(k) => self.player_counters_of_kind(seat, *k),
                            None => self.player_total_counters(seat),
                        };
                        total = total.plus(&count);
                    }
                    Ok(total)
                }
                PlayerStatExpr::OtherSpellsCastManaValueThisTurn => {
                    let total = self
                        .characteristics
                        .other_spells_mv_this_turn
                        .get(&controller)
                        .copied()
                        .unwrap_or(0);
                    let own_mv = self
                        .window
                        .resolving()
                        .filter(|entry| {
                            entry.controller() == controller
                                && matches!(entry.kind(), StackKind::CardSpell(_))
                        })
                        .and_then(|entry| self.entry_spell_mana_value(entry.id()))
                        .and_then(|mv| mv.to_usize())
                        .map_or(0u32, |n| u32::try_from(n).unwrap_or(u32::MAX));
                    Ok(i64::from(total.saturating_sub(own_mv)).into())
                }
                PlayerStatExpr::OpponentsDealtDamageThisTurn(role) => {
                    let seat = if *role == crate::program::ResolvingPlayer::Controller {
                        controller
                    } else {
                        match self.resolving_player_identity_at(*role, cursor) {
                            Ok(seat) => seat,
                            Err(_) => return Ok(0.into()),
                        }
                    };
                    let count = self
                        .opponents_of(seat)?
                        .into_iter()
                        .filter(|opp| {
                            self.characteristics
                                .players_dealt_damage_this_turn
                                .contains(opp)
                        })
                        .count();
                    Ok(RulesInteger::from_usize(count))
                }
                _ => self.eval_via_world_at(
                    controller,
                    expr,
                    resolve_ability_source(),
                    step_override,
                    cursor,
                ),
            },
            ValueExpr::ObjectMatches { subject, filter } => {
                let (clause_a, _) = filter.clauses();
                let matched = match subject {
                    MatchObjectRef::RevealedTop => {
                        if let Some(card_id) = cursor.and_then(|c| c.results.revealed_top_card) {
                            let evaluated = self.evaluated_characteristics()?;
                            if let Some(view) = evaluated.get(card_id) {
                                let excluded = BTreeSet::new();
                                self.matches_object_filter(
                                    **filter,
                                    view,
                                    controller,
                                    resolve_ability_source(),
                                    &excluded,
                                    &evaluated,
                                )
                            } else {
                                cursor.is_some_and(|c| {
                                    !c.results.revealed_top_types.is_empty()
                                        && filter.any_clause(|cl| {
                                            cl.any_types.matches_any(&c.results.revealed_top_types)
                                        })
                                })
                            }
                        } else {
                            cursor.is_some_and(|c| {
                                !c.results.revealed_top_types.is_empty()
                                    && filter.any_clause(|cl| {
                                        cl.any_types.matches_any(&c.results.revealed_top_types)
                                    })
                            })
                        }
                    }
                    MatchObjectRef::DiscardedCard => cursor.is_some_and(|c| {
                        !c.results.discarded_types.is_empty()
                            && filter.any_clause(|cl| {
                                cl.any_types.matches_any(&c.results.discarded_types)
                            })
                    }),
                    MatchObjectRef::MovedLibraryCard => {
                        let c = cursor.ok_or(EffectError::WrongResolutionFrame)?;
                        !c.results.moved_library_types.is_empty()
                            && filter.any_clause(|cl| {
                                cl.any_types.matches_any(&c.results.moved_library_types)
                            })
                    }
                    MatchObjectRef::DestructionTarget => {
                        let SubtypeFilter::Has(kind) = clause_a.subtypes else {
                            return Err(EffectError::InconsistentProgram);
                        };
                        cursor
                            .is_some_and(|c| c.results.destruction_target_subtypes.contains(&kind))
                    }
                    MatchObjectRef::DyingCreature => {
                        let SubtypeFilter::Has(kind) = clause_a.subtypes else {
                            return Err(EffectError::InconsistentProgram);
                        };
                        let binding = self
                            .window
                            .resolving()
                            .and_then(|entry| self.execution_bindings(entry.id()))
                            .and_then(|bindings| bindings.trigger.as_ref())
                            .ok_or(EffectError::InconsistentProgram)?;
                        let [member] = binding.causes.members() else {
                            return Err(EffectError::InconsistentProgram);
                        };
                        let crate::occurrence::TriggerRelated::ZoneChange { before, .. } =
                            &member.related
                        else {
                            return Err(EffectError::InconsistentProgram);
                        };
                        before.is_creature() && before.creature_subtypes.contains(&kind)
                    }
                    MatchObjectRef::SacrificedCreature => {
                        let entry = self
                            .window
                            .resolving()
                            .ok_or(EffectError::WrongResolutionFrame)?;
                        let Some(StackPayload::Instructions(payload)) =
                            self.payloads.get(&entry.id())
                        else {
                            return Err(EffectError::InconsistentProgram);
                        };
                        if let Some(lki) = payload
                            .sacrificed_lki
                            .as_deref()
                            .or_else(|| cursor.and_then(|c| c.results.last_action_lki.first()))
                        {
                            let evaluated = self.evaluated_characteristics()?;
                            let excluded = BTreeSet::new();
                            self.matches_object_filter(
                                **filter,
                                lki,
                                controller,
                                resolve_ability_source(),
                                &excluded,
                                &evaluated,
                            )
                        } else if let SubtypeFilter::Has(kind) = clause_a.subtypes {
                            payload.sacrificed_creature_subtypes.contains(&kind)
                        } else {
                            false
                        }
                    }
                    MatchObjectRef::AbilitySource => {
                        let source_id =
                            resolve_ability_source().ok_or(EffectError::InconsistentProgram)?;
                        let evaluated = self.evaluated_characteristics()?;
                        let excluded = BTreeSet::new();
                        evaluated
                            .get(source_id)
                            .or_else(|| self.resolving_source_lki(source_id))
                            .is_some_and(|permanent| {
                                self.matches_object_filter(
                                    **filter,
                                    permanent,
                                    controller,
                                    Some(source_id),
                                    &excluded,
                                    &evaluated,
                                )
                            })
                    }
                    MatchObjectRef::TargetObject => {
                        let entry = self
                            .window
                            .resolving()
                            .ok_or(EffectError::WrongResolutionFrame)?;
                        let evaluated = self.evaluated_characteristics()?;
                        let excluded = BTreeSet::new();
                        match self.instruction_target(entry)?.choice().target {
                            TargetRef::Object(object) => {
                                evaluated.get(object).is_some_and(|permanent| {
                                    self.matches_object_filter(
                                        **filter, permanent, controller, None, &excluded,
                                        &evaluated,
                                    )
                                })
                            }
                            TargetRef::Stack(sid) => {
                                if let Some(se) =
                                    self.window.entries().iter().find(|se| se.id() == sid)
                                {
                                    filter.any_clause(|c| {
                                        if let Some(req) = c.target_requirement
                                            && !self.stack_entry_matches_target_requirement(
                                                se, req, controller, &evaluated,
                                            )
                                        {
                                            return false;
                                        }
                                        let single = crate::program::ObjectFilter::Clause(*c);
                                        match se.kind() {
                                            crate::stack_window::StackKind::CardSpell(card_id) => {
                                                self.object_passes_filter(
                                                    *card_id, single, controller, None, &evaluated,
                                                )
                                            }
                                            crate::stack_window::StackKind::SpellCopy {
                                                ..
                                            } => self.stack_copiable_traits(sid).is_some_and(
                                                |traits| {
                                                    single
                                                        .matches_card_types_only(traits.card_types)
                                                },
                                            ),
                                            _ => false,
                                        }
                                    })
                                } else {
                                    // LKI fallback for spells countered earlier in this resolution
                                    // (e.g. "Counter up to one target spell. If a spell is countered
                                    // this way, ...").
                                    self.resolution_cursor().is_some_and(|cursor| {
                                        cursor.results.last_action_succeeded
                                            && cursor.results.counter_target_entry == Some(sid)
                                            && (filter.any_clause(|c| {
                                                *c == crate::program::ObjectClause::any()
                                            }) || cursor
                                                .results
                                                .counter_target_card
                                                .is_some_and(|card_id| {
                                                    self.object_passes_filter(
                                                        card_id, **filter, controller, None,
                                                        &evaluated,
                                                    )
                                                }))
                                    })
                                }
                            }
                            TargetRef::Player(_) => false,
                        }
                    }
                    MatchObjectRef::TriggerSubject => {
                        let binding = cursor
                            .and_then(|c| self.execution_bindings(c.entry))
                            .and_then(|b| b.trigger.as_ref())
                            .ok_or(EffectError::InconsistentProgram)?;
                        let evaluated = self.evaluated_characteristics()?;
                        let excluded = BTreeSet::new();
                        let source_id = resolve_ability_source();
                        let first_member = binding.causes.members().first();
                        // CR 603.10 / 608.2h: for leaves-the-battlefield triggers checking
                        // battlefield-only states (attacking, blocking, tapped, counters, etc.),
                        // evaluate against the pre-departure LKI appearance.
                        if let Some(crate::occurrence::TriggerRelated::ZoneChange { before, after }) =
                            first_member.map(|m| &m.related)
                            && before.object.zone() == ObjectZone::Battlefield
                            && after.object.zone() != ObjectZone::Battlefield
                        {
                            let snap = self.snapshot_from_appearance(before);
                            self.snapshot_matches_filter(&snap, **filter, controller, source_id)
                        } else {
                            first_member
                                .and_then(|m| m.subject_object_id())
                                .and_then(|id| evaluated.get(id))
                                .is_some_and(|permanent| {
                                    self.matches_object_filter(
                                        **filter, permanent, controller, source_id, &excluded,
                                        &evaluated,
                                    )
                                })
                        }
                    }
                    MatchObjectRef::AttachedHost => {
                        let source_id =
                            resolve_ability_source().ok_or(EffectError::InconsistentProgram)?;
                        let evaluated = self.evaluated_characteristics()?;
                        let excluded = BTreeSet::new();
                        let host_opt = self.attachment_host_for_ability(source_id);
                        if let Some(TargetRef::Object(host)) = host_opt
                            && let Some(permanent) = evaluated.get(host)
                        {
                            self.matches_object_filter(
                                **filter,
                                permanent,
                                controller,
                                Some(source_id),
                                &excluded,
                                &evaluated,
                            )
                        } else {
                            // LKI fallback (CR 603.10a / 608.2h): when the attached host has
                            // already left the battlefield (e.g. a dies trigger's intervening-if
                            // re-checked on resolution), match against the pre-departure
                            // SupportedAppearance recorded in the trigger cause.
                            let trigger_before = cursor
                                .and_then(|c| self.execution_bindings(c.entry))
                                .or_else(|| {
                                    self.window
                                        .resolving()
                                        .and_then(|entry| self.execution_bindings(entry.id()))
                                })
                                .and_then(|b| b.trigger.as_ref())
                                .and_then(|t| {
                                    let expected_host = host_opt.or(t.source.attached_to);
                                    t.causes.members().iter().find_map(|m| match &m.related {
                                        crate::occurrence::TriggerRelated::ZoneChange {
                                            before,
                                            ..
                                        } if expected_host
                                            == Some(TargetRef::Object(before.object.id())) =>
                                        {
                                            Some(before)
                                        }
                                        _ => None,
                                    })
                                });
                            trigger_before.is_some_and(|before| {
                                let snap = self.snapshot_from_appearance(before);
                                self.object_or_lki_passes_filter(
                                    Some(before.object.id()),
                                    None,
                                    Some(&snap),
                                    **filter,
                                    controller,
                                    Some(source_id),
                                    &evaluated,
                                )
                            })
                        }
                    }
                    MatchObjectRef::LastAffected
                    | MatchObjectRef::LastMovedToGraveyard
                    | MatchObjectRef::LastMovedToExile
                    | MatchObjectRef::LastMovedToHand
                    | MatchObjectRef::LastMovedToBattlefield => {
                        let evaluated = self.evaluated_characteristics()?;
                        let excluded = BTreeSet::new();
                        let source_id = resolve_ability_source();
                        let check_zone = |zone: ObjectZone| match subject {
                            MatchObjectRef::LastAffected => true,
                            MatchObjectRef::LastMovedToGraveyard => {
                                matches!(zone, ObjectZone::Graveyard(_))
                            }
                            MatchObjectRef::LastMovedToExile => zone == ObjectZone::Exile,
                            MatchObjectRef::LastMovedToHand => matches!(zone, ObjectZone::Hand(_)),
                            MatchObjectRef::LastMovedToBattlefield => {
                                zone == ObjectZone::Battlefield
                            }
                            _ => true,
                        };
                        cursor.is_some_and(|c| {
                            let candidates = if !c.results.last_moved_objects.is_empty() {
                                c.results.last_moved_objects.as_slice()
                            } else if !c.results.destroyed_cards_to_graveyard.is_empty() {
                                c.results.destroyed_cards_to_graveyard.as_slice()
                            } else {
                                &[]
                            };
                            candidates.iter().any(|&id| {
                                evaluated.get(id).is_some_and(|permanent| {
                                    check_zone(permanent.zone)
                                        && self.matches_object_filter(
                                            **filter, permanent, controller, source_id, &excluded,
                                            &evaluated,
                                        )
                                })
                            })
                        })
                    }
                    MatchObjectRef::LibraryTop(role) | MatchObjectRef::GraveyardTop(role) => {
                        let seat = if *role == crate::program::ResolvingPlayer::Controller {
                            controller
                        } else {
                            self.resolving_player_at(*role, cursor)?
                        };
                        let top_id = if matches!(subject, MatchObjectRef::GraveyardTop(_)) {
                            self.window.cards().graveyard(seat).first().copied()
                        } else {
                            self.window.cards().library(seat).first().copied()
                        };
                        let Some(top_id) = top_id else {
                            return Ok(0.into());
                        };
                        let evaluated = self.evaluated_characteristics()?;
                        let excluded = BTreeSet::new();
                        let source_id = resolve_ability_source();
                        evaluated.get(top_id).is_some_and(|card| {
                            self.matches_object_filter(
                                **filter, card, controller, source_id, &excluded, &evaluated,
                            )
                        })
                    }
                };
                Ok(i64::from(matched).into())
            }
            ValueExpr::EventValue(kind) => match kind {
                EventValueKind::AttackGroupCount => {
                    let trigger = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref());
                    let count = trigger.map_or(0usize, |t| {
                        t.causes
                            .members()
                            .iter()
                            .map(|m| match &m.related {
                                crate::occurrence::TriggerRelated::AttackGroup {
                                    creatures,
                                    ..
                                } => creatures.len(),
                                _ => 0,
                            })
                            .sum()
                    });
                    Ok(RulesInteger::from_usize(count))
                }
                EventValueKind::ManaPaidForTax => {
                    let amount = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .map(|t| {
                            t.causes
                                .members()
                                .iter()
                                .fold(RulesInteger::from(0), |acc, m| {
                                    if let crate::occurrence::TriggerRelated::ReflexiveTrigger {
                                        chosen_x: Some(paid),
                                        ..
                                    } = &m.related
                                    {
                                        acc.plus(paid)
                                    } else {
                                        acc
                                    }
                                })
                        })
                        .unwrap_or_else(|| 0.into());
                    Ok(amount)
                }
                EventValueKind::ChosenX => {
                    let Some(entry) = explicit_entry.or_else(|| {
                        self.window
                            .resolving()
                            .filter(|entry| cursor.is_none_or(|c| c.entry == entry.id()))
                    }) else {
                        return Ok(explicit_source
                            .and_then(|id| self.characteristics.cast_summaries.get(&id))
                            .and_then(|s| s.chosen_x.clone())
                            .unwrap_or_else(|| 0.into()));
                    };
                    if let Some(x) = entry.chosen_x() {
                        return Ok(x.clone());
                    }
                    if let Some(binding) = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                    {
                        if let [member] = binding.causes.members() {
                            match &member.related {
                                crate::occurrence::TriggerRelated::ZoneChange { before, after } => {
                                    if let Some(x) = before
                                        .spell_x
                                        .clone()
                                        .or_else(|| {
                                            self.characteristics
                                                .cast_summaries
                                                .get(&after.object.id())
                                                .and_then(|s| s.chosen_x.clone())
                                        })
                                        .or_else(|| {
                                            self.characteristics
                                                .cast_summaries
                                                .get(&before.object.id())
                                                .and_then(|s| s.chosen_x.clone())
                                        })
                                    {
                                        return Ok(x);
                                    }
                                    return Ok(0.into());
                                }
                                crate::occurrence::TriggerRelated::Discard { before, .. } => {
                                    return Ok(before.spell_x.clone().unwrap_or_else(|| 0.into()));
                                }
                                crate::occurrence::TriggerRelated::TokenCreated {
                                    after, ..
                                } => {
                                    return Ok(self
                                        .characteristics
                                        .cast_summaries
                                        .get(&after.object.id())
                                        .and_then(|s| s.chosen_x.clone())
                                        .unwrap_or_else(|| 0.into()));
                                }
                                crate::occurrence::TriggerRelated::SpellCast(cast) => {
                                    let x = cast
                                        .spell()
                                        .spell_x
                                        .clone()
                                        .or_else(|| {
                                            self.characteristics
                                                .cast_summaries
                                                .get(&cast.spell().object.id())
                                                .and_then(|s| s.chosen_x.clone())
                                        })
                                        .or_else(|| {
                                            self.window
                                                .entries()
                                                .iter()
                                                .find(|e| e.id() == cast.entry())
                                                .and_then(|e| e.chosen_x().cloned())
                                        });
                                    return Ok(x.unwrap_or_else(|| 0.into()));
                                }
                                crate::occurrence::TriggerRelated::ReflexiveTrigger {
                                    chosen_x: Some(x),
                                    ..
                                } => {
                                    return Ok(x.clone());
                                }
                                crate::occurrence::TriggerRelated::StatusChange(sc) => {
                                    if let Some(x) = self
                                        .characteristics
                                        .cast_summaries
                                        .get(&sc.after.id())
                                        .and_then(|s| s.chosen_x.clone())
                                    {
                                        return Ok(x);
                                    }
                                }
                                crate::occurrence::TriggerRelated::StateTriggerSource(obj) => {
                                    if let Some(x) = self.characteristics.monstrous_x.get(obj) {
                                        return Ok(x.clone());
                                    }
                                }
                                _ => {}
                            }
                        }
                        if let Some(x) = self
                            .characteristics
                            .cast_summaries
                            .get(&binding.source.object.id())
                            .and_then(|s| s.chosen_x.clone())
                        {
                            return Ok(x);
                        }
                    }
                    Ok(0.into())
                }
                EventValueKind::EnteredKickerX => {
                    let binding = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let [member] = binding.causes.members() else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let crate::occurrence::TriggerRelated::ZoneChange { before, .. } =
                        &member.related
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    Ok(before.spell_x.clone().unwrap_or_else(|| 0.into()))
                }
                EventValueKind::EnteredKickerCount(index) => {
                    let binding = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let [member] = binding.causes.members() else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let crate::occurrence::TriggerRelated::ZoneChange { before, .. } =
                        &member.related
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    Ok(before
                        .kicker_choices
                        .get(index)
                        .cloned()
                        .unwrap_or_else(|| 0.into()))
                }
                EventValueKind::KickerCount(index) => {
                    if let Some(entry) = explicit_entry.or_else(|| self.window.resolving()) {
                        match entry.kind() {
                            StackKind::CardSpell(_) | StackKind::SpellCopy { .. } => {
                                return Ok(entry
                                    .kicker_choices()
                                    .get(index)
                                    .cloned()
                                    .unwrap_or_else(|| 0.into()));
                            }
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => {
                                let src_id = explicit_source.unwrap_or_else(|| source.id());
                                if let Some(count) = self
                                    .characteristics
                                    .kicker_counts
                                    .get(&src_id)
                                    .and_then(|m| m.get(index))
                                {
                                    return Ok(count.clone());
                                }
                                if let Some(count) = cursor
                                    .and_then(|c| self.execution_bindings(c.entry))
                                    .and_then(|b| b.trigger.as_ref())
                                    .and_then(|binding| {
                                        let [member] = binding.causes.members() else {
                                            return None;
                                        };
                                        let crate::occurrence::TriggerRelated::ZoneChange {
                                            before,
                                            ..
                                        } = &member.related
                                        else {
                                            return None;
                                        };
                                        before.kicker_choices.get(index)
                                    })
                                {
                                    return Ok(count.clone());
                                }
                                return Ok(
                                    if *index == 0 && self.characteristics.kicked.contains(&src_id)
                                    {
                                        1.into()
                                    } else {
                                        0.into()
                                    },
                                );
                            }
                            _ => {}
                        }
                    }
                    if let Some(src_id) = explicit_source {
                        Ok(self
                            .characteristics
                            .kicker_counts
                            .get(&src_id)
                            .and_then(|m| m.get(index))
                            .cloned()
                            .unwrap_or_else(|| {
                                if *index == 0 && self.characteristics.kicked.contains(&src_id) {
                                    1.into()
                                } else {
                                    0.into()
                                }
                            }))
                    } else {
                        Ok(0.into())
                    }
                }
                EventValueKind::PaidAlternative => {
                    let src_id = explicit_source.or_else(|| {
                        self.window.resolving().and_then(|e| match e.kind() {
                            StackKind::CardSpell(id) => Some(*id),
                            StackKind::ActivatedAbility { source, .. }
                            | StackKind::TriggeredAbility { source, .. } => Some(source.id()),
                            _ => None,
                        })
                    });
                    let paid = self.window.resolving().is_some_and(|entry| {
                        entry.paid_conditional_cost() || entry.cast_summary().paid_alternative
                    }) || src_id.is_some_and(|id| {
                        self.characteristics.paid_alternative_objects.contains(&id)
                            || self
                                .characteristics
                                .cast_summaries
                                .get(&id)
                                .is_some_and(|s| s.paid_alternative)
                    });
                    Ok(i64::from(paid).into())
                }
                EventValueKind::Escaped => {
                    let src_id = explicit_source.or_else(|| {
                        self.window.resolving().and_then(|e| match e.kind() {
                            StackKind::CardSpell(id) => Some(*id),
                            StackKind::ActivatedAbility { source, .. }
                            | StackKind::TriggeredAbility { source, .. } => Some(source.id()),
                            _ => None,
                        })
                    });
                    let escaped = self
                        .window
                        .resolving()
                        .is_some_and(|entry| entry.cast_summary().cast_with_escape)
                        || src_id.is_some_and(|id| {
                            self.characteristics
                                .cast_summaries
                                .get(&id)
                                .is_some_and(|s| s.cast_with_escape)
                        });
                    Ok(i64::from(escaped).into())
                }
                EventValueKind::Bargained => {
                    let bargained = if let Some(id) = explicit_source {
                        match self.window.resolving() {
                            Some(entry) if matches!(entry.kind(), StackKind::CardSpell(s) if *s == id) => {
                                entry.bargained() || entry.cast_summary().bargained
                            }
                            _ => self
                                .characteristics
                                .cast_summaries
                                .get(&id)
                                .is_some_and(|s| s.bargained),
                        }
                    } else {
                        self.window
                            .resolving()
                            .is_some_and(|entry| match entry.kind() {
                                StackKind::CardSpell(_) | StackKind::SpellCopy { .. } => {
                                    entry.bargained() || entry.cast_summary().bargained
                                }
                                StackKind::ActivatedAbility { source }
                                | StackKind::TriggeredAbility { source } => self
                                    .characteristics
                                    .cast_summaries
                                    .get(&source.id())
                                    .is_some_and(|s| s.bargained),
                                _ => false,
                            })
                    };
                    Ok(i64::from(bargained).into())
                }
                EventValueKind::CastDuringOwnMain => {
                    let during_main = if let Some(id) = explicit_source {
                        match self.window.resolving() {
                            Some(entry) if matches!(entry.kind(), StackKind::CardSpell(s) if *s == id) => {
                                entry.controller_cast_during_own_main()
                                    || entry.cast_summary().cast_during_own_main
                            }
                            _ => self
                                .characteristics
                                .cast_summaries
                                .get(&id)
                                .is_some_and(|s| s.cast_during_own_main),
                        }
                    } else {
                        self.window
                            .resolving()
                            .is_some_and(|entry| match entry.kind() {
                                StackKind::CardSpell(_) | StackKind::SpellCopy { .. } => {
                                    entry.controller_cast_during_own_main()
                                        || entry.cast_summary().cast_during_own_main
                                }
                                StackKind::ActivatedAbility { source }
                                | StackKind::TriggeredAbility { source } => self
                                    .characteristics
                                    .cast_summaries
                                    .get(&source.id())
                                    .is_some_and(|s| s.cast_during_own_main),
                                _ => false,
                            })
                    };
                    Ok(i64::from(during_main).into())
                }
                EventValueKind::CastFromGraveyard => {
                    let v = if let Some(id) = explicit_source {
                        match self.window.resolving() {
                            Some(entry) if matches!(entry.kind(), StackKind::CardSpell(s) if *s == id) => {
                                entry.cast_from_graveyard
                                    || entry.cast_summary().cast_from_graveyard
                            }
                            _ => self
                                .characteristics
                                .cast_summaries
                                .get(&id)
                                .is_some_and(|s| s.cast_from_graveyard),
                        }
                    } else {
                        let entry = self
                            .window
                            .resolving()
                            .ok_or(EffectError::WrongResolutionFrame)?;
                        match entry.kind() {
                            StackKind::CardSpell(_) | StackKind::SpellCopy { .. } => {
                                entry.cast_from_graveyard
                                    || entry.cast_summary().cast_from_graveyard
                            }
                            StackKind::ActivatedAbility { source }
                            | StackKind::TriggeredAbility { source } => self
                                .characteristics
                                .cast_summaries
                                .get(&source.id())
                                .is_some_and(|s| s.cast_from_graveyard),
                            _ => false,
                        }
                    };
                    Ok(i64::from(v).into())
                }
                EventValueKind::ManaSpentToCast
                | EventValueKind::ColorsSpentToCast
                | EventValueKind::ManaTypeSpentToCast(_)
                | EventValueKind::ManaSpentFromTrait {
                    triggering_spell: false,
                    ..
                }
                | EventValueKind::CastFromOutsideHand
                | EventValueKind::CastFromExile
                | EventValueKind::GiftPromised
                | EventValueKind::Cleaved
                | EventValueKind::EvidenceCollected
                | EventValueKind::AdditionalCostPaid => {
                    let summary = if let Some(id) = explicit_source {
                        match self.window.resolving() {
                            Some(entry) if matches!(entry.kind(), StackKind::CardSpell(s) if *s == id) => {
                                Some(entry.cast_summary())
                            }
                            _ => self.characteristics.cast_summaries.get(&id),
                        }
                    } else {
                        self.window
                            .resolving()
                            .and_then(|entry| match entry.kind() {
                                StackKind::CardSpell(_) | StackKind::SpellCopy { .. } => {
                                    Some(entry.cast_summary())
                                }
                                StackKind::ActivatedAbility { source }
                                | StackKind::TriggeredAbility { source } => {
                                    self.characteristics.cast_summaries.get(&source.id())
                                }
                                _ => None,
                            })
                    };
                    let val: RulesInteger = match kind {
                        EventValueKind::ManaSpentToCast => {
                            summary.map_or_else(|| 0.into(), |s| s.total_mana.clone())
                        }
                        EventValueKind::ColorsSpentToCast => summary.map_or_else(
                            || 0.into(),
                            |s| RulesInteger::from_usize(s.colors_spent.len()),
                        ),
                        EventValueKind::ManaTypeSpentToCast(mt) => summary
                            .and_then(|s| s.mana_by_type.get(mt))
                            .cloned()
                            .unwrap_or_else(|| 0.into()),
                        EventValueKind::ManaSpentFromTrait {
                            source,
                            triggering_spell: false,
                        } => {
                            let ability_source = explicit_source.or_else(|| {
                                self.window
                                    .resolving()
                                    .and_then(|entry| match entry.kind() {
                                        StackKind::ActivatedAbility { source }
                                        | StackKind::TriggeredAbility { source } => {
                                            Some(source.id())
                                        }
                                        StackKind::CardSpell(s) => Some(*s),
                                        _ => None,
                                    })
                            });
                            summary.map_or_else(
                                || 0.into(),
                                |s| s.mana_spent_from_for_source(*source, ability_source),
                            )
                        }
                        EventValueKind::CastFromOutsideHand => {
                            i64::from(summary.is_some_and(|s| s.cast_from_outside_hand)).into()
                        }
                        EventValueKind::CastFromExile => {
                            i64::from(summary.is_some_and(|s| s.cast_from_exile)).into()
                        }
                        EventValueKind::GiftPromised => {
                            i64::from(summary.is_some_and(|s| s.gift_promised)).into()
                        }
                        EventValueKind::Cleaved => {
                            i64::from(summary.is_some_and(|s| s.cleaved)).into()
                        }
                        EventValueKind::EvidenceCollected => {
                            i64::from(summary.is_some_and(|s| s.evidence_collected)).into()
                        }
                        EventValueKind::AdditionalCostPaid => {
                            i64::from(summary.is_some_and(|s| s.additional_cost_paid)).into()
                        }
                        _ => 0.into(),
                    };
                    Ok(val)
                }
                EventValueKind::TriggeringSpellManaSpent
                | EventValueKind::TriggerSpellManaSpent => {
                    let val = cursor
                        .or_else(|| self.resolution_cursor())
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .and_then(|t| t.causes.members().first())
                        .and_then(|cause| match &cause.related {
                            crate::occurrence::TriggerRelated::SpellCast(cast) => {
                                Some(cast.total_mana_spent().clone())
                            }
                            crate::occurrence::TriggerRelated::ZoneChange { before, after } => self
                                .characteristics
                                .cast_summaries
                                .get(&after.object.id())
                                .or_else(|| {
                                    self.characteristics.cast_summaries.get(&before.object.id())
                                })
                                .map(|s| s.total_mana.clone()),
                            _ => None,
                        })
                        .unwrap_or_else(|| 0.into());
                    Ok(val)
                }
                EventValueKind::PaidEnergy => {
                    if let Some(amount) = cursor
                        .or_else(|| self.resolution_cursor())
                        .and_then(|c| c.results.paid_energy.clone())
                    {
                        return Ok(amount);
                    }
                    let from_payload = cursor
                        .or_else(|| self.resolution_cursor())
                        .map(|c| c.entry)
                        .or_else(|| {
                            self.window
                                .resolving()
                                .map(crate::stack_window::StackEntry::id)
                        })
                        .and_then(|eid| match self.payloads.get(&eid) {
                            Some(StackPayload::Instructions(p)) => p.paid_energy.clone(),
                            _ => None,
                        });
                    Ok(from_payload.unwrap_or_else(|| 0.into()))
                }
                EventValueKind::TriggerEventCount => {
                    let total = cursor
                        .or_else(|| self.resolution_cursor())
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .map(|t| {
                            t.causes
                                .members()
                                .iter()
                                .fold(RulesInteger::from(0), |acc, member| {
                                    acc.plus(&member.event_count())
                                })
                        })
                        .unwrap_or_else(|| 0.into());
                    Ok(total)
                }
                EventValueKind::ManaSpentFromTrait {
                    source,
                    triggering_spell: true,
                } => {
                    let summary = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .and_then(|t| t.causes.members().first())
                        .and_then(|cause| match &cause.related {
                            crate::occurrence::TriggerRelated::SpellCast(cast) => self
                                .characteristics
                                .cast_summaries
                                .get(&cast.spell().object.id()),
                            crate::occurrence::TriggerRelated::ZoneChange { before, after } => self
                                .characteristics
                                .cast_summaries
                                .get(&after.object.id())
                                .or_else(|| {
                                    self.characteristics.cast_summaries.get(&before.object.id())
                                }),
                            _ => None,
                        });
                    let ability_source =
                        self.window
                            .resolving()
                            .and_then(|entry| match entry.kind() {
                                StackKind::ActivatedAbility { source }
                                | StackKind::TriggeredAbility { source } => Some(source.id()),
                                StackKind::CardSpell(s) => Some(*s),
                                _ => None,
                            });
                    Ok(summary.map_or_else(
                        || 0.into(),
                        |s| s.mana_spent_from_for_source(*source, ability_source),
                    ))
                }
                EventValueKind::MatchedOccurrences => {
                    self.resolution_trigger_count_at(controller, cursor)
                }
                EventValueKind::PaidCreatureTaps => {
                    let entry = cursor.ok_or(EffectError::WrongResolutionFrame)?.entry;
                    let Some(StackPayload::Instructions(payload)) = self.payloads.get(&entry)
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    Ok(RulesInteger::from_usize(payload.paid_creature_taps))
                }
                EventValueKind::PaidNamedCounters => {
                    let entry = cursor.ok_or(EffectError::WrongResolutionFrame)?.entry;
                    let Some(StackPayload::Instructions(payload)) = self.payloads.get(&entry)
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    payload
                        .paid_named_counters
                        .clone()
                        .ok_or(EffectError::InconsistentProgram)
                }
                EventValueKind::LargestDiscard => cursor
                    .and_then(|c| c.largest_discard)
                    .map(RulesInteger::from_usize)
                    .ok_or(EffectError::InconsistentProgram),
                EventValueKind::DestroyedPermanents => cursor
                    .and_then(|c| c.destroyed_permanents)
                    .map(RulesInteger::from_usize)
                    .ok_or(EffectError::InconsistentProgram),
                EventValueKind::ExiledMilledCreaturePower => cursor
                    .and_then(|c| c.impulse.exiled_milled_power.clone())
                    .ok_or(EffectError::InconsistentProgram),
                EventValueKind::MilledCardsManaValueSum => {
                    let values = &cursor
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .results
                        .milled_mana_values;
                    Ok(values
                        .iter()
                        .fold(0.into(), |total: RulesInteger, value| total.plus(value)))
                }
                EventValueKind::MilledCardsManaValueMax => {
                    let values = &cursor
                        .ok_or(EffectError::WrongResolutionFrame)?
                        .results
                        .milled_mana_values;
                    Ok(values.iter().max().cloned().unwrap_or_else(|| 0.into()))
                }
                EventValueKind::DeclaredSubtypeAttackers => {
                    let binding = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let [member] = binding.causes.members() else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let crate::occurrence::TriggerRelated::DeclaredSubtypeAttackers(attackers) =
                        &member.related
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    Ok(RulesInteger::from_usize(attackers.len()))
                }
                EventValueKind::DeclaredAttackersAtController => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::InconsistentProgram)?
                        .id();
                    let binding = self
                        .execution_bindings(entry)
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let [member] = binding.causes.members() else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let crate::occurrence::TriggerRelated::AttackGroup { creatures, .. } =
                        &member.related
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    // CR 603.4: Check creatures currently attacking controller (or controller's
                    // planeswalkers) on resolution; creatures that left combat no longer satisfy
                    // the intervening-if condition.
                    let count = creatures
                        .iter()
                        .filter(|object| {
                            self.combat
                                .as_ref()
                                .and_then(|combat| combat.attacker(**object))
                                .map(|attacker| attacker.defender())
                                == Some(controller)
                        })
                        .count();
                    Ok(RulesInteger::from_usize(count))
                }
                EventValueKind::TriggeringLifeChange => {
                    let trigger = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    let [member] = trigger.causes.members() else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    let crate::occurrence::TriggerRelated::LifeChanged(change) = &member.related
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    Ok(change.amount.clone())
                }
                EventValueKind::CombatDamageToPlayer => {
                    let binding = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    if binding.causes.members().is_empty() {
                        return Err(EffectError::InconsistentProgram);
                    }
                    binding.causes.members().iter().try_fold(
                        RulesInteger::from(0),
                        |total, member| match &member.related {
                            crate::occurrence::TriggerRelated::CombatDamageToPlayer {
                                amount,
                                ..
                            }
                            | crate::occurrence::TriggerRelated::NonObjectDamage {
                                amount, ..
                            }
                            | crate::occurrence::TriggerRelated::DamageToOpponent {
                                amount, ..
                            }
                            | crate::occurrence::TriggerRelated::CombatDamageToPlaneswalker {
                                amount,
                                ..
                            }
                            | crate::occurrence::TriggerRelated::SubtypeCombatDamage {
                                amount,
                                ..
                            }
                            | crate::occurrence::TriggerRelated::DamageDealtToPermanent {
                                amount,
                                ..
                            } => Ok(total.plus(amount)),
                            _ => Err(EffectError::InconsistentProgram),
                        },
                    )
                }
                EventValueKind::DamageReceived => {
                    let binding = cursor
                        .and_then(|c| self.execution_bindings(c.entry))
                        .and_then(|b| b.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    binding.causes.members().iter().try_fold(
                        RulesInteger::from(0),
                        |total, member| match &member.related {
                            crate::occurrence::TriggerRelated::DamageReceived {
                                amount, ..
                            } => Ok(total.plus(amount)),
                            _ => Err(EffectError::InconsistentProgram),
                        },
                    )
                }
                EventValueKind::CreaturesDiedThisTurn => Ok(self.creatures_died_this_turn.clone()),
                EventValueKind::LastSacrificeSucceeded => {
                    Ok(i64::from(cursor.is_some_and(|c| c.results.last_sacrifice)).into())
                }
                EventValueKind::LastActionSucceeded => {
                    Ok(i64::from(cursor.is_some_and(|c| c.results.last_action_succeeded)).into())
                }
                EventValueKind::LastActionCount => Ok(cursor
                    .and_then(|c| c.results.last_action_count.clone())
                    .unwrap_or_else(|| 0.into())),
                EventValueKind::SelectedGraveyardExileCreatures => {
                    Ok(RulesInteger::from_usize(cursor.map_or(0, |c| {
                        c.results.selected_graveyard_exile_creatures
                    })))
                }
                EventValueKind::SourceAttackedThisTurn => {
                    let entry = self
                        .window
                        .resolving()
                        .ok_or(EffectError::WrongResolutionFrame)?;
                    let binding = self
                        .execution_bindings(entry.id())
                        .and_then(|binding| binding.trigger.as_ref())
                        .ok_or(EffectError::InconsistentProgram)?;
                    Ok(
                        i64::from(self.triggers.attacked_this_turn(binding.source.object.id()))
                            .into(),
                    )
                }
                EventValueKind::TriggerSourceOnBattlefield => {
                    let Some(StackKind::TriggeredAbility { source }) = self
                        .window
                        .resolving()
                        .map(crate::stack_window::StackEntry::kind)
                    else {
                        return Err(EffectError::InconsistentProgram);
                    };
                    Ok(i64::from(
                        self.evaluated_characteristics()?
                            .get(source.id())
                            .is_some_and(|object| object.zone == ObjectZone::Battlefield),
                    )
                    .into())
                }
                EventValueKind::LastDieRoll => Ok(cursor
                    .and_then(|c| c.results.last_die_roll.clone())
                    .or_else(|| {
                        cursor.and_then(|c| {
                            self.payloads.get(&c.entry).and_then(|p| match p {
                                StackPayload::Instructions(v) => v.cost_die_roll_result.clone(),
                                _ => None,
                            })
                        })
                    })
                    .or_else(|| {
                        self.characteristics
                            .ext
                            .last_die_roll_result
                            .map(|v| RulesInteger::from(i64::from(v)))
                    })
                    .unwrap_or_else(|| 0.into())),
                EventValueKind::CoinFlipsWon => Ok(cursor
                    .and_then(|c| c.results.last_coin_flips_won.clone())
                    .unwrap_or_else(|| 0.into())),
                EventValueKind::CoinFlipsLost => Ok(cursor
                    .and_then(|c| c.results.last_coin_flips_lost.clone())
                    .unwrap_or_else(|| 0.into())),
                EventValueKind::LastCoinFlipWon => Ok(i64::from(
                    cursor.is_some_and(|c| c.results.last_coin_flip_won == Some(true)),
                )
                .into()),
                EventValueKind::ChosenNumber => Ok(cursor
                    .and_then(|c| c.results.chosen_number.clone())
                    .unwrap_or_else(|| 0.into())),
                EventValueKind::ChosenOptionIndex => Ok(cursor
                    .and_then(|c| c.results.chosen_option_index)
                    .map_or_else(|| (-1).into(), |idx| i64::from(idx).into())),
                EventValueKind::VoteCount(idx) => Ok(cursor
                    .and_then(|c| c.results.vote_counts.get(usize::from(*idx)).copied())
                    .map_or_else(|| 0.into(), |count| i64::from(count).into())),
                EventValueKind::WinningVoteOption => Ok(cursor
                    .and_then(|c| c.results.winning_vote_option)
                    .map_or_else(|| (-1).into(), |idx| i64::from(idx).into())),
                EventValueKind::LastNonlandDiscarded => {
                    Ok(i64::from(cursor.map_or(0, |c| c.results.last_nonland_discarded)).into())
                }
                EventValueKind::DamagePreventedThisWay | EventValueKind::DamageAttemptedThisWay => {
                    Ok(cursor.map_or_else(
                        || 0.into(),
                        |c| c.results.damage_prevented_this_resolution.clone(),
                    ))
                }
                EventValueKind::DamageDealtThisResolution => Ok(cursor.map_or_else(
                    || 0.into(),
                    |c| c.results.damage_dealt_this_resolution.clone(),
                )),
                EventValueKind::ExcessDamageDealtThisResolution => Ok(cursor.map_or_else(
                    || 0.into(),
                    |c| c.results.excess_damage_dealt_this_resolution.clone(),
                )),
                EventValueKind::DistinctCardTypesInLastMoved => {
                    let mut types = BTreeSet::new();
                    if let Some(cur) = cursor {
                        for lki in &cur.results.last_action_lki {
                            types.extend(lki.current_types.iter().copied());
                        }
                    }
                    Ok(RulesInteger::from_usize(types.len()))
                }
                EventValueKind::DistinctCardTypesCastThisTurn => Ok(RulesInteger::from_usize(
                    self.characteristics
                        .cast_spell_types_this_turn
                        .get(&controller)
                        .map_or(0, BTreeMap::len),
                )),
                EventValueKind::DistinctCardTypesSacrificedThisTurn => {
                    let mut types = BTreeSet::new();
                    if let Some(records) =
                        self.characteristics.sacrificed_this_turn.get(&controller)
                    {
                        for rec in records {
                            for ct in [
                                CardType::Artifact,
                                CardType::Battle,
                                CardType::Creature,
                                CardType::Enchantment,
                                CardType::Instant,
                                CardType::Kindred,
                                CardType::Land,
                                CardType::Planeswalker,
                                CardType::Sorcery,
                            ] {
                                if rec.types.contains(ct) {
                                    types.insert(ct);
                                }
                            }
                        }
                    }
                    Ok(RulesInteger::from_usize(types.len()))
                }
                EventValueKind::DealtDamageThisWay {
                    combat_only,
                    player_only,
                    opponent_only,
                } => {
                    let dealt = if *opponent_only {
                        cursor.is_some_and(|c| {
                            c.results
                                .players_dealt_damage_this_resolution
                                .iter()
                                .any(|&p| {
                                    self.characteristics.is_opponent_of(
                                        self.window.participants(),
                                        controller,
                                        p,
                                    )
                                })
                        })
                    } else if *player_only {
                        cursor.is_some_and(|c| {
                            !c.results.players_dealt_damage_this_resolution.is_empty()
                        })
                    } else if *combat_only {
                        cursor
                            .and_then(|c| self.execution_bindings(c.entry))
                            .and_then(|b| b.trigger.as_ref())
                            .is_some_and(|t| {
                                t.causes.members().iter().any(|m| {
                                    matches!(
                                        &m.related,
                                        crate::occurrence::TriggerRelated::CombatDamageToPlayer { .. }
                                            | crate::occurrence::TriggerRelated::CombatDamageToPlaneswalker { .. }
                                            | crate::occurrence::TriggerRelated::SubtypeCombatDamage { .. }
                                    )
                                })
                            })
                    } else {
                        cursor.is_some_and(|c| c.results.dealt_damage_this_resolution)
                    };
                    Ok(i64::from(dealt).into())
                }
                EventValueKind::SharesCardTypeWithLinkedExile(subject) => {
                    let Some(source_id) = resolve_ability_source() else {
                        return Ok(0.into());
                    };
                    let evaluated = self.evaluated_characteristics()?;
                    let mut exiled_types = BTreeSet::new();
                    for list in [
                        self.characteristics.linked_exiles.get(&source_id),
                        self.characteristics.imprinted_cards.get(&source_id),
                        self.characteristics.ability_donors_in_exile.get(&source_id),
                    ]
                    .into_iter()
                    .flatten()
                    {
                        for id in list {
                            if let Some(card) = evaluated.get(*id)
                                && card.zone == ObjectZone::Exile
                            {
                                exiled_types.extend(card.current_types.iter().copied());
                            }
                        }
                    }
                    for ((src, _), ids) in &self.independent_exile_links {
                        if *src == source_id {
                            for id in ids {
                                if let Some(card) = evaluated.get(*id)
                                    && card.zone == ObjectZone::Exile
                                {
                                    exiled_types.extend(card.current_types.iter().copied());
                                }
                            }
                        }
                    }
                    if exiled_types.is_empty() {
                        return Ok(0.into());
                    }
                    let mut subject_types = BTreeSet::new();
                    match subject {
                        MatchObjectRef::AbilitySource => {
                            if let Some(card) = evaluated.get(source_id) {
                                subject_types.extend(card.current_types.iter().copied());
                            }
                        }
                        MatchObjectRef::TargetObject => {
                            if let Some(entry) = self.window.resolving()
                                && let Ok(bound) = self.instruction_target(entry)
                            {
                                match bound.choice().target {
                                    TargetRef::Object(id) => {
                                        if let Some(card) = evaluated.get(id) {
                                            subject_types
                                                .extend(card.current_types.iter().copied());
                                        }
                                    }
                                    TargetRef::Stack(sid) => {
                                        if let Some(traits) = self.stack_copiable_traits(sid) {
                                            subject_types.extend(traits.card_types.iter().copied());
                                        }
                                    }
                                    TargetRef::Player(_) => {}
                                }
                            }
                        }
                        MatchObjectRef::TriggerSubject => {
                            if let Some(id) = cursor
                                .and_then(|c| self.execution_bindings(c.entry))
                                .and_then(|b| b.trigger.as_ref())
                                .and_then(|t| t.causes.members().first())
                                .and_then(|m| m.subject_object_id())
                                && let Some(card) = evaluated.get(id)
                            {
                                subject_types.extend(card.current_types.iter().copied());
                            }
                        }
                        MatchObjectRef::AttachedHost => {
                            if let Some(TargetRef::Object(host)) =
                                self.attachment_host_for_ability(source_id)
                                && let Some(card) = evaluated.get(host)
                            {
                                subject_types.extend(card.current_types.iter().copied());
                            }
                        }
                        MatchObjectRef::RevealedTop => {
                            if let Some(c) = cursor {
                                subject_types.extend(c.results.revealed_top_types.iter().copied());
                            }
                        }
                        MatchObjectRef::DiscardedCard => {
                            if let Some(c) = cursor {
                                subject_types.extend(c.results.discarded_types.iter().copied());
                            }
                        }
                        MatchObjectRef::MovedLibraryCard => {
                            if let Some(c) = cursor {
                                subject_types.extend(c.results.moved_library_types.iter().copied());
                            }
                        }
                        MatchObjectRef::LibraryTop(role) | MatchObjectRef::GraveyardTop(role) => {
                            let seat = if *role == crate::program::ResolvingPlayer::Controller {
                                controller
                            } else {
                                self.resolving_player_at(*role, cursor)?
                            };
                            let top_id = if matches!(subject, MatchObjectRef::GraveyardTop(_)) {
                                self.window.cards().graveyard(seat).first().copied()
                            } else {
                                self.window.cards().library(seat).first().copied()
                            };
                            if let Some(top_id) = top_id
                                && let Some(card) = evaluated.get(top_id)
                            {
                                subject_types.extend(card.current_types.iter().copied());
                            }
                        }
                        MatchObjectRef::LastAffected
                        | MatchObjectRef::LastMovedToGraveyard
                        | MatchObjectRef::LastMovedToExile
                        | MatchObjectRef::LastMovedToHand
                        | MatchObjectRef::LastMovedToBattlefield => {
                            if let Some(c) = cursor {
                                for &id in &c.results.last_moved_objects {
                                    if let Some(card) = evaluated.get(id) {
                                        subject_types.extend(card.current_types.iter().copied());
                                    }
                                }
                            }
                        }
                        MatchObjectRef::DyingCreature => {
                            if let Some(binding) = cursor
                                .and_then(|c| self.execution_bindings(c.entry))
                                .and_then(|b| b.trigger.as_ref())
                                && let Some(member) = binding.causes.members().first()
                                && let crate::occurrence::TriggerRelated::ZoneChange {
                                    before, ..
                                } = &member.related
                            {
                                subject_types.extend(before.types.iter().copied());
                            }
                        }
                        MatchObjectRef::DestructionTarget | MatchObjectRef::SacrificedCreature => {}
                    }
                    Ok(i64::from(!subject_types.is_disjoint(&exiled_types)).into())
                }
            },
        }
    }
}

impl EffectWindow {
    fn resolve_turn_event_query(
        &self,
        controller: SeatId,
        query: &crate::program::TurnEventQuery,
        cursor: Option<&ResolutionCursor>,
        ability_source: Option<ObjectId>,
    ) -> Result<RulesInteger, EffectError> {
        let per_seat_values =
            self.resolve_turn_event_per_seat_values(controller, query, cursor, ability_source)?;
        Ok(
            crate::characteristics::world_eval::aggregate_turn_event_values(
                per_seat_values,
                query.aggregate,
            ),
        )
    }

    pub(in crate::effects) fn resolve_turn_event_per_seat_values(
        &self,
        controller: SeatId,
        query: &crate::program::TurnEventQuery,
        cursor: Option<&ResolutionCursor>,
        ability_source: Option<ObjectId>,
    ) -> Result<Vec<RulesInteger>, EffectError> {
        use crate::characteristics::world_eval::{
            matches_cast_spell_record, matches_turn_damage_record, matches_zone_move_record,
            object_satisfies_entry_provenance,
        };
        use crate::program::{
            AffectedPlayers, MatchObjectRef, ResolvingPlayer, SourceZoneFilter, TurnEventMetric,
            ValueObjectRef,
        };

        let seats: Vec<SeatId> = match query.players {
            AffectedPlayers::BoundSlot(slot) => cursor
                .map(|c| c.env.players(slot).to_vec())
                .unwrap_or_default(),
            AffectedPlayers::One(role) => {
                if role == ResolvingPlayer::Controller {
                    vec![controller]
                } else {
                    match self.resolving_player_at(role, cursor) {
                        Ok(seat) => vec![seat],
                        Err(EffectError::InvalidResolvingPlayer)
                            if matches!(
                                role,
                                ResolvingPlayer::ChosenPlayer
                                    | ResolvingPlayer::BoundObjectOwner(_)
                                    | ResolvingPlayer::BoundObjectController(_)
                            ) =>
                        {
                            Vec::new()
                        }
                        Err(err) => return Err(err),
                    }
                }
            }
            AffectedPlayers::EachPlayer => self.window.participants().to_vec(),
            AffectedPlayers::EachOtherPlayer => self
                .window
                .participants()
                .iter()
                .copied()
                .filter(|&p| p != controller)
                .collect(),
            AffectedPlayers::YourTeam => self
                .window
                .participants()
                .iter()
                .copied()
                .filter(|&p| crate::variants::are_teammates(self.seat_teams(), controller, p))
                .collect(),
            AffectedPlayers::StonedPlayers => self
                .window
                .participants()
                .iter()
                .copied()
                .filter(|&p| self.is_player_stoned(p))
                .collect(),
            AffectedPlayers::EachOpponent => self.opponents_of(controller)?,
            AffectedPlayers::OpponentsOf(role) => {
                let base = if role == ResolvingPlayer::Controller {
                    controller
                } else {
                    self.resolving_player_at(role, cursor)?
                };
                self.opponents_of(base)?
            }
            AffectedPlayers::EachPlayerExcept(role) => {
                let base = if role == ResolvingPlayer::Controller {
                    controller
                } else {
                    self.resolving_player_at(role, cursor)?
                };
                self.window
                    .participants()
                    .iter()
                    .copied()
                    .filter(|&p| p != base)
                    .collect()
            }
        };

        let opponents = self.opponents_of(controller)?;
        let evaluated = match &query.metric {
            TurnEventMetric::CountersPlaced {
                filter: Some(_), ..
            }
            | TurnEventMetric::CountersRemoved {
                filter: Some(_), ..
            }
            | TurnEventMetric::DamageDealtToPlayer {
                source_filter: Some(_),
                ..
            }
            | TurnEventMetric::DamageDealtToObject { .. }
            | TurnEventMetric::DamageDealtBySource {
                source_filter: Some(_),
                ..
            }
            | TurnEventMetric::ObjectEntryProvenance {
                subject: MatchObjectRef::AttachedHost,
                ..
            }
            | TurnEventMetric::ControlsMatching { .. }
            | TurnEventMetric::AttackedByFilter { .. }
            | TurnEventMetric::ObjectCrewedBy { .. }
            | TurnEventMetric::ObjectInZone { .. }
            | TurnEventMetric::ObjectTargets { .. }
            | TurnEventMetric::LeastStatTieCount { .. } => Some(self.evaluated_characteristics()?),
            _ => None,
        };

        let mut per_seat_values = Vec::with_capacity(seats.len());
        for seat in seats {
            let val: RulesInteger = match &query.metric {
                TurnEventMetric::LifeLost => self
                    .characteristics
                    .life_lost_this_turn
                    .get(&seat)
                    .cloned()
                    .unwrap_or_else(|| 0.into()),
                TurnEventMetric::LifeGained => self
                    .characteristics
                    .life_gained_this_turn
                    .get(&seat)
                    .cloned()
                    .unwrap_or_else(|| 0.into()),
                TurnEventMetric::CardsDrawn => self
                    .characteristics
                    .cards_drawn_this_turn_counts
                    .get(&seat)
                    .copied()
                    .map_or_else(|| 0.into(), |n| RulesInteger::from(i64::from(n))),
                TurnEventMetric::CardsDiscarded => self
                    .characteristics
                    .cards_discarded_this_turn
                    .get(&seat)
                    .copied()
                    .map_or_else(|| 0.into(), |n| RulesInteger::from(i64::from(n))),
                TurnEventMetric::CardsCycled => self
                    .characteristics
                    .cards_cycled_this_turn
                    .get(&seat)
                    .copied()
                    .map_or_else(|| 0.into(), |n| RulesInteger::from(i64::from(n))),
                TurnEventMetric::CompletedNamedDungeon(dungeon) => {
                    let done = self
                        .characteristics
                        .dungeons
                        .get(&seat)
                        .is_some_and(|p| (p.completed_mask & dungeon.completed_bit()) != 0);
                    i64::from(done).into()
                }
                TurnEventMetric::DamageDealtToPlayer {
                    combat_only,
                    noncombat_only,
                    source_filter,
                    any_recipient,
                } => {
                    if !*any_recipient
                        && !*combat_only
                        && !*noncombat_only
                        && source_filter.is_none()
                    {
                        let dmg = self
                            .characteristics
                            .damage_dealt_to_player_this_turn
                            .get(&seat)
                            .copied()
                            .unwrap_or(0);
                        RulesInteger::from(i64::from(dmg))
                    } else {
                        let sum: u64 = self
                            .characteristics
                            .turn_damage_records
                            .iter()
                            .filter(|rec| {
                                self.characteristics.turn_damage_record_within_roi(
                                    self.window.participants(),
                                    controller,
                                    rec,
                                    evaluated.as_ref().map(|ev| &ev.objects),
                                ) && (*any_recipient || rec.target_player == Some(seat))
                                    && (!*combat_only || rec.combat)
                                    && (!*noncombat_only || !rec.combat)
                                    && matches_turn_damage_record(
                                        rec,
                                        source_filter.as_deref(),
                                        controller,
                                        ability_source,
                                        &opponents,
                                        &self.seat_teams,
                                        evaluated
                                            .as_ref()
                                            .and_then(|ev| ev.get(rec.source))
                                            .map(|o| &o.current_names),
                                    )
                            })
                            .map(|rec| u64::from(rec.amount))
                            .sum();
                        RulesInteger::from(i64::try_from(sum).unwrap_or(i64::MAX))
                    }
                }
                TurnEventMetric::DamageDealtToObject {
                    subject,
                    combat_only,
                    noncombat_only,
                    source_filter,
                } => {
                    let target_id: Option<ObjectId> = match subject {
                        ValueObjectRef::AbilitySource => ability_source,
                        ValueObjectRef::TargetObject => self
                            .window
                            .resolving()
                            .and_then(|e| self.instruction_target(e).ok())
                            .and_then(|t| match t.choice().target {
                                TargetRef::Object(id) => Some(id),
                                _ => None,
                            }),
                        ValueObjectRef::AttachedHost => ability_source.and_then(|src| {
                            evaluated.as_ref().and_then(|ev| ev.get(src)).and_then(|o| {
                                match o.attached_to {
                                    Some(TargetRef::Object(id)) => Some(id),
                                    _ => None,
                                }
                            })
                        }),
                        ValueObjectRef::TriggerSubject => cursor
                            .or_else(|| self.resolution_cursor())
                            .and_then(|c| self.execution_bindings(c.entry))
                            .and_then(|b| b.trigger.as_ref())
                            .and_then(|t| t.causes.members().first())
                            .and_then(|m| m.subject_object_id()),
                        _ => None,
                    };
                    if let Some(target_id) = target_id {
                        let sum: u64 = self
                            .characteristics
                            .turn_damage_records
                            .iter()
                            .filter(|rec| {
                                self.characteristics.turn_damage_record_within_roi(
                                    self.window.participants(),
                                    controller,
                                    rec,
                                    evaluated.as_ref().map(|ev| &ev.objects),
                                ) && rec.target_object == Some(target_id)
                                    && (!*combat_only || rec.combat)
                                    && (!*noncombat_only || !rec.combat)
                                    && matches_turn_damage_record(
                                        rec,
                                        source_filter.as_deref(),
                                        controller,
                                        ability_source,
                                        &opponents,
                                        &self.seat_teams,
                                        evaluated
                                            .as_ref()
                                            .and_then(|ev| ev.get(rec.source))
                                            .map(|o| &o.current_names),
                                    )
                            })
                            .map(|rec| u64::from(rec.amount))
                            .sum();
                        RulesInteger::from(i64::try_from(sum).unwrap_or(i64::MAX))
                    } else {
                        0.into()
                    }
                }
                TurnEventMetric::DamageDealtBySource {
                    source_filter,
                    bound_source,
                } => {
                    let bound_ids: Option<&[ObjectId]> = bound_source.map(|binding| {
                        cursor
                            .or_else(|| self.resolution_cursor())
                            .and_then(|c| match c.env.get(binding) {
                                Some(crate::toolbox::ExecValue::Objects(ids)) => {
                                    Some(ids.as_slice())
                                }
                                _ => None,
                            })
                            .unwrap_or(&[])
                    });
                    let sum: u64 = self
                        .characteristics
                        .turn_damage_records
                        .iter()
                        .filter(|rec| {
                            self.characteristics.turn_damage_record_within_roi(
                                self.window.participants(),
                                controller,
                                rec,
                                evaluated.as_ref().map(|ev| &ev.objects),
                            ) && if let Some(ids) = bound_ids {
                                ids.contains(&rec.source)
                            } else {
                                rec.source_controller == Some(seat)
                                    && matches_turn_damage_record(
                                        rec,
                                        source_filter.as_deref(),
                                        controller,
                                        ability_source,
                                        &opponents,
                                        &self.seat_teams,
                                        evaluated
                                            .as_ref()
                                            .and_then(|ev| ev.get(rec.source))
                                            .map(|o| &o.current_names),
                                    )
                            }
                        })
                        .map(|rec| u64::from(rec.amount))
                        .sum();
                    RulesInteger::from(i64::try_from(sum).unwrap_or(i64::MAX))
                }
                TurnEventMetric::SpellsCast { filter, from_zone } => {
                    if let Some(records) = self.characteristics.cast_spells_this_turn.get(&seat) {
                        let count = records
                            .iter()
                            .filter(|rec| {
                                filter.as_deref().map_or_else(
                                    || {
                                        from_zone.is_none_or(|z| match z {
                                            SourceZoneFilter::Graveyard => rec.from_graveyard,
                                            SourceZoneFilter::Exile => rec.from_exile,
                                            SourceZoneFilter::Hand => rec.from_hand,
                                            _ => true,
                                        })
                                    },
                                    |flt| {
                                        matches_cast_spell_record(
                                            *flt,
                                            rec,
                                            *from_zone,
                                            ability_source,
                                        )
                                    },
                                )
                            })
                            .count();
                        RulesInteger::from_usize(count)
                    } else {
                        0.into()
                    }
                }
                TurnEventMetric::GraveyardArrivals { filter, from_zones } => {
                    let count = self
                        .characteristics
                        .cards_put_into_graveyard_this_turn
                        .iter()
                        .filter(|rec| {
                            rec.owner == seat
                                && (from_zones.is_empty()
                                    || rec.from_zone.is_some_and(|fz| from_zones.contains(&fz)))
                                && filter.as_deref().is_none_or(|flt| {
                                    matches_zone_move_record(
                                        *flt,
                                        rec,
                                        controller,
                                        &opponents,
                                        &self.seat_teams,
                                    )
                                })
                        })
                        .count();
                    RulesInteger::from_usize(count)
                }
                TurnEventMetric::GraveyardDepartures { filter } => {
                    let count = self
                        .characteristics
                        .cards_left_graveyard_records_this_turn
                        .iter()
                        .filter(|rec| {
                            rec.owner == seat
                                && filter.as_deref().is_none_or(|flt| {
                                    matches_zone_move_record(
                                        *flt,
                                        rec,
                                        controller,
                                        &opponents,
                                        &self.seat_teams,
                                    )
                                })
                        })
                        .count();
                    RulesInteger::from_usize(count)
                }
                TurnEventMetric::CountersPlaced { kind, filter } => {
                    let excluded = BTreeSet::new();
                    let mut total: u64 = 0;
                    for (&(obj_id, placer, ck), &amt) in
                        &self.characteristics.counters_put_by_controller_this_turn
                    {
                        if placer != seat {
                            continue;
                        }
                        if kind.is_some_and(|want| want != ck) {
                            continue;
                        }
                        if let Some(flt) = filter.as_deref()
                            && let Some(ev) = evaluated.as_ref()
                            && let Some(perm) = ev.get(obj_id)
                            && !self.matches_object_filter(
                                *flt,
                                perm,
                                seat,
                                ability_source,
                                &excluded,
                                ev,
                            )
                        {
                            continue;
                        }
                        total = total.saturating_add(u64::from(amt));
                    }
                    RulesInteger::from(i64::try_from(total).unwrap_or(i64::MAX))
                }
                TurnEventMetric::CountersRemoved { kind, filter } => {
                    let excluded = BTreeSet::new();
                    let mut total: u64 = 0;
                    for (&(obj_id, ctrl, ck), &amt) in &self
                        .characteristics
                        .counters_removed_by_controller_this_turn
                    {
                        if ctrl != seat {
                            continue;
                        }
                        if kind.is_some_and(|want| want != ck) {
                            continue;
                        }
                        if let Some(flt) = filter.as_deref()
                            && let Some(ev) = evaluated.as_ref()
                            && let Some(perm) = ev.get(obj_id)
                            && !self.matches_object_filter(
                                *flt,
                                perm,
                                seat,
                                ability_source,
                                &excluded,
                                ev,
                            )
                        {
                            continue;
                        }
                        total = total.saturating_add(u64::from(amt));
                    }
                    RulesInteger::from(i64::try_from(total).unwrap_or(i64::MAX))
                }
                TurnEventMetric::SpellCounteredByOpponent { filter } => {
                    if let Some(records) = self
                        .characteristics
                        .spells_countered_by_opponent_records_this_turn
                        .get(&seat)
                    {
                        let count = records
                            .iter()
                            .filter(|rec| {
                                matches_zone_move_record(
                                    *filter.as_ref(),
                                    rec,
                                    controller,
                                    &opponents,
                                    &self.seat_teams,
                                )
                            })
                            .count();
                        RulesInteger::from_usize(count)
                    } else {
                        0.into()
                    }
                }
                TurnEventMetric::TokensCreated { filter } => {
                    if let Some(records) = self
                        .characteristics
                        .tokens_created_records_this_turn
                        .get(&seat)
                    {
                        let count = records
                            .iter()
                            .filter(|rec| {
                                filter.as_deref().is_none_or(|flt| {
                                    matches_zone_move_record(
                                        *flt,
                                        rec,
                                        controller,
                                        &opponents,
                                        &self.seat_teams,
                                    )
                                })
                            })
                            .count();
                        RulesInteger::from_usize(count)
                    } else {
                        0.into()
                    }
                }
                TurnEventMetric::PermanentsSacrificed { filter } => {
                    if let Some(records) = self.characteristics.sacrificed_this_turn.get(&seat) {
                        let count = records
                            .iter()
                            .filter(|rec| {
                                filter.as_deref().is_none_or(|flt| {
                                    matches_zone_move_record(
                                        *flt,
                                        rec,
                                        controller,
                                        &opponents,
                                        &self.seat_teams,
                                    )
                                })
                            })
                            .count();
                        RulesInteger::from_usize(count)
                    } else {
                        0.into()
                    }
                }
                TurnEventMetric::AttackedWith { filter } => {
                    if let Some(records) =
                        self.characteristics.attacked_records_this_turn.get(&seat)
                    {
                        let count = records
                            .iter()
                            .filter(|rec| {
                                filter.as_deref().is_none_or(|flt| {
                                    matches_zone_move_record(
                                        *flt,
                                        rec,
                                        controller,
                                        &opponents,
                                        &self.seat_teams,
                                    )
                                })
                            })
                            .count();
                        RulesInteger::from_usize(count)
                    } else {
                        0.into()
                    }
                }
                TurnEventMetric::Surveilled => i64::from(
                    self.characteristics
                        .surveilled_players_this_turn
                        .contains(&seat),
                )
                .into(),
                TurnEventMetric::AttractionsVisited => RulesInteger::from(i64::from(
                    self.characteristics
                        .attractions_visited_this_turn
                        .get(&seat)
                        .copied()
                        .unwrap_or(0),
                )),
                TurnEventMetric::PlayedFromExile => i64::from(
                    self.characteristics
                        .played_from_exile_this_turn
                        .contains(&seat),
                )
                .into(),
                TurnEventMetric::ObjectEntryProvenance { subject, kind } => {
                    let ids: Vec<ObjectId> = match subject {
                        MatchObjectRef::AbilitySource => ability_source.into_iter().collect(),
                        MatchObjectRef::AttachedHost => ability_source
                            .and_then(|src| {
                                evaluated
                                    .as_ref()
                                    .and_then(|ev| ev.get(src))
                                    .and_then(|o| match o.attached_to {
                                        Some(TargetRef::Object(id)) => Some(id),
                                        _ => None,
                                    })
                            })
                            .into_iter()
                            .collect(),
                        MatchObjectRef::TargetObject => self
                            .window
                            .resolving()
                            .and_then(|e| self.instruction_target(e).ok())
                            .and_then(|t| match t.choice().target {
                                TargetRef::Object(id) => Some(id),
                                TargetRef::Stack(sid) => self
                                    .window
                                    .entries()
                                    .iter()
                                    .find(|se| se.id() == sid)
                                    .and_then(|se| match se.kind() {
                                        crate::stack_window::StackKind::CardSpell(id) => Some(*id),
                                        crate::stack_window::StackKind::ActivatedAbility {
                                            source,
                                        }
                                        | crate::stack_window::StackKind::TriggeredAbility {
                                            source,
                                        } => Some(source.id()),
                                        _ => None,
                                    }),
                                _ => None,
                            })
                            .into_iter()
                            .collect(),
                        MatchObjectRef::TriggerSubject => cursor
                            .or_else(|| self.resolution_cursor())
                            .and_then(|c| self.execution_bindings(c.entry))
                            .and_then(|b| b.trigger.as_ref())
                            .map(|t| {
                                t.causes
                                    .members()
                                    .iter()
                                    .filter_map(|m| m.subject_object_id())
                                    .collect()
                            })
                            .unwrap_or_default(),
                        _ => Vec::new(),
                    };
                    let matched_count = ids
                        .into_iter()
                        .filter(|&oid| {
                            let evaluated = self.evaluated_characteristics().ok();
                            object_satisfies_entry_provenance(
                                &self.characteristics,
                                evaluated.as_ref().map(|e| &e.objects),
                                oid,
                                *kind,
                            )
                        })
                        .count();
                    RulesInteger::from_usize(matched_count)
                }
                TurnEventMetric::IsMonarch => {
                    i64::from(self.characteristics.monarch == Some(seat)).into()
                }
                TurnEventMetric::SamePlayer { other } => {
                    let target_seat = if *other == crate::program::ResolvingPlayer::Controller {
                        Ok(controller)
                    } else {
                        self.resolving_player_at(*other, cursor)
                    };
                    i64::from(target_seat.ok() == Some(seat)).into()
                }
                TurnEventMetric::ControlsMatching { filter } => {
                    let empty_excl = BTreeSet::new();
                    let matched = evaluated.as_ref().is_some_and(|ev| {
                        ev.objects.values().any(|obj| {
                            obj.zone == ObjectZone::Battlefield
                                && obj.controller == Some(seat)
                                && self.matches_object_filter(
                                    **filter,
                                    obj,
                                    controller,
                                    ability_source,
                                    &empty_excl,
                                    ev,
                                )
                        })
                    });
                    i64::from(matched).into()
                }
                TurnEventMetric::AttackedByFilter { filter } => {
                    let count = self
                        .characteristics
                        .attacked_by_objects_this_turn
                        .get(&seat)
                        .zip(evaluated.as_ref())
                        .map_or(0, |(attackers, ev)| {
                            attackers
                                .iter()
                                .filter(|&&oid| {
                                    ev.get(oid).is_some_and(|obj| {
                                        self.matches_object_filter(
                                            **filter,
                                            obj,
                                            controller,
                                            ability_source,
                                            &BTreeSet::new(),
                                            ev,
                                        )
                                    })
                                })
                                .count()
                        });
                    RulesInteger::from_usize(count)
                }
                TurnEventMetric::ObjectCrewedBy { subject, filter } => {
                    let ids: Vec<ObjectId> = match subject {
                        MatchObjectRef::AbilitySource => ability_source.into_iter().collect(),
                        MatchObjectRef::AttachedHost => ability_source
                            .and_then(|src| {
                                evaluated
                                    .as_ref()
                                    .and_then(|ev| ev.get(src))
                                    .and_then(|o| match o.attached_to {
                                        Some(TargetRef::Object(id)) => Some(id),
                                        _ => None,
                                    })
                            })
                            .into_iter()
                            .collect(),
                        MatchObjectRef::TargetObject => self
                            .window
                            .resolving()
                            .and_then(|e| self.instruction_target(e).ok())
                            .and_then(|t| match t.choice().target {
                                TargetRef::Object(id) => Some(id),
                                _ => None,
                            })
                            .into_iter()
                            .collect(),
                        MatchObjectRef::TriggerSubject => cursor
                            .or_else(|| self.resolution_cursor())
                            .and_then(|c| self.execution_bindings(c.entry))
                            .and_then(|b| b.trigger.as_ref())
                            .map(|t| {
                                t.causes
                                    .members()
                                    .iter()
                                    .filter_map(|m| m.subject_object_id())
                                    .collect()
                            })
                            .unwrap_or_default(),
                        _ => Vec::new(),
                    };
                    let mut crewers = BTreeSet::new();
                    for oid in ids {
                        if let Some(set) = self.characteristics.crewed_by_this_turn.get(&oid) {
                            crewers.extend(set.iter().copied());
                        }
                    }
                    let count = crewers
                        .into_iter()
                        .filter(|&cid| {
                            filter.as_deref().is_none_or(|flt| {
                                evaluated.as_ref().is_some_and(|ev| {
                                    ev.get(cid).is_some_and(|obj| {
                                        self.matches_object_filter(
                                            *flt,
                                            obj,
                                            controller,
                                            ability_source,
                                            &BTreeSet::new(),
                                            ev,
                                        )
                                    })
                                })
                            })
                        })
                        .count();
                    RulesInteger::from_usize(count)
                }
                TurnEventMetric::ObjectInZone { subject, zone } => {
                    use crate::program::SourceZoneKind;
                    let ids: Vec<ObjectId> = match subject {
                        MatchObjectRef::AbilitySource => ability_source.into_iter().collect(),
                        MatchObjectRef::AttachedHost => ability_source
                            .and_then(|src| {
                                evaluated
                                    .as_ref()
                                    .and_then(|ev| ev.get(src))
                                    .and_then(|o| match o.attached_to {
                                        Some(TargetRef::Object(id)) => Some(id),
                                        _ => None,
                                    })
                            })
                            .into_iter()
                            .collect(),
                        MatchObjectRef::TargetObject => self
                            .window
                            .resolving()
                            .and_then(|e| self.instruction_target(e).ok())
                            .and_then(|t| match t.choice().target {
                                TargetRef::Object(id) => Some(id),
                                TargetRef::Stack(sid) => self
                                    .window
                                    .entries()
                                    .iter()
                                    .find(|se| se.id() == sid)
                                    .and_then(|se| match se.kind() {
                                        crate::stack_window::StackKind::CardSpell(id) => Some(*id),
                                        crate::stack_window::StackKind::ActivatedAbility {
                                            source,
                                        }
                                        | crate::stack_window::StackKind::TriggeredAbility {
                                            source,
                                        } => Some(source.id()),
                                        _ => None,
                                    }),
                                _ => None,
                            })
                            .into_iter()
                            .collect(),
                        MatchObjectRef::TriggerSubject => cursor
                            .or_else(|| self.resolution_cursor())
                            .and_then(|c| self.execution_bindings(c.entry))
                            .and_then(|b| b.trigger.as_ref())
                            .map(|t| {
                                t.causes
                                    .members()
                                    .iter()
                                    .filter_map(|m| m.subject_object_id())
                                    .collect()
                            })
                            .unwrap_or_default(),
                        MatchObjectRef::LastAffected
                        | MatchObjectRef::LastMovedToGraveyard
                        | MatchObjectRef::LastMovedToExile
                        | MatchObjectRef::LastMovedToHand
                        | MatchObjectRef::LastMovedToBattlefield => cursor
                            .map(|c| c.results.last_moved_objects.clone())
                            .unwrap_or_default(),
                        _ => Vec::new(),
                    };
                    let ok = evaluated.as_ref().is_some_and(|ev| {
                        ids.iter().any(|&oid| {
                            ev.get(oid).is_some_and(|o| {
                                matches!(
                                    (o.zone, zone),
                                    (ObjectZone::Battlefield, SourceZoneKind::Battlefield)
                                        | (ObjectZone::Graveyard(_), SourceZoneKind::Graveyard)
                                        | (ObjectZone::Hand(_), SourceZoneKind::Hand)
                                        | (ObjectZone::Exile, SourceZoneKind::Exile)
                                        | (ObjectZone::Command, SourceZoneKind::Command)
                                        | (ObjectZone::Stack, SourceZoneKind::Stack)
                                        | (ObjectZone::Library(_), SourceZoneKind::Library)
                                )
                            })
                        })
                    });
                    i64::from(ok).into()
                }
                TurnEventMetric::ObjectOnTopOfLibrary { subject } => {
                    let ids: Vec<ObjectId> = match subject {
                        MatchObjectRef::AbilitySource => ability_source.into_iter().collect(),
                        MatchObjectRef::AttachedHost => ability_source
                            .and_then(|src| {
                                evaluated
                                    .as_ref()
                                    .and_then(|ev| ev.get(src))
                                    .and_then(|o| match o.attached_to {
                                        Some(TargetRef::Object(id)) => Some(id),
                                        _ => None,
                                    })
                            })
                            .into_iter()
                            .collect(),
                        MatchObjectRef::TargetObject => self
                            .window
                            .resolving()
                            .and_then(|e| self.instruction_target(e).ok())
                            .and_then(|t| match t.choice().target {
                                TargetRef::Object(id) => Some(id),
                                TargetRef::Stack(sid) => self
                                    .window
                                    .entries()
                                    .iter()
                                    .find(|se| se.id() == sid)
                                    .and_then(|se| match se.kind() {
                                        crate::stack_window::StackKind::CardSpell(id) => Some(*id),
                                        crate::stack_window::StackKind::ActivatedAbility {
                                            source,
                                        }
                                        | crate::stack_window::StackKind::TriggeredAbility {
                                            source,
                                        } => Some(source.id()),
                                        _ => None,
                                    }),
                                _ => None,
                            })
                            .into_iter()
                            .collect(),
                        MatchObjectRef::RevealedTop => cursor
                            .and_then(|c| c.results.revealed_top_card)
                            .into_iter()
                            .collect(),
                        MatchObjectRef::TriggerSubject => cursor
                            .or_else(|| self.resolution_cursor())
                            .and_then(|c| self.execution_bindings(c.entry))
                            .and_then(|b| b.trigger.as_ref())
                            .map(|t| {
                                t.causes
                                    .members()
                                    .iter()
                                    .filter_map(|m| m.subject_object_id())
                                    .collect()
                            })
                            .unwrap_or_default(),
                        MatchObjectRef::LastAffected
                        | MatchObjectRef::LastMovedToGraveyard
                        | MatchObjectRef::LastMovedToExile
                        | MatchObjectRef::LastMovedToHand
                        | MatchObjectRef::LastMovedToBattlefield => cursor
                            .map(|c| c.results.last_moved_objects.clone())
                            .unwrap_or_default(),
                        _ => Vec::new(),
                    };
                    let ok = ids.iter().any(|&oid| {
                        self.window.cards().get(oid).is_some_and(|card| {
                            card.zone() == ObjectZone::Library(seat)
                                && self.window.cards().library(seat).first() == Some(&oid)
                        })
                    });
                    i64::from(ok).into()
                }
                TurnEventMetric::ObjectTargets { subject, filter } => {
                    let stack_entry = match subject {
                        MatchObjectRef::AbilitySource => self.window.resolving(),
                        MatchObjectRef::TriggerSubject => cursor
                            .or_else(|| self.resolution_cursor())
                            .and_then(|c| self.execution_bindings(c.entry))
                            .and_then(|b| b.trigger.as_ref())
                            .and_then(|t| t.causes.members().first())
                            .and_then(|m| match &m.related {
                                crate::occurrence::TriggerRelated::SpellCast(spell) => {
                                    let oid = spell.spell().object.id();
                                    self.window.entries().iter().find(|se| {
                                        matches!(
                                            se.kind(),
                                            crate::stack_window::StackKind::CardSpell(id) if *id == oid
                                        )
                                    })
                                }
                                _ => m.subject_object_id().and_then(|oid| {
                                    self.window.entries().iter().find(|se| {
                                        matches!(
                                            se.kind(),
                                            crate::stack_window::StackKind::CardSpell(id) if *id == oid
                                        )
                                    })
                                }),
                            }),
                        MatchObjectRef::TargetObject => self
                            .window
                            .resolving()
                            .and_then(|e| self.instruction_target(e).ok())
                            .and_then(|t| match t.choice().target {
                                TargetRef::Stack(sid) => {
                                    self.window.entries().iter().find(|se| se.id() == sid)
                                }
                                TargetRef::Object(oid) => self.window.entries().iter().find(|se| {
                                    matches!(
                                        se.kind(),
                                        crate::stack_window::StackKind::CardSpell(id) if *id == oid
                                    )
                                }),
                                _ => None,
                            }),
                        _ => None,
                    };
                    let ok = stack_entry.is_some_and(|se| {
                        se.targets()
                            .targets()
                            .iter()
                            .any(|row| match row.choice().target {
                                TargetRef::Player(_) => filter.is_none(),
                                TargetRef::Object(tid) => filter.as_deref().is_some_and(|flt| {
                                    evaluated.as_ref().is_some_and(|ev| {
                                        ev.get(tid).is_some_and(|obj| {
                                            self.matches_object_filter(
                                                *flt,
                                                obj,
                                                controller,
                                                ability_source,
                                                &BTreeSet::new(),
                                                ev,
                                            )
                                        })
                                    })
                                }),
                                TargetRef::Stack(_) => false,
                            })
                    });
                    i64::from(ok).into()
                }
                TurnEventMetric::LastCoinFlipsMatch { heads, min_count } => {
                    let flips = &self.characteristics.last_coin_flip_results;
                    let ok = (flips.len() >= usize::from(*min_count)
                        && flips.iter().all(|&won| won == *heads))
                        || cursor.is_some_and(|c| {
                            c.results.last_coin_flip_by_player.len() >= usize::from(*min_count)
                                && c.results
                                    .last_coin_flip_by_player
                                    .values()
                                    .all(|&won| won == *heads)
                        });
                    i64::from(ok).into()
                }
                TurnEventMetric::DestroyedByControllerThisTurn => i64::from(
                    self.characteristics
                        .destroyed_by_controller_this_turn
                        .get(&seat)
                        .copied()
                        .unwrap_or(0),
                )
                .into(),
                TurnEventMetric::HasAnotherUnattackedOpponent => {
                    let attacked: BTreeSet<SeatId> = self
                        .combat
                        .as_ref()
                        .map(|c| {
                            c.attackers()
                                .map(crate::combat::AttackingCreature::defender)
                                .collect()
                        })
                        .unwrap_or_default();
                    let has_unattacked = self
                        .opponents_of(seat)
                        .unwrap_or_default()
                        .into_iter()
                        .any(|p| !attacked.contains(&p));
                    i64::from(has_unattacked).into()
                }
                TurnEventMetric::LeastStatTieCount { filter, stat } => {
                    let empty_excl = BTreeSet::new();
                    let vals: Vec<RulesInteger> = evaluated
                        .as_ref()
                        .map(|ev| {
                            ev.objects
                                .values()
                                .filter(|obj| {
                                    obj.zone == ObjectZone::Battlefield
                                        && self.matches_object_filter(
                                            **filter,
                                            obj,
                                            controller,
                                            ability_source,
                                            &empty_excl,
                                            ev,
                                        )
                                })
                                .filter_map(|obj| {
                                    self.read_live_object_stat(obj.object, obj, *stat)
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    if let Some(min_val) = vals.iter().min() {
                        RulesInteger::from_usize(vals.iter().filter(|&v| v == min_val).count())
                    } else {
                        0.into()
                    }
                }
                TurnEventMetric::TappedLandForMana => {
                    let tapped = self
                        .characteristics
                        .tapped_land_for_mana_this_turn
                        .iter()
                        .any(|oid| {
                            evaluated
                                .as_ref()
                                .and_then(|ev| ev.get(*oid))
                                .is_some_and(|o| o.controller.unwrap_or(o.owner) == seat)
                        });
                    i64::from(tapped).into()
                }
                TurnEventMetric::StepCountThisTurn(step) => {
                    i64::from(self.characteristics.step_count_this_turn(*step)).into()
                }
                TurnEventMetric::SpellsOrAbilitiesCausedGuessOrPile => RulesInteger::from_usize(
                    self.characteristics.guess_or_pile_entry_count_this_turn(),
                ),
                TurnEventMetric::VotedRelativeToPlayer {
                    anchor,
                    same_choice,
                } => {
                    let anchor_seat = if *anchor == crate::program::ResolvingPlayer::Controller {
                        Some(controller)
                    } else {
                        self.resolving_player_identity_at(*anchor, cursor).ok()
                    };
                    let latest_vote_turn = self
                        .choice_history
                        .iter()
                        .rev()
                        .find(|r| r.category == crate::toolbox::ChoiceCategory::Vote)
                        .map(|r| r.turn);
                    let your_vote = anchor_seat.and_then(|anchor_seat| {
                        latest_vote_turn.and_then(|turn| {
                            self.choice_history
                                .iter()
                                .rev()
                                .find(|r| {
                                    r.turn == turn
                                        && r.category == crate::toolbox::ChoiceCategory::Vote
                                        && r.chooser == anchor_seat
                                })
                                .map(|r| &r.option_indices)
                        })
                    });
                    let their_vote = latest_vote_turn.and_then(|turn| {
                        self.choice_history
                            .iter()
                            .rev()
                            .find(|r| {
                                r.turn == turn
                                    && r.category == crate::toolbox::ChoiceCategory::Vote
                                    && r.chooser == seat
                            })
                            .map(|r| &r.option_indices)
                    });
                    let matched = your_vote.is_some_and(|yv| {
                        their_vote.is_some_and(|tv| {
                            if *same_choice {
                                tv.iter().any(|choice| yv.contains(choice))
                            } else {
                                tv.iter().any(|choice| !yv.contains(choice))
                            }
                        })
                    });
                    i64::from(matched).into()
                }
                TurnEventMetric::LastActionPairShares {
                    property,
                    nonland_only,
                } => {
                    use crate::program::SharedObjectProperty;
                    let ok = cursor.is_some_and(|c| {
                        let items: Vec<&crate::characteristics::ObjectCharacteristics> = c
                            .results
                            .last_action_lki
                            .iter()
                            .filter(|o| {
                                !*nonland_only || !o.current_types.contains(&CardType::Land)
                            })
                            .collect();
                        for i in 0..items.len() {
                            for j in (i + 1)..items.len() {
                                let (a, b) = (items[i], items[j]);
                                let shares = match property {
                                    SharedObjectProperty::Color => {
                                        !a.current_colors.is_disjoint(&b.current_colors)
                                    }
                                    SharedObjectProperty::ExactColorSet => {
                                        a.current_colors == b.current_colors
                                    }
                                    SharedObjectProperty::CardType => {
                                        !a.current_types.is_disjoint(&b.current_types)
                                    }
                                    SharedObjectProperty::PermanentType => {
                                        a.current_types.iter().any(|t| {
                                            matches!(
                                                t,
                                                CardType::Artifact
                                                    | CardType::Battle
                                                    | CardType::Creature
                                                    | CardType::Enchantment
                                                    | CardType::Land
                                                    | CardType::Planeswalker
                                            ) && b.current_types.contains(t)
                                        })
                                    }
                                    SharedObjectProperty::CreatureType => !a
                                        .current_creature_subtypes
                                        .is_disjoint(&b.current_creature_subtypes),
                                    SharedObjectProperty::LandType => !a
                                        .current_land_subtypes
                                        .is_disjoint(&b.current_land_subtypes),
                                    SharedObjectProperty::Name => a
                                        .current_names
                                        .iter()
                                        .any(|n| b.current_names.iter().any(|m| m == n)),
                                    SharedObjectProperty::ManaValue => {
                                        a.defined.mana_value == b.defined.mana_value
                                    }
                                    SharedObjectProperty::Controller => {
                                        a.controller.is_some() && a.controller == b.controller
                                    }
                                    SharedObjectProperty::PairedWith => {
                                        a.paired_with == Some(b.object)
                                    }
                                    SharedObjectProperty::Artist => a
                                        .printing_metadata
                                        .as_deref()
                                        .and_then(|m| m.artist.as_deref())
                                        .zip(
                                            b.printing_metadata
                                                .as_deref()
                                                .and_then(|m| m.artist.as_deref()),
                                        )
                                        .is_some_and(|(x, y)| {
                                            !x.trim().is_empty()
                                                && x.trim().eq_ignore_ascii_case(y.trim())
                                        }),
                                    SharedObjectProperty::CanEnchant
                                    | SharedObjectProperty::CanBeEnchantedBy
                                    | SharedObjectProperty::AttackedTarget
                                    | SharedObjectProperty::AttachedBy
                                    | SharedObjectProperty::PutOntoBattlefieldWith
                                    | SharedObjectProperty::SoleBlockerThisCombat => false,
                                };
                                if shares {
                                    return true;
                                }
                            }
                        }
                        false
                    });
                    i64::from(ok).into()
                }
            };
            per_seat_values.push(val);
        }
        Ok(per_seat_values)
    }
}
