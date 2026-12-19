//! Query, condition, state-track, and `ValueExpr` evaluation for the Universal Rules Toolbox.

use crate::{
    characteristics::{Color, EvaluatedCharacteristics, ObjectCharacteristics},
    effects::{CounterKind, EffectError, EffectWindow, ResolutionCursor},
    object_identity::{GameObject, ObjectId, ObjectZone},
    priority::SeatId,
    program::{
        AffectedPlayers, ColorMask, Comparison, ObjectFilter, ObjectStatKind, StatAggregate,
        ValueExpr,
    },
    stack_window::{StackEntry, StackEntryId, StackKind},
    targets::TargetRef,
    toolbox::{
        BindingId, ConditionExpr, ExecEnv, ExecValue, ObjectQuery, ObjectSnapshot, PlayerSelector,
        QuerySlice, QueryZone, StateTrackKey, StateTrackKeySpec, StateTrackScope,
    },
};
use spellwake_contracts::RulesInteger;
use std::collections::{BTreeMap, BTreeSet};

fn colors_to_mask(colors: &BTreeSet<Color>) -> ColorMask {
    colors
        .iter()
        .copied()
        .fold(ColorMask::EMPTY, ColorMask::with)
}

fn compare_values(lhs: &RulesInteger, op: Comparison, rhs: &RulesInteger) -> bool {
    op.evaluate(lhs, rhs)
}

pub(in crate::effects) fn snapshot_stat(
    snap: &ObjectSnapshot,
    stat: ObjectStatKind,
) -> Option<RulesInteger> {
    match stat {
        ObjectStatKind::Power | ObjectStatKind::BasePower => snap.power.clone(),
        ObjectStatKind::Toughness | ObjectStatKind::BaseToughness => snap.toughness.clone(),
        ObjectStatKind::ManaValue => Some(snap.mana_value.clone()),
        ObjectStatKind::Loyalty => Some(
            snap.counters
                .get(&CounterKind::Loyalty)
                .cloned()
                .unwrap_or_else(|| RulesInteger::from(0)),
        ),
        ObjectStatKind::ColorCount => Some(RulesInteger::from_usize(snap.colors.len())),
        ObjectStatKind::Intensity => Some(RulesInteger::from(i64::from(snap.intensity))),
        ObjectStatKind::MutatedCount
        | ObjectStatKind::TimesAttackedThisTurn
        | ObjectStatKind::EntryChosenNumber
        | ObjectStatKind::ColoredManaSymbols
        | ObjectStatKind::ManaSymbolsOfColor(_)
        | ObjectStatKind::TimesRegeneratedThisTurn
        | ObjectStatKind::TotalToxic
        | ObjectStatKind::ModesChosen
        | ObjectStatKind::HasNonKeywordAbilities
        | ObjectStatKind::WordsInName
        | ObjectStatKind::UniqueVowelsInName
        | ObjectStatKind::ChosenLetterCountInName(_)
        | ObjectStatKind::LinesOfRulesText
        | ObjectStatKind::LinesOfFlavorText
        | ObjectStatKind::CapitalLettersInRulesText
        | ObjectStatKind::PunctuationMarksInTextBox
        | ObjectStatKind::MaxNumberInTextBox
        | ObjectStatKind::RefersToAnyCounter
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
        | ObjectStatKind::SharedCardTypesWithSourceExiled
        | ObjectStatKind::SharedColorsWithSourceChosen
        | ObjectStatKind::ExcessDamageDealtThisResolution
        | ObjectStatKind::MarkedDamage
        | ObjectStatKind::ChecklistAllMarked
        | ObjectStatKind::TriggeredAbilityCount => Some(RulesInteger::from(0)),
    }
}

fn mask_to_colors(mask: ColorMask) -> BTreeSet<Color> {
    let mut set = BTreeSet::new();
    for color in [
        Color::White,
        Color::Blue,
        Color::Black,
        Color::Red,
        Color::Green,
    ] {
        if mask.contains(color) {
            set.insert(color);
        }
    }
    set
}

fn live_stat(card: &ObjectCharacteristics, stat: ObjectStatKind) -> Option<RulesInteger> {
    match stat {
        ObjectStatKind::Power => card
            .power_toughness
            .as_ref()
            .map(|pt| pt.derived.power.clone()),
        ObjectStatKind::Toughness => card
            .power_toughness
            .as_ref()
            .map(|pt| pt.derived.toughness.clone()),
        ObjectStatKind::BasePower => card
            .power_toughness
            .as_ref()
            .map(|pt| pt.base.power.clone()),
        ObjectStatKind::BaseToughness => card
            .power_toughness
            .as_ref()
            .map(|pt| pt.base.toughness.clone()),
        ObjectStatKind::ManaValue => Some(card.defined.mana_value.clone()),
        ObjectStatKind::Loyalty => Some(
            card.defined
                .printed_loyalty
                .clone()
                .unwrap_or_else(|| RulesInteger::from(0)),
        ),
        ObjectStatKind::ColorCount => Some(RulesInteger::from_usize(card.current_colors.len())),
        ObjectStatKind::Intensity => Some(RulesInteger::from(i64::from(card.intensity))),
        ObjectStatKind::ColoredManaSymbols => Some(card.defined.total_colored_mana_symbols.clone()),
        ObjectStatKind::ManaSymbolsOfColor(color) => Some(
            card.defined
                .colored_mana_symbols
                .get(&color)
                .cloned()
                .unwrap_or_else(|| RulesInteger::from(0)),
        ),
        ObjectStatKind::HasNonKeywordAbilities => Some(RulesInteger::from(i64::from(
            card.has_non_keyword_abilities(),
        ))),
        ObjectStatKind::WordsInName => Some(RulesInteger::from_usize(
            crate::program::count_words_in_names(&card.current_names),
        )),
        ObjectStatKind::UniqueVowelsInName => Some(RulesInteger::from_usize(
            crate::program::count_unique_vowels_in_names(&card.current_names),
        )),
        ObjectStatKind::TriggeredAbilityCount => {
            Some(RulesInteger::from_usize(card.printed_text.triggered.len()))
        }
        ObjectStatKind::MutatedCount
        | ObjectStatKind::TimesAttackedThisTurn
        | ObjectStatKind::EntryChosenNumber
        | ObjectStatKind::TimesRegeneratedThisTurn
        | ObjectStatKind::TotalToxic
        | ObjectStatKind::ModesChosen
        | ObjectStatKind::ChosenLetterCountInName(_)
        | ObjectStatKind::LinesOfRulesText
        | ObjectStatKind::LinesOfFlavorText
        | ObjectStatKind::CapitalLettersInRulesText
        | ObjectStatKind::PunctuationMarksInTextBox
        | ObjectStatKind::MaxNumberInTextBox
        | ObjectStatKind::RefersToAnyCounter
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
        | ObjectStatKind::SharedCardTypesWithSourceExiled
        | ObjectStatKind::SharedColorsWithSourceChosen
        | ObjectStatKind::ExcessDamageDealtThisResolution
        | ObjectStatKind::MarkedDamage
        | ObjectStatKind::ChecklistAllMarked => None,
    }
}

fn aggregate_stats(values: Vec<RulesInteger>, op: StatAggregate) -> RulesInteger {
    if values.is_empty() {
        return RulesInteger::from(0);
    }
    match op {
        StatAggregate::Sum => values
            .into_iter()
            .fold(RulesInteger::from(0), |acc, v| acc.plus(&v)),
        StatAggregate::Max => values
            .into_iter()
            .max()
            .unwrap_or_else(|| RulesInteger::from(0)),
        StatAggregate::Min => values
            .into_iter()
            .min()
            .unwrap_or_else(|| RulesInteger::from(0)),
        StatAggregate::CountDistinct => {
            let distinct: BTreeSet<RulesInteger> = values.into_iter().collect();
            RulesInteger::from_usize(distinct.len())
        }
    }
}

impl EffectWindow {
    /// Returns true if `object`'s printed mana cost can be paid by some amount of, or all of,
    /// the mana spent on `{X}` for the currently resolving spell or ability (e.g. Illusionary Mask).
    pub(crate) fn object_mana_cost_payable_by_spent_x(&self, object: ObjectId) -> bool {
        let Some(resolving) = self.window.resolving() else {
            return false;
        };
        let Some(chosen_x) = resolving.chosen_x() else {
            return false;
        };
        let Some(card_id) = self
            .window
            .cards()
            .get(object)
            .and_then(GameObject::card_id)
        else {
            return false;
        };
        let Some(program) = self.programs.get(&card_id) else {
            return false;
        };
        let Some(printed_cost) = program.printed_mana_cost() else {
            return false;
        };
        let snow_mana_count: u8 = program
            .extra_cast_costs
            .iter()
            .filter_map(|c| match c {
                crate::activated::ExtraActivationCost::PaySnowMana(n) => Some(n.get()),
                _ => None,
            })
            .fold(0u8, u8::saturating_add);
        resolving.cast_summary().can_pay_mana_cost(
            printed_cost,
            &program.hybrid_symbols,
            snow_mana_count,
            chosen_x,
        )
    }
    /// Capture an immutable LKI [`ObjectSnapshot`] for `id` from `evaluated`.
    pub(in crate::effects) fn capture_object_snapshot(
        &self,
        id: ObjectId,
        evaluated: &EvaluatedCharacteristics,
    ) -> Option<ObjectSnapshot> {
        let obj = self.window.cards().get(id)?;
        Some(self.snapshot_from_game_object_and_chars(obj, evaluated.get(id)))
    }

    /// Build an LKI [`ObjectSnapshot`] from a captured `GameObject` and its pre-move `ObjectCharacteristics`.
    pub(in crate::effects) fn snapshot_from_game_object_and_chars(
        &self,
        obj: &crate::object_identity::GameObject,
        chars: Option<&crate::characteristics::ObjectCharacteristics>,
    ) -> ObjectSnapshot {
        let id = obj.id();
        let mut counters = BTreeMap::new();
        for kind in self.characteristics.present_permanent_counter_kinds(id) {
            let count = self.counters_of_kind(id, kind);
            if count.is_positive() {
                counters.insert(kind, count);
            }
        }
        if let Some(c) = chars {
            if c.plus_one_counters.is_positive() {
                counters
                    .entry(CounterKind::PlusOne)
                    .or_insert_with(|| c.plus_one_counters.clone());
            }
            if c.blessing_counters.is_positive() {
                counters
                    .entry(CounterKind::Blessing)
                    .or_insert_with(|| c.blessing_counters.clone());
            }
            if c.charge_counters.is_positive() {
                counters
                    .entry(CounterKind::Charge)
                    .or_insert_with(|| c.charge_counters.clone());
            }
        }
        ObjectSnapshot {
            object: id,
            card: obj.card_id(),
            owner: obj.owner(),
            controller: chars
                .and_then(|c| c.controller)
                .or_else(|| obj.controller())
                .unwrap_or_else(|| obj.owner()),
            zone: obj.zone(),
            power: chars
                .and_then(|c| c.power_toughness.as_ref())
                .map(|pt| pt.derived.power.clone()),
            toughness: chars
                .and_then(|c| c.power_toughness.as_ref())
                .map(|pt| pt.derived.toughness.clone()),
            mana_value: chars
                .map(|c| c.defined.mana_value.clone())
                .unwrap_or_else(|| RulesInteger::from(0)),
            card_types: chars.map(|c| c.current_types.clone()).unwrap_or_default(),
            supertypes: chars
                .map(|c| c.current_supertypes.clone())
                .unwrap_or_default(),
            colors: chars
                .map(|c| colors_to_mask(&c.current_colors))
                .unwrap_or(ColorMask::EMPTY),
            subtypes: chars
                .map(|c| c.current_creature_subtypes.clone())
                .unwrap_or_default(),
            land_subtypes: chars
                .map(|c| c.current_land_subtypes.clone())
                .unwrap_or_default(),
            artifact_subtypes: chars
                .map(|c| c.current_artifact_subtypes.clone())
                .unwrap_or_default(),
            enchantment_subtypes: chars
                .map(|c| c.current_enchantment_subtypes.clone())
                .unwrap_or_default(),
            planeswalker_subtypes: chars
                .map(|c| c.current_planeswalker_subtypes.clone())
                .unwrap_or_default(),
            spell_subtypes: chars
                .map(|c| c.current_spell_subtypes.clone())
                .unwrap_or_default(),
            keywords: chars.map(|c| c.keywords.clone()).unwrap_or_default(),
            tapped: obj.tapped(),
            counters,
            intensity: chars.map_or(0, |c| c.intensity),
            attacking: self
                .combat
                .as_ref()
                .is_some_and(|c| c.attacker(id).is_some()),
            blocking: self
                .combat
                .as_ref()
                .is_some_and(|c| c.blocker(id).is_some()),
        }
    }

    /// Build an LKI [`ObjectSnapshot`] from a retained [`crate::occurrence::SupportedAppearance`].
    pub(in crate::effects) fn snapshot_from_appearance(
        &self,
        appearance: &crate::occurrence::SupportedAppearance,
    ) -> ObjectSnapshot {
        let mana_value = appearance
            .object
            .card_id()
            .and_then(|cid| self.programs.get(&cid))
            .map(crate::program::Program::mana_value)
            .unwrap_or_else(|| RulesInteger::from(0));
        ObjectSnapshot {
            object: appearance.object.id(),
            card: appearance.object.card_id(),
            owner: appearance.object.owner(),
            controller: appearance
                .object
                .controller()
                .unwrap_or_else(|| appearance.object.owner()),
            zone: appearance.object.zone(),
            power: appearance
                .current_power_toughness
                .as_ref()
                .map(|pt| pt.power.clone()),
            toughness: appearance
                .current_power_toughness
                .as_ref()
                .map(|pt| pt.toughness.clone()),
            mana_value,
            card_types: appearance.types.clone(),
            supertypes: appearance.current_supertypes.clone(),
            colors: colors_to_mask(&appearance.colors),
            subtypes: appearance.creature_subtypes.clone(),
            land_subtypes: appearance.land_subtypes.clone(),
            artifact_subtypes: appearance.artifact_subtypes.clone(),
            enchantment_subtypes: appearance.enchantment_subtypes.clone(),
            planeswalker_subtypes: appearance.planeswalker_subtypes.clone(),
            spell_subtypes: appearance.spell_subtypes.clone(),
            keywords: appearance.keywords.clone(),
            tapped: appearance.object.tapped(),
            counters: appearance
                .battlefield_all_counters
                .clone()
                .unwrap_or_default(),
            intensity: appearance.intensity,
            attacking: appearance.attacking,
            blocking: appearance.blocking,
        }
    }

    /// Build a printed-characteristics fallback [`ObjectSnapshot`] from a `GameObject` and its `Program`.
    pub(in crate::effects) fn snapshot_from_program(
        obj: &crate::object_identity::GameObject,
        program: &crate::program::Program,
    ) -> ObjectSnapshot {
        let baseline_pt = program
            .permanent()
            .and_then(|p| p.printed_pt.as_ref())
            .map(crate::characteristics::PrintedPowerToughness::baseline);
        let colors = if program
            .printed_keywords
            .contains(&crate::characteristics::KeywordAbility::Devoid)
        {
            ColorMask::EMPTY
        } else {
            colors_to_mask(&program.defined_colors())
        };
        ObjectSnapshot {
            object: obj.id(),
            card: obj.card_id(),
            owner: obj.owner(),
            controller: obj.controller().unwrap_or_else(|| obj.owner()),
            zone: obj.zone(),
            power: baseline_pt.as_ref().map(|pt| pt.power.clone()),
            toughness: baseline_pt.as_ref().map(|pt| pt.toughness.clone()),
            mana_value: program.mana_value(),
            card_types: program.card_types.clone(),
            supertypes: program.supertypes.clone(),
            colors,
            subtypes: program.creature_subtypes.clone(),
            land_subtypes: program.land_subtypes.clone(),
            artifact_subtypes: program.artifact_subtypes.clone(),
            enchantment_subtypes: program.enchantment_subtypes.clone(),
            planeswalker_subtypes: program.planeswalker_subtypes.clone(),
            spell_subtypes: program.spell_subtypes.clone(),
            keywords: program.printed_keywords.clone(),
            tapped: obj.tapped(),
            counters: BTreeMap::new(),
            intensity: program.starting_intensity,
            attacking: false,
            blocking: false,
        }
    }

    /// Match an LKI [`ObjectSnapshot`] against an [`ObjectFilter`] when the object is no
    /// longer live on the battlefield or has ceased to exist (CR 400.7, 608.2h).
    pub(in crate::effects) fn snapshot_matches_filter(
        &self,
        snap: &ObjectSnapshot,
        filter: ObjectFilter,
        controller: SeatId,
        source: Option<ObjectId>,
    ) -> bool {
        use crate::program::{
            ControllerFilter, ManaValueFilter, ObjectFilterFlags, PowerFilter, SourceRelation,
            SubtypeFilter, ToughnessFilter,
        };
        let colors = mask_to_colors(snap.colors);
        let has_any_counter = snap.counters.values().any(RulesInteger::is_positive);
        let is_even = |v: &RulesInteger| v.to_usize().is_some_and(|n| n.is_multiple_of(2));

        let clause_ok = |c: &crate::program::ObjectClause| -> bool {
            if !c.any_types.matches_any(&snap.card_types)
                || !c.required_types.matches_all(&snap.card_types)
                || !c.forbidden_types.matches_none(&snap.card_types)
            {
                return false;
            }
            if !c.required_supertypes.matches_all(&snap.supertypes)
                || !c.forbidden_supertypes.matches_none(&snap.supertypes)
            {
                return false;
            }
            let is_historic = snap
                .card_types
                .contains(&crate::characteristics::CardType::Artifact)
                || snap
                    .supertypes
                    .contains(&crate::program::Supertype::Legendary)
                || snap
                    .enchantment_subtypes
                    .contains(&crate::program::EnchantmentSubtype::Saga);
            if c.flags.contains(ObjectFilterFlags::HISTORIC) && !is_historic {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::NON_HISTORIC) && is_historic {
                return false;
            }
            if let Some(expected_tapped) = c.tapped
                && snap.tapped != Some(expected_tapped)
            {
                return false;
            }
            let combat_ok = match c.combat {
                crate::program::CombatFilter::Attacking => snap.attacking,
                crate::program::CombatFilter::Blocking => snap.blocking,
                crate::program::CombatFilter::AttackingOrBlocking => {
                    snap.attacking || snap.blocking
                }
                crate::program::CombatFilter::NotAttacking => !snap.attacking,
                crate::program::CombatFilter::NotAttackingOrBlocking => {
                    !snap.attacking && !snap.blocking
                }
                _ => true,
            };
            if !combat_ok {
                return false;
            }
            if let Some(keyword) = c.keyword
                && !snap.keywords.contains(&keyword)
            {
                return false;
            }
            if c.forbidden_keywords()
                .into_iter()
                .flatten()
                .any(|keyword| snap.keywords.contains(&keyword))
            {
                return false;
            }
            if let Some(req_token) = c.token {
                let is_token = snap.card.is_none();
                if is_token != req_token {
                    return false;
                }
            }
            if !c.color.matches(&colors) {
                return false;
            }
            match c.subtypes {
                SubtypeFilter::Any => {}
                SubtypeFilter::Has(k) => {
                    if !snap.subtypes.contains(&k) {
                        return false;
                    }
                }
                SubtypeFilter::Lacks(k) => {
                    if snap.subtypes.contains(&k) {
                        return false;
                    }
                }
                SubtypeFilter::AnyOf(ks) => {
                    if !ks.iter().any(|k| snap.subtypes.contains(k)) {
                        return false;
                    }
                }
                SubtypeFilter::NoneOf(ks) => {
                    if ks.iter().any(|k| snap.subtypes.contains(k)) {
                        return false;
                    }
                }
                other => {
                    if let Some(matched) = other.matches_sets(
                        &snap.subtypes,
                        &snap.land_subtypes,
                        &snap.artifact_subtypes,
                        &snap.enchantment_subtypes,
                        &snap.planeswalker_subtypes,
                        &snap.spell_subtypes,
                        false,
                    ) && !matched
                    {
                        return false;
                    }
                }
            }
            let participants = self.window.participants();
            let seat_matches = |cf: ControllerFilter, seat: SeatId, owner_seat: SeatId| -> bool {
                match cf {
                    ControllerFilter::Any => true,
                    ControllerFilter::You => seat == controller,
                    ControllerFilter::OwnerYou => owner_seat == controller,
                    ControllerFilter::YourTeam => {
                        crate::variants::are_teammates(&self.seat_teams, controller, seat)
                    }
                    ControllerFilter::TargetPlayersTeam => self
                        .resolving_player(crate::program::ResolvingPlayer::TargetPlayer)
                        .is_ok_and(|target_seat| {
                            crate::variants::are_teammates(&self.seat_teams, target_seat, seat)
                        }),
                    ControllerFilter::NotYou => seat != controller,
                    ControllerFilter::Opponent => {
                        self.characteristics
                            .is_opponent_of(participants, controller, seat)
                    }
                    ControllerFilter::OwnerOpponent => {
                        self.characteristics
                            .is_opponent_of(participants, controller, owner_seat)
                    }
                    ControllerFilter::OpponentOf(Some(anchor)) => self
                        .characteristics
                        .is_opponent_of(participants, anchor, seat),
                    ControllerFilter::Player(req) => seat == req,
                    ControllerFilter::ActivePlayer => seat == self.effective_active_player(None),
                    ControllerFilter::DefendingPlayer => self
                        .resolving_player(crate::program::ResolvingPlayer::DefendingPlayer)
                        .is_ok_and(|dp| seat == dp),
                    ControllerFilter::TargetPlayer => self
                        .resolving_player(crate::program::ResolvingPlayer::TargetPlayer)
                        .is_ok_and(|tp| seat == tp),
                    ControllerFilter::TargetOpponent => self
                        .resolving_player(crate::program::ResolvingPlayer::TargetPlayer)
                        .is_ok_and(|tp| {
                            seat == tp
                                && self
                                    .characteristics
                                    .is_opponent_of(participants, controller, tp)
                        }),
                    ControllerFilter::EnchantedPlayer => self
                        .enchanted_player_of(source)
                        .is_some_and(|ep| seat == ep),
                    ControllerFilter::ChallengeDeck => {
                        self.characteristics.challenge_deck_seat == Some(seat)
                    }
                    ControllerFilter::ChallengeHeroes => self
                        .characteristics
                        .challenge_deck_seat
                        .is_some_and(|cd| seat != cd),
                    ControllerFilter::PlayerToLeft => {
                        self.window.seating_neighbor(controller, true) == Some(seat)
                    }
                    ControllerFilter::PlayerToRight => {
                        self.window.seating_neighbor(controller, false) == Some(seat)
                    }
                    ControllerFilter::PlayerToLeftOfLoopPlayer => {
                        self.resolve_loop_player_neighbor(controller, true) == Some(seat)
                    }
                    ControllerFilter::PlayerToRightOfLoopPlayer => {
                        self.resolve_loop_player_neighbor(controller, false) == Some(seat)
                    }
                    ControllerFilter::NextPlayerInDirection(slot) => {
                        self.resolve_next_player_in_direction(controller, slot) == Some(seat)
                    }
                    ControllerFilter::RelatedPlayer
                    | ControllerFilter::FirstTargetController
                    | ControllerFilter::OpponentOf(None)
                    | ControllerFilter::OtherOpponent => false,
                }
            };
            if !seat_matches(c.controller, snap.controller, snap.owner)
                || !seat_matches(c.owner, snap.owner, snap.owner)
            {
                return false;
            }
            match c.source_relation {
                SourceRelation::SelfObject => {
                    if source != Some(snap.object) {
                        return false;
                    }
                }
                SourceRelation::OtherThanAbilitySource
                | SourceRelation::OtherThanTriggerSource
                | SourceRelation::OtherThanAbilitySourceAndAttachedHost
                | SourceRelation::OtherThanAbilitySourceAndTriggerSubject => {
                    if source == Some(snap.object) {
                        return false;
                    }
                }
                SourceRelation::OtherThanBound(id) if snap.object == id => {
                    return false;
                }
                SourceRelation::NotPhasedOutWithSelf => {
                    if let Some(src) = source
                        && self
                            .characteristics
                            .was_phased_out_by_source(src, snap.object)
                    {
                        return false;
                    }
                }
                SourceRelation::NotPhasedOutWithBound(src)
                    if self
                        .characteristics
                        .was_phased_out_by_source(src, snap.object) =>
                {
                    return false;
                }
                _ => {}
            }
            if c.mana_cost_payable_by_spent_x
                && !self.object_mana_cost_payable_by_spent_x(snap.object)
            {
                return false;
            }
            match c.power {
                PowerFilter::Any => {}
                PowerFilter::AtLeast(min) | PowerFilter::BaseAtLeast(min) => {
                    if !snap
                        .power
                        .as_ref()
                        .is_some_and(|p| *p >= RulesInteger::from(i64::from(min)))
                    {
                        return false;
                    }
                }
                PowerFilter::AtMost(max) | PowerFilter::BaseAtMost(max) => {
                    if !snap
                        .power
                        .as_ref()
                        .is_some_and(|p| *p <= RulesInteger::from(i64::from(max)))
                    {
                        return false;
                    }
                }
                PowerFilter::Equal(eq) | PowerFilter::BaseEqual(eq) => {
                    if !snap
                        .power
                        .as_ref()
                        .is_some_and(|p| *p == RulesInteger::from(i64::from(eq)))
                    {
                        return false;
                    }
                }
                PowerFilter::PowerOrToughnessAtMost(max) => {
                    let bound = RulesInteger::from(i64::from(max));
                    let p_ok = snap.power.as_ref().is_some_and(|p| *p <= bound);
                    let t_ok = snap.toughness.as_ref().is_some_and(|t| *t <= bound);
                    if !p_ok && !t_ok {
                        return false;
                    }
                }
                PowerFilter::TotalPtAtMost(max) => {
                    let bound = RulesInteger::from(i64::from(max));
                    let Some((p, t)) = snap.power.as_ref().zip(snap.toughness.as_ref()) else {
                        return false;
                    };
                    if p.plus(t) > bound {
                        return false;
                    }
                }
                _ => {}
            }
            match c.toughness {
                ToughnessFilter::Any => {}
                ToughnessFilter::AtLeast(min) | ToughnessFilter::BaseAtLeast(min) => {
                    if !snap
                        .toughness
                        .as_ref()
                        .is_some_and(|t| *t >= RulesInteger::from(i64::from(min)))
                    {
                        return false;
                    }
                }
                ToughnessFilter::AtMost(max) => {
                    if !snap
                        .toughness
                        .as_ref()
                        .is_some_and(|t| *t <= RulesInteger::from(i64::from(max)))
                    {
                        return false;
                    }
                }
                ToughnessFilter::BaseAtMost(max) => {
                    if !snap
                        .toughness
                        .as_ref()
                        .is_some_and(|t| *t <= RulesInteger::from(i64::from(max)))
                    {
                        return false;
                    }
                }
                ToughnessFilter::Equal(eq) | ToughnessFilter::BaseEqual(eq)
                    if !snap
                        .toughness
                        .as_ref()
                        .is_some_and(|t| *t == RulesInteger::from(i64::from(eq))) =>
                {
                    return false;
                }
                _ => {}
            }
            match c.mana_value {
                ManaValueFilter::Any => {}
                ManaValueFilter::AtMost(max) => {
                    if snap.mana_value > RulesInteger::from(i64::from(max)) {
                        return false;
                    }
                }
                ManaValueFilter::AtLeast(min) => {
                    if snap.mana_value < RulesInteger::from(i64::from(min)) {
                        return false;
                    }
                }
                ManaValueFilter::Equal(eq) => {
                    if snap.mana_value != RulesInteger::from(i64::from(eq)) {
                        return false;
                    }
                }
                ManaValueFilter::Even => {
                    if !is_even(&snap.mana_value) {
                        return false;
                    }
                }
                ManaValueFilter::Odd if is_even(&snap.mana_value) => {
                    return false;
                }
                ManaValueFilter::ExactGenericOnly { min, max }
                    if !self
                        .copiable_program(snap.object)
                        .is_some_and(|p| p.has_exact_generic_mana_cost_in(min, max)) =>
                {
                    return false;
                }
                _ => {}
            }
            if let Some(kind) = c.required_counter_kind
                && !snap
                    .counters
                    .get(&kind)
                    .is_some_and(RulesInteger::is_positive)
            {
                return false;
            }
            if let Some(kind) = c.forbidden_counter_kind
                && snap
                    .counters
                    .get(&kind)
                    .is_some_and(RulesInteger::is_positive)
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::WITH_ANY_COUNTER) && !has_any_counter {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::WITHOUT_COUNTERS) && has_any_counter {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::WITH_PLUS_ONE_COUNTER)
                && !snap
                    .counters
                    .get(&CounterKind::PlusOne)
                    .is_some_and(RulesInteger::is_positive)
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::WITH_MINUS_ONE_COUNTER)
                && !snap
                    .counters
                    .get(&CounterKind::MinusOne)
                    .is_some_and(RulesInteger::is_positive)
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::EVEN_MANA_VALUE) && !is_even(&snap.mana_value) {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::ODD_MANA_VALUE) && is_even(&snap.mana_value) {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::NOT_OWNED_BY_CONTROLLER)
                && snap.owner == snap.controller
            {
                return false;
            }
            if c.flags.contains(ObjectFilterFlags::SAME_TOTAL_PT)
                && !snap
                    .power
                    .as_ref()
                    .zip(snap.toughness.as_ref())
                    .is_some_and(|(p, t)| p == t)
            {
                return false;
            }
            if c.flags
                .contains(ObjectFilterFlags::POWER_GREATER_THAN_TOUGHNESS)
                && !snap
                    .power
                    .as_ref()
                    .zip(snap.toughness.as_ref())
                    .is_some_and(|(p, t)| p > t)
            {
                return false;
            }
            if c.flags
                .contains(ObjectFilterFlags::TOUGHNESS_GREATER_THAN_POWER)
                && !snap
                    .power
                    .as_ref()
                    .zip(snap.toughness.as_ref())
                    .is_some_and(|(p, t)| t > p)
            {
                return false;
            }
            true
        };
        filter.any_clause(clause_ok)
    }

    /// Evaluate whether an object paired with optional LKI characteristics/snapshot matches `filter`.
    /// Uses live characteristics when the object is still on the battlefield (or moved between
    /// non-battlefield zones), and falls back to pre-move LKI when it left the battlefield or
    /// ceased to exist (CR 400.7, 608.2h).
    // Flat borrowed arguments avoid allocating a wrapper struct on hot filter checks.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::effects) fn object_or_lki_passes_filter(
        &self,
        id: Option<ObjectId>,
        lki: Option<&ObjectCharacteristics>,
        snap: Option<&ObjectSnapshot>,
        filter: ObjectFilter,
        controller: SeatId,
        source_id: Option<ObjectId>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        let excluded = BTreeSet::new();
        if let Some(oid) = id
            && let Some(live) = evaluated.get(oid)
        {
            let left_battlefield = (lki.is_some_and(|c| c.zone == ObjectZone::Battlefield)
                || snap.is_some_and(|s| s.zone == ObjectZone::Battlefield))
                && live.zone != ObjectZone::Battlefield;
            if left_battlefield {
                if let Some(before_chars) = lki {
                    return self.matches_object_filter(
                        filter,
                        before_chars,
                        controller,
                        source_id,
                        &excluded,
                        evaluated,
                    );
                }
                if let Some(before_snap) = snap {
                    return self.snapshot_matches_filter(
                        before_snap,
                        filter,
                        controller,
                        source_id,
                    );
                }
            }
            return self.object_passes_filter(oid, filter, controller, source_id, evaluated);
        }
        if let Some(before_chars) = lki {
            return self.matches_object_filter(
                filter,
                before_chars,
                controller,
                source_id,
                &excluded,
                evaluated,
            );
        }
        if let Some(before_snap) = snap {
            return self.snapshot_matches_filter(before_snap, filter, controller, source_id);
        }
        false
    }

    pub(in crate::effects) fn entry_source_object(
        &self,
        entry: Option<&StackEntry>,
    ) -> Option<ObjectId> {
        let entry = entry.or_else(|| self.window.resolving())?;
        match entry.kind() {
            StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                Some(source.id())
            }
            StackKind::CardSpell(id) => Some(*id),
            _ => None,
        }
    }

    /// Evaluate a [`PlayerSelector`] into an ordered, deduplicated list of seats.
    pub(in crate::effects) fn eval_player_selector_at(
        &self,
        controller: SeatId,
        entry: Option<&StackEntry>,
        selector: &PlayerSelector,
        cursor: Option<&ResolutionCursor>,
    ) -> Result<Vec<SeatId>, EffectError> {
        let mut out = self.eval_player_selector_at_inner(controller, entry, selector, cursor)?;
        if self.range_of_influence.is_some() {
            out.retain(|&seat| self.seats_within_range_of_influence(controller, seat));
        }
        Ok(out)
    }

    fn eval_player_selector_at_inner(
        &self,
        controller: SeatId,
        entry: Option<&StackEntry>,
        selector: &PlayerSelector,
        cursor: Option<&ResolutionCursor>,
    ) -> Result<Vec<SeatId>, EffectError> {
        let mut out = Vec::new();
        match selector {
            PlayerSelector::Union(sels) => {
                for sel in sels {
                    for seat in self.eval_player_selector_at(controller, entry, sel, cursor)? {
                        if !out.contains(&seat) {
                            out.push(seat);
                        }
                    }
                }
                return Ok(out);
            }
            PlayerSelector::AttackedByController => {
                if let Some(combat) = self.combat.as_ref() {
                    for attacker in combat.attackers() {
                        if attacker.defending_planeswalker().is_none()
                            && self
                                .window
                                .cards()
                                .get(attacker.combatant().object())
                                .is_some_and(|obj| obj.controller() == Some(controller))
                            && !out.contains(&attacker.defender())
                        {
                            out.push(attacker.defender());
                        }
                    }
                }
                return Ok(out);
            }
            PlayerSelector::SubgameWinners => {
                for seat in self.window.apnap_players()? {
                    if self.last_subgame_winners.contains(&seat) {
                        out.push(seat);
                    }
                }
                return Ok(out);
            }
            PlayerSelector::SubgameNonWinners => {
                for seat in self.window.apnap_players()? {
                    if !self.last_subgame_winners.contains(&seat) {
                        out.push(seat);
                    }
                }
                return Ok(out);
            }
            PlayerSelector::TeamMembers { include_self } => {
                for seat in self.window.apnap_players()? {
                    if (*include_self || seat != controller)
                        && crate::variants::are_teammates(&self.seat_teams, controller, seat)
                        && !out.contains(&seat)
                    {
                        out.push(seat);
                    }
                }
                return Ok(out);
            }
            PlayerSelector::TeamMembersOf { base, include_self } => {
                let anchors = self.eval_player_selector_at(controller, entry, base, cursor)?;
                for seat in self.window.apnap_players()? {
                    let matches = anchors.iter().any(|&anchor| {
                        (*include_self || seat != anchor)
                            && crate::variants::are_teammates(&self.seat_teams, anchor, seat)
                    });
                    if matches && !out.contains(&seat) {
                        out.push(seat);
                    }
                }
                return Ok(out);
            }
            PlayerSelector::TabletopUnGamePlayers => {
                for seat in self.window.apnap_players()? {
                    if (self.characteristics.tabletop_un_game_seats.is_empty()
                        || self.characteristics.tabletop_un_game_seats.contains(&seat))
                        && !out.contains(&seat)
                    {
                        out.push(seat);
                    }
                }
                return Ok(out);
            }
            PlayerSelector::WithDesignation { base, designation } => {
                let candidates = self.eval_player_selector_at(controller, entry, base, cursor)?;
                let holder = match designation {
                    crate::toolbox::PlayerDesignation::Monarch => self.characteristics.monarch,
                    crate::toolbox::PlayerDesignation::Initiative => {
                        self.characteristics.initiative
                    }
                    crate::toolbox::PlayerDesignation::ChallengeDeck => {
                        self.characteristics.challenge_deck_seat
                    }
                };
                return Ok(candidates
                    .into_iter()
                    .filter(|seat| holder == Some(*seat))
                    .collect());
            }
            PlayerSelector::DealtCombatDamageByNameThisGame { base, source_name } => {
                let candidates = self.eval_player_selector_at(controller, entry, base, cursor)?;
                return Ok(candidates
                    .into_iter()
                    .filter(|seat| {
                        self.characteristics
                            .players_dealt_combat_damage_by_name_this_game
                            .contains(&(*seat, source_name.clone()))
                    })
                    .collect());
            }
            PlayerSelector::StatExtremum {
                base,
                stat,
                highest,
            } => {
                use crate::toolbox::PlayerExtremumStat;
                let candidates = self.eval_player_selector_at(controller, entry, base, cursor)?;
                let evaluated = if matches!(stat, PlayerExtremumStat::ControlledObjects(_)) {
                    Some(self.evaluated_characteristics()?)
                } else {
                    None
                };
                let source_id = self.entry_source_object(entry);
                let excluded = BTreeSet::new();
                let mut scored: Vec<(SeatId, RulesInteger)> = Vec::with_capacity(candidates.len());
                let mut best: Option<RulesInteger> = None;
                for seat in candidates {
                    let val = match stat {
                        PlayerExtremumStat::LifeTotal => self.life_total(seat).cloned(),
                        PlayerExtremumStat::LastDieRoll => Some(self.state_tracks.int_or_zero(
                            &crate::toolbox::StateTrackKey::Player(
                                seat,
                                "last_roll_result".to_owned(),
                            ),
                        )),
                        PlayerExtremumStat::CardsInHand => Some(RulesInteger::from_usize(
                            self.window
                                .cards()
                                .iter()
                                .filter(|obj| obj.zone() == ObjectZone::Hand(seat))
                                .count(),
                        )),
                        PlayerExtremumStat::ControlledObjects(filter) => {
                            let eval = evaluated.as_ref().expect("evaluated above");
                            let n = eval
                                .objects
                                .values()
                                .filter(|o| {
                                    o.zone == ObjectZone::Battlefield
                                        && o.controller == Some(seat)
                                        && self.matches_object_filter(
                                            **filter, o, seat, source_id, &excluded, eval,
                                        )
                                })
                                .count();
                            Some(RulesInteger::from_usize(n))
                        }
                        PlayerExtremumStat::BoundSnapshotsMaxManaValue(slot) => {
                            cursor.map(|c| c.env.snapshots(*slot)).and_then(|snaps| {
                                snaps
                                    .iter()
                                    .filter(|snap| snap.owner == seat)
                                    .map(|snap| snap.mana_value.clone())
                                    .max()
                            })
                        }
                    };
                    if let Some(val) = val {
                        best = Some(match best {
                            None => val.clone(),
                            Some(cur) if *highest => {
                                if val > cur {
                                    val.clone()
                                } else {
                                    cur
                                }
                            }
                            Some(cur) => {
                                if val < cur {
                                    val.clone()
                                } else {
                                    cur
                                }
                            }
                        });
                        scored.push((seat, val));
                    }
                }
                if let Some(target_val) = best {
                    for (seat, val) in scored {
                        if val == target_val {
                            out.push(seat);
                        }
                    }
                }
            }
            PlayerSelector::Filtered { base, condition } => {
                let candidates = self.eval_player_selector_at(controller, entry, base, cursor)?;
                for seat in candidates {
                    let mut bound = match cursor {
                        Some(cur) => cur.clone(),
                        None => ResolutionCursor {
                            env: ExecEnv::new(),
                            pending_prompt_frame: None,
                            pending_prompt_reply: None,
                            chosen_team_life_recipients: BTreeMap::new(),
                            pending_zone_op_selected: None,
                            pending_zone_op_batch: None,
                            pending_zone_op_entry_frame: None,
                            compound_cost_end: None,
                            chosen_opponent: None,
                            chosen_defending_player: None,
                            pending_defending_player_choice: None,
                            chosen_active_player: None,
                            pending_active_player_choice: None,
                            chosen_damage_recipient: None,
                            chosen_damage_source: None,
                            damage_offer_opponents: None,
                            vowed_creatures: BTreeSet::new(),
                            meld_pair: None,
                            manifest_remaining: None,
                            random_selection: None,
                            results: crate::effects::ResolutionResults::default(),
                            revealed_piles: None,
                            chosen_effect_color: None,
                            chosen_option_index: None,
                            pending_sticker_kind: None,
                            pending_sticker_targets: None,
                            chosen_distinct_colors: Vec::new(),
                            chosen_mana_split: None,
                            tempting_token_offer: None,
                            destroyed_permanents: None,
                            chosen_loyalty_removals: None,
                            discarded_nonland_mana_value: None,
                            last_created_tokens: Vec::new(),
                            chosen_token_equipment: None,
                            found_spells: Vec::new(),
                            largest_discard: None,
                            impulse: crate::effects::ImpulseState::default(),
                            exiled_target: None,
                            remembered_permanent: None,
                            entry: entry.map_or_else(
                                StackEntryId::entry_replacement_creator,
                                StackEntry::id,
                            ),
                            instruction: 0,
                            values: BTreeMap::new(),
                            chosen_creature_types: BTreeSet::new(),
                            current_loop_creature_type: None,
                            prompt_chosen_objects: BTreeSet::new(),
                        },
                    };
                    bound
                        .env
                        .bind(BindingId::LOOP_PLAYER, ExecValue::Players(vec![seat]));
                    bound.results.loop_player = Some(seat);
                    if self.eval_condition_expr_at(controller, entry, condition, Some(&bound))? {
                        out.push(seat);
                    }
                }
            }
            PlayerSelector::Fixed(seat) => {
                if self.window.participants().contains(seat) {
                    out.push(*seat);
                }
            }
            PlayerSelector::Resolving(role) | PlayerSelector::Group(AffectedPlayers::One(role)) => {
                if let Ok(seat) = self.resolving_player_at(*role, cursor) {
                    out.push(seat);
                } else if matches!(role, crate::program::ResolvingPlayer::Controller) {
                    out.push(controller);
                }
            }
            PlayerSelector::Group(AffectedPlayers::EachPlayer) => {
                // CR 101.4: Multiplayer player-group iteration proceeds in APNAP order.
                out.extend(self.window.apnap_players()?);
            }
            PlayerSelector::Group(AffectedPlayers::EachOtherPlayer) => {
                out.extend(self.window.apnap_players()?.filter(|&s| s != controller));
            }
            PlayerSelector::Group(AffectedPlayers::EachOpponent) => {
                let opps = self.opponents_of(controller)?;
                out.extend(self.window.apnap_players()?.filter(|s| {
                    opps.contains(s)
                        && !crate::variants::are_teammates(&self.seat_teams, controller, *s)
                }));
            }
            PlayerSelector::Group(AffectedPlayers::YourTeam) => {
                for seat in self.window.apnap_players()? {
                    if crate::variants::are_teammates(&self.seat_teams, controller, seat)
                        && !out.contains(&seat)
                    {
                        out.push(seat);
                    }
                }
            }
            PlayerSelector::Group(AffectedPlayers::StonedPlayers) => {
                for seat in self.window.apnap_players()? {
                    if self.is_player_stoned(seat) && !out.contains(&seat) {
                        out.push(seat);
                    }
                }
            }
            PlayerSelector::Group(AffectedPlayers::OpponentsOf(role)) => {
                let base = self.resolving_player_at(*role, cursor)?;
                let opps = self.opponents_of(base)?;
                out.extend(self.window.apnap_players()?.filter(|s| {
                    opps.contains(s) && !crate::variants::are_teammates(&self.seat_teams, base, *s)
                }));
            }
            PlayerSelector::Group(AffectedPlayers::EachPlayerExcept(role)) => {
                let base = self.resolving_player_at(*role, cursor)?;
                out.extend(self.window.apnap_players()?.filter(|&s| s != base));
            }
            PlayerSelector::Bound(binding)
            | PlayerSelector::Group(AffectedPlayers::BoundSlot(binding)) => {
                if let Some(cur) = cursor {
                    match cur.env.get(*binding) {
                        Some(ExecValue::Players(seats)) => out.extend(seats.iter().copied()),
                        Some(ExecValue::Targets(targets)) => {
                            for target in targets {
                                if let TargetRef::Player(seat) = target {
                                    out.push(*seat);
                                }
                            }
                        }
                        Some(ExecValue::Objects(ids)) => {
                            let eval = self.evaluated_characteristics()?;
                            for id in ids {
                                if let Some(seat) = eval
                                    .get(*id)
                                    .and_then(|c| c.controller)
                                    .or_else(|| self.window.cards().get(*id).map(GameObject::owner))
                                {
                                    out.push(seat);
                                }
                            }
                        }
                        Some(ExecValue::ObjectSnapshots(snaps)) => {
                            for snap in snaps {
                                out.push(snap.controller);
                            }
                        }
                        _ => {}
                    }
                }
            }
            PlayerSelector::OwnersOf(query) => {
                for id in self.eval_object_query_at(controller, entry, query, cursor)? {
                    let owner = self
                        .window
                        .cards()
                        .get(id)
                        .map(GameObject::owner)
                        .or_else(|| {
                            cursor.and_then(|cur| {
                                cur.results
                                    .last_action_lki
                                    .iter()
                                    .find(|c| c.object == id)
                                    .map(|c| c.owner)
                                    .or_else(|| {
                                        cur.results
                                            .last_action_snapshots
                                            .iter()
                                            .find(|s| s.object == id)
                                            .map(|s| s.owner)
                                    })
                            })
                        });
                    if let Some(seat) = owner {
                        out.push(seat);
                    }
                }
            }
            PlayerSelector::ExilersOf(query) => {
                let key = crate::toolbox::TagKey::Label("exiled_by".to_owned());
                for id in self.eval_object_query_at(controller, entry, query, cursor)? {
                    if let Some(crate::toolbox::TagValue::Seat(seat)) =
                        self.object_tags.get(id, &key)
                    {
                        out.push(*seat);
                    }
                }
            }
            PlayerSelector::ControllersOf(query) => {
                let eval = self.evaluated_characteristics()?;
                for id in self.eval_object_query_at(controller, entry, query, cursor)? {
                    let seat = eval
                        .get(id)
                        .and_then(|c| c.controller)
                        .or_else(|| {
                            cursor.and_then(|cur| {
                                cur.results
                                    .last_action_lki
                                    .iter()
                                    .find(|c| c.object == id)
                                    .and_then(|c| c.controller)
                                    .or_else(|| {
                                        cur.results
                                            .last_action_snapshots
                                            .iter()
                                            .find(|s| s.object == id)
                                            .map(|s| s.controller)
                                    })
                            })
                        })
                        .or_else(|| self.window.cards().get(id).map(GameObject::owner));
                    if let Some(seat) = seat {
                        out.push(seat);
                    }
                }
            }
            PlayerSelector::EachDefendingPlayer => {
                let in_combat = self.combat.is_some()
                    || self
                        .current_step
                        .is_some_and(|step| step.phase() == crate::turn::Phase::Combat);
                if in_combat {
                    // CR 802.2: Under the attack-multiple-players option, all opponents of the
                    // attacking (active) player are defending players throughout the combat phase.
                    let active = self.window.active_player();
                    let opps = self.opponents_of(active)?;
                    out.extend(self.window.apnap_players()?.filter(|seat| {
                        opps.contains(seat)
                            && !crate::variants::are_teammates(&self.seat_teams, active, *seat)
                    }));
                } else if let Some(entry) = entry {
                    out.extend(
                        self.eligible_defending_players_for_entry(entry)
                            .into_iter()
                            .filter(|seat| self.window.participants().contains(seat)),
                    );
                }
            }
            PlayerSelector::EachOtherOpponent => {
                // Exclude the targeted player first when one exists (e.g. "target opponent
                // chooses self or others ... each of your other opponents"); otherwise exclude
                // the triggering participant (`UniqueRelatedPlayer`).
                let excluded = self
                    .resolving_player_at(crate::program::ResolvingPlayer::TargetPlayer, cursor)
                    .ok()
                    .or_else(|| {
                        self.resolving_player_at(
                            crate::program::ResolvingPlayer::UniqueRelatedPlayer,
                            cursor,
                        )
                        .ok()
                    });
                for opp in self.opponents_of(controller)? {
                    if Some(opp) != excluded
                        && !crate::variants::are_teammates(&self.seat_teams, controller, opp)
                    {
                        out.push(opp);
                    }
                }
            }
            PlayerSelector::SeatingNeighbor { base, left } => {
                for seat in self.eval_player_selector_at(controller, entry, base, cursor)? {
                    if let Some(neighbor) = self.window.seating_neighbor(seat, *left) {
                        out.push(neighbor);
                    }
                }
            }
            PlayerSelector::VotersFor(choice_idx) => {
                if let Some(cur) = cursor {
                    let voters: Vec<SeatId> = cur
                        .results
                        .vote_cast_order
                        .iter()
                        .filter_map(|(idx, seat)| (*idx == *choice_idx).then_some(*seat))
                        .collect();
                    return Ok(voters);
                }
                return Ok(Vec::new());
            }
            PlayerSelector::LastDamageSourceController {
                source_filter,
                recipient,
                combat_only,
            } => {
                let evaluated = self.evaluated_characteristics()?;
                let allowed_players: BTreeSet<SeatId> = self
                    .eval_player_selector_at(controller, entry, recipient, cursor)?
                    .into_iter()
                    .collect();
                let source_obj = self
                    .entry_source_object(entry)
                    .unwrap_or(ObjectId::SENTINEL);
                if let Some(seat) =
                    crate::characteristics::world_eval::last_matching_turn_damage_source_controller(
                        &self.characteristics,
                        self.window.participants(),
                        &evaluated.objects,
                        controller,
                        source_obj,
                        source_filter,
                        &allowed_players,
                        *combat_only,
                    )
                {
                    out.push(seat);
                }
            }
            PlayerSelector::LastBlockedByAttackerController {
                attackers,
                blockers,
            } => {
                let attacker_ids =
                    self.eval_object_query_at(controller, entry, attackers, cursor)?;
                let blocker_set: BTreeSet<ObjectId> = self
                    .eval_object_query_at(controller, entry, blockers, cursor)?
                    .into_iter()
                    .collect();
                for raw_att in attacker_ids {
                    let att = cursor
                        .and_then(|c| c.results.moved_from_id.get(&raw_att).copied())
                        .unwrap_or(raw_att);
                    if let Some(seat) = self
                        .characteristics
                        .turn_block_records
                        .iter()
                        .rev()
                        .find(|rec| rec.attacker == att && blocker_set.contains(&rec.blocker))
                        .and_then(|rec| rec.attacker_controller)
                    {
                        out.push(seat);
                    }
                }
            }
            PlayerSelector::WithoutBound { base, exclude } => {
                let mut seats = self.eval_player_selector_at(controller, entry, base, cursor)?;
                if let Some(ExecValue::Players(excluded)) = cursor.and_then(|c| c.env.get(*exclude))
                {
                    seats.retain(|s| !excluded.contains(s));
                }
                out.extend(seats);
            }
        }
        let mut seen = BTreeSet::new();
        out.retain(|seat| seen.insert(*seat));
        Ok(out)
    }

    pub(super) fn collect_zone_objects(
        &self,
        controller: SeatId,
        entry: Option<&StackEntry>,
        zone: &QueryZone,
        cursor: Option<&ResolutionCursor>,
    ) -> Result<Vec<ObjectId>, EffectError> {
        let cards = self.window.cards();
        match zone {
            QueryZone::Battlefield => Ok(cards
                .iter()
                .filter(|obj| obj.zone() == ObjectZone::Battlefield)
                .map(GameObject::id)
                .collect()),
            QueryZone::BattlefieldControlledBy(players) => {
                let seats: BTreeSet<SeatId> = self
                    .eval_player_selector_at(controller, entry, players, cursor)?
                    .into_iter()
                    .collect();
                let eval = self.evaluated_characteristics()?;
                Ok(cards
                    .iter()
                    .filter(|obj| {
                        obj.zone() == ObjectZone::Battlefield
                            && eval
                                .get(obj.id())
                                .and_then(|c| c.controller)
                                .or_else(|| obj.controller())
                                .is_some_and(|c| seats.contains(&c))
                    })
                    .map(GameObject::id)
                    .collect())
            }
            QueryZone::Exile => Ok(cards
                .iter()
                .filter(|obj| obj.zone() == ObjectZone::Exile)
                .map(GameObject::id)
                .collect()),
            QueryZone::HandContainingSource => {
                let target_hand = self
                    .entry_source_object(entry)
                    .and_then(|src| cards.get(src))
                    .and_then(|obj| match obj.zone() {
                        ObjectZone::Hand(holder) => Some(ObjectZone::Hand(holder)),
                        _ => None,
                    });
                if let Some(hand_zone) = target_hand {
                    Ok(cards
                        .iter()
                        .filter(|obj| obj.zone() == hand_zone)
                        .map(GameObject::id)
                        .collect())
                } else {
                    Ok(Vec::new())
                }
            }
            QueryZone::ExileOwnedBy(players) => {
                let seats: BTreeSet<SeatId> = self
                    .eval_player_selector_at(controller, entry, players, cursor)?
                    .into_iter()
                    .collect();
                Ok(cards
                    .iter()
                    .filter(|obj| obj.zone() == ObjectZone::Exile && seats.contains(&obj.owner()))
                    .map(GameObject::id)
                    .collect())
            }
            QueryZone::Stack => Ok(cards
                .iter()
                .filter(|obj| obj.zone() == ObjectZone::Stack)
                .map(GameObject::id)
                .collect()),
            QueryZone::Command => Ok(cards
                .iter()
                .filter(|obj| obj.zone() == ObjectZone::Command)
                .map(GameObject::id)
                .collect()),
            QueryZone::Ante => Ok(cards
                .iter()
                .filter(|obj| obj.zone() == ObjectZone::Ante)
                .map(GameObject::id)
                .collect()),
            QueryZone::OutsideTheGame(players) => {
                let seats: BTreeSet<SeatId> = self
                    .eval_player_selector_at(controller, entry, players, cursor)?
                    .into_iter()
                    .collect();
                Ok(cards
                    .iter()
                    .filter(|obj| {
                        matches!(obj.zone(), ObjectZone::OutsideTheGame(owner) if seats.contains(&owner))
                            && obj.card_id().is_none_or(|cid| {
                                !self.characteristics.ext.removed_from_match.contains(&cid)
                            })
                    })
                    .map(GameObject::id)
                    .collect())
            }
            QueryZone::AllZones => Ok(cards
                .iter()
                .filter(|obj| !matches!(obj.zone(), ObjectZone::OutsideTheGame(_)))
                .map(GameObject::id)
                .collect()),
            QueryZone::Hand(players) => {
                let seats: BTreeSet<SeatId> = self
                    .eval_player_selector_at(controller, entry, players, cursor)?
                    .into_iter()
                    .collect();
                Ok(cards
                    .iter()
                    .filter(|obj| {
                        (matches!(obj.zone(), ObjectZone::Hand(_))
                            || (obj.zone() == ObjectZone::Battlefield
                                && self
                                    .characteristics
                                    .ext
                                    .simultaneous_zones
                                    .get(&obj.id())
                                    .is_some_and(|zs| {
                                        zs.contains(&crate::program::ZoneKind::Hand)
                                    })))
                            && seats.contains(&obj.owner())
                    })
                    .map(GameObject::id)
                    .collect())
            }
            QueryZone::Library(players) => {
                let seats = self.eval_player_selector_at(controller, entry, players, cursor)?;
                let mut out = Vec::new();
                for seat in seats {
                    if let Some(piles) = self.characteristics.ext.split_libraries.get(&seat) {
                        let live: BTreeSet<ObjectId> =
                            cards.library(seat).iter().copied().collect();
                        for pile in piles {
                            for &oid in pile {
                                if live.contains(&oid) {
                                    out.push(oid);
                                }
                            }
                        }
                    } else {
                        out.extend(cards.library(seat).iter().copied());
                    }
                }
                Ok(out)
            }
            QueryZone::Graveyard(players) => {
                let seats = self.eval_player_selector_at(controller, entry, players, cursor)?;
                let mut out = Vec::new();
                for seat in seats {
                    out.extend(cards.graveyard(seat).iter().copied());
                }
                Ok(out)
            }
        }
    }

    pub(in crate::effects) fn object_passes_filter(
        &self,
        id: ObjectId,
        filter: ObjectFilter,
        controller: SeatId,
        source_id: Option<ObjectId>,
        evaluated: &EvaluatedCharacteristics,
    ) -> bool {
        let Some(chars) = evaluated.get(id) else {
            return false;
        };
        if self.range_of_influence.is_some()
            && !self.target_within_range_of_influence(controller, TargetRef::Object(id), evaluated)
        {
            return false;
        }
        let excluded = BTreeSet::new();
        if !self.matches_object_filter(filter, chars, controller, source_id, &excluded, evaluated) {
            return false;
        }
        if filter.any_clause(|c| {
            c.flags
                .contains(crate::program::ObjectFilterFlags::LEAST_TOUGHNESS)
        }) {
            let Some(pt) = chars.power_toughness.as_ref() else {
                return false;
            };
            let per_controller =
                filter.any_clause(|c| c.controller != crate::program::ControllerFilter::Any);
            let min_t = evaluated
                .objects
                .values()
                .filter(|o| {
                    o.zone == ObjectZone::Battlefield
                        && o.is_creature()
                        && (!per_controller || o.controller == chars.controller)
                        && (self.range_of_influence.is_none()
                            || self.target_within_range_of_influence(
                                controller,
                                TargetRef::Object(o.object),
                                evaluated,
                            ))
                })
                .filter_map(|o| o.power_toughness.as_ref().map(|s| &s.derived.toughness))
                .min();
            if min_t != Some(&pt.derived.toughness) {
                return false;
            }
        }
        true
    }

    /// Filter a finite candidate object batch by `filter`, evaluating any unscoped
    /// extremum flag (`GREATEST_*` / `LEAST_*` without battlefield `GLOBAL` or
    /// `PER_CONTROLLER` scope) over the surviving candidates themselves (preserving ties).
    fn filter_query_candidates_with_extremum(
        &self,
        ids: Vec<ObjectId>,
        filter: ObjectFilter,
        controller: SeatId,
        source_id: Option<ObjectId>,
        evaluated: &EvaluatedCharacteristics,
    ) -> Vec<ObjectId> {
        use crate::program::ObjectFilterFlags;
        const EXTREMUM_FLAGS: &[(ObjectFilterFlags, u8, bool)] = &[
            (ObjectFilterFlags::GREATEST_MANA_VALUE, 0, true),
            (ObjectFilterFlags::LEAST_MANA_VALUE, 0, false),
            (ObjectFilterFlags::GREATEST_POWER, 1, true),
            (ObjectFilterFlags::LEAST_POWER, 1, false),
            (ObjectFilterFlags::GREATEST_TOUGHNESS, 2, true),
            (ObjectFilterFlags::LEAST_TOUGHNESS, 2, false),
        ];
        if let ObjectFilter::Clause(mut clause) = filter
            && !clause
                .flags
                .contains(ObjectFilterFlags::GREATEST_STAT_GLOBAL)
            && !clause
                .flags
                .contains(ObjectFilterFlags::GREATEST_STAT_PER_CONTROLLER)
            && !clause
                .flags
                .contains(ObjectFilterFlags::GREATEST_STAT_OPPONENTS)
            && let Some(&(flag, stat_kind, greatest)) = EXTREMUM_FLAGS
                .iter()
                .find(|&&(f, _, _)| clause.flags.contains(f))
        {
            clause.flags = clause.flags.difference(flag);
            let base_filter = ObjectFilter::Clause(clause);
            let matching: Vec<(ObjectId, RulesInteger)> = ids
                .into_iter()
                .filter(|&id| {
                    self.object_passes_filter(id, base_filter, controller, source_id, evaluated)
                })
                .filter_map(|id| {
                    let stat = match stat_kind {
                        0 => evaluated
                            .get(id)
                            .map(|o| o.defined.mana_value.clone())
                            .or_else(|| {
                                self.copiable_program(id)
                                    .map(crate::program::Program::mana_value)
                            }),
                        1 => evaluated.get(id).and_then(|o| {
                            o.power_toughness
                                .as_ref()
                                .map(|pt| pt.derived.power.clone())
                        }),
                        _ => evaluated.get(id).and_then(|o| {
                            o.power_toughness
                                .as_ref()
                                .map(|pt| pt.derived.toughness.clone())
                        }),
                    }?;
                    Some((id, stat))
                })
                .collect();
            let extremum = if greatest {
                matching.iter().map(|(_, v)| v).max().cloned()
            } else {
                matching.iter().map(|(_, v)| v).min().cloned()
            };
            let Some(best) = extremum else {
                return Vec::new();
            };
            return matching
                .into_iter()
                .filter_map(|(id, v)| (v == best).then_some(id))
                .collect();
        }
        ids.into_iter()
            .filter(|&id| self.object_passes_filter(id, filter, controller, source_id, evaluated))
            .collect()
    }

    /// Bind X-dependent mana-value and power/toughness predicates on an `ObjectFilter`
    /// using the resolving entry's chosen X (or resolved `ValueExpr::chosen_x()`).
    pub(super) fn bind_filter_chosen_x(
        &self,
        mut filter: crate::program::ObjectFilter,
        controller: SeatId,
        entry: Option<&StackEntry>,
        cursor: Option<&ResolutionCursor>,
        source_id: Option<ObjectId>,
    ) -> crate::program::ObjectFilter {
        let needs_mv = filter.has_mana_value_at_most_x();
        let needs_pt = filter.has_power_at_most_x();
        if !needs_mv && !needs_pt {
            return filter;
        }
        let x_val = entry
            .and_then(|e| e.chosen_x().cloned())
            .or_else(|| {
                self.resolve_value_expr_with_source(
                    controller,
                    &ValueExpr::chosen_x(),
                    cursor,
                    source_id,
                )
                .ok()
            })
            .and_then(|v| v.to_usize());
        if let Some(x) = x_val {
            if needs_mv {
                filter = filter.bind_mana_value_at_most_x(u32::try_from(x).unwrap_or(u32::MAX));
            }
            if needs_pt {
                filter = filter.bind_power_at_most_x(u16::try_from(x).unwrap_or(u16::MAX));
            }
        }
        filter
    }

    /// Evaluate a composable [`ObjectQuery`] into an ordered, deduplicated list of `ObjectId`s.
    pub(in crate::effects) fn eval_object_query_at(
        &self,
        controller: SeatId,
        entry: Option<&StackEntry>,
        query: &ObjectQuery,
        cursor: Option<&ResolutionCursor>,
    ) -> Result<Vec<ObjectId>, EffectError> {
        let evaluated = self.evaluated_characteristics()?;
        let source_id = self.entry_source_object(entry);
        let mut out = match query {
            ObjectQuery::ZoneScan {
                zone,
                filter,
                slice,
            } => {
                let bound_filter = Box::new(
                    self.bind_filter_chosen_x(**filter, controller, entry, cursor, source_id),
                );
                let filter = &bound_filter;
                match (zone, slice) {
                    (QueryZone::Library(players), QuerySlice::Top(expr)) => {
                        let count = self
                            .resolve_value_expr_with_source(controller, expr, cursor, source_id)?
                            .to_usize()
                            .unwrap_or(0);
                        let seats =
                            self.eval_player_selector_at(controller, entry, players, cursor)?;
                        let cards = self.window.cards();
                        let mut collected = Vec::new();
                        for seat in seats {
                            for &id in cards
                                .library(seat)
                                .iter()
                                .filter(|&&id| cards.get(id).is_some_and(|o| !o.is_token()))
                                .take(count)
                            {
                                if self.object_passes_filter(
                                    id, **filter, controller, source_id, &evaluated,
                                ) {
                                    collected.push(id);
                                }
                            }
                        }
                        collected
                    }
                    (QueryZone::Library(players), QuerySlice::Bottom(expr)) => {
                        let count = self
                            .resolve_value_expr_with_source(controller, expr, cursor, source_id)?
                            .to_usize()
                            .unwrap_or(0);
                        let seats =
                            self.eval_player_selector_at(controller, entry, players, cursor)?;
                        let cards = self.window.cards();
                        let mut collected = Vec::new();
                        for seat in seats {
                            let lib = cards.library(seat);
                            let skip = lib.len().saturating_sub(count);
                            for &id in lib.iter().skip(skip) {
                                if self.object_passes_filter(
                                    id, **filter, controller, source_id, &evaluated,
                                ) {
                                    collected.push(id);
                                }
                            }
                        }
                        collected
                    }
                    (QueryZone::Library(players), QuerySlice::AllButBottom(expr)) => {
                        let keep = self
                            .resolve_value_expr_with_source(controller, expr, cursor, source_id)?
                            .to_usize()
                            .unwrap_or(0);
                        let seats =
                            self.eval_player_selector_at(controller, entry, players, cursor)?;
                        let cards = self.window.cards();
                        let mut collected = Vec::new();
                        for seat in seats {
                            let lib = cards.library(seat);
                            let take = lib.len().saturating_sub(keep);
                            for &id in lib.iter().take(take) {
                                if self.object_passes_filter(
                                    id, **filter, controller, source_id, &evaluated,
                                ) {
                                    collected.push(id);
                                }
                            }
                        }
                        collected
                    }
                    (QueryZone::Library(players), QuerySlice::UntilTotalManaValue(expr)) => {
                        let target_mv = self
                            .resolve_value_expr_with_source(controller, expr, cursor, source_id)?
                            .to_usize()
                            .unwrap_or(0);
                        let seats =
                            self.eval_player_selector_at(controller, entry, players, cursor)?;
                        let cards = self.window.cards();
                        let mut collected = Vec::new();
                        for seat in seats {
                            let mut sum_mv = 0usize;
                            for &id in cards.library(seat) {
                                if sum_mv >= target_mv {
                                    break;
                                }
                                let mv = self
                                    .copiable_program(id)
                                    .and_then(|p| p.mana_value().to_usize())
                                    .unwrap_or(0);
                                sum_mv = sum_mv.saturating_add(mv);
                                if self.object_passes_filter(
                                    id, **filter, controller, source_id, &evaluated,
                                ) {
                                    collected.push(id);
                                }
                            }
                        }
                        collected
                    }
                    (
                        QueryZone::Library(players),
                        QuerySlice::UntilMatch {
                            filter: match_filter,
                            count,
                            include_non_matches,
                            max_cards,
                        },
                    ) => {
                        let need = self
                            .resolve_value_expr_with_source(controller, count, cursor, source_id)?
                            .to_usize()
                            .unwrap_or(0);
                        let limit = match max_cards {
                            Some(max_expr) => Some(
                                self.resolve_value_expr_with_source(
                                    controller, max_expr, cursor, source_id,
                                )?
                                .max(0.into())
                                .to_usize()
                                .unwrap_or(0),
                            ),
                            None => None,
                        };
                        let seats =
                            self.eval_player_selector_at(controller, entry, players, cursor)?;
                        let cards = self.window.cards();
                        let mut collected = Vec::new();
                        for seat in seats {
                            let mut matched = 0usize;
                            for (scanned, &id) in cards.library(seat).iter().enumerate() {
                                if matched >= need || limit.is_some_and(|cap| scanned >= cap) {
                                    break;
                                }
                                let is_hit = self.object_passes_filter(
                                    id,
                                    **match_filter,
                                    controller,
                                    source_id,
                                    &evaluated,
                                );
                                if is_hit {
                                    matched += 1;
                                    if self.object_passes_filter(
                                        id, **filter, controller, source_id, &evaluated,
                                    ) {
                                        collected.push(id);
                                    }
                                } else if *include_non_matches
                                    && self.object_passes_filter(
                                        id, **filter, controller, source_id, &evaluated,
                                    )
                                {
                                    collected.push(id);
                                }
                            }
                        }
                        collected
                    }
                    (_, slice) => {
                        let raw = self.collect_zone_objects(controller, entry, zone, cursor)?;
                        match slice {
                            QuerySlice::All => raw
                                .into_iter()
                                .filter(|&id| {
                                    self.object_passes_filter(
                                        id, **filter, controller, source_id, &evaluated,
                                    )
                                })
                                .collect(),
                            QuerySlice::Top(expr) => {
                                let count = self
                                    .resolve_value_expr_with_source(
                                        controller, expr, cursor, source_id,
                                    )?
                                    .to_usize()
                                    .unwrap_or(0);
                                raw.into_iter()
                                    .take(count)
                                    .filter(|&id| {
                                        self.object_passes_filter(
                                            id, **filter, controller, source_id, &evaluated,
                                        )
                                    })
                                    .collect()
                            }
                            QuerySlice::Bottom(expr) => {
                                let count = self
                                    .resolve_value_expr_with_source(
                                        controller, expr, cursor, source_id,
                                    )?
                                    .to_usize()
                                    .unwrap_or(0);
                                let skip = raw.len().saturating_sub(count);
                                raw.into_iter()
                                    .skip(skip)
                                    .filter(|&id| {
                                        self.object_passes_filter(
                                            id, **filter, controller, source_id, &evaluated,
                                        )
                                    })
                                    .collect()
                            }
                            QuerySlice::AllButBottom(expr) => {
                                let keep = self
                                    .resolve_value_expr_with_source(
                                        controller, expr, cursor, source_id,
                                    )?
                                    .to_usize()
                                    .unwrap_or(0);
                                let take = raw.len().saturating_sub(keep);
                                raw.into_iter()
                                    .take(take)
                                    .filter(|&id| {
                                        self.object_passes_filter(
                                            id, **filter, controller, source_id, &evaluated,
                                        )
                                    })
                                    .collect()
                            }
                            QuerySlice::UntilTotalManaValue(expr) => {
                                let target_mv = self
                                    .resolve_value_expr_with_source(
                                        controller, expr, cursor, source_id,
                                    )?
                                    .to_usize()
                                    .unwrap_or(0);
                                let mut sum_mv = 0usize;
                                let mut collected = Vec::new();
                                for id in raw {
                                    if sum_mv >= target_mv {
                                        break;
                                    }
                                    let mv = self
                                        .copiable_program(id)
                                        .and_then(|p| p.mana_value().to_usize())
                                        .unwrap_or(0);
                                    sum_mv = sum_mv.saturating_add(mv);
                                    if self.object_passes_filter(
                                        id, **filter, controller, source_id, &evaluated,
                                    ) {
                                        collected.push(id);
                                    }
                                }
                                collected
                            }
                            QuerySlice::UntilMatch {
                                filter: match_filter,
                                count,
                                include_non_matches,
                                max_cards,
                            } => {
                                let need = self
                                    .resolve_value_expr_with_source(
                                        controller, count, cursor, source_id,
                                    )?
                                    .to_usize()
                                    .unwrap_or(0);
                                let limit = match max_cards {
                                    Some(max_expr) => Some(
                                        self.resolve_value_expr_with_source(
                                            controller, max_expr, cursor, source_id,
                                        )?
                                        .max(0.into())
                                        .to_usize()
                                        .unwrap_or(0),
                                    ),
                                    None => None,
                                };
                                let mut matched = 0usize;
                                let mut collected = Vec::new();
                                for (scanned, id) in raw.into_iter().enumerate() {
                                    if matched >= need || limit.is_some_and(|cap| scanned >= cap) {
                                        break;
                                    }
                                    let is_hit = self.object_passes_filter(
                                        id,
                                        **match_filter,
                                        controller,
                                        source_id,
                                        &evaluated,
                                    );
                                    if is_hit {
                                        matched += 1;
                                        if self.object_passes_filter(
                                            id, **filter, controller, source_id, &evaluated,
                                        ) {
                                            collected.push(id);
                                        }
                                    } else if *include_non_matches
                                        && self.object_passes_filter(
                                            id, **filter, controller, source_id, &evaluated,
                                        )
                                    {
                                        collected.push(id);
                                    }
                                }
                                collected
                            }
                        }
                    }
                }
            }
            ObjectQuery::Empty => Vec::new(),
            ObjectQuery::Fixed(ids) => ids
                .iter()
                .copied()
                .filter(|id| self.window.cards().get(*id).is_some())
                .collect(),
            ObjectQuery::Take { source, count } => {
                let n = self
                    .resolve_value_expr_with_source(controller, count, cursor, source_id)?
                    .to_usize()
                    .unwrap_or(0);
                self.eval_object_query_at(controller, entry, source, cursor)?
                    .into_iter()
                    .take(n)
                    .collect()
            }
            ObjectQuery::Filtered { source, filter } => {
                let ids = self.eval_object_query_at(controller, entry, source, cursor)?;
                let bound =
                    self.bind_filter_chosen_x(**filter, controller, entry, cursor, source_id);
                self.filter_query_candidates_with_extremum(
                    ids, bound, controller, source_id, &evaluated,
                )
            }
            ObjectQuery::LastFought => cursor
                .map(|c| c.results.last_fought_objects.clone())
                .unwrap_or_default(),
            ObjectQuery::LastMoved => {
                let mut ids = cursor
                    .map(|c| {
                        if !c.results.last_moved_objects.is_empty() {
                            c.results.last_moved_objects.clone()
                        } else {
                            c.results.returned_target_permanent.into_iter().collect()
                        }
                    })
                    .unwrap_or_default();
                if ids.is_empty()
                    && let Some(entry_ref) = entry
                    && let Some(crate::effects::StackPayload::Instructions(payload)) =
                        self.payloads.get(&entry_ref.id())
                {
                    if !payload.exiled_cost_objects.is_empty() {
                        ids.extend(payload.exiled_cost_objects.iter().copied());
                    } else if let Some((exiled_id, _)) = payload.exiled_cost_creature {
                        ids.push(exiled_id);
                    }
                }
                ids
            }
            ObjectQuery::SacrificedCost => entry
                .and_then(|entry_ref| self.payloads.get(&entry_ref.id()))
                .and_then(|payload| match payload {
                    crate::effects::StackPayload::Instructions(p) => {
                        Some(p.sacrificed_cost_objects.clone())
                    }
                    _ => None,
                })
                .unwrap_or_default(),
            ObjectQuery::TappedCost => entry
                .and_then(|entry_ref| self.payloads.get(&entry_ref.id()))
                .and_then(|payload| match payload {
                    crate::effects::StackPayload::Instructions(p) => {
                        Some(p.tapped_cost_objects.clone())
                    }
                    _ => None,
                })
                .unwrap_or_default(),
            ObjectQuery::DestroyedThisWay => cursor
                .map(|c| c.results.destroyed_cards_to_graveyard.clone())
                .unwrap_or_default(),
            ObjectQuery::CreatedTokens => cursor
                .map(|c| c.last_created_tokens.clone())
                .unwrap_or_default(),
            ObjectQuery::Revealed => cursor
                .and_then(|c| c.results.revealed_top_card)
                .or_else(|| self.window.cards().library(controller).first().copied())
                .into_iter()
                .collect(),
            ObjectQuery::RevealedByPlayer(sel) => {
                let seats = self.eval_player_selector_at(controller, entry, sel, cursor)?;
                let mut ids = Vec::new();
                if let Some(cur) = cursor {
                    for seat in seats {
                        if let Some(revealed) = cur.results.revealed_by_player.get(&seat) {
                            for &id in revealed {
                                if !ids.contains(&id) {
                                    ids.push(id);
                                }
                            }
                        }
                    }
                }
                ids
            }
            ObjectQuery::TurnDamageSources {
                source_filter,
                controller: ctrl_sel,
            } => {
                let allowed_seats: Option<Vec<SeatId>> = if let Some(sel) = ctrl_sel {
                    Some(self.eval_player_selector_at(controller, entry, sel, cursor)?)
                } else {
                    None
                };
                let evaluated = self.evaluated_characteristics().ok();
                let opponents = self.opponents_of(controller)?;
                let ability_source = self.entry_source_object(entry);
                let mut ids = Vec::new();
                for rec in &self.characteristics.turn_damage_records {
                    if rec.amount == 0 {
                        continue;
                    }
                    if !self.characteristics.turn_damage_record_within_roi(
                        self.window.participants(),
                        controller,
                        rec,
                        evaluated.as_ref().map(|ev| &ev.objects),
                    ) {
                        continue;
                    }
                    if let Some(seats) = &allowed_seats
                        && !rec.source_controller.is_some_and(|c| seats.contains(&c))
                    {
                        continue;
                    }
                    let names = evaluated
                        .as_ref()
                        .and_then(|ev| ev.get(rec.source))
                        .map(|o| &o.current_names);
                    if crate::characteristics::world_eval::matches_turn_damage_record(
                        rec,
                        Some(source_filter),
                        controller,
                        ability_source,
                        &opponents,
                        &self.seat_teams,
                        names,
                    ) && !ids.contains(&rec.source)
                    {
                        ids.push(rec.source);
                    }
                }
                ids
            }
            ObjectQuery::LinkedTarget { index } => self
                .legal_linked_targets()
                .ok()
                .flatten()
                .map(|(a, b)| if *index == 0 { a } else { b })
                .into_iter()
                .collect(),
            ObjectQuery::LinkedExile { group } => {
                let mut out = Vec::new();
                if let Some(src) = source_id {
                    match group {
                        None => {
                            if let Some(list) = self.characteristics.linked_exiles.get(&src) {
                                out.extend(list.iter().copied().filter(|id| {
                                    self.window
                                        .cards()
                                        .get(*id)
                                        .is_some_and(|c| c.zone() == ObjectZone::Exile)
                                }));
                            }
                            if let Some(list) = self.characteristics.imprinted_cards.get(&src) {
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
                            for default_group in [
                                crate::program::LinkedExileGroup::SourceLinked,
                                crate::program::LinkedExileGroup::Champion,
                            ] {
                                if let Some(list) =
                                    self.independent_exile_links.get(&(src, default_group))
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
                        }
                        Some(crate::program::LinkedExileGroup::Primary) => {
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
                out
            }
            ObjectQuery::EffectSubject(subject) => {
                if let Some(e) = entry.or_else(|| self.window.resolving()) {
                    self.effect_group(e, **subject)?.into_iter().collect()
                } else {
                    Vec::new()
                }
            }
            ObjectQuery::Bound(binding) => cursor
                .map(|c| c.env.target_objects(*binding))
                .unwrap_or_default(),
            ObjectQuery::BoundFiltered { binding, filter } => cursor
                .map(|c| {
                    let ids = c.env.objects(*binding).to_vec();
                    let bound =
                        self.bind_filter_chosen_x(**filter, controller, entry, cursor, source_id);
                    self.filter_query_candidates_with_extremum(
                        ids, bound, controller, source_id, &evaluated,
                    )
                })
                .unwrap_or_default(),
            ObjectQuery::Targets => {
                if let Some(assessment) = self.window.target_assessment()
                    && (entry.is_none() || self.window.resolving() == entry)
                {
                    let mode = cursor.and_then(|c| self.instruction_mode(c.entry, c.instruction));
                    assessment
                        .results()
                        .iter()
                        .filter(|row| {
                            row.legality == crate::targets::TargetLegality::Legal
                                && mode
                                    .is_none_or(|m| m.targets().any(|(id, _)| id == row.choice.id))
                        })
                        .filter_map(|row| match row.choice.target {
                            TargetRef::Object(id) if self.window.cards().get(id).is_some() => {
                                Some(id)
                            }
                            TargetRef::Stack(entry_id) => self
                                .window
                                .entries()
                                .iter()
                                .find(|e| e.id() == entry_id)
                                .and_then(|e| match e.kind() {
                                    StackKind::CardSpell(obj_id)
                                        if self.window.cards().get(*obj_id).is_some() =>
                                    {
                                        Some(*obj_id)
                                    }
                                    _ => None,
                                }),
                            _ => None,
                        })
                        .collect()
                } else {
                    entry
                        .or_else(|| self.window.resolving())
                        .map(|e| {
                            e.targets()
                                .targets()
                                .iter()
                                .filter_map(|t| match t.choice().target {
                                    TargetRef::Object(id)
                                        if self.window.cards().get(id).is_some() =>
                                    {
                                        Some(id)
                                    }
                                    TargetRef::Stack(entry_id) => self
                                        .window
                                        .entries()
                                        .iter()
                                        .find(|entry| entry.id() == entry_id)
                                        .and_then(|entry| match entry.kind() {
                                            StackKind::CardSpell(obj_id)
                                                if self.window.cards().get(*obj_id).is_some() =>
                                            {
                                                Some(*obj_id)
                                            }
                                            _ => None,
                                        }),
                                    _ => None,
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                }
            }
            ObjectQuery::TargetsWithPairedPartner => {
                let mut targets: Vec<ObjectId> = if let Some(assessment) =
                    self.window.target_assessment()
                    && (entry.is_none() || self.window.resolving() == entry)
                {
                    let mode = cursor.and_then(|c| self.instruction_mode(c.entry, c.instruction));
                    assessment
                        .results()
                        .iter()
                        .filter(|row| {
                            row.legality == crate::targets::TargetLegality::Legal
                                && mode
                                    .is_none_or(|m| m.targets().any(|(id, _)| id == row.choice.id))
                        })
                        .filter_map(|row| match row.choice.target {
                            TargetRef::Object(id) if self.window.cards().get(id).is_some() => {
                                Some(id)
                            }
                            TargetRef::Stack(entry_id) => self
                                .window
                                .entries()
                                .iter()
                                .find(|e| e.id() == entry_id)
                                .and_then(|e| match e.kind() {
                                    StackKind::CardSpell(obj_id)
                                        if self.window.cards().get(*obj_id).is_some() =>
                                    {
                                        Some(*obj_id)
                                    }
                                    _ => None,
                                }),
                            _ => None,
                        })
                        .collect()
                } else {
                    entry
                        .or_else(|| self.window.resolving())
                        .map(|e| {
                            e.targets()
                                .targets()
                                .iter()
                                .filter_map(|t| match t.choice().target {
                                    TargetRef::Object(id)
                                        if self.window.cards().get(id).is_some() =>
                                    {
                                        Some(id)
                                    }
                                    TargetRef::Stack(entry_id) => self
                                        .window
                                        .entries()
                                        .iter()
                                        .find(|entry| entry.id() == entry_id)
                                        .and_then(|entry| match entry.kind() {
                                            StackKind::CardSpell(obj_id)
                                                if self.window.cards().get(*obj_id).is_some() =>
                                            {
                                                Some(*obj_id)
                                            }
                                            _ => None,
                                        }),
                                    _ => None,
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                };
                let partners: Vec<ObjectId> = targets
                    .iter()
                    .filter_map(|t| self.characteristics.paired_creatures.get(t).copied())
                    .filter(|p| self.window.cards().get(*p).is_some())
                    .collect();
                targets.extend(partners);
                targets
            }
            ObjectQuery::Source => {
                let mut resolved: Vec<ObjectId> = source_id
                    .filter(|id| self.window.cards().get(*id).is_some())
                    .into_iter()
                    .collect();
                if resolved.is_empty()
                    && let Some(entry_ref) = entry
                    && let Some(crate::effects::StackPayload::Instructions(payload)) =
                        self.payloads.get(&entry_ref.id())
                    && let Some(exiled_src) = payload.exiled_source_object
                    && self.window.cards().get(exiled_src).is_some()
                {
                    resolved.push(exiled_src);
                }
                resolved
            }
            ObjectQuery::GrantingSource => {
                let resolved_eid = entry
                    .or_else(|| self.window.resolving())
                    .map(StackEntry::id);
                let from_activated = resolved_eid
                    .and_then(|eid| self.payloads.get(&eid))
                    .and_then(|payload| match payload {
                        crate::effects::StackPayload::Instructions(p) => {
                            p.activated_ability.as_ref()
                        }
                        _ => None,
                    })
                    .and_then(crate::characteristics::ActivationOriginPath::granting_object);
                let from_triggered = resolved_eid
                    .and_then(|eid| self.execution_bindings(eid))
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|t| t.granting_effect)
                    .and_then(|key| match key {
                        crate::characteristics::EffectInstanceKey::Static { source, .. }
                        | crate::characteristics::EffectInstanceKey::Inherited { source, .. }
                        | crate::characteristics::EffectInstanceKey::PrintedKeyword {
                            source,
                            ..
                        } => Some(source),
                        crate::characteristics::EffectInstanceKey::TemporaryStatic(id) => self
                            .temporary_rules
                            .iter()
                            .find(|r| r.id == id)
                            .and_then(|r| r.source_object),
                        _ => None,
                    });
                let granting = from_activated.or(from_triggered).or(source_id);
                granting
                    .filter(|id| self.window.cards().get(*id).is_some())
                    .into_iter()
                    .collect()
            }
            ObjectQuery::TriggerSubject => {
                let direct: Vec<ObjectId> = entry
                    .or_else(|| self.window.resolving())
                    .map(StackEntry::id)
                    .and_then(|eid| self.execution_bindings(eid))
                    .and_then(|b| b.trigger.as_ref())
                    .map(|t| {
                        t.causes
                            .members()
                            .iter()
                            .flat_map(|cause| match &cause.related {
                                crate::occurrence::TriggerRelated::AttackGroup {
                                    creatures,
                                    ..
                                } => creatures.clone(),
                                // CR 730.3c: When a merged permanent changes zones, a trigger
                                // referencing it finds all component objects in the new zone.
                                crate::occurrence::TriggerRelated::ZoneChange { after, .. }
                                    if !after.object.other_arrival_ids().is_empty() =>
                                {
                                    let zone = after.object.zone();
                                    let mut ids = Vec::with_capacity(
                                        1 + after.object.other_arrival_ids().len(),
                                    );
                                    ids.push(after.object.id());
                                    for &other in after.object.other_arrival_ids() {
                                        if self
                                            .window
                                            .cards()
                                            .get(other)
                                            .is_some_and(|o| o.zone() == zone)
                                        {
                                            ids.push(other);
                                        }
                                    }
                                    ids
                                }
                                // CR 608.2h / 704.5d: When a departing token ceased to exist in its
                                // destination zone before the dies/leaves trigger resolves, resolve
                                // `TriggerSubject` to its preserved pre-departure battlefield ID so
                                // `token_copy_donor` can read its last-known copiable values.
                                crate::occurrence::TriggerRelated::ZoneChange { before, after }
                                    if self.window.cards().get(after.object.id()).is_none()
                                        && (self
                                            .departed_copy_sources
                                            .contains_key(&before.object.id())
                                            || self
                                                .departed_transforming_copy_sources
                                                .contains_key(&before.object.id())) =>
                                {
                                    vec![before.object.id()]
                                }
                                _ => cause.subject_object_id().into_iter().collect(),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if !direct.is_empty() {
                    direct
                } else {
                    cursor
                        .or_else(|| self.resolution_cursor())
                        .map(|c| c.results.parent_trigger_objects.clone())
                        .unwrap_or_default()
                }
            }
            ObjectQuery::TriggeringSpellTargets { filter } => {
                let spell_entry_id = entry
                    .or_else(|| self.window.resolving())
                    .map(StackEntry::id)
                    .and_then(|eid| self.execution_bindings(eid))
                    .and_then(|b| b.trigger.as_ref())
                    .and_then(|t| {
                        t.causes
                            .members()
                            .iter()
                            .find_map(|cause| match &cause.related {
                                crate::occurrence::TriggerRelated::SpellCast(cast) => {
                                    Some(cast.entry())
                                }
                                _ => None,
                            })
                    });
                let mut targeted_objs: Vec<ObjectId> = spell_entry_id
                    .and_then(|se_id| {
                        self.window
                            .entries()
                            .iter()
                            .chain(self.window.resolving())
                            .find(|e| e.id() == se_id)
                    })
                    .map(|se| {
                        se.targets()
                            .targets()
                            .iter()
                            .filter_map(|bound| match bound.choice().target {
                                TargetRef::Object(oid) => Some(oid),
                                _ => None,
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if let Some(flt) = filter.as_deref()
                    && let Ok(evaluated) = self.evaluated_characteristics()
                {
                    let empty_excluded = BTreeSet::new();
                    targeted_objs.retain(|&oid| {
                        evaluated.get(oid).is_some_and(|view| {
                            self.matches_object_filter(
                                *flt,
                                view,
                                controller,
                                source_id,
                                &empty_excluded,
                                &evaluated,
                            )
                        })
                    });
                }
                targeted_objs
            }
            ObjectQuery::AttachedHost => source_id
                .map(|src| self.attachment_hosts_for_ability(src))
                .unwrap_or_default()
                .into_iter()
                .filter_map(|target| match target {
                    TargetRef::Object(host) => Some(host),
                    _ => None,
                })
                .collect(),
            ObjectQuery::StateTrackObjects { key, index } => {
                let resolved_keys = self.eval_state_track_keys(controller, entry, key, cursor)?;
                let mut out = Vec::new();
                for k in resolved_keys {
                    if let Some(crate::toolbox::StateTrackValue::Objects(objs)) =
                        self.state_tracks.get(&k)
                    {
                        match index {
                            Some(i) => {
                                if let Some(&id) = objs.get(*i)
                                    && !out.contains(&id)
                                {
                                    out.push(id);
                                }
                            }
                            None => {
                                for &id in objs {
                                    if !out.contains(&id) {
                                        out.push(id);
                                    }
                                }
                            }
                        }
                    }
                }
                out
            }
            ObjectQuery::Tagged {
                key,
                value,
                zone,
                filter,
            } => {
                let instance_id = entry.map(|e| e.id().raw());
                let mut tagged = match key.resolve_for_context(source_id, instance_id) {
                    Some(resolved_key) => self
                        .object_tags
                        .objects_with_tag(&resolved_key, value.as_ref()),
                    None => Vec::new(),
                };
                if let Some(z) = zone {
                    let allowed: BTreeSet<ObjectId> = self
                        .collect_zone_objects(controller, entry, z, cursor)?
                        .into_iter()
                        .collect();
                    tagged.retain(|id| allowed.contains(id));
                }
                if let Some(f) = filter {
                    tagged.retain(|&id| {
                        self.object_passes_filter(id, **f, controller, source_id, &evaluated)
                    });
                }
                tagged
            }
            ObjectQuery::Union(qs) => {
                let mut acc = Vec::new();
                for q in qs {
                    acc.extend(self.eval_object_query_at(controller, entry, q, cursor)?);
                }
                acc
            }
            ObjectQuery::Difference(left, right) => {
                let lhs = self.eval_object_query_at(controller, entry, left, cursor)?;
                let rhs: BTreeSet<ObjectId> = self
                    .eval_object_query_at(controller, entry, right, cursor)?
                    .into_iter()
                    .collect();
                lhs.into_iter().filter(|id| !rhs.contains(id)).collect()
            }
            ObjectQuery::Intersect(left, right) => {
                let lhs = self.eval_object_query_at(controller, entry, left, cursor)?;
                let rhs: BTreeSet<ObjectId> = self
                    .eval_object_query_at(controller, entry, right, cursor)?
                    .into_iter()
                    .collect();
                lhs.into_iter().filter(|id| rhs.contains(id)).collect()
            }
            ObjectQuery::NameExtremum {
                source,
                among,
                metric,
            } => {
                let src_ids = self.eval_object_query_at(controller, entry, source, cursor)?;
                let among_ids = match among {
                    Some(q) => self.eval_object_query_at(controller, entry, q, cursor)?,
                    None => src_ids.clone(),
                };
                let evaluated = self.evaluated_characteristics().ok();
                crate::toolbox::query::filter_ids_by_name_extremum(
                    src_ids,
                    &among_ids,
                    *metric,
                    |id| {
                        if let Some(eval) = evaluated.as_ref()
                            && let Some(ch) = eval.get(id)
                        {
                            return Some(std::borrow::Cow::Borrowed(&ch.current_names));
                        }
                        self.copiable_program(id)
                            .map(|prog| std::borrow::Cow::Borrowed(&prog.names))
                    },
                )
            }
            ObjectQuery::PermanentsControlledAtLoss { player, filter } => {
                // Departed players are no longer in `window.participants()`, so resolve their
                // original seat identity via `resolving_player_identity_at` (CR 800.4a).
                let seats = match player.as_ref() {
                    PlayerSelector::Resolving(role) => self
                        .resolving_player_identity_at(*role, cursor)
                        .into_iter()
                        .collect(),
                    _ => self
                        .eval_player_selector_at(controller, entry, player, cursor)
                        .unwrap_or_default(),
                };
                let mut collected = Vec::new();
                for seat in seats {
                    if let Some(snaps) = self
                        .characteristics
                        .permanents_controlled_at_loss
                        .get(&seat)
                    {
                        for snap in snaps {
                            if snap.matches_filter(filter) {
                                collected.push(snap.object);
                            }
                        }
                    }
                }
                collected
            }
        };
        if self.range_of_influence.is_some()
            && !matches!(query, ObjectQuery::LinkedExile { .. } | ObjectQuery::Source)
        {
            out.retain(|&id| {
                self.target_within_range_of_influence(controller, TargetRef::Object(id), &evaluated)
            });
        }
        let mut seen = BTreeSet::new();
        out.retain(|id| seen.insert(*id));
        Ok(out)
    }

    pub(in crate::effects) fn eval_state_track_keys(
        &self,
        controller: SeatId,
        entry: Option<&StackEntry>,
        spec: &StateTrackKeySpec,
        cursor: Option<&ResolutionCursor>,
    ) -> Result<Vec<StateTrackKey>, EffectError> {
        let (effective_scope, effective_name) = match &spec.scope {
            StateTrackScope::ResolvingInstance {
                inner,
                materialized,
            } => {
                let inst_id = (*materialized).or_else(|| {
                    entry
                        .or_else(|| self.window.resolving())
                        .map(|e| e.id().raw())
                });
                let scoped_name = match inst_id {
                    Some(id) => format!("inst:{id}:{}", spec.name),
                    None => spec.name.clone(),
                };
                (inner.unwrap_inner(), scoped_name)
            }
            other => (other, spec.name.clone()),
        };
        match effective_scope {
            StateTrackScope::Global => Ok(vec![StateTrackKey::Global(effective_name)]),
            StateTrackScope::Player(sel) => Ok(self
                .eval_player_selector_at(controller, entry, sel, cursor)?
                .into_iter()
                .map(|seat| StateTrackKey::Player(seat, effective_name.clone()))
                .collect()),
            StateTrackScope::Object(query) => Ok(self
                .eval_object_query_at(controller, entry, query, cursor)?
                .into_iter()
                .map(|id| StateTrackKey::Object(id, effective_name.clone()))
                .collect()),
            StateTrackScope::ResolvingInstance { .. } => unreachable!("unwrapped above"),
        }
    }

    /// Resolve an [`ObjectQuery`] into `(Option<ObjectId>, Option<&ObjectCharacteristics>, Option<&ObjectSnapshot>)`
    /// items for LKI-aware condition and stat evaluation on `Bound`, `LastMoved`, and `DestroyedThisWay` queries.
    // Internal tuple keeps borrowed LKI references allocation-free for condition/query evaluators.
    #[allow(clippy::type_complexity)]
    fn eval_query_with_lki<'a>(
        &self,
        controller: SeatId,
        entry: Option<&StackEntry>,
        query: &ObjectQuery,
        cursor: Option<&'a ResolutionCursor>,
    ) -> Result<
        Vec<(
            Option<ObjectId>,
            Option<&'a ObjectCharacteristics>,
            Option<&'a ObjectSnapshot>,
        )>,
        EffectError,
    > {
        match query {
            ObjectQuery::Bound(slot) => {
                let Some(cur) = cursor else {
                    return Ok(Vec::new());
                };
                let objs_owned = cur.env.target_objects(*slot);
                let objs = objs_owned.as_slice();
                let snaps = cur.env.snapshots(*slot);
                if !objs.is_empty() {
                    return Ok(objs
                        .iter()
                        .enumerate()
                        .map(|(idx, &id)| {
                            let lki = cur.results.last_action_lki.iter().find(|c| c.object == id);
                            let snap = snaps
                                .iter()
                                .find(|s| s.object == id)
                                .or_else(|| snaps.get(idx))
                                .or_else(|| {
                                    cur.results
                                        .last_action_snapshots
                                        .iter()
                                        .find(|s| s.object == id)
                                });
                            (Some(id), lki, snap)
                        })
                        .collect());
                }
                Ok(snaps
                    .iter()
                    .map(|snap| (Some(snap.object), None, Some(snap)))
                    .collect())
            }
            ObjectQuery::SacrificedCost => {
                let ids = entry
                    .and_then(|entry_ref| self.payloads.get(&entry_ref.id()))
                    .and_then(|payload| match payload {
                        crate::effects::StackPayload::Instructions(p) => {
                            Some(p.sacrificed_cost_objects.clone())
                        }
                        _ => None,
                    })
                    .unwrap_or_default();
                Ok(ids.into_iter().map(|id| (Some(id), None, None)).collect())
            }
            ObjectQuery::TappedCost => {
                let ids = entry
                    .and_then(|entry_ref| self.payloads.get(&entry_ref.id()))
                    .and_then(|payload| match payload {
                        crate::effects::StackPayload::Instructions(p) => {
                            Some(p.tapped_cost_objects.clone())
                        }
                        _ => None,
                    })
                    .unwrap_or_default();
                Ok(ids.into_iter().map(|id| (Some(id), None, None)).collect())
            }
            ObjectQuery::LastFought => Ok(cursor
                .map(|c| {
                    c.results
                        .last_fought_objects
                        .iter()
                        .copied()
                        .map(|id| (Some(id), None, None))
                        .collect()
                })
                .unwrap_or_default()),
            ObjectQuery::LastMoved => {
                let Some(cur) = cursor else {
                    return Ok(Vec::new());
                };
                let objs = &cur.results.last_moved_objects;
                let lkis = &cur.results.last_action_lki;
                let snaps = &cur.results.last_action_snapshots;
                if !objs.is_empty() {
                    return Ok(objs
                        .iter()
                        .enumerate()
                        .map(|(idx, &id)| {
                            let lki = lkis
                                .iter()
                                .find(|c| c.object == id)
                                .or_else(|| lkis.get(idx));
                            let snap = snaps
                                .iter()
                                .find(|s| s.object == id)
                                .or_else(|| snaps.get(idx));
                            (Some(id), lki, snap)
                        })
                        .collect());
                }
                if !lkis.is_empty() || !snaps.is_empty() {
                    let len = lkis.len().max(snaps.len());
                    return Ok((0..len)
                        .map(|idx| {
                            let lki = lkis.get(idx);
                            let snap = snaps.get(idx);
                            let oid = lki.map(|c| c.object).or_else(|| snap.map(|s| s.object));
                            (oid, lki, snap)
                        })
                        .collect());
                }
                Ok(cur
                    .results
                    .returned_target_permanent
                    .into_iter()
                    .map(|id| (Some(id), None, None))
                    .collect())
            }
            ObjectQuery::DestroyedThisWay => {
                let Some(cur) = cursor else {
                    return Ok(Vec::new());
                };
                let objs = &cur.results.destroyed_cards_to_graveyard;
                let snaps = &cur.results.last_destroyed_lki;
                if !snaps.is_empty() && snaps.len() >= objs.len() {
                    return Ok(snaps
                        .iter()
                        .enumerate()
                        .map(|(idx, snap)| (objs.get(idx).copied(), None, Some(snap)))
                        .collect());
                }
                Ok(objs
                    .iter()
                    .enumerate()
                    .map(|(idx, &id)| (Some(id), None, snaps.get(idx)))
                    .collect())
            }
            ObjectQuery::Filtered { source, filter } => {
                let items = self.eval_query_with_lki(controller, entry, source, cursor)?;
                let evaluated = self.evaluated_characteristics()?;
                let source_id = self.entry_source_object(entry);
                let bound =
                    self.bind_filter_chosen_x(**filter, controller, entry, cursor, source_id);
                Ok(items
                    .into_iter()
                    .filter(|&(id, lki, snap)| {
                        self.object_or_lki_passes_filter(
                            id, lki, snap, bound, controller, source_id, &evaluated,
                        )
                    })
                    .collect())
            }
            _ => {
                let ids = self.eval_object_query_at(controller, entry, query, cursor)?;
                Ok(ids.into_iter().map(|id| (Some(id), None, None)).collect())
            }
        }
    }

    /// Evaluate a universal [`ConditionExpr`] against live game state and `ExecEnv`.
    pub(in crate::effects) fn eval_condition_expr_at(
        &self,
        controller: SeatId,
        entry: Option<&StackEntry>,
        cond: &ConditionExpr,
        cursor: Option<&ResolutionCursor>,
    ) -> Result<bool, EffectError> {
        self.eval_condition_expr_with_source(controller, entry, cond, cursor, None, None)
    }

    /// Evaluate a universal [`ConditionExpr`] with optional explicit source and step overrides.
    pub(in crate::effects) fn eval_condition_expr_with_source(
        &self,
        controller: SeatId,
        entry: Option<&StackEntry>,
        cond: &ConditionExpr,
        cursor: Option<&ResolutionCursor>,
        explicit_source: Option<ObjectId>,
        step_override: Option<crate::turn::Step>,
    ) -> Result<bool, EffectError> {
        let source_id = explicit_source.or_else(|| self.entry_source_object(entry));
        match cond {
            ConditionExpr::Always(v) => Ok(*v),
            ConditionExpr::PlayerCount {
                selector,
                op,
                count,
            } => {
                let seats = self.eval_player_selector_at(controller, entry, selector, cursor)?;
                let actual = RulesInteger::from_usize(seats.len());
                let target = RulesInteger::from(i64::from(*count));
                Ok(op.evaluate(&actual, &target))
            }
            ConditionExpr::TargetIsPlayer => {
                if let Some(assessment) = self.window.target_assessment() {
                    let mode = cursor.and_then(|c| self.instruction_mode(c.entry, c.instruction));
                    return Ok(assessment.results().iter().any(|row| {
                        row.legality == crate::targets::TargetLegality::Legal
                            && mode.is_none_or(|m| m.targets().any(|(id, _)| id == row.choice.id))
                            && matches!(row.choice.target, TargetRef::Player(_))
                    }));
                }
                if let Some(e) = entry.or_else(|| self.window.resolving()) {
                    let targets = e.targets().targets();
                    if !targets.is_empty() {
                        return Ok(targets
                            .iter()
                            .any(|t| matches!(t.choice().target, TargetRef::Player(_))));
                    }
                }
                Ok(cursor
                    .and_then(|c| c.env.get(BindingId(0)))
                    .is_some_and(|val| match val {
                        ExecValue::Targets(ts) => {
                            ts.iter().any(|t| matches!(t, TargetRef::Player(_)))
                        }
                        _ => false,
                    }))
            }
            ConditionExpr::Compare { left, op, right } => {
                let lhs = self.resolve_value_expr_with_entry(
                    controller,
                    left,
                    cursor,
                    source_id,
                    step_override,
                    entry,
                )?;
                let rhs = self.resolve_value_expr_with_entry(
                    controller,
                    right,
                    cursor,
                    source_id,
                    step_override,
                    entry,
                )?;
                Ok(compare_values(&lhs, *op, &rhs))
            }
            ConditionExpr::BoundBool(binding) => Ok(cursor
                .and_then(|c| c.env.bool_flag(*binding))
                .unwrap_or(false)),
            ConditionExpr::ObjectHasBoundCounterKind {
                query,
                kind_binding,
            } => {
                let Some(kind) = cursor.and_then(|c| c.env.counter_kind(*kind_binding)) else {
                    return Ok(false);
                };
                let items = self.eval_query_with_lki(controller, entry, query, cursor)?;
                Ok(items.into_iter().any(|(id, _, _)| {
                    id.is_some_and(|oid| self.counters_of_kind(oid, kind).is_positive())
                }))
            }
            ConditionExpr::NonEmpty(query) => Ok(!self
                .eval_query_with_lki(controller, entry, query, cursor)?
                .is_empty()),
            ConditionExpr::AllMatch {
                query,
                filter,
                require_non_empty,
            } => {
                let items = self.eval_query_with_lki(controller, entry, query, cursor)?;
                if items.is_empty() {
                    return Ok(!require_non_empty);
                }
                let evaluated = self.evaluated_characteristics()?;
                Ok(items.into_iter().all(|(id, lki, snap)| {
                    self.object_or_lki_passes_filter(
                        id, lki, snap, **filter, controller, source_id, &evaluated,
                    )
                }))
            }
            ConditionExpr::AnyMatch { query, filter } => {
                let items = self.eval_query_with_lki(controller, entry, query, cursor)?;
                let evaluated = self.evaluated_characteristics()?;
                Ok(items.into_iter().any(|(id, lki, snap)| {
                    self.object_or_lki_passes_filter(
                        id, lki, snap, **filter, controller, source_id, &evaluated,
                    )
                }))
            }
            ConditionExpr::HasTag { query, key, value } => {
                let ids = self.eval_object_query_at(controller, entry, query, cursor)?;
                let instance_id = entry.map(|e| e.id().raw());
                let Some(resolved_key) = key.resolve_for_context(source_id, instance_id) else {
                    return Ok(false);
                };
                Ok(ids
                    .into_iter()
                    .any(|id| self.object_tags.has(id, &resolved_key, value.as_ref())))
            }
            ConditionExpr::And(cs) => {
                for c in cs {
                    if !self.eval_condition_expr_with_source(
                        controller,
                        entry,
                        c,
                        cursor,
                        explicit_source,
                        step_override,
                    )? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            ConditionExpr::Or(cs) => {
                for c in cs {
                    if self.eval_condition_expr_with_source(
                        controller,
                        entry,
                        c,
                        cursor,
                        explicit_source,
                        step_override,
                    )? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            ConditionExpr::Not(c) => Ok(!self.eval_condition_expr_with_source(
                controller,
                entry,
                c,
                cursor,
                explicit_source,
                step_override,
            )?),
            ConditionExpr::Resolution(res_cond) => {
                let lhs = self.resolve_value_expr_with_entry(
                    controller,
                    &res_cond.left,
                    cursor,
                    source_id,
                    step_override,
                    entry,
                )?;
                let rhs = self.resolve_value_expr_with_entry(
                    controller,
                    &res_cond.right,
                    cursor,
                    source_id,
                    step_override,
                    entry,
                )?;
                Ok(res_cond.comparison.evaluate(&lhs, &rhs))
            }
            ConditionExpr::TurnDamageSources {
                source_filter,
                recipient_player,
                recipient_object,
                combat_only,
                min_count,
                min_damage,
            } => {
                let evaluated = self.evaluated_characteristics()?;
                let allowed_players: Option<BTreeSet<SeatId>> = match recipient_player.as_deref() {
                    Some(sel) => Some(
                        self.eval_player_selector_at(controller, entry, sel, cursor)?
                            .into_iter()
                            .collect(),
                    ),
                    None => None,
                };
                let allowed_objects: Option<BTreeSet<ObjectId>> = match recipient_object.as_deref()
                {
                    Some(q) => Some(
                        self.eval_object_query_at(controller, entry, q, cursor)?
                            .into_iter()
                            .collect(),
                    ),
                    None => None,
                };
                let active_player = self
                    .resolving_player_at(crate::program::ResolvingPlayer::ActivePlayer, cursor)
                    .ok()
                    .or_else(|| Some(self.window.active_player()));
                let defending_player = self
                    .resolving_player_at(crate::program::ResolvingPlayer::DefendingPlayer, cursor)
                    .ok();
                let count = crate::characteristics::world_eval::count_matching_turn_damage_sources(
                    &self.characteristics,
                    self.window.participants(),
                    &evaluated.objects,
                    controller,
                    source_id.unwrap_or(ObjectId::SENTINEL),
                    source_filter,
                    allowed_players.as_ref(),
                    allowed_objects.as_ref(),
                    *combat_only,
                    *min_damage,
                    active_player,
                    defending_player,
                );
                Ok(count >= usize::from(*min_count))
            }
            ConditionExpr::EachCouldExchangeBlockers {
                subject,
                as_attackers,
            } => {
                let resolved = self.eval_object_query_at(controller, entry, subject, cursor)?;
                self.can_exchange_blockers(&resolved, *as_attackers)
            }
            ConditionExpr::SpellWouldDestroy { subject, filter } => {
                let resolved = self.eval_object_query_at(controller, entry, subject, cursor)?;
                for spell_obj in resolved {
                    if self
                        .spell_would_destroy_matching(spell_obj, controller, source_id, **filter)?
                    {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            ConditionExpr::AllShareCardType { subject } => {
                let resolved = self.eval_object_query_at(controller, entry, subject, cursor)?;
                if resolved.is_empty() {
                    return Ok(false);
                }
                let evaluated = self.evaluated_characteristics()?;
                let mut shared: Option<BTreeSet<crate::program::CardType>> = None;
                for id in resolved {
                    let Some(obj) = evaluated.get(id) else {
                        return Ok(false);
                    };
                    let card_types: BTreeSet<crate::program::CardType> = obj
                        .current_types
                        .iter()
                        .copied()
                        .filter(|t| {
                            matches!(
                                t,
                                crate::program::CardType::Artifact
                                    | crate::program::CardType::Battle
                                    | crate::program::CardType::Creature
                                    | crate::program::CardType::Enchantment
                                    | crate::program::CardType::Instant
                                    | crate::program::CardType::Kindred
                                    | crate::program::CardType::Land
                                    | crate::program::CardType::Planeswalker
                                    | crate::program::CardType::Sorcery
                            )
                        })
                        .collect();
                    shared = Some(match shared {
                        None => card_types,
                        Some(prev) => prev.intersection(&card_types).copied().collect(),
                    });
                }
                Ok(shared.is_some_and(|s| !s.is_empty()))
            }
            ConditionExpr::AnyObjectHasActivatedAbility { query, ability } => {
                let resolved = self.eval_object_query_at(controller, entry, query, cursor)?;
                let evaluated = self.evaluated_characteristics()?;
                let matches_ability = |a: &crate::activated::ActivatedAbility| {
                    a.mana_cost == ability.mana_cost
                        && a.source_cost == ability.source_cost
                        && a.body == ability.body
                };
                Ok(resolved.into_iter().any(|id| {
                    evaluated.get(id).is_some_and(|obj| {
                        obj.printed_text
                            .activated
                            .iter()
                            .any(|a| obj.abilities.activated.contains(&a.id) && matches_ability(a))
                            || obj.granted_activated.values().any(matches_ability)
                    })
                }))
            }
            ConditionExpr::RoomDoorUnlocked(_)
            | ConditionExpr::ClassLevel { .. }
            | ConditionExpr::SelectorCount { .. }
            | ConditionExpr::AttachedHostMatches(_)
            | ConditionExpr::PreviousTurnCasts(_)
            | ConditionExpr::TriggeringAbilityNotMana
            | ConditionExpr::ControlsMeldPair
            | ConditionExpr::ControlsSameNameCount { .. }
            | ConditionExpr::AnyOpponentLostLifeAtLeast(_) => {
                let evaluated = self.evaluated_characteristics()?;
                let ctx = crate::characteristics::WorldEvalCtx {
                    active_player: self.effective_active_player(None),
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
                    related_player: None,
                    defending_player: None,
                    mana: Some(&self.mana),
                };
                Ok(crate::characteristics::eval_world_condition_expr(
                    &ctx, cond,
                ))
            }
        }
    }

    /// Evaluate toolbox-backed [`ValueExpr`] variants.
    pub(in crate::effects) fn resolve_toolbox_value_expr(
        &self,
        controller: SeatId,
        expr: &ValueExpr,
        cursor: Option<&ResolutionCursor>,
        explicit_source: Option<ObjectId>,
    ) -> Result<Option<RulesInteger>, EffectError> {
        let entry = self.window.resolving();
        match expr {
            ValueExpr::BoundInt(binding) => Ok(Some(
                cursor
                    .and_then(|c| c.env.int(*binding))
                    .cloned()
                    .unwrap_or_else(|| RulesInteger::from(0)),
            )),
            ValueExpr::BoundCount { binding, filter } => {
                let Some(cur) = cursor else {
                    return Ok(Some(RulesInteger::from(0)));
                };
                let snaps = cur.env.snapshots(*binding);
                let src = explicit_source.or_else(|| self.entry_source_object(entry));
                let count = match cur.env.get(*binding) {
                    Some(ExecValue::Objects(ids)) => match filter {
                        None => ids.len(),
                        Some(f) => {
                            let eval = self.evaluated_characteristics()?;
                            ids.iter()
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
                                        **f,
                                        controller,
                                        src,
                                        &eval,
                                    )
                                })
                                .count()
                        }
                    },
                    Some(ExecValue::ObjectSnapshots(slot_snaps)) => match filter {
                        None => slot_snaps.len(),
                        Some(f) => slot_snaps
                            .iter()
                            .filter(|s| self.snapshot_matches_filter(s, **f, controller, src))
                            .count(),
                    },
                    Some(ExecValue::Players(seats)) => seats.len(),
                    Some(ExecValue::Targets(targets)) => match filter {
                        None => targets.len(),
                        Some(f) => {
                            let eval = self.evaluated_characteristics()?;
                            targets
                                .iter()
                                .enumerate()
                                .filter(|&(idx, t)| {
                                    let TargetRef::Object(id) = t else {
                                        return false;
                                    };
                                    let snap = snaps
                                        .iter()
                                        .find(|s| s.object == *id)
                                        .or_else(|| snaps.get(idx));
                                    self.object_or_lki_passes_filter(
                                        Some(*id),
                                        None,
                                        snap,
                                        **f,
                                        controller,
                                        src,
                                        &eval,
                                    )
                                })
                                .count()
                        }
                    },
                    Some(ExecValue::Int(n)) => return Ok(Some(n.clone())),
                    Some(ExecValue::OptionIndex(i)) => {
                        return Ok(Some(RulesInteger::from(i64::from(*i))));
                    }
                    Some(ExecValue::Piles(piles)) => piles.len(),
                    None if !snaps.is_empty() => match filter {
                        None => snaps.len(),
                        Some(f) => snaps
                            .iter()
                            .filter(|s| self.snapshot_matches_filter(s, **f, controller, src))
                            .count(),
                    },
                    _ => 0,
                };
                Ok(Some(RulesInteger::from_usize(count)))
            }
            ValueExpr::BoundStat { binding, stat, op } => {
                let Some(cur) = cursor else {
                    return Ok(Some(RulesInteger::from(0)));
                };
                let snaps = cur.env.snapshots(*binding);
                let values: Vec<RulesInteger> = match cur.env.get(*binding) {
                    Some(ExecValue::ObjectSnapshots(slot_snaps)) => slot_snaps
                        .iter()
                        .filter_map(|s| snapshot_stat(s, *stat))
                        .collect(),
                    Some(ExecValue::Targets(targets)) => {
                        let eval = self.evaluated_characteristics()?;
                        targets
                            .iter()
                            .enumerate()
                            .filter_map(|(idx, t)| {
                                let TargetRef::Object(id) = t else {
                                    return None;
                                };
                                let snap = snaps
                                    .iter()
                                    .find(|s| s.object == *id)
                                    .or_else(|| snaps.get(idx));
                                if let Some(live) = eval.get(*id) {
                                    let left_bf = snap
                                        .is_some_and(|s| s.zone == ObjectZone::Battlefield)
                                        && live.zone != ObjectZone::Battlefield;
                                    if left_bf {
                                        return snap.and_then(|s| snapshot_stat(s, *stat));
                                    }
                                    return if *stat == ObjectStatKind::Loyalty {
                                        Some(self.counters_of_kind(*id, CounterKind::Loyalty))
                                    } else {
                                        live_stat(live, *stat)
                                    };
                                }
                                snap.and_then(|s| snapshot_stat(s, *stat))
                            })
                            .collect()
                    }
                    Some(ExecValue::Objects(ids)) => {
                        let eval = self.evaluated_characteristics()?;
                        ids.iter()
                            .enumerate()
                            .filter_map(|(idx, &id)| {
                                let snap = snaps
                                    .iter()
                                    .find(|s| s.object == id)
                                    .or_else(|| snaps.get(idx));
                                if let Some(live) = eval.get(id) {
                                    let left_bf = snap
                                        .is_some_and(|s| s.zone == ObjectZone::Battlefield)
                                        && live.zone != ObjectZone::Battlefield;
                                    if left_bf {
                                        return snap.and_then(|s| snapshot_stat(s, *stat));
                                    }
                                    return if *stat == ObjectStatKind::Loyalty {
                                        Some(self.counters_of_kind(id, CounterKind::Loyalty))
                                    } else {
                                        live_stat(live, *stat)
                                    };
                                }
                                snap.and_then(|s| snapshot_stat(s, *stat))
                            })
                            .collect()
                    }
                    None if !snaps.is_empty() => snaps
                        .iter()
                        .filter_map(|s| snapshot_stat(s, *stat))
                        .collect(),
                    _ => Vec::new(),
                };
                Ok(Some(aggregate_stats(values, *op)))
            }
            ValueExpr::QueryCount(query) => {
                let items = self.eval_query_with_lki(controller, entry, query, cursor)?;
                Ok(Some(RulesInteger::from_usize(items.len())))
            }
            ValueExpr::QueryAggregate { query, op } => {
                let items = self.eval_query_with_lki(controller, entry, query, cursor)?;
                let eval = self.evaluated_characteristics()?;
                Ok(Some(
                    self.eval_query_aggregate_op(&items, &eval, cursor, *op),
                ))
            }
            ValueExpr::StateTrackInt(spec) => {
                if spec.name == "last_mana_produced"
                    && matches!(
                        &spec.scope,
                        crate::toolbox::StateTrackScope::Object(q)
                            if matches!(**q, crate::toolbox::ObjectQuery::Source)
                    )
                    && let Some(amount) = entry
                        .and_then(|e| self.execution_bindings(e.id()))
                        .and_then(|b| b.trigger.as_ref())
                        .and_then(|t| t.mana_produced.as_ref())
                {
                    return Ok(Some(amount.clone()));
                }
                let keys = if let Some(src) = explicit_source
                    && matches!(
                        &spec.scope,
                        crate::toolbox::StateTrackScope::Object(q)
                            if matches!(**q, crate::toolbox::ObjectQuery::Source)
                    ) {
                    vec![crate::toolbox::StateTrackKey::Object(
                        src,
                        spec.name.clone(),
                    )]
                } else {
                    self.eval_state_track_keys(controller, entry, spec, cursor)?
                };
                let total = keys.into_iter().fold(RulesInteger::from(0), |acc, k| {
                    acc.plus(&self.state_tracks.int_or_zero(&k))
                });
                Ok(Some(total))
            }
            ValueExpr::ChoiceHistoryCount {
                category,
                chooser,
                this_turn_only,
            } => {
                let seats: Option<BTreeSet<SeatId>> = match chooser {
                    Some(sel) => Some(
                        self.eval_player_selector_at(controller, entry, sel, cursor)?
                            .into_iter()
                            .collect(),
                    ),
                    None => None,
                };
                let count = self
                    .choice_history
                    .iter()
                    .filter(|rec| {
                        (!*this_turn_only || rec.turn == self.current_turn_number)
                            && category.is_none_or(|c| rec.category == c)
                            && (*category != Some(crate::toolbox::ChoiceCategory::Modal)
                                || rec.chosen_count > 0)
                            && seats.as_ref().is_none_or(|s| s.contains(&rec.chooser))
                    })
                    .count();
                Ok(Some(RulesInteger::from_usize(count)))
            }
            ValueExpr::LastCountersPlaced { kind, filter } => {
                let mut total = RulesInteger::from(0);
                if let Some(cur) = cursor {
                    let evaluated = if filter.is_some() {
                        Some(self.evaluated_characteristics()?)
                    } else {
                        None
                    };
                    let src = self.entry_source_object(entry);
                    for (obj_id, placed_kind, amount) in &cur.results.last_counters_placed {
                        if kind.is_some_and(|want| want != *placed_kind) {
                            continue;
                        }
                        if let (Some(f), Some(eval)) = (filter.as_deref(), evaluated.as_ref())
                            && !self.object_passes_filter(*obj_id, *f, controller, src, eval)
                        {
                            continue;
                        }
                        total = total.plus(amount);
                    }
                }
                Ok(Some(total))
            }
            _ => Ok(None),
        }
    }
    fn eval_query_aggregate_op<'a>(
        &self,
        items: &[(
            Option<ObjectId>,
            Option<&'a crate::characteristics::ObjectCharacteristics>,
            Option<&'a ObjectSnapshot>,
        )],
        eval: &'a crate::characteristics::EvaluatedCharacteristics,
        cursor: Option<&ResolutionCursor>,
        op: crate::program::QueryAggregateOp,
    ) -> RulesInteger {
        use crate::characteristics::Color;
        use crate::mana::{HybridAlternative, ManaType};
        use crate::program::{CardType, QueryAggregateOp};
        use std::collections::{BTreeMap, BTreeSet};

        let resolve_live = |id: Option<ObjectId>,
                            lki: Option<&'a crate::characteristics::ObjectCharacteristics>,
                            snap: Option<&'a ObjectSnapshot>|
         -> Option<&'a crate::characteristics::ObjectCharacteristics> {
            if let Some(oid) = id
                && let Some(live) = eval.get(oid)
            {
                let left_bf = (lki.is_some_and(|c| c.zone == ObjectZone::Battlefield)
                    || snap.is_some_and(|s| s.zone == ObjectZone::Battlefield))
                    && live.zone != ObjectZone::Battlefield;
                if left_bf {
                    return lki;
                }
                return Some(live);
            }
            lki
        };

        let mana_matches_mask = |mt: ManaType, mask: crate::program::ColorMask| -> bool {
            let color = match mt {
                ManaType::White => Color::White,
                ManaType::Blue => Color::Blue,
                ManaType::Black => Color::Black,
                ManaType::Red => Color::Red,
                ManaType::Green => Color::Green,
                ManaType::Colourless => return false,
            };
            mask.contains(color)
        };

        match op {
            QueryAggregateOp::Stat { stat, op: agg } => {
                let values: Vec<RulesInteger> = items
                    .iter()
                    .filter_map(|&(id, lki, snap)| {
                        if stat == crate::program::ObjectStatKind::ExcessDamageDealtThisResolution {
                            let oid = id.or_else(|| snap.map(|s| s.object))?;
                            return Some(
                                cursor
                                    .and_then(|c| c.results.excess_damage_by_recipient.get(&oid))
                                    .cloned()
                                    .unwrap_or_else(|| 0.into()),
                            );
                        }
                        if stat == crate::program::ObjectStatKind::MarkedDamage {
                            let oid = id.or_else(|| snap.map(|s| s.object))?;
                            return Some(
                                self.battlefield_marked_damage(oid)
                                    .unwrap_or_else(|| 0.into()),
                            );
                        }
                        if let Some(oid) = id
                            && let Some(live) = eval.get(oid)
                        {
                            let left_bf = (lki.is_some_and(|c| c.zone == ObjectZone::Battlefield)
                                || snap.is_some_and(|s| s.zone == ObjectZone::Battlefield))
                                && live.zone != ObjectZone::Battlefield;
                            if left_bf {
                                return snap
                                    .and_then(|s| snapshot_stat(s, stat))
                                    .or_else(|| lki.and_then(|c| live_stat(c, stat)));
                            }
                            return if stat == ObjectStatKind::Loyalty {
                                Some(self.counters_of_kind(oid, CounterKind::Loyalty))
                            } else {
                                live_stat(live, stat)
                            };
                        }
                        snap.and_then(|s| snapshot_stat(s, stat))
                            .or_else(|| lki.and_then(|c| live_stat(c, stat)))
                    })
                    .collect();
                aggregate_stats(values, agg)
            }
            QueryAggregateOp::DistinctCardTypes => {
                let mut types: BTreeSet<CardType> = BTreeSet::new();
                for &(id, lki, snap) in items {
                    if let Some(ch) = resolve_live(id, lki, snap) {
                        types.extend(ch.current_types.iter().copied());
                    } else if let Some(s) = snap {
                        types.extend(s.card_types.iter().copied());
                    }
                }
                RulesInteger::from_usize(types.len())
            }
            QueryAggregateOp::DistinctSubtypes(filter_ct) => {
                let mut count = 0usize;
                let mut creatures = BTreeSet::new();
                let mut lands = BTreeSet::new();
                let mut artifacts = BTreeSet::new();
                let mut enchantments = BTreeSet::new();
                let mut planeswalkers = BTreeSet::new();
                let mut spells = BTreeSet::new();
                for &(id, lki, snap) in items {
                    if let Some(ch) = resolve_live(id, lki, snap) {
                        if filter_ct.is_none() || filter_ct == Some(CardType::Creature) {
                            creatures.extend(ch.current_creature_subtypes.iter().copied());
                        }
                        if filter_ct.is_none() || filter_ct == Some(CardType::Land) {
                            lands.extend(ch.current_land_subtypes.iter().copied());
                        }
                        if filter_ct.is_none() || filter_ct == Some(CardType::Artifact) {
                            artifacts.extend(ch.current_artifact_subtypes.iter().copied());
                        }
                        if filter_ct.is_none() || filter_ct == Some(CardType::Enchantment) {
                            enchantments.extend(ch.current_enchantment_subtypes.iter().copied());
                        }
                        if filter_ct.is_none() || filter_ct == Some(CardType::Planeswalker) {
                            planeswalkers.extend(ch.current_planeswalker_subtypes.iter().copied());
                        }
                        if filter_ct.is_none()
                            || matches!(filter_ct, Some(CardType::Instant | CardType::Sorcery))
                        {
                            spells.extend(ch.current_spell_subtypes.iter().copied());
                        }
                    }
                }
                count += creatures.len()
                    + lands.len()
                    + artifacts.len()
                    + enchantments.len()
                    + planeswalkers.len()
                    + spells.len();
                RulesInteger::from_usize(count)
            }
            QueryAggregateOp::DistinctCounterKinds => {
                let mut kinds: BTreeSet<CounterKind> = BTreeSet::new();
                for &(id, _, _) in items {
                    if let Some(oid) = id {
                        kinds.extend(self.characteristics.present_permanent_counter_kinds(oid));
                    }
                }
                RulesInteger::from_usize(kinds.len())
            }
            QueryAggregateOp::StickerMetadata(query) => {
                let key = crate::toolbox::TagKey::Label("sticker:name".to_owned());
                let mut total: usize = 0;
                for &(id, _, _) in items {
                    let Some(oid) = id else {
                        continue;
                    };
                    let names_from_state: &[(String, Option<usize>)] = self
                        .characteristics
                        .name_stickers
                        .get(&oid)
                        .map_or(&[], Vec::as_slice);
                    let fallback_tag: Option<&str> = if names_from_state.is_empty() {
                        match self.object_tags.get(oid, &key) {
                            Some(crate::toolbox::TagValue::Text(s)) => Some(s.as_str()),
                            _ => None,
                        }
                    } else {
                        None
                    };
                    let iter = names_from_state
                        .iter()
                        .map(|(s, _)| s.as_str())
                        .chain(fallback_tag);
                    for name in iter {
                        match query {
                            crate::program::StickerMetadataQuery::UniqueVowels => {
                                let mut seen = BTreeSet::new();
                                for b in name.bytes() {
                                    let u = b.to_ascii_uppercase();
                                    if matches!(u, b'A' | b'E' | b'I' | b'O' | b'U' | b'Y') {
                                        seen.insert(u);
                                    }
                                }
                                total = total.saturating_add(seen.len());
                            }
                            crate::program::StickerMetadataQuery::LetterCount(target) => {
                                let needle = target.to_ascii_uppercase();
                                let count = name
                                    .bytes()
                                    .filter(|b| b.to_ascii_uppercase() == needle)
                                    .count();
                                total = total.saturating_add(count);
                            }
                            crate::program::StickerMetadataQuery::NameStickerCount {
                                min_letters,
                                max_letters,
                                starts_with_letter_binding,
                            } => {
                                let letters =
                                    name.bytes().filter(|b| b.is_ascii_alphabetic()).count();
                                let min_ok = min_letters.is_none_or(|m| letters >= usize::from(m));
                                let max_ok = max_letters.is_none_or(|m| letters <= usize::from(m));
                                let letter_ok = match starts_with_letter_binding {
                                    None => true,
                                    Some(binding) => {
                                        let chosen = cursor.and_then(|c| c.env.int(binding));
                                        chosen
                                            .and_then(|v| {
                                                let idx = v.to_usize()?;
                                                if (1..=26).contains(&idx) {
                                                    Some(b'A' + (u8::try_from(idx).ok()? - 1))
                                                } else {
                                                    None
                                                }
                                            })
                                            .is_some_and(|target_letter| {
                                                name.trim_start().bytes().next().is_some_and(|b| {
                                                    b.to_ascii_uppercase() == target_letter
                                                })
                                            })
                                    }
                                };
                                if min_ok && max_ok && letter_ok {
                                    total = total.saturating_add(1);
                                }
                            }
                        }
                    }
                }
                RulesInteger::from_usize(total)
            }
            QueryAggregateOp::GreatestStoredDieResultModeCount => {
                let mut total: usize = 0;
                for &(id, _, _) in items {
                    if let Some(oid) = id {
                        total = total.saturating_add(
                            self.characteristics.greatest_stored_die_result_mode(oid),
                        );
                    }
                }
                RulesInteger::from_usize(total)
            }
            QueryAggregateOp::DistinctExpansionSymbols => {
                let mut sets: BTreeSet<String> = BTreeSet::new();
                for &(id, _, _) in items {
                    if let Some(oid) = id
                        && let Some(code) =
                            crate::characteristics::world_eval::printing_metadata_for(
                                oid,
                                self.window.cards(),
                                &self.programs,
                            )
                            .and_then(|m| m.set_code.as_deref())
                        && !code.trim().is_empty()
                    {
                        sets.insert(code.to_ascii_lowercase());
                    }
                }
                RulesInteger::from_usize(sets.len())
            }
            QueryAggregateOp::DistinctArtists => {
                let mut artists: BTreeSet<String> = BTreeSet::new();
                for &(id, _, _) in items {
                    if let Some(oid) = id
                        && let Some(artist) =
                            crate::characteristics::world_eval::printing_metadata_for(
                                oid,
                                self.window.cards(),
                                &self.programs,
                            )
                            .and_then(|m| m.artist.as_deref())
                        && !artist.trim().is_empty()
                    {
                        artists.insert(artist.to_ascii_lowercase());
                    }
                }
                RulesInteger::from_usize(artists.len())
            }
            QueryAggregateOp::DistinctColors => {
                let mut colors: BTreeSet<Color> = BTreeSet::new();
                for &(id, lki, snap) in items {
                    if let Some(ch) = resolve_live(id, lki, snap) {
                        colors.extend(ch.current_colors.iter().copied());
                    } else if let Some(s) = snap {
                        for c in [
                            Color::White,
                            Color::Blue,
                            Color::Black,
                            Color::Red,
                            Color::Green,
                        ] {
                            if s.colors.contains(c) {
                                colors.insert(c);
                            }
                        }
                    }
                }
                RulesInteger::from_usize(colors.len())
            }
            QueryAggregateOp::DistinctColorPairs => {
                let mut pairs: BTreeSet<(Color, Color)> = BTreeSet::new();
                for &(id, lki, snap) in items {
                    let cols: Vec<Color> = if let Some(ch) = resolve_live(id, lki, snap) {
                        ch.current_colors.iter().copied().collect()
                    } else if let Some(s) = snap {
                        [
                            Color::White,
                            Color::Blue,
                            Color::Black,
                            Color::Red,
                            Color::Green,
                        ]
                        .into_iter()
                        .filter(|&c| s.colors.contains(c))
                        .collect()
                    } else {
                        Vec::new()
                    };
                    for i in 0..cols.len() {
                        for j in (i + 1)..cols.len() {
                            let (a, b) = if cols[i] < cols[j] {
                                (cols[i], cols[j])
                            } else {
                                (cols[j], cols[i])
                            };
                            pairs.insert((a, b));
                        }
                    }
                }
                RulesInteger::from_usize(pairs.len())
            }
            QueryAggregateOp::DistinctManaCosts => {
                let mut costs = BTreeSet::new();
                for &(id, _, _) in items {
                    if let Some(oid) = id
                        && let Some(prog) = self.copiable_program(oid)
                        && let Some(mc) = prog.printed_mana_cost()
                    {
                        costs.insert(format!("{mc:?}"));
                    }
                }
                RulesInteger::from_usize(costs.len())
            }
            QueryAggregateOp::DistinctNames => {
                let mut names = BTreeSet::new();
                for &(id, lki, snap) in items {
                    if let Some(ch) = resolve_live(id, lki, snap) {
                        for n in ch.current_names.iter() {
                            names.insert(n.as_str().to_owned());
                        }
                    }
                }
                RulesInteger::from_usize(names.len())
            }
            QueryAggregateOp::MaxSharedCreatureType => {
                let mut counts: BTreeMap<
                    spellwake_contracts::creature_types::CreatureTypeId,
                    usize,
                > = BTreeMap::new();
                let mut changelings = 0usize;
                for &(id, lki, snap) in items {
                    if let Some(ch) = resolve_live(id, lki, snap) {
                        if ch.has_keyword(crate::characteristics::KeywordAbility::Changeling) {
                            changelings += 1;
                        } else {
                            for &st in &ch.current_creature_subtypes {
                                *counts.entry(st).or_default() += 1;
                            }
                        }
                    }
                }
                let best = counts.values().copied().max().unwrap_or(0) + changelings;
                RulesInteger::from_usize(best)
            }
            QueryAggregateOp::TotalTypesAndSubtypes => {
                let types = self.eval_query_aggregate_op(
                    items,
                    eval,
                    cursor,
                    QueryAggregateOp::DistinctCardTypes,
                );
                let subs = self.eval_query_aggregate_op(
                    items,
                    eval,
                    cursor,
                    QueryAggregateOp::DistinctSubtypes(None),
                );
                types.plus(&subs)
            }
            QueryAggregateOp::GenericManaInCost => {
                let mut total = RulesInteger::from(0);
                for &(id, _, _) in items {
                    if let Some(oid) = id
                        && let Some(prog) = self.copiable_program(oid)
                        && let Some(mc) = prog.printed_mana_cost()
                    {
                        total = total.plus(&mc.generic);
                    }
                }
                total
            }
            QueryAggregateOp::Chroma(mask) => {
                let mut total = RulesInteger::from(0);
                for &(id, _, _) in items {
                    if let Some(oid) = id
                        && let Some(prog) = self.copiable_program(oid)
                        && let Some(mc) = prog.printed_mana_cost()
                    {
                        for (&mt, qty) in &mc.required {
                            if mana_matches_mask(mt, mask) {
                                total = total.plus(qty);
                            }
                        }
                        for sym in &prog.hybrid_symbols {
                            let second_matches = match sym.alternative {
                                HybridAlternative::Mana(mt)
                                | HybridAlternative::ManaOrTwoLife(mt) => {
                                    mana_matches_mask(mt, mask)
                                }
                                HybridAlternative::TwoGeneric | HybridAlternative::TwoLife => false,
                            };
                            if mana_matches_mask(sym.first, mask) || second_matches {
                                total = total.plus(&RulesInteger::from(1));
                            }
                        }
                    }
                }
                total
            }
        }
    }

    /// Return true if the spell `spell_obj` currently on the stack would destroy at least one
    /// battlefield permanent matching `filter` (evaluated from `controller`'s perspective) if it
    /// resolved right now, honoring CR 608.2b target legality, mode scoping, indestructibility,
    /// and regeneration shields (CR 701.8).
    pub(super) fn spell_would_destroy_matching(
        &self,
        spell_obj: ObjectId,
        controller: SeatId,
        source_id: Option<ObjectId>,
        filter: ObjectFilter,
    ) -> Result<bool, EffectError> {
        let Some(stack_entry) = self
            .window
            .entries()
            .iter()
            .find(|e| self.window.spell_object(e) == Some(spell_obj))
        else {
            return Ok(false);
        };
        let Some(crate::effects::StackPayload::Instructions(payload)) =
            self.payloads.get(&stack_entry.id())
        else {
            return Ok(false);
        };
        let evaluated = self.evaluated_characteristics()?;
        let Some(spell_chars) = evaluated.get(spell_obj) else {
            return Ok(false);
        };
        let prot = crate::effects::protection::ProtectionSource::from(spell_chars)
            .with_controller(stack_entry.controller());
        // CR 608.2b: a targeted spell with zero legal targets fails to resolve and destroys nothing.
        let all_targets = stack_entry.targets().targets();
        if !all_targets.is_empty()
            && !all_targets.iter().any(|bound| {
                self.ability_copy_target_legal(
                    stack_entry,
                    payload,
                    bound.choice(),
                    &evaluated,
                    &prot,
                )
            })
        {
            return Ok(false);
        }
        self.instructions_would_destroy_matching(
            &payload.body.instructions,
            stack_entry,
            payload,
            &prot,
            controller,
            source_id,
            filter,
            &evaluated,
            0,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn instructions_would_destroy_matching(
        &self,
        instructions: &[crate::program::Instruction],
        stack_entry: &StackEntry,
        payload: &crate::effects::InstructionPayload,
        prot: &crate::effects::protection::ProtectionSource,
        controller: SeatId,
        source_id: Option<ObjectId>,
        filter: ObjectFilter,
        evaluated: &EvaluatedCharacteristics,
        depth: u8,
    ) -> Result<bool, EffectError> {
        use crate::characteristics::KeywordAbility;
        use crate::program::Instruction;
        if depth > 8 {
            return Ok(false);
        }
        let mut pc = 0usize;
        let mut steps = 0usize;
        let max_steps = instructions.len().saturating_mul(4).max(64);
        while pc < instructions.len() && steps < max_steps {
            steps += 1;
            match &instructions[pc] {
                Instruction::Jump { destination } => {
                    pc = *destination;
                    continue;
                }
                Instruction::BranchCondition {
                    condition,
                    destination,
                } => {
                    if !self.eval_condition_expr_at(
                        stack_entry.controller(),
                        Some(stack_entry),
                        condition,
                        None,
                    )? {
                        pc = *destination;
                        continue;
                    }
                }
                Instruction::ZoneOp(spec) => {
                    if let crate::toolbox::ZoneDest::Graveyard {
                        semantics: crate::toolbox::GraveyardSemantics::Destroy { allow_regenerate },
                    } = spec.destination
                        && matches!(spec.selection, crate::toolbox::ZoneSelection::All)
                    {
                        let candidates: Vec<ObjectId> = match &spec.source {
                            ObjectQuery::Targets => {
                                let scoped_ids: Option<BTreeSet<crate::TargetId>> = self
                                    .instruction_mode(stack_entry.id(), pc)
                                    .map(|mode| mode.targets().map(|(tid, _)| tid).collect());
                                stack_entry
                                    .targets()
                                    .targets()
                                    .iter()
                                    .filter(|bound| {
                                        scoped_ids
                                            .as_ref()
                                            .is_none_or(|ids| ids.contains(&bound.choice().id))
                                    })
                                    .filter(|bound| {
                                        self.ability_copy_target_legal(
                                            stack_entry,
                                            payload,
                                            bound.choice(),
                                            evaluated,
                                            prot,
                                        )
                                    })
                                    .filter_map(|bound| match bound.choice().target {
                                        TargetRef::Object(id) => Some(id),
                                        _ => None,
                                    })
                                    .collect()
                            }
                            ObjectQuery::LinkedTarget { index } => stack_entry
                                .targets()
                                .targets()
                                .get(usize::from(*index))
                                .filter(|bound| {
                                    self.ability_copy_target_legal(
                                        stack_entry,
                                        payload,
                                        bound.choice(),
                                        evaluated,
                                        prot,
                                    )
                                })
                                .and_then(|bound| match bound.choice().target {
                                    TargetRef::Object(id) => Some(id),
                                    _ => None,
                                })
                                .into_iter()
                                .collect(),
                            other => self.eval_object_query_at(
                                stack_entry.controller(),
                                Some(stack_entry),
                                other,
                                None,
                            )?,
                        };
                        for obj_id in candidates {
                            let Some(chars) = evaluated.get(obj_id) else {
                                continue;
                            };
                            if chars.zone != ObjectZone::Battlefield {
                                continue;
                            }
                            if chars.has_keyword(KeywordAbility::Indestructible) {
                                continue;
                            }
                            if allow_regenerate
                                && self
                                    .regeneration_shields
                                    .get(&obj_id)
                                    .is_some_and(|shields| !shields.is_empty())
                            {
                                continue;
                            }
                            if self.object_passes_filter(
                                obj_id, filter, controller, source_id, evaluated,
                            ) {
                                return Ok(true);
                            }
                        }
                    }
                }
                Instruction::ForEach { body, .. }
                | Instruction::ForEachPlayerQuery { body, .. }
                    if self.instructions_would_destroy_matching(
                        &body.instructions,
                        stack_entry,
                        payload,
                        prot,
                        controller,
                        source_id,
                        filter,
                        evaluated,
                        depth + 1,
                    )? =>
                {
                    return Ok(true);
                }
                _ => {}
            }
            pc += 1;
        }
        Ok(false)
    }
}
