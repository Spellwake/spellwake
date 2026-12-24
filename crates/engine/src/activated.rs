//! Authored non-mana abilities on battlefield and hand sources.
//! The executor shares existing costs, targets, stack payloads and resolution.
use crate::{
    effects::EffectWindow,
    mana::{ManaCost, ManaPaymentRecord},
    object_identity::{GameObject, ObjectId},
    priority::SeatId,
    program::ExecutableBody,
    stack_window::StackEntryId,
};

/// One demand in an ordered price. Revealing leaves the same object
/// available to later demands, but cannot use a previously removed object.
#[derive(Debug, Clone, Copy)]
pub struct ObjectDemand<'a, T> {
    pub candidates: &'a [T],
    pub count: usize,
    pub reveal: bool,
}

/// Assign distinct resources by iterative augmenting paths. The caller
/// supplies the resource identity (e.g. tap vs. remove for a combat cost).
pub(crate) fn assign_distinct<K: Ord + Copy, I: Iterator<Item = K>>(
    count: usize,
    candidates: impl Fn(usize) -> I,
) -> Option<Vec<K>> {
    use std::collections::{BTreeMap, VecDeque};
    let mut assigned = BTreeMap::<K, usize>::new();
    let mut result = vec![None; count];
    for start in 0..count {
        let mut previous = BTreeMap::new();
        let mut queue = VecDeque::from([start]);
        let (mut row, mut key) = 'search: loop {
            let index = queue.pop_front()?;
            for key in candidates(index) {
                if let Some(&other) = assigned.get(&key) {
                    if let std::collections::btree_map::Entry::Vacant(entry) = previous.entry(other)
                    {
                        entry.insert((index, key));
                        queue.push_back(other);
                    }
                } else {
                    break 'search (index, key);
                }
            }
        };
        loop {
            assigned.insert(key, row);
            result[row] = Some(key);
            let Some(parent) = previous.remove(&row) else {
                break;
            };
            (row, key) = parent;
        }
    }
    result.into_iter().collect()
}

/// Find one payment in printed order. Solve all removals together and
/// branch only on a reveal which cannot share its objects with an earlier
/// removal. No permutations of equivalent removal slots are generated.
pub fn object_payment<T: Ord + Clone>(steps: &[ObjectDemand<'_, T>]) -> Option<Vec<T>> {
    use crate::targets::{TargetSearch, TargetSearchSlot, TargetSearchStep};
    use std::collections::BTreeSet;
    let mut rows = Vec::new();
    let mut reveals = Vec::new();
    let mut available = BTreeSet::<&T>::new();
    for (i, step) in steps.iter().enumerate() {
        if step.count > step.candidates.len() {
            return None;
        }
        if step.reveal {
            if !rows.is_empty() {
                reveals.push(i);
            }
        } else {
            available.extend(step.candidates);
            rows.extend(std::iter::repeat_n(i, step.count));
            if rows.len() > available.len() {
                return None;
            }
        }
    }
    let solve = |reserved: &[BTreeSet<&T>]| {
        let until_steps = &reveals;
        let assigned = assign_distinct(rows.len(), |row| {
            let i = rows[row];
            steps[i].candidates.iter().filter(move |card| {
                !reserved
                    .iter()
                    .zip(until_steps)
                    .any(|(set, &until)| i < until && set.contains(*card))
            })
        })?;
        let mut spent = BTreeSet::<&T>::new();
        let mut payment = Vec::new();
        let mut cards = assigned.into_iter();
        for step in steps {
            if step.reveal {
                let mut seen = BTreeSet::new();
                let mut choices = step
                    .candidates
                    .iter()
                    .filter(|c| !spent.contains(*c) && seen.insert(*c));
                for _ in 0..step.count {
                    payment.push(choices.next()?.clone());
                }
            } else {
                for _ in 0..step.count {
                    let card = cards.next()?;
                    spent.insert(card);
                    payment.push(card.clone());
                }
            }
        }
        Some(payment)
    };
    if let Some(first) = solve(&[]) {
        return Some(first);
    }
    if reveals.is_empty() {
        return None;
    }
    // A single reveal at the end is just another set of exclusive slots.
    // Check every such prefix first, also rejecting impossible overlap
    // without walking any combinations of the preceding removal slots.
    assign_distinct(rows.len(), |r| steps[rows[r]].candidates.iter())?;
    for &i in &reveals {
        let n = rows.partition_point(|&row| row < i);
        let mut before = rows[..n].to_vec();
        before.extend(std::iter::repeat_n(i, steps[i].count));
        let matched = assign_distinct(before.len(), |r| steps[before[r]].candidates.iter())?;
        if reveals.len() == 1 && n == rows.len() {
            return solve(&[matched[n..].iter().copied().collect()]);
        }
    }
    let mut search = TargetSearch::new(reveals.iter().map(|&i| TargetSearchSlot {
        minimum: steps[i].count,
        maximum: steps[i].count,
        candidates: steps[i].candidates.len(),
    }));
    loop {
        match search.step(|_, _| true) {
            TargetSearchStep::Exhausted => return None,
            TargetSearchStep::Pending => (),
            TargetSearchStep::Assignment => {
                let reserved = search
                    .picks()
                    .iter()
                    .zip(&reveals)
                    .map(|(picks, &i)| picks.iter().map(|&j| &steps[i].candidates[j]).collect())
                    .collect::<Vec<_>>();
                if let Some(payment) = solve(&reserved) {
                    return Some(payment);
                }
            }
        }
    }
}

#[cfg(test)]
mod payment_tests {
    use super::*;
    #[test]
    fn overlapping_payments_retain_late_only_objects_and_ordered_reveals() {
        let all = (0..40).collect::<Vec<_>>();
        let mut rows = [
            ObjectDemand {
                candidates: &all,
                count: 20,
                reveal: false,
            },
            ObjectDemand {
                candidates: &all[..20],
                count: 20,
                reveal: false,
            },
        ];
        let paid = object_payment(&rows).unwrap();
        assert!(paid[..20].iter().all(|&v| v >= 20));
        assert_eq!(&paid[20..], &all[..20]);
        rows[0].count = 21;
        assert_eq!(object_payment(&rows), None);
        let step = |candidates, reveal| ObjectDemand {
            candidates,
            count: 1,
            reveal,
        };
        let mut mixed = [step(&[1, 2], false), step(&[1], true), step(&[1, 2], false)];
        assert_eq!(object_payment(&mixed), Some(vec![2, 1, 1]));
        mixed[2] = step(&[2], false);
        assert_eq!(object_payment(&mixed), None);
    }
}

/// Dynamic mana cost equal to the printed mana cost of a referenced object
/// (e.g. Back from the Brink, Merseine).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ObjectManaCostSource {
    /// Printed mana cost of the card exiled as part of this ability's activation cost.
    ExiledCostCard,
    /// Printed mana cost of the permanent this Aura/Equipment is attached to.
    EnchantedObject,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ActivatedAbilityId(pub u64);

/// Printed restriction on activating this particular ability (CR 602.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivationRestriction {
    /// Any player can activate this battlefield ability and pays its mana cost.
    AnyPlayer,
    /// Only opponents of this permanent's controller may activate this battlefield ability.
    OnlyOpponents,
    /// CR 113.6m: Activate only while this card is in exile owned by the activator (e.g. Torrent Elemental).
    OnlyFromExile,
    /// CR 113.6m: Activate only while this card is in the command zone owned by the activator (e.g. Derevi, Empyrial Tactician).
    OnlyFromCommandZone,
    /// CR 113.6m: Activate only while this card is in the activator's hand (e.g. Urban Retreat, Red Herring).
    OnlyFromHand,
    /// Activate while this card is in any zone (e.g. Shellephant).
    AnyZone,
    /// Tabletop Honor System: activate only during daytime (sunrise to sunset) or nighttime (sunset to sunrise) (e.g. Syr Cadian, Knight Owl).
    TabletopHonorTimeOfDay { daytime: bool },
    /// CR 113.6m: Activate only while this spell is on the stack (e.g. Lightning Storm).
    OnlyFromStack,
    /// Un-set (`_____`): Activate from any zone at any time.
    AnywhereAnytime,
    /// Activate only as a sorcery.
    Sorcery,
    /// CR 605.3a: Activate only as an instant (requires priority; cannot activate during mana payment).
    Instant,
    /// Only the player resolved by `ResolvingPlayer` (e.g. source owner, enchanted permanent's controller, or defending player) may activate this ability.
    OnlyPlayer(crate::program::ResolvingPlayer),
    /// Activate on your turn before the declare attackers step begins.
    OwnTurnBeforeAttackers,
    /// Activate only during your turn.
    DuringYourTurn,
    /// Activate at most `n` times each turn (CR 602.5b). `MaxPerTurn(1)` is once each turn.
    MaxPerTurn(u8),
    /// Activate at most as many times each turn as a dynamically evaluated value expression
    /// (CR 602.5b, e.g. Withering Wisps).
    MaxPerTurnValue(Box<crate::program::ValueExpr>),
    /// CR 702.180 Exhaust: activate each exhaust ability only once per permanent instance.
    Exhaust,
    /// CR 702.193. Activate once; reduce the mana cost if this permanent entered this turn.
    PowerUp,
    /// Reduce the generic payment once per controlled legendary creature or planeswalker.
    DiscountLegendaryCreaturesAndPlaneswalkers,
    /// Spend only mana of this type to activate this ability (e.g. Crypt Rats).
    OnlySpendManaType(crate::mana::ManaType),
    /// Spend only mana of the color chosen as this permanent entered (e.g. Throne of Eldraine).
    OnlySpendEntryChosenColor,
    /// Activate only if announced X is strictly greater than zero.
    XNonZero,
    /// This activated ability cannot be copied while on the stack (CR 707.10, e.g. Gogo, Master of Mimicry).
    CantBeCopied,
    /// Activate only if announced X equals this world-evaluable value expression
    /// evaluated from some opponent's perspective (e.g. Bargaining Table).
    XEqualsAnyOpponentValue(Box<crate::program::ValueExpr>),
    /// Activate only if announced X equals `multiplier` times the mana value of the ability's
    /// first target spell or object (CR 602.2b / CR 202.3e; e.g. Reflecting Mirror).
    XEqualsTargetManaValue { multiplier: u8 },
    /// CR 702.142 Boast: activate only if this creature attacked this turn and only once each turn.
    Boast,
    /// Activate only if a composable [`crate::toolbox::ConditionExpr`] evaluates true at activation time.
    Condition(Box<crate::toolbox::ConditionExpr>),
    /// Add dynamically evaluated generic mana to this ability's activation cost (e.g. Bludgeon Brawl's equip {X}).
    ExtraGenericMana(Box<crate::program::ValueExpr>),
    /// Convoke-style activation cost payment: for each mana in this ability's activation cost,
    /// the activator may tap an untapped matching permanent they control rather than pay that mana
    /// (e.g. Heirloom Epic).
    TapToPayMana(Box<crate::program::ObjectFilter>),
    /// Activate only if every sub-restriction is satisfied.
    All(Vec<ActivationRestriction>),
}

impl ActivationRestriction {
    /// Construct a once-each-turn restriction (`MaxPerTurn(1)`).
    #[must_use]
    pub const fn once_each_turn() -> Self {
        Self::MaxPerTurn(1)
    }

    /// Construct a condition-gated activation restriction.
    #[must_use]
    pub fn condition(cond: crate::toolbox::ConditionExpr) -> Self {
        Self::Condition(Box::new(cond))
    }

    /// Tightest per-turn activation cap imposed by this restriction, if any.
    #[must_use]
    pub fn max_per_turn(&self) -> Option<u8> {
        match self {
            Self::Boast => Some(1),
            Self::MaxPerTurn(limit) => Some(*limit),
            Self::All(items) => items.iter().filter_map(Self::max_per_turn).min(),
            _ => None,
        }
    }

    /// Whether this restriction imposes any per-turn activation cap.
    #[must_use]
    pub fn has_turn_activation_cap(&self) -> bool {
        match self {
            Self::Boast | Self::MaxPerTurn(_) | Self::MaxPerTurnValue(_) => true,
            Self::All(items) => items.iter().any(Self::has_turn_activation_cap),
            _ => false,
        }
    }

    /// Whether this restriction imposes a once-per-turn activation cap.
    #[must_use]
    pub fn has_once_each_turn(&self) -> bool {
        match self {
            Self::MaxPerTurn(1) | Self::Boast => true,
            Self::All(items) => items.iter().any(Self::has_once_each_turn),
            _ => false,
        }
    }

    /// Whether this restriction represents a boast ability (CR 702.142).
    #[must_use]
    pub fn is_boast(&self) -> bool {
        match self {
            Self::Boast => true,
            Self::All(items) => items.iter().any(Self::is_boast),
            _ => false,
        }
    }

    /// Whether this restriction imposes a once-per-game / exhaust activation cap.
    #[must_use]
    pub fn has_exhaust(&self) -> bool {
        match self {
            Self::Exhaust | Self::PowerUp => true,
            Self::All(items) => items.iter().any(Self::has_exhaust),
            _ => false,
        }
    }

    /// Whether this restriction is specifically the Exhaust keyword (CR 702.180), excluding Power-Up.
    #[must_use]
    pub fn is_exhaust_keyword(&self) -> bool {
        match self {
            Self::Exhaust => true,
            Self::All(items) => items.iter().any(Self::is_exhaust_keyword),
            _ => false,
        }
    }

    /// Whether this activated ability cannot be copied while on the stack.
    #[must_use]
    pub fn is_cant_be_copied(&self) -> bool {
        match self {
            Self::CantBeCopied => true,
            Self::All(items) => items.iter().any(Self::is_cant_be_copied),
            _ => false,
        }
    }

    /// Whether any player may activate this ability.
    #[must_use]
    pub fn is_any_player(&self) -> bool {
        match self {
            Self::AnyPlayer => true,
            Self::All(items) => items.iter().any(Self::is_any_player),
            _ => false,
        }
    }

    /// Whether only opponents of the permanent's controller may activate this ability.
    #[must_use]
    pub fn is_only_opponents(&self) -> bool {
        match self {
            Self::OnlyOpponents => true,
            Self::All(items) => items.iter().any(Self::is_only_opponents),
            _ => false,
        }
    }

    pub fn is_only_from_exile(&self) -> bool {
        match self {
            Self::OnlyFromExile => true,
            Self::All(items) => items.iter().any(Self::is_only_from_exile),
            _ => false,
        }
    }

    /// Whether this ability can only be activated while its source card is in the command zone (CR 113.6m).
    #[must_use]
    pub fn is_only_from_command_zone(&self) -> bool {
        match self {
            Self::OnlyFromCommandZone => true,
            Self::All(items) => items.iter().any(Self::is_only_from_command_zone),
            _ => false,
        }
    }

    /// Whether this ability can only be activated while its source card is in the activator's hand (CR 113.6m).
    #[must_use]
    pub fn is_only_from_hand(&self) -> bool {
        match self {
            Self::OnlyFromHand => true,
            Self::All(items) => items.iter().any(Self::is_only_from_hand),
            _ => false,
        }
    }

    /// Whether this ability can be activated while its source is in any zone (e.g. Shellephant).
    #[must_use]
    pub fn is_any_zone(&self) -> bool {
        match self {
            Self::AnyZone => true,
            Self::All(items) => items.iter().any(Self::is_any_zone),
            _ => false,
        }
    }

    /// Whether this ability can only be activated while its source spell is on the stack (CR 113.6m).
    #[must_use]
    pub fn is_only_from_stack(&self) -> bool {
        match self {
            Self::OnlyFromStack => true,
            Self::All(items) => items.iter().any(Self::is_only_from_stack),
            _ => false,
        }
    }

    /// Whether this ability can be activated from any zone at any time (`_____`).
    #[must_use]
    pub fn is_anywhere_anytime(&self) -> bool {
        match self {
            Self::AnywhereAnytime => true,
            Self::All(items) => items.iter().any(Self::is_anywhere_anytime),
            _ => false,
        }
    }

    /// Return the specific resolving player permitted to activate this ability, if restricted.
    #[must_use]
    pub fn only_player(&self) -> Option<crate::program::ResolvingPlayer> {
        match self {
            Self::OnlyPlayer(rp) => Some(*rp),
            Self::All(items) => items.iter().find_map(Self::only_player),
            _ => None,
        }
    }

    /// Whether this restriction includes the Power-Up activation discount/cap.
    #[must_use]
    pub fn has_power_up(&self) -> bool {
        match self {
            Self::PowerUp => true,
            Self::All(items) => items.iter().any(Self::has_power_up),
            _ => false,
        }
    }

    /// Whether this restriction includes the legendary creatures/planeswalkers activation discount.
    #[must_use]
    pub fn has_legendary_discount(&self) -> bool {
        match self {
            Self::DiscountLegendaryCreaturesAndPlaneswalkers => true,
            Self::All(items) => items.iter().any(Self::has_legendary_discount),
            _ => false,
        }
    }

    /// Return the dynamic extra generic mana expression if this restriction adds one.
    #[must_use]
    pub fn extra_generic_mana(&self) -> Option<&crate::program::ValueExpr> {
        match self {
            Self::ExtraGenericMana(expr) => Some(expr),
            Self::All(items) => items.iter().find_map(Self::extra_generic_mana),
            _ => None,
        }
    }

    /// Return the permanent filter for Convoke-style tap-to-pay-mana activation payment, if any.
    #[must_use]
    pub fn tap_to_pay_mana_filter(&self) -> Option<&crate::program::ObjectFilter> {
        match self {
            Self::TapToPayMana(filter) => Some(filter),
            Self::All(items) => items.iter().find_map(Self::tap_to_pay_mana_filter),
            _ => None,
        }
    }

    /// Validate vocabulary references and unbound condition operands.
    pub(crate) fn validate(
        &self,
        vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
    ) -> Result<(), crate::program::DefinitionError> {
        match self {
            Self::MaxPerTurn(0) => Err(crate::program::DefinitionError::InvalidInstruction),
            Self::MaxPerTurnValue(expr) => expr
                .validate_vocabulary(vocabulary)
                .map_err(|_| crate::program::DefinitionError::InvalidInstruction),
            Self::TapToPayMana(filter) => filter
                .validate_vocabulary(vocabulary)
                .map_err(|_| crate::program::DefinitionError::InvalidInstruction),
            Self::Condition(cond) => cond.validate_in_context(
                crate::program::BodyContext::Activated {
                    named_counter_cost: false,
                },
                vocabulary,
            ),
            Self::All(items) => {
                if items.is_empty() {
                    return Err(crate::program::DefinitionError::InvalidInstruction);
                }
                for item in items {
                    item.validate(vocabulary)?;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

/// Current-characteristic filter for selected permanent sacrifice costs.
// Preserves `Copy` semantics on `SourceCost` by storing `ObjectFilter` inline.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectedSacrificeFilter {
    Artifact,
    OtherCreature,
    /// An enchantment other than the ability source.
    OtherEnchantment,
    Creature,
    ArtifactOrCreature,
    CreatureOrEnchantment,
    Desert,
    /// The attached permanent that granted this activated ability.
    GrantingPermanent,
    /// A permanent with the selected creature subtype, including kindred permanents.
    Subtype(spellwake_contracts::creature_types::CreatureTypeId),
    /// Any controlled battlefield permanent matching `ObjectFilter`.
    Matching(crate::program::ObjectFilter),
}

/// Life amount paid as part of an activation cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifeCostAmount {
    /// Pay a fixed amount of life.
    Fixed(u16),
    /// Pay one life per distinct color in your commanders' combined color identity.
    CommanderColors,
    /// Pay life equal to the announced value of X.
    ChosenX,
}

/// Counter modification paid on the ability source as an activation cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CounterCostDelta {
    /// Put `n` counters of this kind on the source.
    Add(std::num::NonZeroU8),
    /// Remove `n` counters of this kind from the source.
    Remove(std::num::NonZeroU8),
    /// Remove X counters of this kind from the source (bound to announced X).
    RemoveX,
    /// Remove all counters of this kind from the source (recording how many were removed).
    RemoveAll,
}

/// Permanent filter for tap-permanent activation costs.
// Preserves `Copy` semantics on `SourceCost` by storing `ObjectFilter` inline.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapCostFilter {
    /// A controlled untapped creature.
    Creature,
    /// A controlled untapped artifact.
    Artifact,
    /// A controlled untapped legendary permanent.
    Legendary,
    /// A controlled untapped permanent with the specified creature subtype.
    Subtype(spellwake_contracts::creature_types::CreatureTypeId),
    /// Any controlled untapped battlefield permanent matching `ObjectFilter`.
    Matching(crate::program::ObjectFilter),
}

/// Number of permanents tapped by a tap-permanent activation cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapCostCount {
    /// Tap an exact fixed number of matching permanents.
    Fixed(std::num::NonZeroU8),
    /// Tap X matching permanents; X is bound to the announced count.
    ChosenX,
}

/// Discard mode for an activated ability's discard cost.
// Preserves `Copy` semantics on `SourceCost` by storing `ObjectFilter` inline.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscardCostMode {
    /// Discard one selected card from the activator's hand.
    SelectedOne,
    /// Discard every card in the activator's hand simultaneously.
    WholeHand,
    /// Discard one card matching the announced target spell's mana value.
    MatchingTargetSpellManaValue,
    /// Discard `count` cards matching `filter` from the activator's hand.
    Filtered {
        filter: crate::program::ObjectFilter,
        count: std::num::NonZeroU8,
    },
}

/// Graveyard-card exile policy for an activated ability cost.
// Preserves `Copy` semantics on `SourceCost` by storing `ObjectFilter` inline.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraveyardExileCost {
    /// Exile one creature card from the activator's graveyard, optionally paying its mana cost.
    Creature { pay_mana_cost: bool },
    /// Exile any number (X) of cards from the activator's graveyard.
    AnyCountX,
    /// Exile `count` cards matching `filter` from the activator's graveyard.
    Filtered {
        filter: crate::program::ObjectFilter,
        count: std::num::NonZeroU8,
    },
    /// Exile any number of cards matching `filter` from the activator's graveyard whose mana costs
    /// contain at least `min_symbols` mana symbols of any color in `colors` (e.g. Baron Helmut Zemo).
    FilteredWithMinColorSymbols {
        filter: crate::program::ObjectFilter,
        colors: crate::program::ColorMask,
        min_symbols: u16,
    },
}

/// Hand discard-self keyword action (CR 702.29 / 702.53 / 702.77 / Channel).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HandDiscardKeyword {
    Cycling,
    Transmute,
    Reinforce,
    Channel,
}

/// Orthogonal physical/non-mana cost paid when activating an ability.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceCost {
    /// Only the separately represented mana cost is paid; no physical source change.
    None,
    /// Tap the ability source.
    Tap,
    /// Sacrifice the ability source.
    Sacrifice,
    /// Tap and sacrifice the ability source as one atomic activation cost.
    TapSacrifice,
    /// Exile the ability source from the battlefield (optionally tapping first) or graveyard.
    Exile {
        tap_source: bool,
        from_graveyard: bool,
    },
    /// Pay life, optionally tapping the source and/or sacrificing a selected permanent.
    PayLife {
        amount: LifeCostAmount,
        tap_source: bool,
        sacrifice: Option<SelectedSacrificeFilter>,
    },
    /// Pay the announced X generic mana once per printed X symbol, optionally tapping the source or activating from graveyard.
    GenericX {
        symbols: u8,
        tap_source: bool,
        from_graveyard: bool,
    },
    /// Add or remove counters on the ability source, optionally tapping and/or sacrificing it.
    Counter {
        kind: crate::effects::CounterKind,
        delta: CounterCostDelta,
        tap_source: bool,
        sacrifice_source: bool,
    },
    /// Tap controlled untapped permanents matching `filter`, optionally also tapping the source.
    TapPermanents {
        filter: TapCostFilter,
        count: TapCostCount,
        tap_source: bool,
        exclude_source: bool,
    },
    /// Sacrifice selected controlled permanents, optionally tapping the source or activating from graveyard.
    SacrificeSelected {
        filter: SelectedSacrificeFilter,
        count: u8,
        tap_source: bool,
        from_graveyard: bool,
    },
    /// Discard cards from the activator's hand, optionally tapping and/or sacrificing the source.
    Discard {
        mode: DiscardCostMode,
        tap_source: bool,
        sacrifice_source: bool,
    },
    /// Exile cards from the activator's graveyard, optionally tapping the source.
    ExileGraveyard {
        filter: GraveyardExileCost,
        tap_source: bool,
    },
    /// Mill cards from the activator's library as an activation cost, optionally tapping the source.
    Mill {
        count: std::num::NonZeroU8,
        tap_source: bool,
    },
    /// Discard this card from its owner's hand to pay a keyword ability cost.
    HandDiscardSelf(HandDiscardKeyword),
    /// Activate this ability while its source is in its owner's graveyard (optionally Unearth).
    GraveyardSelf { unearth: bool },
    /// Activate from graveyard by discarding cards from hand (e.g., Haunted Dead).
    GraveyardDiscard { mode: DiscardCostMode },
    /// Activate from graveyard by exiling other cards from your graveyard (e.g., Postmortem Professor).
    GraveyardExileOther { filter: GraveyardExileCost },
    /// Activate from graveyard by paying life.
    GraveyardPayLife { amount: LifeCostAmount },
    /// Reveal the source in hand (or command zone for commander ninjutsu) and return an unblocked attacker.
    Ninjutsu { from_command: bool },
    /// Pay energy counters from the activator's energy pool, optionally tapping the source.
    PayEnergy { amount: u16, tap_source: bool },
    /// Untap the ability source as a cost (`{Q}`, CR 107.1q).
    Untap,
    /// Return the ability source from the battlefield to its owner's hand, optionally tapping first.
    ReturnSelfToHand { tap_source: bool },
    /// Crew, Saddle, or Station power-contributor cost.
    Power { kind: PowerAbility, minimum: u64 },
}

impl SourceCost {
    /// Whether paying this source cost moves any card to or from a library (CR 605.1a, 2026-09-25).
    #[must_use]
    pub const fn moves_library_cards(self) -> bool {
        matches!(self, Self::Mill { .. })
    }

    /// Whether paying this cost requires tapping the ability source (and therefore checks summoning sickness).
    #[must_use]
    pub const fn taps_source(self) -> bool {
        matches!(
            self,
            Self::Tap
                | Self::TapSacrifice
                | Self::Exile {
                    tap_source: true,
                    ..
                }
                | Self::PayLife {
                    tap_source: true,
                    ..
                }
                | Self::GenericX {
                    tap_source: true,
                    ..
                }
                | Self::Counter {
                    tap_source: true,
                    ..
                }
                | Self::TapPermanents {
                    tap_source: true,
                    ..
                }
                | Self::SacrificeSelected {
                    tap_source: true,
                    ..
                }
                | Self::Discard {
                    tap_source: true,
                    ..
                }
                | Self::ExileGraveyard {
                    tap_source: true,
                    ..
                }
                | Self::Mill {
                    tap_source: true,
                    ..
                }
                | Self::PayEnergy {
                    tap_source: true,
                    ..
                }
                | Self::ReturnSelfToHand { tap_source: true }
        )
    }

    /// Whether the source must be tapped as a separate status step before moving objects or sacrificing.
    #[must_use]
    pub const fn taps_source_before_move(self) -> bool {
        matches!(
            self,
            Self::TapSacrifice
                | Self::Exile {
                    tap_source: true,
                    ..
                }
                | Self::Counter {
                    tap_source: true,
                    sacrifice_source: true,
                    ..
                }
                | Self::SacrificeSelected {
                    tap_source: true,
                    ..
                }
                | Self::Discard {
                    tap_source: true,
                    ..
                }
                | Self::ExileGraveyard {
                    tap_source: true,
                    ..
                }
                | Self::Mill {
                    tap_source: true,
                    ..
                }
                | Self::ReturnSelfToHand { tap_source: true }
        )
    }

    /// Whether this ability is activated from its owner's graveyard.
    #[must_use]
    pub const fn is_from_graveyard(self) -> bool {
        matches!(
            self,
            Self::GraveyardSelf { .. }
                | Self::GraveyardDiscard { .. }
                | Self::GraveyardExileOther { .. }
                | Self::GraveyardPayLife { .. }
                | Self::Exile {
                    from_graveyard: true,
                    ..
                }
                | Self::SacrificeSelected {
                    from_graveyard: true,
                    ..
                }
                | Self::GenericX {
                    from_graveyard: true,
                    ..
                }
        )
    }

    /// Whether this cost sacrifices the ability source itself.
    #[must_use]
    pub const fn sacrifices_source(self) -> bool {
        matches!(
            self,
            Self::Sacrifice
                | Self::TapSacrifice
                | Self::Counter {
                    sacrifice_source: true,
                    ..
                }
                | Self::Discard {
                    sacrifice_source: true,
                    ..
                }
        )
    }

    /// Whether this cost exiles the ability source itself.
    #[must_use]
    pub const fn exiles_source(self) -> bool {
        matches!(self, Self::Exile { .. })
    }

    /// Whether this cost returns the ability source to its owner's hand.
    #[must_use]
    pub const fn returns_source_to_hand(self) -> bool {
        matches!(self, Self::ReturnSelfToHand { .. })
    }

    /// Whether this cost untaps the ability source (`{Q}`).
    #[must_use]
    pub const fn untaps_source(self) -> bool {
        matches!(self, Self::Untap)
    }

    /// Energy counters paid as part of this cost, if any.
    #[must_use]
    pub const fn energy_cost(self) -> Option<u16> {
        match self {
            Self::PayEnergy { amount, .. } => Some(amount),
            _ => None,
        }
    }

    /// Whether this cost expects `ActivationOrigin::Contributors`.
    #[must_use]
    pub const fn uses_contributors_origin(self) -> bool {
        matches!(
            self,
            Self::Power { .. }
                | Self::TapPermanents {
                    tap_source: false,
                    exclude_source: false,
                    filter: TapCostFilter::Subtype(_) | TapCostFilter::Legendary,
                    ..
                }
        )
    }

    /// Whether this cost expects `ActivationOrigin::SelectedCost`.
    #[must_use]
    pub const fn uses_selected_cost_origin(self) -> bool {
        matches!(
            self,
            Self::SacrificeSelected { .. }
                | Self::ExileGraveyard { .. }
                | Self::GraveyardExileOther { .. }
                | Self::PayLife {
                    sacrifice: Some(_),
                    ..
                }
                | Self::Discard {
                    mode: DiscardCostMode::SelectedOne
                        | DiscardCostMode::MatchingTargetSpellManaValue
                        | DiscardCostMode::Filtered { .. },
                    ..
                }
                | Self::GraveyardDiscard {
                    mode: DiscardCostMode::SelectedOne
                        | DiscardCostMode::MatchingTargetSpellManaValue
                        | DiscardCostMode::Filtered { .. },
                }
                | Self::TapPermanents { .. } if !self.uses_contributors_origin()
        )
    }

    /// X can also be paid in counters or life, independently of mana.
    #[must_use]
    pub const fn uses_chosen_x(self) -> bool {
        self.generic_x_symbols().is_some()
            || matches!(
                self,
                Self::Counter {
                    delta: CounterCostDelta::RemoveX,
                    ..
                } | Self::PayLife {
                    amount: LifeCostAmount::ChosenX,
                    ..
                } | Self::GraveyardPayLife {
                    amount: LifeCostAmount::ChosenX
                }
            )
    }

    /// Whether this cost pays generic mana for printed X symbols.
    #[must_use]
    pub const fn generic_x_symbols(self) -> Option<u8> {
        match self {
            Self::GenericX { symbols, .. } => Some(symbols),
            _ => None,
        }
    }

    /// Counter modification paid on the ability source, if any.
    #[must_use]
    pub const fn counter_cost(self) -> Option<(crate::effects::CounterKind, CounterCostDelta)> {
        match self {
            Self::Counter { kind, delta, .. } => Some((kind, delta)),
            _ => None,
        }
    }

    /// Power-contributor requirement, if any.
    #[must_use]
    pub const fn power_cost(self) -> Option<(PowerAbility, u64)> {
        match self {
            Self::Power { kind, minimum } => Some((kind, minimum)),
            _ => None,
        }
    }

    /// Whether this cost is ninjutsu or commander ninjutsu.
    #[must_use]
    pub const fn is_ninjutsu(self) -> bool {
        matches!(self, Self::Ninjutsu { .. })
    }

    /// Whether the given source object is in a legal activation zone for ninjutsu.
    #[must_use]
    pub fn can_activate_ninjutsu(self, source: &GameObject, actor: SeatId) -> bool {
        match self {
            Self::Ninjutsu { from_command } => {
                source.zone() == crate::object_identity::ObjectZone::Hand(actor)
                    || (from_command
                        && source.zone() == crate::object_identity::ObjectZone::Command
                        && source.owner() == actor)
            }
            _ => false,
        }
    }

    /// Whether this cost discards the source card from hand.
    #[must_use]
    pub const fn discards_source(self) -> bool {
        matches!(self, Self::HandDiscardSelf(_))
    }

    /// Whether this cost belongs to the historical core activated-ability trace scope.
    #[must_use]
    pub const fn is_core_battlefield_cost(self) -> bool {
        matches!(
            self,
            Self::None | Self::Tap | Self::Sacrifice | Self::TapSacrifice
        )
    }

    /// Canonical kebab-case trace label for diagnostics and reference views.
    #[must_use]
    pub const fn trace_label(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Tap => "tap",
            Self::Sacrifice => "sacrifice",
            Self::TapSacrifice => "tap-sacrifice",
            Self::Exile {
                from_graveyard: true,
                ..
            } => "graveyard-exile",
            Self::Exile {
                tap_source: true, ..
            } => "tap-exile",
            Self::Exile { .. } => "exile",
            Self::PayLife {
                sacrifice: Some(_), ..
            } => "pay-life-sacrifice-other-creature",
            Self::PayLife {
                amount: LifeCostAmount::CommanderColors,
                ..
            } => "tap-pay-commander-colors",
            Self::PayLife {
                tap_source: true, ..
            } => "tap-pay-life",
            Self::PayLife { .. } => "pay-life",
            Self::GenericX {
                tap_source: true, ..
            } => "tap-with-generic-x",
            Self::GenericX { .. } => "pay-generic-x",
            Self::Counter {
                delta: CounterCostDelta::Add(_),
                ..
            } => "tap-put-counter",
            Self::Counter {
                sacrifice_source: true,
                ..
            } => "remove-counters-sacrifice",
            Self::Counter { .. } => "remove-counters",
            Self::TapPermanents {
                count: TapCostCount::ChosenX,
                ..
            } => "tap-source-and-selected-subtype",
            Self::TapPermanents {
                tap_source: true,
                filter: TapCostFilter::Creature,
                ..
            } => "tap-source-and-creatures",
            Self::TapPermanents {
                tap_source: true, ..
            } => "tap-source-and-fixed-subtype",
            Self::TapPermanents {
                filter: TapCostFilter::Artifact,
                ..
            } => "tap-selected-artifacts",
            Self::TapPermanents {
                filter: TapCostFilter::Legendary,
                ..
            } => "tap-legendary-permanent",
            Self::TapPermanents { .. } => "tap-permanent-of-subtype",
            Self::SacrificeSelected {
                from_graveyard: true,
                ..
            } => "graveyard-sacrifice-artifacts",
            Self::SacrificeSelected {
                filter: SelectedSacrificeFilter::GrantingPermanent,
                ..
            } => "tap-sacrifice-grantor",
            Self::SacrificeSelected { .. } => "sacrifice-selected",
            Self::Discard {
                mode: DiscardCostMode::WholeHand,
                ..
            } => "tap-discard-hand",
            Self::Discard {
                mode: DiscardCostMode::MatchingTargetSpellManaValue,
                ..
            } => "discard-matching-spell-mana-value",
            Self::Discard { .. } => "discard-selected",
            Self::ExileGraveyard {
                filter: GraveyardExileCost::AnyCountX,
                ..
            } => "tap-and-exile-x-graveyard-cards",
            Self::ExileGraveyard {
                tap_source: true, ..
            } => "tap-exile-graveyard-creature",
            Self::ExileGraveyard { .. } => "exile-graveyard-creature",
            Self::Mill { .. } => "tap-mill-one",
            Self::HandDiscardSelf(HandDiscardKeyword::Cycling) => "cycle-discard",
            Self::HandDiscardSelf(HandDiscardKeyword::Transmute) => "transmute-discard",
            Self::HandDiscardSelf(HandDiscardKeyword::Reinforce) => "reinforce-discard",
            Self::HandDiscardSelf(HandDiscardKeyword::Channel) => "channel-discard",
            Self::GraveyardSelf { unearth: true } => "unearth",
            Self::GraveyardSelf { unearth: false } => "graveyard-self",
            Self::GraveyardDiscard { .. } => "graveyard-discard",
            Self::GraveyardExileOther { .. } => "graveyard-exile-other",
            Self::GraveyardPayLife { .. } => "graveyard-pay-life",
            Self::Ninjutsu {
                from_command: false,
            } => "ninjutsu",
            Self::Ninjutsu { from_command: true } => "commander_ninjutsu",
            Self::Power {
                kind: PowerAbility::Crew,
                ..
            } => "crew",
            Self::Power {
                kind: PowerAbility::Saddle,
                ..
            } => "saddle",
            Self::Power {
                kind: PowerAbility::Station,
                ..
            } => "station",
            Self::PayEnergy {
                tap_source: true, ..
            } => "tap-pay-energy",
            Self::PayEnergy { .. } => "pay-energy",
            Self::Untap => "untap",
            Self::ReturnSelfToHand { tap_source: true } => "tap-return-self",
            Self::ReturnSelfToHand { tap_source: false } => "return-self",
        }
    }
}
/// Activated keyword with a chosen group of creatures as its entire cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerAbility {
    Crew,
    Saddle,
    Station,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivatedAbility {
    pub id: ActivatedAbilityId,
    pub mana_cost: ManaCost,
    pub source_cost: SourceCost,
    pub body: ExecutableBody,
}
impl ActivatedAbility {
    /// CR 605.1a (2026-09-25): An activated ability is a mana ability if it doesn't require a
    /// target, could add mana to a player's mana pool when it resolves, isn't a loyalty ability,
    /// and its cost and effect don't move any card to or from a library.
    #[must_use]
    pub fn is_mana_ability(&self, is_loyalty: bool) -> bool {
        !is_loyalty
            && !self.body.requires_target()
            && self.body.could_add_mana()
            && !self.source_cost.moves_library_cards()
            && !self.body.moves_library_cards()
    }

    /// Construct the native crew or saddle ability (CR 702.122 and CR 702.171).
    pub fn tap_for_power(id: ActivatedAbilityId, kind: PowerAbility, minimum: u64) -> Self {
        Self {
            id,
            mana_cost: ManaCost::free(),
            source_cost: SourceCost::Power {
                kind,
                minimum: if kind == PowerAbility::Station {
                    0
                } else {
                    minimum
                },
            },
            body: ExecutableBody::new(
                crate::program::BodyTarget::None,
                vec![crate::program::Instruction::MutateObject(Box::new(
                    crate::toolbox::MutateObjectSpec::resolve_power_ability(kind),
                ))],
            ),
        }
    }

    /// Create an instance of ordinary cycling with a fixed mana cost.
    pub fn cycling(id: ActivatedAbilityId, mana_cost: ManaCost) -> Self {
        Self {
            id,
            mana_cost,
            source_cost: SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling),
            body: ExecutableBody::new(
                crate::program::BodyTarget::None,
                vec![crate::program::Instruction::DrawCards(Box::new(
                    crate::toolbox::DrawCardsSpec::simple(
                        crate::toolbox::PlayerSelector::Resolving(
                            crate::program::ResolvingPlayer::Controller,
                        ),
                        crate::program::ValueExpr::Literal(1.into()),
                    ),
                ))],
            ),
        }
    }
    /// Typecycling with the same activation cost and a qualified library search.
    pub fn typecycling(
        id: ActivatedAbilityId,
        mana_cost: ManaCost,
        filter: crate::program::LibrarySearch,
    ) -> Self {
        Self {
            id,
            mana_cost,
            source_cost: SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling),
            body: ExecutableBody::new(
                crate::program::BodyTarget::None,
                vec![crate::program::Instruction::SearchLibrary {
                    filter: Box::new(filter),
                }],
            ),
        }
    }
    /// Reveal this card in hand and bring it into combat when the ability resolves.
    pub fn ninjutsu(id: ActivatedAbilityId, mana_cost: ManaCost) -> Self {
        Self {
            id,
            mana_cost,
            source_cost: SourceCost::Ninjutsu {
                from_command: false,
            },
            body: ExecutableBody::new(
                crate::program::BodyTarget::None,
                vec![crate::program::Instruction::MutateObject(Box::new(
                    crate::toolbox::MutateObjectSpec::ninjutsu(),
                ))],
            ),
        }
    }
    /// Return this card from its owner's graveyard with the effects of unearth.
    pub fn unearth(id: ActivatedAbilityId, mana_cost: ManaCost) -> Self {
        Self {
            id,
            mana_cost,
            source_cost: SourceCost::GraveyardSelf { unearth: true },
            body: ExecutableBody::new(
                crate::program::BodyTarget::None,
                vec![crate::program::Instruction::MutateObject(Box::new(
                    crate::toolbox::MutateObjectSpec::unearth(),
                ))],
            ),
        }
    }
    /// Put the printed number of +1/+1 counters on a target creature.
    pub fn reinforce(
        id: ActivatedAbilityId,
        mana_cost: ManaCost,
        amount: spellwake_contracts::RulesInteger,
    ) -> Self {
        Self {
            id,
            mana_cost,
            source_cost: SourceCost::HandDiscardSelf(HandDiscardKeyword::Reinforce),
            body: ExecutableBody::new(
                crate::program::BodyTarget::SINGLE_CREATURE,
                vec![crate::program::Instruction::MutateObject(Box::new(
                    crate::toolbox::MutateObjectSpec::all(
                        crate::toolbox::ObjectQuery::Targets,
                        crate::toolbox::ObjectMutation::Counters(crate::toolbox::CounterOp::Add {
                            kind: crate::effects::CounterKind::PlusOne,
                            amount: crate::program::ValueExpr::literal(amount),
                        }),
                    ),
                ))],
            ),
        }
    }
    /// Transmute searches for a card with the same mana value as its source.
    pub fn transmute(
        id: ActivatedAbilityId,
        mana_cost: ManaCost,
        source_mana_value: spellwake_contracts::RulesInteger,
    ) -> Self {
        let mut ability = Self::typecycling(
            id,
            mana_cost,
            crate::program::LibrarySearch::to_hand(crate::program::SearchCardMatcher::Any)
                .with_mana_value(crate::program::SearchManaValue::Exact(source_mana_value)),
        );
        ability.source_cost = SourceCost::HandDiscardSelf(HandDiscardKeyword::Transmute);
        ability
    }
    pub(crate) fn valid_cycling_body(&self) -> bool {
        use crate::program::{BodyTarget, Instruction};
        if *self.body.target != BodyTarget::None {
            return false;
        }
        match self.body.instructions.as_slice() {
            [Instruction::SearchLibrary { filter }] => filter.is_typecycling_compatible(),
            [Instruction::DrawCards(spec)] => spec.amount == crate::program::ValueExpr::literal(1),
            _ => false,
        }
    }
}
/// Source zone for an exile cost atom.
/// Activation cost that moves one or more objects (or the source itself) to a specific destination zone
/// (e.g. putting a card from hand on top of library, cards from graveyard on bottom of library,
/// source on bottom of library, or a card exiled with the source into its owner's graveyard).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PutZoneActivationCost {
    pub self_source: bool,
    pub from_linked_exile: bool,
    pub from_zone: CostExileZone,
    pub to_dest: crate::object_identity::ObjectDestination,
    pub count: std::num::NonZeroU8,
    pub filter: Option<crate::program::ObjectFilter>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CostExileZone {
    Battlefield,
    Graveyard,
    /// Deterministically exile the top matching card(s) of the actor's graveyard (CR 404.2).
    GraveyardTopMatching,
    Hand,
    /// Exile from among permanents the actor controls and/or cards in the actor's graveyard (CR 702.167 Craft).
    BattlefieldOrGraveyard,
    /// Exile cards owned by the actor from outside the game (e.g. `Greatest Show in the Multiverse`).
    OutsideTheGame,
}

/// Recipient of a life-gain cost (`ExtraActivationCost::HavePlayerGainLife`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifeGainCostRecipient {
    /// One opponent of the player paying the cost (e.g. Invigorate).
    AnOpponent,
    /// Each other player (e.g. Reverent Silence, Skyshroud Cutter).
    EachOtherPlayer,
    /// The player paying the cost.
    Controller,
}

/// Life amount paid as part of an [`ExtraActivationCost`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtraLifeCost {
    /// Pay a fixed amount of life.
    Fixed(u16),
    /// Pay a fixed amount of life in exact half-units (e.g. `1` = `½` life for `Necro-Impotence`).
    HalfUnits(u16),
    /// Pay one life per distinct color in your commanders' combined color identity.
    CommanderColors,
    /// Pay life equal to the announced value of X.
    ChosenX,
    /// Pay half your life, rounded up.
    HalfRoundedUp,
    /// Pay life equal to a dynamically evaluated `ValueExpr`.
    Expr(Box<crate::program::ValueExpr>),
    /// CR 903.8: Rather than pay {2} for each previous time this spell was cast from the
    /// command zone this game, pay `life` life that many times (e.g. Liesa, Shroud of Dusk).
    CommanderTaxInstead { life: u8, optional: bool },
}

/// Target revealed as an activation cost (`ExtraActivationCost::RevealSource`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RevealCostTarget {
    /// Reveal the ability source from hand as an activation cost.
    SourceFromHand,
    /// Reveal the player secretly chosen for the source permanent.
    ChosenPlayer,
}

/// Source-object state or zone transition paid as an activation cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceActivationCost {
    Untap,
    ReturnToHand,
    Discard,
    Exert,
    /// Choose a creature type as part of casting the spell or activating the ability.
    ChooseCreatureType,
}

/// Additional non-mana cost paid atomically alongside an activated ability's `SourceCost`
/// or as a mandatory additional cost to cast a spell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtraActivationCost {
    TapSource,
    SacrificeSource,
    ExileSource {
        from_graveyard: bool,
        from_hand: bool,
        granting_source: bool,
    },
    SourceAction(SourceActivationCost),
    /// Roll `count` `sides`-sided dice as an activation or additional cast cost (CR 706).
    RollDie {
        sides: std::num::NonZeroU8,
        count: std::num::NonZeroU8,
    },
    /// Tabletop Honor System vocal/physical/social action cost (strictly non-base-format cards).
    TabletopHonorAction {
        prompt: Box<str>,
    },
    /// Unfinity gobble cost (`Pie-Eating Contest`): sacrifice Food tokens and/or perform honor-system
    /// food bites totaling `count` (or chosen `X` when `None`).
    Gobble {
        count: Option<std::num::NonZeroU8>,
    },
    /// Playtest (`Gold Mine`): mark one unmarked checklist node on the source permanent.
    MarkUnmarkedNodeOfSelf,
    PayLife(ExtraLifeCost),
    PayEnergy(crate::program::ValueExpr),
    /// Unsanctioned (`Acornelia, Fashionable Filcher`): pay `ValueExpr` acorn counters (`{A}`).
    PayAcorn(crate::program::ValueExpr),
    /// Unstable (`Socketed Sprocketer`): uninstall a stored die result from the source permanent
    /// (matching `value` when `Some(v)`, or any stored die result when `None`).
    UninstallDieResult {
        value: Option<u16>,
    },
    /// Have an opponent or each other player gain `amount` life as a cost (Invigorate, Reverent Silence, Skyshroud Cutter).
    HavePlayerGainLife {
        recipient: LifeGainCostRecipient,
        amount: u8,
    },
    Mill(std::num::NonZeroU8),
    SourceCounter {
        kind: crate::effects::CounterKind,
        delta: CounterCostDelta,
    },
    RemovePermanentCounters {
        kind: Option<crate::effects::CounterKind>,
        count: Option<std::num::NonZeroU8>,
        all: bool,
        filter: crate::program::ObjectFilter,
    },
    PutPermanentCounters {
        kind: crate::effects::CounterKind,
        count: std::num::NonZeroU8,
        filter: crate::program::ObjectFilter,
    },
    SacrificePermanent {
        filter: crate::program::ObjectFilter,
        count: Option<std::num::NonZeroU8>,
        distinct_names: bool,
        count_expr: Option<Box<crate::program::ValueExpr>>,
    },
    TapPermanent {
        filter: crate::program::ObjectFilter,
        count: Option<std::num::NonZeroU8>,
        exclude_source: bool,
        min_total_power: Option<u16>,
    },
    UntapPermanent {
        filter: crate::program::ObjectFilter,
        count: std::num::NonZeroU8,
        exclude_source: bool,
    },
    BouncePermanent {
        filter: crate::program::ObjectFilter,
        count: Option<std::num::NonZeroU8>,
        exclude_source: bool,
        /// True when this bounce cost is part of `Beam me up {COST}` so permanents with
        /// `StaticRestriction::CantBeBeamedUp` cannot be chosen.
        for_beam_me_up: bool,
        /// When true, permanents under `StaticRestriction::CantBeBeamedUpForGranted`
        /// (e.g. "Scotty can't be beamed up to cast a spell this way") also cannot be chosen.
        for_granted_beam_me_up: bool,
    },
    DiscardCards {
        filter: crate::program::ObjectFilter,
        count: Option<std::num::NonZeroU8>,
        whole_hand: bool,
        random: bool,
        distinct_names: bool,
    },
    RevealHand {
        filter: crate::program::ObjectFilter,
        count: Option<std::num::NonZeroU8>,
        allow_controlled: bool,
        whole_hand: bool,
    },
    /// Choose one object matching `filter` in one of `zones` without moving or tapping it.
    ChooseObject {
        filter: crate::program::ObjectFilter,
        zones: Vec<crate::program::SourceZoneKind>,
    },
    ExileObjects {
        zone: CostExileZone,
        filter: crate::program::ObjectFilter,
        count: Option<std::num::NonZeroU8>,
        exclude_source: bool,
        count_expr: Option<Box<crate::program::ValueExpr>>,
        /// When true, all exiled objects must share at least one card type (CR 702.167, e.g. Eye of Ojer Taq).
        share_card_type: bool,
        /// When true, all exiled objects must have pairwise distinct card names (e.g. Greatest Show in the Multiverse).
        distinct_names: bool,
    },
    CollectEvidence(Box<crate::program::ValueExpr>),
    Forage,
    Waterbend {
        mana: ManaCost,
        x_symbols: u8,
    },
    Blight(Option<std::num::NonZeroU8>),
    ProcessExiledCard,
    Unattach {
        self_source: bool,
    },
    PayMana(ManaCost),
    /// Pay `n` snow mana (`{S}`) using mana produced by snow sources (CR 107.4h).
    PaySnowMana(std::num::NonZeroU8),
    /// Playtest (`Keeper of the Crown`): pay `{L}` mana from legendary sources.
    PayLegendaryMana(std::num::NonZeroU8),
    /// Playtest (`Experiment Five`): pay `{Z}` mana from any source that could produce two or more colors of mana.
    PayMulticolorSourceMana(std::num::NonZeroU8),
    /// Playtest (`Boulder Jockey`): pay `{D}` by giving up remaining land drop(s) this turn.
    PayLandDrop(std::num::NonZeroU8),
    /// Unhinged (`Little Girl`): pay half-mana symbol(s) (`{HW}`, `{HR}`, etc.).
    PayHalfMana {
        mana_type: crate::mana::ManaType,
        count: std::num::NonZeroU8,
    },
    /// Remove `count` (or X when `None`) counters of `kind` (or any when `None`) from among matching permanents.
    RemoveCountersAmong {
        kind: Option<crate::effects::CounterKind>,
        count: Option<std::num::NonZeroU8>,
        filter: crate::program::ObjectFilter,
    },
    /// Exile the top `count` (or X when `None`) cards of the activating player's library.
    ExileTopLibrary {
        count: Option<std::num::NonZeroU8>,
        face_down: bool,
    },
    /// Reveal the ability source from hand or its secretly chosen player as an activation cost.
    RevealSource(RevealCostTarget),
    /// Sacrifice any number of matching controlled permanents (binds X to count sacrificed).
    SacrificeAnyNumber(crate::program::ObjectFilter),
    /// Exile any number of matching objects from `zone` (optionally requiring at least one).
    ExileAnyNumber {
        zone: CostExileZone,
        filter: crate::program::ObjectFilter,
        min_one: bool,
        face_down: bool,
    },
    Either(Box<ExtraActivationCost>, Box<ExtraActivationCost>),
}

impl ExtraActivationCost {
    /// Whether paying this extra activation cost moves any card to or from a library (CR 605.1a, 2026-09-25).
    #[must_use]
    pub fn moves_library_cards(&self) -> bool {
        match self {
            Self::Mill(_) | Self::ExileTopLibrary { .. } => true,
            Self::Either(a, b) => a.moves_library_cards() || b.moves_library_cards(),
            _ => false,
        }
    }

    /// Validate vocabulary references and structural invariants for this cost atom.
    pub(crate) fn validate(
        &self,
        vocabulary: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
    ) -> Result<(), crate::program::DefinitionError> {
        match self {
            Self::SourceCounter { kind, .. } | Self::PutPermanentCounters { kind, .. } => {
                if !kind.is_permanent() {
                    return Err(crate::program::DefinitionError::InvalidInstruction);
                }
                if let Self::PutPermanentCounters { filter, .. } = self {
                    filter.validate_vocabulary(vocabulary)?;
                }
                Ok(())
            }
            Self::RemovePermanentCounters { kind, filter, .. }
            | Self::RemoveCountersAmong { kind, filter, .. } => {
                if let Some(k) = kind
                    && !k.is_permanent()
                {
                    return Err(crate::program::DefinitionError::InvalidInstruction);
                }
                filter.validate_vocabulary(vocabulary)
            }
            Self::DiscardCards { filter, .. } => filter.validate_vocabulary(vocabulary),
            Self::SacrificePermanent {
                filter, count_expr, ..
            }
            | Self::ExileObjects {
                filter, count_expr, ..
            } => {
                filter.validate_vocabulary(vocabulary)?;
                if let Some(expr) = count_expr {
                    expr.validate_world_condition(vocabulary)?;
                }
                Ok(())
            }
            Self::SacrificeAnyNumber(filter)
            | Self::TapPermanent { filter, .. }
            | Self::UntapPermanent { filter, .. }
            | Self::BouncePermanent { filter, .. }
            | Self::RevealHand { filter, .. }
            | Self::ChooseObject { filter, .. }
            | Self::ExileAnyNumber { filter, .. } => filter.validate_vocabulary(vocabulary),
            Self::PayEnergy(expr) | Self::PayAcorn(expr) => {
                if expr.is_chosen_x() {
                    Ok(())
                } else {
                    expr.validate_world_condition(vocabulary)
                }
            }
            Self::PayLife(ExtraLifeCost::Expr(expr)) => {
                if expr.is_chosen_x() {
                    Ok(())
                } else {
                    expr.validate_world_condition(vocabulary)
                }
            }
            Self::Waterbend { mana: cost, .. } | Self::PayMana(cost) => {
                if cost.valid() {
                    Ok(())
                } else {
                    Err(crate::program::DefinitionError::CastingCost)
                }
            }
            Self::CollectEvidence(expr) => expr.validate_vocabulary(vocabulary),
            Self::Either(a, b) => {
                a.validate(vocabulary)?;
                b.validate(vocabulary)
            }
            Self::TapSource
            | Self::SacrificeSource
            | Self::ExileSource { .. }
            | Self::SourceAction(_)
            | Self::RollDie { .. }
            | Self::TabletopHonorAction { .. }
            | Self::Gobble { .. }
            | Self::MarkUnmarkedNodeOfSelf
            | Self::RevealSource(_)
            | Self::PayLife(_)
            | Self::HavePlayerGainLife { .. }
            | Self::PaySnowMana(_)
            | Self::PayLegendaryMana(_)
            | Self::PayMulticolorSourceMana(_)
            | Self::PayLandDrop(_)
            | Self::PayHalfMana { .. }
            | Self::ExileTopLibrary { .. }
            | Self::Mill(_)
            | Self::Forage
            | Self::Blight(_)
            | Self::ProcessExiledCard
            | Self::UninstallDieResult { .. }
            | Self::Unattach { .. } => Ok(()),
        }
    }

    /// Rewrite printed creature-type words when a text-changing effect applies.
    pub(crate) fn rewrite_creature_type(
        &mut self,
        from: spellwake_contracts::creature_types::CreatureTypeId,
        to: spellwake_contracts::creature_types::CreatureTypeId,
    ) {
        match self {
            Self::RemovePermanentCounters { filter, .. }
            | Self::RemoveCountersAmong { filter, .. }
            | Self::PutPermanentCounters { filter, .. }
            | Self::SacrificePermanent { filter, .. }
            | Self::SacrificeAnyNumber(filter)
            | Self::TapPermanent { filter, .. }
            | Self::UntapPermanent { filter, .. }
            | Self::BouncePermanent { filter, .. }
            | Self::DiscardCards { filter, .. }
            | Self::RevealHand { filter, .. }
            | Self::ChooseObject { filter, .. }
            | Self::ExileObjects { filter, .. }
            | Self::ExileAnyNumber { filter, .. } => filter.rewrite_creature_type(from, to),
            Self::PayEnergy(expr) | Self::PayAcorn(expr) => expr.rewrite_creature_type(from, to),
            Self::PayLife(ExtraLifeCost::Expr(expr)) => expr.rewrite_creature_type(from, to),
            Self::Either(a, b) => {
                a.rewrite_creature_type(from, to);
                b.rewrite_creature_type(from, to);
            }
            _ => {}
        }
    }

    /// Whether this cost atom taps the ability source itself.
    #[must_use]
    pub fn taps_source(&self) -> bool {
        matches!(self, Self::TapSource)
    }

    /// Whether this cost atom untaps the ability source itself.
    #[must_use]
    pub fn untaps_source(&self) -> bool {
        matches!(self, Self::SourceAction(SourceActivationCost::Untap))
    }

    /// Whether this cost atom requires activating from the graveyard.
    #[must_use]
    pub fn is_from_graveyard(&self) -> bool {
        matches!(
            self,
            Self::ExileSource {
                from_graveyard: true,
                ..
            }
        )
    }

    /// Whether this cost atom requires activating from hand.
    #[must_use]
    pub fn is_from_hand(&self) -> bool {
        matches!(
            self,
            Self::SourceAction(SourceActivationCost::Discard)
                | Self::RevealSource(RevealCostTarget::SourceFromHand)
                | Self::ExileSource {
                    from_hand: true,
                    ..
                }
        )
    }

    /// Whether this cost atom requires caller-supplied selected objects.
    #[must_use]
    pub fn uses_selected_objects(&self) -> bool {
        match self {
            Self::RemovePermanentCounters { .. }
            | Self::RemoveCountersAmong { .. }
            | Self::PutPermanentCounters { .. }
            | Self::SacrificePermanent { .. }
            | Self::SacrificeAnyNumber(_)
            | Self::TapPermanent { .. }
            | Self::UntapPermanent { .. }
            | Self::BouncePermanent { .. }
            | Self::DiscardCards {
                whole_hand: false,
                random: false,
                ..
            }
            | Self::RevealHand {
                whole_hand: false, ..
            }
            | Self::ChooseObject { .. }
            | Self::ExileObjects {
                zone:
                    CostExileZone::Battlefield
                    | CostExileZone::Graveyard
                    | CostExileZone::Hand
                    | CostExileZone::BattlefieldOrGraveyard
                    | CostExileZone::OutsideTheGame,
                ..
            }
            | Self::ExileAnyNumber { .. }
            | Self::CollectEvidence(_)
            | Self::Forage
            | Self::Waterbend { .. }
            | Self::Blight(_)
            | Self::ProcessExiledCard
            | Self::Unattach { self_source: false } => true,
            Self::Either(a, b) => a.uses_selected_objects() || b.uses_selected_objects(),
            Self::TapSource
            | Self::SacrificeSource
            | Self::ExileSource { .. }
            | Self::SourceAction(_)
            | Self::RollDie { .. }
            | Self::TabletopHonorAction { .. }
            | Self::Gobble { .. }
            | Self::MarkUnmarkedNodeOfSelf
            | Self::RevealSource(_)
            | Self::PayLife(_)
            | Self::PayEnergy(_)
            | Self::PayAcorn(_)
            | Self::UninstallDieResult { .. }
            | Self::HavePlayerGainLife { .. }
            | Self::ExileObjects {
                zone: CostExileZone::GraveyardTopMatching,
                ..
            }
            | Self::PayMana(_)
            | Self::PaySnowMana(_)
            | Self::PayLegendaryMana(_)
            | Self::PayMulticolorSourceMana(_)
            | Self::PayLandDrop(_)
            | Self::PayHalfMana { .. }
            | Self::ExileTopLibrary { .. }
            | Self::Mill(_)
            | Self::SourceCounter { .. }
            | Self::DiscardCards {
                whole_hand: true, ..
            }
            | Self::DiscardCards { random: true, .. }
            | Self::RevealHand {
                whole_hand: true, ..
            }
            | Self::Unattach { self_source: true } => false,
        }
    }

    /// Whether this cost atom introduces a variable X selection.
    #[must_use]
    pub fn uses_chosen_x(&self) -> bool {
        match self {
            Self::RemovePermanentCounters {
                count: None,
                all: false,
                ..
            }
            | Self::RemoveCountersAmong { count: None, .. }
            | Self::SacrificePermanent {
                count: None,
                count_expr: None,
                ..
            }
            | Self::SacrificeAnyNumber(_)
            | Self::BouncePermanent { count: None, .. }
            | Self::TapPermanent {
                count: None,
                min_total_power: None,
                ..
            }
            | Self::ExileObjects {
                count: None,
                count_expr: None,
                ..
            }
            | Self::ExileAnyNumber { .. }
            | Self::ExileTopLibrary { count: None, .. }
            | Self::SourceCounter {
                delta: CounterCostDelta::RemoveX,
                ..
            }
            | Self::PayLife(ExtraLifeCost::ChosenX)
            | Self::DiscardCards {
                count: None,
                whole_hand: false,
                ..
            }
            | Self::RevealHand {
                count: None,
                whole_hand: false,
                ..
            }
            | Self::Blight(None) => true,
            Self::Waterbend { x_symbols, .. } => *x_symbols > 0,
            Self::PayLife(ExtraLifeCost::Expr(expr)) => expr.is_chosen_x(),
            Self::PayEnergy(expr) | Self::PayAcorn(expr) => expr.is_chosen_x(),
            Self::Either(a, b) => a.uses_chosen_x() || b.uses_chosen_x(),
            _ => false,
        }
    }
}

/// Arguments shared by targeted battlefield abilities and cycling in hand.
pub(crate) struct ActivationRequest {
    pub granting_effect: Option<crate::characteristics::EffectInstanceKey>,
    pub chosen_x: Option<spellwake_contracts::RulesInteger>,
    pub source: ObjectId,
    pub ability: ActivatedAbilityId,
    pub origin: ActivationOrigin,
}
/// Typed choices used when announcing a represented activated ability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivationOrigin {
    PermanentTargets(Vec<crate::targets::TargetRef>),
    SelectedCost {
        target: Option<crate::targets::TargetRef>,
        objects: Vec<ObjectId>,
    },
    /// Multi-target or fixed-target activation paired with disjoint selected cost objects.
    SelectedCostWithTargets {
        /// Shares in target order, declared before paying costs.
        target_division: Vec<spellwake_contracts::RulesInteger>,
        targets: Vec<crate::targets::TargetRef>,
        objects: Vec<ObjectId>,
        extra_objects: Vec<ObjectId>,
    },
    /// Heterogeneous `BodyTarget::MultiTarget` activation with optional selected cost objects.
    SlotTargets {
        slot_targets: Vec<Vec<crate::targets::TargetRef>>,
        objects: Vec<ObjectId>,
        extra_objects: Vec<ObjectId>,
    },
    Contributors(Vec<ObjectId>),
    /// Explicitly pay the alternative counter cost even if the permanent could tap.
    PowerCounter(ObjectId),
    Ninjutsu(ObjectId),
    Untargeted,
    Targeted(crate::targets::TargetRef),
    Modal(Vec<crate::mana::CastMode>),
    /// Modal activated ability paired with selected cost objects (e.g. Power Conduit).
    ModalWithCostObjects {
        modes: Vec<crate::mana::CastMode>,
        objects: Vec<ObjectId>,
    },
    Cycling,
    Transmute,
    /// CR 602.2b / CR 601.2g: Execute inline mana ability activations during the
    /// activation's mana-ability window before CR 601.2h cost payment and before
    /// state-based actions are checked (e.g. Wall of Roots + Tayam, Luminous Enigma).
    WithManaAbilities {
        inner: Box<ActivationOrigin>,
        mana_abilities: Vec<crate::mana::CastManaActivation>,
    },
}
impl ActivationOrigin {
    /// Construct a `SlotTargets` activation origin with no extra selected cost objects.
    #[must_use]
    pub fn slot_targets(slot_targets: Vec<Vec<crate::targets::TargetRef>>) -> Self {
        Self::SlotTargets {
            slot_targets,
            objects: Vec::new(),
            extra_objects: Vec::new(),
        }
    }
}
/// Current privileged activation evidence. Source is the actual pre-cost snapshot,
/// not complete LKI or a physical card placed on the stack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbilityActivationRecord {
    pub granting_effect: Option<crate::characteristics::EffectInstanceKey>,
    pub entry: StackEntryId,
    pub ability: ActivatedAbilityId,
    pub controller: SeatId,
    pub source: GameObject,
    pub source_cost: SourceCost,
    pub resulting_source: ObjectId,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbilityActivationResult {
    /// Whether a cost or linked return still owns continuation; the other fields are provisional while true.
    pub pending: bool,
    pub activation: AbilityActivationRecord,
    pub payment: ManaPaymentRecord,
}
pub type AbilityActivationTransition =
    crate::occurrence::RulesTransition<EffectWindow, AbilityActivationResult>;
