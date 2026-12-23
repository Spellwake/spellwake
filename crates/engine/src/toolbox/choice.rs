//! Universal `PromptChoice` engine, choice history, and `ChoiceMade` event metadata.
//!
//! Replaces bespoke `*ChoiceFrame` structs with one generic interactive choice
//! packet supporting objects, players, options, numbers, colors, card types,
//! subtypes, card names, and N-pile partitions. Every resolved choice records
//! history and emits a generic `ChoiceMade` occurrence.

use crate::{
    effects::EffectError,
    land::LandType,
    mana::ManaType,
    object_identity::ObjectId,
    priority::SeatId,
    program::{CardType, ColorMask, DefinitionError, PlaneswalkerSubtype, ValueExpr},
    stack_window::StackEntryId,
    toolbox::{
        env::BindingId,
        query::{ObjectQuery, PlayerSelector, QueryZone},
        tags::TagKey,
        zone_op::SelectionConstraint,
    },
};
use spellwake_contracts::{
    RulesInteger,
    creature_types::{CreatureTypeId, CreatureTypeVocabulary},
};
use std::collections::BTreeSet;

/// Semantic category of a [`PromptChoiceSpec`], carried into choice history and
/// `RulesOccurrence::ChoiceMade` so triggers like Doctor Who villainous choices,
/// Star Trek dilemmas, votes, and modal watchers reuse one event pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ChoiceCategory {
    Generic,
    Modal,
    VillainousChoice,
    Dilemma,
    Vote,
    PileSplit,
    Guess,
    Search,
    Tribute,
    Clash,
    /// Permanent choice that establishes the ability source's persistent `entry_chosen_permanent`
    /// for linked abilities (CR 607.2a, e.g. Zenos yae Galvus).
    SourceChosenPermanent,
    /// Interactive Tabletop Honor System prompt strictly isolated to non-deterministic
    /// Un-set / Acorn / casual tabletop cards (never emitted for black-border base formats).
    TabletopHonorSystem,
    /// CR 725: Subgame outcome prompt (`Shahrazad`).
    Subgame,
    /// Honor-system physical dexterity flip prompt (`Chaos Orb`, `Falling Star`).
    PhysicalFlip,
    /// CR 119.7: Life-total redistribution permutation (`Reverse the Sands`), where no player
    /// prohibited from gaining/losing/changing life may be assigned a forbidden new total.
    LifeRedistribution,
    Custom(u16),
    /// The chooser assigns a category to each player in the enclosing loop.
    PlayerClassification,
}

/// Which subtype family is offered by [`PromptDomain::Subtype`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubtypeChoiceKind {
    Creature,
    BasicLand,
    NonbasicLand,
    Land,
    Planeswalker,
}

/// Program-time domain specification for `Instruction::PromptChoice`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptDomain {
    /// Choose `min..=max` objects from `query`.
    Objects {
        query: ObjectQuery,
        min: Box<ValueExpr>,
        max: Box<ValueExpr>,
        constraint: Option<SelectionConstraint>,
        max_total_power: Option<Box<ValueExpr>>,
        min_total_power: Option<Box<ValueExpr>>,
        hidden: bool,
        /// When true, append chosen/unchosen objects into `bind_to`/`bind_unchosen` across loop
        /// iterations instead of overwriting previous iterations.
        append_bindings: bool,
    },
    /// Choose `min..=max` players from `selector`.
    Players {
        selector: PlayerSelector,
        min: u8,
        max: u8,
        random: bool,
        /// Optional binding slot to append chosen players into across loop iterations.
        append_to: Option<BindingId>,
    },
    /// Choose `min..=max` labeled options.
    Options {
        labels: Vec<String>,
        min: u8,
        max: u8,
        allow_repeat: bool,
        secret: bool,
        exclude_used_on_source: bool,
        dynamic_count: Option<Box<crate::program::DynamicModalCount>>,
    },
    /// Choose an integer in `min..=max`.
    Number {
        min: Box<ValueExpr>,
        max: Box<ValueExpr>,
    },
    /// Choose one color from `allowed` (or all five WUBRG colors when empty).
    Color { allowed: ColorMask },
    /// Choose one card type from `allowed` (or the 7 standard types when empty).
    /// When `shared_among_linked_min` is `Some(k)`, restrict to card types shared by at least `k`
    /// exiled cards linked to the source (e.g. Apex Observatory).
    CardType {
        allowed: Vec<CardType>,
        shared_among_linked_min: Option<u8>,
    },
    /// Choose a subtype from a typed family.
    Subtype {
        kind: SubtypeChoiceKind,
        excluding: BTreeSet<CreatureTypeId>,
        legacy_slot: Option<crate::program::CreatureTypeSlot>,
    },
    /// Choose a card name (optionally nonland only).
    CardName {
        nonland_only: bool,
        filter: Option<Box<CardNameFilter>>,
    },
    /// Choose an artist name (e.g. Fascist Art Director).
    Artist,
    /// Choose an artist name other than the excluded artist (e.g. Persecute Artist).
    ArtistExcluding(String),
    /// Partition all objects from `query` into `pile_count` disjoint piles (e.g. Fact or Fiction,
    /// Raging River, Space Beleren).
    Partition {
        query: ObjectQuery,
        pile_count: u8,
        min_per_pile: u8,
    },
    /// Offer a mana payment with `fixed` plus dynamically evaluated `extra_generic`,
    /// jumping to `paid_destination` if paid or `declined_destination` if declined.
    ManaPayment {
        fixed: crate::mana::ManaCost,
        extra_generic: Box<ValueExpr>,
        snow_required: Option<Box<ValueExpr>>,
        paid_destination: usize,
        declined_destination: usize,
        from_object: Option<ObjectQuery>,
        /// Optional scaled colored/generic mana cost (`unit * max(0, count)`), e.g. Cyclone.
        scaled_mana: Option<(crate::mana::ManaCost, Box<ValueExpr>)>,
    },
    /// Attempt to pay `amount` snow mana (`{S}`) from the chooser's mana pool,
    /// jumping to `paid_destination` if paid or `declined_destination` if unable to pay.
    SnowManaPayment {
        amount: Box<ValueExpr>,
        paid_destination: usize,
        declined_destination: usize,
    },
    /// Choose one counter kind currently present on any object matching `query`, binding
    /// `ExecValue::CounterKind(kind)` into `bind_to` (or leaving it unbound if none exist).
    CounterKindOn { query: ObjectQuery },
    /// Choose one player or planeswalker currently being attacked by a creature controlled by
    /// a player in `attacker_controller`, binding `ExecValue::Players([seat])` or
    /// `ExecValue::Objects([pw_id])` into `bind_to`.
    AttackedDefenders {
        attacker_controller: Box<PlayerSelector>,
    },
    /// Choose an English alphabet letter (`A`..=`Z`, or consonants only with `Y` included when
    /// `consonants_only` is true), binding its 1-based alphabet index (`1..=26`) as `ExecValue::Int`.
    Letter { consonants_only: bool },
    /// Choose any printed permanent counter kind (`CounterKind::PERMANENT`), binding
    /// `ExecValue::CounterKind(kind)` into `bind_to`.
    PrintedCounterKind,
    /// Interactive Yes/No attestation prompt carrying an explicit question label.
    /// Resolves to a 2-option `ResolvedPromptDomain::Options` (`[Yes, No]`), binding
    /// `ExecValue::Bool(accepted)` into `bind_to` and setting `last_action_succeeded = accepted`.
    YesNo {
        prompt: String,
        against: Option<PlayerSelector>,
    },
    /// Freeform text input prompt carrying an explicit instruction label.
    /// Resolves to `ResolvedPromptDomain::Text`, binding `ExecValue::Text(value)` into `bind_to`.
    Text { prompt: String },
    /// Uniformly select one option at random from `labels` via the deterministic `EntropyTape`,
    /// binding `ExecValue::OptionIndex(idx)` into `bind_to` and recording `chosen_option_index`.
    RandomOption { labels: Vec<String> },
    /// Uniformly select one integer at random from `values` via the deterministic `EntropyTape`,
    /// binding `ExecValue::Int(val)` into `bind_to` and recording `chosen_number` (e.g.
    /// "Choose 1, 2, or 3 at random").
    RandomNumber { values: Vec<i32> },
}

/// English alphabet consonant labels (`Y` counts as a consonant per Unfinity rules).
pub const CONSONANT_LABELS: [&str; 21] = [
    "B", "C", "D", "F", "G", "H", "J", "K", "L", "M", "N", "P", "Q", "R", "S", "T", "V", "W", "X",
    "Y", "Z",
];

/// 1-based English alphabet indices corresponding to [`CONSONANT_LABELS`].
pub const CONSONANT_ALPHABET_INDICES: [u8; 21] = [
    2, 3, 4, 6, 7, 8, 10, 11, 12, 13, 14, 16, 17, 18, 19, 20, 22, 23, 24, 25, 26,
];

/// All 26 English alphabet letter labels (`A`..=`Z`).
pub const ALL_LETTER_LABELS: [&str; 26] = [
    "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S",
    "T", "U", "V", "W", "X", "Y", "Z",
];

impl PromptDomain {
    /// Choose one of the five MTG colors.
    #[must_use]
    pub const fn color() -> Self {
        Self::Color {
            allowed: ColorMask::ALL,
        }
    }

    /// Choose a single player (or opponent when `opponents_only` is true).
    #[must_use]
    pub fn player(opponents_only: bool) -> Self {
        Self::Players {
            selector: PlayerSelector::Group(if opponents_only {
                crate::program::AffectedPlayers::EachOpponent
            } else {
                crate::program::AffectedPlayers::EachPlayer
            }),
            min: 1,
            max: 1,
            random: false,
            append_to: None,
        }
    }

    /// Choose a single player (or opponent when `opponents_only` is true) at random.
    #[must_use]
    pub fn random_player(opponents_only: bool) -> Self {
        Self::Players {
            selector: PlayerSelector::Group(if opponents_only {
                crate::program::AffectedPlayers::EachOpponent
            } else {
                crate::program::AffectedPlayers::EachPlayer
            }),
            min: 1,
            max: 1,
            random: true,
            append_to: None,
        }
    }

    /// Choose one card type from `allowed` (or the 7 standard types when empty).
    #[must_use]
    pub const fn card_type(allowed: Vec<CardType>) -> Self {
        Self::CardType {
            allowed,
            shared_among_linked_min: None,
        }
    }

    /// Choose one of the five basic land types.
    #[must_use]
    pub fn basic_land_type() -> Self {
        Self::Subtype {
            kind: SubtypeChoiceKind::BasicLand,
            excluding: BTreeSet::new(),
            legacy_slot: None,
        }
    }

    /// Choose one of the nonbasic land types (CR 205.3i).
    #[must_use]
    pub fn nonbasic_land_type() -> Self {
        Self::Subtype {
            kind: SubtypeChoiceKind::NonbasicLand,
            excluding: BTreeSet::new(),
            legacy_slot: None,
        }
    }

    /// Choose an integer in `min..=max`.
    #[must_use]
    pub fn number_range(min: u16, max: u16) -> Self {
        Self::Number {
            min: Box::new(ValueExpr::Literal(RulesInteger::from(i64::from(min)))),
            max: Box::new(ValueExpr::Literal(RulesInteger::from(i64::from(max)))),
        }
    }

    /// Choose one labeled option from `labels`.
    #[must_use]
    pub fn labeled_option(labels: Vec<String>) -> Self {
        Self::Options {
            labels,
            min: 1,
            max: 1,
            allow_repeat: false,
            secret: false,
            exclude_used_on_source: false,
            dynamic_count: None,
        }
    }

    /// Choose a card name (optionally restricted to nonland cards).
    #[must_use]
    pub const fn card_name(nonland_only: bool) -> Self {
        Self::CardName {
            nonland_only,
            filter: None,
        }
    }

    #[must_use]
    pub fn filtered_card_name(filter: CardNameFilter) -> Self {
        Self::CardName {
            nonland_only: false,
            filter: Some(Box::new(filter)),
        }
    }

    /// Issue a Yes/No attestation prompt with an explicit question label.
    #[must_use]
    pub fn yes_no(prompt: impl Into<String>) -> Self {
        Self::YesNo {
            prompt: prompt.into(),
            against: None,
        }
    }

    /// Issue a yes/no prompt involving another participant (e.g. a targeted opponent in a contest).
    #[must_use]
    pub fn yes_no_against(prompt: impl Into<String>, against: PlayerSelector) -> Self {
        Self::YesNo {
            prompt: prompt.into(),
            against: Some(against),
        }
    }

    /// Issue a freeform text input prompt with an explicit instruction label.
    #[must_use]
    pub fn text(prompt: impl Into<String>) -> Self {
        Self::Text {
            prompt: prompt.into(),
        }
    }

    /// Whether any part of this domain depends on an announced target.
    #[must_use]
    pub fn uses_target(&self) -> bool {
        match self {
            Self::Objects {
                query,
                min,
                max,
                max_total_power,
                min_total_power,
                ..
            } => {
                query.uses_target()
                    || min.uses_target()
                    || max.uses_target()
                    || max_total_power
                        .as_deref()
                        .is_some_and(ValueExpr::uses_target)
                    || min_total_power
                        .as_deref()
                        .is_some_and(ValueExpr::uses_target)
            }
            Self::Players { selector, .. } => selector.uses_target(),
            Self::Number { min, max } => min.uses_target() || max.uses_target(),
            Self::Partition { query, .. } => query.uses_target(),
            Self::ManaPayment {
                extra_generic,
                snow_required,
                scaled_mana,
                ..
            } => {
                extra_generic.uses_target()
                    || snow_required.as_deref().is_some_and(ValueExpr::uses_target)
                    || scaled_mana
                        .as_ref()
                        .is_some_and(|(_, count)| count.uses_target())
            }
            Self::CardName { filter, .. } => filter
                .as_ref()
                .and_then(|filter| filter.mana_value.as_ref())
                .is_some_and(ValueExpr::uses_target),
            Self::SnowManaPayment { amount, .. } => amount.uses_target(),
            Self::CounterKindOn { query } => query.uses_target(),
            Self::AttackedDefenders {
                attacker_controller,
            } => attacker_controller.uses_target(),
            Self::Options { .. }
            | Self::Color { .. }
            | Self::CardType { .. }
            | Self::Subtype { .. }
            | Self::Artist
            | Self::ArtistExcluding(_)
            | Self::Letter { .. }
            | Self::PrintedCounterKind
            | Self::Text { .. }
            | Self::RandomOption { .. }
            | Self::RandomNumber { .. } => false,
            Self::YesNo { against, .. } => {
                against.as_ref().is_some_and(PlayerSelector::uses_target)
            }
        }
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::Objects {
                query,
                min,
                max,
                max_total_power,
                min_total_power,
                ..
            } => {
                query.validate_vocabulary(vocabulary)?;
                min.validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
                max.validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
                if let Some(limit) = max_total_power {
                    limit
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| DefinitionError::InvalidInstruction)?;
                }
                if let Some(limit) = min_total_power {
                    limit
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| DefinitionError::InvalidInstruction)?;
                }
            }
            Self::Players {
                selector, min, max, ..
            } => {
                if min > max {
                    return Err(DefinitionError::InvalidInstruction);
                }
                selector.validate_vocabulary(vocabulary)?;
            }
            Self::Options {
                labels, min, max, ..
            } => {
                if labels.is_empty() || labels.len() > usize::from(u8::MAX) || min > max {
                    return Err(DefinitionError::InvalidInstruction);
                }
            }
            Self::Number { min, max } => {
                min.validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
                max.validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
            }
            Self::Partition {
                query, pile_count, ..
            } => {
                if *pile_count < 2 {
                    return Err(DefinitionError::InvalidInstruction);
                }
                query.validate_vocabulary(vocabulary)?;
            }
            Self::ManaPayment {
                extra_generic,
                snow_required,
                scaled_mana,
                ..
            } => {
                extra_generic
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
                if let Some(snow) = snow_required {
                    snow.validate_vocabulary(vocabulary)
                        .map_err(|_| DefinitionError::InvalidInstruction)?;
                }
                if let Some((_, count)) = scaled_mana {
                    count
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| DefinitionError::InvalidInstruction)?;
                }
            }
            Self::CardName { filter, .. } => {
                if let Some(value) = filter
                    .as_ref()
                    .and_then(|filter| filter.mana_value.as_ref())
                {
                    value
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| DefinitionError::InvalidInstruction)?;
                }
            }
            Self::SnowManaPayment { amount, .. } => {
                amount
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
            }
            Self::Subtype {
                kind, excluding, ..
            } => {
                if excluding.iter().any(|id| vocabulary.label(*id).is_none()) {
                    return Err(DefinitionError::ForeignCreatureType);
                }
                if *kind == SubtypeChoiceKind::Creature && excluding.len() == vocabulary.len() {
                    return Err(DefinitionError::EmptyCreatureTypeDomain);
                }
            }
            Self::Color { .. }
            | Self::CardType { .. }
            | Self::Artist
            | Self::ArtistExcluding(_)
            | Self::Letter { .. }
            | Self::PrintedCounterKind
            | Self::YesNo { .. }
            | Self::Text { .. } => {}
            Self::RandomOption { labels } => {
                if labels.is_empty() || labels.len() > usize::from(u8::MAX) {
                    return Err(DefinitionError::InvalidInstruction);
                }
            }
            Self::RandomNumber { values } => {
                if values.is_empty() || values.len() > usize::from(u8::MAX) {
                    return Err(DefinitionError::InvalidInstruction);
                }
            }
            Self::CounterKindOn { query } => {
                query.validate_vocabulary(vocabulary)?;
            }
            Self::AttackedDefenders {
                attacker_controller,
            } => {
                attacker_controller.validate_vocabulary(vocabulary)?;
            }
        }
        Ok(())
    }
}

/// Complete program specification for `Instruction::PromptChoice`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptChoiceSpec {
    pub chooser: PlayerSelector,
    pub domain: PromptDomain,
    pub category: ChoiceCategory,
    /// Primary binding slot receiving the chosen value in [`crate::toolbox::ExecEnv`].
    pub bind_to: BindingId,
    /// For `Objects` domains, optional slot receiving unchosen candidates.
    pub bind_unchosen: Option<BindingId>,
    /// For `Partition` domains, optional tag key tagging every object with its assigned pile index.
    pub tag_partition: Option<TagKey>,
    /// When true, skip prompting if there is at most one legal answer (e.g. 0 candidates with min 0).
    pub auto_resolve_trivial: bool,
    /// Optional per-option executable branches spliced at resolution time for `PromptDomain::Options`.
    pub option_branches: Vec<crate::program::ExecutableBody>,
}

impl PromptChoiceSpec {
    /// Binding slot populated with unchosen objects by [`Self::choose_objects_instructions`].
    #[must_use]
    pub const fn unchosen_binding() -> BindingId {
        BindingId(1)
    }

    /// Construct a creature-type choice spec bound to a legacy [`crate::program::CreatureTypeSlot`].
    #[must_use]
    pub fn choose_creature_type(
        into: crate::program::CreatureTypeSlot,
        excluding: BTreeSet<CreatureTypeId>,
    ) -> Self {
        Self {
            chooser: PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            domain: PromptDomain::Subtype {
                kind: SubtypeChoiceKind::Creature,
                excluding,
                legacy_slot: Some(into),
            },
            category: ChoiceCategory::Generic,
            bind_to: BindingId(9900u16.saturating_add(into.ordinal())),
            bind_unchosen: None,
            tag_partition: None,
            auto_resolve_trivial: false,
            option_branches: Vec::new(),
        }
    }

    /// Construct a resolution-time non-object value choice prompt for `chooser`.
    #[must_use]
    pub fn choose_value(chooser: crate::program::ResolvingPlayer, domain: PromptDomain) -> Self {
        Self {
            chooser: PlayerSelector::Resolving(chooser),
            domain,
            category: ChoiceCategory::Generic,
            bind_to: BindingId(0),
            bind_unchosen: None,
            tag_partition: None,
            auto_resolve_trivial: true,
            option_branches: Vec::new(),
        }
    }

    /// Construct a resolution-time modal branch choice prompt for `chooser`.
    #[must_use]
    pub fn choose_option(
        chooser: crate::program::ResolvingPlayer,
        options: Vec<(String, crate::program::ExecutableBody)>,
    ) -> Self {
        let (labels, option_branches): (Vec<_>, Vec<_>) = options.into_iter().unzip();
        Self {
            chooser: PlayerSelector::Resolving(chooser),
            domain: PromptDomain::Options {
                labels,
                min: 1,
                max: 1,
                allow_repeat: false,
                secret: false,
                exclude_used_on_source: false,
                dynamic_count: None,
            },
            category: ChoiceCategory::Modal,
            bind_to: BindingId(0),
            bind_unchosen: None,
            tag_partition: None,
            auto_resolve_trivial: false,
            option_branches,
        }
    }

    /// Construct a dynamic mana payment prompt offering `payer` to pay `fixed` plus
    /// `extra_generic`, jumping to `paid_destination` if paid or `declined_destination` if declined.
    #[must_use]
    pub fn offer_dynamic_mana_payment(
        payer: crate::program::ResolvingPlayer,
        fixed: crate::mana::ManaCost,
        extra_generic: ValueExpr,
        paid_destination: usize,
        declined_destination: usize,
    ) -> Self {
        Self {
            chooser: PlayerSelector::Resolving(payer),
            domain: PromptDomain::ManaPayment {
                fixed,
                extra_generic: Box::new(extra_generic),
                snow_required: None,
                paid_destination,
                declined_destination,
                from_object: None,
                scaled_mana: None,
            },
            category: ChoiceCategory::Generic,
            bind_to: BindingId(0),
            bind_unchosen: None,
            tag_partition: None,
            auto_resolve_trivial: false,
            option_branches: Vec::new(),
        }
    }

    /// Construct a snow mana payment step attempting to debit `amount` snow mana from `payer`,
    /// jumping to `paid_destination` on success or `declined_destination` if insufficient snow mana.
    #[must_use]
    pub fn pay_snow_mana(
        payer: crate::program::ResolvingPlayer,
        amount: ValueExpr,
        paid_destination: usize,
        declined_destination: usize,
    ) -> Self {
        Self {
            chooser: PlayerSelector::Resolving(payer),
            domain: PromptDomain::SnowManaPayment {
                amount: Box::new(amount),
                paid_destination,
                declined_destination,
            },
            category: ChoiceCategory::Generic,
            bind_to: BindingId(0),
            bind_unchosen: None,
            tag_partition: None,
            auto_resolve_trivial: false,
            option_branches: Vec::new(),
        }
    }

    /// Require `snow` mana from snow sources (`{S}`, CR 107.4h) as part of this mana payment prompt.
    #[must_use]
    pub fn with_snow_required(mut self, snow: ValueExpr) -> Self {
        if let PromptDomain::ManaPayment { snow_required, .. } = &mut self.domain {
            *snow_required = Some(Box::new(snow));
        }
        self
    }

    /// Add `unit * max(0, count)` (including colored mana symbols) to this mana payment prompt.
    #[must_use]
    pub fn with_scaled_mana(mut self, unit: crate::mana::ManaCost, count: ValueExpr) -> Self {
        if let PromptDomain::ManaPayment { scaled_mana, .. } = &mut self.domain {
            *scaled_mana = Some((unit, Box::new(count)));
        }
        self
    }

    /// Inspect the optional snow-mana requirement on a `PromptDomain::ManaPayment` spec.
    #[must_use]
    pub fn mana_payment_snow_required(&self) -> Option<&ValueExpr> {
        match &self.domain {
            PromptDomain::ManaPayment { snow_required, .. } => snow_required.as_deref(),
            _ => None,
        }
    }

    /// Inspect this spec as a dynamic mana payment prompt, if it uses `PromptDomain::ManaPayment`
    /// with a `PlayerSelector::Resolving` chooser.
    #[must_use]
    pub fn as_mana_payment(
        &self,
    ) -> Option<(
        crate::program::ResolvingPlayer,
        &crate::mana::ManaCost,
        &ValueExpr,
        usize,
        usize,
    )> {
        let PlayerSelector::Resolving(payer) = self.chooser else {
            return None;
        };
        let PromptDomain::ManaPayment {
            fixed,
            extra_generic,
            paid_destination,
            declined_destination,
            ..
        } = &self.domain
        else {
            return None;
        };
        Some((
            payer,
            fixed,
            extra_generic.as_ref(),
            *paid_destination,
            *declined_destination,
        ))
    }

    /// Inspect this spec as a dynamic mana payment prompt regardless of chooser selector kind.
    #[must_use]
    pub fn as_mana_payment_with_selector(
        &self,
    ) -> Option<(
        &PlayerSelector,
        &crate::mana::ManaCost,
        &ValueExpr,
        usize,
        usize,
    )> {
        let PromptDomain::ManaPayment {
            fixed,
            extra_generic,
            paid_destination,
            declined_destination,
            ..
        } = &self.domain
        else {
            return None;
        };
        Some((
            &self.chooser,
            fixed,
            extra_generic.as_ref(),
            *paid_destination,
            *declined_destination,
        ))
    }

    /// Mutably borrow the fixed mana cost and jump destinations of a `PromptDomain::ManaPayment` spec.
    #[must_use]
    pub fn as_mana_payment_mut(
        &mut self,
    ) -> Option<(&mut crate::mana::ManaCost, &mut usize, &mut usize)> {
        let PromptDomain::ManaPayment {
            fixed,
            paid_destination,
            declined_destination,
            ..
        } = &mut self.domain
        else {
            return None;
        };
        Some((fixed, paid_destination, declined_destination))
    }

    /// Translate a legacy [`crate::program::SourceZoneFilter`] and actor into an [`ObjectQuery`].
    #[must_use]
    pub fn objects_query_for_source_zone(
        source_zone: crate::program::SourceZoneFilter,
        actor: PlayerSelector,
        filter: crate::program::ObjectFilter,
    ) -> ObjectQuery {
        use crate::program::{AffectedPlayers, ResolvingPlayer, SourceZoneFilter};
        match source_zone {
            SourceZoneFilter::Hand => ObjectQuery::zone(QueryZone::Hand(Box::new(actor)), filter),
            SourceZoneFilter::Graveyard => {
                ObjectQuery::zone(QueryZone::Graveyard(Box::new(actor)), filter)
            }
            SourceZoneFilter::HandOrGraveyard => ObjectQuery::Union(vec![
                ObjectQuery::zone(QueryZone::Hand(Box::new(actor.clone())), filter),
                ObjectQuery::zone(QueryZone::Graveyard(Box::new(actor)), filter),
            ]),
            SourceZoneFilter::Battlefield => {
                ObjectQuery::zone(QueryZone::BattlefieldControlledBy(Box::new(actor)), filter)
            }
            SourceZoneFilter::AnyBattlefield => ObjectQuery::zone(QueryZone::Battlefield, filter),
            SourceZoneFilter::Exile => ObjectQuery::zone(QueryZone::Exile, filter),
            SourceZoneFilter::OpponentGraveyard => ObjectQuery::zone(
                QueryZone::Graveyard(Box::new(PlayerSelector::Group(
                    AffectedPlayers::EachOpponent,
                ))),
                filter,
            ),
            SourceZoneFilter::AnyGraveyard => ObjectQuery::zone(
                QueryZone::Graveyard(Box::new(PlayerSelector::Group(AffectedPlayers::EachPlayer))),
                filter,
            ),
            SourceZoneFilter::YourLibrary => {
                ObjectQuery::zone(QueryZone::Library(Box::new(actor)), filter)
            }
            SourceZoneFilter::OpponentExile => ObjectQuery::zone(
                QueryZone::ExileOwnedBy(Box::new(PlayerSelector::Group(
                    AffectedPlayers::EachOpponent,
                ))),
                filter,
            ),
            SourceZoneFilter::LinkedExile => {
                ObjectQuery::filtered(ObjectQuery::LinkedExile { group: None }, filter)
            }
            SourceZoneFilter::LastMoved => ObjectQuery::filtered(ObjectQuery::LastMoved, filter),
            SourceZoneFilter::TargetPlayerHand => ObjectQuery::zone(
                QueryZone::Hand(Box::new(PlayerSelector::Resolving(
                    ResolvingPlayer::TargetPlayer,
                ))),
                filter,
            ),
            SourceZoneFilter::TargetPlayerGraveyard => ObjectQuery::zone(
                QueryZone::Graveyard(Box::new(PlayerSelector::Resolving(
                    ResolvingPlayer::TargetPlayer,
                ))),
                filter,
            ),
            SourceZoneFilter::OpponentHand => ObjectQuery::zone(
                QueryZone::Hand(Box::new(PlayerSelector::Group(
                    AffectedPlayers::EachOpponent,
                ))),
                filter,
            ),
            SourceZoneFilter::CommandZone => ObjectQuery::zone(QueryZone::Command, filter),
            SourceZoneFilter::OutsideTheGame => {
                ObjectQuery::zone(QueryZone::OutsideTheGame(Box::new(actor)), filter)
            }
        }
    }

    /// Construct a resolution-time object selection prompt over `query`.
    #[must_use]
    pub fn choose_objects(
        chooser: PlayerSelector,
        query: ObjectQuery,
        min: ValueExpr,
        max: ValueExpr,
        distinct_powers: bool,
        max_total_power: Option<ValueExpr>,
        bind_unchosen: Option<BindingId>,
    ) -> Self {
        Self {
            chooser,
            domain: PromptDomain::Objects {
                query,
                min: Box::new(min),
                max: Box::new(max),
                constraint: distinct_powers.then_some(SelectionConstraint::DistinctPowers),
                max_total_power: max_total_power.map(Box::new),
                min_total_power: None,
                hidden: false,
                append_bindings: false,
            },
            category: ChoiceCategory::Generic,
            bind_to: BindingId(0),
            bind_unchosen,
            tag_partition: None,
            auto_resolve_trivial: true,
            option_branches: Vec::new(),
        }
    }

    /// Lower a single- or multi-player object selection (with optional unchosen follow-up bound in
    /// [`Self::unchosen_binding`]) into toolbox instructions.
    // All 8 parameters correspond directly to the orthogonal object-selection specification fields.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn choose_objects_instructions(
        players: crate::program::AffectedPlayers,
        source_zone: crate::program::SourceZoneFilter,
        filter: crate::program::ObjectFilter,
        min: ValueExpr,
        max: ValueExpr,
        distinct_powers: bool,
        max_total_power: Option<ValueExpr>,
        unchosen_followup: Option<crate::program::Instruction>,
    ) -> Vec<crate::program::Instruction> {
        use crate::program::{AffectedPlayers, BodyTarget, ExecutableBody, Instruction};
        let bind_unchosen = unchosen_followup.as_ref().map(|_| Self::unchosen_binding());
        if let AffectedPlayers::One(rp) = players {
            let actor = PlayerSelector::Resolving(rp);
            let query = Self::objects_query_for_source_zone(source_zone, actor.clone(), filter);
            let prompt = Instruction::PromptChoice(Box::new(Self::choose_objects(
                actor,
                query,
                min,
                max,
                distinct_powers,
                max_total_power,
                bind_unchosen,
            )));
            let mut ops = vec![prompt];
            if let Some(followup) = unchosen_followup {
                ops.push(followup);
            }
            ops
        } else {
            let actor = PlayerSelector::Bound(BindingId(2));
            let query = Self::objects_query_for_source_zone(source_zone, actor.clone(), filter);
            let prompt = Instruction::PromptChoice(Box::new(Self::choose_objects(
                actor,
                query,
                min,
                max,
                distinct_powers,
                max_total_power,
                bind_unchosen,
            )));
            let mut body_ops = vec![prompt];
            if let Some(followup) = unchosen_followup {
                body_ops.push(followup);
            }
            vec![Instruction::ForEachPlayerQuery {
                selector: Box::new(PlayerSelector::Group(players)),
                bind_player: BindingId(2),
                body: Box::new(ExecutableBody::new(BodyTarget::None, body_ops)),
            }]
        }
    }

    #[must_use]
    pub fn uses_target(&self) -> bool {
        self.chooser.uses_target()
            || self.domain.uses_target()
            || self.option_branches.iter().any(|branch| {
                branch
                    .instructions
                    .iter()
                    .any(crate::program::Instruction::uses_mode_target)
            })
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        self.chooser.validate_vocabulary(vocabulary)?;
        self.domain.validate_vocabulary(vocabulary)?;
        if !self.option_branches.is_empty() {
            let matches_labels = matches!(
                &self.domain,
                PromptDomain::Options { labels, .. } if labels.len() == self.option_branches.len()
            );
            if !matches_labels
                || self.option_branches.len() < 2
                || self.option_branches.len() > usize::from(u8::MAX)
            {
                return Err(DefinitionError::InvalidInstruction);
            }
        }
        Ok(())
    }
}

/// Constraints are applied to the same face. Resolve mana value when the prompt opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardNameFilter<T = ValueExpr> {
    pub same_cost_as_host: bool,
    pub required: Vec<&'static str>,
    pub alternatives: Vec<&'static str>,
    pub excluded: Vec<&'static str>,
    pub mana_value: Option<T>,
}

impl CardNameFilter {
    #[must_use]
    pub fn types(
        required: &[&'static str],
        alternatives: &[&'static str],
        excluded: &[&'static str],
    ) -> Self {
        Self {
            same_cost_as_host: false,
            required: required.to_vec(),
            alternatives: alternatives.to_vec(),
            excluded: excluded.to_vec(),
            mana_value: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct NameFace {
    name: spellwake_contracts::names::EnglishCardName,
    types: String,
    mana_value: u32,
}

/// Public English face names from a pinned Oracle snapshot. Membership
/// must be independent of deck contents, printings and compiler support.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardNameVocabulary {
    faces: std::sync::Arc<[NameFace]>,
    filter: Option<CardNameFilter<RulesInteger>>,
    all: std::sync::Arc<crate::land::NonlandCardNames>,
    nonlands: std::sync::Arc<crate::land::NonlandCardNames>,
    creatures: std::sync::Arc<crate::land::NonlandCardNames>,
}

impl CardNameVocabulary {
    /// Construct the three sorted public domains once per source release.
    pub fn from_faces<'a>(faces: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        Self::from_priced_faces(faces.into_iter().map(|(name, line)| (name, line, 0)))
    }

    pub fn from_priced_faces<'a>(faces: impl IntoIterator<Item = (&'a str, &'a str, u32)>) -> Self {
        use crate::land::NonlandCardNames;
        use std::{collections::BTreeSet, sync::Arc};
        let mut records = Vec::new();
        let mut all = BTreeSet::new();
        let mut nonlands = BTreeSet::new();
        let mut creatures = BTreeSet::new();
        for (name, line, mana_value) in faces {
            let Ok(name) = spellwake_contracts::names::EnglishCardName::new(name.to_owned()) else {
                continue;
            };
            let types = line.split_once('—').map_or(line, |(left, _)| left);
            if !types.split_whitespace().any(|t| t == "Land") {
                nonlands.insert(name.clone());
            }
            if types.split_whitespace().any(|t| t == "Creature") {
                creatures.insert(name.clone());
            }
            records.push(NameFace {
                name: name.clone(),
                types: types.trim().to_owned(),
                mana_value,
            });
            all.insert(name);
        }
        Self {
            faces: records.into(),
            filter: None,
            all: Arc::new(NonlandCardNames::new(all)),
            nonlands: Arc::new(NonlandCardNames::new(nonlands)),
            creatures: Arc::new(NonlandCardNames::new(creatures)),
        }
    }

    #[must_use]
    pub fn filter(&self) -> Option<&CardNameFilter<RulesInteger>> {
        self.filter.as_ref()
    }

    /// Filter only a pinned public source. Never infer names from a deck.
    pub(crate) fn for_prompt(
        public: &Option<std::sync::Arc<Self>>,
        filter: Option<&CardNameFilter>,
        matches_host_cost: impl Fn(&str) -> bool,
        resolve: impl FnOnce(&ValueExpr) -> Result<RulesInteger, EffectError>,
    ) -> Result<Option<std::sync::Arc<Self>>, EffectError> {
        let Some(filter) = filter else {
            return Ok(public.clone());
        };
        let Some(public) = public else {
            return Err(EffectError::InconsistentProgram);
        };
        let mana_value = filter.mana_value.as_ref().map(resolve).transpose()?;
        let value = mana_value.as_ref().map(|n| n.to_usize());
        let mut filtered = Self::from_priced_faces(public.faces.iter().filter_map(|face| {
            let has = |word: &&str| face.types.split_whitespace().any(|ty| ty == *word);
            (value.is_none_or(|mv| mv == Some(face.mana_value as usize))
                && filter.required.iter().all(has)
                && (filter.alternatives.is_empty() || filter.alternatives.iter().any(has))
                && !filter.excluded.iter().any(has)
                && (!filter.same_cost_as_host || matches_host_cost(face.name.as_str())))
            .then_some((face.name.as_str(), face.types.as_str(), face.mana_value))
        }));
        filtered.filter = Some(CardNameFilter {
            same_cost_as_host: filter.same_cost_as_host,
            required: filter.required.clone(),
            alternatives: filter.alternatives.clone(),
            excluded: filter.excluded.clone(),
            mana_value,
        });
        Ok(Some(std::sync::Arc::new(filtered)))
    }

    #[must_use]
    pub fn names_for_entry(
        &self,
        rule: crate::land::EntryTap,
    ) -> Option<std::sync::Arc<crate::land::NonlandCardNames>> {
        use crate::land::EntryTap;
        match rule {
            EntryTap::ChooseCardName => Some(self.all.clone()),
            EntryTap::ChooseNonlandCardName => Some(self.nonlands.clone()),
            EntryTap::ChooseCreatureCardName => Some(self.creatures.clone()),
            _ => None,
        }
    }

    #[must_use]
    pub fn prompt_names(
        &self,
        nonland_only: bool,
    ) -> &[spellwake_contracts::names::EnglishCardName] {
        if nonland_only {
            self.nonlands.options()
        } else {
            self.all.options()
        }
    }

    #[must_use]
    pub fn permits(&self, name: &str, nonland_only: bool) -> bool {
        self.prompt_names(nonland_only)
            .binary_search_by(|item| item.as_str().cmp(name))
            .is_ok()
    }
}

/// Executor-frozen legal domain issued to the wire for a single [`PromptChoiceFrame`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedPromptDomain {
    Objects {
        candidates: Vec<ObjectId>,
        min: usize,
        max: usize,
        hidden: bool,
    },
    Players {
        candidates: Vec<SeatId>,
        min: u8,
        max: u8,
    },
    Options {
        labels: Vec<String>,
        min: u8,
        max: u8,
        allow_repeat: bool,
    },
    Number {
        min: RulesInteger,
        max: RulesInteger,
    },
    Color {
        allowed: BTreeSet<ManaType>,
    },
    CardType {
        allowed: Vec<CardType>,
    },
    CreatureType {
        allowed: Vec<CreatureTypeId>,
    },
    BasicLandType {
        allowed: Vec<LandType>,
    },
    PlaneswalkerType {
        allowed: Vec<PlaneswalkerSubtype>,
    },
    CardName {
        nonland_only: bool,
        vocabulary: Option<std::sync::Arc<CardNameVocabulary>>,
    },
    Artist,
    ArtistExcluding(String),
    Partition {
        candidates: Vec<ObjectId>,
        pile_count: u8,
        min_per_pile: u8,
    },
    /// Divide `total` units (e.g. damage or counters) as chooser chooses among any number of `candidates`.
    Distribute {
        candidates: Vec<ObjectId>,
        total: u16,
    },
    /// Freeform non-empty text input prompt.
    Text {
        prompt: String,
    },
    /// Choose `min..=max` legal targets (objects, players, or stack entries).
    Targets {
        candidates: Vec<crate::targets::TargetRef>,
        min: usize,
        max: usize,
    },
}

/// Single generic immutable choice frame emitted by the universal toolbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptChoiceFrame {
    pub revision: u64,
    pub entry: StackEntryId,
    pub instruction: usize,
    pub chooser: SeatId,
    pub category: ChoiceCategory,
    pub domain: ResolvedPromptDomain,
}

impl PromptChoiceFrame {
    /// Objects this choice permits the viewer to see in an otherwise concealed zone.
    /// A search does not reveal its candidates, even when the answer itself is public.
    #[must_use]
    pub fn visible_candidates(&self, viewer: SeatId) -> Vec<ObjectId> {
        let chooser = self.chooser == viewer;
        match &self.domain {
            ResolvedPromptDomain::Objects {
                candidates, hidden, ..
            } if chooser || (!*hidden && self.category != ChoiceCategory::Search) => {
                candidates.clone()
            }
            ResolvedPromptDomain::Partition { candidates, .. }
            | ResolvedPromptDomain::Distribute { candidates, .. }
                if chooser =>
            {
                candidates.clone()
            }
            ResolvedPromptDomain::Targets { candidates, .. } if chooser => candidates
                .iter()
                .filter_map(|target| match target {
                    crate::targets::TargetRef::Object(id) => Some(*id),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Authorized seat that must answer this frame.
    #[must_use]
    pub const fn chooser(&self) -> SeatId {
        self.chooser
    }
}

/// Single generic player reply paired with [`PromptChoiceFrame`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptChoiceReply {
    Objects(Vec<ObjectId>),
    Players(Vec<SeatId>),
    Options(Vec<u8>),
    Number(RulesInteger),
    Color(ManaType),
    CardType(CardType),
    CreatureType(CreatureTypeId),
    BasicLandType(LandType),
    PlaneswalkerType(PlaneswalkerSubtype),
    CardName(String),
    Artist(String),
    Partition(Vec<Vec<ObjectId>>),
    Distribution(std::collections::BTreeMap<ObjectId, u16>),
    Text(String),
    Targets(Vec<crate::targets::TargetRef>),
}

/// Immutable history record appended whenever a [`PromptChoiceSpec`] resolves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChoiceRecord {
    pub turn: u64,
    pub chooser: SeatId,
    pub source: Option<ObjectId>,
    pub category: ChoiceCategory,
    pub option_indices: Vec<u8>,
    pub chosen_count: usize,
}

/// Atomically validate `reply` against `frame.domain` before mutating any engine state.
///
/// # Errors
/// Returns [`EffectError::WrongDecisionKind`] when the reply variant does not match the domain,
/// or [`EffectError::InvalidSelectionCount`] / [`EffectError::DuplicateSelection`] / [`EffectError::SelectionOutsideDomain`] when counts, uniqueness, membership, or partition
/// completeness invariants are violated.
pub fn validate_prompt_reply(
    frame: &PromptChoiceFrame,
    reply: &PromptChoiceReply,
) -> Result<(), EffectError> {
    validate_prompt_domain_reply(&frame.domain, reply)
}

/// Validate a [`PromptChoiceReply`] directly against a [`ResolvedPromptDomain`].
pub fn validate_prompt_domain_reply(
    domain: &ResolvedPromptDomain,
    reply: &PromptChoiceReply,
) -> Result<(), EffectError> {
    match (domain, reply) {
        (
            ResolvedPromptDomain::Objects {
                candidates,
                min,
                max,
                ..
            },
            PromptChoiceReply::Objects(chosen),
        ) => {
            if chosen.len() < *min || chosen.len() > *max {
                return Err(EffectError::InvalidSelectionCount);
            }
            let allowed: BTreeSet<ObjectId> = candidates.iter().copied().collect();
            let mut seen = BTreeSet::new();
            for id in chosen {
                if !allowed.contains(id) {
                    return Err(EffectError::SelectionOutsideDomain);
                }
                if !seen.insert(*id) {
                    return Err(EffectError::DuplicateSelection);
                }
            }
            Ok(())
        }
        (
            ResolvedPromptDomain::Players {
                candidates,
                min,
                max,
            },
            PromptChoiceReply::Players(chosen),
        ) => {
            if chosen.len() < usize::from(*min) || chosen.len() > usize::from(*max) {
                return Err(EffectError::InvalidSelectionCount);
            }
            let allowed: BTreeSet<SeatId> = candidates.iter().copied().collect();
            let mut seen = BTreeSet::new();
            for seat in chosen {
                if !allowed.contains(seat) {
                    return Err(EffectError::SelectionOutsideDomain);
                }
                if !seen.insert(*seat) {
                    return Err(EffectError::DuplicateSelection);
                }
            }
            Ok(())
        }
        (
            ResolvedPromptDomain::Options {
                labels,
                min,
                max,
                allow_repeat,
            },
            PromptChoiceReply::Options(chosen),
        ) => {
            if chosen.len() < usize::from(*min) || chosen.len() > usize::from(*max) {
                return Err(EffectError::InvalidSelectionCount);
            }
            let mut seen = BTreeSet::new();
            for &idx in chosen {
                if usize::from(idx) >= labels.len() {
                    return Err(EffectError::SelectionOutsideDomain);
                }
                if !*allow_repeat && !seen.insert(idx) {
                    return Err(EffectError::DuplicateSelection);
                }
            }
            Ok(())
        }
        (ResolvedPromptDomain::Number { min, max }, PromptChoiceReply::Number(val)) => {
            if val < min || val > max {
                return Err(EffectError::SelectionOutsideDomain);
            }
            Ok(())
        }
        (ResolvedPromptDomain::Color { allowed }, PromptChoiceReply::Color(color)) => {
            if !allowed.contains(color) {
                return Err(EffectError::SelectionOutsideDomain);
            }
            Ok(())
        }
        (ResolvedPromptDomain::CardType { allowed }, PromptChoiceReply::CardType(ty)) => {
            if !allowed.contains(ty) {
                return Err(EffectError::SelectionOutsideDomain);
            }
            Ok(())
        }
        (ResolvedPromptDomain::CreatureType { allowed }, PromptChoiceReply::CreatureType(sub)) => {
            if !allowed.contains(sub) {
                return Err(EffectError::SelectionOutsideDomain);
            }
            Ok(())
        }
        (ResolvedPromptDomain::BasicLandType { allowed }, PromptChoiceReply::BasicLandType(lt)) => {
            if !allowed.contains(lt) {
                return Err(EffectError::SelectionOutsideDomain);
            }
            Ok(())
        }
        (
            ResolvedPromptDomain::PlaneswalkerType { allowed },
            PromptChoiceReply::PlaneswalkerType(pw),
        ) => {
            if !allowed.contains(pw) {
                return Err(EffectError::SelectionOutsideDomain);
            }
            Ok(())
        }
        (
            ResolvedPromptDomain::CardName {
                nonland_only,
                vocabulary,
            },
            PromptChoiceReply::CardName(name),
        ) => {
            if name.trim().is_empty()
                || vocabulary
                    .as_ref()
                    .is_some_and(|names| !names.permits(name, *nonland_only))
            {
                return Err(EffectError::SelectionOutsideDomain);
            }
            Ok(())
        }
        (ResolvedPromptDomain::Artist, PromptChoiceReply::Artist(artist)) => {
            if artist.trim().is_empty() {
                return Err(EffectError::SelectionOutsideDomain);
            }
            Ok(())
        }
        (ResolvedPromptDomain::ArtistExcluding(excluded), PromptChoiceReply::Artist(artist)) => {
            let trimmed = artist.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case(excluded.trim()) {
                return Err(EffectError::SelectionOutsideDomain);
            }
            Ok(())
        }
        (
            ResolvedPromptDomain::Partition {
                candidates,
                pile_count,
                min_per_pile,
            },
            PromptChoiceReply::Partition(piles),
        ) => {
            if piles.len() != usize::from(*pile_count) {
                return Err(EffectError::InvalidSelectionCount);
            }
            let expected: BTreeSet<ObjectId> = candidates.iter().copied().collect();
            let mut assigned = BTreeSet::new();
            for pile in piles {
                if pile.len() < usize::from(*min_per_pile) {
                    return Err(EffectError::InvalidSelectionCount);
                }
                for id in pile {
                    if !expected.contains(id) {
                        return Err(EffectError::SelectionOutsideDomain);
                    }
                    if !assigned.insert(*id) {
                        return Err(EffectError::DuplicateSelection);
                    }
                }
            }
            if assigned.len() != expected.len() {
                return Err(EffectError::InvalidSelectionCount);
            }
            Ok(())
        }
        (
            ResolvedPromptDomain::Distribute { candidates, total },
            PromptChoiceReply::Distribution(dist),
        ) => {
            let allowed: BTreeSet<ObjectId> = candidates.iter().copied().collect();
            let mut sum: u32 = 0;
            for (&id, &share) in dist {
                if !allowed.contains(&id) {
                    return Err(EffectError::SelectionOutsideDomain);
                }
                sum = sum.saturating_add(u32::from(share));
            }
            if sum != u32::from(*total) {
                return Err(EffectError::InvalidSelectionCount);
            }
            Ok(())
        }
        (ResolvedPromptDomain::Text { .. }, PromptChoiceReply::Text(text)) => {
            if text.trim().is_empty() {
                return Err(EffectError::SelectionOutsideDomain);
            }
            Ok(())
        }
        (
            ResolvedPromptDomain::Targets {
                candidates,
                min,
                max,
            },
            PromptChoiceReply::Targets(chosen),
        ) => {
            if chosen.len() < *min || chosen.len() > *max {
                return Err(EffectError::InvalidSelectionCount);
            }
            let allowed: BTreeSet<crate::targets::TargetRef> = candidates.iter().copied().collect();
            let mut seen = BTreeSet::new();
            for target in chosen {
                if !allowed.contains(target) {
                    return Err(EffectError::SelectionOutsideDomain);
                }
                if !seen.insert(*target) {
                    return Err(EffectError::DuplicateSelection);
                }
            }
            Ok(())
        }
        _ => Err(EffectError::WrongDecisionKind),
    }
}

#[cfg(test)]
mod filtered_names {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn frozen_name_choices_apply_all_constraints_before_accepting_replies() {
        let public = Some(Arc::new(CardNameVocabulary::from_priced_faces([
            ("Shore", "Legendary Land Creature", 0),
            ("Same", "Legendary Artifact", 2),
            ("Same", "Creature", 2),
            ("Other", "Legendary Creature", 3),
            ("Answer", "Legendary Creature", 2),
            ("Ritual", "Instant", 2),
            ("Tome", "Artifact Sorcery", 2),
        ])));
        let mut filter = CardNameFilter::types(&["Legendary", "Creature"], &[], &[]);
        filter.mana_value = Some(ValueExpr::literal(2));
        let prompt = |value: i64| ResolvedPromptDomain::CardName {
            nonland_only: false,
            vocabulary: CardNameVocabulary::for_prompt(
                &public,
                Some(&filter),
                |_| unreachable!(),
                |_| Ok(value.into()),
            )
            .unwrap(),
        };
        let explicit = prompt(2);
        for (name, legal) in [
            ("Same", false),
            ("Other", false),
            ("Answer", true),
            ("answer", false),
            ("Ritual", false),
        ] {
            assert_eq!(
                validate_prompt_domain_reply(&explicit, &PromptChoiceReply::CardName(name.into()))
                    .is_ok(),
                legal
            );
        }
        validate_prompt_domain_reply(&prompt(0), &PromptChoiceReply::CardName("Shore".into()))
            .unwrap();
        let spells = CardNameFilter::types(&[], &["Instant", "Sorcery"], &["Artifact"]);
        let narrowed = CardNameVocabulary::for_prompt(
            &public,
            Some(&spells),
            |_| unreachable!(),
            |_| panic!("no dynamic price"),
        )
        .unwrap()
        .unwrap();
        assert_eq!(narrowed.prompt_names(false).len(), 1);
        assert!(narrowed.permits("Ritual", false));
        assert!(public.is_some_and(|v| v.permits("Tome", false)));
    }
}
