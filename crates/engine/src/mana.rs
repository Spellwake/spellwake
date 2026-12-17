//! Exact unrestricted payment and authored tap-mana definitions.
//! EffectWindow owns production, pools and resolution-time mana permission.
//! Casting costs include independent choices for colored hybrid and Phyrexian symbols.
use crate::{
    characteristics::PermanentSelector, object_identity::ObjectId, priority::SeatId,
    stack_window::StackEntryId,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary};
use std::collections::{BTreeMap, BTreeSet};

/// Colorless is a sixth mana type, not a sixth color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ManaType {
    White,
    Blue,
    Black,
    Red,
    Green,
    Colourless,
}
impl ManaType {
    pub const ALL: [Self; 6] = [
        Self::White,
        Self::Blue,
        Self::Black,
        Self::Red,
        Self::Green,
        Self::Colourless,
    ];

    /// Corresponding MTG color for colored mana types, or `None` for colorless.
    #[must_use]
    pub const fn color(self) -> Option<crate::characteristics::Color> {
        match self {
            Self::White => Some(crate::characteristics::Color::White),
            Self::Blue => Some(crate::characteristics::Color::Blue),
            Self::Black => Some(crate::characteristics::Color::Black),
            Self::Red => Some(crate::characteristics::Color::Red),
            Self::Green => Some(crate::characteristics::Color::Green),
            Self::Colourless => None,
        }
    }
}

/// An object selected to pay a printed casting cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CastResource {
    /// Reveal a physical colorless creature card from the caster’s hand.
    RevealColorlessCreature(crate::object_identity::ObjectId),
    /// Exile a card of the required color from hand as part of an alternative price.
    ExileHandForAlternative(ObjectId),
    /// Tap one permanent toward the alternative price.
    TapForAlternative(crate::object_identity::ObjectId),
    /// Tap a white creature to pay flashback.
    TapForFlashback(crate::object_identity::ObjectId),
    /// A creature tapped for the spell's printed additional cost.
    TapCreatureForSpell(crate::object_identity::ObjectId),
    /// Return a tapped controlled creature to its owner’s hand for web-slinging.
    WebSlinging(crate::object_identity::ObjectId),
    /// Tap a controlled creature for one generic mana or a mana of its color.
    Convoke {
        creature: crate::object_identity::ObjectId,
        color: Option<crate::characteristics::Color>,
    },
    /// Tap an untapped controlled artifact for one generic mana.
    Improvise(crate::object_identity::ObjectId),
    /// Exile another card from the caster's graveyard for one generic mana.
    Delve(crate::object_identity::ObjectId),
    ExileCreatureForReduction(crate::object_identity::ObjectId),
    /// Exile a creature card to pay a mandatory additional casting cost.
    ExileGraveyardCreatureForSpell(ObjectId),
    /// One card exiled from the casting player's graveyard toward the chosen X.
    ExileGraveyardCardForSpell(ObjectId),
    /// Exile another graveyard card as part of the printed escape cost.
    Escape(crate::object_identity::ObjectId),
    /// Sacrifice one controlled artifact, enchantment, or token to bargain.
    Bargain(crate::object_identity::ObjectId),
    /// Return this exact unblocked attacker to its owner to pay a sneak cost.
    Sneak(crate::object_identity::ObjectId),
    /// Qualifying permanent sacrificed for the emerge alternative cost.
    Emerge(crate::object_identity::ObjectId),
    /// Qualifying permanent sacrificed for an offering alternative cost (CR 702.48a).
    Offering(crate::object_identity::ObjectId),
    /// Qualifying creature sacrificed for a casualty additional cost (CR 702.153a).
    Casualty(crate::object_identity::ObjectId),
    /// Discard a land from hand to cast a spell with retrace from the graveyard.
    Retrace(crate::object_identity::ObjectId),
    /// Discard a card from hand to cast a spell with jump-start from the graveyard.
    JumpStart(crate::object_identity::ObjectId),
    /// A controlled creature sacrificed as part of a nonmana flashback cost.
    FlashbackSacrifice(crate::object_identity::ObjectId),
    /// A card discarded to satisfy the printed mandatory additional cost.
    DiscardForSpell(crate::object_identity::ObjectId),
    /// Creature sacrificed as a mandatory additional cost to cast the spell.
    SacrificeForSpell(crate::object_identity::ObjectId),
    /// Object selected to satisfy a composable `Program::extra_cast_costs` requirement.
    ExtraCost(crate::object_identity::ObjectId),
    /// Remove `count` counters of the spell's `CastReduction::RemoveCounters` kind from
    /// `permanent` to reduce the spell's generic casting cost (CR 601.2f / 601.2h).
    RemoveCounterForReduction {
        permanent: crate::object_identity::ObjectId,
        count: u32,
    },
}
impl CastResource {
    /// Exact incarnation selected to pay this cost.
    pub fn object(self) -> crate::object_identity::ObjectId {
        match self {
            Self::Convoke { creature, .. } => creature,
            Self::RemoveCounterForReduction { permanent, .. } => permanent,
            Self::ExileHandForAlternative(id)
            | Self::RevealColorlessCreature(id)
            | Self::TapForFlashback(id)
            | Self::TapCreatureForSpell(id)
            | Self::TapForAlternative(id)
            | Self::Improvise(id)
            | Self::ExileCreatureForReduction(id)
            | Self::ExileGraveyardCreatureForSpell(id)
            | Self::ExileGraveyardCardForSpell(id)
            | Self::Delve(id)
            | Self::Escape(id)
            | Self::WebSlinging(id)
            | Self::Emerge(id)
            | Self::Offering(id)
            | Self::Casualty(id)
            | Self::Sneak(id)
            | Self::Bargain(id)
            | Self::Retrace(id)
            | Self::JumpStart(id)
            | Self::ExtraCost(id) => id,
            Self::SacrificeForSpell(id)
            | Self::DiscardForSpell(id)
            | Self::FlashbackSacrifice(id) => id,
        }
    }
}
/// One chosen occurrence of a zero-based printed spell mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastMode {
    /// Ordered selections for a multi-target clause in this mode.
    pub targets: Vec<crate::targets::TargetRef>,
    pub mode: u8,
    pub target: Option<crate::targets::TargetRef>,
}

/// The alternate way(s) to pay a colored hybrid, twobrid, Phyrexian, or 3-way Phyrexian-hybrid symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HybridAlternative {
    Mana(ManaType),
    TwoLife,
    TwoGeneric,
    /// Three-way Phyrexian hybrid (`{A/B/P}`): `Second` pays `ManaType`, `Third` pays 2 life.
    ManaOrTwoLife(ManaType),
}

/// A printed symbol whose first color is included in the base mana cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HybridSymbol {
    pub first: ManaType,
    pub alternative: HybridAlternative,
}

/// The side of a printed hybrid or Phyrexian symbol selected at announcement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HybridSide {
    First,
    Second,
    Third,
}

/// One card revealed from hand for splice. List order is the chosen resolution order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpliceChoice {
    pub card: ObjectId,
    pub target: Option<crate::targets::TargetRef>,
    /// Additional targets for spliced spells with a multi-target permanent clause.
    pub extra_targets: Vec<crate::targets::TargetRef>,
}

/// Mana allocation and the ordered object payments chosen during casting.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CastingPayment {
    pub splice: Vec<SpliceChoice>,
    /// In printed symbol order. Omission selects the first side of each symbol.
    pub hybrid_choices: Vec<HybridSide>,
    /// One announced target for each fixed target clause, in printed order.
    pub fixed_targets: Vec<crate::targets::TargetRef>,
    /// The value announced for a printed {X} cost. Omission selects zero.
    pub chosen_x: Option<RulesInteger>,
    /// Explicit choices of printed modes and their independent targets at announcement.
    pub modes: Vec<CastMode>,
    /// Ordered choices for a single printed multiple-permanent target clause.
    pub permanent_targets: Vec<crate::targets::TargetRef>,
    /// Per-slot target choices for a `BodyTarget::MultiTarget` spell, in expanded clause order.
    pub slot_targets: Vec<Vec<crate::targets::TargetRef>>,
    /// Positive shares in the order of the selected targets for a divided effect.
    pub target_division: Vec<u16>,
    /// Source whose graveyard-cast permission is used when several are available.
    pub graveyard_permission: Option<crate::object_identity::ObjectId>,
    /// Which unused nonland type this cast consumes from its granting effect.
    pub exile_cast_type: Option<crate::program::CardType>,
    /// Battlefield source supplying the chosen alternative price.
    pub alternative_cost_source: Option<crate::object_identity::ObjectId>,
    /// Select this spell’s printed conditional alternative mana cost.
    pub use_alternative: bool,
    /// Choose the granted mana-cost flashback price when a printed one also exists.
    pub use_granted_flashback: bool,
    /// Cast using the printed Adventure characteristics.
    pub adventure: bool,
    /// Select a printed split half. An omitted selection on a split card casts its left half.
    pub split_half: Option<crate::program::SplitHalf>,
    /// Cast both halves of a split card with fuse from hand (CR 702.102).
    pub fused: bool,
    /// Cast the reverse face from your graveyard for its disturb cost.
    pub disturb: bool,
    /// Cast the back face of a modal double-faced card (CR 712.11).
    pub modal_back: bool,
    /// Cast a prototype card using its prototyped characteristics (CR 702.160).
    pub prototype: bool,
    /// Cast a copy of a prepared battlefield permanent's spell face, unpreparing it.
    pub prepare: bool,
    /// Additional cost index and the positive number of times it is paid.
    pub additional: BTreeMap<usize, RulesInteger>,
    /// Pay a granted Sticker Kicker additional cost while casting this spell (e.g. Wicker Picker).
    pub sticker_kicker: bool,
    pub mana: Option<ManaPayment>,
    /// Explicit part of the color allocation paid with restricted mana.
    pub restricted_mana: Vec<RestrictedManaSpend>,
    pub objects: Vec<CastResource>,
    /// Creature type chosen as an additional cast cost (e.g. Celestial Reunion).
    pub chosen_creature_type: Option<spellwake_contracts::creature_types::CreatureTypeId>,
    /// Optional additional generic mana paid for battlefield static abilities that grant
    /// entering counters per mana paid (keyed by the granting permanent's `ObjectId`,
    /// e.g. Chorus of the Conclave).
    pub static_optional_mana: BTreeMap<crate::object_identity::ObjectId, RulesInteger>,
    /// Battlefield sources whose optional pay-life additional cast cost (e.g. Defiler cycle)
    /// the caster explicitly elects to pay even if the paired colored reduction reduces 0 mana
    /// (CR 118.7c / 612.2).
    pub static_optional_life: BTreeSet<crate::object_identity::ObjectId>,
    /// CR 702.132 Assist: another player chosen to pay some or all of this spell's generic mana cost.
    pub assist_player: Option<crate::priority::SeatId>,
    /// CR 702.132 Assist: mana spent by `assist_player` toward this spell's generic mana cost.
    pub assist_mana: Option<ManaPayment>,
    /// CR 702.174 Gift: opponent chosen to receive the promised gift when casting this spell.
    pub gift_recipient: Option<crate::priority::SeatId>,
    /// CR 601.2f-g: Lock in total cost and pause before payment (CR 601.2h) to open the
    /// CR 601.2g mana-ability window (`CastRecovery`), allowing mana abilities to resolve
    /// without recalculating the locked cost or running SBAs until payment completes.
    pub open_mana_window: bool,
}

/// An explicit cost; a zero cost is distinct from an absent, unpayable cost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManaCost {
    pub generic: RulesInteger,
    pub required: BTreeMap<ManaType, RulesInteger>,
}
impl ManaCost {
    /// Reduce this mana cost by another mana cost (CR 702.48a / CR 118.7b):
    /// matching colored or colorless symbols are reduced first, and any excess
    /// plus generic mana reduces generic mana down to zero.
    pub(crate) fn reduce_by_mana_cost(&mut self, reduction: &Self) {
        let mut generic_reduction = reduction.generic.clone();
        for (mana_type, amount) in &reduction.required {
            if !amount.is_positive() {
                continue;
            }
            if let Some(existing) = self.required.get_mut(mana_type) {
                if &*existing >= amount {
                    *existing = existing.minus(amount);
                    if !existing.is_positive() {
                        self.required.remove(mana_type);
                    }
                } else {
                    let leftover = amount.minus(existing);
                    self.required.remove(mana_type);
                    generic_reduction = generic_reduction.plus(&leftover);
                }
            } else {
                generic_reduction = generic_reduction.plus(amount);
            }
        }
        if generic_reduction.is_positive() {
            self.generic = self.generic.minus(&generic_reduction).max(0.into());
        }
    }

    /// Materialize the announced price before applying additional costs and reductions.
    /// Returns the life required by the selected Phyrexian symbols.
    pub(crate) fn choose_hybrid(
        &mut self,
        symbols: &[HybridSymbol],
        choices: &[HybridSide],
    ) -> Option<RulesInteger> {
        if !choices.is_empty() && choices.len() != symbols.len() {
            return None;
        }
        let mut life = RulesInteger::from(0);
        for (index, symbol) in symbols.iter().enumerate() {
            let side = choices.get(index).copied().unwrap_or(HybridSide::First);
            if side == HybridSide::First {
                continue;
            }
            if side == HybridSide::Third
                && !matches!(symbol.alternative, HybridAlternative::ManaOrTwoLife(_))
            {
                return None;
            }
            let first = self.required.get_mut(&symbol.first)?;
            if !first.is_positive() {
                return None;
            }
            *first = first.minus(&1.into());
            if !first.is_positive() {
                self.required.remove(&symbol.first);
            }
            match (symbol.alternative, side) {
                (
                    HybridAlternative::Mana(color) | HybridAlternative::ManaOrTwoLife(color),
                    HybridSide::Second,
                ) => {
                    let amount = self.required.entry(color).or_insert_with(|| 0.into());
                    *amount = amount.plus(&1.into());
                }
                (HybridAlternative::TwoLife, HybridSide::Second)
                | (HybridAlternative::ManaOrTwoLife(_), HybridSide::Third) => {
                    life = life.plus(&2.into());
                }
                (HybridAlternative::TwoGeneric, HybridSide::Second) => {
                    self.generic = self.generic.plus(&2.into());
                }
                _ => return None,
            }
        }
        Some(life)
    }

    /// Count each distinct payment once when an ability asks for a chosen card's mana cost.
    pub(crate) fn hybrid_prices(&self, symbols: &[HybridSymbol]) -> Vec<(Self, RulesInteger)> {
        let mut prices = std::collections::BTreeSet::from([(
            RulesInteger::from(0),
            self.generic.clone(),
            self.required.clone(),
        )]);
        for symbol in symbols {
            let sides: &[HybridSide] = match symbol.alternative {
                HybridAlternative::ManaOrTwoLife(_) => &[HybridSide::Second, HybridSide::Third],
                _ => &[HybridSide::Second],
            };
            let alternatives = prices
                .iter()
                .flat_map(|(life, generic, required)| {
                    sides.iter().filter_map(|&side| {
                        let mut cost = Self {
                            generic: generic.clone(),
                            required: required.clone(),
                        };
                        let additional_life =
                            cost.choose_hybrid(std::slice::from_ref(symbol), &[side])?;
                        Some((life.plus(&additional_life), cost.generic, cost.required))
                    })
                })
                .collect::<Vec<_>>();
            prices.extend(alternatives);
        }
        prices
            .into_iter()
            .map(|(life, generic, required)| (Self { generic, required }, life))
            .collect()
    }

    pub fn one(mana_type: ManaType) -> Self {
        Self::specific(mana_type, 1.into())
    }
    pub fn specific(mana_type: ManaType, amount: RulesInteger) -> Self {
        Self {
            generic: 0.into(),
            required: BTreeMap::from([(mana_type, amount)]),
        }
    }
    pub fn generic(amount: RulesInteger) -> Self {
        Self {
            generic: amount,
            required: BTreeMap::new(),
        }
    }
    pub fn free() -> Self {
        Self::generic(0.into())
    }
    pub fn total(&self) -> RulesInteger {
        self.required
            .values()
            .fold(self.generic.clone(), |sum, amount| sum.plus(amount))
    }
    pub(crate) fn valid(&self) -> bool {
        self.generic >= 0.into() && self.required.values().all(|amount| *amount >= 0.into())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FloatingMana {
    pub player: SeatId,
    pub mana_type: ManaType,
    pub amount: RulesInteger,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManaSpend {
    pub mana_type: ManaType,
    pub amount: RulesInteger,
}
/// Provenance and payment summary recorded when a spell is cast (CR 601.2h, 400.7a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastManaSummary {
    pub total_mana: RulesInteger,
    pub colors_spent: BTreeSet<crate::characteristics::Color>,
    pub mana_by_type: BTreeMap<ManaType, RulesInteger>,
    pub mana_by_source_trait: BTreeMap<crate::program::ManaSourceTrait, RulesInteger>,
    pub mana_by_source_object: BTreeMap<ObjectId, RulesInteger>,
    pub cast_from_exile: bool,
    pub cast_with_madness: bool,
    pub cast_with_escape: bool,
    pub cast_with_flash_extra_cost: bool,
    pub cast_from_graveyard: bool,
    pub cast_from_outside_hand: bool,
    pub cast_during_own_main: bool,
    pub bargained: bool,
    pub gift_promised: bool,
    pub gift_recipient: Option<crate::priority::SeatId>,
    pub cleaved: bool,
    pub evidence_collected: bool,
    pub paid_alternative: bool,
    /// Whether an optional additional cost (kicker, bargain, buyback, entwine, etc.) was paid when casting.
    pub additional_cost_paid: bool,
    pub squad_count: u8,
    /// Indices of printed kicker costs that were paid at least once when casting this spell.
    pub kicker_indices_paid: BTreeSet<usize>,
    /// Value of X chosen when casting this spell, carried to ETB triggers (CR 107.3m).
    pub chosen_x: Option<RulesInteger>,
    /// Additional entering counters granted by static optional variable-mana costs paid while
    /// casting this spell (e.g. Chorus of the Conclave).
    pub static_entering_counters: Vec<(crate::effects::CounterKind, RulesInteger)>,
    /// LKI snapshot of an object returned to hand as part of paying this spell's cast cost
    /// (e.g. Web-slinging, Sneak, or BouncePermanent additional/alternative costs).
    pub returned_cost_lki: Option<Box<crate::toolbox::ObjectSnapshot>>,
}
impl Default for CastManaSummary {
    fn default() -> Self {
        Self {
            total_mana: 0.into(),
            colors_spent: BTreeSet::new(),
            mana_by_type: BTreeMap::new(),
            mana_by_source_trait: BTreeMap::new(),
            mana_by_source_object: BTreeMap::new(),
            cast_from_exile: false,
            cast_with_madness: false,
            cast_with_escape: false,
            cast_with_flash_extra_cost: false,
            cast_from_graveyard: false,
            cast_from_outside_hand: false,
            cast_during_own_main: false,
            bargained: false,
            gift_promised: false,
            gift_recipient: None,
            cleaved: false,
            evidence_collected: false,
            paid_alternative: false,
            additional_cost_paid: false,
            squad_count: 0,
            kicker_indices_paid: BTreeSet::new(),
            chosen_x: None,
            static_entering_counters: Vec::new(),
            returned_cost_lki: None,
        }
    }
}
impl CastManaSummary {
    pub fn mana_spent_from(&self, trait_kind: crate::program::ManaSourceTrait) -> RulesInteger {
        if let crate::program::ManaSourceTrait::ManaType(mt) = trait_kind {
            return self
                .mana_by_type
                .get(&mt)
                .cloned()
                .unwrap_or_else(|| 0.into());
        }
        self.mana_by_source_trait
            .get(&trait_kind)
            .cloned()
            .unwrap_or_else(|| 0.into())
    }

    pub fn mana_spent_from_for_source(
        &self,
        trait_kind: crate::program::ManaSourceTrait,
        ability_source: Option<ObjectId>,
    ) -> RulesInteger {
        if trait_kind == crate::program::ManaSourceTrait::AbilitySource {
            ability_source
                .and_then(|id| self.mana_by_source_object.get(&id))
                .cloned()
                .unwrap_or_else(|| 0.into())
        } else {
            self.mana_spent_from(trait_kind)
        }
    }

    pub(crate) fn record_spend(
        &mut self,
        spend: &[ManaSpend],
        source_traits: BTreeMap<crate::program::ManaSourceTrait, RulesInteger>,
        source_objects: BTreeMap<ObjectId, RulesInteger>,
    ) {
        for unit in spend {
            if !unit.amount.is_positive() {
                continue;
            }
            self.total_mana = self.total_mana.plus(&unit.amount);
            let slot = self
                .mana_by_type
                .entry(unit.mana_type)
                .or_insert_with(|| 0.into());
            *slot = slot.plus(&unit.amount);
            if let Some(color) = match unit.mana_type {
                ManaType::White => Some(crate::characteristics::Color::White),
                ManaType::Blue => Some(crate::characteristics::Color::Blue),
                ManaType::Black => Some(crate::characteristics::Color::Black),
                ManaType::Red => Some(crate::characteristics::Color::Red),
                ManaType::Green => Some(crate::characteristics::Color::Green),
                ManaType::Colourless => None,
            } {
                self.colors_spent.insert(color);
            }
        }
        for (trait_kind, amount) in source_traits {
            if amount.is_positive() {
                let slot = self
                    .mana_by_source_trait
                    .entry(trait_kind)
                    .or_insert_with(|| 0.into());
                *slot = slot.plus(&amount);
            }
        }
        for (source_id, amount) in source_objects {
            if amount.is_positive() {
                let slot = self
                    .mana_by_source_object
                    .entry(source_id)
                    .or_insert_with(|| 0.into());
                *slot = slot.plus(&amount);
            }
        }
    }

    /// Returns true if some subset (or all) of the mana recorded in `self.mana_by_type` (using at
    /// most `max_total` total mana, e.g. the mana spent on `{X}`) can pay `cost` with its printed
    /// `hybrid` alternatives and `snow_mana_count` snow mana symbols (`{S}`). Any `{X}` in the
    /// target card's mana cost is treated as 0 (CR 107.3b).
    #[must_use]
    pub fn can_pay_mana_cost(
        &self,
        cost: &ManaCost,
        hybrid: &[HybridSymbol],
        snow_mana_count: u8,
        max_total: &RulesInteger,
    ) -> bool {
        fn solve_hybrids(
            remaining: &mut BTreeMap<ManaType, RulesInteger>,
            hybrid: &[HybridSymbol],
            extra_generic: RulesInteger,
            base_generic: &RulesInteger,
            spent_so_far: RulesInteger,
            max_total: &RulesInteger,
        ) -> bool {
            let Some((first, rest)) = hybrid.split_first() else {
                let total_generic = base_generic.plus(&extra_generic);
                let total_needed = spent_so_far.plus(&total_generic);
                if &total_needed > max_total {
                    return false;
                }
                let mut avail = RulesInteger::from(0);
                for v in remaining.values() {
                    avail = avail.plus(v);
                }
                return avail >= total_generic;
            };
            let one = RulesInteger::from(1);
            // Option 1: pay first mana type.
            if remaining.get(&first.first).is_some_and(|v| v >= &one) {
                let slot = remaining.entry(first.first).or_insert_with(|| 0.into());
                *slot = slot.minus(&one);
                let ok = solve_hybrids(
                    remaining,
                    rest,
                    extra_generic.clone(),
                    base_generic,
                    spent_so_far.plus(&one),
                    max_total,
                );
                let slot = remaining.entry(first.first).or_insert_with(|| 0.into());
                *slot = slot.plus(&one);
                if ok {
                    return true;
                }
            }
            // Option 2: alternative mana payment (life is not mana).
            match first.alternative {
                HybridAlternative::Mana(alt) | HybridAlternative::ManaOrTwoLife(alt) => {
                    if remaining.get(&alt).is_some_and(|v| v >= &one) {
                        let slot = remaining.entry(alt).or_insert_with(|| 0.into());
                        *slot = slot.minus(&one);
                        let ok = solve_hybrids(
                            remaining,
                            rest,
                            extra_generic,
                            base_generic,
                            spent_so_far.plus(&one),
                            max_total,
                        );
                        let slot = remaining.entry(alt).or_insert_with(|| 0.into());
                        *slot = slot.plus(&one);
                        if ok {
                            return true;
                        }
                    }
                }
                HybridAlternative::TwoGeneric => {
                    if solve_hybrids(
                        remaining,
                        rest,
                        extra_generic.plus(&2.into()),
                        base_generic,
                        spent_so_far,
                        max_total,
                    ) {
                        return true;
                    }
                }
                HybridAlternative::TwoLife => {}
            }
            false
        }

        let snow_needed = RulesInteger::from(i64::from(snow_mana_count));
        if snow_mana_count > 0
            && self.mana_spent_from(crate::program::ManaSourceTrait::Snow) < snow_needed
        {
            return false;
        }
        // Subtract hybrid `first` symbols from `cost.required` so they are not double-counted
        // (HybridSymbol::first is already included in `cost.required`).
        let mut fixed_required = cost.required.clone();
        let one = RulesInteger::from(1);
        for h in hybrid {
            if let Some(slot) = fixed_required.get_mut(&h.first) {
                *slot = slot.minus(&one).max(0.into());
                if !slot.is_positive() {
                    fixed_required.remove(&h.first);
                }
            }
        }
        let mut remaining = self.mana_by_type.clone();
        let mut fixed_spent = RulesInteger::from(0);
        for (&mana_type, needed) in &fixed_required {
            if !needed.is_positive() {
                continue;
            }
            let Some(avail) = remaining.get_mut(&mana_type) else {
                return false;
            };
            if &*avail < needed {
                return false;
            }
            *avail = avail.minus(needed);
            fixed_spent = fixed_spent.plus(needed);
        }
        let base_generic = cost.generic.plus(&snow_needed);
        solve_hybrids(
            &mut remaining,
            hybrid,
            0.into(),
            &base_generic,
            fixed_spent,
            max_total,
        )
    }
}

/// Color predicate inside a generalized [`SpellManaClause`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SpellColorRule {
    Colorless,
    Colored,
    ExactColor(crate::characteristics::Color),
    MonocoloredOf(crate::characteristics::Color),
    Multicolored,
    ExactColorCount(u8),
}

/// Casting-mode or origin predicate inside a generalized [`SpellManaClause`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SpellCastMode {
    FaceDown,
    Kicked,
    Disturb,
    FromGraveyard,
    FromExile,
    NotFromHand,
    NotOwned,
    SecondSpellThisTurn,
}

/// Keyword predicate supported by generalized mana spending restrictions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ManaSpellKeyword {
    Devoid,
    Freerunning,
    Foretell,
    Flashback,
    Disturb,
}

/// One conjunctive spell-matching clause inside a [`ManaSpendPredicate`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct SpellManaClause {
    pub card_type: Option<crate::program::CardType>,
    pub exclude_card_type: Option<crate::program::CardType>,
    pub supertype: Option<crate::program::Supertype>,
    pub creature_type: Option<spellwake_contracts::creature_types::CreatureTypeId>,
    pub exclude_creature_type: Option<spellwake_contracts::creature_types::CreatureTypeId>,
    pub artifact_subtype: Option<crate::program::ArtifactSubtype>,
    pub enchantment_subtype: Option<crate::program::EnchantmentSubtype>,
    pub is_aura: bool,
    pub spell_subtype: Option<crate::program::SpellSubtype>,
    pub planeswalker_subtype: Option<crate::program::PlaneswalkerSubtype>,
    pub color_rule: Option<SpellColorRule>,
    pub keyword: Option<ManaSpellKeyword>,
    pub cast_mode: Option<SpellCastMode>,
    pub no_abilities: bool,
    pub min_mana_value: Option<u8>,
    pub max_mana_value: Option<u8>,
}

impl SpellManaClause {
    /// Convert this conjunctive spell clause into an [`crate::program::ObjectClause`].
    ///
    /// Returns `None` if the clause uses cast-mode, keyword, or color-count predicates
    /// that cannot be faithfully expressed on [`crate::program::ObjectClause`].
    #[must_use]
    pub fn to_object_clause(self) -> Option<crate::program::ObjectClause> {
        use crate::{
            characteristics::Color,
            program::{
                CardTypeMask, ColorMask, ManaValueFilter, ObjectClause, ObjectColorFilter,
                SubtypeFilter, SupertypeMask,
            },
        };

        if self.keyword.is_some() || self.cast_mode.is_some() || self.no_abilities {
            return None;
        }
        let mut clause = ObjectClause::any();
        if let Some(ct) = self.card_type {
            clause.any_types = CardTypeMask::from_card_type(ct);
        }
        if let Some(ex) = self.exclude_card_type {
            clause.forbidden_types = CardTypeMask::from_card_type(ex);
        }
        if let Some(st) = self.supertype {
            clause.required_supertypes = SupertypeMask::from_supertype(st);
        }

        let mut subtype: Option<SubtypeFilter> = None;
        let mut set_subtype = |next: SubtypeFilter| -> Option<()> {
            if subtype.replace(next).is_some() {
                return None;
            }
            Some(())
        };
        if let Some(ct) = self.creature_type {
            set_subtype(SubtypeFilter::Has(ct))?;
        }
        if let Some(ct) = self.exclude_creature_type {
            set_subtype(SubtypeFilter::Lacks(ct))?;
        }
        if let Some(at) = self.artifact_subtype {
            set_subtype(SubtypeFilter::Artifact(at))?;
        }
        if let Some(et) = self.enchantment_subtype {
            set_subtype(SubtypeFilter::Enchantment(et))?;
        }
        if let Some(pt) = self.planeswalker_subtype {
            set_subtype(SubtypeFilter::Planeswalker(pt))?;
        }
        if let Some(st) = self.spell_subtype {
            set_subtype(SubtypeFilter::Spell(st))?;
        }
        if self.is_aura {
            set_subtype(SubtypeFilter::Aura)?;
        }
        if let Some(sub) = subtype {
            clause.subtypes = sub;
        }

        if let Some(rule) = self.color_rule {
            clause.color = match rule {
                SpellColorRule::Colorless => ObjectColorFilter::Colorless,
                SpellColorRule::Colored => ObjectColorFilter::Colored,
                SpellColorRule::ExactColor(c) => ObjectColorFilter::has(c),
                SpellColorRule::MonocoloredOf(c) => {
                    let none_of = match c {
                        Color::White => ColorMask::BLUE
                            .union(ColorMask::BLACK)
                            .union(ColorMask::RED)
                            .union(ColorMask::GREEN),
                        Color::Blue => ColorMask::WHITE
                            .union(ColorMask::BLACK)
                            .union(ColorMask::RED)
                            .union(ColorMask::GREEN),
                        Color::Black => ColorMask::WHITE
                            .union(ColorMask::BLUE)
                            .union(ColorMask::RED)
                            .union(ColorMask::GREEN),
                        Color::Red => ColorMask::WHITE
                            .union(ColorMask::BLUE)
                            .union(ColorMask::BLACK)
                            .union(ColorMask::GREEN),
                        Color::Green => ColorMask::WHITE
                            .union(ColorMask::BLUE)
                            .union(ColorMask::BLACK)
                            .union(ColorMask::RED),
                    };
                    ObjectColorFilter::Mask {
                        any_of: ColorMask::from_color(c),
                        none_of,
                    }
                }
                SpellColorRule::Multicolored => ObjectColorFilter::Multicolored,
                SpellColorRule::ExactColorCount(_) => return None,
            };
        }

        clause.mana_value = match (self.min_mana_value, self.max_mana_value) {
            (None, None) => ManaValueFilter::Any,
            (Some(min), None) => ManaValueFilter::AtLeast(u32::from(min)),
            (None, Some(max)) => ManaValueFilter::AtMost(u32::from(max)),
            (Some(min), Some(max)) if min == max => ManaValueFilter::Equal(u32::from(min)),
            (Some(_), Some(_)) => return None,
        };

        Some(clause)
    }
}

/// Ability-kind predicate inside an [`AbilityManaClause`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AbilitySpendKind {
    Equip,
    PowerUp,
    GainClassLevel,
}

/// One conjunctive activated/mana-ability matching clause inside a [`ManaSpendPredicate`].
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct AbilityManaClause {
    pub source_card_type: Option<crate::program::CardType>,
    pub source_creature_type: Option<spellwake_contracts::creature_types::CreatureTypeId>,
    pub source_colorless: bool,
    pub kind: Option<AbilitySpendKind>,
}

/// Special actions and upkeep payments permitted by a [`ManaSpendPredicate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ManaSpecialAction {
    Foretell,
    TurnFaceUp,
    TurnCreatureFaceUp,
    UnlockDoor,
    CumulativeUpkeep,
    TemporaryInstantAction,
}

impl ManaSpecialAction {
    /// Every special action variant recognized by mana spending rules.
    pub const ALL: [Self; 6] = [
        Self::Foretell,
        Self::TurnFaceUp,
        Self::TurnCreatureFaceUp,
        Self::UnlockDoor,
        Self::CumulativeUpkeep,
        Self::TemporaryInstantAction,
    ];
}

/// Ordered, `Copy`, `BTreeMap`-safe creature token specification for [`ManaSpendRiderKind::CastCreateCreatureToken`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ManaSpendCreatureTokenSpec {
    pub count: u8,
    pub power: i16,
    pub toughness: i16,
    /// Bitmask of `Color`: W=1, U=2, B=4, R=8, G=16.
    pub color_bits: u8,
    pub creature_type: spellwake_contracts::creature_types::CreatureTypeId,
    pub second_creature_type: Option<spellwake_contracts::creature_types::CreatureTypeId>,
    pub keyword: Option<crate::characteristics::KeywordAbility>,
    pub enters_tapped: bool,
}

impl ManaSpendCreatureTokenSpec {
    /// Encode a set of colors into `color_bits`.
    #[must_use]
    pub fn encode_colors(colors: impl IntoIterator<Item = crate::characteristics::Color>) -> u8 {
        let mut bits = 0u8;
        for color in colors {
            bits |= match color {
                crate::characteristics::Color::White => 1 << 0,
                crate::characteristics::Color::Blue => 1 << 1,
                crate::characteristics::Color::Black => 1 << 2,
                crate::characteristics::Color::Red => 1 << 3,
                crate::characteristics::Color::Green => 1 << 4,
            };
        }
        bits
    }

    /// Decode `color_bits` into a `BTreeSet<Color>`.
    #[must_use]
    pub fn decoded_colors(&self) -> std::collections::BTreeSet<crate::characteristics::Color> {
        let mut out = std::collections::BTreeSet::new();
        for (bit, color) in [
            (1 << 0, crate::characteristics::Color::White),
            (1 << 1, crate::characteristics::Color::Blue),
            (1 << 2, crate::characteristics::Color::Black),
            (1 << 3, crate::characteristics::Color::Red),
            (1 << 4, crate::characteristics::Color::Green),
        ] {
            if self.color_bits & bit != 0 {
                out.insert(color);
            }
        }
        out
    }

    pub(crate) fn valid_authored(&self, vocabulary: &CreatureTypeVocabulary) -> bool {
        self.count > 0
            && (self.color_bits & !0x1f) == 0
            && vocabulary.label(self.creature_type).is_some()
            && self
                .second_creature_type
                .is_none_or(|ct| ct != self.creature_type && vocabulary.label(ct).is_some())
    }
}

/// Action triggered when floating mana carrying a [`ManaSpendRider`] is spent on a matching spell.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ManaSpendRiderKind {
    CommanderEntryCounters,
    SharedCommanderTypeScry,
    CommanderCastCountScry,
    CantBeCountered,
    GrantKeyword {
        keyword: crate::characteristics::KeywordAbility,
        until_end_of_turn: bool,
    },
    GrantRiot,
    EntryPlusOneCounters {
        amount: u8,
    },
    EntryPlusOneAndHexproofUntilNextTurn,
    CastDraw {
        amount: u8,
    },
    CastGainLife {
        amount: u8,
    },
    CastScry {
        amount: u8,
    },
    CastCopySpell,
    ExileOnResolveLinked {
        optional: bool,
    },
    CastCreateCreatureToken(Box<ManaSpendCreatureTokenSpec>),
}

/// Ordered, `BTreeMap`-safe mana spending rider carried inside [`ManaSpendPredicate`]
/// when produced through [`crate::program::EffectManaYield`].
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ManaSpendRider {
    /// DNF spell clauses that trigger this rider when the mana is spent to cast a matching spell.
    /// Empty means any spell (or commander-scoped for commander-specific kinds).
    pub spell_clauses: Vec<SpellManaClause>,
    /// Effect applied when spent on a matching spell.
    pub kind: ManaSpendRiderKind,
}

impl ManaSpendRider {
    /// Sort and deduplicate spell clauses so identical riders compare equal as map keys.
    pub fn canonicalize(&mut self) {
        self.spell_clauses.sort();
        self.spell_clauses.dedup();
    }

    /// Convert this ordered rider into a runtime [`ManaSpendEffect`].
    #[must_use]
    pub fn to_spend_effect(&self) -> Option<ManaSpendEffect> {
        use crate::program::{ObjectClause, ObjectFilter};

        match &self.kind {
            ManaSpendRiderKind::CommanderEntryCounters => {
                return self
                    .spell_clauses
                    .is_empty()
                    .then_some(ManaSpendEffect::CommanderEntryCounters);
            }
            ManaSpendRiderKind::SharedCommanderTypeScry => {
                return self
                    .spell_clauses
                    .is_empty()
                    .then_some(ManaSpendEffect::SharedCommanderTypeScry);
            }
            ManaSpendRiderKind::CommanderCastCountScry => {
                return self
                    .spell_clauses
                    .is_empty()
                    .then_some(ManaSpendEffect::CommanderCastCountScry);
            }
            _ => {}
        }

        let filter = match self.spell_clauses.as_slice() {
            [] => ObjectFilter::any(),
            [a] => ObjectFilter::Clause(a.to_object_clause()?),
            [a, b] => ObjectFilter::Either(a.to_object_clause()?, b.to_object_clause()?),
            many if many.len() <= 4 => {
                let mut clauses = [ObjectClause::any(); 4];
                for (dst, src) in clauses.iter_mut().zip(many.iter()) {
                    *dst = src.to_object_clause()?;
                }
                let len = u8::try_from(many.len()).ok()?;
                ObjectFilter::AnyOf { clauses, len }
            }
            _ => return None,
        };

        match &self.kind {
            ManaSpendRiderKind::CantBeCountered => Some(ManaSpendEffect::CantBeCountered(filter)),
            ManaSpendRiderKind::GrantKeyword {
                keyword,
                until_end_of_turn,
            } => Some(ManaSpendEffect::GrantKeyword {
                filter,
                keyword: *keyword,
                until_end_of_turn: *until_end_of_turn,
            }),
            ManaSpendRiderKind::GrantRiot => Some(ManaSpendEffect::GrantRiot(filter)),
            ManaSpendRiderKind::EntryPlusOneCounters { amount } if *amount > 0 => {
                Some(ManaSpendEffect::EntryPlusOneCounters {
                    filter,
                    amount: *amount,
                })
            }
            ManaSpendRiderKind::EntryPlusOneAndHexproofUntilNextTurn => Some(
                ManaSpendEffect::EntryPlusOneAndHexproofUntilNextTurn(filter),
            ),
            ManaSpendRiderKind::CastDraw { amount } if *amount > 0 => {
                Some(ManaSpendEffect::CastDraw {
                    filter,
                    amount: *amount,
                })
            }
            ManaSpendRiderKind::CastGainLife { amount } if *amount > 0 => {
                Some(ManaSpendEffect::CastGainLife {
                    filter,
                    amount: *amount,
                })
            }
            ManaSpendRiderKind::CastScry { amount } if *amount > 0 => {
                Some(ManaSpendEffect::CastScry {
                    filter,
                    amount: *amount,
                })
            }
            ManaSpendRiderKind::CastCopySpell => Some(ManaSpendEffect::CastCopySpell(filter)),
            ManaSpendRiderKind::ExileOnResolveLinked { optional } => {
                Some(ManaSpendEffect::ExileOnResolveLinked {
                    filter,
                    optional: *optional,
                })
            }
            ManaSpendRiderKind::CastCreateCreatureToken(token) if token.count > 0 => {
                Some(ManaSpendEffect::CastCreateCreatureToken {
                    filter,
                    token: **token,
                })
            }
            ManaSpendRiderKind::CommanderEntryCounters
            | ManaSpendRiderKind::SharedCommanderTypeScry
            | ManaSpendRiderKind::CommanderCastCountScry
            | ManaSpendRiderKind::EntryPlusOneCounters { .. }
            | ManaSpendRiderKind::CastDraw { .. }
            | ManaSpendRiderKind::CastGainLife { .. }
            | ManaSpendRiderKind::CastScry { .. }
            | ManaSpendRiderKind::CastCreateCreatureToken(_) => None,
        }
    }

    pub(crate) fn valid_authored(&self, vocabulary: &CreatureTypeVocabulary) -> bool {
        let kind_valid = match &self.kind {
            ManaSpendRiderKind::CastCreateCreatureToken(token) => token.valid_authored(vocabulary),
            _ => true,
        };
        kind_valid
            && self.spell_clauses.iter().all(|c| {
                c.creature_type
                    .is_none_or(|k| vocabulary.label(k).is_some())
                    && c.exclude_creature_type
                        .is_none_or(|k| vocabulary.label(k).is_some())
            })
            && self
                .to_spend_effect()
                .is_some_and(|effect| effect.valid_authored(vocabulary))
    }
}

/// Generalized DNF mana spending rule.
///
/// Clauses are kept in canonical sorted, deduplicated order so values are safe as
/// `BTreeMap` keys and deterministic across wire projection and replay.
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct ManaSpendPredicate {
    pub allow_any_spell: bool,
    pub spell_clauses: Vec<SpellManaClause>,
    pub allow_any_ability: bool,
    pub ability_clauses: Vec<AbilityManaClause>,
    pub special_actions: BTreeSet<ManaSpecialAction>,
    pub makes_spell_uncounterable: bool,
    pub disallow_generic: bool,
    pub allow_cost_containing_colorless: bool,
    pub allow_cost_containing_x: bool,
    /// Template flag: resolved at mana-production time to the last card exiled with the source
    /// permanent (Ice Cauldron).
    pub only_last_exiled_with_source: bool,
    /// Concrete restriction: mana may only be spent to cast this specific card object.
    pub only_specific_card: Option<crate::object_identity::CardId>,
    /// Optional conditional spend rider attached to mana produced under this rule.
    pub spend_rider: Option<ManaSpendRider>,
}

impl ManaSpendPredicate {
    /// Construct an unrestricted predicate carrying only `rider` so effect-produced mana
    /// can be spent normally while triggering `rider` on matching spells.
    #[must_use]
    pub fn from_spend_rider(mut rider: ManaSpendRider) -> Self {
        rider.canonicalize();
        Self {
            allow_any_spell: true,
            allow_any_ability: true,
            special_actions: ManaSpecialAction::ALL.into_iter().collect(),
            spend_rider: Some(rider),
            ..Default::default()
        }
    }

    /// Return whether this predicate imposes no spending restriction and exists solely to carry a spend rider.
    #[must_use]
    pub fn is_unrestricted_rider_only(&self) -> bool {
        self.spend_rider.is_some()
            && self.allow_any_spell
            && self.allow_any_ability
            && !self.disallow_generic
            && !self.allow_cost_containing_colorless
            && !self.allow_cost_containing_x
            && !self.only_last_exiled_with_source
            && self.only_specific_card.is_none()
            && !self.makes_spell_uncounterable
            && self.spell_clauses.is_empty()
            && self.ability_clauses.is_empty()
    }

    /// Sort and deduplicate clauses so identical predicates compare equal as map keys.
    pub fn canonicalize(&mut self) {
        self.spell_clauses.sort();
        self.spell_clauses.dedup();
        self.ability_clauses.sort();
        self.ability_clauses.dedup();
        if let Some(rider) = &mut self.spend_rider {
            rider.canonicalize();
        }
    }

    /// Return whether this predicate permits at least one spending category or imposes a cost shape rule.
    #[must_use]
    pub fn is_non_empty(&self) -> bool {
        self.allow_any_spell
            || !self.spell_clauses.is_empty()
            || self.allow_any_ability
            || !self.ability_clauses.is_empty()
            || !self.special_actions.is_empty()
            || self.allow_cost_containing_colorless
            || self.allow_cost_containing_x
            || self.disallow_generic
            || self.only_last_exiled_with_source
            || self.only_specific_card.is_some()
            || self.spend_rider.is_some()
    }

    pub(crate) fn valid_authored(&self, vocabulary: &CreatureTypeVocabulary) -> bool {
        self.is_non_empty()
            && self.spell_clauses.iter().all(|c| {
                c.creature_type
                    .is_none_or(|k| vocabulary.label(k).is_some())
                    && c.exclude_creature_type
                        .is_none_or(|k| vocabulary.label(k).is_some())
            })
            && self.ability_clauses.iter().all(|c| {
                c.source_creature_type
                    .is_none_or(|k| vocabulary.label(k).is_some())
            })
            && self
                .spend_rider
                .as_ref()
                .is_none_or(|rider| rider.valid_authored(vocabulary))
    }
}

/// A rule restricting which spells may be paid for with a floating mana unit.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ManaRestriction {
    PlaneswalkerSpell,
    ColorlessSpell,
    CommanderSpell,
    ColorlessEldraziSpellOrAbility,
    NoncreatureSpell,
    SpellWithFlashbackFromGraveyard,
    ArtifactSpellOrAbility,
    /// CR 111.10h (Powerstone): cannot be spent to cast a nonartifact spell.
    NotNonartifactSpell,
    CreatureSpell,
    CreatureSpellOfType(Option<spellwake_contracts::creature_types::CreatureTypeId>),
    /// The exact creature spell this mana pays for cannot be countered.
    CreatureSpellOfTypeUncounterable(Option<spellwake_contracts::creature_types::CreatureTypeId>),
    CreatureSpellOrAbilityOfType(Option<spellwake_contracts::creature_types::CreatureTypeId>),
    InstantOrSorcerySpell,
    ArtifactSpell,
    ArtifactAbility,
    ArtifactSpellOrAnyAbility,
    ActivatedAbility,
    CastSpell,
    NotSpellFromHand,
    CostContainingX,
    LegendarySpell,
    MulticoloredSpell,
    EnchantmentSpell,
    CreatureSpellOrAbility,
    ColoredSpellWithoutX,
    InstantOrSorceryOrForetell,
    SpellWithMinManaValue(u8),
    CreatureSpellWithMinManaValue(u8),
    HistoricSpell,
    CreatureOrPlaneswalkerSpell,
    CreatureAbility,
    PermanentSpell,
    SpellFromGraveyardOrExile,
    EquipmentOrEquipAbility,
    SpellWithMinManaValueOrX(u8),
    CreatureSpellWithMinManaValueOrX(u8),
    CreatureOrEnchantmentSpell,
    /// Spend this mana only to cast your Nth spell in a turn (e.g. Second City).
    NthSpellInTurn(u32),
    /// Spend this mana only to pay Un-costs (e.g. Underdome).
    UnCosts,
    /// Spend this mana only to cast spells with watermarks (e.g. Watermarket).
    SpellWithWatermark,
    /// Spend this mana only to cast a spell that shares a watermark with the mana's source (e.g. Secret Base).
    SpellSharingWatermarkWithSource,
    /// Generalized predicate-based spending restriction.
    Predicate(ManaSpendPredicate),
}
impl ManaRestriction {
    pub(crate) fn valid_authored(&self, vocabulary: &CreatureTypeVocabulary) -> bool {
        match self {
            Self::CreatureSpellOfType(Some(kind))
            | Self::CreatureSpellOrAbilityOfType(Some(kind)) => vocabulary.label(*kind).is_some(),
            Self::CreatureSpellOfType(None)
            | Self::CreatureSpellOrAbilityOfType(None)
            | Self::CreatureSpellOfTypeUncounterable(_) => false,
            Self::ColorlessEldraziSpellOrAbility => vocabulary.resolve_label("Eldrazi").is_some(),
            Self::Predicate(pred) => pred.valid_authored(vocabulary),
            _ => true,
        }
    }

    /// Whether spending this mana makes the cast spell uncounterable.
    #[must_use]
    pub fn makes_spell_uncounterable(&self) -> bool {
        match self {
            Self::CreatureSpellOfTypeUncounterable(_) => true,
            Self::Predicate(pred) => pred.makes_spell_uncounterable,
            _ => false,
        }
    }

    /// Whether this mana cannot be used to pay generic mana costs (for example, Jegantha).
    #[must_use]
    pub fn disallows_generic(&self) -> bool {
        matches!(self, Self::Predicate(pred) if pred.disallow_generic)
    }

    /// Whether this restriction permits spending the mana on a special action or upkeep payment.
    #[must_use]
    pub fn permits_special_action(&self, action: ManaSpecialAction) -> bool {
        match self {
            Self::NotNonartifactSpell | Self::NotSpellFromHand => true,
            Self::InstantOrSorceryOrForetell => action == ManaSpecialAction::Foretell,
            Self::Predicate(pred) => {
                pred.special_actions.contains(&action)
                    || (action == ManaSpecialAction::TurnCreatureFaceUp
                        && pred
                            .special_actions
                            .contains(&ManaSpecialAction::TurnFaceUp))
            }
            _ => false,
        }
    }
}
/// A selected amount from a particular restricted portion of the pool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RestrictedManaSpend {
    pub mana_type: ManaType,
    pub restriction: ManaRestriction,
    pub amount: RulesInteger,
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManaPayment {
    /// Explicit allocations from floating mana whose source gives it a spending effect.
    /// An unspecified allocation uses ordinary mana of the same type first.
    pub from_lots: BTreeMap<u64, RulesInteger>,
    pub spend: Vec<ManaSpend>,
}
/// One actual normalized payment for a cast, activation or resolving instruction.
/// Resolution outcomes retain their instruction separately; this is not a pool store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManaPaymentRecord {
    /// Explicit source allocations requested by the payer.
    pub from_lots: BTreeMap<u64, RulesInteger>,
    pub source: StackEntryId,
    pub payer: SeatId,
    pub cost: ManaCost,
    pub spend: Vec<ManaSpend>,
    pub restricted_mana: Vec<RestrictedManaSpend>,
}
/// Identifies an authored ability on its source; not a stack entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ManaAbilityId(pub u64);

/// Current mana activation selection. Authored IDs and rule-derived basic
/// abilities occupy disjoint domains, including authored IDs zero and u64::MAX.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ManaAbilityRef {
    Inherited(crate::characteristics::EffectInstanceKey),
    Printed(ManaAbilityId),
    BasicLand(crate::land::BasicLandType),
    /// A distinct layer-six grant, identified by the granting effect.
    GrantedAnyColor(crate::characteristics::EffectInstanceKey),
    /// A distinct layer-six fixed-color grant, retaining its granting effect.
    GrantedFixedColor(crate::characteristics::EffectInstanceKey, ManaType),
    /// A player-scoped CR 605 pay-life mana ability rule (e.g. Channel), identified by its static ability ID.
    PayLifeRule(crate::characteristics::StaticAbilityId),
    /// A mana ability carried by a command-zone emblem (CR 114.4 / CR 605.3a).
    Emblem(crate::emblem::EmblemId, ManaAbilityId),
}

/// Mana ability and any color selected during the mana-ability step of a cast.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastManaActivation {
    pub source: crate::object_identity::ObjectId,
    pub ability: ManaAbilityRef,
    /// Mana allocated to the activation cost, if any.
    pub payment: Option<ManaPayment>,
    /// Explicit fixed bundle for a hybrid filter mana ability.
    pub bundle: Option<BTreeMap<ManaType, RulesInteger>>,
    pub color: Option<ManaType>,
    /// Objects chosen to pay a mana ability's non-source cost.
    pub cost_objects: Vec<ObjectId>,
    /// Player chosen to receive mana when the ability permits it.
    pub recipient: Option<crate::priority::SeatId>,
    /// Restricted units selected for this mana ability's own mana cost.
    pub restricted_mana: Vec<RestrictedManaSpend>,
}

/// A spending effect carried by mana independently of whether its producer stays in play.
// ManaSpendEffect stays Copy with inline ObjectFilter values to avoid heap traffic on mana lots.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManaSpendEffect {
    CommanderEntryCounters,
    SharedCommanderTypeScry,
    /// When spent to cast your commander, scry X where X is the number of times it was cast from
    /// the command zone this game (Study Hall).
    CommanderCastCountScry,
    RetainUntilCleanup,
    /// CR 702.189 (Firebending): unspent mana persists across combat steps until combat ends.
    RetainUntilEndOfCombat,
    /// If spent on a spell matching `filter`, that spell cannot be countered (e.g. Boseiju, Who Shelters All).
    CantBeCountered(crate::program::ObjectFilter),
    /// If spent on a spell matching `filter`, that spell/permanent gains `keyword` (permanently or until end of turn).
    GrantKeyword {
        filter: crate::program::ObjectFilter,
        keyword: crate::characteristics::KeywordAbility,
        until_end_of_turn: bool,
    },
    /// If spent on a spell matching `filter`, that creature spell gains riot (e.g. Domri, Chaos Bringer).
    GrantRiot(crate::program::ObjectFilter),
    /// If spent on a spell matching `filter`, it enters with `amount` additional +1/+1 counters (e.g. Guildmage's Forum).
    EntryPlusOneCounters {
        filter: crate::program::ObjectFilter,
        amount: u8,
    },
    /// If spent on a spell matching `filter`, it enters with an additional +1/+1 counter and gains hexproof until controller's next turn (e.g. Jade Orb of Dragonkind).
    EntryPlusOneAndHexproofUntilNextTurn(crate::program::ObjectFilter),
    /// When spent to cast a spell matching `filter`, the caster draws `amount` cards (e.g. Gilanra, Caller of Wirewood).
    CastDraw {
        filter: crate::program::ObjectFilter,
        amount: u8,
    },
    /// When spent to cast a spell matching `filter`, the caster gains `amount` life (e.g. Scaled Nurturer).
    CastGainLife {
        filter: crate::program::ObjectFilter,
        amount: u8,
    },
    /// When spent to cast a spell matching `filter`, the caster scries `amount` (e.g. Lapis Orb of Dragonkind).
    CastScry {
        filter: crate::program::ObjectFilter,
        amount: u8,
    },
    /// When spent to cast a spell matching `filter`, copy that spell and allow choosing new targets (e.g. Pyromancer's Goggles, Primal Wellspring).
    CastCopySpell(crate::program::ObjectFilter),
    /// When spent to cast a spell matching `filter`, the caster may exile it linked to the mana source instead of putting it into its owner's graveyard as it resolves (e.g. Forger's Foundry).
    ExileOnResolveLinked {
        filter: crate::program::ObjectFilter,
        optional: bool,
    },
    /// When spent to cast a spell matching `filter`, the caster creates creature token(s) (e.g. The Unluckiest Planeswalker).
    CastCreateCreatureToken {
        filter: crate::program::ObjectFilter,
        token: ManaSpendCreatureTokenSpec,
    },
}

impl ManaSpendEffect {
    /// Validate that any embedded filter creature subtypes belong to `vocabulary` and counts are positive.
    pub(crate) fn valid_authored(&self, vocabulary: &CreatureTypeVocabulary) -> bool {
        match self {
            Self::CommanderEntryCounters
            | Self::SharedCommanderTypeScry
            | Self::CommanderCastCountScry
            | Self::RetainUntilCleanup
            | Self::RetainUntilEndOfCombat => true,
            Self::CantBeCountered(filter)
            | Self::GrantKeyword { filter, .. }
            | Self::GrantRiot(filter)
            | Self::EntryPlusOneAndHexproofUntilNextTurn(filter)
            | Self::CastCopySpell(filter)
            | Self::ExileOnResolveLinked { filter, .. } => {
                filter.validate_vocabulary(vocabulary).is_ok()
            }
            Self::EntryPlusOneCounters { filter, amount }
            | Self::CastDraw { filter, amount }
            | Self::CastGainLife { filter, amount }
            | Self::CastScry { filter, amount } => {
                *amount > 0 && filter.validate_vocabulary(vocabulary).is_ok()
            }
            Self::CastCreateCreatureToken { filter, token } => {
                token.valid_authored(vocabulary) && filter.validate_vocabulary(vocabulary).is_ok()
            }
        }
    }
}

/// Public metadata for units with a spending effect. The identifier belongs only to this game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FloatingManaLot {
    pub player: SeatId,
    pub mana_type: ManaType,
    pub effect: ManaSpendEffect,
    pub remaining: RulesInteger,
    pub source: ObjectId,
}

/// Authored tap mana ability; ordinary creature tap history is checked by the
/// enclosing executor. Output can be fixed, counted or chosen on resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManaAbility {
    pub id: ManaAbilityId,
    pub output: ManaOutput,
}
/// Bonus mana added when an enchanted land is tapped for mana (CR 605.1b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EnchantedLandManaBonus {
    /// Add a fixed mana bundle (same representation as [`ManaOutput::Fixed`]).
    Fixed(BTreeMap<ManaType, RulesInteger>),
    /// Add one mana of the source Aura's entry-chosen color.
    ChosenColor,
    /// Add `count` mana of any one color.
    AnyColor { count: u8 },
    /// Add `count` mana in any combination of colors.
    AnyCombination { count: u8 },
}

impl EnchantedLandManaBonus {
    /// Whether this bonus has valid authored parameters.
    #[must_use]
    pub fn valid(&self) -> bool {
        match self {
            Self::Fixed(produced) => {
                !produced.is_empty() && produced.values().all(RulesInteger::is_positive)
            }
            Self::ChosenColor => true,
            Self::AnyColor { count } | Self::AnyCombination { count } => *count > 0,
        }
    }
}

/// Triggered mana ability condition (resolves immediately without using the stack, CR 605.1b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TriggeredManaRule {
    /// Whenever controller taps a land for mana while monarch, add one chosen color.
    LandTappedWhileMonarch,
    /// Whenever a land (controller's only when `controller_only`, optionally matching `land_subtype`)
    /// is tapped for mana, that player adds `bonus` (or one mana of any type that land produced when `None`).
    LandTappedBonus {
        controller_only: bool,
        land_subtype: Option<crate::land::LandType>,
        bonus: Option<ManaType>,
    },
    /// Whenever a land sharing a name with an imprinted card is tapped for mana, its controller adds that type.
    ImprintedLandTappedSameType,
    /// Whenever controller taps a permanent for `{C}`, add an additional `{C}`.
    PermanentTappedForColorless,
    /// Whenever a land (or a land controller controls when `controller_only` is true) is tapped for mana, add one mana of the source's chosen color.
    LandTappedChosenColor { controller_only: bool },
    /// Whenever the enchanted land is tapped for mana, its controller adds `extra`.
    EnchantedLandTapped { extra: EnchantedLandManaBonus },
}

impl TriggeredManaRule {
    /// Whether this triggered mana rule has valid authored parameters.
    #[must_use]
    pub fn valid(&self) -> bool {
        match self {
            Self::LandTappedWhileMonarch
            | Self::LandTappedBonus { .. }
            | Self::ImprintedLandTappedSameType
            | Self::PermanentTappedForColorless
            | Self::LandTappedChosenColor { .. } => true,
            Self::EnchantedLandTapped { extra } => extra.valid(),
        }
    }
}

/// Sacrifice cost paid alongside activating a mana ability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManaSacrificeCost {
    /// Sacrifice the ability's source, optionally also tapping it.
    Source { tap: bool },
    /// Sacrifice a controlled creature, optionally also tapping the source.
    ControlledCreature { tap: bool },
    /// Sacrifice a controlled permanent with the given creature subtype, optionally also tapping the source.
    ControlledSubtype {
        subtype: spellwake_contracts::creature_types::CreatureTypeId,
        tap: bool,
    },
    /// Sacrifice a controlled permanent with the given card type (e.g. a land), optionally also tapping the source.
    ControlledCardType {
        card_type: crate::program::CardType,
        tap: bool,
    },
    /// Sacrifice a controlled permanent with the given land subtype (e.g. a Swamp), optionally also tapping the source.
    ControlledLandType {
        land_type: crate::land::LandType,
        tap: bool,
    },
}

/// Scope of spending restriction bound to the source permanent's entry-chosen creature type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChosenTypeManaScope {
    /// Creature spells of the chosen type.
    CreatureSpell,
    /// Creature spells of the chosen type, and that spell can't be countered.
    CreatureSpellUncounterable,
    /// Creature spells or activated abilities of creatures of the chosen type.
    CreatureSpellOrAbility,
}

/// Spending restriction attached to produced mana.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManaOutputRestriction {
    /// Static restriction rule independent of the source's chosen creature type.
    Fixed(ManaRestriction),
    /// Dynamic restriction reading the source's entry-chosen creature type at activation.
    ChosenCreatureType(ChosenTypeManaScope),
    /// Dynamic restriction permitting either a creature spell of the entry-chosen type or `fallback`.
    ChosenCreatureTypeOr(ManaSpendPredicate),
    /// Dynamic restriction permitting only monocolored spells of the entry-chosen color.
    MonocoloredOfChosenColor,
}

/// Immediate side effect applied alongside producing mana.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManaSideEffect {
    /// Controller gains this much life.
    GainLife(RulesInteger),
    /// Source deals this much noncombat damage to its controller.
    DamageController(RulesInteger),
    /// Source doesn't untap during its controller's next untap step.
    SkipNextUntap,
    /// Put `count` counters of `kind` on the source (applied before dynamic counter mana reads).
    AddCounter {
        kind: crate::effects::CounterKind,
        count: u8,
    },
    /// Controller (or each player when `each_player` is true) loses `amount` life immediately.
    LoseLife {
        each_player: bool,
        amount: RulesInteger,
    },
    /// CR 605.3b: After adding mana, if there are no `kind` counters on the source permanent,
    /// sacrifice it immediately as part of resolving the mana ability (e.g. Hickory Woodlot).
    SacrificeIfNoCounters(crate::effects::CounterKind),
}

/// Orthogonal cost, condition, restriction, spend-effect, or side-effect modifier wrapping a [`ManaOutput`].
// ManaSpendEffect carries an inline Copy ObjectFilter; keep SpendEffect unboxed for builder ergonomics.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManaOutputModifier {
    /// Pay this mana cost alongside tapping the source.
    PayMana(ManaCost),
    /// Sacrifice a permanent as the mana ability's cost.
    Sacrifice(ManaSacrificeCost),
    /// Tap an untapped controlled artifact instead of tapping the source.
    TapControlledArtifact,
    /// Tap `count` untapped controlled permanents matching `filter` as part of the mana ability's cost (CR 605.1a).
    TapControlledPermanents {
        filter: Box<crate::program::ObjectFilter>,
        count: u8,
        tap_source: bool,
    },
    /// Discard the activating player's hand as part of the mana ability's cost (Lion's Eye Diamond).
    DiscardHand,
    /// Pay this much life as part of the mana ability's cost (Horizon Canopy, Fiery Islet, Mana Confluence).
    PayLife(RulesInteger),
    /// Remove `count` counters of `kind` from the source permanent as part of the mana ability's cost (CR 605.1a).
    RemoveSelfCounters {
        kind: crate::effects::CounterKind,
        count: u32,
    },
    /// Activation does not tap the source permanent (pure mana filters like Urn of Godfire, Orochi Leafcaller).
    SkipSourceTap,
    /// Activation requires controlling at least `minimum` battlefield permanents matching `selector`.
    RequirePermanents {
        selector: Box<PermanentSelector>,
        minimum: RulesInteger,
    },
    /// Restrict how the produced mana may be spent.
    Restrict(ManaOutputRestriction),
    /// Attach a floating-mana spending effect to the produced units.
    SpendEffect(ManaSpendEffect),
    /// Apply a side effect alongside producing mana.
    SideEffect(ManaSideEffect),
    /// Activation timing or board-state restriction on this mana ability (CR 605.3a).
    ActivationCondition(Box<crate::activated::ActivationRestriction>),
}

/// Counter-driven mana production modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CounterManaYield {
    /// Tap to add `{C}` for each charge counter on the source.
    SourceChargeCounters,
    /// Tap and remove any chosen number of storage counters for that much `{C}`.
    RemoveStorageCounters,
    /// Remove a charge counter without tapping to add one mana of any chosen color.
    RemoveChargeForColor,
    /// Remove one counter of `kind` from the source without tapping to add one mana of `mana_type` (CR 605.1a, e.g. Rasputin Dreamweaver).
    RemoveCounter {
        kind: crate::effects::CounterKind,
        mana_type: ManaType,
    },
    /// Tap to choose a color and add one mana of that color for each counter of `kind` on the source.
    SourceCountersChosenColor(crate::effects::CounterKind),
}

/// Color-domain mana production modes derived from game state or recipient choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecialColorYield {
    /// Add one mana of a color in the activating player's commander color identity.
    CommanderColorIdentity,
    /// Add one mana of any color a land an opponent controls could produce (CR 106.7).
    OpponentsLandColors,
    /// Add one mana of any color among battlefield permanents matching `selector`.
    ColorsAmong(Box<PermanentSelector>),
    /// Add one mana of any color among cards exiled with this source permanent.
    ExiledWithSource,
    /// Add one mana of any color noted in draft notes for cards named `card_name` (e.g. Paliano, the High City).
    DraftColorsForCardsNamed(String),
    /// Add one mana of any color circled on this source card in draft notes (e.g. Cryptic Spires).
    SourceCircledColors,
    /// Add `amount` mana in any combination of the given colored mana types.
    ColorCombination {
        amount: u8,
        colors: BTreeSet<ManaType>,
    },
    /// Add the optional fixed color or the color selected as this permanent entered.
    EntryChosenColor { fixed: Option<ManaType> },
    /// Add `amount` mana of the color selected as this permanent entered (e.g. Throne of Eldraine).
    EntryChosenColorOnly { amount: u8 },
    /// Tap, choose a player, and that player chooses one color for their mana.
    ChosenPlayerColor,
    /// Pay one of two colors and tap to add any two-mana bundle of those colors.
    HybridFilter { colors: [ManaType; 2] },
    /// Add one mana of any type the permanent sacrificed to activate this ability could produce (CR 106.7, e.g. Squandered Resources).
    SacrificedPermanentProducible,
    /// Add one mana of any color (or type if `include_colorless`) a battlefield permanent matching `filter` could produce (CR 106.7, e.g. Star Compass, Reflecting Pool).
    ProducibleByFilter {
        filter: Box<crate::program::ObjectFilter>,
        include_colorless: bool,
    },
    /// Add one mana of any color among cards in `zone` matching `filter` (e.g. The Grey Havens).
    ColorsAmongZone {
        zone: crate::program::SourceZoneFilter,
        filter: Box<crate::program::ObjectFilter>,
    },
}

/// Dynamic quantity or conditional-bundle mana production modes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DynamicManaYield {
    /// Add X mana in any combination of colors, where X is the greatest power among controlled creatures.
    GreatestCreaturePower,
    /// Choose one color and add `matching` if controlling a creature with at least `minimum_power`, else `otherwise`.
    ControlledCreaturePowerColor {
        minimum_power: RulesInteger,
        otherwise: RulesInteger,
        matching: RulesInteger,
    },
    /// Choose `fulfilled` if controlled lands satisfy every subtype group in `requirements`, else `normal`.
    ConditionalControlledLandTypes {
        requirements: Vec<BTreeSet<crate::land::LandType>>,
        normal: BTreeMap<ManaType, RulesInteger>,
        fulfilled: BTreeMap<ManaType, RulesInteger>,
    },
    /// Add an amount of `mana_type` equal to the world-evaluable `amount` expression.
    ScaledExpr {
        mana_type: ManaType,
        amount: Box<crate::program::ValueExpr>,
    },
    /// Add `fulfilled` if `condition` holds on the current board, else `normal`.
    ConditionalBundle {
        condition: Box<crate::toolbox::ConditionExpr>,
        normal: BTreeMap<ManaType, RulesInteger>,
        fulfilled: BTreeMap<ManaType, RulesInteger>,
    },
    /// Add `amount` mana of any one color if `condition` holds on the current board, else `normal`
    /// (e.g. Gemstone Caverns, CR 605.1a).
    ConditionalAnyColor {
        condition: Box<crate::toolbox::ConditionExpr>,
        normal: BTreeMap<ManaType, RulesInteger>,
        amount: RulesInteger,
    },
    /// Double the amount of each type of unspent mana in the activator's mana pool (Doubling Cube, CR 605.1a).
    DoubleUnspentMana,
    /// Choose a color and add an amount of mana of that color equal to `amount` (e.g. Three Tree City, White Lotus Tile, CR 605.1a).
    ChosenColorScaledExpr(Box<crate::program::ValueExpr>),
}

// Keep PermanentSelector inline in ManaOutput::Counted to avoid extra indirection in mana builders.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ManaOutput {
    /// Produce a fixed bundle of mana.
    Fixed(BTreeMap<ManaType, RulesInteger>),
    /// Choose one color from `colors` and add `amount` of it.
    ChooseColor {
        amount: RulesInteger,
        colors: BTreeSet<ManaType>,
    },
    /// Choose one color from `colors` and add `half_amount` exact half-units of it (e.g. `3` = `1½` mana for `City of Ass`).
    ChooseColorHalf {
        half_amount: RulesInteger,
        colors: BTreeSet<ManaType>,
    },
    /// Triggered mana ability (resolves immediately without using the stack, never activated directly).
    Triggered(TriggeredManaRule),
    /// Compose an orthogonal cost, condition, restriction, spend effect, or side effect over an inner output.
    Modified {
        modifier: ManaOutputModifier,
        output: Box<ManaOutput>,
    },
    /// Add one mana per matching battlefield permanent (`Some(t)` = fixed type, `None` = one chosen color).
    Counted {
        mana_type: Option<ManaType>,
        permanents: PermanentSelector,
    },
    /// Add two colored mana (`distinct: true` = two different colors, `false` = any two colored mana).
    TwoColors { distinct: bool },
    /// Counter-based mana production.
    CounterBased(CounterManaYield),
    /// Special color-domain or recipient-selected mana production.
    SpecialColor(SpecialColorYield),
    /// Dynamic amount or conditional-bundle mana production.
    Dynamic(DynamicManaYield),
}

impl ManaOutput {
    /// All five colored mana types (excluding colorless).
    #[must_use]
    pub fn all_colors() -> BTreeSet<ManaType> {
        ManaType::ALL
            .into_iter()
            .filter(|color| *color != ManaType::Colourless)
            .collect()
    }

    /// Wrap this output with an orthogonal modifier.
    #[must_use]
    pub fn with_modifier(self, modifier: ManaOutputModifier) -> Self {
        Self::Modified {
            modifier,
            output: Box::new(self),
        }
    }

    /// Require paying `cost` alongside tapping the source.
    #[must_use]
    pub fn paid(self, cost: ManaCost) -> Self {
        self.with_modifier(ManaOutputModifier::PayMana(cost))
    }

    /// Attach a static spending restriction to this output.
    #[must_use]
    pub fn restricted(self, restriction: ManaRestriction) -> Self {
        self.with_modifier(ManaOutputModifier::Restrict(ManaOutputRestriction::Fixed(
            restriction,
        )))
    }

    /// Choose one mana of any color restricted to the source's entry-chosen creature type.
    #[must_use]
    pub fn choose_color_for_creature_type(scope: ChosenTypeManaScope) -> Self {
        Self::ChooseColor {
            amount: 1.into(),
            colors: Self::all_colors(),
        }
        .with_modifier(ManaOutputModifier::Restrict(
            ManaOutputRestriction::ChosenCreatureType(scope),
        ))
    }

    /// Require sacrificing a permanent as the activation cost.
    #[must_use]
    pub fn sacrifice(self, sacrifice: ManaSacrificeCost) -> Self {
        self.with_modifier(ManaOutputModifier::Sacrifice(sacrifice))
    }

    /// Require tapping an untapped controlled artifact instead of the source.
    #[must_use]
    pub fn tap_controlled_artifact(self) -> Self {
        self.with_modifier(ManaOutputModifier::TapControlledArtifact)
    }

    /// Require tapping `count` untapped controlled permanents matching `filter`.
    #[must_use]
    pub fn tap_controlled_permanents(
        self,
        filter: crate::program::ObjectFilter,
        count: u8,
        tap_source: bool,
    ) -> Self {
        self.with_modifier(ManaOutputModifier::TapControlledPermanents {
            filter: Box::new(filter),
            count,
            tap_source,
        })
    }
    pub fn discard_hand(self) -> Self {
        self.with_modifier(ManaOutputModifier::DiscardHand)
    }
    pub fn pay_life(self, amount: RulesInteger) -> Self {
        self.with_modifier(ManaOutputModifier::PayLife(amount))
    }
    pub fn skip_source_tap(self) -> Self {
        self.with_modifier(ManaOutputModifier::SkipSourceTap)
    }

    /// Require controlling at least `minimum` battlefield permanents matching `selector`.
    #[must_use]
    pub fn require_permanents(self, selector: PermanentSelector, minimum: RulesInteger) -> Self {
        self.with_modifier(ManaOutputModifier::RequirePermanents {
            selector: Box::new(selector),
            minimum,
        })
    }

    /// Attach a floating-mana spending effect to the produced units.
    #[must_use]
    pub fn spend_effect(self, effect: ManaSpendEffect) -> Self {
        self.with_modifier(ManaOutputModifier::SpendEffect(effect))
    }

    /// Apply an immediate side effect alongside producing mana.
    #[must_use]
    pub fn side_effect(self, effect: ManaSideEffect) -> Self {
        self.with_modifier(ManaOutputModifier::SideEffect(effect))
    }

    /// Wrap this mana output with an activation timing or condition restriction.
    #[must_use]
    pub fn with_activation_condition(
        self,
        restriction: crate::activated::ActivationRestriction,
    ) -> Self {
        self.with_modifier(ManaOutputModifier::ActivationCondition(Box::new(
            restriction,
        )))
    }

    /// Whether this entry represents a triggered mana ability rather than an activated one.
    #[must_use]
    pub fn is_triggered(&self) -> bool {
        matches!(self, Self::Triggered(_))
    }

    /// Whether the source itself must tap, including non-tapping sacrifice costs.
    #[must_use]
    pub fn taps_source(&self) -> bool {
        let mut cursor = self;
        while let Self::Modified { modifier, output } = cursor {
            if let ManaOutputModifier::Sacrifice(
                ManaSacrificeCost::Source { tap: false }
                | ManaSacrificeCost::ControlledCreature { tap: false }
                | ManaSacrificeCost::ControlledSubtype { tap: false, .. }
                | ManaSacrificeCost::ControlledCardType { tap: false, .. }
                | ManaSacrificeCost::ControlledLandType { tap: false, .. },
            ) = modifier
            {
                return false;
            }
            cursor = output;
        }
        !self.skips_source_tap() && !matches!(cursor, Self::Triggered(_))
    }

    /// Whether activating this ability taps something other than the source (or nothing at all).
    #[must_use]
    pub fn skips_source_tap(&self) -> bool {
        match self {
            Self::CounterBased(
                CounterManaYield::RemoveChargeForColor | CounterManaYield::RemoveCounter { .. },
            ) => true,
            Self::Modified { modifier, output } => {
                matches!(
                    modifier,
                    ManaOutputModifier::TapControlledArtifact
                        | ManaOutputModifier::SkipSourceTap
                        | ManaOutputModifier::TapControlledPermanents {
                            tap_source: false,
                            ..
                        }
                ) || output.skips_source_tap()
            }
            _ => false,
        }
    }

    /// Return the floating-mana spending effect carried by this output, if any.
    #[must_use]
    pub fn spend_effect_rule(&self) -> Option<ManaSpendEffect> {
        match self {
            Self::Modified {
                modifier: ManaOutputModifier::SpendEffect(effect),
                ..
            } => Some(*effect),
            Self::Modified { output, .. } => output.spend_effect_rule(),
            _ => None,
        }
    }

    /// Return the fixed color of an entry-chosen-color ability, if present.
    #[must_use]
    pub fn entry_chosen_fixed_color(&self) -> Option<ManaType> {
        match self {
            Self::SpecialColor(SpecialColorYield::EntryChosenColor { fixed }) => *fixed,
            Self::Modified { output, .. } => output.entry_chosen_fixed_color(),
            _ => None,
        }
    }

    /// Unwrap all `Modified` layers, returning the innermost base output.
    #[must_use]
    pub fn base(&self) -> &Self {
        match self {
            Self::Modified { output, .. } => output.base(),
            other => other,
        }
    }

    /// Whether this output is a plain or statically-restricted `Fixed`/`ChooseColor` yield.
    fn valid_for_sacrifice_inner(&self) -> bool {
        match self {
            Self::Fixed(_)
            | Self::ChooseColor { .. }
            | Self::SpecialColor(SpecialColorYield::SacrificedPermanentProducible) => true,
            Self::Modified {
                modifier: ManaOutputModifier::Restrict(ManaOutputRestriction::Fixed(_)),
                output,
            } => matches!(
                output.as_ref(),
                Self::Fixed(_)
                    | Self::ChooseColor { .. }
                    | Self::SpecialColor(SpecialColorYield::SacrificedPermanentProducible)
            ),
            _ => false,
        }
    }

    /// Whether this output is valid inside a `RequirePermanents` condition.
    fn valid_for_conditional_inner(&self) -> bool {
        match self {
            Self::Fixed(_) | Self::ChooseColor { .. } => true,
            Self::Modified {
                modifier: ManaOutputModifier::Restrict(ManaOutputRestriction::Fixed(_)),
                output,
            } => matches!(output.as_ref(), Self::Fixed(_)),
            _ => false,
        }
    }

    pub(crate) fn valid(&self, vocabulary: &CreatureTypeVocabulary) -> bool {
        match self {
            Self::Fixed(produced) => {
                !produced.is_empty() && produced.values().all(RulesInteger::is_positive)
            }
            Self::ChooseColor { amount, colors } => {
                amount.is_positive()
                    && !colors.is_empty()
                    && !colors.contains(&ManaType::Colourless)
            }
            Self::ChooseColorHalf {
                half_amount,
                colors,
            } => {
                half_amount.is_positive()
                    && !colors.is_empty()
                    && !colors.contains(&ManaType::Colourless)
            }
            Self::Triggered(rule) => rule.valid(),
            Self::TwoColors { .. } | Self::CounterBased(_) => true,
            Self::Counted { permanents, .. } => permanents.validate(vocabulary).is_ok(),
            Self::SpecialColor(yield_kind) => match yield_kind {
                SpecialColorYield::CommanderColorIdentity
                | SpecialColorYield::OpponentsLandColors
                | SpecialColorYield::ExiledWithSource
                | SpecialColorYield::DraftColorsForCardsNamed(_)
                | SpecialColorYield::SourceCircledColors
                | SpecialColorYield::ChosenPlayerColor
                | SpecialColorYield::SacrificedPermanentProducible => true,
                SpecialColorYield::ColorsAmong(selector) => selector.validate(vocabulary).is_ok(),
                SpecialColorYield::ProducibleByFilter { filter, .. }
                | SpecialColorYield::ColorsAmongZone { filter, .. } => {
                    filter.validate_vocabulary(vocabulary).is_ok()
                }
                SpecialColorYield::ColorCombination { amount, colors } => {
                    *amount > 0 && !colors.is_empty() && !colors.contains(&ManaType::Colourless)
                }
                SpecialColorYield::EntryChosenColor { fixed } => {
                    fixed.is_none_or(|f| f != ManaType::Colourless)
                }
                SpecialColorYield::EntryChosenColorOnly { amount } => *amount > 0,
                SpecialColorYield::HybridFilter { colors } => {
                    colors[0] != colors[1] && !colors.contains(&ManaType::Colourless)
                }
            },
            Self::Dynamic(yield_kind) => match yield_kind {
                DynamicManaYield::GreatestCreaturePower | DynamicManaYield::DoubleUnspentMana => {
                    true
                }
                DynamicManaYield::ControlledCreaturePowerColor {
                    otherwise,
                    matching,
                    ..
                } => otherwise.is_positive() && matching.is_positive(),
                DynamicManaYield::ConditionalControlledLandTypes {
                    requirements,
                    normal,
                    fulfilled,
                } => {
                    !requirements.is_empty()
                        && requirements.iter().all(|group| !group.is_empty())
                        && !normal.is_empty()
                        && !fulfilled.is_empty()
                        && normal
                            .values()
                            .chain(fulfilled.values())
                            .all(RulesInteger::is_positive)
                }
                DynamicManaYield::ScaledExpr { amount, .. }
                | DynamicManaYield::ChosenColorScaledExpr(amount) => amount.is_world_evaluable(),
                DynamicManaYield::ConditionalBundle {
                    condition,
                    normal,
                    fulfilled,
                } => {
                    condition.is_world_evaluable()
                        && !normal.is_empty()
                        && !fulfilled.is_empty()
                        && normal
                            .values()
                            .chain(fulfilled.values())
                            .all(RulesInteger::is_positive)
                }
                DynamicManaYield::ConditionalAnyColor {
                    condition,
                    normal,
                    amount,
                } => {
                    condition.is_world_evaluable()
                        && !normal.is_empty()
                        && normal.values().all(RulesInteger::is_positive)
                        && amount.is_positive()
                }
            },
            Self::Modified { modifier, output } => {
                let modifier_ok = match modifier {
                    ManaOutputModifier::PayMana(cost) => {
                        let allows_zero = matches!(
                            output.base(),
                            Self::Dynamic(DynamicManaYield::GreatestCreaturePower)
                                | Self::SpecialColor(SpecialColorYield::CommanderColorIdentity)
                        );
                        cost.valid() && (allows_zero || cost.total().is_positive())
                    }
                    ManaOutputModifier::Sacrifice(cost) => {
                        let subtype_ok = match cost {
                            ManaSacrificeCost::ControlledSubtype { subtype, .. } => {
                                vocabulary.label(*subtype).is_some()
                            }
                            ManaSacrificeCost::Source { .. }
                            | ManaSacrificeCost::ControlledCreature { .. }
                            | ManaSacrificeCost::ControlledCardType { .. }
                            | ManaSacrificeCost::ControlledLandType { .. } => true,
                        };
                        subtype_ok && output.valid_for_sacrifice_inner()
                    }
                    ManaOutputModifier::TapControlledArtifact => {
                        matches!(output.as_ref(), Self::Fixed(_))
                    }
                    ManaOutputModifier::TapControlledPermanents { filter, count, .. } => {
                        *count > 0 && filter.validate_vocabulary(vocabulary).is_ok()
                    }
                    ManaOutputModifier::DiscardHand => true,
                    ManaOutputModifier::PayLife(amount) => amount.is_positive(),
                    ManaOutputModifier::RemoveSelfCounters { count, .. } => *count > 0,
                    ManaOutputModifier::SkipSourceTap => true,
                    ManaOutputModifier::RequirePermanents { selector, minimum } => {
                        minimum.is_positive()
                            && selector.validate(vocabulary).is_ok()
                            && output.valid_for_conditional_inner()
                    }
                    ManaOutputModifier::Restrict(restriction) => match restriction {
                        ManaOutputRestriction::Fixed(rule) => rule.valid_authored(vocabulary),
                        ManaOutputRestriction::ChosenCreatureType(_)
                        | ManaOutputRestriction::MonocoloredOfChosenColor => true,
                        ManaOutputRestriction::ChosenCreatureTypeOr(pred) => {
                            pred.valid_authored(vocabulary)
                        }
                    },
                    ManaOutputModifier::SpendEffect(effect) => effect.valid_authored(vocabulary),
                    ManaOutputModifier::SideEffect(
                        ManaSideEffect::GainLife(n)
                        | ManaSideEffect::DamageController(n)
                        | ManaSideEffect::LoseLife { amount: n, .. },
                    ) => n.is_positive(),
                    ManaOutputModifier::SideEffect(
                        ManaSideEffect::SkipNextUntap | ManaSideEffect::SacrificeIfNoCounters(_),
                    ) => true,
                    ManaOutputModifier::SideEffect(ManaSideEffect::AddCounter {
                        count, ..
                    }) => *count > 0,
                    ManaOutputModifier::ActivationCondition(restriction) => {
                        restriction.validate(vocabulary).is_ok()
                    }
                };
                modifier_ok && output.valid(vocabulary)
            }
        }
    }
}

impl ManaAbility {
    pub(crate) fn valid(&self, vocabulary: &CreatureTypeVocabulary) -> bool {
        self.output.valid(vocabulary)
    }
}
/// Current native activation evidence, not an archive or durable acceptance.
/// `produced` is empty when a counted ability resolves with a zero count.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManaProductionRecord {
    pub source: ObjectId,
    pub ability: ManaAbilityRef,
    pub controller: SeatId,
    /// If different, the player who received the produced mana.
    pub recipient: Option<SeatId>,
    pub produced: BTreeMap<ManaType, RulesInteger>,
    pub restriction: Option<ManaRestriction>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManaPaymentError {
    InvalidCost,
    NonPositiveSpend,
    DuplicateType,
    MissingRequired,
    WrongTotal,
    InsufficientMana,
    PaymentRequired,
}

/// Rewrite colored requirements in `cost` according to active `ManaSpendConversion` rules
/// (e.g. Sunglasses of Urza: spend white as red; Quicksilver Elemental: spend blue as any color;
/// Celestial Dawn: spend white as any color).
pub(crate) fn apply_mana_spend_conversions(
    cost: &mut ManaCost,
    conversions: &[(
        BTreeSet<crate::characteristics::Color>,
        BTreeSet<crate::characteristics::Color>,
    )],
    selected: Option<&ManaPayment>,
    available: impl Fn(ManaType) -> RulesInteger,
) {
    if conversions.is_empty() || cost.required.is_empty() {
        return;
    }
    let color_to_mana = |c: crate::characteristics::Color| match c {
        crate::characteristics::Color::White => ManaType::White,
        crate::characteristics::Color::Blue => ManaType::Blue,
        crate::characteristics::Color::Black => ManaType::Black,
        crate::characteristics::Color::Red => ManaType::Red,
        crate::characteristics::Color::Green => ManaType::Green,
    };
    let mana_to_color = |m: ManaType| match m {
        ManaType::White => Some(crate::characteristics::Color::White),
        ManaType::Blue => Some(crate::characteristics::Color::Blue),
        ManaType::Black => Some(crate::characteristics::Color::Black),
        ManaType::Red => Some(crate::characteristics::Color::Red),
        ManaType::Green => Some(crate::characteristics::Color::Green),
        ManaType::Colourless => None,
    };
    let supply = |m: ManaType| -> RulesInteger {
        if let Some(pay) = selected {
            pay.spend
                .iter()
                .filter(|s| s.mana_type == m)
                .fold(RulesInteger::from(0), |acc, s| acc.plus(&s.amount))
        } else {
            available(m)
        }
    };
    let mut surplus: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
    for m in ManaType::ALL {
        let req = cost.required.get(&m).cloned().unwrap_or_else(|| 0.into());
        let have = supply(m);
        if have > req {
            surplus.insert(m, have.minus(&req));
        }
    }
    let req_types: Vec<ManaType> = cost.required.keys().copied().collect();
    for req_m in req_types {
        let Some(req_color) = mana_to_color(req_m) else {
            continue;
        };
        let req_amt = cost
            .required
            .get(&req_m)
            .cloned()
            .unwrap_or_else(|| 0.into());
        let have = supply(req_m);
        if have >= req_amt {
            continue;
        }
        let mut shortfall = req_amt.minus(&have);
        for (from_set, to_set) in conversions {
            if !shortfall.is_positive() {
                break;
            }
            if !to_set.is_empty() && !to_set.contains(&req_color) {
                continue;
            }
            for &from_color in from_set {
                if !shortfall.is_positive() {
                    break;
                }
                let from_m = color_to_mana(from_color);
                if from_m == req_m {
                    continue;
                }
                let avail_from = surplus.get(&from_m).cloned().unwrap_or_else(|| 0.into());
                if !avail_from.is_positive() {
                    continue;
                }
                let take = if avail_from < shortfall {
                    avail_from
                } else {
                    shortfall.clone()
                };
                if let Some(rem) = surplus.get_mut(&from_m) {
                    *rem = rem.minus(&take);
                }
                if let Some(entry) = cost.required.get_mut(&req_m) {
                    *entry = entry.minus(&take);
                    if !entry.is_positive() {
                        cost.required.remove(&req_m);
                    }
                }
                let dst = cost.required.entry(from_m).or_insert_with(|| 0.into());
                *dst = dst.plus(&take);
                shortfall = shortfall.minus(&take);
            }
        }
    }
}

/// Apply static "for each {M} in a cost, you may pay N life rather than pay that mana"
/// substitutions (e.g. K'rrik, Son of Yawgmoth) to any required pips of `M` not supplied by
/// `selected` (or by `available` when auto-paying). Returns the total life to pay.
pub(crate) fn apply_pay_life_instead_of_mana(
    cost: &mut ManaCost,
    substitutions: &BTreeMap<ManaType, u16>,
    selected: Option<&ManaPayment>,
    available: impl Fn(ManaType) -> RulesInteger,
) -> RulesInteger {
    let mut total_life = RulesInteger::from(0);
    if substitutions.is_empty() || cost.required.is_empty() {
        return total_life;
    }
    let supply = |m: ManaType| -> RulesInteger {
        if let Some(pay) = selected {
            pay.spend
                .iter()
                .filter(|s| s.mana_type == m)
                .fold(RulesInteger::from(0), |acc, s| acc.plus(&s.amount))
        } else {
            available(m)
        }
    };
    // When auto-paying (no explicit `ManaPayment`), compute any total mana deficit across
    // the entire cost (including generic mana) so a player holding `{B}` can spend `{B}`
    // on `{1}` and pay 2 life for `{B}` in a `{1}{B}` cost under CR 118.9 / K'rrik.
    let mut auto_deficit = if selected.is_none() {
        let total_avail = ManaType::ALL
            .into_iter()
            .fold(RulesInteger::from(0), |acc, m| acc.plus(&available(m)));
        cost.total().minus(&total_avail).max(0.into())
    } else {
        RulesInteger::from(0)
    };
    for (&mana_type, &life_per_pip) in substitutions {
        if life_per_pip == 0 {
            continue;
        }
        let Some(req_amt) = cost.required.get(&mana_type).cloned() else {
            continue;
        };
        if !req_amt.is_positive() {
            continue;
        }
        let have = supply(mana_type);
        let direct_shortfall = req_amt.minus(&have).max(0.into());
        let after_direct = req_amt.minus(&direct_shortfall);
        if selected.is_none() && direct_shortfall.is_positive() {
            auto_deficit = auto_deficit.minus(&direct_shortfall).max(0.into());
        }
        let extra_for_generic =
            if selected.is_none() && auto_deficit.is_positive() && after_direct.is_positive() {
                let take = after_direct.clone().min(auto_deficit.clone());
                auto_deficit = auto_deficit.minus(&take);
                take
            } else {
                RulesInteger::from(0)
            };
        let total_sub = direct_shortfall.plus(&extra_for_generic);
        if total_sub.is_positive() {
            let remaining = req_amt.minus(&total_sub);
            if remaining.is_positive() {
                cost.required.insert(mana_type, remaining);
            } else {
                cost.required.remove(&mana_type);
            }
            let added = total_sub.times(&RulesInteger::from(i64::from(life_per_pip)));
            total_life = total_life.plus(&added);
        }
    }
    total_life
}

/// Apply static optional pay-life-for-colored-mana discounts (e.g. Defiler cycle: "As an
/// additional cost to cast [color] permanent spells, you may pay 2 life. Those spells cost
/// `{C}` less to cast if you paid life this way. This effect reduces only the amount of
/// [color] mana you pay."). Each entry in `discounts[color]` is an independent optional
/// discount (sorted ascending by life cost) that can reduce at most one required pip of
/// `color`. Returns the total life to pay.
pub(crate) fn apply_optional_pay_life_color_discounts(
    cost: &mut ManaCost,
    discounts: &BTreeMap<ManaType, Vec<u16>>,
    selected: Option<&ManaPayment>,
    available: impl Fn(ManaType) -> RulesInteger,
) -> RulesInteger {
    let mut total_life = RulesInteger::from(0);
    if discounts.is_empty() || cost.required.is_empty() {
        return total_life;
    }
    let supply = |m: ManaType| -> RulesInteger {
        if let Some(pay) = selected {
            pay.spend
                .iter()
                .filter(|s| s.mana_type == m)
                .fold(RulesInteger::from(0), |acc, s| acc.plus(&s.amount))
        } else {
            available(m)
        }
    };
    let total_supplied = if let Some(pay) = selected {
        pay.spend
            .iter()
            .fold(RulesInteger::from(0), |acc, s| acc.plus(&s.amount))
    } else {
        ManaType::ALL
            .into_iter()
            .fold(RulesInteger::from(0), |acc, m| acc.plus(&available(m)))
    };
    let mut total_deficit = cost.total().minus(&total_supplied).max(0.into());
    for (&mana_type, life_costs) in discounts {
        if life_costs.is_empty() {
            continue;
        }
        let Some(req_amt) = cost.required.get(&mana_type).cloned() else {
            continue;
        };
        if !req_amt.is_positive() {
            continue;
        }
        let max_sub = RulesInteger::from_usize(life_costs.len());
        let have = supply(mana_type);
        let direct_shortfall = req_amt.minus(&have).max(0.into()).min(max_sub.clone());
        let after_direct = req_amt.minus(&direct_shortfall);
        let remaining_cap = max_sub.minus(&direct_shortfall);
        if direct_shortfall.is_positive() {
            total_deficit = total_deficit.minus(&direct_shortfall).max(0.into());
        }
        let extra_for_generic = if total_deficit.is_positive()
            && after_direct.is_positive()
            && remaining_cap.is_positive()
        {
            let take = after_direct.min(total_deficit.clone()).min(remaining_cap);
            total_deficit = total_deficit.minus(&take);
            take
        } else {
            RulesInteger::from(0)
        };
        let total_sub = direct_shortfall.plus(&extra_for_generic);
        if let Some(sub_count) = total_sub.to_usize()
            && sub_count > 0
        {
            let remaining = req_amt.minus(&total_sub);
            if remaining.is_positive() {
                cost.required.insert(mana_type, remaining);
            } else {
                cost.required.remove(&mana_type);
            }
            for &life_cost in life_costs.iter().take(sub_count) {
                total_life = total_life.plus(&RulesInteger::from(i64::from(life_cost)));
            }
        }
    }
    total_life
}

/// Pure validation. The caller alone owns and debits the actual pool after all
/// cast checks succeed. Normalization orders types, never chooses generic spend.
pub(crate) fn prepare_payment(
    cost: &ManaCost,
    selected: Option<&ManaPayment>,
    available: impl Fn(ManaType) -> RulesInteger,
) -> Result<Vec<ManaSpend>, ManaPaymentError> {
    if !cost.valid() {
        return Err(ManaPaymentError::InvalidCost);
    }
    let Some(selected) = selected else {
        let mut residual: RulesInteger = 0.into();
        for mana_type in ManaType::ALL {
            let pool = available(mana_type);
            let required = cost
                .required
                .get(&mana_type)
                .cloned()
                .unwrap_or_else(|| 0.into());
            if pool < required {
                return Err(ManaPaymentError::InsufficientMana);
            }
            residual = residual.plus(&pool.minus(&required));
        }
        if residual < cost.generic {
            return Err(ManaPaymentError::InsufficientMana);
        }
        if cost.generic.is_positive() {
            return Err(ManaPaymentError::PaymentRequired);
        }
        return Ok(cost
            .required
            .iter()
            .filter(|(_, amount)| amount.is_positive())
            .map(|(&mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.clone(),
            })
            .collect());
    };
    let mut spend = BTreeMap::new();
    for entry in &selected.spend {
        if !entry.amount.is_positive() {
            return Err(ManaPaymentError::NonPositiveSpend);
        }
        if spend
            .insert(entry.mana_type, entry.amount.clone())
            .is_some()
        {
            return Err(ManaPaymentError::DuplicateType);
        }
    }
    for (&mana_type, required) in &cost.required {
        if spend.get(&mana_type).cloned().unwrap_or_else(|| 0.into()) < *required {
            return Err(ManaPaymentError::MissingRequired);
        }
    }
    let total = spend
        .values()
        .fold(RulesInteger::from(0), |sum, amount| sum.plus(amount));
    if total != cost.total() {
        return Err(ManaPaymentError::WrongTotal);
    }
    for (&mana_type, amount) in &spend {
        if *amount > available(mana_type) {
            return Err(ManaPaymentError::InsufficientMana);
        }
    }
    Ok(spend
        .into_iter()
        .map(|(mana_type, amount)| ManaSpend { mana_type, amount })
        .collect())
}

#[cfg(test)]
mod predicate_tests {
    use super::*;
    use crate::program::{CardType, Supertype};

    #[test]
    fn mana_spend_predicate_canonicalization_is_deterministic_and_deduplicates() {
        let clause_a = SpellManaClause {
            card_type: Some(CardType::Creature),
            ..Default::default()
        };
        let clause_b = SpellManaClause {
            supertype: Some(Supertype::Legendary),
            ..Default::default()
        };
        let mut p1 = ManaSpendPredicate {
            spell_clauses: vec![clause_b, clause_a, clause_b],
            ..Default::default()
        };
        let mut p2 = ManaSpendPredicate {
            spell_clauses: vec![clause_a, clause_b],
            ..Default::default()
        };
        p1.canonicalize();
        p2.canonicalize();
        assert_eq!(p1, p2);
        assert_eq!(p1.spell_clauses.len(), 2);
    }

    #[test]
    fn mana_spend_predicate_flags_and_special_actions_match_contract() {
        let empty = ManaSpendPredicate::default();
        assert!(!empty.is_non_empty());

        let jegantha = ManaSpendPredicate {
            allow_any_spell: true,
            allow_any_ability: true,
            disallow_generic: true,
            ..Default::default()
        };
        let r = ManaRestriction::Predicate(jegantha);
        assert!(r.disallows_generic());
        assert!(!r.makes_spell_uncounterable());

        let face_up = ManaSpendPredicate {
            special_actions: BTreeSet::from([ManaSpecialAction::TurnFaceUp]),
            makes_spell_uncounterable: true,
            ..Default::default()
        };
        let r2 = ManaRestriction::Predicate(face_up);
        assert!(r2.makes_spell_uncounterable());
        assert!(r2.permits_special_action(ManaSpecialAction::TurnFaceUp));
        assert!(r2.permits_special_action(ManaSpecialAction::TurnCreatureFaceUp));
        assert!(!r2.permits_special_action(ManaSpecialAction::Foretell));
    }

    #[test]
    fn mana_spend_rider_converts_cleanly_to_spend_effect_and_unrestricted_predicate() {
        use crate::characteristics::KeywordAbility;
        use crate::program::{CardTypeMask, ManaValueFilter, ObjectClause, ObjectFilter};

        let boseiju_rider = ManaSpendRider {
            spell_clauses: vec![
                SpellManaClause {
                    card_type: Some(CardType::Sorcery),
                    ..Default::default()
                },
                SpellManaClause {
                    card_type: Some(CardType::Instant),
                    ..Default::default()
                },
            ],
            kind: ManaSpendRiderKind::CantBeCountered,
        };
        let pred = ManaSpendPredicate::from_spend_rider(boseiju_rider);
        assert!(pred.is_non_empty());
        assert!(pred.is_unrestricted_rider_only());
        assert!(pred.allow_any_spell);
        assert!(pred.allow_any_ability);
        assert!(pred.special_actions.contains(&ManaSpecialAction::Foretell));
        let effect = pred
            .spend_rider
            .as_ref()
            .and_then(ManaSpendRider::to_spend_effect)
            .expect("boseiju rider must convert to ManaSpendEffect");
        assert!(matches!(
            effect,
            ManaSpendEffect::CantBeCountered(ObjectFilter::Either(_, _))
        ));

        let gilanra_rider = ManaSpendRider {
            spell_clauses: vec![SpellManaClause {
                min_mana_value: Some(6),
                ..Default::default()
            }],
            kind: ManaSpendRiderKind::CastDraw { amount: 1 },
        };
        assert_eq!(
            gilanra_rider.to_spend_effect(),
            Some(ManaSpendEffect::CastDraw {
                filter: ObjectFilter::Clause(ObjectClause {
                    mana_value: ManaValueFilter::AtLeast(6),
                    ..ObjectClause::any()
                }),
                amount: 1,
            })
        );

        let foundry_rider = ManaSpendRider {
            spell_clauses: vec![
                SpellManaClause {
                    card_type: Some(CardType::Instant),
                    max_mana_value: Some(3),
                    ..Default::default()
                },
                SpellManaClause {
                    card_type: Some(CardType::Sorcery),
                    max_mana_value: Some(3),
                    ..Default::default()
                },
            ],
            kind: ManaSpendRiderKind::ExileOnResolveLinked { optional: false },
        };
        assert_eq!(
            foundry_rider.to_spend_effect(),
            Some(ManaSpendEffect::ExileOnResolveLinked {
                filter: ObjectFilter::Either(
                    ObjectClause {
                        any_types: CardTypeMask::INSTANT,
                        mana_value: ManaValueFilter::AtMost(3),
                        ..ObjectClause::any()
                    },
                    ObjectClause {
                        any_types: CardTypeMask::SORCERY,
                        mana_value: ManaValueFilter::AtMost(3),
                        ..ObjectClause::any()
                    },
                ),
                optional: false,
            })
        );

        let haste_rider = ManaSpendRider {
            spell_clauses: vec![SpellManaClause {
                card_type: Some(CardType::Creature),
                ..Default::default()
            }],
            kind: ManaSpendRiderKind::GrantKeyword {
                keyword: KeywordAbility::Haste,
                until_end_of_turn: true,
            },
        };
        assert!(matches!(
            haste_rider.to_spend_effect(),
            Some(ManaSpendEffect::GrantKeyword {
                keyword: KeywordAbility::Haste,
                until_end_of_turn: true,
                ..
            })
        ));

        let zero_draw = ManaSpendRider {
            spell_clauses: vec![],
            kind: ManaSpendRiderKind::CastDraw { amount: 0 },
        };
        assert_eq!(zero_draw.to_spend_effect(), None);
    }
}
