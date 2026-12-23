//! Public frozen choice domains. These validators check supplied relationships;
//! only a qualified adapter can establish that they came from actual native state.
use super::*;
use crate::source_protocol::parse_utc_microsecond;
#[cfg(test)]
mod interaction_bounds_tests;
#[cfg(test)]
mod trigger_modes_tests;
#[cfg(test)]
mod turn_cost_tests;
/// Equivalence classes computed only for the searching player's eligible cards.
/// Opaque numbers are local to this prompt. A split card may have multiple names.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PlayerSearchGroups {
    DifferentNames { groups: Vec<Vec<u32>> },
    DifferentPowers { groups: Vec<Vec<u32>> },
}
/// Retain and change are distinct even if the original target is still legal.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PlayerCopyChoice {
    Retain,
    Change { target: PlayerTarget },
}
/// One issued option, with display text kept separate from its opaque meaning.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerOption {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub take_effect: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub option_object: Option<PlayerHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_choice: Option<PlayerCopyChoice>,
    pub handle: PlayerHandle,
    pub label: String,
}
/// An ordering label retains the short option limit, with a separate source
/// paragraph for a triggered ability that can contain multiple modes.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerOrderLabel {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_object: Option<PlayerHandle>,
    pub handle: PlayerHandle,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oracle_text: Option<String>,
}
impl From<PlayerOption> for PlayerOrderLabel {
    fn from(option: PlayerOption) -> Self {
        Self {
            source_object: None,
            handle: option.handle,
            label: option.label,
            oracle_text: None,
        }
    }
}
/// A public ballot cast earlier in this resolution.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCardVote {
    pub seat_id: Uuid,
    pub object: PlayerHandle,
}
/// One offered legend conflict and the current visible handles within it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LegendDomain {
    pub conflict: PlayerHandle,
    pub objects: Vec<PlayerHandle>,
}
/// One issued activation within an attack payment transaction.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerAttackMana {
    pub id: u64,
    pub source: Option<PlayerHandle>,
    pub reversible: bool,
    pub depends_on: Vec<u64>,
}
/// Printed classes of creatures that can participate in qualified bands.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerBandQuality {
    CreatureSubtype(String),
    LegendaryCreatures,
    CreaturesNamedWolvesOfTheHunt,
}
impl PlayerBandQuality {
    fn valid(&self) -> bool {
        match self {
            Self::CreatureSubtype(s) => {
                let trimmed = s.trim();
                !trimmed.is_empty() && trimmed.chars().count() <= 128 && s.chars().count() <= 128
            }
            Self::LegendaryCreatures | Self::CreaturesNamedWolvesOfTheHunt => true,
        }
    }
}

/// An offered attacker and its permitted defending targets.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttackerDomain {
    /// Additional prices for this creature, on top of general defender prices.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    pub prices: Vec<PlayerAttackPrice>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub band_qualities: Vec<PlayerBandQuality>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bands_with_other: Vec<PlayerBandQuality>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub banding: bool,
    pub attacker: PlayerHandle,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub defenders: Vec<PlayerTarget>,
}
/// Non-mana costs applied by the combat declaration when payment is confirmed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PlayerCombatExtraCost {
    Sacrifice {
        count: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        candidates: Option<Vec<PlayerHandle>>,
    },
    ReturnToHand {
        count: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        candidates: Option<Vec<PlayerHandle>>,
    },
    Tap {
        count: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        candidates: Option<Vec<PlayerHandle>>,
    },
}
impl PlayerCombatExtraCost {
    fn terms(&self) -> (usize, Option<&[PlayerHandle]>) {
        match self {
            Self::Sacrifice { count, candidates }
            | Self::ReturnToHand { count, candidates }
            | Self::Tap { count, candidates } => (usize::from(*count), candidates.as_deref()),
        }
    }

    fn valid(&self) -> bool {
        let (n, ids) = self.terms();
        n > 0 && ids.is_none_or(|ids| ids.len() <= MAX_PLAYER_ITEMS && unique(ids.iter()))
    }

    fn accepts(costs: &[Self], mut selected: &[PlayerHandle]) -> bool {
        // Price previews and older archived prompts omit the candidate domain.
        if costs.iter().all(|cost| cost.terms().1.is_none()) {
            return selected.is_empty();
        }
        let mut tapped = std::collections::BTreeSet::new();
        let mut removed = std::collections::BTreeSet::new();
        for cost in costs {
            let (n, Some(ids)) = cost.terms() else {
                return false;
            };
            let Some((picks, rest)) = selected.split_at_checked(n) else {
                return false;
            };
            for pick in picks {
                if !ids.contains(pick) || removed.contains(pick) {
                    return false;
                }
                if matches!(cost, Self::Tap { .. }) {
                    if !tapped.insert(pick) {
                        return false;
                    }
                } else {
                    removed.insert(pick);
                }
            }
            selected = rest;
        }
        selected.is_empty()
    }
}
/// Remaining attacks allowed against one player or permanent.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerAttackLimit {
    pub defender: PlayerTarget,
    pub maximum: u16,
}
/// The price of declaring one attacker against this defender.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerAttackPrice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub life: Option<RulesCount>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    pub extra_costs: Vec<PlayerCombatExtraCost>,
    pub defender: PlayerTarget,
    pub generic: RulesCount,
    pub white_phyrexian: RulesCount,
}
impl PlayerAttackPrice {
    fn valid(&self) -> bool {
        (positive(&self.generic)
            || positive(&self.white_phyrexian)
            || self.life.as_ref().is_some_and(positive)
            || !self.extra_costs.is_empty())
            && list(&self.extra_costs)
            && self
                .extra_costs
                .iter()
                .all(|cost| cost.valid() && cost.terms().1.is_none())
    }
}
/// One visible blocker and its finite offered attacker relationships.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BlockerDomain {
    /// An offered attacker that this creature alone can block without payment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub free_single_block: Option<PlayerHandle>,
    pub blocker: PlayerHandle,
    pub attackers: Vec<PlayerHandle>,
    pub minimum: RulesCount,
    pub maximum: RulesCount,
}
/// Remaining blocker places on an attacker with more than one slot.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BlockLimit {
    pub attacker: PlayerHandle,
    pub maximum: u8,
}
/// Minimum number of distinct creatures assigned to an attacker if it is blocked.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BlockMinimum {
    pub attacker: PlayerHandle,
    pub minimum: RulesCount,
}
/// Minimum damage to one blocker before any trample damage is assigned to the defender.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TrampleMinimum {
    pub blocker: PlayerHandle,
    pub amount: RulesCount,
}
/// The positive assignments must fit one complete route.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnblockedAssignment {
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub ordinary: Vec<PlayerTarget>,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub unblocked: Vec<PlayerTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loyalty: Option<RulesCount>,
}

/// Exact source allocation total and any trample constraints.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CombatDamageDomain {
    pub source: PlayerHandle,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub targets: Vec<PlayerTarget>,
    pub total: RulesCount,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub single_recipient_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternative: Option<UnblockedAssignment>,
    /// The attacked battle or planeswalker, distinct from creature recipients.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub defending_object: Option<PlayerHandle>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    pub trample_lethal: Vec<TrampleMinimum>,
}
impl CombatDamageDomain {
    fn valid_trample(&self) -> bool {
        let ordinary = if let Some(route) = &self.alternative {
            let legal_shape = match route.unblocked.as_slice() {
                [PlayerTarget::Object { .. } | PlayerTarget::Seat { .. }] => {
                    route.loyalty.is_none()
                }
                [PlayerTarget::Object { .. }, PlayerTarget::Seat { .. }] => route
                    .loyalty
                    .as_ref()
                    .is_some_and(|n| n.as_rules_integer() < self.total.as_rules_integer()),
                _ => false,
            };
            if !legal_shape
                || self.single_recipient_only
                || route.ordinary.is_empty()
                || !targets(&route.ordinary)
                || !targets(&route.unblocked)
                || route.ordinary.iter().chain(&route.unblocked).any(|target| {
                    matches!(target, PlayerTarget::Stack { .. }) || !self.targets.contains(target)
                })
                || self.targets.iter().any(|target| {
                    !route.ordinary.contains(target) && !route.unblocked.contains(target)
                })
            {
                return false;
            }
            &route.ordinary
        } else {
            &self.targets
        };
        if let Some(handle) = &self.defending_object
            && (!ordinary.contains(&PlayerTarget::Object {
                handle: handle.clone(),
            }) || (self.trample_lethal.iter().any(|row| &row.blocker == handle)
                && !ordinary
                    .iter()
                    .any(|target| matches!(target, PlayerTarget::Seat { .. }))))
        {
            return false;
        }
        self.trample_lethal.is_empty()
            || (list(&self.trample_lethal)
                && unique(self.trample_lethal.iter().map(|minimum| &minimum.blocker))
                && ordinary
                    .iter()
                    .all(|target| !matches!(target, PlayerTarget::Stack { .. }))
                && (self.defending_object.is_some()
                    || ordinary
                        .iter()
                        .any(|target| matches!(target, PlayerTarget::Seat { .. })))
                && self.trample_lethal.iter().all(|minimum| {
                    ordinary.contains(&PlayerTarget::Object {
                        handle: minimum.blocker.clone(),
                    })
                }))
    }

    pub(crate) fn permits_trample(&self, assignments: &[CombatAllocation]) -> bool {
        if self.single_recipient_only
            && assignments
                .iter()
                .filter(|row| row.source == self.source)
                .count()
                > 1
        {
            return false;
        }
        if let Some(route) = &self.alternative {
            let rows = assignments
                .iter()
                .filter(|row| row.source == self.source && positive(&row.amount));
            if rows
                .clone()
                .all(|row| route.unblocked.contains(&row.target))
                && route.loyalty.as_ref().is_none_or(|floor| {
                    !positive(floor)
                        || rows.clone().any(|row| {
                            matches!(row.target, PlayerTarget::Object { .. })
                                && row.amount.as_rules_integer() >= floor.as_rules_integer()
                        })
                })
            {
                return true;
            }
            if !rows.clone().all(|row| route.ordinary.contains(&row.target)) {
                return false;
            }
        }
        if self.trample_lethal.is_empty() {
            return true;
        }
        let reaches_seat = assignments.iter().any(|row| {
            row.source == self.source
                && matches!(row.target, PlayerTarget::Seat { .. })
                && positive(&row.amount)
        });
        let reaches_object = assignments.iter().any(|row| {
            row.source == self.source && matches!(&row.target, PlayerTarget::Object { handle } if Some(handle) == self.defending_object.as_ref())
                && positive(&row.amount)
        });
        !(reaches_seat || reaches_object) || self.trample_lethal.iter().all(|minimum| {
            (!reaches_seat && Some(&minimum.blocker) == self.defending_object.as_ref())
                || !positive(&minimum.amount) || assignments.iter().any(|row| {
                row.source == self.source && matches!(&row.target, PlayerTarget::Object { handle } if handle == &minimum.blocker)
                    && row.amount.as_rules_integer() >= minimum.amount.as_rules_integer()
            })
        })
    }
}
/// Offered prevention application/attempt handle, never a native DamageAttemptId.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreventionDomain {
    pub attempt: PlayerHandle,
    pub maximum: RulesCount,
    pub label: String,
}
/// One normalized response allocation into a frozen offered prevention domain.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreventionAllocation {
    pub attempt: PlayerHandle,
    pub amount: RulesCount,
}
/// A separate cast during this search. The object need not match the search filter.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerSearchCastOffer {
    pub source: PlayerHandle,
    pub label: String,
    /// Null announces a cast with an engine-owned, cancellable payment step.
    #[serde(deserialize_with = "crate::provider_json::optional_object")]
    pub payment: Option<super::PlayerPayment>,
}
/// Available pre-entry colors for an eligible private library card.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerSearchColorOffer {
    pub object: PlayerHandle,
    pub colors: Vec<ManaColor>,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerSearchRevealOffer {
    pub object: PlayerHandle,
    pub cards: Vec<PlayerHandle>,
}
/// How an ordered library-search reply assigns its selected cards.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerSearchMode {
    #[default]
    Single,
    /// Choose at most one from a privately inspected top segment, without searching.
    LookTop,
    /// Choose whether the publicly revealed nonland card goes to its owner’s graveyard.
    Explore,
    /// Select the first of two public piles. The complement becomes the second pile.
    DividePile,
    /// First choice enters tapped; second choice goes to hand.
    BattlefieldThenHand,
    /// Choose the battlefield or hand for one result.
    BattlefieldOrHand,
    /// All choices enter simultaneously in the supplied relative timestamp order.
    BattlefieldTimestampOrder,
    /// Up to the supplied maximum move to hand. Legacy domains default to three.
    HandBatch,
    /// Selected cards move to linked exile.
    ExileBatch,
    /// Select distinct cards for hand and graveyard, taking both when available.
    HandGraveyard,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerSecondaryTargets {
    pub primary: PlayerTarget,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub targets: Vec<PlayerTarget>,
}

impl PlayerSearchMode {
    fn is_single(&self) -> bool {
        *self == Self::Single
    }
}

/// The order of a required battlefield batch covers the whole offered batch.
/// Use the same bounds for fallback construction and response validation.
pub(crate) fn search_selection_bounds(
    eligible_count: usize,
    required: bool,
    mode: PlayerSearchMode,
    maximum: Option<usize>,
) -> (usize, usize) {
    let max = match mode {
        PlayerSearchMode::Single | PlayerSearchMode::LookTop | PlayerSearchMode::Explore => 1,
        PlayerSearchMode::DividePile => maximum.unwrap_or(eligible_count).min(eligible_count),
        PlayerSearchMode::BattlefieldTimestampOrder => maximum.unwrap_or(2).min(eligible_count),
        PlayerSearchMode::HandBatch | PlayerSearchMode::ExileBatch => maximum.unwrap_or(3),
        _ => 2,
    };
    let minimum =
        if required && mode == PlayerSearchMode::BattlefieldTimestampOrder && maximum.is_some() {
            max
        } else {
            usize::from(required)
        };
    (minimum, max)
}

fn search_choice_permitted(
    eligible: &[PlayerOption],
    required: bool,
    mode: PlayerSearchMode,
    maximum: Option<usize>,
    offers: &[PlayerSearchColorOffer],
    objects: &[PlayerHandle],
    colors: &[PlayerSearchEntryColor],
) -> bool {
    if matches!(
        mode,
        PlayerSearchMode::HandGraveyard | PlayerSearchMode::BattlefieldOrHand
    ) {
        return false;
    }
    let (minimum, max) = search_selection_bounds(eligible.len(), required, mode, maximum);
    if objects.len() < minimum
        || objects.len() > max
        || !unique(objects.iter())
        || !unique(colors.iter().map(|entry| &entry.object))
        || objects
            .iter()
            .any(|object| !eligible.iter().any(|option| &option.handle == object))
    {
        return false;
    }
    let entering = if mode == PlayerSearchMode::BattlefieldThenHand {
        &objects[..objects.len().min(1)]
    } else {
        objects
    };
    for choice in colors {
        if !entering.contains(&choice.object)
            || !offers
                .iter()
                .any(|offer| offer.object == choice.object && offer.colors.contains(&choice.color))
        {
            return false;
        }
    }
    true
}

fn search_reveals_permitted(
    mode: PlayerSearchMode,
    offers: &[PlayerSearchRevealOffer],
    objects: &[PlayerHandle],
    reveals: &[PlayerSearchEntryReveal],
) -> bool {
    let entering = if mode == PlayerSearchMode::BattlefieldThenHand {
        &objects[..objects.len().min(1)]
    } else {
        objects
    };
    unique(reveals.iter().map(|choice| &choice.object))
        && reveals.iter().all(|choice| {
            entering.contains(&choice.object)
                && offers.iter().any(|offer| {
                    offer.object == choice.object
                        && choice
                            .card
                            .as_ref()
                            .is_none_or(|card| offer.cards.contains(card))
                })
        })
}

/// Legal targets for one printed mode of an impulse-cast spell.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerImpulseMode {
    /// Exact printed text when this mode can be linked to a visible trigger.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub multiple: Option<[usize; 2]>,
    pub index: u8,
    pub target_required: bool,
    pub targets: Vec<PlayerTarget>,
}
/// Printed alternative mana price for an impulse cast.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerImpulsePrice {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x_mana_symbols: Option<u8>,
    pub generic: RulesCount,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub generic_offset: Option<super::RulesInteger>,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub required: Vec<ManaSpend>,
}
/// Target bounds and legal permanents for a multi-target impulse cast.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerImpulsePermanentTargets {
    pub minimum: u16,
    pub maximum: u16,
    pub targets: Vec<PlayerTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(with = "super::division::optional")]
    pub division_total: Option<RulesInteger>,
}
/// One expanded target slot domain for a `BodyTarget::MultiTarget` cast/trigger/impulse decision.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerTargetSlotDomain {
    pub slot_index: u8,
    pub minimum: u16,
    pub maximum: u16,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub targets: Vec<PlayerTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub per_player_seat_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(with = "super::division::optional")]
    pub division_total: Option<RulesInteger>,
}
/// Cardinality and per-mode target domains for a modal impulse cast.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerImpulseModes {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entwine_index: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entwine_price: Option<PlayerImpulsePrice>,
    pub minimum: u8,
    pub maximum: u8,
    pub allow_repeat: bool,
    pub modes: Vec<PlayerImpulseMode>,
}
/// First color is already counted in the base cost. A null alternate color costs two life.
/// When `phyrexian` is true alongside an `alternate_color`, a third side pays two life (`{A/B/P}`).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerHybridSymbol {
    pub first: ManaColor,
    pub alternate_color: Option<ManaColor>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub phyrexian: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub second_is_life: bool,
}

/// One active untap-cap constraint on an `UntapKeepTapped` choice (e.g. Winter Orb, Static Orb).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerUntapCap {
    pub candidates: Vec<PlayerHandle>,
    pub max_untap: RulesCount,
}

/// One active type-group untap choice (e.g. Storage Matrix: choose one group to untap).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerUntapTypeChoice {
    pub governed: Vec<PlayerHandle>,
    pub type_groups: Vec<Vec<PlayerHandle>>,
}

/// Exact CR 502.3 / Winter Orb / Static Orb / Storage Matrix untap constraints projected
/// on `PlayerDomain::Objects` for `RuleFrame::UntapKeepTapped`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerUntapConstraints {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub optional_objects: Vec<PlayerHandle>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub untap_caps: Vec<PlayerUntapCap>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub untap_type_choices: Vec<PlayerUntapTypeChoice>,
    /// Engine-verified valid keep-tapped selection maximizing untapped permanents.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub default_keep_tapped: Vec<PlayerHandle>,
}
impl PlayerUntapConstraints {
    fn allows(&self, selected: &[PlayerHandle]) -> bool {
        let kept: std::collections::BTreeSet<&PlayerHandle> = selected.iter().collect();
        let mut required: std::collections::BTreeSet<&PlayerHandle> = kept.clone();
        for handle in &self.optional_objects {
            required.remove(handle);
        }
        for cap in &self.untap_caps {
            let untapping = count(
                cap.candidates
                    .iter()
                    .filter(|handle| !kept.contains(handle))
                    .count(),
            );
            let max_untap = cap.max_untap.as_rules_integer();
            if untapping > *max_untap {
                return false;
            }
            if untapping == *max_untap {
                for handle in &cap.candidates {
                    required.remove(handle);
                }
            }
        }
        let mut remaining = vec![required];
        for choice in &self.untap_type_choices {
            let untapping: Vec<&PlayerHandle> = choice
                .governed
                .iter()
                .filter(|handle| !kept.contains(handle))
                .collect();
            let mut next: Vec<std::collections::BTreeSet<&PlayerHandle>> = Vec::new();
            for group in &choice.type_groups {
                let allowed: std::collections::BTreeSet<&PlayerHandle> = group.iter().collect();
                if !untapping.iter().all(|handle| allowed.contains(handle)) {
                    continue;
                }
                for previous in &remaining {
                    let mut needed = previous.clone();
                    for handle in &choice.governed {
                        if !allowed.contains(handle) {
                            needed.remove(handle);
                        }
                    }
                    if next.iter().any(|existing| existing.is_subset(&needed)) {
                        continue;
                    }
                    next.retain(|existing| !needed.is_subset(existing));
                    next.push(needed);
                }
            }
            if next.is_empty() {
                return false;
            }
            remaining = next;
        }
        remaining.iter().any(std::collections::BTreeSet::is_empty)
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerManaSpendRule {
    pub from: Vec<ManaColor>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub to: Vec<ManaColor>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub colorless_only: bool,
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerManaSpendPolicy {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub any_color: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "crate::provider_json::objects"
    )]
    pub conversions: Vec<PlayerManaSpendRule>,
}

impl PlayerManaSpendPolicy {
    pub fn valid(&self) -> bool {
        (self.any_color.is_some() || !self.conversions.is_empty())
            && list(&self.conversions)
            && self.conversions.iter().all(|rule| {
                !rule.from.is_empty()
                    && rule.from.len() <= 5
                    && unique(rule.from.iter())
                    && rule.from.iter().all(|&c| c != ManaColor::Colourless)
                    && rule.to.len() <= 5
                    && unique(rule.to.iter())
                    && rule.to.iter().all(|&c| c != ManaColor::Colourless)
                    && (!rule.colorless_only || rule.to.is_empty())
            })
    }

    pub fn can_pay_pip(&self, mana: ManaColor, pip: ManaColor) -> bool {
        let colorless_only = self
            .conversions
            .iter()
            .any(|rule| rule.colorless_only && rule.from.contains(&mana));
        if pip == ManaColor::Colourless {
            return mana == ManaColor::Colourless || self.any_color == Some(true) || colorless_only;
        }
        if colorless_only {
            return false;
        }
        if mana == pip || self.any_color.is_some() {
            return true;
        }
        self.conversions.iter().any(|rule| {
            !rule.colorless_only
                && rule.from.contains(&mana)
                && (rule.to.is_empty() || rule.to.contains(&pip))
        })
    }
}

fn satisfies_mana_spend(
    required: &[ManaSpend],
    offered: &[ManaSpend],
    policy: Option<&PlayerManaSpendPolicy>,
) -> bool {
    let Some(policy) = policy else {
        return required
            .iter()
            .all(|x| spend(offered, x.color) >= *x.amount.as_rules_integer());
    };
    const ALL: [ManaColor; 6] = [
        ManaColor::White,
        ManaColor::Blue,
        ManaColor::Black,
        ManaColor::Red,
        ManaColor::Green,
        ManaColor::Colourless,
    ];
    let supply: [RulesInteger; 6] = std::array::from_fn(|i| spend(offered, ALL[i]));
    let demand: [RulesInteger; 6] = std::array::from_fn(|i| spend(required, ALL[i]));
    let total_demand = demand
        .iter()
        .fold(RulesInteger::from(0), |acc, d| acc.plus(d));
    if !total_demand.is_positive() {
        return true;
    }
    const N: usize = 14;
    const SRC: usize = 0;
    const SINK: usize = 13;
    let mut cap: [[RulesInteger; N]; N] =
        std::array::from_fn(|_| std::array::from_fn(|_| 0.into()));
    let mut flow: [[RulesInteger; N]; N] =
        std::array::from_fn(|_| std::array::from_fn(|_| 0.into()));
    for i in 0..6 {
        cap[SRC][1 + i] = supply[i].clone();
        cap[7 + i][SINK] = demand[i].clone();
        for j in 0..6 {
            if policy.can_pay_pip(ALL[i], ALL[j]) {
                cap[1 + i][7 + j] = if supply[i] < demand[j] {
                    supply[i].clone()
                } else {
                    demand[j].clone()
                };
            }
        }
    }
    // Reversible identity pre-flow preserves natural color matching while allowing
    // Edmonds-Karp to undo identity assignments for non-transitive conversions.
    let mut pushed = RulesInteger::from(0);
    for i in 0..6 {
        if policy.can_pay_pip(ALL[i], ALL[i]) && supply[i].is_positive() && demand[i].is_positive()
        {
            let take = if supply[i] < demand[i] {
                supply[i].clone()
            } else {
                demand[i].clone()
            };
            let neg = RulesInteger::from(0).minus(&take);
            flow[SRC][1 + i] = take.clone();
            flow[1 + i][SRC] = neg.clone();
            flow[1 + i][7 + i] = take.clone();
            flow[7 + i][1 + i] = neg.clone();
            flow[7 + i][SINK] = take.clone();
            flow[SINK][7 + i] = neg;
            pushed = pushed.plus(&take);
        }
    }
    while pushed < total_demand {
        let mut parent: [Option<usize>; N] = [None; N];
        let mut queue = std::collections::VecDeque::new();
        parent[SRC] = Some(SRC);
        queue.push_back(SRC);
        while let Some(u) = queue.pop_front() {
            if u == SINK {
                break;
            }
            for v in 0..N {
                if parent[v].is_none() && cap[u][v] > flow[u][v] {
                    parent[v] = Some(u);
                    queue.push_back(v);
                }
            }
        }
        if parent[SINK].is_none() {
            break;
        }
        let mut bottleneck: Option<RulesInteger> = None;
        let mut v = SINK;
        while v != SRC {
            let u = parent[v].unwrap();
            let res = cap[u][v].minus(&flow[u][v]);
            bottleneck = Some(match bottleneck {
                None => res,
                Some(cur) if res < cur => res,
                Some(cur) => cur,
            });
            v = u;
        }
        let aug = bottleneck.unwrap();
        let mut v = SINK;
        while v != SRC {
            let u = parent[v].unwrap();
            flow[u][v] = flow[u][v].plus(&aug);
            flow[v][u] = flow[v][u].minus(&aug);
            v = u;
        }
        pushed = pushed.plus(&aug);
    }
    pushed >= total_demand
}

/// Finite public choice structures.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum PlayerDomain {
    SplitCast {
        left: Option<Box<PlayerDomain>>,
        right: Box<PlayerDomain>,
    },
    AdventureCast {
        normal: Option<Box<PlayerDomain>>,
        adventure: Box<PlayerDomain>,
    },
    CounterRemoval {
        permanent: PlayerHandle,
        maximum: u8,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        available: Vec<PlayerCounterQuantity>,
    },
    TriggerModes {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        source: Option<PlayerHandle>,
        minimum: u8,
        maximum: u8,
        distinct_targets: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        allow_repeat: bool,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        modes: Vec<PlayerImpulseMode>,
    },
    MadnessCast {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_slots: Option<Vec<PlayerTargetSlotDomain>>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        allows_x: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x_mana_symbols: Option<u8>,
        spell: PlayerHandle,
        generic: RulesCount,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        generic_offset: Option<super::RulesInteger>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        minimum_total: Option<RulesCount>,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        required: Vec<ManaSpend>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mana_spend: Option<PlayerManaSpendPolicy>,
        target_required: bool,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        targets: Vec<PlayerTarget>,
    },
    ImpulseCast {
        spell: PlayerHandle,
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "crate::provider_json::objects"
        )]
        hybrid_symbols: Vec<PlayerHybridSymbol>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        allows_x: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x_mana_symbols: Option<u8>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        allows_alternative: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        alternative_targetless: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        alternative_price: Option<Box<PlayerImpulsePrice>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        modes: Option<Box<PlayerImpulseModes>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        permanent_targets: Option<Box<PlayerImpulsePermanentTargets>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fixed_targets: Option<Vec<Vec<PlayerTarget>>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_slots: Option<Vec<PlayerTargetSlotDomain>>,
        generic: RulesCount,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        generic_offset: Option<super::RulesInteger>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        minimum_total: Option<RulesCount>,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        required: Vec<ManaSpend>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mana_spend: Option<PlayerManaSpendPolicy>,
        target_required: bool,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        targets: Vec<PlayerTarget>,
    },
    CascadeCast {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_slots: Option<Vec<PlayerTargetSlotDomain>>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        allows_x: bool,
        spell: PlayerHandle,
        target_required: bool,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        targets: Vec<PlayerTarget>,
    },
    ReboundCast {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_slots: Option<Vec<PlayerTargetSlotDomain>>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        allows_x: bool,
        spell: PlayerHandle,
        target_required: bool,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        targets: Vec<PlayerTarget>,
    },
    SuspendedCast {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_slots: Option<Vec<PlayerTargetSlotDomain>>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        allows_x: bool,
        spell: PlayerHandle,
        target_required: bool,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        targets: Vec<PlayerTarget>,
    },
    /// All inspected names and opaque eligible choices, private to the searching seat.
    LibrarySearch {
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "crate::provider_json::objects"
        )]
        cast_offers: Vec<PlayerSearchCastOffer>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        restriction: Option<PlayerSearchGroups>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        shared_land_type: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        forest_and_plains: bool,
        #[serde(default, skip_serializing_if = "PlayerSearchMode::is_single")]
        mode: PlayerSearchMode,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        maximum: Option<usize>,
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "crate::provider_json::objects"
        )]
        entry_color_offers: Vec<PlayerSearchColorOffer>,
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "crate::provider_json::objects"
        )]
        entry_reveal_offers: Vec<PlayerSearchRevealOffer>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        required: bool,
        inspected: Vec<String>,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        eligible: Vec<PlayerOption>,
    },
    LibraryTop {
        #[serde(deserialize_with = "crate::provider_json::objects")]
        inspected: Vec<PlayerOption>,
    },
    Options {
        #[serde(deserialize_with = "crate::provider_json::objects")]
        options: Vec<PlayerOption>,
        #[serde(deserialize_with = "nullable_handle")]
        query: Option<PlayerHandle>,
    },
    Objects {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        prior_votes: Vec<PlayerCardVote>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        prior_choices: Vec<PlayerCardVote>,
        objects: Vec<PlayerHandle>,
        minimum: RulesCount,
        maximum: RulesCount,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        untap_constraints: Option<PlayerUntapConstraints>,
    },
    Ordering {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        oldest_first: bool,
        objects: Vec<PlayerHandle>,
        /// Safe descriptions for exactly these offered references, including
        /// token previews and trigger instances that are not physical objects.
        #[serde(deserialize_with = "crate::provider_json::objects")]
        labels: Vec<PlayerOrderLabel>,
    },
    Number {
        minimum: RulesInteger,
        maximum: RulesInteger,
        /// The number allocates this much mana to the first color. The rest goes to the second.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mana_split: Option<[ManaColor; 2]>,
        /// Revealed cards indexed by the legal one-based pile reply. Either pile may be empty.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        piles: Option<[Vec<PlayerHandle>; 2]>,
    },
    TargetList {
        #[serde(deserialize_with = "crate::provider_json::objects")]
        targets: Vec<PlayerTarget>,
        minimum: RulesCount,
        maximum: RulesCount,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        secondary_targets: Vec<PlayerSecondaryTargets>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target_slots: Option<Vec<PlayerTargetSlotDomain>>,
    },
    Targets {
        #[serde(deserialize_with = "crate::provider_json::objects")]
        targets: Vec<PlayerTarget>,
    },
    Legend {
        #[serde(deserialize_with = "crate::provider_json::objects")]
        conflicts: Vec<LegendDomain>,
    },
    Payment {
        /// Present when the chooser is acting for another payer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        payer_seat_id: Option<Uuid>,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        minimum_spend: Vec<ManaSpend>,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        maximum_spend: Vec<ManaSpend>,
        total: RulesCount,
        allow_decline: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        up_to: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mana_spend: Option<PlayerManaSpendPolicy>,
    },
    Distribution {
        #[serde(deserialize_with = "crate::provider_json::objects")]
        targets: Vec<PlayerTarget>,
        required: RulesCount,
        minimum_per_target: RulesCount,
    },
    AttackCost {
        generic: RulesCount,
        white_phyrexian: RulesCount,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        life_budget: Option<RulesCount>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        life: Option<RulesCount>,
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "crate::provider_json::objects"
        )]
        extra_costs: Vec<PlayerCombatExtraCost>,
        #[serde(default, deserialize_with = "crate::provider_json::objects")]
        activations: Vec<PlayerAttackMana>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mana_spend: Option<PlayerManaSpendPolicy>,
    },
    Attackers {
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "crate::identifiers::uuid_list"
        )]
        capped_defenders: Vec<Uuid>,
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "crate::provider_json::objects"
        )]
        prices: Vec<PlayerAttackPrice>,
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "crate::provider_json::objects"
        )]
        attack_limits: Vec<PlayerAttackLimit>,
        /// A declaration satisfying this seat's obligations.
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "crate::provider_json::objects"
        )]
        staged_plan: Vec<AttackerAssignment>,
        /// Under a one-attacker limit, any one of the required attackers satisfies the requirement.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        single_attacker: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_attackers: Option<u16>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        forbid_odd_attack_count: Option<bool>,
        /// An empty declaration is illegal even if no individual attacker is mandatory.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        requires_attack: bool,
        /// Whether declining restarts an already-staged shared-team attack declaration (CR 805.10b).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        allow_restart: bool,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        choices: Vec<AttackerDomain>,
        required: Vec<PlayerHandle>,
    },
    Blockers {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        defending_seat_id: Option<Uuid>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        single_blocker: bool,
        /// Distinct blockers remaining after earlier teammates' assignments.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_blockers: Option<u16>,
        /// Attacker groups already started and still owed at least one link.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        staged_attackers: Vec<PlayerHandle>,
        /// A legal completion using only the acting player's offered links.
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "crate::provider_json::objects"
        )]
        staged_plan: Vec<BlockerAssignment>,
        /// Whether declining restarts an already-staged shared-team block declaration (CR 805.10c).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        allow_restart: bool,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        choices: Vec<BlockerDomain>,
        required: Vec<PlayerHandle>,
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "crate::provider_json::objects"
        )]
        minimum_if_blocked: Vec<BlockMinimum>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        at_most_one_blocker: Vec<PlayerHandle>,
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "crate::provider_json::objects"
        )]
        block_limits: Vec<BlockLimit>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        requires_block: bool,
    },
    CombatDamage {
        #[serde(deserialize_with = "crate::provider_json::objects")]
        sources: Vec<CombatDamageDomain>,
    },
    PromptChoice {
        category: PlayerPromptCategory,
        #[serde(deserialize_with = "crate::provider_json::object")]
        prompt: PlayerPromptDomain,
    },
    Prevention {
        #[serde(deserialize_with = "crate::provider_json::objects")]
        attempts: Vec<PreventionDomain>,
        required: RulesCount,
    },
}
pub(super) fn nullable_handle<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<PlayerHandle>, D::Error> {
    Option::<PlayerHandle>::deserialize(d)
}
pub(super) fn display_text(s: &str, max: usize) -> bool {
    s.len() <= max && !s.contains('\0')
}
fn handles(xs: &[PlayerHandle]) -> bool {
    list(xs) && unique(xs.iter())
}
fn valid_cast_targets(
    xs: &[PlayerTarget],
    required: bool,
    slots: Option<&[PlayerTargetSlotDomain]>,
) -> bool {
    targets(xs)
        && (required != xs.is_empty())
        && slots.is_none_or(|slots| {
            !required
                && !slots.is_empty()
                && list(slots)
                && slots
                    .iter()
                    .all(|slot| slot.minimum <= slot.maximum && targets(&slot.targets))
        })
}

fn matches_target_slots(
    slots: &[PlayerTargetSlotDomain],
    selected: &[Vec<PlayerTarget>],
    division: &[RulesInteger],
) -> bool {
    if selected.len() != slots.len() {
        return false;
    }
    let mut total = None;
    let mut divided = 0;
    for (slot, chosen) in slots.iter().zip(selected) {
        if chosen.len() < usize::from(slot.minimum)
            || chosen.len() > usize::from(slot.maximum)
            || !unique(chosen.iter())
            || !chosen.iter().all(|t| slot.targets.contains(t))
        {
            return false;
        }
        if let Some(amount) = slot.division_total.as_ref() {
            if total.is_some_and(|other| other != amount) {
                return false;
            }
            total = Some(amount);
            divided += chosen.len();
        }
    }
    if divided == 0 {
        division.is_empty()
    } else {
        total.is_some_and(|total| total.is_divided_between(divided, division))
    }
}

fn targets(xs: &[PlayerTarget]) -> bool {
    list(xs) && unique(xs.iter()) && xs.iter().all(PlayerTarget::valid)
}
fn options(xs: &[PlayerOption]) -> bool {
    list(xs)
        && unique(xs.iter().map(|x| &x.handle))
        && xs
            .iter()
            .all(|x| !x.label.is_empty() && display_text(&x.label, 1024))
}
fn count(n: usize) -> RulesInteger {
    RulesInteger::from_usize(n)
}
fn within(n: usize, min: &RulesCount, max: &RulesCount) -> bool {
    min.as_rules_integer() <= &count(n) && &count(n) <= max.as_rules_integer()
}
fn sum<'a>(values: impl Iterator<Item = &'a RulesCount>) -> RulesInteger {
    values.fold(0.into(), |v, x| v.plus(x.as_rules_integer()))
}
fn mana(xs: &[ManaSpend]) -> bool {
    xs.len() <= 6 && unique(xs.iter().map(|x| x.color))
}
fn spend(xs: &[ManaSpend], color: ManaColor) -> RulesInteger {
    xs.iter()
        .find(|x| x.color == color)
        .map_or_else(|| 0.into(), |x| x.amount.as_rules_integer().clone())
}
impl PlayerDomain {
    fn spell_handle(&self) -> Option<&PlayerHandle> {
        match self {
            Self::ImpulseCast { spell, .. }
            | Self::MadnessCast { spell, .. }
            | Self::CascadeCast { spell, .. }
            | Self::ReboundCast { spell, .. }
            | Self::SuspendedCast { spell, .. } => Some(spell),
            _ => None,
        }
    }
    pub(super) fn valid(&self) -> bool {
        match self {
            Self::SplitCast {
                left: normal,
                right: adventure,
            }
            | Self::AdventureCast { normal, adventure } => {
                adventure.spell_handle().is_some()
                    && adventure.valid()
                    && normal.as_ref().is_none_or(|face| {
                        face.spell_handle() == adventure.spell_handle()
                            && std::mem::discriminant(face.as_ref())
                                == std::mem::discriminant(adventure.as_ref())
                            && face.valid()
                    })
            }
            Self::PromptChoice { prompt, .. } => prompt.valid(),
            Self::TriggerModes {
                minimum,
                maximum,
                allow_repeat,
                modes,
                ..
            } => {
                minimum <= maximum
                    && (usize::from(*maximum) <= modes.len()
                        || (*allow_repeat && !modes.is_empty()))
                    && list(modes)
                    && unique(modes.iter().map(|mode| mode.index))
                    && modes.iter().all(|mode| {
                        mode.label.as_ref().is_none_or(|label| {
                            !label.trim().is_empty() && display_text(label, 1024)
                        }) && targets(&mode.targets)
                            && match mode.multiple {
                                Some([minimum, maximum]) => {
                                    mode.target_required
                                        && minimum <= maximum
                                        && maximum <= mode.targets.len()
                                }
                                None => mode.target_required != mode.targets.is_empty(),
                            }
                    })
            }
            Self::MadnessCast {
                target_slots,
                targets: xs,
                target_required,
                required,
                mana_spend,
                ..
            } => {
                valid_cast_targets(xs, *target_required, target_slots.as_deref())
                    && mana(required)
                    && mana_spend.as_ref().is_none_or(PlayerManaSpendPolicy::valid)
            }
            Self::ImpulseCast {
                hybrid_symbols,
                targets: xs,
                target_required,
                required,
                mana_spend,
                modes,
                permanent_targets,
                fixed_targets,
                target_slots,
                alternative_targetless,
                alternative_price,
                allows_alternative,
                ..
            } => {
                list(hybrid_symbols)
                    && mana_spend.as_ref().is_none_or(PlayerManaSpendPolicy::valid)
                    && hybrid_symbols.iter().all(|s| {
                        s.first != ManaColor::Colourless
                            && s.alternate_color.is_none_or(|color| {
                                color != ManaColor::Colourless && color != s.first
                            })
                            && (!s.phyrexian || s.alternate_color.is_some())
                            && (!s.second_is_life || s.alternate_color.is_none())
                    })
                    && targets(xs)
                    && ((!*target_required && xs.is_empty())
                        || (*target_required && (!xs.is_empty() || *alternative_targetless)))
                    && (!*alternative_targetless || *allows_alternative)
                    && (alternative_price.is_some() == *alternative_targetless)
                    && alternative_price
                        .as_ref()
                        .is_none_or(|price| mana(&price.required))
                    && mana(required)
                    && (modes.is_none() || permanent_targets.is_none())
                    && fixed_targets.as_ref().is_none_or(|clauses| {
                        modes.is_none()
                            && permanent_targets.is_none()
                            && !*target_required
                            && xs.is_empty()
                            && list(clauses)
                            && clauses.iter().all(|values| targets(values))
                    })
                    && target_slots.as_ref().is_none_or(|slots| {
                        modes.is_none()
                            && permanent_targets.is_none()
                            && fixed_targets.is_none()
                            && !*target_required
                            && xs.is_empty()
                            && !slots.is_empty()
                            && list(slots)
                            && slots.iter().all(|slot| {
                                slot.minimum <= slot.maximum
                                    && targets(&slot.targets)
                                    && unique(slot.targets.iter())
                            })
                    })
                    && modes.as_ref().is_none_or(|spec| {
                        !*target_required
                            && xs.is_empty()
                            && spec.minimum <= spec.maximum
                            && (spec.entwine_price.is_some() == spec.entwine_index.is_some())
                            && spec.entwine_price.as_ref().is_none_or(|price| {
                                price.x_mana_symbols.is_none()
                                    && price.generic_offset.is_none()
                                    && mana(&price.required)
                            })
                            && list(&spec.modes)
                            && unique(spec.modes.iter().map(|m| m.index))
                            && spec.modes.iter().all(|m| {
                                m.label.is_none()
                                    && targets(&m.targets)
                                    && (m.target_required || m.targets.is_empty())
                            })
                    })
                    && permanent_targets.as_ref().is_none_or(|spec| {
                        !*target_required
                            && xs.is_empty()
                            && spec.minimum <= spec.maximum
                            && targets(&spec.targets)
                    })
            }
            Self::CascadeCast {
                target_slots,
                targets: xs,
                target_required,
                ..
            }
            | Self::ReboundCast {
                target_slots,
                targets: xs,
                target_required,
                ..
            }
            | Self::SuspendedCast {
                target_slots,
                targets: xs,
                target_required,
                ..
            } => valid_cast_targets(xs, *target_required, target_slots.as_deref()),
            Self::LibrarySearch {
                cast_offers,
                restriction,
                inspected,
                eligible,
                entry_color_offers,
                entry_reveal_offers,
                ..
            } => {
                restriction.as_ref().is_none_or(|rule| {
                    let (PlayerSearchGroups::DifferentNames { groups }
                    | PlayerSearchGroups::DifferentPowers { groups }) = rule;
                    groups.len() == eligible.len()
                        && groups.iter().all(|row| list(row) && unique(row.iter()))
                }) && list(cast_offers)
                    && unique(cast_offers.iter().map(|offer| &offer.source))
                    && cast_offers.iter().all(|offer| {
                        inspected.contains(&offer.label)
                            && offer
                                .payment
                                .as_ref()
                                .is_none_or(super::PlayerPayment::valid)
                    })
                    && list(entry_color_offers)
                    && unique(entry_color_offers.iter().map(|offer| &offer.object))
                    && list(entry_reveal_offers)
                    && unique(entry_reveal_offers.iter().map(|offer| &offer.object))
                    && entry_reveal_offers.iter().all(|offer| {
                        eligible.iter().any(|option| option.handle == offer.object)
                            && list(&offer.cards)
                            && unique(offer.cards.iter())
                    })
                    && entry_color_offers.iter().all(|offer| {
                        eligible.iter().any(|option| option.handle == offer.object)
                            && !offer.colors.is_empty()
                            && unique(offer.colors.iter())
                            && !offer.colors.contains(&ManaColor::Colourless)
                    })
                    && inspected.len() <= MAX_PLAYER_ITEMS
                    && inspected
                        .iter()
                        .all(|name| !name.is_empty() && display_text(name, 1024))
                    && options(eligible)
                    && eligible
                        .iter()
                        .all(|option| inspected.contains(&option.label))
            }
            Self::LibraryTop { inspected } => options(inspected) && !inspected.is_empty(),
            Self::Options { options: xs, query } => {
                options(xs) && (!xs.is_empty() || query.is_some())
            }
            Self::Objects {
                prior_choices,
                prior_votes,
                objects,
                minimum,
                maximum,
                untap_constraints,
            } => {
                list(prior_choices)
                    && unique(prior_choices.iter().map(|row| row.seat_id))
                    && prior_choices.iter().all(|row| !row.seat_id.is_nil())
                    && list(prior_votes)
                    && prior_votes
                        .iter()
                        .all(|vote| !vote.seat_id.is_nil() && objects.contains(&vote.object))
                    && handles(objects)
                    && minimum.as_rules_integer() <= maximum.as_rules_integer()
                    && maximum.as_rules_integer() <= &count(objects.len())
                    && untap_constraints.as_ref().is_none_or(|uc| {
                        handles(&uc.optional_objects)
                            && uc.optional_objects.iter().all(|h| objects.contains(h))
                            && handles(&uc.default_keep_tapped)
                            && uc.default_keep_tapped.iter().all(|h| objects.contains(h))
                            && list(&uc.untap_caps)
                            && uc.untap_caps.iter().all(|cap| {
                                handles(&cap.candidates)
                                    && cap.candidates.iter().all(|h| objects.contains(h))
                            })
                            && list(&uc.untap_type_choices)
                            && uc.untap_type_choices.iter().all(|tc| {
                                handles(&tc.governed)
                                    && tc.governed.iter().all(|h| objects.contains(h))
                                    && !tc.type_groups.is_empty()
                                    && list(&tc.type_groups)
                                    && tc.type_groups.iter().all(|g| {
                                        handles(g) && g.iter().all(|h| objects.contains(h))
                                    })
                            })
                    })
            }
            Self::Ordering {
                objects, labels, ..
            } => {
                handles(objects)
                    && unique(labels.iter().map(|x| &x.handle))
                    && labels.iter().all(|x| {
                        !x.label.is_empty()
                            && display_text(&x.label, 1024)
                            && x.oracle_text
                                .as_ref()
                                .is_none_or(|t| !t.is_empty() && display_text(t, 8192))
                    })
                    && labels.len() == objects.len()
                    && labels.iter().all(|entry| objects.contains(&entry.handle))
            }
            Self::CounterRemoval {
                maximum, available, ..
            } => {
                *maximum > 0
                    && !available.is_empty()
                    && counter_quantities(available)
                    && available.iter().all(|entry| entry.count <= *maximum)
            }
            Self::Number {
                minimum,
                maximum,
                mana_split,
                piles,
            } => {
                minimum <= maximum
                    && piles.as_ref().is_none_or(|[first, second]| {
                        *minimum == 1.into()
                            && *maximum == 2.into()
                            && list(first)
                            && list(second)
                            && unique(first.iter().chain(second))
                    })
                    && mana_split.is_none_or(|[first, second]| {
                        first != second && *minimum == 0.into() && maximum.is_positive()
                    })
            }
            Self::TargetList {
                targets: xs,
                minimum,
                maximum,
                secondary_targets,
                target_slots,
            } => {
                targets(xs)
                    && minimum.as_rules_integer() <= maximum.as_rules_integer()
                    && target_slots.as_ref().is_none_or(|slots| {
                        !slots.is_empty()
                            && list(slots)
                            && slots.iter().all(|slot| {
                                slot.minimum <= slot.maximum
                                    && targets(&slot.targets)
                                    && unique(slot.targets.iter())
                            })
                    })
                    && if target_slots.is_some() {
                        secondary_targets.is_empty()
                    } else if secondary_targets.is_empty() {
                        maximum.as_rules_integer() <= &count(xs.len())
                    } else {
                        minimum.as_rules_integer() == &1.into()
                            && maximum.as_rules_integer() <= &2.into()
                            && unique(secondary_targets.iter().map(|group| &group.primary))
                            && secondary_targets
                                .iter()
                                .all(|group| xs.contains(&group.primary) && targets(&group.targets))
                    }
            }
            Self::Targets { targets: xs } => !xs.is_empty() && targets(xs),
            Self::Legend { conflicts } => {
                !conflicts.is_empty()
                    && list(conflicts)
                    && unique(conflicts.iter().map(|x| &x.conflict))
                    && conflicts
                        .iter()
                        .all(|x| !x.objects.is_empty() && handles(&x.objects))
            }
            Self::Payment {
                minimum_spend,
                maximum_spend,
                total,
                mana_spend,
                ..
            } => {
                mana(minimum_spend)
                    && mana(maximum_spend)
                    && mana_spend.as_ref().is_none_or(PlayerManaSpendPolicy::valid)
                    && (mana_spend.is_some()
                        || minimum_spend
                            .iter()
                            .all(|x| x.amount.as_rules_integer() <= &spend(maximum_spend, x.color)))
                    && sum(minimum_spend.iter().map(|x| &x.amount)) <= *total.as_rules_integer()
                    && sum(maximum_spend.iter().map(|x| &x.amount)) >= *total.as_rules_integer()
            }
            Self::Distribution {
                targets: xs,
                required,
                minimum_per_target,
            } => {
                targets(xs)
                    && (!xs.is_empty() || !positive(required))
                    && (!positive(required)
                        || minimum_per_target.as_rules_integer() <= required.as_rules_integer())
            }
            Self::AttackCost {
                generic,
                white_phyrexian,
                life,
                extra_costs,
                activations,
                mana_spend,
                ..
            } => {
                (positive(generic)
                    || positive(white_phyrexian)
                    || life.as_ref().is_some_and(positive)
                    || !extra_costs.is_empty())
                    && mana_spend.as_ref().is_none_or(PlayerManaSpendPolicy::valid)
                    && list(extra_costs)
                    && extra_costs.iter().all(PlayerCombatExtraCost::valid)
                    && list(activations)
                    && activations.iter().enumerate().all(|(i, a)| {
                        usize::try_from(a.id) == Ok(i)
                            && unique(a.depends_on.iter())
                            && a.depends_on.iter().all(|previous| *previous < a.id)
                    })
            }
            Self::Attackers {
                choices,
                required,
                prices,
                attack_limits,
                capped_defenders,
                requires_attack,
                staged_plan,
                ..
            } => {
                (staged_plan.is_empty() || (*requires_attack && self.permits_attacks(staged_plan)))
                    && list(capped_defenders)
                    && unique(capped_defenders.iter())
                    && list(attack_limits)
                    && unique(attack_limits.iter().map(|limit| &limit.defender))
                    && attack_limits.iter().all(|limit| {
                        choices
                            .iter()
                            .any(|choice| choice.defenders.contains(&limit.defender))
                    })
                    && list(prices)
                    && unique(prices.iter().map(|price| &price.defender))
                    && prices.iter().all(|price| {
                        price.valid()
                            && choices
                                .iter()
                                .any(|option| option.defenders.contains(&price.defender))
                    })
                    && list(choices)
                    && unique(choices.iter().map(|x| &x.attacker))
                    && choices.iter().all(|x| {
                        !x.defenders.is_empty()
                            && targets(&x.defenders)
                            && list(&x.band_qualities)
                            && x.band_qualities.iter().all(PlayerBandQuality::valid)
                            && list(&x.bands_with_other)
                            && x.bands_with_other.iter().all(PlayerBandQuality::valid)
                            && list(&x.prices)
                            && unique(x.prices.iter().map(|p| &p.defender))
                            && x.prices
                                .iter()
                                .all(|p| p.valid() && x.defenders.contains(&p.defender))
                            && x.defenders
                                .iter()
                                .all(|x| !matches!(x, PlayerTarget::Stack { .. }))
                    })
                    && handles(required)
                    && required
                        .iter()
                        .all(|x| choices.iter().any(|c| c.attacker == *x))
            }
            Self::Blockers {
                choices,
                required,
                minimum_if_blocked,
                at_most_one_blocker,
                block_limits,
                staged_attackers,
                staged_plan,
                requires_block,
                ..
            } => {
                handles(staged_attackers)
                    && (staged_attackers.is_empty() || *requires_block)
                    && staged_attackers.iter().all(|a| {
                        choices
                            .iter()
                            .any(|c| positive(&c.maximum) && c.attackers.contains(a))
                    })
                    && (staged_plan.is_empty()
                        || (*requires_block && self.permits_blocks(staged_plan)))
                    && list(block_limits)
                    && unique(block_limits.iter().map(|limit| &limit.attacker))
                    && block_limits.iter().all(|limit| {
                        limit.maximum > 1
                            && !at_most_one_blocker.contains(&limit.attacker)
                            && choices
                                .iter()
                                .any(|c| c.attackers.contains(&limit.attacker))
                    })
                    && handles(at_most_one_blocker)
                    && at_most_one_blocker
                        .iter()
                        .all(|a| choices.iter().any(|c| c.attackers.contains(a)))
                    && list(choices)
                    && unique(choices.iter().map(|x| &x.blocker))
                    && list(minimum_if_blocked)
                    && unique(minimum_if_blocked.iter().map(|group| &group.attacker))
                    && minimum_if_blocked.iter().all(|group| {
                        let available = choices
                            .iter()
                            .filter(|row| {
                                positive(&row.maximum) && row.attackers.contains(&group.attacker)
                            })
                            .count();
                        group.minimum.as_rules_integer() > &count(1)
                            && group.minimum.as_rules_integer() <= &count(available)
                    })
                    && choices.iter().all(|x| {
                        handles(&x.attackers)
                            && x.free_single_block
                                .as_ref()
                                .is_none_or(|id| positive(&x.maximum) && x.attackers.contains(id))
                            && x.minimum.as_rules_integer() <= x.maximum.as_rules_integer()
                            && x.maximum.as_rules_integer() <= &count(x.attackers.len())
                    })
                    && handles(required)
                    && required
                        .iter()
                        .all(|x| choices.iter().any(|c| c.blocker == *x))
            }
            Self::CombatDamage { sources } => {
                list(sources)
                    && unique(sources.iter().map(|x| &x.source))
                    && sources.iter().all(|x| {
                        targets(&x.targets)
                            && (!positive(&x.total) || !x.targets.is_empty())
                            && x.valid_trample()
                    })
            }
            Self::Prevention { attempts, required } => {
                list(attempts)
                    && unique(attempts.iter().map(|x| &x.attempt))
                    && attempts
                        .iter()
                        .all(|entry| !entry.label.is_empty() && display_text(&entry.label, 1024))
                    && sum(attempts.iter().map(|x| &x.maximum)) >= *required.as_rules_integer()
            }
        }
    }
    fn supports(&self, kind: DecisionKind) -> bool {
        use DecisionKind as K;
        match self {
            Self::TriggerModes { .. } => kind == K::Modes,
            Self::SplitCast { .. }
            | Self::AdventureCast { .. }
            | Self::ImpulseCast { .. }
            | Self::MadnessCast { .. }
            | Self::CascadeCast { .. }
            | Self::ReboundCast { .. }
            | Self::SuspendedCast { .. } => kind == K::OptionalEffect,
            Self::LibrarySearch { .. } => kind == K::LibrarySearch,
            Self::LibraryTop { .. } => matches!(kind, K::Scry | K::Surveil),
            Self::Options { .. } => matches!(
                kind,
                K::PlaneswalkerType
                    | K::AttackDirection
                    | K::OptionalEffect
                    | K::ZoneReplacement
                    | K::Mulligan
                    | K::CopyTargets
                    | K::DamageOrder
                    | K::DamageSource
                    | K::ManaColor
                    | K::CreatureType
                    | K::Modes
                    | K::CardName
            ),
            Self::TargetList { .. } => matches!(
                kind,
                K::MyriadDefender
                    | K::Proliferate
                    | K::TriggerTarget
                    | K::ReselectAttackDefender
                    | K::EntryPlayers
            ),
            Self::Objects {
                minimum,
                maximum,
                objects,
                ..
            } => {
                kind == K::TriggerTarget
                    || kind == K::ReturnCommanders
                        && !positive(minimum)
                        && !objects.is_empty()
                        && maximum.as_rules_integer() == &count(objects.len())
                    || kind == K::Discard
                    || kind == K::EntryReveal
                        && maximum.as_rules_integer() == &count(objects.len().min(1))
                    || kind == K::Bottom && minimum == maximum
                    || kind == K::SelectResolution && positive(maximum)
            }
            Self::Ordering { objects, .. } => {
                matches!(
                    kind,
                    K::TransformOrder
                        | K::TimestampOrder
                        | K::OrderGraveyard
                        | K::OrderTriggers
                        | K::LinkedReturnOrder
                ) || kind == K::OrderResolutionGraveyard && objects.len() > 1
            }
            Self::Number { .. } => kind == K::Number,
            Self::CounterRemoval { .. } => kind == K::CounterRemoval,
            Self::Targets { .. } => matches!(
                kind,
                K::TriggerTarget
                    | K::TokenDefender
                    | K::OpponentChoice
                    | K::ReplacementChooser
                    | K::DamageRecipient
                    | K::LinkedAuraChoice
            ),
            Self::Legend { .. } => kind == K::KeepLegend,
            Self::Payment { .. } => matches!(kind, K::ResolutionPayment | K::CastRecovery),
            Self::Distribution { .. } => kind == K::Distribution,
            Self::AttackCost { .. } => matches!(kind, K::DeclareAttackers | K::DeclareBlockers),
            Self::Attackers { .. } => kind == K::DeclareAttackers,
            Self::Blockers { .. } => kind == K::DeclareBlockers,
            Self::CombatDamage { .. } => kind == K::AssignCombatDamage,
            Self::Prevention { .. } => kind == K::AllocatePrevention,
            Self::PromptChoice { .. } => kind == K::PromptChoice,
        }
    }
    /// Apply the same reply checks to fallback plans as to player submissions.
    pub(crate) fn permits_attacks(&self, assignments: &[AttackerAssignment]) -> bool {
        let response = PlayerChoice::Attackers {
            assignments: assignments.to_vec(),
        };
        response.valid() && self.allows(&response, &[])
    }
    pub(crate) fn permits_blocks(&self, assignments: &[BlockerAssignment]) -> bool {
        let response = PlayerChoice::Blockers {
            assignments: assignments.to_vec(),
        };
        response.valid() && self.allows(&response, &[])
    }
    fn allows(&self, response: &PlayerChoice, extra_options: &[PlayerHandle]) -> bool {
        match (self, response) {
            (Self::SplitCast { left, right }, _) => {
                if matches!(response, PlayerChoice::Decline {}) {
                    return true;
                }
                let face = if response.cast_face() == Some(PlayerCastFace::SplitRight) {
                    Some(right.as_ref())
                } else {
                    left.as_deref()
                };
                face.is_some_and(|face| face.allows(response, extra_options))
            }
            (Self::AdventureCast { normal, adventure }, _) => {
                if matches!(response, PlayerChoice::Decline {}) {
                    return true;
                }
                let face = if response.casts_adventure() {
                    Some(adventure.as_ref())
                } else {
                    normal.as_deref()
                };
                face.is_some_and(|face| face.allows(response, extra_options))
            }
            (
                Self::TriggerModes {
                    minimum,
                    maximum,
                    distinct_targets,
                    allow_repeat,
                    modes,
                    ..
                },
                PlayerChoice::TriggerModes { modes: chosen },
            ) => {
                (usize::from(*minimum)..=usize::from(*maximum)).contains(&chosen.len())
                    && (*allow_repeat || unique(chosen.iter().map(|choice| choice.mode)))
                    && (!*distinct_targets
                        || unique(
                            chosen
                                .iter()
                                .flat_map(|choice| choice.target.iter().chain(&choice.targets)),
                        ))
                    && chosen.iter().all(|choice| {
                        modes
                            .iter()
                            .find(|mode| mode.index == choice.mode)
                            .is_some_and(|mode| {
                                if let Some([minimum, maximum]) = mode.multiple {
                                    choice.target.is_none()
                                        && (minimum..=maximum).contains(&choice.targets.len())
                                        && unique(choice.targets.iter())
                                        && choice
                                            .targets
                                            .iter()
                                            .all(|target| mode.targets.contains(target))
                                } else {
                                    choice.targets.is_empty()
                                        && match &choice.target {
                                            Some(target) => {
                                                mode.target_required
                                                    && mode.targets.contains(target)
                                            }
                                            None => !mode.target_required,
                                        }
                                }
                            })
                    })
            }
            (
                Self::ImpulseCast {
                    hybrid_symbols,
                    target_required,
                    targets,
                    allows_x,
                    allows_alternative,
                    modes: domain,
                    permanent_targets: permanent_domain,
                    fixed_targets: fixed_domain,
                    target_slots: slot_domains,
                    alternative_targetless,
                    ..
                },
                PlayerChoice::ImpulseCast {
                    hybrid_choices,
                    target,
                    chosen_x,
                    use_alternative,
                    modes,
                    permanent_targets,
                    target_division,
                    fixed_targets,
                    slot_targets,
                    additional,
                    ..
                },
            ) => {
                let division_total = permanent_domain
                    .as_ref()
                    .and_then(|domain| domain.division_total.as_ref());
                if let Some(total) = division_total {
                    if !total.is_divided_between(permanent_targets.len(), target_division) {
                        return false;
                    }
                } else if slot_domains.is_none() && !target_division.is_empty() {
                    return false;
                }
                if !hybrid_choices.is_empty()
                    && (*use_alternative
                        || hybrid_choices.len() != hybrid_symbols.len()
                        || hybrid_choices
                            .iter()
                            .zip(hybrid_symbols)
                            .any(|(choice, sym)| {
                                *choice == PlayerHybridSide::Third && !sym.phyrexian
                            }))
                {
                    return false;
                }
                if chosen_x.is_some() && !*allows_x || *use_alternative && !*allows_alternative {
                    return false;
                }
                if *use_alternative && *alternative_targetless {
                    return target.is_none()
                        && modes.is_empty()
                        && permanent_targets.is_empty()
                        && fixed_targets.is_empty()
                        && slot_targets.is_empty()
                        && target_division.is_empty();
                }
                if let Some(slots) = slot_domains {
                    return target.is_none()
                        && modes.is_empty()
                        && permanent_targets.is_empty()
                        && fixed_targets.is_empty()
                        && matches_target_slots(slots, slot_targets, target_division);
                }
                if !slot_targets.is_empty() {
                    return false;
                }
                if let Some(clauses) = fixed_domain {
                    return target.is_none()
                        && modes.is_empty()
                        && permanent_targets.is_empty()
                        && fixed_targets.len() == clauses.len()
                        && fixed_targets
                            .iter()
                            .zip(clauses)
                            .all(|(chosen, legal)| legal.contains(chosen));
                }
                if !fixed_targets.is_empty() {
                    return false;
                }
                if let Some(spec) = permanent_domain {
                    return target.is_none()
                        && modes.is_empty()
                        && permanent_targets.len() >= usize::from(spec.minimum)
                        && permanent_targets.len() <= usize::from(spec.maximum)
                        && unique(permanent_targets.iter())
                        && permanent_targets
                            .iter()
                            .all(|target| spec.targets.contains(target));
                }
                if !permanent_targets.is_empty() {
                    return false;
                }
                if let Some(spec) = domain {
                    let entwined = additional.iter().any(|payment| {
                        Some(payment.index) == spec.entwine_index
                            && payment.times.as_rules_integer() == &1.into()
                    });
                    let (min, max) = if entwined {
                        (spec.modes.len(), spec.modes.len())
                    } else {
                        (usize::from(spec.minimum), usize::from(spec.maximum))
                    };
                    if target.is_some()
                        || modes.len() < min
                        || modes.len() > max
                        || !spec.allow_repeat && !unique(modes.iter().map(|mode| mode.mode))
                    {
                        return false;
                    }
                    modes.iter().all(|choice| {
                        spec.modes
                            .iter()
                            .find(|mode| mode.index == choice.mode)
                            .is_some_and(|mode| {
                                if let Some([min, max]) = mode.multiple {
                                    choice.target.is_none()
                                        && (min..=max).contains(&choice.targets.len())
                                        && unique(choice.targets.iter())
                                        && choice
                                            .targets
                                            .iter()
                                            .all(|target| mode.targets.contains(target))
                                } else {
                                    choice.targets.is_empty()
                                        && match &choice.target {
                                            Some(target) => {
                                                mode.target_required
                                                    && mode.targets.contains(target)
                                            }
                                            None => !mode.target_required,
                                        }
                                }
                            })
                    })
                } else {
                    modes.is_empty()
                        && match target {
                            Some(value) => *target_required && targets.contains(value),
                            None => !*target_required,
                        }
                }
            }
            (
                Self::SuspendedCast {
                    target_slots,
                    target_required,
                    allows_x,
                    targets,
                    ..
                },
                PlayerChoice::SuspendCast {
                    target,
                    chosen_x,
                    slot_targets,
                    target_division,
                    ..
                },
            )
            | (
                Self::CascadeCast {
                    target_slots,
                    target_required,
                    targets,
                    allows_x,
                    ..
                },
                PlayerChoice::CascadeCast {
                    target,
                    chosen_x,
                    slot_targets,
                    target_division,
                    ..
                },
            )
            | (
                Self::MadnessCast {
                    target_slots,
                    target_required,
                    targets,
                    allows_x,
                    ..
                },
                PlayerChoice::MadnessCast {
                    target,
                    chosen_x,
                    slot_targets,
                    target_division,
                    ..
                },
            )
            | (
                Self::ReboundCast {
                    target_slots,
                    target_required,
                    allows_x,
                    targets,
                    ..
                },
                PlayerChoice::ReboundCast {
                    target,
                    chosen_x,
                    slot_targets,
                    target_division,
                    ..
                },
            ) => {
                (chosen_x.is_none() || *allows_x)
                    && matches_target_slots(
                        target_slots.as_deref().unwrap_or_default(),
                        slot_targets,
                        target_division,
                    )
                    && match target {
                        Some(t) => *target_required && targets.contains(t),
                        None => !*target_required,
                    }
            }
            (
                Self::ImpulseCast { .. }
                | Self::MadnessCast { .. }
                | Self::CascadeCast { .. }
                | Self::SuspendedCast { .. }
                | Self::ReboundCast { .. },
                PlayerChoice::Decline {},
            ) => true,
            (
                Self::LibrarySearch {
                    eligible,
                    required,
                    mode,
                    maximum,
                    entry_color_offers,
                    entry_reveal_offers,
                    ..
                },
                PlayerChoice::Objects { objects },
            ) => {
                search_choice_permitted(
                    eligible,
                    *required,
                    *mode,
                    *maximum,
                    entry_color_offers,
                    objects,
                    &[],
                ) && search_reveals_permitted(*mode, entry_reveal_offers, objects, &[])
            }
            (
                Self::LibrarySearch {
                    eligible,
                    required,
                    mode,
                    maximum,
                    entry_color_offers,
                    entry_reveal_offers,
                    ..
                },
                PlayerChoice::SearchWithEntryColors { objects, colors },
            ) => {
                search_choice_permitted(
                    eligible,
                    *required,
                    *mode,
                    *maximum,
                    entry_color_offers,
                    objects,
                    colors,
                ) && search_reveals_permitted(*mode, entry_reveal_offers, objects, &[])
            }
            (
                Self::LibrarySearch {
                    eligible,
                    required,
                    mode,
                    maximum,
                    entry_color_offers,
                    entry_reveal_offers,
                    ..
                },
                PlayerChoice::SearchWithEntryChoices {
                    objects,
                    colors,
                    reveals,
                },
            ) => {
                search_choice_permitted(
                    eligible,
                    *required,
                    *mode,
                    *maximum,
                    entry_color_offers,
                    objects,
                    colors,
                ) && search_reveals_permitted(*mode, entry_reveal_offers, objects, reveals)
            }
            (
                Self::LibrarySearch {
                    eligible,
                    mode: PlayerSearchMode::HandGraveyard,
                    ..
                },
                PlayerChoice::SearchHandGraveyard { hand, graveyard },
            ) => {
                let selected = hand.iter().chain(graveyard.iter()).collect::<Vec<_>>();
                selected.len() == eligible.len().min(2)
                    && unique(selected.iter().copied())
                    && (selected.is_empty() || hand.is_some())
                    && selected
                        .iter()
                        .all(|id| eligible.iter().any(|option| &option.handle == *id))
            }
            (
                Self::LibrarySearch {
                    eligible,
                    required,
                    mode: PlayerSearchMode::BattlefieldOrHand,
                    ..
                },
                PlayerChoice::SearchToDestination {
                    object,
                    battlefield,
                },
            ) => object.as_ref().map_or(!required && !battlefield, |id| {
                eligible.iter().any(|option| &option.handle == id)
            }),
            (Self::LibraryTop { inspected }, PlayerChoice::Scry { top, bottom }) => {
                top.len() + bottom.len() == inspected.len()
                    && top
                        .iter()
                        .chain(bottom.iter())
                        .all(|id| inspected.iter().any(|option| &option.handle == id))
            }
            (Self::LibraryTop { inspected }, PlayerChoice::Surveil { top, graveyard }) => {
                top.len() + graveyard.len() == inspected.len()
                    && top
                        .iter()
                        .chain(graveyard.iter())
                        .all(|id| inspected.iter().any(|option| &option.handle == id))
            }
            (Self::Options { options, query }, PlayerChoice::Option { option }) => {
                options.iter().any(|x| x.handle == *option)
                    || (query.is_some() && extra_options.contains(option))
            }
            (
                Self::Objects {
                    objects,
                    minimum,
                    maximum,
                    untap_constraints,
                    ..
                },
                PlayerChoice::Objects { objects: selected },
            ) => {
                within(selected.len(), minimum, maximum)
                    && selected.iter().all(|x| objects.contains(x))
                    && untap_constraints
                        .as_ref()
                        .is_none_or(|uc| uc.allows(selected))
            }
            (Self::Ordering { objects, .. }, PlayerChoice::Ordering { ordered }) => {
                objects.len() == ordered.len() && ordered.iter().all(|x| objects.contains(x))
            }
            (
                Self::CounterRemoval {
                    maximum, available, ..
                },
                PlayerChoice::CounterRemoval { counters },
            ) => {
                counters
                    .iter()
                    .map(|entry| u32::from(entry.count))
                    .sum::<u32>()
                    <= u32::from(*maximum)
                    && counters.iter().all(|entry| {
                        available.iter().any(|offered| {
                            offered.kind == entry.kind && offered.count >= entry.count
                        })
                    })
            }
            (
                Self::Number {
                    minimum, maximum, ..
                },
                PlayerChoice::Number { value },
            ) => minimum <= value && value <= maximum,
            (
                Self::TargetList {
                    targets,
                    minimum,
                    maximum,
                    secondary_targets,
                    target_slots,
                },
                PlayerChoice::TargetList {
                    targets: selected,
                    slot_targets,
                    target_division,
                },
            ) => {
                if let Some(slots) = target_slots {
                    selected.is_empty()
                        && matches_target_slots(slots, slot_targets, target_division)
                } else if !slot_targets.is_empty() || !target_division.is_empty() {
                    false
                } else {
                    within(selected.len(), minimum, maximum)
                        && if secondary_targets.is_empty() {
                            unique(selected.iter())
                                && selected.iter().all(|value| targets.contains(value))
                        } else {
                            selected.split_first().is_some_and(|(first, rest)| {
                                targets.contains(first)
                                    && (rest.is_empty()
                                        || secondary_targets.iter().any(|group| {
                                            &group.primary == first
                                                && rest
                                                    .iter()
                                                    .all(|target| group.targets.contains(target))
                                        }))
                            })
                        }
                }
            }
            (Self::Targets { targets }, PlayerChoice::Target { target }) => {
                targets.contains(target)
            }
            (Self::Legend { conflicts }, PlayerChoice::Legend { conflict, keep }) => conflicts
                .iter()
                .any(|x| x.conflict == *conflict && x.objects.contains(keep)),
            (
                Self::Payment {
                    minimum_spend,
                    maximum_spend,
                    total,
                    up_to,
                    mana_spend,
                    ..
                },
                PlayerChoice::Pay { payment },
            ) => {
                let offered = sum(payment.spend.iter().map(|x| &x.amount));
                (if *up_to {
                    offered <= *total.as_rules_integer()
                } else {
                    offered == *total.as_rules_integer()
                }) && satisfies_mana_spend(minimum_spend, &payment.spend, mana_spend.as_ref())
                    && payment
                        .spend
                        .iter()
                        .all(|x| x.amount.as_rules_integer() <= &spend(maximum_spend, x.color))
            }
            (Self::Payment { allow_decline, .. }, PlayerChoice::Decline {}) => *allow_decline,
            (
                Self::Distribution {
                    targets,
                    required,
                    minimum_per_target,
                },
                PlayerChoice::Distribution { allocations },
            ) => {
                sum(allocations.iter().map(|x| &x.amount)) == *required.as_rules_integer()
                    && allocations.iter().all(|x| {
                        targets.contains(&x.target)
                            && (!positive(&x.amount)
                                || x.amount.as_rules_integer()
                                    >= minimum_per_target.as_rules_integer())
                    })
            }
            (
                Self::AttackCost { .. },
                PlayerChoice::Decline {} | PlayerChoice::RedeclareKeepingMana {},
            ) => true,
            (
                Self::AttackCost { activations, .. },
                PlayerChoice::RedeclareReversingMana {
                    activations: selected,
                },
            ) => {
                unique(selected.iter())
                    && selected
                        .iter()
                        .all(|id| activations.iter().any(|a| a.id == *id && a.reversible))
                    && activations.iter().all(|a| {
                        selected.contains(&a.id)
                            || a.depends_on.iter().all(|id| !selected.contains(id))
                    })
            }
            (
                Self::AttackCost {
                    generic,
                    white_phyrexian,
                    life,
                    life_budget,
                    extra_costs,
                    mana_spend,
                    ..
                },
                PlayerChoice::PayAttackCost {
                    selected_objects,
                    life_symbols,
                    payment,
                },
            ) => {
                let white = white_phyrexian
                    .as_rules_integer()
                    .minus(life_symbols.as_rules_integer());
                let white_req = if white.is_positive() {
                    RulesCount::try_from(String::from(white.clone()))
                        .ok()
                        .map(|amount| {
                            vec![ManaSpend {
                                color: ManaColor::White,
                                amount,
                            }]
                        })
                } else {
                    Some(Vec::new())
                };
                PlayerCombatExtraCost::accepts(extra_costs, selected_objects)
                    && life_budget.as_ref().is_none_or(|budget| {
                        let fixed = life
                            .as_ref()
                            .map_or_else(|| 0.into(), |n| n.as_rules_integer().clone());
                        fixed.plus(&life_symbols.as_rules_integer().times(&2.into()))
                            <= *budget.as_rules_integer()
                    })
                    && white >= 0.into()
                    && white_req.as_deref().is_some_and(|req| {
                        satisfies_mana_spend(req, &payment.spend, mana_spend.as_ref())
                    })
                    && sum(payment.spend.iter().map(|x| &x.amount))
                        == generic.as_rules_integer().plus(&white)
            }
            (Self::Attackers { allow_restart, .. }, PlayerChoice::Decline {}) => *allow_restart,
            (
                Self::Attackers {
                    choices,
                    required,
                    single_attacker,
                    max_attackers,
                    attack_limits,
                    forbid_odd_attack_count,
                    requires_attack,
                    capped_defenders,
                    ..
                },
                PlayerChoice::Attackers { assignments },
            ) => {
                (!requires_attack || !assignments.is_empty())
                    && max_attackers.is_none_or(|max| assignments.len() <= usize::from(max))
                    && (assignments.is_empty()
                        || *forbid_odd_attack_count != Some(assignments.len() % 2 == 1))
                    && (if *single_attacker {
                        assignments.len() <= 1
                            && (required.is_empty()
                                || assignments.iter().any(|a| required.contains(&a.attacker)))
                    } else {
                        required
                            .iter()
                            .all(|r| assignments.iter().any(|a| a.attacker == *r))
                    })
                    && assignments
                        .iter()
                        .filter_map(|row| row.band)
                        .collect::<std::collections::BTreeSet<_>>()
                        .into_iter()
                        .all(|band| {
                            let members: Vec<_> = assignments
                                .iter()
                                .filter(|row| row.band == Some(band))
                                .collect();
                            let banders = members
                                .iter()
                                .filter(|member| {
                                    choices.iter().any(|choice| {
                                        choice.attacker == member.attacker && choice.banding
                                    })
                                })
                                .count();
                            let matching = choices
                                .iter()
                                .filter(|leader| {
                                    members.iter().any(|m| m.attacker == leader.attacker)
                                })
                                .flat_map(|leader| &leader.bands_with_other)
                                .any(|quality| {
                                    members.iter().all(|m| {
                                        choices.iter().any(|c| {
                                            c.attacker == m.attacker
                                                && c.band_qualities.contains(quality)
                                        })
                                    })
                                });
                            ((banders > 0 && members.len() - banders <= 1) || matching)
                                && members
                                    .iter()
                                    .all(|row| row.defender == members[0].defender)
                        })
                    && attack_limits.iter().all(|limit| {
                        assignments
                            .iter()
                            .filter(|a| a.defender == limit.defender)
                            .count()
                            <= usize::from(limit.maximum)
                    })
                    && capped_defenders.iter().all(|id| {
                        assignments
                            .iter()
                            .filter(|row| row.defender == PlayerTarget::Seat { seat_id: *id })
                            .take(2)
                            .count()
                            <= 1
                    })
                    && assignments.iter().all(|a| {
                        choices
                            .iter()
                            .any(|c| c.attacker == a.attacker && c.defenders.contains(&a.defender))
                    })
            }
            (Self::Blockers { allow_restart, .. }, PlayerChoice::Decline {}) => *allow_restart,
            (
                Self::Blockers {
                    choices,
                    required,
                    minimum_if_blocked,
                    at_most_one_blocker,
                    block_limits,
                    requires_block,
                    single_blocker,
                    max_blockers,
                    staged_attackers,
                    ..
                },
                PlayerChoice::Blockers { assignments },
            ) => {
                // Assignment rows are unique, nonempty and may link to many attackers.
                (!requires_block || !assignments.is_empty())
                    && (!single_blocker || assignments.len() <= 1)
                    && max_blockers.is_none_or(|max| assignments.len() <= usize::from(max))
                    && staged_attackers
                        .iter()
                        .all(|id| assignments.iter().any(|row| row.attackers.contains(id)))
                    && required
                        .iter()
                        .all(|r| assignments.iter().any(|a| a.blocker == *r))
                    && block_limits.iter().all(|limit| {
                        assignments
                            .iter()
                            .filter(|row| row.attackers.contains(&limit.attacker))
                            .count()
                            <= usize::from(limit.maximum)
                    })
                    && at_most_one_blocker.iter().all(|attacker| {
                        assignments
                            .iter()
                            .filter(|row| row.attackers.contains(attacker))
                            .take(2)
                            .count()
                            < 2
                    })
                    && minimum_if_blocked.iter().all(|group| {
                        let assigned = assignments
                            .iter()
                            .filter(|row| row.attackers.contains(&group.attacker))
                            .count();
                        assigned == 0 || count(assigned) >= *group.minimum.as_rules_integer()
                    })
                    && assignments.iter().all(|a| {
                        choices.iter().any(|c| {
                            c.blocker == a.blocker
                                && within(a.attackers.len(), &c.minimum, &c.maximum)
                                && a.attackers.iter().all(|x| c.attackers.contains(x))
                        })
                    })
            }
            (Self::CombatDamage { sources }, PlayerChoice::CombatDamage { assignments }) => {
                assignments.iter().all(|a| {
                    positive(&a.amount)
                        && sources
                            .iter()
                            .any(|s| s.source == a.source && s.targets.contains(&a.target))
                }) && sources.iter().all(|s| {
                    sum(assignments
                        .iter()
                        .filter(|a| a.source == s.source)
                        .map(|a| &a.amount))
                        == *s.total.as_rules_integer()
                        && s.permits_trample(assignments)
                })
            }
            (Self::PromptChoice { prompt, .. }, PlayerChoice::PromptChoice { reply }) => {
                prompt.allows(reply)
            }
            (Self::Prevention { attempts, required }, PlayerChoice::Prevention { allocations }) => {
                sum(allocations.iter().map(|x| &x.amount)) == *required.as_rules_integer()
                    && allocations.iter().all(|a| {
                        attempts.iter().any(|s| {
                            s.attempt == a.attempt
                                && a.amount.as_rules_integer() <= s.maximum.as_rules_integer()
                        })
                    })
            }
            _ => false,
        }
    }
}
/// In-progress choices belonging to a specific public stack entry.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCopyPreview {
    pub source: PlayerHandle,
    pub index: usize,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub targets: Vec<PlayerTarget>,
}
/// Viewer-facing decision; visibility and frozen basis are checked contextually.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerDecision {
    /// Public battlefield subject for the current sector assignment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sector_subject: Option<PlayerHandle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_preview: Option<PlayerCopyPreview>,
    pub decision: PlayerHandle,
    /// Safe description of the specific object for an entry decision.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject_label: Option<String>,
    /// Viewer-visible spell being offered or configured by a resolution prompt.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub casting_source: Option<PlayerHandle>,
    #[serde(deserialize_with = "crate::provider_json::object")]
    pub basis: PlayerBasis,
    #[serde(deserialize_with = "crate::identifiers::uuid_list")]
    pub responding_seat_ids: Vec<Uuid>,
    pub visibility: DecisionVisibility,
    pub kind: DecisionKind,
    #[serde(deserialize_with = "crate::provider_json::object")]
    pub domain: PlayerDomain,
    #[serde(deserialize_with = "crate::provider_json::optional_string")]
    pub deadline_at: Option<String>,
}
impl PlayerDecision {
    /// Check offered syntax, responder membership, exact basis and visibility.
    /// Full disclosure must already be authorized by the participant replay adapter.
    /// # Errors
    /// Rejects malformed domains, unknown roster seats, foreign basis or hidden decisions.
    pub fn validate(
        &self,
        basis: &PlayerBasis,
        viewer: Uuid,
        roster: &[Uuid],
        authorized_full_disclosure: bool,
    ) -> Result<(), InvalidPlayerWire> {
        let valid = self
            .subject_label
            .as_ref()
            .is_none_or(|label| !label.is_empty() && display_text(label, 1024))
            && (self.sector_subject.is_none() || self.kind == DecisionKind::Modes)
            && self.copy_preview.as_ref().is_none_or(|preview| {
                self.kind == DecisionKind::CopyTargets
                    && list(&preview.targets)
                    && preview.index < preview.targets.len()
                    && preview.targets.iter().all(PlayerTarget::valid)
            })
            && (self.casting_source.is_none() || self.kind == DecisionKind::PromptChoice)
            && (1..=6).contains(&roster.len())
            && unique(roster.iter())
            && roster.iter().all(|x| !x.is_nil())
            && !basis.game_id.is_nil()
            && !basis.context_id.is_nil()
            && self.basis == *basis
            && !viewer.is_nil()
            && roster.contains(&viewer)
            && (1..=6).contains(&self.responding_seat_ids.len())
            && unique(self.responding_seat_ids.iter())
            && self.responding_seat_ids.iter().all(|x| roster.contains(x))
            && !matches!(&self.domain, PlayerDomain::Payment { payer_seat_id: Some(id), .. } if !roster.contains(id))
            && (!matches!(
                self.kind,
                DecisionKind::LibrarySearch
                    | DecisionKind::SelectResolution
                    | DecisionKind::EntryReveal
                    | DecisionKind::OrderResolutionGraveyard
            ) || self.responding_seat_ids.len() == 1)
            && (!matches!(
                self.kind,
                DecisionKind::LibrarySearch | DecisionKind::EntryReveal
            ) || self.visibility == DecisionVisibility::RespondingSeat)
            && self.domain.valid()
            && self.domain.supports(self.kind)
            && self
                .deadline_at
                .as_ref()
                .is_none_or(|x| parse_utc_microsecond(x).is_some())
            && (authorized_full_disclosure
                || self.visibility == DecisionVisibility::Public
                || self.responding_seat_ids.contains(&viewer));
        if valid {
            Ok(())
        } else {
            Err(InvalidPlayerWire)
        }
    }
    pub(super) fn references_in(
        &self,
        objects: &std::collections::BTreeSet<PlayerHandle>,
        stack: &std::collections::BTreeSet<PlayerHandle>,
        roster: &[Uuid],
    ) -> bool {
        self.casting_source
            .as_ref()
            .is_none_or(|source| objects.contains(source))
            && self.domain_references_in(&self.domain, objects, stack, roster)
    }
    fn domain_references_in(
        &self,
        domain: &PlayerDomain,
        objects: &std::collections::BTreeSet<PlayerHandle>,
        stack: &std::collections::BTreeSet<PlayerHandle>,
        roster: &[Uuid],
    ) -> bool {
        if self
            .sector_subject
            .as_ref()
            .is_some_and(|subject| !objects.contains(subject))
        {
            return false;
        }
        let check = |t: &PlayerTarget| target_in(t, objects, stack, roster);
        if self
            .copy_preview
            .as_ref()
            .is_some_and(|p| !stack.contains(&p.source) || !p.targets.iter().all(check))
        {
            return false;
        }
        match domain {
            PlayerDomain::Options { options, .. } => options.iter().all(|option| {
                (option.take_effect.is_none() || self.kind == DecisionKind::OptionalEffect)
                    && option.option_object.as_ref().is_none_or(|handle| {
                        self.kind == DecisionKind::Modes && objects.contains(handle)
                    })
                    && option.copy_choice.as_ref().is_none_or(|choice| {
                        self.kind == DecisionKind::CopyTargets
                            && match choice {
                                PlayerCopyChoice::Change { target } => check(target),
                                PlayerCopyChoice::Retain => true,
                            }
                    })
            }),
            PlayerDomain::SplitCast {
                left: normal,
                right: adventure,
            }
            | PlayerDomain::AdventureCast { normal, adventure } => {
                normal
                    .as_deref()
                    .is_none_or(|face| self.domain_references_in(face, objects, stack, roster))
                    && self.domain_references_in(adventure, objects, stack, roster)
            }
            PlayerDomain::CounterRemoval { permanent, .. } => objects.contains(permanent),
            PlayerDomain::Number {
                piles: Some(piles), ..
            } => piles
                .iter()
                .flatten()
                .all(|handle| objects.contains(handle)),
            PlayerDomain::TriggerModes { source, modes, .. } => {
                source
                    .as_ref()
                    .is_none_or(|handle| objects.contains(handle))
                    && modes.iter().all(|mode| mode.targets.iter().all(check))
            }
            PlayerDomain::ImpulseCast {
                spell,
                targets,
                modes,
                permanent_targets,
                fixed_targets,
                target_slots,
                ..
            } => {
                objects.contains(spell)
                    && targets.iter().all(check)
                    && fixed_targets
                        .as_ref()
                        .is_none_or(|clauses| clauses.iter().all(|values| values.iter().all(check)))
                    && modes.as_ref().is_none_or(|spec| {
                        spec.modes.iter().all(|mode| mode.targets.iter().all(check))
                    })
                    && permanent_targets
                        .as_ref()
                        .is_none_or(|spec| spec.targets.iter().all(check))
                    && target_slots.as_ref().is_none_or(|slots| {
                        slots.iter().all(|slot| {
                            slot.per_player_seat_id
                                .is_none_or(|seat| roster.contains(&seat))
                                && slot.targets.iter().all(check)
                        })
                    })
            }
            PlayerDomain::SuspendedCast {
                spell,
                targets,
                target_slots,
                ..
            }
            | PlayerDomain::MadnessCast {
                spell,
                targets,
                target_slots,
                ..
            }
            | PlayerDomain::CascadeCast {
                spell,
                targets,
                target_slots,
                ..
            }
            | PlayerDomain::ReboundCast {
                spell,
                targets,
                target_slots,
                ..
            } => {
                objects.contains(spell)
                    && targets.iter().all(check)
                    && target_slots.as_ref().is_none_or(|slots| {
                        slots.iter().all(|slot| {
                            slot.per_player_seat_id
                                .is_none_or(|seat| roster.contains(&seat))
                                && slot.targets.iter().all(check)
                        })
                    })
            }
            PlayerDomain::Targets { targets } | PlayerDomain::Distribution { targets, .. } => {
                targets.iter().all(check)
            }
            PlayerDomain::TargetList {
                targets: xs,
                secondary_targets,
                target_slots,
                ..
            } => {
                xs.iter().all(check)
                    && secondary_targets
                        .iter()
                        .all(|group| check(&group.primary) && group.targets.iter().all(check))
                    && target_slots.as_ref().is_none_or(|slots| {
                        slots.iter().all(|slot| {
                            slot.per_player_seat_id
                                .is_none_or(|seat| roster.contains(&seat))
                                && slot.targets.iter().all(check)
                        })
                    })
            }
            PlayerDomain::Objects {
                objects: xs,
                prior_votes,
                prior_choices,
                ..
            } => {
                prior_choices
                    .iter()
                    .all(|row| roster.contains(&row.seat_id) && objects.contains(&row.object))
                    && xs.iter().all(|x| objects.contains(x))
                    && prior_votes
                        .iter()
                        .all(|vote| roster.contains(&vote.seat_id))
            }
            PlayerDomain::Ordering {
                objects: xs,
                labels,
                ..
            } => {
                labels.iter().all(|row| {
                    row.source_object.as_ref().is_none_or(|h| {
                        self.kind == DecisionKind::OrderTriggers && objects.contains(h)
                    })
                }) && (!matches!(
                    self.kind,
                    DecisionKind::OrderGraveyard | DecisionKind::OrderResolutionGraveyard
                ) || xs.iter().all(|x| objects.contains(x)))
            }
            PlayerDomain::Legend { conflicts } => conflicts
                .iter()
                .all(|c| c.objects.iter().all(|x| objects.contains(x))),
            PlayerDomain::Attackers {
                choices,
                capped_defenders,
                ..
            } => {
                capped_defenders.iter().all(|id| roster.contains(id))
                    && choices
                        .iter()
                        .all(|c| objects.contains(&c.attacker) && c.defenders.iter().all(check))
            }
            PlayerDomain::Blockers {
                choices,
                defending_seat_id,
                ..
            } => {
                defending_seat_id.is_none_or(|id| roster.contains(&id))
                    && choices.iter().all(|c| {
                        objects.contains(&c.blocker)
                            && c.attackers.iter().all(|x| objects.contains(x))
                    })
            }
            PlayerDomain::PromptChoice { prompt, .. } => match prompt {
                PlayerPromptDomain::Objects {
                    candidates, hidden, ..
                } => *hidden || candidates.iter().all(|h| objects.contains(h)),
                PlayerPromptDomain::Partition { candidates, .. }
                | PlayerPromptDomain::Distribute { candidates, .. } => {
                    candidates.iter().all(|h| objects.contains(h))
                }
                PlayerPromptDomain::Players { seats, .. } => {
                    seats.iter().all(|s| roster.contains(s))
                }
                PlayerPromptDomain::Targets { candidates, .. } => candidates.iter().all(check),
                PlayerPromptDomain::Options {
                    per_player_seat_id, ..
                } => per_player_seat_id.is_none_or(|seat| roster.contains(&seat)),
                PlayerPromptDomain::Number { .. }
                | PlayerPromptDomain::CardName { .. }
                | PlayerPromptDomain::Text { .. }
                | PlayerPromptDomain::Artist
                | PlayerPromptDomain::ArtistExcluding { .. } => true,
            },
            PlayerDomain::CombatDamage { sources } => sources
                .iter()
                .all(|s| objects.contains(&s.source) && s.targets.iter().all(check)),
            _ => true,
        }
    }
    /// Validate a response against independently supplied frozen descriptor/page facts.
    /// This method does not establish those facts or run native legality.
    /// # Errors
    /// Rejects foreign command/decision/viewer, incompatible shape or out-of-domain choices.
    pub fn validate_response(
        &self,
        command: &PlayerCommand,
        viewer: Uuid,
        roster: &[Uuid],
        pages: &[PlayerChoicePage],
    ) -> Result<(), InvalidPlayerWire> {
        command.validate()?;
        self.validate(&command.basis, viewer, roster, false)?;
        if pages.len() > 100 {
            return Err(InvalidPlayerWire);
        }
        let PlayerAction::Choose { decision, response } = &command.action else {
            return Err(InvalidPlayerWire);
        };
        let query = match &self.domain {
            PlayerDomain::Options { query, .. } => query.as_ref(),
            _ => None,
        };
        let mut extra = Vec::new();
        for page in pages {
            if page.basis != self.basis
                || page.viewer_seat_id != viewer
                || page.decision != self.decision
                || Some(&page.query) != query
                || !page.valid()
            {
                return Err(InvalidPlayerWire);
            }
            extra.extend(page.options.iter().map(|x| x.handle.clone()));
        }
        if self.basis == command.basis
            && self.decision == *decision
            && self.responding_seat_ids.contains(&viewer)
            && self.domain.valid()
            && self.domain.supports(self.kind)
            && (response.cast_face() != Some(PlayerCastFace::SplitRight)
                || matches!(self.domain, PlayerDomain::SplitCast { .. }))
            && (!response.casts_adventure()
                || matches!(self.domain, PlayerDomain::AdventureCast { .. }))
            && self.domain.allows(response, &extra)
        {
            Ok(())
        } else {
            Err(InvalidPlayerWire)
        }
    }
}
/// Bounded choice query. The actual server resolves the cursor's scope separately.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerChoiceQuery {
    #[serde(deserialize_with = "crate::provider_json::object")]
    pub basis: PlayerBasis,
    pub decision: PlayerHandle,
    pub query: PlayerHandle,
    #[serde(deserialize_with = "nullable_handle")]
    pub cursor: Option<PlayerHandle>,
    pub limit: NativeRevision,
}
impl PlayerChoiceQuery {
    /// Check a manually constructed bounded query before a future dispatch.
    /// # Errors
    /// Rejects nil basis IDs and a page limit outside1..=100.
    pub fn validate(&self) -> Result<(), InvalidPlayerWire> {
        if self.basis.game_id.is_nil()
            || self.basis.context_id.is_nil()
            || !(1..=100).contains(&self.limit.get())
        {
            Err(InvalidPlayerWire)
        } else {
            Ok(())
        }
    }
}
/// Original query/cursor and viewer echoed for exact response correlation.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerChoicePage {
    #[serde(deserialize_with = "crate::provider_json::object")]
    pub basis: PlayerBasis,
    #[serde(deserialize_with = "crate::identifiers::uuid")]
    pub viewer_seat_id: Uuid,
    pub decision: PlayerHandle,
    pub query: PlayerHandle,
    #[serde(deserialize_with = "nullable_handle")]
    pub cursor: Option<PlayerHandle>,
    #[serde(deserialize_with = "crate::provider_json::objects")]
    pub options: Vec<PlayerOption>,
    #[serde(deserialize_with = "nullable_handle")]
    pub next_cursor: Option<PlayerHandle>,
}
impl PlayerChoicePage {
    fn valid(&self) -> bool {
        self.options.len() <= 100
            && options(&self.options)
            && self
                .next_cursor
                .as_ref()
                .is_none_or(|x| !self.options.is_empty() && Some(x) != self.cursor.as_ref())
    }
    /// Bind a bounded page to its original query and trusted viewer seat.
    /// # Errors
    /// Rejects invalid page bounds, changed query/basis/viewer/cursor or duplicate options.
    pub fn validate(
        &self,
        request: &PlayerChoiceQuery,
        viewer: Uuid,
    ) -> Result<(), InvalidPlayerWire> {
        request.validate()?;
        if viewer.is_nil() {
            return Err(InvalidPlayerWire);
        }
        let limit = usize::try_from(request.limit.get()).map_err(|_| InvalidPlayerWire)?;
        if (1..=100).contains(&limit)
            && self.options.len() <= limit
            && self.valid()
            && self.basis == request.basis
            && self.viewer_seat_id == viewer
            && self.decision == request.decision
            && self.query == request.query
            && self.cursor == request.cursor
            && (self.next_cursor.is_none() || self.options.len() == limit)
        {
            Ok(())
        } else {
            Err(InvalidPlayerWire)
        }
    }
}

/// Semantic category projected for universal `PromptChoice` decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlayerPromptCategory {
    SourceChosenPermanent,
    LifeRedistribution,
    Guess,
    Generic,
    Modal,
    VillainousChoice,
    Dilemma,
    Vote,
    PileSplit,
    Search,
    Tribute,
    Clash,
    TabletopHonorSystem,
    Subgame,
    PhysicalFlip,
    Custom,
}
/// Selection limits on a chooser's object prompt. Mana values follow candidate order.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PlayerSelectionRule {
    DistinctNames,
    DistinctManaValues {
        values: Vec<RulesInteger>,
    },
    DistinctPowers,
    SharedCardType,
    DistinctCardTypes,
    MinDistinctCardTypes {
        minimum: u8,
    },
    MaxTotalManaValue {
        maximum: u16,
        values: Vec<RulesInteger>,
    },
    MinTotalPower {
        minimum: RulesInteger,
    },
    MaxTotalPower {
        maximum: RulesInteger,
    },
}
/// Printed face constraints on a public name search. The frozen native domain
/// remains authoritative for faces missing from a client's catalogue.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PlayerCardNameFilter {
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub same_cost_as_host: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_names: Option<Vec<String>>,
    pub required: Vec<String>,
    pub alternatives: Vec<String>,
    pub excluded: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mana_value: Option<RulesInteger>,
}

impl PlayerCardNameFilter {
    fn valid(&self) -> bool {
        self.allowed_names.as_ref().is_none_or(|names| {
            list(names) && !names.is_empty() && names.iter().all(|name| valid_prompt_name(name))
        }) && [&self.required, &self.alternatives, &self.excluded]
            .iter()
            .all(|words| {
                words.len() <= 32
                    && words.iter().all(|word| {
                        !word.is_empty()
                            && word.len() <= 32
                            && word.chars().all(|c| c.is_ascii_alphabetic())
                    })
            })
    }
}

/// Single generic domain payload for universal toolbox `PromptChoice`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum PlayerPromptDomain {
    Objects {
        candidates: Vec<PlayerHandle>,
        minimum: RulesCount,
        maximum: RulesCount,
        hidden: bool,
        #[serde(
            default,
            skip_serializing_if = "Vec::is_empty",
            deserialize_with = "crate::provider_json::objects"
        )]
        rules: Vec<PlayerSelectionRule>,
    },
    Players {
        #[serde(deserialize_with = "crate::identifiers::uuid_list")]
        seats: Vec<Uuid>,
        minimum: u8,
        maximum: u8,
    },
    Options {
        #[serde(
            rename = "perPlayerSeatId",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        per_player_seat_id: Option<Uuid>,
        #[serde(deserialize_with = "crate::provider_json::objects")]
        options: Vec<PlayerOption>,
        minimum: u8,
        maximum: u8,
        #[serde(rename = "allowRepeat")]
        allow_repeat: bool,
    },
    Number {
        minimum: RulesInteger,
        maximum: RulesInteger,
    },
    CardName {
        #[serde(rename = "nonlandOnly")]
        nonland_only: bool,
        #[serde(
            rename = "creatureOnly",
            default,
            skip_serializing_if = "std::ops::Not::not"
        )]
        creature_only: bool,
        #[serde(
            rename = "suggestedName",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        suggested_name: Option<String>,
        #[serde(
            rename = "nameFilter",
            default,
            skip_serializing_if = "Option::is_none"
        )]
        name_filter: Option<Box<PlayerCardNameFilter>>,
    },
    Partition {
        candidates: Vec<PlayerHandle>,
        #[serde(rename = "pileCount")]
        pile_count: u8,
        #[serde(rename = "minPerPile")]
        min_per_pile: u8,
    },
    Distribute {
        candidates: Vec<PlayerHandle>,
        total: u16,
    },
    Text {
        prompt: String,
    },
    Artist,
    ArtistExcluding {
        excluded: String,
    },
    Targets {
        candidates: Vec<PlayerTarget>,
        minimum: RulesCount,
        maximum: RulesCount,
    },
}
impl PlayerPromptDomain {
    fn valid(&self) -> bool {
        match self {
            Self::Objects {
                candidates,
                minimum,
                maximum,
                rules,
                hidden,
            } => {
                list(candidates)
                    && unique(candidates.iter())
                    && minimum.as_rules_integer() <= maximum.as_rules_integer()
                    && rules.len() <= 3
                    && rules.iter().all(|rule| match rule {
                        PlayerSelectionRule::DistinctManaValues { values }
                        | PlayerSelectionRule::MaxTotalManaValue { values, .. } => {
                            values.is_empty() || (!*hidden && values.len() == candidates.len())
                        }
                        _ => true,
                    })
            }
            Self::Players {
                seats,
                minimum,
                maximum,
            } => {
                seats.len() <= 6
                    && unique(seats.iter())
                    && seats.iter().all(|s| !s.is_nil())
                    && minimum <= maximum
            }
            Self::Options {
                per_player_seat_id,
                options: opts,
                minimum,
                maximum,
                ..
            } => {
                options(opts)
                    && minimum <= maximum
                    && per_player_seat_id.is_none_or(|seat| !seat.is_nil())
            }
            Self::Number { minimum, maximum } => minimum <= maximum,
            Self::CardName {
                nonland_only,
                creature_only,
                suggested_name,
                name_filter,
            } => {
                !(*nonland_only && *creature_only)
                    && name_filter.as_ref().is_none_or(|f| f.valid())
                    && suggested_name
                        .as_ref()
                        .is_none_or(|name| valid_prompt_name(name))
            }
            Self::Partition {
                candidates,
                pile_count,
                ..
            } => list(candidates) && unique(candidates.iter()) && (2..=16).contains(pile_count),
            Self::Distribute { candidates, .. } => list(candidates) && unique(candidates.iter()),
            Self::Text { prompt } => !prompt.is_empty() && display_text(prompt, 1024),
            Self::Artist => true,
            Self::ArtistExcluding { excluded } => {
                !excluded.trim().is_empty() && display_text(excluded, 256)
            }
            Self::Targets {
                candidates,
                minimum,
                maximum,
            } => {
                candidates.len() <= 256
                    && candidates.iter().all(PlayerTarget::valid)
                    && unique(candidates.iter())
                    && minimum.as_rules_integer() <= maximum.as_rules_integer()
            }
        }
    }
    fn allows(&self, reply: &PlayerPromptReply) -> bool {
        match (self, reply) {
            (
                Self::Objects {
                    candidates,
                    minimum,
                    maximum,
                    ..
                },
                PlayerPromptReply::Objects { objects },
            ) => {
                within(objects.len(), minimum, maximum)
                    && unique(objects.iter())
                    && objects.iter().all(|h| candidates.contains(h))
            }
            (
                Self::Players {
                    seats,
                    minimum,
                    maximum,
                },
                PlayerPromptReply::Players { seats: chosen },
            ) => {
                (usize::from(*minimum)..=usize::from(*maximum)).contains(&chosen.len())
                    && unique(chosen.iter())
                    && chosen.iter().all(|s| seats.contains(s))
            }
            (
                Self::Options {
                    options: opts,
                    minimum,
                    maximum,
                    allow_repeat,
                    ..
                },
                PlayerPromptReply::Options { options: chosen },
            ) => {
                (usize::from(*minimum)..=usize::from(*maximum)).contains(&chosen.len())
                    && (*allow_repeat || unique(chosen.iter()))
                    && chosen.iter().all(|h| opts.iter().any(|o| &o.handle == h))
            }
            (Self::Number { minimum, maximum }, PlayerPromptReply::Number { value }) => {
                value >= minimum && value <= maximum
            }
            (Self::CardName { .. }, PlayerPromptReply::CardName { name }) => {
                valid_prompt_name(name)
            }
            (Self::Text { .. } | Self::Artist, PlayerPromptReply::Text { value }) => {
                !value.trim().is_empty()
            }
            (Self::ArtistExcluding { excluded }, PlayerPromptReply::Text { value }) => {
                let trimmed = value.trim();
                !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case(excluded.trim())
            }
            (
                Self::Targets {
                    candidates,
                    minimum,
                    maximum,
                },
                PlayerPromptReply::Targets { targets: chosen },
            ) => {
                within(chosen.len(), minimum, maximum)
                    && unique(chosen.iter())
                    && chosen.iter().all(|t| candidates.contains(t))
            }
            (
                Self::Partition {
                    candidates,
                    pile_count,
                    min_per_pile,
                },
                PlayerPromptReply::Partition { piles },
            ) => {
                piles.len() == usize::from(*pile_count)
                    && piles.iter().all(|p| p.len() >= usize::from(*min_per_pile))
                    && {
                        let flat: Vec<_> = piles.iter().flat_map(|p| p.iter()).collect();
                        flat.len() == candidates.len()
                            && unique(flat.iter().copied())
                            && flat.iter().all(|h| candidates.contains(h))
                    }
            }
            (
                Self::Distribute { candidates, total },
                PlayerPromptReply::Distribution { allocations },
            ) => {
                let mut sum: u32 = 0;
                let mut seen = std::collections::BTreeSet::new();
                for (handle, share) in allocations {
                    if !candidates.contains(handle) || !seen.insert(handle) {
                        return false;
                    }
                    sum = sum.saturating_add(u32::from(*share));
                }
                sum == u32::from(*total)
            }
            _ => false,
        }
    }
}
