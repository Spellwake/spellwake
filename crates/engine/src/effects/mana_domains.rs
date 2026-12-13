//! Finite least-fixed-point evaluation of the mana types permanents could produce.
use super::*;

impl EffectWindow {
    pub(super) fn exiled_with_source_colors(
        &self,
        source: ObjectId,
        world: &EvaluatedCharacteristics,
    ) -> BTreeSet<ManaType> {
        let mut colors = BTreeSet::new();
        for id in self
            .characteristics
            .linked_exiles
            .get(&source)
            .into_iter()
            .flatten()
            .chain(
                self.characteristics
                    .imprinted_cards
                    .get(&source)
                    .into_iter()
                    .flatten(),
            )
        {
            if let Some(obj) = world.objects.get(id)
                && obj.zone == ObjectZone::Exile
            {
                for color in &obj.current_colors {
                    colors.insert(match color {
                        crate::characteristics::Color::White => ManaType::White,
                        crate::characteristics::Color::Blue => ManaType::Blue,
                        crate::characteristics::Color::Black => ManaType::Black,
                        crate::characteristics::Color::Red => ManaType::Red,
                        crate::characteristics::Color::Green => ManaType::Green,
                    });
                }
            }
        }
        colors
    }

    pub(super) fn opponents_land_colors(
        &self,
        actor: SeatId,
    ) -> Result<BTreeSet<ManaType>, EffectError> {
        let opponents: BTreeSet<SeatId> = self
            .combat_rules
            .opponents(self.window.participants(), actor)?
            .into_iter()
            .collect();
        self.land_colors_for_players(&opponents)
    }

    pub(super) fn land_colors_for_players(
        &self,
        players: &BTreeSet<SeatId>,
    ) -> Result<BTreeSet<ManaType>, EffectError> {
        let world = self.evaluated_characteristics()?;
        let lands = world
            .objects
            .values()
            .filter(|object| {
                object.zone == ObjectZone::Battlefield && object.has_type(CardType::Land)
            })
            .collect::<Vec<_>>();
        let mut domains: BTreeMap<ObjectId, BTreeSet<ManaType>> = lands
            .iter()
            .map(|land| (land.object, BTreeSet::new()))
            .collect();
        loop {
            let previous = domains.clone();
            for land in &lands {
                let Some(controller) = land.controller else {
                    continue;
                };
                let mut colors: BTreeSet<_> = land
                    .intrinsic_mana
                    .iter()
                    .map(|kind| kind.mana_type())
                    .collect();
                if !land.granted_any_color_mana.is_empty() {
                    colors.extend(colored_mana());
                }
                colors.extend(land.granted_fixed_mana.values().copied());
                for ability in &land.printed_text.mana {
                    if land.abilities.mana.contains(&ability.id) {
                        colors.extend(self.possible_output(
                            &ability.output,
                            land.object,
                            controller,
                            &world,
                            &previous,
                        )?);
                    }
                }
                for output in land.inherited_mana.values() {
                    colors.extend(self.possible_output(
                        output,
                        land.object,
                        controller,
                        &world,
                        &previous,
                    )?);
                }
                domains.entry(land.object).or_default().extend(colors);
            }
            if domains == previous {
                break;
            }
        }
        Ok(lands
            .into_iter()
            .filter(|land| land.controller.is_some_and(|seat| players.contains(&seat)))
            .flat_map(|land| domains.get(&land.object).into_iter().flatten().copied())
            .filter(|color| *color != ManaType::Colourless)
            .collect())
    }

    fn compute_battlefield_mana_domains(
        &self,
        world: &EvaluatedCharacteristics,
    ) -> Result<BTreeMap<ObjectId, BTreeSet<ManaType>>, EffectError> {
        let permanents = world
            .objects
            .values()
            .filter(|object| object.zone == ObjectZone::Battlefield)
            .collect::<Vec<_>>();
        let mut domains: BTreeMap<ObjectId, BTreeSet<ManaType>> = permanents
            .iter()
            .map(|perm| (perm.object, BTreeSet::new()))
            .collect();
        loop {
            let previous = domains.clone();
            for perm in &permanents {
                let Some(perm_ctrl) = perm.controller else {
                    continue;
                };
                let mut colors: BTreeSet<_> = perm
                    .intrinsic_mana
                    .iter()
                    .map(|kind| kind.mana_type())
                    .collect();
                if !perm.granted_any_color_mana.is_empty() {
                    colors.extend(colored_mana());
                }
                colors.extend(perm.granted_fixed_mana.values().copied());
                for ability in &perm.printed_text.mana {
                    if perm.abilities.mana.contains(&ability.id) {
                        colors.extend(self.possible_output(
                            &ability.output,
                            perm.object,
                            perm_ctrl,
                            world,
                            &previous,
                        )?);
                    }
                }
                for output in perm.inherited_mana.values() {
                    colors.extend(self.possible_output(
                        output,
                        perm.object,
                        perm_ctrl,
                        world,
                        &previous,
                    )?);
                }
                domains.entry(perm.object).or_default().extend(colors);
            }
            if domains == previous {
                break;
            }
        }
        Ok(domains)
    }

    pub(super) fn producible_mana_for_object(
        &self,
        object: ObjectId,
        include_colorless: bool,
    ) -> Result<BTreeSet<ManaType>, EffectError> {
        let world = self.evaluated_characteristics()?;
        let domains = self.compute_battlefield_mana_domains(&world)?;
        Ok(domains
            .get(&object)
            .into_iter()
            .flatten()
            .copied()
            .filter(|color| include_colorless || *color != ManaType::Colourless)
            .collect())
    }

    pub(super) fn producible_mana_for_filter(
        &self,
        controller: SeatId,
        source_id: Option<ObjectId>,
        filter: &crate::program::ObjectFilter,
        include_colorless: bool,
    ) -> Result<BTreeSet<ManaType>, EffectError> {
        let world = self.evaluated_characteristics()?;
        let domains = self.compute_battlefield_mana_domains(&world)?;
        Ok(world
            .objects
            .values()
            .filter(|perm| {
                perm.zone == ObjectZone::Battlefield
                    && self.matches_object_filter(
                        *filter,
                        perm,
                        controller,
                        source_id,
                        &BTreeSet::new(),
                        &world,
                    )
            })
            .flat_map(|perm| domains.get(&perm.object).into_iter().flatten().copied())
            .filter(|color| include_colorless || *color != ManaType::Colourless)
            .collect())
    }

    fn possible_output(
        &self,
        output: &ManaOutput,
        source: ObjectId,
        controller: SeatId,
        world: &EvaluatedCharacteristics,
        domains: &BTreeMap<ObjectId, BTreeSet<ManaType>>,
    ) -> Result<BTreeSet<ManaType>, EffectError> {
        use crate::mana::{
            CounterManaYield, DynamicManaYield, SpecialColorYield, TriggeredManaRule,
        };
        let colors = match output {
            ManaOutput::Fixed(produced) => produced.keys().copied().collect(),
            ManaOutput::ChooseColor { colors, .. } | ManaOutput::ChooseColorHalf { colors, .. } => {
                colors.clone()
            }
            // Activation restrictions, costs, restrictions, and side effects do not limit what an ability could produce.
            ManaOutput::Modified { output, .. } => {
                self.possible_output(output, source, controller, world, domains)?
            }
            ManaOutput::Triggered(rule) => match rule {
                TriggeredManaRule::PermanentTappedForColorless => {
                    BTreeSet::from([ManaType::Colourless])
                }
                TriggeredManaRule::ImprintedLandTappedSameType
                | TriggeredManaRule::LandTappedBonus { bonus: None, .. }
                | TriggeredManaRule::LandTappedWhileMonarch => colored_mana(),
                TriggeredManaRule::LandTappedBonus {
                    bonus: Some(mt), ..
                } => BTreeSet::from([*mt]),
                TriggeredManaRule::LandTappedChosenColor { .. } => self
                    .entry_color_choices
                    .get(&source)
                    .copied()
                    .map(|mana| BTreeSet::from([mana]))
                    .unwrap_or_else(colored_mana),
                TriggeredManaRule::EnchantedLandTapped { extra } => match extra {
                    crate::mana::EnchantedLandManaBonus::Fixed(pool) => pool
                        .iter()
                        .filter(|(_, count)| count.is_positive())
                        .map(|(mana_type, _)| *mana_type)
                        .collect(),
                    crate::mana::EnchantedLandManaBonus::ChosenColor => self
                        .entry_color_choices
                        .get(&source)
                        .copied()
                        .map(|mana| BTreeSet::from([mana]))
                        .unwrap_or_else(colored_mana),
                    crate::mana::EnchantedLandManaBonus::AnyColor { .. }
                    | crate::mana::EnchantedLandManaBonus::AnyCombination { .. } => colored_mana(),
                },
            },
            ManaOutput::TwoColors { .. } => colored_mana(),
            ManaOutput::CounterBased(kind) => match kind {
                CounterManaYield::RemoveChargeForColor => colored_mana(),
                CounterManaYield::SourceCountersChosenColor(ck) => {
                    if self
                        .characteristics
                        .permanent_counter_count(source, *ck)
                        .is_positive()
                    {
                        colored_mana()
                    } else {
                        BTreeSet::new()
                    }
                }
                CounterManaYield::RemoveCounter { mana_type, .. } => BTreeSet::from([*mana_type]),
                CounterManaYield::RemoveStorageCounters => BTreeSet::from([ManaType::Colourless]),
                CounterManaYield::SourceChargeCounters => self
                    .characteristics
                    .charge
                    .get(&source)
                    .filter(|n| n.is_positive())
                    .map(|_| ManaType::Colourless)
                    .into_iter()
                    .collect(),
            },
            ManaOutput::Counted {
                mana_type,
                permanents,
            } => {
                if crate::characteristics::count_permanents(
                    self.window.cards(),
                    world,
                    source,
                    controller,
                    permanents,
                    &self.name_rules,
                )
                .is_positive()
                {
                    match mana_type {
                        Some(kind) => BTreeSet::from([*kind]),
                        None => colored_mana(),
                    }
                } else {
                    BTreeSet::new()
                }
            }
            ManaOutput::SpecialColor(kind) => match kind {
                SpecialColorYield::ChosenPlayerColor => colored_mana(),
                SpecialColorYield::HybridFilter { colors } => colors.iter().copied().collect(),
                SpecialColorYield::ColorCombination { colors, .. } => colors.clone(),
                SpecialColorYield::ColorsAmong(selector) => {
                    crate::characteristics::colors_among_permanents(
                        self.window.cards(),
                        world,
                        source,
                        controller,
                        selector,
                        &self.name_rules,
                    )
                }
                SpecialColorYield::ExiledWithSource => {
                    self.exiled_with_source_colors(source, world)
                }
                SpecialColorYield::DraftColorsForCardsNamed(card_name) => {
                    let mask = self
                        .characteristics
                        .draft_notes
                        .noted_colors(controller, card_name);
                    let mut colors = BTreeSet::new();
                    for (c, mt) in [
                        (crate::characteristics::Color::White, ManaType::White),
                        (crate::characteristics::Color::Blue, ManaType::Blue),
                        (crate::characteristics::Color::Black, ManaType::Black),
                        (crate::characteristics::Color::Red, ManaType::Red),
                        (crate::characteristics::Color::Green, ManaType::Green),
                    ] {
                        if mask.contains(c) {
                            colors.insert(mt);
                        }
                    }
                    colors
                }
                SpecialColorYield::SourceCircledColors => {
                    let mask = self
                        .window
                        .cards()
                        .get(source)
                        .and_then(|card| card.card_id())
                        .map(|cid| self.characteristics.draft_notes.circled_colors(cid))
                        .unwrap_or(crate::program::ColorMask::EMPTY);
                    let mut colors = BTreeSet::new();
                    for (c, mt) in [
                        (crate::characteristics::Color::White, ManaType::White),
                        (crate::characteristics::Color::Blue, ManaType::Blue),
                        (crate::characteristics::Color::Black, ManaType::Black),
                        (crate::characteristics::Color::Red, ManaType::Red),
                        (crate::characteristics::Color::Green, ManaType::Green),
                    ] {
                        if mask.contains(c) {
                            colors.insert(mt);
                        }
                    }
                    colors
                }
                SpecialColorYield::CommanderColorIdentity => {
                    self.commander_mana_colors(controller)?
                }
                SpecialColorYield::EntryChosenColor { fixed } => fixed
                    .iter()
                    .copied()
                    .chain(self.entry_color_choices.get(&source).copied())
                    .collect(),
                SpecialColorYield::EntryChosenColorOnly { .. } => self
                    .entry_color_choices
                    .get(&source)
                    .copied()
                    .into_iter()
                    .collect(),
                SpecialColorYield::OpponentsLandColors => {
                    let opponents = self
                        .combat_rules
                        .opponents(self.window.participants(), controller)?;
                    world
                        .objects
                        .values()
                        .filter(|land| {
                            land.zone == ObjectZone::Battlefield
                                && land.has_type(CardType::Land)
                                && land
                                    .controller
                                    .is_some_and(|seat| opponents.contains(&seat))
                        })
                        .flat_map(|land| domains.get(&land.object).into_iter().flatten().copied())
                        .filter(|color| *color != ManaType::Colourless)
                        .collect()
                }
                SpecialColorYield::SacrificedPermanentProducible => world
                    .objects
                    .values()
                    .filter(|perm| {
                        perm.zone == ObjectZone::Battlefield
                            && perm.controller == Some(controller)
                            && perm.object != source
                    })
                    .flat_map(|perm| domains.get(&perm.object).into_iter().flatten().copied())
                    .collect(),
                SpecialColorYield::ProducibleByFilter {
                    filter,
                    include_colorless,
                } => {
                    let excluded = BTreeSet::new();
                    world
                        .objects
                        .values()
                        .filter(|perm| {
                            perm.zone == ObjectZone::Battlefield
                                && perm.object != source
                                && self.matches_object_filter(
                                    **filter,
                                    perm,
                                    controller,
                                    Some(source),
                                    &excluded,
                                    world,
                                )
                        })
                        .flat_map(|perm| domains.get(&perm.object).into_iter().flatten().copied())
                        .filter(|color| *include_colorless || *color != ManaType::Colourless)
                        .collect()
                }
                SpecialColorYield::ColorsAmongZone { zone, filter } => {
                    let excluded = BTreeSet::new();
                    world
                        .objects
                        .values()
                        .filter(|obj| {
                            let zone_ok = match zone {
                                crate::program::SourceZoneFilter::Graveyard => {
                                    obj.zone == ObjectZone::Graveyard(controller)
                                }
                                crate::program::SourceZoneFilter::OpponentGraveyard => {
                                    matches!(obj.zone, ObjectZone::Graveyard(s) if s != controller)
                                }
                                crate::program::SourceZoneFilter::AnyGraveyard => {
                                    matches!(obj.zone, ObjectZone::Graveyard(_))
                                }
                                crate::program::SourceZoneFilter::Exile => {
                                    obj.zone == ObjectZone::Exile
                                }
                                crate::program::SourceZoneFilter::Hand => {
                                    obj.zone == ObjectZone::Hand(controller)
                                }
                                _ => false,
                            };
                            zone_ok
                                && self.matches_object_filter(
                                    **filter,
                                    obj,
                                    controller,
                                    Some(source),
                                    &excluded,
                                    world,
                                )
                        })
                        .flat_map(|obj| {
                            obj.defined.colors.iter().map(|c| match c {
                                crate::characteristics::Color::White => ManaType::White,
                                crate::characteristics::Color::Blue => ManaType::Blue,
                                crate::characteristics::Color::Black => ManaType::Black,
                                crate::characteristics::Color::Red => ManaType::Red,
                                crate::characteristics::Color::Green => ManaType::Green,
                            })
                        })
                        .collect()
                }
            },
            ManaOutput::Dynamic(kind) => match kind {
                DynamicManaYield::GreatestCreaturePower => {
                    if self
                        .battlefield_cost_value(
                            crate::program::CastCostValue::GreatestCreaturePower,
                            controller,
                            world,
                        )?
                        .is_positive()
                    {
                        colored_mana()
                    } else {
                        BTreeSet::new()
                    }
                }
                DynamicManaYield::ControlledCreaturePowerColor { .. } => colored_mana(),
                DynamicManaYield::ScaledExpr { mana_type, .. } => BTreeSet::from([*mana_type]),
                DynamicManaYield::ChosenColorScaledExpr(_) => colored_mana(),
                DynamicManaYield::ConditionalBundle {
                    condition,
                    normal,
                    fulfilled,
                } => {
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: self.window.active_player(),
                        step: self.current_step,
                        participants: self.window.participants(),
                        life: Some(&self.life),
                        combat: self.combat.as_ref(),
                        cards: self.window.cards(),
                        programs: &self.programs,
                        state: &self.characteristics,
                        objects: &world.objects,
                        source,
                        controller,
                        trigger_subject: None,
                        name_rules: &self.name_rules,
                        related_player: None,
                        defending_player: None,
                        mana: Some(&self.mana),
                    };
                    if crate::characteristics::eval_world_condition_expr(&ctx, condition) {
                        fulfilled.keys().copied().collect()
                    } else {
                        normal.keys().copied().collect()
                    }
                }
                DynamicManaYield::ConditionalAnyColor {
                    condition, normal, ..
                } => {
                    let ctx = crate::characteristics::WorldEvalCtx {
                        active_player: self.window.active_player(),
                        step: self.current_step,
                        participants: self.window.participants(),
                        life: Some(&self.life),
                        combat: self.combat.as_ref(),
                        cards: self.window.cards(),
                        programs: &self.programs,
                        state: &self.characteristics,
                        objects: &world.objects,
                        source,
                        controller,
                        trigger_subject: None,
                        name_rules: &self.name_rules,
                        related_player: None,
                        defending_player: None,
                        mana: Some(&self.mana),
                    };
                    if crate::characteristics::eval_world_condition_expr(&ctx, condition) {
                        colored_mana()
                    } else {
                        normal.keys().copied().collect()
                    }
                }
                DynamicManaYield::DoubleUnspentMana => self
                    .mana
                    .iter()
                    .filter(|&(&(player, _), amount)| player == controller && amount.is_positive())
                    .map(|(&(_, kind), _)| kind)
                    .collect(),
                DynamicManaYield::ConditionalControlledLandTypes {
                    requirements,
                    normal,
                    fulfilled,
                } => {
                    let qualified = requirements.iter().all(|required| {
                        world.objects.values().any(|object| {
                            object.zone == ObjectZone::Battlefield
                                && object.controller == Some(controller)
                                && object.has_type(CardType::Land)
                                && required.is_subset(&object.current_land_subtypes)
                        })
                    });
                    if qualified { fulfilled } else { normal }
                        .keys()
                        .copied()
                        .collect()
                }
            },
        };
        Ok(colors)
    }
}

pub(super) fn colored_mana() -> BTreeSet<ManaType> {
    ManaType::ALL
        .into_iter()
        .filter(|color| *color != ManaType::Colourless)
        .collect()
}
