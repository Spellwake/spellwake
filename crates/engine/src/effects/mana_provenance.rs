//! Preserve spend effects from production through a particular payment (CR 106.6).
use super::*;
use crate::mana::{FloatingManaLot, ManaSpendEffect, RestrictedManaSpend};
use crate::occurrence::{RulesOccurrence, SupportedAppearance};

#[derive(Debug, Clone, PartialEq, Eq)]
struct Lot {
    metadata: FloatingManaLot,
    source: Box<SupportedAppearance>,
    /// Exact production-time traits captured at lot creation (`None` only for lots produced
    /// outside `record_mana_source_traits`; `Some(vec![])` is a legitimately traitless lot).
    source_traits: Option<Vec<crate::program::ManaSourceTrait>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct ManaSourceTraitCounts {
    pub(super) counts: BTreeMap<crate::program::ManaSourceTrait, RulesInteger>,
    pub(super) source_objects: BTreeMap<ObjectId, RulesInteger>,
}

impl ManaSourceTraitCounts {
    pub(super) fn is_empty(&self) -> bool {
        !self.counts.values().any(RulesInteger::is_positive)
            && !self.source_objects.values().any(RulesInteger::is_positive)
    }
}

pub(super) fn mana_source_traits_for_evaluated(
    obj: &crate::characteristics::ObjectCharacteristics,
) -> Vec<crate::program::ManaSourceTrait> {
    use crate::program::ManaSourceTrait;
    let mut traits = Vec::new();
    if obj
        .current_supertypes
        .contains(&crate::program::Supertype::Snow)
    {
        traits.push(ManaSourceTrait::Snow);
    }
    if obj
        .current_supertypes
        .contains(&crate::program::Supertype::Legendary)
    {
        traits.push(ManaSourceTrait::Legendary);
    }
    if obj
        .current_artifact_subtypes
        .contains(&crate::program::ArtifactSubtype::Treasure)
    {
        traits.push(ManaSourceTrait::Treasure);
    }
    if obj.is_creature() {
        traits.push(ManaSourceTrait::Creature);
    }
    if obj.has_type(CardType::Artifact) {
        traits.push(ManaSourceTrait::Artifact);
    }
    if obj
        .current_land_subtypes
        .contains(&crate::land::LandType::Cave)
    {
        traits.push(ManaSourceTrait::Cave);
    }
    if obj
        .current_land_subtypes
        .contains(&crate::land::LandType::Desert)
    {
        traits.push(ManaSourceTrait::Desert);
    }
    let producible_colors = [
        crate::characteristics::Color::White,
        crate::characteristics::Color::Blue,
        crate::characteristics::Color::Black,
        crate::characteristics::Color::Red,
        crate::characteristics::Color::Green,
    ]
    .into_iter()
    .filter(|&color| {
        crate::characteristics::world_eval::object_can_produce_mana_in_mask(
            obj,
            crate::program::ColorMask::from_color(color),
        )
    })
    .count();
    if producible_colors >= 2 {
        traits.push(ManaSourceTrait::MulticolorProducer);
    }
    if obj.has_type(CardType::Land)
        && obj
            .current_supertypes
            .contains(&crate::program::Supertype::Basic)
    {
        traits.push(ManaSourceTrait::BasicLand);
    }
    traits
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ManaEntryKeywordDuration {
    Permanent,
    UntilEndOfTurn,
    UntilControllerNextTurn,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct ManaProvenance {
    pub(super) next_id: u64,
    lots: BTreeMap<u64, Lot>,
    commander_entries: BTreeMap<ObjectId, RulesInteger>,
    pub(super) spell_entry_plus_one: BTreeMap<ObjectId, RulesInteger>,
    pub(super) spell_entry_keywords:
        BTreeMap<ObjectId, Vec<(KeywordAbility, ManaEntryKeywordDuration)>>,
    pub(super) spell_entry_riot: BTreeMap<ObjectId, usize>,
    cast_spending: BTreeMap<StackEntryId, Vec<SpentManaLot>>,
    pub(super) source_traits: BTreeMap<(SeatId, ManaType), ManaSourceTraitCounts>,
    /// Unhinged half-mana units (`{HW}`, `{HR}`) in each player's pool; every pair of 2 halves
    /// of the same type combines into 1 full mana unit.
    pub(super) half_mana: BTreeMap<(SeatId, ManaType), RulesInteger>,
    /// Unhinged/Unfinity infinite colorless mana (`{∞}`) active in a player's mana pool until
    /// unspent mana empties.
    pub(super) infinite_colorless: BTreeSet<SeatId>,
}

pub(super) type SpentManaLot = (ManaSpendEffect, Box<SupportedAppearance>, RulesInteger);

impl ManaProvenance {
    pub(super) fn remember_cast(&mut self, entry: StackEntryId, spent: Vec<SpentManaLot>) {
        if !spent.is_empty() {
            self.cast_spending.insert(entry, spent);
        }
    }
    pub(super) fn end_combat_effects(&mut self) {
        self.lots
            .retain(|_, lot| lot.metadata.effect != ManaSpendEffect::RetainUntilEndOfCombat);
    }
    pub(crate) fn clear_player(&mut self, player: SeatId) {
        self.lots.retain(|_, lot| lot.metadata.player != player);
        self.source_traits.retain(|(p, _), _| *p != player);
        self.half_mana.retain(|(p, _), _| *p != player);
        self.infinite_colorless.remove(&player);
    }
    pub(super) fn end_turn_effects(&mut self) {
        // These units become ordinary until the cleanup step ends.
        self.lots.retain(|_, lot| {
            !matches!(
                lot.metadata.effect,
                ManaSpendEffect::RetainUntilCleanup | ManaSpendEffect::RetainUntilEndOfCombat
            )
        });
    }
}

impl EffectWindow {
    pub(super) fn expire_step_mana(&mut self, retained: &BTreeSet<(SeatId, ManaType)>) {
        let converted: BTreeMap<SeatId, ManaType> = self
            .evaluated_characteristics()
            .map(|evaluated| {
                self.converted_unspent_mana_options(&evaluated)
                    .into_iter()
                    .filter_map(|(seat, opts)| opts.first().copied().map(|mt| (seat, mt)))
                    .collect()
            })
            .unwrap_or_default();
        self.expire_step_mana_with_conversion(retained, &converted);
    }

    pub(super) fn expire_step_mana_with_conversion(
        &mut self,
        retained: &BTreeSet<(SeatId, ManaType)>,
        converted: &BTreeMap<SeatId, ManaType>,
    ) {
        self.expire_mana_for_seats(None, retained, converted, true);
    }

    /// Apply a `ConvertUnspentMana` replacement effect for a single seat whose mana pool would be
    /// emptied by an effect (e.g. Mana Short / Drain Power vs Kruphix or Omnath, Locus of All).
    /// Step-end retention effects ("as steps and phases end") do not prevent explicit mana-loss
    /// effects, so all unspent mana for `seat` converts to `target`.
    pub(super) fn convert_unspent_mana_for_seat(&mut self, seat: SeatId, target: ManaType) {
        let seats = BTreeSet::from([seat]);
        let retained = BTreeSet::new();
        let converted = BTreeMap::from([(seat, target)]);
        self.expire_mana_for_seats(Some(&seats), &retained, &converted, false);
    }

    pub(super) fn expire_mana_for_seats(
        &mut self,
        seats: Option<&BTreeSet<SeatId>>,
        retained: &BTreeSet<(SeatId, ManaType)>,
        converted: &BTreeMap<SeatId, ManaType>,
        respect_lot_retention: bool,
    ) {
        let in_scope = |player: SeatId| seats.is_none_or(|scope| scope.contains(&player));
        let mut retained_units: BTreeMap<(SeatId, ManaType), RulesInteger> = BTreeMap::new();
        self.floating_mana.lots.retain(|_, lot| {
            if !in_scope(lot.metadata.player) {
                return true;
            }
            let key = (lot.metadata.player, lot.metadata.mana_type);
            if retained.contains(&key) {
                return true;
            }
            if respect_lot_retention
                && matches!(
                    lot.metadata.effect,
                    ManaSpendEffect::RetainUntilCleanup | ManaSpendEffect::RetainUntilEndOfCombat
                )
            {
                let total = retained_units
                    .entry(key)
                    .or_insert_with(|| RulesInteger::from(0));
                *total = total.plus(&lot.metadata.remaining);
                return true;
            }
            if let Some(&target) = converted.get(&lot.metadata.player) {
                lot.metadata.mana_type = target;
                return true;
            }
            false
        });
        let mut converted_additions: BTreeMap<(SeatId, ManaType), RulesInteger> = BTreeMap::new();
        let mut converted_keys: BTreeMap<(SeatId, ManaType), ManaType> = BTreeMap::new();
        let mut kept_by_key: BTreeMap<(SeatId, ManaType), RulesInteger> = BTreeMap::new();
        let mut converted_from_key: BTreeMap<(SeatId, ManaType), (ManaType, RulesInteger)> =
            BTreeMap::new();
        self.mana.retain(|&key, amount| {
            let (player, kind) = key;
            if !in_scope(player) {
                return true;
            }
            if retained.contains(&key) {
                if amount.is_positive() {
                    kept_by_key.insert(key, amount.clone());
                    return true;
                }
                return false;
            }
            let keep_lots = retained_units.get(&key);
            if let Some(&target) = converted.get(&player) {
                if kind == target {
                    if amount.is_positive() {
                        kept_by_key.insert(key, amount.clone());
                        return true;
                    }
                    return false;
                }
                if let Some(count) = keep_lots {
                    let keep = count.clone().min(amount.clone());
                    let excess = amount.minus(&keep);
                    if excess.is_positive() {
                        let entry = converted_additions
                            .entry((player, target))
                            .or_insert_with(|| RulesInteger::from(0));
                        *entry = entry.plus(&excess);
                        converted_keys.insert(key, target);
                        converted_from_key.insert(key, (target, excess));
                    }
                    *amount = keep.clone();
                    if keep.is_positive() {
                        kept_by_key.insert(key, keep);
                        return true;
                    }
                    return false;
                }
                if amount.is_positive() {
                    let entry = converted_additions
                        .entry((player, target))
                        .or_insert_with(|| RulesInteger::from(0));
                    *entry = entry.plus(amount);
                    converted_keys.insert(key, target);
                    converted_from_key.insert(key, (target, amount.clone()));
                }
                return false;
            }
            if let Some(count) = keep_lots {
                let keep = count.clone().min(amount.clone());
                *amount = keep.clone();
                if keep.is_positive() {
                    kept_by_key.insert(key, keep);
                    return true;
                }
                return false;
            }
            false
        });
        for (key, added) in converted_additions {
            if added.is_positive() {
                let entry = self
                    .mana
                    .entry(key)
                    .or_insert_with(|| RulesInteger::from(0));
                *entry = entry.plus(&added);
            }
        }
        // Migrate / retain restricted mana strictly within the surviving kept and converted mana
        // budgets so lot-retained restricted mana keeps its restriction and never exceeds pool
        // counts for either the original color or the conversion target.
        let mut rem_converted = converted_from_key;
        let mut rem_kept = kept_by_key;
        let old_restricted = std::mem::take(&mut self.restricted_mana);
        for ((player, kind, restriction), amount) in old_restricted {
            if !amount.is_positive() {
                continue;
            }
            if !in_scope(player) {
                let entry = self
                    .restricted_mana
                    .entry((player, kind, restriction))
                    .or_insert_with(|| RulesInteger::from(0));
                *entry = entry.plus(&amount);
                continue;
            }
            let mut remaining = amount;
            if let Some((target, avail)) = rem_converted.get_mut(&(player, kind))
                && avail.is_positive()
            {
                let move_amt = remaining.clone().min(avail.clone());
                if move_amt.is_positive() {
                    *avail = avail.minus(&move_amt);
                    remaining = remaining.minus(&move_amt);
                    let entry = self
                        .restricted_mana
                        .entry((player, *target, restriction.clone()))
                        .or_insert_with(|| RulesInteger::from(0));
                    *entry = entry.plus(&move_amt);
                }
            }
            if remaining.is_positive()
                && let Some(avail) = rem_kept.get_mut(&(player, kind))
                && avail.is_positive()
            {
                let keep_amt = remaining.min(avail.clone());
                if keep_amt.is_positive() {
                    *avail = avail.minus(&keep_amt);
                    let entry = self
                        .restricted_mana
                        .entry((player, kind, restriction))
                        .or_insert_with(|| RulesInteger::from(0));
                    *entry = entry.plus(&keep_amt);
                }
            }
        }
        let old_half = std::mem::take(&mut self.floating_mana.half_mana);
        for ((player, kind), amount) in old_half {
            if !amount.is_positive() {
                continue;
            }
            if !in_scope(player) {
                self.floating_mana.half_mana.insert((player, kind), amount);
                continue;
            }
            let dest_kind = if retained.contains(&(player, kind)) {
                Some(kind)
            } else {
                converted.get(&player).copied()
            };
            if let Some(target) = dest_kind {
                let cur = self
                    .floating_mana
                    .half_mana
                    .get(&(player, target))
                    .cloned()
                    .unwrap_or_else(|| RulesInteger::from(0));
                let (whole, rem) = cur.plus(&amount).div_rem_euclid_two();
                if whole.is_positive() {
                    let mana_entry = self
                        .mana
                        .entry((player, target))
                        .or_insert_with(|| RulesInteger::from(0));
                    *mana_entry = mana_entry.plus(&whole);
                }
                if rem {
                    self.floating_mana
                        .half_mana
                        .insert((player, target), RulesInteger::from(1));
                } else {
                    self.floating_mana.half_mana.remove(&(player, target));
                }
            }
        }
        self.floating_mana.infinite_colorless.retain(|player| {
            !in_scope(*player)
                || retained.contains(&(*player, ManaType::Colourless))
                || converted.get(player) == Some(&ManaType::Colourless)
        });
        if !converted_keys.is_empty() {
            let old_traits = std::mem::take(&mut self.floating_mana.source_traits);
            for (key, counts) in old_traits {
                if let Some(&target) = converted_keys.get(&key) {
                    let kept_cap = self
                        .mana
                        .get(&key)
                        .cloned()
                        .unwrap_or_else(|| RulesInteger::from(0));
                    for (trait_kind, amount) in counts.counts {
                        let keep = amount.clone().min(kept_cap.clone());
                        if keep.is_positive() {
                            let kept_entry =
                                self.floating_mana.source_traits.entry(key).or_default();
                            let slot = kept_entry
                                .counts
                                .entry(trait_kind)
                                .or_insert_with(|| 0.into());
                            *slot = slot.plus(&keep);
                        }
                        let moved = amount.minus(&keep);
                        if moved.is_positive() {
                            let dest_entry = self
                                .floating_mana
                                .source_traits
                                .entry((key.0, target))
                                .or_default();
                            let slot = dest_entry
                                .counts
                                .entry(trait_kind)
                                .or_insert_with(|| 0.into());
                            *slot = slot.plus(&moved);
                        }
                    }
                    for (source_id, amount) in counts.source_objects {
                        let keep = amount.clone().min(kept_cap.clone());
                        if keep.is_positive() {
                            let kept_entry =
                                self.floating_mana.source_traits.entry(key).or_default();
                            let slot = kept_entry
                                .source_objects
                                .entry(source_id)
                                .or_insert_with(|| 0.into());
                            *slot = slot.plus(&keep);
                        }
                        let moved = amount.minus(&keep);
                        if moved.is_positive() {
                            let dest_entry = self
                                .floating_mana
                                .source_traits
                                .entry((key.0, target))
                                .or_default();
                            let slot = dest_entry
                                .source_objects
                                .entry(source_id)
                                .or_insert_with(|| 0.into());
                            *slot = slot.plus(&moved);
                        }
                    }
                } else {
                    let entry = self.floating_mana.source_traits.entry(key).or_default();
                    for (trait_kind, amount) in counts.counts {
                        if amount.is_positive() {
                            let slot = entry.counts.entry(trait_kind).or_insert_with(|| 0.into());
                            *slot = slot.plus(&amount);
                        }
                    }
                    for (source_id, amount) in counts.source_objects {
                        if amount.is_positive() {
                            let slot = entry
                                .source_objects
                                .entry(source_id)
                                .or_insert_with(|| 0.into());
                            *slot = slot.plus(&amount);
                        }
                    }
                }
            }
        }
        self.floating_mana.source_traits.retain(|key, counts| {
            let Some(remaining) = self.mana.get(key) else {
                return false;
            };
            counts.counts.retain(|_, val| {
                *val = val.clone().min(remaining.clone());
                val.is_positive()
            });
            counts.source_objects.retain(|_, val| {
                *val = val.clone().min(remaining.clone());
                val.is_positive()
            });
            !counts.is_empty()
        });
    }

    pub(super) fn record_mana_source_traits(
        &mut self,
        owner: SeatId,
        source_object: ObjectId,
        produced: &BTreeMap<ManaType, RulesInteger>,
        traits: &[crate::program::ManaSourceTrait],
    ) {
        for (&mana_type, amount) in produced.iter().filter(|(_, amount)| amount.is_positive()) {
            let entry = self
                .floating_mana
                .source_traits
                .entry((owner, mana_type))
                .or_default();
            for &trait_kind in traits {
                let slot = entry.counts.entry(trait_kind).or_insert_with(|| 0.into());
                *slot = slot.plus(amount);
            }
            let obj_slot = entry
                .source_objects
                .entry(source_object)
                .or_insert_with(|| 0.into());
            *obj_slot = obj_slot.plus(amount);
            // Attach production-time traits (including MulticolorProducer or an explicit empty
            // set) to any uninitialized mana lot just created for this source/type.
            for lot in self.floating_mana.lots.values_mut() {
                if lot.metadata.player == owner
                    && lot.metadata.source == source_object
                    && lot.metadata.mana_type == mana_type
                    && lot.source_traits.is_none()
                {
                    lot.source_traits = Some(traits.to_vec());
                }
            }
        }
    }

    fn appearance_has_source_trait(
        appearance: &SupportedAppearance,
        mana_type: ManaType,
        trait_kind: crate::program::ManaSourceTrait,
    ) -> bool {
        use crate::program::ManaSourceTrait;
        match trait_kind {
            ManaSourceTrait::Snow => appearance
                .current_supertypes
                .contains(&crate::program::Supertype::Snow),
            ManaSourceTrait::Legendary => appearance
                .current_supertypes
                .contains(&crate::program::Supertype::Legendary),
            ManaSourceTrait::Treasure => appearance
                .artifact_subtypes
                .contains(&crate::program::ArtifactSubtype::Treasure),
            ManaSourceTrait::Creature => appearance.types.contains(&CardType::Creature),
            ManaSourceTrait::Artifact => appearance.types.contains(&CardType::Artifact),
            ManaSourceTrait::Cave => appearance
                .land_subtypes
                .contains(&crate::land::LandType::Cave),
            ManaSourceTrait::Desert => appearance
                .land_subtypes
                .contains(&crate::land::LandType::Desert),
            ManaSourceTrait::BasicLand => {
                appearance.types.contains(&CardType::Land)
                    && appearance
                        .current_supertypes
                        .contains(&crate::program::Supertype::Basic)
            }
            ManaSourceTrait::ManaType(mt) => mana_type == mt,
            ManaSourceTrait::AbilitySource | ManaSourceTrait::MulticolorProducer => false,
        }
    }

    fn lot_has_source_trait(lot: &Lot, trait_kind: crate::program::ManaSourceTrait) -> bool {
        if let crate::program::ManaSourceTrait::ManaType(mt) = trait_kind {
            return lot.metadata.mana_type == mt;
        }
        match &lot.source_traits {
            Some(recorded) => recorded.contains(&trait_kind),
            None => {
                Self::appearance_has_source_trait(&lot.source, lot.metadata.mana_type, trait_kind)
            }
        }
    }

    #[allow(clippy::type_complexity)]
    pub(super) fn consume_mana_source_traits(
        &mut self,
        player: SeatId,
        spend: &[ManaSpend],
        spent_lots: &[(
            ManaType,
            Box<SupportedAppearance>,
            Option<Vec<crate::program::ManaSourceTrait>>,
            RulesInteger,
        )],
    ) -> (
        BTreeMap<crate::program::ManaSourceTrait, RulesInteger>,
        BTreeMap<ObjectId, RulesInteger>,
    ) {
        let mut consumed: BTreeMap<crate::program::ManaSourceTrait, RulesInteger> = BTreeMap::new();
        let mut consumed_objects: BTreeMap<ObjectId, RulesInteger> = BTreeMap::new();
        let mut lot_spent_by_type: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();

        // 1. Attribute mana spent from explicit/spilled lots strictly to each spent lot's own traits.
        for (mana_type, appearance, recorded_traits, lot_amt) in spent_lots {
            if !lot_amt.is_positive() {
                continue;
            }
            let acc_mt = lot_spent_by_type
                .entry(*mana_type)
                .or_insert_with(|| 0.into());
            *acc_mt = acc_mt.plus(lot_amt);
            if let Some(entry) = self
                .floating_mana
                .source_traits
                .get_mut(&(player, *mana_type))
            {
                for (&trait_kind, available) in entry.counts.iter_mut() {
                    let has_trait = match recorded_traits {
                        Some(recorded) => {
                            if let crate::program::ManaSourceTrait::ManaType(mt) = trait_kind {
                                *mana_type == mt
                            } else {
                                recorded.contains(&trait_kind)
                            }
                        }
                        None => {
                            Self::appearance_has_source_trait(appearance, *mana_type, trait_kind)
                        }
                    };
                    if has_trait {
                        let take = available.clone().min(lot_amt.clone());
                        if take.is_positive() {
                            *available = available.minus(&take);
                            let slot = consumed.entry(trait_kind).or_insert_with(|| 0.into());
                            *slot = slot.plus(&take);
                        }
                    }
                }
                entry.counts.retain(|_, v| v.is_positive());
                let src_id = appearance.object.id();
                if let Some(available) = entry.source_objects.get_mut(&src_id) {
                    let take = available.clone().min(lot_amt.clone());
                    if take.is_positive() {
                        *available = available.minus(&take);
                        let slot = consumed_objects.entry(src_id).or_insert_with(|| 0.into());
                        *slot = slot.plus(&take);
                    }
                }
                entry.source_objects.retain(|_, v| v.is_positive());
            }
        }

        // 2. For the remaining non-lot spend, only consume from trait/object counts NOT reserved
        //    by unspent lots still remaining in the player's mana pool.
        for unit in spend.iter().filter(|u| u.amount.is_positive()) {
            let lot_paid = lot_spent_by_type
                .get(&unit.mana_type)
                .cloned()
                .unwrap_or_else(|| 0.into());
            let non_lot_spend = unit.amount.minus(&lot_paid).max(0.into());
            if !non_lot_spend.is_positive() {
                continue;
            }
            let remaining_lots: Vec<&Lot> = self
                .floating_mana
                .lots
                .values()
                .filter(|l| l.metadata.player == player && l.metadata.mana_type == unit.mana_type)
                .collect();
            if let Some(entry) = self
                .floating_mana
                .source_traits
                .get_mut(&(player, unit.mana_type))
            {
                for (&trait_kind, available) in entry.counts.iter_mut() {
                    let reserved_by_lots = remaining_lots
                        .iter()
                        .filter(|lot| Self::lot_has_source_trait(lot, trait_kind))
                        .fold(RulesInteger::from(0), |acc, lot| {
                            acc.plus(&lot.metadata.remaining)
                        });
                    let non_lot_avail = available.minus(&reserved_by_lots).max(0.into());
                    let take = non_lot_avail.min(non_lot_spend.clone());
                    if take.is_positive() {
                        *available = available.minus(&take);
                        let slot = consumed.entry(trait_kind).or_insert_with(|| 0.into());
                        *slot = slot.plus(&take);
                    }
                }
                entry.counts.retain(|_, v| v.is_positive());
                for (&source_id, available) in entry.source_objects.iter_mut() {
                    let reserved_by_lots = remaining_lots
                        .iter()
                        .filter(|lot| lot.metadata.source == source_id)
                        .fold(RulesInteger::from(0), |acc, lot| {
                            acc.plus(&lot.metadata.remaining)
                        });
                    let non_lot_avail = available.minus(&reserved_by_lots).max(0.into());
                    let take = non_lot_avail.min(non_lot_spend.clone());
                    if take.is_positive() {
                        *available = available.minus(&take);
                        let slot = consumed_objects
                            .entry(source_id)
                            .or_insert_with(|| 0.into());
                        *slot = slot.plus(&take);
                    }
                }
                entry.source_objects.retain(|_, v| v.is_positive());
            }
        }
        self.floating_mana
            .source_traits
            .retain(|_, counts| !counts.is_empty());
        (consumed, consumed_objects)
    }

    /// Mana carrying additional effects. These units can pay any ordinary mana cost.
    pub fn floating_mana_lots(&self) -> impl Iterator<Item = (u64, &FloatingManaLot)> {
        self.floating_mana
            .lots
            .iter()
            .map(|(&id, lot)| (id, &lot.metadata))
    }

    pub(super) fn record_mana_lots(
        &mut self,
        source: SupportedAppearance,
        owner: SeatId,
        produced: &BTreeMap<ManaType, RulesInteger>,
        effect: ManaSpendEffect,
    ) -> Result<(), EffectError> {
        for (&mana_type, amount) in produced.iter().filter(|(_, amount)| amount.is_positive()) {
            let id = self
                .floating_mana
                .next_id
                .checked_add(1)
                .ok_or(EffectError::InconsistentProgram)?;
            self.floating_mana.next_id = id;
            self.floating_mana.lots.insert(
                id,
                Lot {
                    metadata: FloatingManaLot {
                        player: owner,
                        source: source.object.id(),
                        mana_type,
                        effect,
                        remaining: amount.clone(),
                    },
                    source: Box::new(source.clone()),
                    source_traits: None,
                },
            );
        }
        Ok(())
    }

    /// Validate that the exact mana payment (selected lots, auto-spilled lots, and remaining
    /// non-lot mana) satisfies every required [`ManaSourceTrait`] (CR 106.6, e.g. Myr Superion).
    pub(super) fn validate_spend_requires_traits(
        &self,
        player: SeatId,
        spend: &[ManaSpend],
        restricted: &[RestrictedManaSpend],
        preferences: Option<&BTreeMap<u64, RulesInteger>>,
        required_traits: &[crate::program::ManaSourceTrait],
    ) -> Result<(), EffectError> {
        let lot_has_trait = |lot: &Lot, trait_kind: crate::program::ManaSourceTrait| {
            Self::lot_has_source_trait(lot, trait_kind)
        };
        let empty_prefs = BTreeMap::new();
        let prefs = preferences.unwrap_or(&empty_prefs);
        for &trait_kind in required_traits {
            // 1. Every explicitly selected mana lot must itself carry `trait_kind`.
            for (&lot_id, count) in prefs {
                if !count.is_positive() {
                    continue;
                }
                let Some(lot) = self.floating_mana.lots.get(&lot_id) else {
                    return Err(EffectError::InvalidCastResource);
                };
                if lot.metadata.player != player
                    || lot.metadata.remaining < *count
                    || !lot_has_trait(lot, trait_kind)
                {
                    return Err(EffectError::InvalidCastResource);
                }
            }
            // 2. Simulate the exact lot selection performed by `spend_mana_lots` AFTER
            //    `debit_restricted_mana` releases `restricted_paid` into unrestricted mana,
            //    verifying both auto-spilled lots and the remaining non-lot spend carry `trait_kind`.
            for paid in spend.iter().filter(|u| u.amount.is_positive()) {
                let mut total_lots = RulesInteger::from(0);
                let mut trait_lots = RulesInteger::from(0);
                let mut explicit = RulesInteger::from(0);
                let mut matching_lots: Vec<(u64, &Lot)> = Vec::new();
                for (&id, lot) in &self.floating_mana.lots {
                    if lot.metadata.player == player && lot.metadata.mana_type == paid.mana_type {
                        total_lots = total_lots.plus(&lot.metadata.remaining);
                        if lot_has_trait(lot, trait_kind) {
                            trait_lots = trait_lots.plus(&lot.metadata.remaining);
                        }
                        if let Some(c) = prefs.get(&id) {
                            explicit = explicit.plus(c);
                        }
                        matching_lots.push((id, lot));
                    }
                }
                let restricted_paid = restricted
                    .iter()
                    .filter(|r| r.mana_type == paid.mana_type)
                    .fold(RulesInteger::from(0), |sum, r| sum.plus(&r.amount));
                if explicit.plus(&restricted_paid) > paid.amount {
                    return Err(EffectError::InvalidCastResource);
                }
                // Matches `spend_mana_lots`, which runs after `debit_restricted_mana` releases
                // `restricted_paid` from `self.restricted_mana`.
                let ordinary = self
                    .unrestricted_mana(player, paid.mana_type)
                    .plus(&restricted_paid)
                    .minus(&total_lots)
                    .max(0.into());
                let mut missing = paid.amount.minus(&explicit).minus(&ordinary).max(0.into());
                let mut spilled_lots = RulesInteger::from(0);
                for (id, lot) in matching_lots {
                    if !missing.is_positive() {
                        break;
                    }
                    let already = prefs.get(&id).cloned().unwrap_or_else(|| 0.into());
                    let avail = lot.metadata.remaining.minus(&already).max(0.into());
                    let take = missing.clone().min(avail);
                    if take.is_positive() {
                        if !lot_has_trait(lot, trait_kind) {
                            return Err(EffectError::InvalidCastResource);
                        }
                        spilled_lots = spilled_lots.plus(&take);
                        missing = missing.minus(&take);
                    }
                }
                let non_lot_spend = paid
                    .amount
                    .minus(&explicit)
                    .minus(&spilled_lots)
                    .max(0.into());
                let total_trait = self
                    .floating_mana
                    .source_traits
                    .get(&(player, paid.mana_type))
                    .and_then(|counts| counts.counts.get(&trait_kind))
                    .cloned()
                    .unwrap_or_else(|| 0.into());
                let non_lot_trait = total_trait.minus(&trait_lots).max(0.into());
                if non_lot_spend > non_lot_trait {
                    return Err(EffectError::InvalidCastResource);
                }
            }
        }
        Ok(())
    }

    /// First honor the payer's selections. Fill the remainder from ordinary units, then
    /// from eligible lots in production order. Restricted units have a separate allocation.
    pub(super) fn spend_mana_lots(
        &mut self,
        player: SeatId,
        spend: &[ManaSpend],
        restricted: &[RestrictedManaSpend],
        preferences: Option<&BTreeMap<u64, RulesInteger>>,
    ) -> Result<Vec<SpentManaLot>, EffectError> {
        let (spent, _) = self.spend_mana_lots_with_types(player, spend, restricted, preferences)?;
        Ok(spent)
    }

    #[allow(clippy::type_complexity)]
    pub(super) fn spend_mana_lots_with_types(
        &mut self,
        player: SeatId,
        spend: &[ManaSpend],
        restricted: &[RestrictedManaSpend],
        preferences: Option<&BTreeMap<u64, RulesInteger>>,
    ) -> Result<
        (
            Vec<SpentManaLot>,
            Vec<(
                ManaType,
                Box<SupportedAppearance>,
                Option<Vec<crate::program::ManaSourceTrait>>,
                RulesInteger,
            )>,
        ),
        EffectError,
    > {
        if self.floating_mana.lots.is_empty() && preferences.is_none_or(BTreeMap::is_empty) {
            return Ok((Vec::new(), Vec::new()));
        }
        let invalid = || EffectError::InvalidManaPayment(ManaPaymentError::WrongTotal);
        let mut selected = preferences.cloned().unwrap_or_default();
        for (&id, count) in &selected {
            if !count.is_positive()
                || self.floating_mana.lots.get(&id).is_none_or(|lot| {
                    lot.metadata.player != player
                        || lot.metadata.remaining < *count
                        || !spend.iter().any(|s| s.mana_type == lot.metadata.mana_type)
                })
            {
                return Err(invalid());
            }
        }
        for paid in spend {
            let lots = self.floating_mana.lots.iter().filter(|(_, lot)| {
                lot.metadata.player == player && lot.metadata.mana_type == paid.mana_type
            });
            let total = lots.clone().fold(RulesInteger::from(0), |sum, (_, lot)| {
                sum.plus(&lot.metadata.remaining)
            });
            let explicit = lots
                .clone()
                .filter_map(|(id, _)| selected.get(id))
                .fold(RulesInteger::from(0), |sum, n| sum.plus(n));
            let restricted_paid = restricted
                .iter()
                .filter(|r| r.mana_type == paid.mana_type)
                .fold(RulesInteger::from(0), |sum, r| sum.plus(&r.amount));
            if explicit.plus(&restricted_paid) > paid.amount {
                return Err(invalid());
            }
            // Restricted units for this payment were released from their restricted pool before this call.
            let ordinary = self.unrestricted_mana(player, paid.mana_type).minus(&total);
            let mut missing = paid.amount.minus(&explicit).minus(&ordinary);
            for (&id, lot) in lots {
                if !missing.is_positive() {
                    break;
                }
                let selected = selected.entry(id).or_insert_with(|| 0.into());
                let take = missing.clone().min(lot.metadata.remaining.minus(selected));
                *selected = selected.plus(&take);
                missing = missing.minus(&take);
            }
            if missing.is_positive() {
                return Err(invalid());
            }
        }
        let mut spent = Vec::new();
        let mut spent_with_types = Vec::new();
        for (id, count) in selected
            .into_iter()
            .filter(|(_, count)| count.is_positive())
        {
            let lot = self.floating_mana.lots.get_mut(&id).ok_or_else(invalid)?;
            lot.metadata.remaining = lot.metadata.remaining.minus(&count);
            spent.push((lot.metadata.effect, lot.source.clone(), count.clone()));
            spent_with_types.push((
                lot.metadata.mana_type,
                lot.source.clone(),
                lot.source_traits.clone(),
                count,
            ));
            if !lot.metadata.remaining.is_positive() {
                self.floating_mana.lots.remove(&id);
            }
        }
        Ok((spent, spent_with_types))
    }

    pub(super) fn mana_spend_effects(
        &mut self,
        entry: StackEntryId,
        payer: SeatId,
        view: &EvaluatedCharacteristics,
    ) -> Result<Vec<RulesOccurrence>, EffectError> {
        let Some(spent) = self.floating_mana.cast_spending.remove(&entry) else {
            return Ok(Vec::new());
        };
        let Some(StackKind::CardSpell(object)) = self
            .window
            .entries()
            .iter()
            .find(|e| e.id() == entry)
            .map(|e| e.kind())
        else {
            return Ok(Vec::new());
        };
        let object = *object;
        let spell = view.get(object).ok_or(EffectError::InconsistentProgram)?;
        let is_commander = self.window.cards().get(object).is_some_and(|card| {
            card.owner() == payer
                && card
                    .card_id()
                    .is_some_and(|id| self.commanders.contains_key(&id))
        });
        // CR 903.3e makes commanders discoverable even in hand and library. A face-down
        // card in exile has no characteristics. Phased-out permanents are absent from cards().iter().
        let shared = spell.is_creature()
            && self
                .window
                .cards()
                .iter()
                .filter(|card| {
                    card.owner() == payer
                        && card
                            .card_id()
                            .is_some_and(|id| self.commanders.contains_key(&id))
                        && (card.zone() != ObjectZone::Exile
                            || (self.face_down_exile_viewer(card.id()).is_none()
                                && self.foretold_on(card.id()).is_none()))
                })
                .filter_map(|card| view.get(card.id()))
                .any(|commander| {
                    !commander
                        .current_creature_subtypes
                        .is_disjoint(&spell.current_creature_subtypes)
                });
        let mut events = Vec::new();
        let excluded = BTreeSet::new();
        for (effect, source, count) in spent {
            let filter_matches = match effect {
                ManaSpendEffect::CantBeCountered(filter)
                | ManaSpendEffect::GrantKeyword { filter, .. }
                | ManaSpendEffect::GrantRiot(filter)
                | ManaSpendEffect::EntryPlusOneCounters { filter, .. }
                | ManaSpendEffect::EntryPlusOneAndHexproofUntilNextTurn(filter)
                | ManaSpendEffect::CastDraw { filter, .. }
                | ManaSpendEffect::CastGainLife { filter, .. }
                | ManaSpendEffect::CastScry { filter, .. }
                | ManaSpendEffect::CastCopySpell(filter)
                | ManaSpendEffect::ExileOnResolveLinked { filter, .. }
                | ManaSpendEffect::CastCreateCreatureToken { filter, .. } => self
                    .matches_object_filter(
                        filter,
                        spell,
                        payer,
                        Some(source.object.id()),
                        &excluded,
                        view,
                    ),
                _ => false,
            };
            match effect {
                ManaSpendEffect::CommanderEntryCounters if is_commander => {
                    let amount = self
                        .floating_mana
                        .commander_entries
                        .entry(object)
                        .or_insert_with(|| 0.into());
                    *amount = amount.plus(&count);
                }
                ManaSpendEffect::SharedCommanderTypeScry if shared => {
                    events.push(RulesOccurrence::CommanderTypeManaSpent {
                        source,
                        player: payer,
                        units: count,
                    });
                }
                ManaSpendEffect::CommanderCastCountScry if is_commander => {
                    events.push(RulesOccurrence::ManaSpendTriggered {
                        source,
                        player: payer,
                        body: Box::new(ExecutableBody::new(
                            crate::program::BodyTarget::None,
                            vec![crate::program::Instruction::MutatePlayer(Box::new(
                                crate::toolbox::MutatePlayerSpec::scry(
                                    crate::program::ResolvingPlayer::Controller,
                                    crate::program::ValueExpr::PlayerStat(
                                        crate::program::PlayerStatExpr::CommanderCastCount(
                                            crate::program::ResolvingPlayer::Controller,
                                        ),
                                    ),
                                ),
                            ))],
                        )),
                        stack_subject: None,
                        units: 1.into(),
                    });
                }
                ManaSpendEffect::CantBeCountered(_) if filter_matches => {
                    self.window.mark_protected_by_spent_mana(entry)?;
                }
                ManaSpendEffect::GrantKeyword {
                    keyword,
                    until_end_of_turn,
                    ..
                } if filter_matches => {
                    let duration = if until_end_of_turn {
                        ManaEntryKeywordDuration::UntilEndOfTurn
                    } else {
                        ManaEntryKeywordDuration::Permanent
                    };
                    self.floating_mana
                        .spell_entry_keywords
                        .entry(object)
                        .or_default()
                        .push((keyword, duration));
                }
                ManaSpendEffect::GrantRiot(_) if filter_matches => {
                    let entry_riot = self
                        .floating_mana
                        .spell_entry_riot
                        .entry(object)
                        .or_insert(0);
                    *entry_riot = entry_riot.saturating_add(1);
                }
                ManaSpendEffect::EntryPlusOneCounters { amount, .. } if filter_matches => {
                    // Each ManaLot represents one mana ability activation; apply once per lot
                    // even if a mana doubler increased the lot's unit count.
                    let added = RulesInteger::from(i64::from(amount));
                    let slot = self
                        .floating_mana
                        .spell_entry_plus_one
                        .entry(object)
                        .or_insert_with(|| 0.into());
                    *slot = slot.plus(&added);
                }
                ManaSpendEffect::EntryPlusOneAndHexproofUntilNextTurn(_) if filter_matches => {
                    let slot = self
                        .floating_mana
                        .spell_entry_plus_one
                        .entry(object)
                        .or_insert_with(|| 0.into());
                    *slot = slot.plus(&1.into());
                    self.floating_mana
                        .spell_entry_keywords
                        .entry(object)
                        .or_default()
                        .push((
                            KeywordAbility::Hexproof,
                            ManaEntryKeywordDuration::UntilControllerNextTurn,
                        ));
                }
                ManaSpendEffect::CastDraw { amount, .. } if filter_matches => {
                    events.push(RulesOccurrence::ManaSpendTriggered {
                        source,
                        player: payer,
                        body: Box::new(ExecutableBody::new(
                            crate::program::BodyTarget::None,
                            vec![crate::program::Instruction::DrawCards(Box::new(
                                crate::toolbox::DrawCardsSpec::simple(
                                    crate::toolbox::PlayerSelector::Resolving(
                                        crate::program::ResolvingPlayer::Controller,
                                    ),
                                    crate::program::ValueExpr::Literal(i64::from(amount).into()),
                                ),
                            ))],
                        )),
                        stack_subject: None,
                        units: 1.into(),
                    });
                }
                ManaSpendEffect::CastGainLife { amount, .. } if filter_matches => {
                    events.push(RulesOccurrence::ManaSpendTriggered {
                        source,
                        player: payer,
                        body: Box::new(ExecutableBody::new(
                            crate::program::BodyTarget::None,
                            vec![crate::program::Instruction::AdjustLife(Box::new(
                                crate::toolbox::AdjustLifeSpec::gain(
                                    crate::toolbox::PlayerSelector::Resolving(
                                        crate::program::ResolvingPlayer::Controller,
                                    ),
                                    crate::program::ValueExpr::Literal(i64::from(amount).into()),
                                ),
                            ))],
                        )),
                        stack_subject: None,
                        units: 1.into(),
                    });
                }
                ManaSpendEffect::CastScry { amount, .. } if filter_matches => {
                    events.push(RulesOccurrence::ManaSpendTriggered {
                        source,
                        player: payer,
                        body: Box::new(ExecutableBody::new(
                            crate::program::BodyTarget::None,
                            vec![crate::program::Instruction::MutatePlayer(Box::new(
                                crate::toolbox::MutatePlayerSpec::scry(
                                    crate::program::ResolvingPlayer::Controller,
                                    crate::program::ValueExpr::Literal(i64::from(amount).into()),
                                ),
                            ))],
                        )),
                        stack_subject: None,
                        units: 1.into(),
                    });
                }
                ManaSpendEffect::CastCopySpell(_) if filter_matches => {
                    events.push(RulesOccurrence::ManaSpendTriggered {
                        source,
                        player: payer,
                        body: Box::new(ExecutableBody::new(
                            crate::program::BodyTarget::None,
                            vec![crate::program::Instruction::StackOp(Box::new(
                                crate::toolbox::StackOpSpec {
                                    target: crate::toolbox::StackTargetSelector::CopyTarget(
                                        crate::program::StackCopyTarget::TriggeringSpell,
                                    ),
                                    op: crate::toolbox::StackOpKind::Copy {
                                        count: crate::program::ValueExpr::Literal(1.into()),
                                        may_choose_new_targets: true,
                                        interactive_retarget: true,
                                        ability_mode: false,
                                        copy_controller: None,
                                        exceptions: None,
                                        forced_target: None,
                                        forced_target_player: None,
                                    },
                                },
                            ))],
                        )),
                        stack_subject: Some(entry),
                        units: 1.into(),
                    });
                }
                ManaSpendEffect::ExileOnResolveLinked { optional, .. } if filter_matches => {
                    if let Some(StackPayload::Instructions(payload)) = self.payloads.get_mut(&entry)
                    {
                        if optional {
                            payload.exile_on_resolve_optional = Some(false);
                        } else {
                            payload.exile_on_resolve = true;
                        }
                        payload.exile_on_resolve_link = Some(source.object.id());
                    }
                }
                ManaSpendEffect::CastCreateCreatureToken { token, .. } if filter_matches => {
                    let mut subtype_set = std::collections::BTreeSet::from([token.creature_type]);
                    let mut ordered_subtypes =
                        vec![crate::token::TokenSubtype::Creature(token.creature_type)];
                    if let Some(second) = token.second_creature_type
                        && subtype_set.insert(second)
                    {
                        ordered_subtypes.push(crate::token::TokenSubtype::Creature(second));
                    }
                    let mut program = crate::program::Program::creature(
                        None,
                        i64::from(token.power).into(),
                        i64::from(token.toughness).into(),
                        subtype_set,
                    );
                    let colors = token.decoded_colors();
                    if !colors.is_empty() {
                        program.effect_defined_colors = Some(colors);
                    }
                    if let Some(kw) = token.keyword {
                        program = program.with_printed_keywords([kw]);
                    }
                    let definition = crate::token::TokenDefinition::new(
                        program,
                        crate::token::TokenName::Default { ordered_subtypes },
                        &self.creature_vocabulary,
                    )
                    .map_err(|_| EffectError::InconsistentProgram)?;
                    let creation = crate::token::TokenCreation {
                        enters_tapped: token.enters_tapped,
                        definition,
                        amount: crate::program::ValueExpr::Literal(i64::from(token.count).into()),
                        base_size: None,
                        recipients: crate::token::TokenRecipients::Controller,
                        attacking_defender: None,
                    };
                    events.push(RulesOccurrence::ManaSpendTriggered {
                        source,
                        player: payer,
                        body: Box::new(ExecutableBody::new(
                            crate::program::BodyTarget::None,
                            vec![crate::program::Instruction::CreateTokens {
                                creations: vec![creation],
                            }],
                        )),
                        stack_subject: None,
                        units: 1.into(),
                    });
                }
                _ => {}
            }
        }
        Ok(events)
    }

    pub(super) fn take_commander_mana_entry_counters(
        &mut self,
        spell: ObjectId,
        card: CardId,
    ) -> RulesInteger {
        self.floating_mana
            .commander_entries
            .remove(&spell)
            .and_then(|mana| {
                self.commanders
                    .get(&card)
                    .map(|commander| mana.times(commander.command_zone_casts()))
            })
            .unwrap_or_else(|| 0.into())
    }
    pub(super) fn forget_departed_commander_mana(&mut self, spell: ObjectId) {
        self.floating_mana.commander_entries.remove(&spell);
        self.floating_mana.spell_entry_plus_one.remove(&spell);
        self.floating_mana.spell_entry_keywords.remove(&spell);
        self.floating_mana.spell_entry_riot.remove(&spell);
    }
}
