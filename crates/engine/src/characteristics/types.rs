use super::{
    CastPermissionRule, CharacteristicState, Color, ColorFilter, ColorOperation, SpellCostModifier,
    StaticColorOperand, StaticContinuousAbility, StaticDamageRule, StaticRestriction,
};
use crate::{
    activated::{ActivatedAbility, ActivatedAbilityId},
    land::{BasicLandType, LandType},
    mana::{ManaAbility, ManaAbilityId, ManaAbilityRef},
    object_identity::{CardId, GameObjects, ObjectId, ObjectZone},
    priority::SeatId,
    program::{
        CardType, CreatureTypeSlot, Program, Supertype, TriggeredAbility, TriggeredAbilityId,
    },
    stack_window::StackEntryId,
};
use spellwake_contracts::{
    RulesInteger,
    creature_types::{CreatureTypeId, CreatureTypeVocabulary},
    names::{EnglishCardName, ObjectNames},
};
use std::collections::{BTreeMap, BTreeSet};

/// Exact numeric pair; negative values are never clamped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerToughness {
    pub power: RulesInteger,
    pub toughness: RulesInteger,
}
impl PowerToughness {
    pub fn zero() -> Self {
        Self {
            power: 0.into(),
            toughness: 0.into(),
        }
    }
}
/// Printed, copiable stat syntax, distinct from an evaluated rules integer.
/// Affine stars represent *, 1+*, *+1, 2+* and 7-* without raw expressions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrintedStat {
    Number(RulesInteger),
    Star {
        multiplier: RulesInteger,
        offset: RulesInteger,
    },
    /// Exact half-integer printed stat (e.g. `1.5` = 3 halves, `2.5` = 5 halves, `½` = 1 half).
    /// Stored losslessly as an integer numerator in half-units (`halves / 2`).
    HalfInteger {
        halves: RulesInteger,
    },
    /// Squared star printed stat (`*²`, equal to `star * star`).
    StarSquared,
    /// Infinite printed stat (`∞`).
    Infinity,
    /// Unspecified printed stat determined as the permanent enters or by a special face rule (`?`).
    QuestionMark,
}
impl PrintedStat {
    pub(crate) fn baseline(&self) -> RulesInteger {
        match self {
            Self::Number(value) => value.clone(),
            Self::Star { offset, .. } => offset.clone(),
            Self::HalfInteger { halves } => {
                if halves.is_positive() {
                    halves.nonnegative_half_rounded_down()
                } else {
                    let zero: RulesInteger = 0.into();
                    let neg_half = zero.minus(halves).nonnegative_half_rounded_down();
                    zero.minus(&neg_half)
                }
            }
            Self::StarSquared | Self::QuestionMark => 0.into(),
            Self::Infinity => i64::MAX.into(),
        }
    }
}
impl From<RulesInteger> for PrintedStat {
    fn from(value: RulesInteger) -> Self {
        Self::Number(value)
    }
}
/// One printed box. Star formulas remain copiable when their defining ability
/// is removed or when the calculated value changes (CR 208.2a, 707.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintedPowerToughness {
    pub power: PrintedStat,
    pub toughness: PrintedStat,
}
impl PrintedPowerToughness {
    pub(crate) fn baseline(&self) -> PowerToughness {
        PowerToughness {
            power: self.power.baseline(),
            toughness: self.toughness.baseline(),
        }
    }
}
impl From<PowerToughness> for PrintedPowerToughness {
    fn from(value: PowerToughness) -> Self {
        Self {
            power: PrintedStat::Number(value.power),
            toughness: PrintedStat::Number(value.toughness),
        }
    }
}
/// Physical same-incarnation counts, independent of current Creature membership.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerToughnessCounters {
    pub plus_one: RulesInteger,
    pub minus_one: RulesInteger,
}
impl Default for PowerToughnessCounters {
    fn default() -> Self {
        Self {
            plus_one: 0.into(),
            minus_one: 0.into(),
        }
    }
}
impl PowerToughnessCounters {
    pub(crate) fn valid_placement(&self) -> bool {
        self.plus_one >= 0.into()
            && self.minus_one >= 0.into()
            && (self.plus_one.is_positive() || self.minus_one.is_positive())
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ContinuousEffectId(pub(crate) u64);
impl ContinuousEffectId {
    pub fn sequence(self) -> u64 {
        self.0
    }
}
/// Ordering identity shared by BF objects and resolved effects, not an effect ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct CharacteristicTimestamp(pub(crate) u64);
impl CharacteristicTimestamp {
    pub fn sequence(self) -> u64 {
        self.0
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct StaticAbilityId(pub u64);

/// High-bit flag marking synthetic `StaticAbilityId` values allocated for Layer 6 granted statics.
pub const GRANTED_STATIC_ID_FLAG: u64 = 1u64 << 63;
pub const GRANTED_ZONE_REPLACEMENT_ID_FLAG: u64 = 1u64 << 63;
/// Runtime-bound duration predicates materialized at resolution from trigger/event context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedBoundDuration {
    /// Active while the bound attachment (`attachment`, materialized from trigger subject) remains attached to the affected permanent (e.g. Eriette, the Beguiler).
    WhileAttached { attachment: Option<ObjectId> },
    /// Active while the bound player (`player`, materialized from related/trigger player) remains the monarch (e.g. Garland, Royal Kidnapper).
    WhilePlayerIsMonarch { player: Option<SeatId> },
    /// CR 611.2b: Active until any player casts a spell matching `card_types` (or any spell when empty).
    UntilSpellCast {
        card_types: crate::program::CardTypeMask,
    },
    /// CR 611.2b: Active until end of turn or until any player rolls `value` on a die, whichever comes first.
    UntilEndOfTurnOrDieRoll { value: u8 },
    /// CR 901.14 / CR 611.2b: Active until a player planeswalks.
    UntilAPlayerPlaneswalks,
    /// Active until the next time the affected card is cast (e.g. `Five-Finger Discount`).
    UntilNextCast,
    /// Active while the source permanent (`source`, materialized from ability source) remains attached
    /// to the affected permanent (e.g. `Killer Cosplay`).
    WhileSourceAttached { source: Option<ObjectId> },
    /// Active while the source permanent (`source`, materialized from ability source) remains on
    /// the battlefield and its ransom has not been paid (e.g. `Squidnapper`).
    UntilSourceLeavesOrRansomPaid { source: Option<ObjectId> },
}

/// Last-known characteristics of a permanent controlled by a player immediately before that
/// player lost the game (CR 800.4a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LostPermanentSnapshot {
    pub object: ObjectId,
    pub types: BTreeSet<CardType>,
    pub supertypes: BTreeSet<crate::program::Supertype>,
    pub creature_subtypes: BTreeSet<CreatureTypeId>,
    pub colors: BTreeSet<super::Color>,
    pub is_token: bool,
}

impl LostPermanentSnapshot {
    /// Returns `true` when every predicate in `filter` is evaluated faithfully by
    /// [`Self::matches_filter`] without silently dropping any clause field.
    #[must_use]
    pub fn is_supported_filter(filter: &crate::program::ObjectFilter) -> bool {
        let clause_ok = |clause: &crate::program::ObjectClause| -> bool {
            let subtypes_ok = matches!(
                clause.subtypes,
                crate::program::SubtypeFilter::Any
                    | crate::program::SubtypeFilter::Has(_)
                    | crate::program::SubtypeFilter::Lacks(_)
                    | crate::program::SubtypeFilter::AnyOf(_)
                    | crate::program::SubtypeFilter::NoneOf(_)
            );
            if !subtypes_ok {
                return false;
            }
            let supported = crate::program::ObjectClause {
                any_types: clause.any_types,
                required_types: clause.required_types,
                forbidden_types: clause.forbidden_types,
                required_supertypes: clause.required_supertypes,
                forbidden_supertypes: clause.forbidden_supertypes,
                subtypes: clause.subtypes,
                color: clause.color,
                token: clause.token,
                ..crate::program::ObjectClause::any()
            };
            *clause == supported
        };
        match filter {
            crate::program::ObjectFilter::Clause(c) => clause_ok(c),
            crate::program::ObjectFilter::Either(a, b) => clause_ok(a) && clause_ok(b),
            crate::program::ObjectFilter::AnyOf { clauses, len } => {
                clauses[..usize::from((*len).min(4))].iter().all(clause_ok)
            }
        }
    }

    /// Returns `true` when this LKI snapshot matches the type, supertype, subtype, color,
    /// and token predicates of `filter` (CR 800.4a).
    #[must_use]
    pub fn matches_filter(&self, filter: &crate::program::ObjectFilter) -> bool {
        let matches_clause = |clause: &crate::program::ObjectClause| -> bool {
            let mut present_types = crate::program::CardTypeMask::EMPTY;
            for &ty in &self.types {
                present_types = present_types.with(ty);
            }
            if !clause.required_types.is_empty() && !clause.required_types.matches_all(&self.types)
            {
                return false;
            }
            if !clause.any_types.is_empty() && !present_types.intersects(clause.any_types) {
                return false;
            }
            if !clause.forbidden_types.is_empty()
                && present_types.intersects(clause.forbidden_types)
            {
                return false;
            }
            if !clause.required_supertypes.matches_all(&self.supertypes) {
                return false;
            }
            if !clause.forbidden_supertypes.matches_none(&self.supertypes) {
                return false;
            }
            let subtypes_match = match clause.subtypes {
                crate::program::SubtypeFilter::Any => true,
                crate::program::SubtypeFilter::Has(kind) => self.creature_subtypes.contains(&kind),
                crate::program::SubtypeFilter::Lacks(kind) => {
                    !self.creature_subtypes.contains(&kind)
                }
                crate::program::SubtypeFilter::AnyOf(kinds) => kinds
                    .iter()
                    .any(|kind| self.creature_subtypes.contains(kind)),
                crate::program::SubtypeFilter::NoneOf(kinds) => kinds
                    .iter()
                    .all(|kind| !self.creature_subtypes.contains(kind)),
                _ => false,
            };
            if !subtypes_match {
                return false;
            }
            if !clause.color.matches(&self.colors) {
                return false;
            }
            if let Some(want_token) = clause.token
                && self.is_token != want_token
            {
                return false;
            }
            true
        };
        match filter {
            crate::program::ObjectFilter::Clause(c) => matches_clause(c),
            crate::program::ObjectFilter::Either(a, b) => matches_clause(a) || matches_clause(b),
            crate::program::ObjectFilter::AnyOf { clauses, len } => clauses
                [..usize::from((*len).min(4))]
                .iter()
                .any(matches_clause),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedDuration {
    NoStatedDuration,
    UntilEndOfCombat,
    UntilEndOfTurn,
    /// Authored duration bound to the resolving controller's next turn start.
    UntilControllerNextTurn,
    /// Materialized duration expiring at the start of `player`'s first turn after `created_in_turn`.
    UntilPlayerNextTurn {
        player: SeatId,
        created_in_turn: u64,
    },
    /// Authored duration bound to the resolving controller's next end step start.
    UntilControllerNextEndStep,
    /// Materialized duration expiring at the beginning of `player`'s next end step.
    UntilPlayerNextEndStep {
        player: SeatId,
    },
    /// Authored duration bound to the resolving controller's next upkeep start.
    UntilControllerNextUpkeep,
    /// Materialized duration expiring at the beginning of `player`'s next upkeep.
    UntilPlayerNextUpkeep {
        player: SeatId,
    },
    /// Authored (`player: None`) or materialized duration expiring at the end of `player`'s next upkeep (Halfdane).
    UntilEndOfNextUpkeep {
        player: Option<SeatId>,
        created_in_turn: Option<u64>,
    },
    /// Authored duration bound to the resolving controller's next turn cleanup.
    ThroughControllerNextTurn,
    /// Authored duration bound to the actual source and its current control history.
    WhileControllingAbilitySource,
    /// Retained duration for a specific incarnation that must stay under continuous control.
    WhileSourceControlled {
        source: ObjectId,
        controller: SeatId,
        epoch: crate::object_identity::ControlEpoch,
    },
    /// Authored duration lasting while the source remains on the battlefield (CR 611.2b).
    WhileAbilitySourceOnBattlefield,
    /// Materialized duration lasting while the specific source incarnation stays on the battlefield.
    WhileSourceOnBattlefield {
        source: ObjectId,
    },
    /// Authored duration lasting while the source remains tapped on the battlefield (CR 611.2b).
    WhileAbilitySourceTapped,
    /// Materialized duration lasting while the specific source incarnation stays tapped on the battlefield.
    WhileSourceTapped {
        source: ObjectId,
    },
    /// Authored duration lasting while you control the source and it remains tapped (CR 611.2b).
    WhileControllingTappedAbilitySource,
    /// Materialized duration lasting while the source stays under continuous control and tapped.
    WhileSourceControlledAndTapped {
        source: ObjectId,
        controller: SeatId,
        epoch: crate::object_identity::ControlEpoch,
    },
    /// Active for each affected object (or watched `condition_object`) while on the battlefield
    /// with at least one counter of the given kind (CR 611.2b).
    WhileTargetHasCounter(crate::effects::CounterKind),
    /// Active while `player` (or the bound player when `None` at authoring time) has at least
    /// one counter of `counter` (CR 611.2b / CR 603.7).
    WhilePlayerHasCounter {
        player: Option<SeatId>,
        counter: crate::effects::CounterKind,
    },
    /// Active for each affected object (or watched `condition_object`) while on the battlefield
    /// and enchanted by at least one Aura (CR 611.2b).
    WhileTargetEnchanted,
    /// Active for each affected object (or watched `condition_object`) while on the battlefield
    /// and haunted (CR 702.55 / Kaya, Ghost Haunter).
    WhileTargetHaunted,
    /// Active for each affected object (or watched `condition_object`) while on the battlefield
    /// and tapped (CR 611.2b).
    WhileTargetTapped,
    /// Authored duration lasting while each affected permanent remains under its current
    /// controller's continuous control (materialized per target to `WhileSourceControlled`).
    WhileTargetUnderCurrentControl,
    /// Expire during the given player's first cleanup after the creation turn.
    ThroughNextTurn {
        player: SeatId,
        created_in_turn: u64,
    },
    /// Active while `watched` (or the bound ability source/target object) remains in `zone`.
    WhileObjectInZone {
        zone: crate::program::SourceZoneFilter,
        watched: Option<ObjectId>,
    },
    /// Active while the given world/resolution condition remains true.
    WhileCondition(Box<crate::program::ResolutionCondition>),
    /// Active until the next turn of the player resolved from `PlayerSelector`.
    UntilPlayerSelectorNextTurn(Box<crate::toolbox::PlayerSelector>),
    /// Active through the next turn of the player resolved from `PlayerSelector`.
    DuringPlayerSelectorNextTurn(Box<crate::toolbox::PlayerSelector>),
    /// Active while a runtime-bound attachment or player state remains true.
    WhileBound(ResolvedBoundDuration),
    /// Digital/Mystery Booster `perpetually` duration: persists across zone changes for the rest of the game.
    Perpetually,
    /// Un-set subgame / main-game duration: lasts for the rest of the game (never expires at cleanup).
    RestOfGame,
}
impl ResolvedDuration {
    /// Whether this authored duration requires an ability source permanent to bind against.
    #[must_use]
    pub const fn requires_ability_source(&self) -> bool {
        matches!(
            self,
            Self::WhileControllingAbilitySource
                | Self::WhileAbilitySourceOnBattlefield
                | Self::WhileAbilitySourceTapped
                | Self::WhileControllingTappedAbilitySource
        )
    }

    /// Whether this is a runtime-materialized duration that must not appear in authored programs.
    #[must_use]
    pub const fn is_materialized_source_bound(&self) -> bool {
        matches!(
            self,
            Self::WhileSourceControlled { .. }
                | Self::WhileSourceOnBattlefield { .. }
                | Self::WhileSourceTapped { .. }
                | Self::WhileSourceControlledAndTapped { .. }
        )
    }

    /// Whether this duration tracks a live per-target condition on the affected object
    /// (or watched `condition_object`).
    #[must_use]
    pub const fn is_target_bound(&self) -> bool {
        matches!(
            self,
            Self::WhileTargetHasCounter(_)
                | Self::WhileTargetEnchanted
                | Self::WhileTargetHaunted
                | Self::WhileTargetTapped
                | Self::WhileBound(
                    ResolvedBoundDuration::WhileAttached { .. }
                        | ResolvedBoundDuration::WhileSourceAttached { .. }
                )
        )
    }

    pub(crate) fn expires_at_cleanup(&self, active: SeatId, turn: u64) -> bool {
        match self {
            Self::NoStatedDuration
            | Self::UntilControllerNextTurn
            | Self::UntilPlayerNextTurn { .. }
            | Self::UntilControllerNextEndStep
            | Self::UntilPlayerNextEndStep { .. }
            | Self::UntilControllerNextUpkeep
            | Self::UntilPlayerNextUpkeep { .. }
            | Self::UntilEndOfNextUpkeep { .. }
            | Self::ThroughControllerNextTurn
            | Self::WhileControllingAbilitySource
            | Self::WhileSourceControlled { .. }
            | Self::WhileAbilitySourceOnBattlefield
            | Self::WhileSourceOnBattlefield { .. }
            | Self::WhileAbilitySourceTapped
            | Self::WhileSourceTapped { .. }
            | Self::WhileControllingTappedAbilitySource
            | Self::WhileSourceControlledAndTapped { .. }
            | Self::WhileTargetHasCounter(_)
            | Self::WhilePlayerHasCounter { .. }
            | Self::WhileTargetEnchanted
            | Self::WhileTargetHaunted
            | Self::WhileTargetTapped
            | Self::WhileTargetUnderCurrentControl
            | Self::WhileObjectInZone { .. }
            | Self::WhileCondition(_)
            | Self::UntilPlayerSelectorNextTurn(_)
            | Self::DuringPlayerSelectorNextTurn(_)
            | Self::WhileBound(
                ResolvedBoundDuration::WhileAttached { .. }
                | ResolvedBoundDuration::WhileSourceAttached { .. }
                | ResolvedBoundDuration::UntilSourceLeavesOrRansomPaid { .. }
                | ResolvedBoundDuration::UntilNextCast
                | ResolvedBoundDuration::WhilePlayerIsMonarch { .. }
                | ResolvedBoundDuration::UntilSpellCast { .. }
                | ResolvedBoundDuration::UntilAPlayerPlaneswalks,
            )
            | Self::Perpetually
            | Self::RestOfGame => false,
            Self::UntilEndOfTurn
            | Self::UntilEndOfCombat
            | Self::WhileBound(ResolvedBoundDuration::UntilEndOfTurnOrDieRoll { .. }) => true,
            Self::ThroughNextTurn {
                player,
                created_in_turn,
            } => *player == active && turn > *created_in_turn,
        }
    }

    /// Team-aware cleanup expiration (CR 805.4): in shared-team-turns games, `ThroughNextTurn`
    /// expires at the end of the target player's team's next turn, not only when they are lead seat.
    /// Non-player-specific durations (`UntilEndOfTurn`, `UntilEndOfCombat`) always expire even if
    /// the active player left the game during their own turn (CR 800.4j).
    pub(crate) fn expires_at_cleanup_for_team(&self, active_team: &[SeatId], turn: u64) -> bool {
        match self {
            Self::ThroughNextTurn {
                player,
                created_in_turn,
            } => active_team.contains(player) && turn > *created_in_turn,
            other => {
                other.expires_at_cleanup(active_team.first().copied().unwrap_or(SeatId(0)), turn)
            }
        }
    }

    pub(crate) fn expires_at_end_of_combat(&self) -> bool {
        matches!(self, Self::UntilEndOfCombat)
    }

    pub(crate) fn expires_at_turn_start(&self, active: SeatId, turn: u64) -> bool {
        matches!(
            self,
            Self::UntilPlayerNextTurn {
                player,
                created_in_turn,
            } if *player == active && turn > *created_in_turn
        )
    }

    // Wired by lifecycle_flow.rs step-entry expiry during integration.
    #[allow(dead_code)]
    pub(crate) fn expires_at_end_step_start(&self, active: SeatId) -> bool {
        matches!(self, Self::UntilPlayerNextEndStep { player } if *player == active)
    }

    // Wired by lifecycle_flow.rs step-entry expiry during integration.
    #[allow(dead_code)]
    pub(crate) fn expires_at_upkeep_start(&self, active: SeatId) -> bool {
        matches!(self, Self::UntilPlayerNextUpkeep { player } if *player == active)
    }

    pub(crate) fn expires_at_upkeep_end(&self, active: SeatId, current_turn: u64) -> bool {
        matches!(
            self,
            Self::UntilEndOfNextUpkeep {
                player: Some(player),
                created_in_turn: Some(created),
            } if *player == active && current_turn > *created
        )
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum CharacteristicBucket {
    Copy,
    Control,
    Text,
    Type,
    Color,
    Abilities,
    DefinePT,
    SetPT,
    ModifyPT,
    SwitchPT,
}
impl CharacteristicBucket {
    pub const ALL: [Self; 10] = [
        Self::Copy,
        Self::Control,
        Self::Text,
        Self::Type,
        Self::Color,
        Self::Abilities,
        Self::DefinePT,
        Self::SetPT,
        Self::ModifyPT,
        Self::SwitchPT,
    ];
}
/// A resolution-bound player operand, materialized once rather than reread from
/// a source whose controller may subsequently change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlRecipient {
    ResolvingController,
    TargetOwner,
}
/// One semantic creature-type word in printed text, not a displayed string or a
/// set of subtypes. A chosen value is read once when the effect is created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CreatureTypeWord {
    Literal(CreatureTypeId),
    Chosen(CreatureTypeSlot),
}
/// Layer-3 substitution of a creature-type word wherever it is used as that
/// type in the admitted printed type line and ability definitions (CR 612.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CreatureTypeTextChange {
    pub from: CreatureTypeId,
    pub to: CreatureTypeId,
}
/// Resolution-authored text operands, validated against the body's local scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CreatureTypeTextChangeSpec {
    pub from: CreatureTypeWord,
    pub to: CreatureTypeWord,
}
/// Layer-3 snapshot of a permanent's text box for CR 612.5 text-box exchange effects
/// (e.g. Exchange of Words, Deadpool, Trading Card).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextBoxSnapshot {
    pub printed_text: PrintedText,
    pub keywords: BTreeSet<KeywordAbility>,
    pub toxic_value: Option<RulesInteger>,
    pub abilities: PrintedAbilityRoster,
}

impl TextBoxSnapshot {
    /// Capture the current Layer-3 text box from evaluated characteristics (excluding Layer-6 grants).
    #[must_use]
    pub fn from_characteristics(ch: &ObjectCharacteristics) -> Self {
        Self {
            printed_text: ch.printed_text.as_ref().clone(),
            keywords: ch.printed_text.printed_keywords.clone(),
            toxic_value: ch.printed_text.printed_toxic.clone(),
            abilities: ch.abilities.clone(),
        }
    }

    /// Build a text-box snapshot directly from a prospective entering [`Program`] (CR 614.12),
    /// used when an entering permanent exchanges text boxes via an "as this enters" replacement
    /// effect while still off the battlefield (e.g. Volrath's Shapeshifter entering as Deadpool).
    #[must_use]
    pub fn from_program(
        program: &Program,
        source: ObjectId,
        card: Option<crate::object_identity::CardId>,
    ) -> Self {
        let printed_text = PrintedText::from_program(program);
        let abilities = PrintedAbilityRoster {
            entry_tap: program
                .permanent()
                .and_then(|permanent| permanent.entry_tap),
            attack_requirement: program.attack_requirement,
            additional_attack_requirements: program.additional_attack_requirements.clone(),
            combat_limits: program.combat_limits,
            entry_counter_abilities: !program.entry_counter_abilities.is_empty(),
            face_up: (0..program.face_up_abilities.len()).collect(),
            zone_replacements: program
                .zone_replacements
                .iter()
                .map(|ability| ability.id)
                .collect(),
            cast_abilities_removed: false,
            layer6_all_removed: false,
            source,
            card,
            mana: program.mana.iter().map(|ability| ability.id).collect(),
            activated: program.activated.iter().map(|ability| ability.id).collect(),
            triggered: program.triggered.iter().map(|ability| ability.id).collect(),
            continuous: program
                .continuous
                .as_deref()
                .map(StaticContinuousAbility::id),
            additional_battlefield_abilities: program
                .additional_battlefield_abilities
                .iter()
                .map(StaticContinuousAbility::id)
                .collect(),
        };
        Self {
            printed_text,
            keywords: program.printed_keywords.clone(),
            toxic_value: program.printed_toxic.clone(),
            abilities,
        }
    }
}

/// Layer-3 substitution of a color word, basic land type word, or entire text box (CR 612.2, 612.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WordTextChange {
    Color {
        from: Color,
        to: Color,
    },
    /// Replace all instances of all five color words with `to` (CR 612.2; e.g. Swirl the Mists).
    AllColorsTo(Color),
    BasicLandType {
        from: crate::land::BasicLandType,
        to: crate::land::BasicLandType,
    },
    ReplaceTextBox(Box<TextBoxSnapshot>),
    /// Append another object's text box (printed abilities & keywords) without erasing existing abilities (Unstable: Phoebe, Head of S.N.E.A.K.).
    AddTextBox(Box<TextBoxSnapshot>),
    /// Swap all `+` and `-` signs in P/T modifiers, +/- counters, and loyalty costs (Unhinged: Magical Hacker).
    SwapPlusMinus,
    /// Add or subtract `delta` from numbers/number words in the object's text (Unstable: More or Less, Very Cryptic Command).
    AdjustNumber {
        delta: i8,
    },
}
/// Resolution-authored color or basic-land-type text change bound to `PromptChoice` slots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordTextChangeSpec {
    Color {
        from: crate::toolbox::BindingId,
        to: crate::toolbox::BindingId,
    },
    BasicLandType {
        from: crate::toolbox::BindingId,
        to: crate::toolbox::BindingId,
    },
    /// Swap all `+` and `-` signs in the target spell or permanent's text.
    SwapPlusMinus,
    /// Add or subtract `magnitude` (sign chosen by `delta_binding`) from a number on the target spell or permanent.
    AdjustNumber {
        delta_binding: crate::toolbox::BindingId,
        magnitude: i8,
    },
    /// Add or subtract a fixed `delta` from a number on the target spell or permanent.
    AdjustNumberFixed { delta: i8 },
}
/// Layer 6 removal of the admitted printed ability families (CR 613.1f).
/// This removes abilities, not independent spell/ability entries on the stack.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbilityRemoval {
    /// A one-shot layer-six loss; later grants can restore these keywords.
    Banding,
    BandsWithOther,
    Flying,
    /// Removes static damage-prevention abilities (e.g. Glittering Lion / Glittering Lynx).
    DamagePrevention,
    /// Removes all keyword abilities while keeping non-keyword abilities (e.g. Modular Monstrosity).
    AllKeywords,
    All,
    NonMana,
}
/// A protection quality involving a creature subtype.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SubtypeProtection {
    pub subtype: CreatureTypeId,
    /// Some abilities say "creatures of the chosen type", excluding noncreature kindred sources.
    pub creatures_only: bool,
    /// Match sources without this subtype when protection excludes a subtype.
    pub exclude_subtype: bool,
}
impl SubtypeProtection {
    pub fn matches(self, subtypes: &BTreeSet<CreatureTypeId>, is_creature: bool) -> bool {
        (!self.creatures_only || is_creature)
            && subtypes.contains(&self.subtype) != self.exclude_subtype
    }
}

/// A quality from which a permanent has conditional hexproof (CR 702.11e).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HexproofQuality {
    Color(Color),
    Monocolored,
    Multicolored,
    CardType(CardType),
    Subtype(CreatureTypeId),
    ActivatedOrTriggeredAbility,
    /// Hexproof from each of this permanent's own colors (e.g. Tam, Mindful First-Year).
    EachOfItsColors,
    /// Hexproof from the chosen color (materialized at resolution or read from entry_color).
    ChosenColor,
}

/// Additional orthogonal protection qualities beyond the 5 colors, multicolored, and subtypes (CR 702.16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProtectionFromQuality {
    Colorless,
    Monocolored,
    CardType(CardType),
    Everything,
    Player(crate::priority::SeatId),
    /// Protection from sources with mana value `<= n` (Reaver Titan).
    ManaValueAtMost(u8),
    /// Protection from sources with mana value `>= n` (Mistmeadow Skulk).
    ManaValueAtLeast(u8),
    /// Protection from snow sources (Ronom Hulk).
    Snow,
    /// Protection from legendary creatures (Tsabo Tavoc).
    LegendaryCreatures,
    /// Protection from each of this permanent's controller's opponents (Cliffside Rescuer).
    Opponents,
    /// Protection from creatures controlled by this permanent's controller's opponents (Crypsis).
    OpponentCreatures,
    /// Generalized protection predicate encoded as a compact, non-recursive `Copy + Ord` clause.
    Clause(ProtectionClause),
    /// Protection from permanents with a counter of the given kind on them (e.g. Geyadrone Dihada).
    WithCounter(crate::effects::CounterKind),
    /// Dynamic protection predicate evaluated against entry choices or commander identity (CR 702.16).
    Dynamic(DynamicProtectionQuality),
}

/// Dynamic protection qualities evaluated against runtime entry choices or commander identity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DynamicProtectionQuality {
    /// Protection from each mana value other than the permanent's chosen number (Haktos the Unscarred).
    ManaValueNotChosenNumber,
    /// Protection from each mana value matching the permanent's chosen odd/even parity (Lavabrink Venturer).
    ManaValueChosenParity,
    /// Protection from each color not in the protected permanent's controller's commander color identity (Commander's Plate).
    ColorsNotInCommanderIdentity,
}

/// Compact (~24-byte), non-recursive `Copy + Ord` predicate clause for generalized protection
/// (`ProtectionFromQuality::Clause`), avoiding `ObjectClause <-> KeywordAbility` recursion
/// while keeping `KeywordAbility` tiny and `Copy`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct ProtectionClause {
    pub any_types: crate::program::CardTypeMask,
    pub required_types: crate::program::CardTypeMask,
    pub forbidden_types: crate::program::CardTypeMask,
    pub required_supertypes: crate::program::SupertypeMask,
    pub forbidden_supertypes: crate::program::SupertypeMask,
    pub color: crate::program::ObjectColorFilter,
    pub subtype: Option<crate::program::SingleSubtype>,
    /// Inclusive minimum mana value (`0` when unconstrained).
    pub mana_value_min: u8,
    /// Inclusive maximum mana value (active only when `FLAG_HAS_MV_MAX` is set in `flags`).
    pub mana_value_max: u8,
    /// Exact word count in source's name (active only when `FLAG_WORD_COUNT_IN_NAME` is set).
    pub word_count_in_name: u8,
    /// Packed boolean/tri-state protection predicate flags (`Self::FLAG_*`).
    pub flags: u64,
}

impl ProtectionClause {
    pub const FLAG_HAS_MV_MAX: u64 = 1 << 0;
    pub const FLAG_ODD_MV: u64 = 1 << 1;
    pub const FLAG_EVEN_MV: u64 = 1 << 2;
    pub const FLAG_TAPPED: u64 = 1 << 3;
    pub const FLAG_UNTAPPED: u64 = 1 << 4;
    pub const FLAG_TOKEN: u64 = 1 << 5;
    pub const FLAG_NONTOKEN: u64 = 1 << 6;
    pub const FLAG_COMMANDER: u64 = 1 << 7;
    pub const FLAG_NONCOMMANDER: u64 = 1 << 8;
    pub const FLAG_HISTORIC: u64 = 1 << 9;
    pub const FLAG_MODIFIED: u64 = 1 << 10;
    pub const FLAG_ENCHANTED: u64 = 1 << 11;
    pub const FLAG_EQUIPPED: u64 = 1 << 12;
    pub const FLAG_CONTROLLER_OPPONENT: u64 = 1 << 13;
    pub const FLAG_CONTROLLER_YOU: u64 = 1 << 14;
    pub const FLAG_CONTROLLER_NOT_YOU: u64 = 1 << 15;
    pub const FLAG_IS_ABILITY: u64 = 1 << 16;
    pub const FLAG_IS_SPELL: u64 = 1 << 17;
    pub const FLAG_IS_PERMANENT: u64 = 1 << 18;
    pub const FLAG_COMMANDER_COLOR: u64 = 1 << 19;
    pub const FLAG_CHOSEN_COLOR: u64 = 1 << 20;
    pub const FLAG_CHOSEN_CARD_TYPE: u64 = 1 << 21;
    pub const FLAG_CHOSEN_CREATURE_TYPE: u64 = 1 << 22;
    pub const FLAG_CHOSEN_NAME: u64 = 1 << 23;
    pub const FLAG_CHOSEN_PLAYER: u64 = 1 << 24;
    pub const FLAG_FORBID_SUBTYPE: u64 = 1 << 25;
    pub const FLAG_CAST_THIS_TURN: u64 = 1 << 26;
    pub const FLAG_EACH_OF_ITS_COLORS: u64 = 1 << 27;
    pub const FLAG_COLORS_AMONG_PERMANENTS_YOU_CONTROL: u64 = 1 << 28;
    pub const FLAG_TWO_OR_MORE_CREATURE_TYPES: u64 = 1 << 29;
    pub const FLAG_EXILED_CARD_TYPES: u64 = 1 << 30;
    pub const FLAG_WITH_ANY_COUNTER: u64 = 1 << 31;
    pub const FLAG_RING_BEARER: u64 = 1 << 32;
    pub const FLAG_ENEMY_COLORED_MULTICOLORED: u64 = 1 << 33;
    pub const FLAG_BLACK_BORDERS: u64 = 1 << 34;
    pub const FLAG_WATERMARKS: u64 = 1 << 35;
    pub const FLAG_EVEN_COLLECTOR_NUMBER: u64 = 1 << 36;
    pub const FLAG_ODD_COLLECTOR_NUMBER: u64 = 1 << 37;
    pub const FLAG_DIE_ROLLS: u64 = 1 << 38;
    pub const FLAG_CHOSEN_ARTIST: u64 = 1 << 39;
    pub const FLAG_WORD_COUNT_IN_NAME: u64 = 1 << 40;
    pub const FLAG_WORDY: u64 = 1 << 41;
    pub const FLAG_OPEN_MOUTH_ART: u64 = 1 << 42;
    pub const FLAG_NAMES_STARTING_WITH_STICKER_LETTER: u64 = 1 << 43;
}

/// Implemented static keywords. Unsupported keywords cannot enter this enum as
/// arbitrary text or silently acquire partial behavior.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum KeywordAbility {
    /// CR 702.124h, the unqualified partner ability.
    Partner,
    /// CR 702.124h, commander pairing with a Background enchantment.
    ChooseABackground,
    /// CR 702.124m, commander pairing with a Time Lord Doctor.
    DoctorsCompanion,
    Bargain,
    /// CR 702.51 allows creatures to help pay a spell's cost.
    Convoke,
    /// CR 702.126 allows artifacts to pay generic mana in the total cost.
    Improvise,
    ProtectionFromWhite,
    ProtectionFromBlue,
    ProtectionFromBlack,
    ProtectionFromRed,
    ProtectionFromGreen,
    ProtectionFromMulticolored,
    ProtectionFromSubtype(SubtypeProtection),
    ProtectionFrom(ProtectionFromQuality),
    /// This source's damage cannot be prevented.
    DamageCannotBePrevented,
    Retrace,
    JumpStart,
    Rebound,
    /// CR 702.66 allows cards in the graveyard to pay generic mana.
    Delve,
    /// Bypass the continuous-control restriction for attacking and tap symbols.
    Haste,
    /// Authorizes attacking bands and changes who assigns opposing combat damage.
    Banding,
    BandsWithOther(crate::combat::BandQuality),
    /// Declaring an attack does not tap this creature.
    Vigilance,
    /// Only flying or reach can block this attacker.
    Flying,
    /// Allows blocking a flying attacker.
    Reach,
    /// Prevents the creature from attacking.
    Daybound,
    Nightbound,
    /// Phases out during its controller's untap step (CR 502.1, 702.26a).
    Phasing,
    Defender,
    /// This permanent cannot block (CR 702.147).
    Decayed,
    /// Requires at least two blockers when blocked.
    Menace,
    /// Restricts combat to other creatures with shadow.
    Shadow,
    /// Only a creature with horsemanship can block this attacker.
    Horsemanship,
    /// Only black or artifact creatures can block this attacker.
    Fear,
    /// Only artifacts or creatures sharing a color can block this attacker.
    Intimidate,
    /// A creature with greater power cannot block this attacker.
    Skulk,
    /// A creature with power 2 or less cannot block this attacker.
    Daunt,
    /// Playtest (`Brigid, Who's Seen Some Stuff`): a creature with power 3 or greater cannot block this attacker.
    Nimble,
    /// Unfinity (`Jetpack Janitor`, `Aardwolf's Advantage`): has first strike while blocking or being
    /// blocked by a creature whose name comes after it alphabetically.
    AlphaStrike,
    /// Unstable (`Garbage Elemental`): can't be blocked except by creatures with two or more visible
    /// figures in their art (`PrintingMetadata::art_figure_count >= 2`).
    ArtMenace,
    /// Playtest (`Toddler's Rage`, `Oddric, Lunar Marquis`): excess combat damage assigned by this
    /// blocking creature may be assigned to the attacking creature's controller.
    Tantrum,
    /// Playtest (`Phyrexian Seedling`): damage dealt by this creature also causes its controller to
    /// proliferate that many times before checking for lethal damage.
    Proliferatelink,
    /// Unfinity (`Nearby Planet`): this object has every land type in all zones.
    Rangeling,
    /// Playtest (`Muraganda Eldrazi`): this creature counts as having no abilities.
    Deworded,
    /// Playtest (`Brigid, Who's Seen Some Stuff`): this creature has all printed keyword abilities
    /// of other creatures its controller controls with thoughtweft.
    Thoughtweft,
    /// Unstable (`Blurry Beeble`): can be blocked only if defending player was wearing glasses as it was cast.
    Blurry,
    /// Unglued (`Hurloon Wrangler`): can't be blocked as long as defending player is wearing denim.
    Denimwalk,
    /// Playtest (`Plain Walker`): can't be blocked as long as defending player controls a planeswalker.
    Planeswalkerwalk,
    /// Playtest (`Night of the Flying Merfolk`): Saga enters without a lore counter and gains a lore
    /// counter at the beginning of its controller's end step instead of precombat main phase.
    BedtimeStory,
    /// Playtest (`Bear with Set's Mechanic`): during its controller's turn, there is an additional
    /// combat phase after the first, and only creatures with aggressive may attack during it.
    Aggressive,
    /// Prevent all damage that would be dealt to this creature while it is attacking.
    Hope,
    /// Damage dealt by this source also causes its controller to create that many 1/1 green Squirrel creature tokens.
    Squirrellink,
    /// Damage dealt by Knights controlled by this permanent's controller also causes that player to gain that much life.
    Knightlifelink,
    /// Landwalk for the Plains subtype.
    Plainswalk,
    /// Landwalk for the Island subtype.
    Islandwalk,
    /// Landwalk for the Swamp subtype.
    Swampwalk,
    /// Landwalk for the Mountain subtype.
    Mountainwalk,
    /// Landwalk for the Forest subtype.
    Forestwalk,
    /// Landwalk for the Desert subtype.
    Desertwalk,
    /// Landwalk for nonbasic lands.
    NonbasicLandwalk,
    /// Landwalk for legendary lands.
    LegendaryLandwalk,
    /// Landwalk for a snow land.
    SnowLandwalk,
    /// Landwalk for a snow Plains (Old Fogey: snow-covered plainswalk).
    SnowPlainswalk,
    /// Landwalk for a snow Forest.
    SnowForestwalk,
    /// Landwalk for a snow Swamp.
    SnowSwampwalk,
    /// Landwalk for an artifact land.
    ArtifactLandwalk,
    /// Allows excess combat damage to be assigned to the defender.
    Trample,
    /// CR 702.19c: Allows excess combat damage dealt to an attacked planeswalker to be assigned to its controller.
    TrampleOverPlaneswalkers,
    /// A positive amount of damage from this source counts as lethal to a creature.
    Deathtouch,
    /// Unstable (`Over My Dead Bodies`): if a source with undeathtouch would deal damage to a
    /// creature card, exile that creature card instead.
    Undeathtouch,
    /// Damage dealt by this source causes its controller or owner to gain that much life.
    Lifelink,
    /// Prevents destruction of this permanent.
    Indestructible,
    /// Deals damage to creatures in the form of -1/-1 counters.
    Wither,
    /// Deals damage as poison to players and as -1/-1 counters to creatures.
    Infect,
    /// Participates in the first combat damage step.
    FirstStrike,
    /// Participates in both first-strike and regular combat damage steps.
    DoubleStrike,
    /// Participates in the last-strike combat damage step (Unstable).
    LastStrike,
    /// Participates in first-strike, regular, and last-strike combat damage steps (Unstable).
    TripleStrike,
    /// Prevents any player from targeting the permanent.
    Shroud,
    /// Prevents opponents from targeting the permanent.
    Hexproof,
    /// CR 702.11e: prevents opponents' spells/abilities with the matching quality from targeting this permanent.
    HexproofFrom(HexproofQuality),
    /// CR 702.89: if enchanted permanent would be destroyed, instead remove all damage from it and destroy this Aura.
    UmbraArmor,
    /// Allows this spell to be cast whenever its controller could cast an instant.
    Flash,
    /// Restricts casting and nonmana activations while this spell is on the stack.
    SplitSecond,
    /// Defines every creature type in all zones.
    Changeling,
    /// Defines the object as colorless in all zones.
    Devoid,
    /// CR 702.179. A state-based action starts the controller at speed one.
    StartYourEngines,
    /// CR 702.34: granted flashback with flashback cost equal to the card's mana cost.
    FlashbackEqualToManaCost,
    /// CR 702.138: granted escape with escape cost equal to the card's mana cost plus exiling
    /// `exile` other cards from the controller's graveyard (e.g. Underworld Breach, The Master of Keys).
    EscapeEqualToManaCost {
        exile: u8,
    },
    /// CR 702.181: granted harmonize with harmonize cost equal to the card's mana cost (e.g. Songcrafter Mage).
    HarmonizeEqualToManaCost,
    /// Granted beam me up with beam me up cost equal to the spell's mana cost (e.g. Scotty, Miracle Worker).
    /// Applies only to instant and sorcery spells; requires bouncing a creature you control that can be beamed up,
    /// and exiles the spell if it would be put into a graveyard.
    BeamMeUpEqualToManaCost,
    /// CR 702.143: granted foretell with foretell cost equal to the card's mana cost reduced by
    /// `generic_discount` generic mana (e.g. Dream Devourer).
    ForetellReduced {
        generic_discount: u8,
    },
    /// CR 702.25: Flanking.
    Flanking,
    /// CR 702.115: Ingest.
    Ingest,
    /// Unfinity (`Blue Ribbon`): Best in show (whenever another creature becomes the target of a
    /// spell or ability you control, you may copy that spell or ability targeting this creature).
    BestInShow,
    /// Unstable: Augment keyword (combinable onto a Host creature).
    Augment,
    /// Playtest (`Throat Wolf`): deals combat damage to creatures before creatures with first strike.
    FirstestStrike,
    /// Unstable (`Slaying Mantis`): players can't move permanents while this spell is on the stack.
    JustASecond,
    /// Playtest (`Seasoned Weaponsmith`): can be attacked directly; if attacked, can't block others.
    Tasty,
    /// Unhinged (`Rocket-Powered Turbo Slug`): may attack from hand the turn before you cast it.
    SuperHaste,
    /// Playtest (`Interplanar Brushwagg`): enters onto the interplanar battlefield.
    Interplanar,
    /// Playtest (`Defender of the Queue`): locks creatures in left-to-right order.
    Positioning,
    /// Playtest (`Champion of the Hareish`): writes creature types onto your buddy list.
    BuddyList,
    /// Playtest (`Memory Bank`): exile until end of match; castable in another game this match.
    Bank,
    /// Unfinity (`Space Beleren`): divides the battlefield into alpha, beta, and gamma sectors.
    SpaceSculptor,
    /// Playtest (`Weaponized Scrap`): enters covering another artifact you control, with haste.
    Upgrade,
    /// Playtest (`Blood Poet`): activates spark abilities by spending or gaining spark counters.
    Spark,
    /// Playtest (`Loopy Lobster`): advances through 4 stages whenever it becomes tapped.
    FourFaced,
    /// Playtest (`Built Bear`): deckbuilding-configured ability choices.
    Legacy,
    /// Playtest (`Vuzzle Spaceship`): enters with N +1/+1 counters, removes counters instead of damage.
    Spaceship(u8),
    /// Playtest (`Panglacial Shinobi`): ninjutsu activated while searching your library.
    LibraryNinjutsu,
    /// Playtest (`Arcanum Things`): exchange this Equipment with an Equipment card in your hand.
    EquipmentSwap,
    /// Playtest (`Immersturm Battlefield`): host target creature at this Realm.
    Host,
    /// Playtest (`Pyromancy 101`): exile taught to a creature you control to copy/cast for teach cost.
    Teach,
    /// Playtest (`Boltfire`): cast from exile for flashforward cost, then put on bottom of library.
    Flashforward,
    /// Playtest (`Biting Remark`): reveal and cast while scrying for scrycast cost.
    Scrycast,
    /// Playtest (`Sunimret`): cast from bottom of library when beginning to search it.
    ReverseMiracle,
    /// Playtest (`Spellmorph Raise Dead`): cast face down as a 2/2, cast any time for spellmorph cost.
    Spellmorph,
    /// Playtest (`Cleaver Blow`): pay multicleave cost any number of times to remove bracketed clauses.
    Multicleave,
    /// CR 702.105: Dethrone.
    Dethrone,
    /// CR 702.116: Myriad.
    Myriad,
    /// CR 702.125: Undaunted.
    Undaunted,
    /// CR 702.44: Sunburst.
    Sunburst,
    /// CR 702.54: Bloodthirst N.
    Bloodthirst(u8),
    /// CR 702.43: Modular N.
    Modular(u8),
    /// CR 702.23: Rampage N.
    Rampage(u8),
    /// CR 702.82: Devour N (when granted dynamically to a creature spell, e.g. Jund).
    Devour(u8),
    /// Wildcard matcher/grant for any protection keyword ability.
    AnyProtection,
    /// Wildcard matcher/grant for any landwalk keyword ability.
    AnyLandwalk,
}

impl KeywordAbility {
    /// Returns true if this keyword is any concrete protection ability (CR 702.16).
    #[must_use]
    pub const fn is_protection(self) -> bool {
        matches!(
            self,
            Self::ProtectionFromWhite
                | Self::ProtectionFromBlue
                | Self::ProtectionFromBlack
                | Self::ProtectionFromRed
                | Self::ProtectionFromGreen
                | Self::ProtectionFromMulticolored
                | Self::ProtectionFromSubtype(_)
                | Self::ProtectionFrom(_)
        )
    }

    /// Returns true if this keyword is any concrete landwalk ability (CR 702.14).
    #[must_use]
    pub const fn is_landwalk(self) -> bool {
        matches!(
            self,
            Self::Plainswalk
                | Self::Islandwalk
                | Self::Swampwalk
                | Self::Mountainwalk
                | Self::Forestwalk
                | Self::Desertwalk
                | Self::NonbasicLandwalk
                | Self::LegendaryLandwalk
                | Self::SnowLandwalk
                | Self::SnowPlainswalk
                | Self::SnowForestwalk
                | Self::SnowSwampwalk
                | Self::ArtifactLandwalk
        )
    }
}
/// Scope of activated abilities suppressed on a permanent by a layer-6 ability effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActivationSuppression {
    /// Permanent's activated abilities cannot be activated (including mana abilities).
    All,
    /// Permanent's activated abilities cannot be activated unless they're mana abilities.
    NonMana,
}
/// One layer-6 component: remove first, then grant the specified keywords. Both
/// operations share this effect's timestamp, duration and affected set.
/// Parameterized keyword family for batch removal or copying in Layer 6.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum KeywordFamily {
    Protection,
    Landwalk,
    Ward,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AbilityChange {
    /// Optional removal of the admitted ability families, including keywords.
    pub removal: Option<AbilityRemoval>,
    /// Redundant instances of these keywords do not stack (CR 702.10d/702.20c).
    pub granted_keywords: BTreeSet<KeywordAbility>,
    /// Lose these keywords in Layer 6 timestamp order without suppressing later grants (CR 613.7).
    pub removed_keywords: BTreeSet<KeywordAbility>,
    /// Lose these keywords and suppress later grants while this effect lasts.
    pub suppressed_keywords: BTreeSet<KeywordAbility>,
    /// Suppress activating abilities of this permanent while this effect lasts.
    pub suppressed_activations: Option<ActivationSuppression>,
    /// This permanent doesn't untap during its controller's untap step while this effect lasts.
    pub doesnt_untap: bool,
    /// This permanent can't phase out while this effect lasts (e.g. Spatial Binding, Ertai's Familiar).
    pub cant_phase_out: bool,
    /// This permanent can't be sacrificed while this effect lasts (e.g. Slicer, Hired Muscle).
    pub cannot_be_sacrificed: bool,
    /// This permanent can't become tapped unless it's being declared as an attacker (e.g. Ood Sphere).
    pub cant_become_tapped_except_attacking: bool,
    /// This permanent can't leave the battlefield while this effect lasts (e.g. Xenagos Ascended).
    pub cant_leave_battlefield: bool,
    /// This permanent can't die (indestructible, can't be sacrificed, doesn't go to graveyard for 0 toughness; e.g. Everlasting Lich).
    pub cant_die: bool,
    /// This permanent can't be chosen (e.g. Glimpse, the Unthinkable).
    pub cant_be_chosen: bool,
    /// Separate instances of the triggered ability, each with its own stack entry.
    pub granted_exalted: u16,
    /// Grants the static ability that this creature cannot be blocked.
    pub grants_unblockable: bool,
    /// Triggered abilities granted by the same layer-six effect as the keywords.
    pub granted_triggers: Vec<crate::program::TriggeredAbility>,
    /// Total value of toxic instances granted by this effect, if any.
    pub granted_toxic: Option<RulesInteger>,
    /// Ordered, independently triggering keyword instances granted by this effect.
    pub granted_combat_keywords: Vec<crate::program::CombatTriggerKeyword>,
    /// Lose these parameterized or non-static keyword tags in Layer 6 timestamp order.
    pub removed_keyword_tags: BTreeSet<crate::program::KeywordTag>,
    /// Lose all protection abilities in Layer 6 timestamp order.
    pub remove_all_protection: bool,
    /// Lose all ward abilities in Layer 6 timestamp order.
    pub remove_all_ward: bool,
    /// Lose all landwalk abilities in Layer 6 timestamp order.
    pub remove_all_landwalk: bool,
    /// Lose all abilities belonging to these parameterized keyword families in Layer 6 timestamp order.
    pub remove_families: BTreeSet<KeywordFamily>,
    /// Copy abilities belonging to these parameterized keyword families in keyword-soup / share effects.
    pub copy_families: BTreeSet<KeywordFamily>,
    /// Grants "No more than N creatures can attack this permanent each combat."
    pub grant_max_attackers_at_self: Option<u8>,
    /// Grants "No more than N creatures can attack this permanent's controller each combat."
    pub grant_max_attackers_at_controller: Option<u8>,
    /// Affected creatures are statically goaded by the controller of the source (Baeloth, Bloodthirsty Blade, Mocking Doppelganger).
    pub grants_goaded: bool,
    /// Grants an attachment kind (e.g. `AttachmentKind::Aura(restriction)` for "becomes an Aura with enchant ...").
    pub granted_attachment: Option<crate::attachment::AttachmentKind>,
    /// Grants a dynamically resolved basic landwalk keyword (Traveler's Cloak, Giant Slug, Illusionary Presence, Excavator).
    pub grant_chosen_landwalk: Option<ChosenLandwalkSource>,
}

/// Source for a dynamically resolved basic landwalk keyword in [`AbilityChange::grant_chosen_landwalk`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChosenLandwalkSource {
    /// Basic land type chosen via `EntryTap::ChooseBasicLandType` as the source entered (Traveler's Cloak).
    SourceEntryBasicLandType,
    /// Basic land type chosen via `PromptChoice(BasicLandType)` earlier in resolution (Giant Slug, Illusionary Presence).
    ResolutionChosenBasicLandType,
    /// Basic land subtypes of the permanent sacrificed to pay this ability's cost (Excavator).
    SacrificedLandTypes,
}

impl ChosenLandwalkSource {
    /// Map a [`crate::land::BasicLandType`] to its corresponding basic landwalk keyword.
    #[must_use]
    pub const fn keyword_for_basic(lt: crate::land::BasicLandType) -> KeywordAbility {
        match lt {
            crate::land::BasicLandType::Plains => KeywordAbility::Plainswalk,
            crate::land::BasicLandType::Island => KeywordAbility::Islandwalk,
            crate::land::BasicLandType::Swamp => KeywordAbility::Swampwalk,
            crate::land::BasicLandType::Mountain => KeywordAbility::Mountainwalk,
            crate::land::BasicLandType::Forest => KeywordAbility::Forestwalk,
        }
    }

    /// Map a [`crate::land::LandType`] to its corresponding basic landwalk keyword, if basic.
    #[must_use]
    pub const fn keyword_for_land(lt: crate::land::LandType) -> Option<KeywordAbility> {
        match lt {
            crate::land::LandType::Plains => Some(KeywordAbility::Plainswalk),
            crate::land::LandType::Island => Some(KeywordAbility::Islandwalk),
            crate::land::LandType::Swamp => Some(KeywordAbility::Swampwalk),
            crate::land::LandType::Mountain => Some(KeywordAbility::Mountainwalk),
            crate::land::LandType::Forest => Some(KeywordAbility::Forestwalk),
            _ => None,
        }
    }
}
impl AbilityChange {
    pub(super) fn validate_grants(&self) -> Result<(), CharacteristicDefinitionError> {
        if self
            .granted_toxic
            .as_ref()
            .is_none_or(|amount| amount >= &0.into())
            && self
                .granted_combat_keywords
                .iter()
                .all(crate::program::CombatTriggerKeyword::valid)
        {
            Ok(())
        } else {
            Err(CharacteristicDefinitionError::InvalidKeywordGrant)
        }
    }

    /// Construct removal with no subsequent keyword grant.
    pub fn remove(removal: AbilityRemoval) -> Self {
        Self {
            removal: Some(removal),
            ..Self::default()
        }
    }
    /// Construct a keyword grant with no removal.
    pub fn grant_keywords(keywords: impl IntoIterator<Item = KeywordAbility>) -> Self {
        Self {
            granted_keywords: keywords.into_iter().collect(),
            ..Self::default()
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeOperation<T = CardType> {
    Keep,
    Add(BTreeSet<T>),
    Remove(BTreeSet<T>),
    Set(BTreeSet<T>),
}
/// Add/Set accept the authored operand language of their owning part. Removal
/// always names literal members of the owning subtype family.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubtypeOperation<T, Member = CreatureTypeId> {
    Keep,
    Add(T),
    Remove(BTreeSet<Member>),
    Set(T),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeChange {
    pub land_subtypes: SubtypeOperation<BTreeSet<LandType>, LandType>,
    pub supertypes: TypeOperation<Supertype>,
    pub types: TypeOperation,
    pub subtypes: SubtypeOperation<BTreeSet<CreatureTypeId>>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstructionSubtypeOperand {
    Literal(BTreeSet<CreatureTypeId>),
    Chosen(CreatureTypeSlot),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TypeChangeSpec {
    pub land_subtypes: SubtypeOperation<BTreeSet<LandType>, LandType>,
    pub supertypes: TypeOperation<Supertype>,
    pub types: TypeOperation,
    pub subtypes: SubtypeOperation<InstructionSubtypeOperand>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticSubtypeOperand {
    SourceEntryCreatureType,
    ImprintedCreatureTypes {
        keep: BTreeSet<CreatureTypeId>,
    },
    Literal(BTreeSet<CreatureTypeId>),
    SourceCurrentSubtypes,
    /// CR 205.3m: every creature type in the game vocabulary (e.g., Runed Stalactite, Maskwood Nexus).
    AllCreatureTypes,
}
/// A land operand regenerated from the current scratch world in layer 4.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticLandSubtypeOperand {
    Literal(BTreeSet<LandType>),
    SourceCurrentLandSubtypes,
    /// Basic land type chosen via [`crate::land::EntryTap::ChooseBasicLandType`] as the source entered.
    SourceEntryBasicLandType,
    /// Second basic land type chosen via [`crate::land::EntryTap::ChooseOptions`] with
    /// [`crate::land::BASIC_LAND_TYPE_PAIR_LABELS`] as the source entered (e.g. Illusionary Terrain).
    SourceEntrySecondBasicLandType,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaticTypeChange {
    pub land_subtypes: SubtypeOperation<StaticLandSubtypeOperand, LandType>,
    pub supertypes: TypeOperation<Supertype>,
    pub types: TypeOperation,
    pub subtypes: SubtypeOperation<StaticSubtypeOperand>,
}
/// One layer-3 name operation. Set may make an object nameless; Add retains
/// existing names. Neither operation changes the copiable definition (CR 612.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameOperation<T> {
    Set(T),
    Add(T),
}
/// A live name operand evaluated within the exact dependency probe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticNameOperand {
    Literal(ObjectNames),
    SourceCurrentNames,
    /// The card name last chosen for the ability source (CR 201.4 / 614.1c, e.g., Psychic Paper).
    SourceChosenCardName,
    /// All names of nonlegendary creature cards in the game (CR 201.3, e.g., Spy Kit).
    AllNonlegendaryCreatureNames,
}
/// Typed name predicates, never creature-type words or source-self references.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum NameFilter {
    #[default]
    Any,
    Named(EnglishCardName),
    SharesWithSource,
    /// The candidate must be named and disjoint from the source (CR 201.2c).
    DifferentFromSource,
    /// The candidate must have the card name chosen for the ability source.
    MatchesSourceChosenName,
    /// The candidate's name must be alliterative (2+ capitalized words starting with the same letter).
    Alliterative,
    /// Exact word count (`exact == true`) or minimum word count (`exact == false`) in the object's name.
    WordCount {
        count: u8,
        exact: bool,
    },
}
/// Evasion keyword family ignored during blocker legality checks (CR 509.1b).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BlockingKeywordIgnore {
    /// `None` ignores all landwalk abilities; `Some(lt)` ignores landwalk for that basic land type.
    Landwalk(Option<BasicLandType>),
    Shadow,
    Flying,
    Horsemanship,
    Fear,
    Intimidate,
}
/// A restriction on which creatures may block an attacker; this is not an ability grant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockingRestriction {
    CannotAttackOrBlock,
    CannotAttack,
    CannotBlock,
    AtMostOneBlocker,
    CanBlockOnlyFlying,
    CannotBlockSubtype(CreatureTypeId),
    CannotBeBlockedByFlying,
    OnlyBlockedByFlyingOrReach,
    /// Attacker can't be blocked except by creatures with flying and creatures in the snapshotted
    /// set of labeled-pile objects (e.g. Raging River).
    OnlyBlockedByFlyingOrObjects(BTreeSet<ObjectId>),
    CannotBeBlockedBySubtype(CreatureTypeId),
    CannotBeBlockedByPowerAtMost(u16),
    CannotBeBlockedByPowerAtLeast(u16),
    CannotBeBlockedByColor(Color),
    OnlyBlockedByColor(Color),
    OnlyBlockedByColorOrArtifact(Color),
    CannotBeBlockedByTokens,
    OnlyBlockedByArtifact,
    CannotBeBlockedByNonArtifact,
    /// Authored static restriction anchored to the source that grants it.
    BlockerPowerAtLeastSource,
    /// The exact source incarnation bound when a static ability applies.
    BlockerPowerAtLeastPowerOf(ObjectId),
    /// Each active instance adds one to this object's blocking capacity.
    AdditionalBlock,
    RequiresSoulbondPartner,
    CannotBeBlocked,
    OnlyBlockedBySubtype(CreatureTypeId),
    CannotBeBlockedByToughnessAtLeast(u16),
    /// Attacker can't be blocked except by at least this many creatures (CR 509.1b).
    AtLeastBlockers(u8),
    AllDefendingCreaturesMustBlock,
    /// At least one eligible blocker must block this attacker when possible.
    MustBeBlocked,
    CannotBeBlockedIfPowerOrToughnessAtMostOne,
    /// Blocker cannot block attackers matching this filter (CR 509.1b).
    /// When `anchor` is `Some(seat)`, controller-relative predicates (`You`/`Opponent`)
    /// on the filter evaluate relative to `seat` (the effect controller, CR 109.5)
    /// rather than the blocker's controller.
    CannotBlockMatching(crate::program::ObjectFilter, Option<SeatId>),
    /// Attacker cannot be blocked by creatures matching this filter (CR 509.1b).
    CannotBeBlockedByMatching(crate::program::ObjectFilter),
    /// Attacker can be blocked only by creatures matching this filter (CR 509.1b).
    OnlyBlockedByMatching(crate::program::ObjectFilter),
    /// Creature cannot attack unless at least one other creature attacks alongside it (CR 508.1d).
    CannotAttackAlone,
    /// Creature cannot block unless at least one other creature blocks alongside it (CR 509.1b).
    CannotBlockAlone,
    /// Creature can only attack alone (CR 508.1d).
    CanOnlyAttackAlone,
    /// Creature can only block alone (CR 509.1b).
    CanOnlyBlockAlone,
    /// Creature assigns combat damage equal to its toughness rather than its power (CR 510.1a).
    AssignDamageByToughness,
    /// Creature assigns combat damage equal to its mana value rather than its power (Narod, the Beige Flower).
    AssignDamageByManaValue,
    /// Controller may assign this blocked attacker's combat damage as though it weren't blocked.
    AssignDamageAsThoughUnblocked,
    /// Creature can block any number of creatures (CR 509.1b).
    CanBlockAnyNumber,
    /// Creature can attack as though it didn't have defender (CR 702.3b).
    CanAttackAsThoughNoDefender,
    /// Creature can attack as though it had haste without actually gaining the Haste keyword
    /// (CR 113.1 / 702.10b, e.g. Chaos Lord).
    CanAttackAsThoughHaste,
    /// Attacking doesn't cause this creature to tap without granting the Vigilance keyword
    /// (CR 508.1f / 702.20a, e.g. Johan, Serra's Blessing non-keyword effects).
    AttackingDoesntTap,
    /// Creature must block each combat if able (CR 509.1c).
    MustBlockEachCombatIfAble,
    /// Creature must attack each combat if able (CR 508.1d).
    MustAttackEachCombatIfAble,
    /// Authored restriction: affected blocker cannot block the ability source.
    CannotBlockSource,
    /// Resolved restriction: affected blocker cannot block this exact attacking object.
    CannotBlockObject(ObjectId),
    /// Attacker cannot attack a defending player unless that player controls a matching permanent.
    CannotAttackUnlessDefenderControls(crate::program::ObjectFilter),
    /// Authored restriction: affected blocker must block the ability source if able (CR 509.1c).
    MustBlockSource,
    /// Resolved restriction: affected blocker must block this exact attacking object if able.
    MustBlockObject(ObjectId),
    /// Authored restriction: affected attacker cannot be blocked by the ability source.
    CannotBeBlockedBySource,
    /// Resolved restriction: affected attacker cannot be blocked by this exact blocking object.
    CannotBeBlockedByObject(ObjectId),
    /// Blocker can block only attackers matching this filter (CR 509.1b).
    CanBlockOnlyMatching(crate::program::ObjectFilter),
    /// Authored restriction: affected creature cannot attack the source controller or their planeswalkers.
    CannotAttackSourceController,
    /// Resolved restriction: affected creature cannot attack this player or their planeswalkers.
    CannotAttackPlayer(SeatId),
    /// Attacker cannot be blocked by creatures with greater power (CR 701.52c Ring-bearer level 1).
    CannotBeBlockedByGreaterPower,
    /// Unfinity (`Space Beleren`): can be blocked only by creatures assigned to the same
    /// Space Sculptor sector (`SPACE_SECTOR_PARTITION_ID`).
    BlockedOnlyBySameSector,
    /// Defending creatures matching `filter` able to block this attacker must do so:
    /// all of them when `all` is true, or at least one of them when `all` is false (CR 509.1c).
    MustBeBlockedByMatching {
        filter: crate::program::ObjectFilter,
        all: bool,
    },
    /// Blocker cannot block more than `n` creatures each combat (CR 509.1b).
    CannotBlockMoreThan(u8),
    /// Attacker cannot be blocked by more than `n` creatures (CR 509.1b).
    CannotBeBlockedByMoreThan(u8),
    /// Creature assigns no combat damage (CR 510.1a).
    AssignNoCombatDamage,
    /// Permanent cannot be regenerated (CR 701.19c).
    CannotBeRegenerated,
    /// Blocker must block each attacking creature this turn if able (CR 509.1c, Blaze of Glory).
    MustBlockAllAttackers,
    /// Compositional attack restriction: cannot attack owner, during extra turns, or a player already attacked this turn.
    CannotAttackRestricted {
        owner: bool,
        during_extra_turns: bool,
        already_attacked_this_turn: bool,
    },
    /// Creatures can't attack a defending player unless that player cast a spell or put a
    /// permanent (or nontoken permanent when `nontoken_only`) onto the battlefield during
    /// their own last turn (Arboria).
    CannotAttackUnlessDefenderActiveOwnLastTurn {
        nontoken_only: bool,
    },
    /// Attacker must be blocked by two or more creatures if able (CR 509.1c).
    MustBeBlockedByTwoOrMore,
    /// Creature cannot be tapped to pay a Vehicle's crew cost.
    CannotCrewVehicles,
    /// Blocker can block attackers with this keyword as though they did not have it (Street Savvy, Aetherflame Wall).
    CanBlockIgnoringKeyword(BlockingKeywordIgnore),
    /// Attacker can be blocked as though it did not have this keyword (Quagmire, Undertow, Great Wall, Staff of the Ages).
    BeBlockedIgnoringKeyword(BlockingKeywordIgnore),
}
/// Exemption from protection / cant-be-enchanted SBA removal for already-attached Auras/Equipment
/// (CR 702.16n; e.g. Spectra Ward, Guardian Beast, Benevolent Blessing).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct RetainedAttachmentRule {
    /// Whether already-attached Equipment are also retained (in addition to Auras).
    pub include_equipment: bool,
    /// When `Some(seat)`, only attachments controlled by `seat` are retained.
    pub controller: Option<SeatId>,
    /// Whether protection SBA removal is exempted (Spectra Ward, Benevolent Blessing).
    pub exempt_protection: bool,
    /// Whether `cannot_be_enchanted` SBA removal is exempted (Guardian Beast).
    pub exempt_cant_be_enchanted: bool,
}

// Embeds `Copy` `BlockingRestriction` inline to avoid indirection in small resolved part lists.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedPart {
    /// Captured at resolution, never a live donor lookup. Only the admitted
    /// partial Program language is represented; this is not full card metadata.
    Copy(Box<Program>),
    Control(SeatId),
    Text(CreatureTypeTextChange),
    WordTextChange(WordTextChange),
    Names(NameOperation<ObjectNames>),
    Type(TypeChange),
    TypeWithSubtypes {
        base: TypeChange,
        artifact_subtypes: SubtypeOperation<
            BTreeSet<crate::program::ArtifactSubtype>,
            crate::program::ArtifactSubtype,
        >,
        enchantment_subtypes: SubtypeOperation<
            BTreeSet<crate::program::EnchantmentSubtype>,
            crate::program::EnchantmentSubtype,
        >,
    },
    Color(ColorOperation<BTreeSet<Color>>),
    /// A layer-six effect granting one independently captured triggered ability.
    GrantTrigger(Box<TriggeredAbility>),
    GrantActivated(Box<crate::activated::ActivatedAbility>),
    GrantActivatedRestricted {
        ability: Box<crate::activated::ActivatedAbility>,
        restriction: Option<Box<crate::activated::ActivationRestriction>>,
        extra_costs: Vec<crate::activated::ExtraActivationCost>,
        hybrid_symbols: Vec<crate::mana::HybridSymbol>,
        cost_reduction: Option<Box<crate::program::ValueExpr>>,
    },
    /// Grant an activated loyalty ability (CR 606; e.g. Rowan's Talent).
    GrantLoyalty {
        ability: Box<crate::activated::ActivatedAbility>,
        loyalty: Option<i32>,
        variable_loyalty: bool,
    },
    InheritedAbilities(Box<super::InheritedAbilities>),
    /// Grant an independent tap ability that adds one mana of any color.
    GrantAnyColorMana,
    GrantFixedColorMana(crate::mana::ManaType),
    /// Grant an independent tap mana ability producing any orthogonal `ManaOutput`.
    GrantMana(Box<crate::mana::ManaOutput>),
    /// Allow each power-up ability of affected permanents to be activated one additional time.
    ExtraPowerUpActivation,
    Abilities(AbilityChange),
    BlockingRestriction(BlockingRestriction),
    /// Layer 6 per-creature combat declaration tax (CR 508.1d/508.1h, CR 509.1c/509.1f).
    CombatDeclarationTax(Box<CombatDeclarationTax>),
    /// Layer 6 targeting restriction preventing spells/abilities of the specified colors from targeting this permanent.
    CannotBeTargetedByColors(crate::program::ColorMask),
    /// Layer 6 targeting restriction preventing spells (but not abilities) of the specified colors from targeting this permanent.
    CannotBeTargetedBySpellsOfColors(crate::program::ColorMask),
    /// Layer 6 targeting restriction preventing spells or abilities controlled by any of these players from targeting this permanent.
    CannotBeTargetedByPlayers(BTreeSet<SeatId>),
    /// Layer 6 effect granting a static restriction to this permanent.
    GrantRestriction(Box<StaticRestriction>),
    /// Layer 6 effect granting a static continuous ability to this permanent (CR 613.1f).
    GrantStatic(Box<StaticContinuousAbility>),
    /// Layer 6 effect granting a zone-change replacement ability to this permanent (CR 613.1f).
    GrantZoneReplacement {
        ability: Box<crate::program::ZoneReplacementAbility>,
        extra: Option<Box<crate::program::ZoneReplacementExtra>>,
    },
    /// CR 702.16n: Protection granted by the source Aura `ObjectId` does not detach that Aura.
    RetainSourceAttachmentOnProtection(ObjectId),
    /// Exempt matching already-attached Auras/Equipment from protection / cant-be-enchanted removal (CR 702.16n).
    RetainAttachments {
        source: ObjectId,
        rule: RetainedAttachmentRule,
    },
    /// Multiple Layer 6 ability parts bundled by characteristic evaluation for a single effect.
    CompoundAbilities(Vec<ResolvedPart>),
    SetPT(PowerToughness),
    /// Exact half-unit P/T assignment in Layer 7a/7b (e.g. `Avatar of Me` height/shoe size rounded to ½).
    SetPTHalf {
        power: RulesInteger,
        half_power: bool,
        toughness: RulesInteger,
        half_toughness: bool,
    },
    SetPower(RulesInteger),
    SetToughness(RulesInteger),
    ModifyPT(PowerToughness),
    /// Modify power and toughness by exact half-unit increments (e.g. Assquatch `+1½/+1½`).
    ModifyPTHalfUnits {
        power_halves: i16,
        toughness_halves: i16,
    },
    /// Exact half-unit P/T modification in Layer 7c (e.g. `+7/+7` half-units = `+3½/+3½` for `Supersize`).
    ModifyPTHalf {
        power_halves: RulesInteger,
        toughness_halves: RulesInteger,
    },
    SwitchPT,
}
impl ResolvedPart {
    pub fn bucket(&self) -> CharacteristicBucket {
        match self {
            Self::Copy(_) => CharacteristicBucket::Copy,
            Self::Control(_) => CharacteristicBucket::Control,
            Self::Text(_) | Self::WordTextChange(_) | Self::Names(_) => CharacteristicBucket::Text,
            Self::Type(_) | Self::TypeWithSubtypes { .. } => CharacteristicBucket::Type,
            Self::Color(_) => CharacteristicBucket::Color,
            Self::InheritedAbilities(_)
            | Self::GrantActivated(_)
            | Self::GrantActivatedRestricted { .. }
            | Self::GrantLoyalty { .. }
            | Self::GrantTrigger(_)
            | Self::GrantAnyColorMana
            | Self::GrantFixedColorMana(_)
            | Self::GrantMana(_)
            | Self::ExtraPowerUpActivation
            | Self::Abilities(_)
            | Self::BlockingRestriction(_)
            | Self::CombatDeclarationTax(_)
            | Self::CannotBeTargetedByColors(_)
            | Self::CannotBeTargetedBySpellsOfColors(_)
            | Self::CannotBeTargetedByPlayers(_)
            | Self::GrantRestriction(_)
            | Self::GrantStatic(_)
            | Self::GrantZoneReplacement { .. }
            | Self::RetainSourceAttachmentOnProtection(_)
            | Self::RetainAttachments { .. }
            | Self::CompoundAbilities(_) => CharacteristicBucket::Abilities,
            Self::SetPT(_) | Self::SetPTHalf { .. } | Self::SetPower(_) | Self::SetToughness(_) => {
                CharacteristicBucket::SetPT
            }
            Self::ModifyPT(_) | Self::ModifyPTHalfUnits { .. } | Self::ModifyPTHalf { .. } => {
                CharacteristicBucket::ModifyPT
            }
            Self::SwitchPT => CharacteristicBucket::SwitchPT,
        }
    }
}
// Embeds `Copy` `BlockingRestriction` inline to match `ResolvedPart` without extra boxing.
/// Resolution-time dynamic protection quality (CR 702.16, 613.1f).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DynamicProtectionKind {
    /// Protection from each opponent of the resolving controller.
    EachOpponent,
    /// Protection from each color of the object(s) resolved by `query` at resolution time.
    ColorsOf(Box<crate::toolbox::ObjectQuery>),
}

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedPartSpec {
    Control(ControlRecipient),
    Text(CreatureTypeTextChangeSpec),
    WordTextChange(WordTextChangeSpec),
    Names(NameOperation<ObjectNames>),
    Type(TypeChangeSpec),
    TypeWithSubtypes {
        base: TypeChangeSpec,
        artifact_subtypes: SubtypeOperation<
            BTreeSet<crate::program::ArtifactSubtype>,
            crate::program::ArtifactSubtype,
        >,
        enchantment_subtypes: SubtypeOperation<
            BTreeSet<crate::program::EnchantmentSubtype>,
            crate::program::EnchantmentSubtype,
        >,
    },
    Color(ColorOperation<BTreeSet<Color>>),
    /// Set or add the color chosen earlier during resolution via `Instruction::PromptChoice`.
    ChosenColor {
        add: bool,
    },
    /// Set or add the set of colors bound in `ExecEnv` (e.g. Greater Morphling: "colors of your choice").
    BoundColors {
        binding: crate::toolbox::BindingId,
        add: bool,
    },
    /// Set the object's name to the card name bound in `ExecEnv` (e.g. `_____`).
    BoundCardName(crate::toolbox::BindingId),
    /// Set or add the basic land type chosen earlier during resolution via `Instruction::PromptChoice`.
    ChosenBasicLandType {
        add: bool,
    },
    /// Prevent affected creature(s) from attacking the resolved player or planeswalkers they control.
    CannotAttackResolvingPlayer(crate::program::ResolvingPlayer),
    /// Attacker can't be blocked except by creatures with flying and creatures tagged in the
    /// labeled combat pile whose index is bound in `choice_binding` (e.g. Raging River).
    OnlyBlockedByFlyingOrBoundPile {
        tag_id: u16,
        choice_binding: crate::toolbox::BindingId,
    },
    GrantTrigger(Box<TriggeredAbility>),
    GrantActivated(Box<crate::activated::ActivatedAbility>),
    GrantActivatedRestricted {
        ability: Box<crate::activated::ActivatedAbility>,
        restriction: Option<Box<crate::activated::ActivationRestriction>>,
        extra_costs: Vec<crate::activated::ExtraActivationCost>,
        hybrid_symbols: Vec<crate::mana::HybridSymbol>,
        cost_reduction: Option<Box<crate::program::ValueExpr>>,
    },
    GrantLoyalty {
        ability: Box<crate::activated::ActivatedAbility>,
        loyalty: Option<i32>,
        variable_loyalty: bool,
    },
    GrantAnyColorMana,
    GrantFixedColorMana(crate::mana::ManaType),
    GrantMana(Box<crate::mana::ManaOutput>),
    ExtraPowerUpActivation,
    Abilities(AbilityChange),
    BlockingRestriction(BlockingRestriction),
    /// Layer 6 per-creature combat declaration tax (CR 508.1d/508.1h, CR 509.1c/509.1f).
    CombatDeclarationTax(Box<CombatDeclarationTax>),
    /// Layer 6 effect granting a static continuous ability to affected permanents (CR 613.1f).
    GrantStatic(Box<StaticContinuousAbility>),
    /// Layer 6 effect granting a zone-change replacement ability to affected permanents (CR 613.1f).
    GrantZoneReplacement {
        ability: Box<crate::program::ZoneReplacementAbility>,
        extra: Option<Box<crate::program::ZoneReplacementExtra>>,
    },
    /// Layer 6 dynamic protection resolved at effect resolution time (CR 702.16, 613.1f).
    DynamicProtection(DynamicProtectionKind),
    /// Layer 6 targeting restriction preventing spells/abilities of `ColorMask` from targeting affected permanents.
    CannotBeTargetedByColors(crate::program::ColorMask),
    /// Layer 6 targeting restriction preventing spells (but not abilities) of `ColorMask` from targeting affected permanents.
    CannotBeTargetedBySpellsOfColors(crate::program::ColorMask),
    /// Layer 6 targeting restriction preventing spells or abilities controlled by the resolving controller's opponents from targeting affected permanents (e.g. Vines of Vastwood).
    CannotBeTargetedByOpponents,
    /// Materializes `BlockingRestriction::MustBlockObject(id)` for a subject resolved during resolution (e.g. CreatedTokens).
    MustBlockSubject(crate::program::MoveSubjectRef),
    /// Layer 6 effect inheriting abilities from donor object(s) resolved at execution time
    /// (e.g. Quicksilver Elemental, Grell Philosopher, Symbiote Spider-Man).
    InheritAbilitiesFrom {
        donor: Box<crate::toolbox::ObjectQuery>,
        scope: InheritAbilityScope,
    },
    SetPT(PowerToughness),
    ModifyPT(PowerToughness),
    /// Exact half-unit P/T modification in Layer 7c (e.g. `+7/+7` half-units = `+3½/+3½` for `Supersize`).
    ModifyPTHalf {
        power_halves: RulesInteger,
        toughness_halves: RulesInteger,
    },
    /// Dynamic +P/+T modification evaluated at resolution time (CR 611.2c).
    ModifyPTExpr {
        power: Box<crate::program::ValueExpr>,
        toughness: Box<crate::program::ValueExpr>,
    },
    /// Dynamic base P/T setter evaluated at resolution time (CR 611.2c).
    SetPTExpr {
        power: Box<crate::program::ValueExpr>,
        toughness: Box<crate::program::ValueExpr>,
    },
    /// Dynamic base power setter evaluated at resolution time, preserving toughness (Layer 7b).
    SetPower(Box<crate::program::ValueExpr>),
    /// Dynamic base toughness setter evaluated at resolution time, preserving power (Layer 7b).
    SetToughness(Box<crate::program::ValueExpr>),
    SwitchPT,
}
impl ResolvedPartSpec {
    pub fn bucket(&self) -> CharacteristicBucket {
        match self {
            Self::Control(_) => CharacteristicBucket::Control,
            Self::Text(_) | Self::WordTextChange(_) | Self::Names(_) | Self::BoundCardName(_) => {
                CharacteristicBucket::Text
            }
            Self::Type(_) | Self::TypeWithSubtypes { .. } | Self::ChosenBasicLandType { .. } => {
                CharacteristicBucket::Type
            }
            Self::Color(_) | Self::ChosenColor { .. } | Self::BoundColors { .. } => {
                CharacteristicBucket::Color
            }
            Self::GrantTrigger(_)
            | Self::GrantActivated(_)
            | Self::GrantActivatedRestricted { .. }
            | Self::GrantLoyalty { .. }
            | Self::GrantAnyColorMana
            | Self::GrantFixedColorMana(_)
            | Self::GrantMana(_)
            | Self::ExtraPowerUpActivation
            | Self::Abilities(_)
            | Self::BlockingRestriction(_)
            | Self::CannotAttackResolvingPlayer(_)
            | Self::OnlyBlockedByFlyingOrBoundPile { .. }
            | Self::CombatDeclarationTax(_)
            | Self::GrantStatic(_)
            | Self::GrantZoneReplacement { .. }
            | Self::DynamicProtection(_)
            | Self::CannotBeTargetedByColors(_)
            | Self::CannotBeTargetedBySpellsOfColors(_)
            | Self::CannotBeTargetedByOpponents
            | Self::MustBlockSubject(_)
            | Self::InheritAbilitiesFrom { .. } => CharacteristicBucket::Abilities,
            Self::SetPT(_) | Self::SetPTExpr { .. } | Self::SetPower(_) | Self::SetToughness(_) => {
                CharacteristicBucket::SetPT
            }
            Self::ModifyPT(_) | Self::ModifyPTHalf { .. } | Self::ModifyPTExpr { .. } => {
                CharacteristicBucket::ModifyPT
            }
            Self::SwitchPT => CharacteristicBucket::SwitchPT,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedParts(pub Vec<ResolvedPart>);
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPartsSpec(pub Vec<ResolvedPartSpec>);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControllerSelector {
    /// Only the source permanent while its actual controller has max speed.
    SourceItself,
    SelfAtMaxSpeed,
    /// The source and its current creature partner, when both are present.
    SourcePair,
    Any,
    SourceController,
    Opponents,
    /// Permanents controlled by any player other than the source's controller,
    /// including teammates in shared-team formats ("you don't control").
    NotSourceController,
    EnchantedPlayer,
    /// Permanents owned by the source's controller (for example, Backgrounds).
    OwnerIsSourceController,
    /// Permanents owned by an opponent of the source's controller.
    OwnerIsOpponent,
    /// The permanent chosen as the source entered the battlefield (e.g. Tyrannical Pitlord).
    EntryChosenPermanent,
    /// Permanents controlled by the player chosen for the source permanent/scheme (`entry_player_choices`).
    ChosenPlayer,
    /// Permanents controlled by the PvE Challenge Deck / Boss team (`challenge_deck_seat`).
    ChallengeDeck,
    /// Permanents controlled by the PvE Hero team (players other than `challenge_deck_seat`).
    ChallengeHeroes,
}

/// Independent owner predicate on a [`PermanentSelector`] when both controller
/// and owner are specified (for example, "permanents you own that your opponents control").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnerSelector {
    SourceController,
    Opponents,
}

/// Typed subtype atom for conjunctive, disjunctive, and negated subtype sets on [`PermanentSelector`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SelectorSubtype {
    Creature(CreatureTypeId),
    Land(LandType),
    Artifact(crate::program::ArtifactSubtype),
    Enchantment(crate::program::EnchantmentSubtype),
    Planeswalker(crate::program::PlaneswalkerSubtype),
    Spell(crate::program::SpellSubtype),
    Aura,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CombatSelector {
    Attacking,
    Blocking,
    AttackingOrBlocking,
    OutsideCombat,
    Blocked,
    Unblocked,
    BlockingSource,
    BlockedBySource,
    BlockingOrBlockedBySource,
    NotAttacking,
    /// Creature currently attacking the ability source's controller directly (not a planeswalker).
    AttackingController,
    /// Creature currently attacking the player enchanted by the ability source Aura.
    AttackingEnchantedPlayer,
    /// Creature currently attacking the player last chosen for the ability source.
    AttackingChosenPlayer,
    /// Creature currently attacking an opponent of the ability source's controller.
    AttackingOpponents,
}
/// Physical zone scope targeted by a [`PermanentSelector`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectorZoneScope {
    #[default]
    Battlefield,
    Hand(ControllerSelector),
    Graveyard(ControllerSelector),
    Library(ControllerSelector),
    Exile(ControllerSelector),
    Stack(ControllerSelector),
    NonBattlefield(OwnerSelector),
    /// Bitmask of zones (`Self::ZONE_*`) owned/controlled by `owner`.
    MultiZone {
        zones: u8,
        owner: ControllerSelector,
    },
}

impl SelectorZoneScope {
    pub const ZONE_BATTLEFIELD: u8 = 1 << 0;
    pub const ZONE_HAND: u8 = 1 << 1;
    pub const ZONE_GRAVEYARD: u8 = 1 << 2;
    pub const ZONE_LIBRARY: u8 = 1 << 3;
    pub const ZONE_EXILE: u8 = 1 << 4;
    pub const ZONE_STACK: u8 = 1 << 5;
    pub const ZONE_COMMAND: u8 = 1 << 6;
}

/// Boxed draft-note predicates on [`PermanentSelector`] to keep stack frames compact.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftPermanentFilter {
    /// Require the recipient to have a creature type noted during the draft for cards with this name (Paliano Vanguard).
    pub noted_creature_type_for: Option<String>,
    /// Require the recipient to have a card name noted during the draft for cards with this name (Noble Banneret).
    pub noted_name_for: Option<String>,
    /// Require the recipient to have at least one color chosen during the draft for cards with this name.
    pub colors_for: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermanentSelector {
    /// Physical zone scanned by this selector (defaults to Battlefield).
    pub zone_scope: SelectorZoneScope,
    /// Require that a recipient be attacking, blocking, in combat, or outside combat.
    pub combat_role: Option<CombatSelector>,
    /// Require this permanent to be untapped.
    pub requires_untapped: bool,
    /// Require this permanent to be tapped.
    pub requires_tapped: bool,
    /// Require this creature to be the only creature its controller controls.
    pub sole_controlled_creature: bool,
    /// Restrict the matched set to objects tying for the longest English name among all
    /// objects matching the rest of this selector (e.g. `Angelic Harold`).
    pub longest_name_among_matching: bool,
    /// Restrict the matched set to objects tying for the lowest numeric collector number among
    /// all objects matching the rest of this selector (e.g. `First Come, First Served`).
    pub lowest_collector_number_among_matching: bool,
    /// Optional printed/art/text/format metadata predicate on this selector (e.g. `Goblin Haberdasher`, `Super Secret Tech`).
    pub printing: Option<crate::program::PrintingFilter>,
    /// Optional strictly isolated Tabletop Honor System predicate on this selector.
    pub tabletop: Option<crate::program::TabletopObjectFilter>,
    /// Require this permanent to be a combined/augmented creature (`Grusilda, Monster Masher`).
    pub is_combined: bool,
    /// Require this permanent to be hosted at the source Realm (`Immersturm Battlefield`).
    pub is_hosted_by_source: bool,
    /// Require this permanent to be adjacent to the source in positioning order (`Defender of the Queue`).
    pub adjacent_to_source: bool,
    /// Require this card to be on top of its owner's library (`Yet Another Aether Vortex`).
    pub on_top_of_library: bool,
    /// Require this permanent not to have been cast from its controller's hand (including not cast at all).
    pub not_cast_from_hand: bool,
    /// Match token or nontoken permanents by their physical identity.
    pub token: Option<bool>,
    pub required_supertypes: BTreeSet<Supertype>,
    pub forbidden_supertypes: BTreeSet<Supertype>,
    pub required_types: BTreeSet<CardType>,
    /// Disjunctive card-type predicate: when nonempty, recipient must have at least one of these types.
    pub any_types: BTreeSet<CardType>,
    pub forbidden_types: BTreeSet<CardType>,
    pub creature_subtype: Option<CreatureTypeId>,
    /// Disjunctive creature-subtype predicate: when nonempty, recipient must have at least one of these subtypes.
    pub any_creature_subtypes: BTreeSet<CreatureTypeId>,
    pub forbidden_creature_subtype: Option<CreatureTypeId>,
    pub land_subtype: Option<LandType>,
    /// Disjunctive land-subtype predicate: when nonempty, recipient must have at least one of these land subtypes.
    pub any_land_subtypes: BTreeSet<LandType>,
    /// Conjunctive subtype set: recipient must currently have every subtype listed here.
    pub required_subtypes: BTreeSet<SelectorSubtype>,
    /// Disjunctive cross-category subtype set: when nonempty, recipient must have at least one.
    pub any_subtypes: BTreeSet<SelectorSubtype>,
    /// Negated subtype set: recipient must lack every subtype listed here.
    pub forbidden_subtypes: BTreeSet<SelectorSubtype>,
    pub color: ColorFilter,
    pub name: NameFilter,
    pub controller: ControllerSelector,
    /// Optional independent owner predicate on the recipient.
    pub owner: Option<OwnerSelector>,
    /// Restrict this selector to the current permanent attached to the source.
    pub attached_to_source: bool,
    /// A station symbol affects its source only once it has the indicated charge counters.
    /// Gate all recipients on the source controller controlling their own commander.
    pub while_controlling_own_commander: bool,
    /// Require a +1/+1 counter on this recipient.
    pub plus_one_counter: bool,
    /// Require a -1/-1 counter on this recipient.
    pub minus_one_counter: bool,
    /// Require at least this many +1/+1 counters on the recipient.
    pub minimum_plus_one_counters: u16,
    /// Require any currently represented counter on this recipient.
    pub any_counter: bool,
    /// Require a live exiled creature card linked to the effect’s source.
    pub source_has_imprinted_creature: bool,
    /// Target the source controller’s creature cards, creature spells and nontoken creatures,
    /// as well as tokens of this subtype that player controls.
    pub controlled_creatures_and_typed_tokens: Option<CreatureTypeId>,
    /// Ignore enchantments that currently have the Aura subtype.
    pub exclude_auras: bool,
    pub artifact_subtype: Option<crate::program::ArtifactSubtype>,
    pub planeswalker_subtype: Option<crate::program::PlaneswalkerSubtype>,
    pub matches_source_entry_type: bool,
    pub controller_type_threshold: Option<(CardType, std::num::NonZeroU16)>,
    /// Additional condition on the source and its evaluated controller.
    pub source_condition: Option<crate::toolbox::ConditionExpr>,
    /// Require flying when evaluating this selector.
    pub requires_flying: bool,
    /// Require a specific keyword ability on this recipient.
    pub required_keyword: Option<KeywordAbility>,
    /// Optional second required keyword ability on this recipient (both must be present).
    pub extra_required_keyword: Option<KeywordAbility>,
    /// Require this recipient to have toxic (printed or granted).
    pub requires_toxic: bool,
    /// Require at least one counter of this specific permanent counter kind on this recipient.
    pub required_counter_kind: Option<crate::effects::CounterKind>,
    /// Forbid a specific keyword ability on this recipient.
    pub forbidden_keyword: Option<KeywordAbility>,
    /// Forbid every keyword ability in this set on this recipient (e.g., "without flying or islandwalk").
    pub forbidden_keywords: BTreeSet<KeywordAbility>,
    /// Minimum number of Equipment currently attached to this recipient.
    pub equipped_by_at_least: u16,
    /// Require at least one Aura currently attached to this recipient.
    pub requires_enchanted: bool,
    /// Require at least one Aura controlled by the ability source's controller to be attached to this recipient.
    pub enchanted_by_controller_aura: bool,
    /// Require the recipient's controller to have chosen this entry option index on the source permanent (e.g. Archangel of Strife).
    pub controller_chose_entry_option: Option<u8>,
    /// Require the object's controller to have last chosen this named option on the source object
    /// (case-insensitive, e.g. Two Streams Facility's `"red waterfall"`).
    pub controlled_by_player_who_last_chose: Option<String>,
    /// Forbid any Aura from being attached to this recipient.
    pub forbids_enchanted: bool,
    /// Forbid any Equipment from being attached to this recipient.
    pub forbids_equipped: bool,
    /// Require the recipient to have no abilities (CR 113.1).
    pub no_abilities: bool,
    /// Forbid any counter of this specific permanent counter kind on this recipient.
    pub forbidden_counter_kind: Option<crate::effects::CounterKind>,
    /// Optional minimum current power required on this recipient.
    pub min_power: Option<i64>,
    /// Optional maximum current power allowed on this recipient.
    pub max_power: Option<i64>,
    /// Optional dynamic power comparison against a world anchor (e.g. `SourcePower`, `ControllerHandSize`).
    pub power_anchor: Option<(
        crate::program::Comparison,
        crate::program::DynamicStatAnchor,
    )>,
    /// Optional minimum current toughness required on this recipient.
    pub min_toughness: Option<i64>,
    /// Optional maximum current toughness allowed on this recipient.
    pub max_toughness: Option<i64>,
    /// Require the recipient's current toughness to be strictly greater than its power.
    pub toughness_greater_than_power: bool,
    /// Optional minimum mana value required on this recipient.
    pub min_mana_value: Option<u32>,
    /// Optional maximum mana value allowed on this recipient.
    pub max_mana_value: Option<u32>,
    /// Restrict recipients while the source controller’s devotion is below the printed threshold.
    pub devotion_below: Option<(Color, u8)>,
    pub station_at: Option<std::num::NonZeroU16>,
    pub exclude_source: bool,
    /// Optional commander designation predicate (`Some(true)` requires commander, `Some(false)` forbids).
    pub commander: Option<bool>,
    /// Require the recipient to be modified under CR 700.9 (Equipment, Aura controlled by its controller, or counter).
    pub requires_modified: bool,
    /// Optional face-down status predicate (`Some(true)` face-down, `Some(false)` face-up).
    pub face_down: Option<bool>,
    /// Require the recipient to have entered the battlefield this turn.
    pub entered_this_turn: bool,
    /// Require the recipient to share the color chosen as the ability source entered.
    pub matches_source_entry_color: bool,
    /// Optional draft-note predicates (boxed to keep `PermanentSelector` compact).
    pub draft_filter: Option<Box<DraftPermanentFilter>>,
    /// Require the recipient to have zero counters of any kind.
    pub without_counters: bool,
    /// Require the recipient to be attached to the ability source permanent.
    pub attached_to_source_permanent: bool,
    /// Require the recipient to be attached to the same host permanent as the ability source.
    pub attached_to_source_host: bool,
    /// Disjunctive required keywords: when nonempty, recipient must have at least one keyword in this set.
    pub any_required_keywords: BTreeSet<KeywordAbility>,
    /// Optional historic predicate (artifact, legendary, or Saga; CR 700.6).
    pub historic: Option<bool>,
    /// Optional turn-history attack predicate (`Some(true)` attacked this turn, `Some(false)` did not).
    pub attacked_this_turn: Option<bool>,
    /// Require the recipient to have been dealt damage this turn.
    pub dealt_damage_this_turn: bool,
    /// Require the recipient to have been kicked (CR 702.33).
    pub kicked: bool,
    /// Require the recipient to be renowned (CR 702.112).
    pub renowned: bool,
    /// Require the recipient to be saddled this turn (CR 702.171).
    pub saddled: bool,
    /// Require the recipient to be monstrous (CR 701.31).
    pub monstrous: bool,
    /// Require the recipient to be suspected (CR 701.58).
    pub suspected: bool,
    /// Require the recipient to be solved (CR 719.3).
    pub solved: bool,
    /// Require the recipient to have been exerted this turn (CR 701.39).
    pub exerted: bool,
    /// Optional turn-history block predicate (`Some(true)` blocked this turn, `Some(false)` did not).
    pub blocked_this_turn: Option<bool>,
    /// Require the recipient to be currently paired with the ability source via soulbond.
    pub paired_with_source: bool,
    /// Disjunctive sub-selectors: when nonempty, recipient must match at least one branch in addition to outer predicates.
    pub any_of: Vec<PermanentSelector>,
    /// Extra 256-bit object filter flags evaluated against the recipient.
    pub extra_flags: crate::program::ObjectFilterFlags,
    /// Optional unified [`crate::program::ObjectFilter`] evaluated alongside selector predicates.
    pub extra_filter: Option<Box<crate::program::ObjectFilter>>,
    /// Require the recipient not to have this exact card name.
    pub forbidden_name: Option<String>,
}
impl Default for PermanentSelector {
    fn default() -> Self {
        Self {
            zone_scope: SelectorZoneScope::Battlefield,
            combat_role: None,
            requires_untapped: false,
            requires_tapped: false,
            sole_controlled_creature: false,
            longest_name_among_matching: false,
            lowest_collector_number_among_matching: false,
            printing: None,
            tabletop: None,
            is_combined: false,
            is_hosted_by_source: false,
            adjacent_to_source: false,
            on_top_of_library: false,
            not_cast_from_hand: false,
            token: None,
            required_supertypes: BTreeSet::new(),
            forbidden_supertypes: BTreeSet::new(),
            required_types: BTreeSet::new(),
            any_types: BTreeSet::new(),
            forbidden_types: BTreeSet::new(),
            creature_subtype: None,
            any_creature_subtypes: BTreeSet::new(),
            forbidden_creature_subtype: None,
            land_subtype: None,
            any_land_subtypes: BTreeSet::new(),
            required_subtypes: BTreeSet::new(),
            any_subtypes: BTreeSet::new(),
            forbidden_subtypes: BTreeSet::new(),
            color: ColorFilter::Any,
            name: NameFilter::Any,
            controller: ControllerSelector::Any,
            owner: None,
            attached_to_source: false,
            requires_flying: false,
            required_keyword: None,
            extra_required_keyword: None,
            requires_toxic: false,
            required_counter_kind: None,
            forbidden_keyword: None,
            forbidden_keywords: BTreeSet::new(),
            plus_one_counter: false,
            minus_one_counter: false,
            minimum_plus_one_counters: 0,
            any_counter: false,
            artifact_subtype: None,
            planeswalker_subtype: None,
            matches_source_entry_type: false,
            controller_type_threshold: None,
            equipped_by_at_least: 0,
            requires_enchanted: false,
            enchanted_by_controller_aura: false,
            controller_chose_entry_option: None,
            controlled_by_player_who_last_chose: None,
            forbids_enchanted: false,
            forbids_equipped: false,
            no_abilities: false,
            forbidden_counter_kind: None,
            min_power: None,
            max_power: None,
            power_anchor: None,
            min_toughness: None,
            max_toughness: None,
            toughness_greater_than_power: false,
            min_mana_value: None,
            max_mana_value: None,
            devotion_below: None,
            source_condition: None,
            source_has_imprinted_creature: false,
            controlled_creatures_and_typed_tokens: None,
            exclude_auras: false,
            while_controlling_own_commander: false,
            station_at: None,
            exclude_source: false,
            commander: None,
            requires_modified: false,
            face_down: None,
            entered_this_turn: false,
            matches_source_entry_color: false,
            draft_filter: None,
            without_counters: false,
            attached_to_source_permanent: false,
            attached_to_source_host: false,
            any_required_keywords: BTreeSet::new(),
            historic: None,
            attacked_this_turn: None,
            dealt_damage_this_turn: false,
            kicked: false,
            renowned: false,
            saddled: false,
            monstrous: false,
            suspected: false,
            solved: false,
            exerted: false,
            blocked_this_turn: None,
            paired_with_source: false,
            any_of: Vec::new(),
            extra_flags: crate::program::ObjectFilterFlags::EMPTY,
            extra_filter: None,
            forbidden_name: None,
        }
    }
}

/// Zone scanned by [`NumericExpression::ZoneCount`] during static characteristic evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaticZone {
    /// Battlefield permanents currently controlled by the source controller.
    ControlledBattlefield,
    /// Cards currently in the source controller's graveyard.
    OwnGraveyard,
    /// Cards currently in the source controller's hand.
    OwnHand,
    /// Cards in all players' graveyards.
    AllGraveyards,
    /// Permanents on the battlefield under any player's control.
    AnyBattlefield,
    /// Cards owned by the source controller in exile.
    OwnExile,
    /// Cards owned by any player in exile.
    AllExile,
    /// Cards exiled with / imprinted by the ability source.
    LinkedExile,
    /// The ability source permanent itself (e.g. Kasmina, Enigma Sage).
    SourceObject,
    /// The permanent or card chosen by the ability source (e.g. Scheming Fence, Koh).
    ChosenObject,
}

/// Which abilities [`StaticPart::InheritZoneAbilities`] copies from matching donors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InheritAbilityScope {
    /// All activated abilities (including mana abilities and loyalty abilities).
    Activated,
    /// All activated abilities, each restricted to once per turn (e.g. Locus of Enlightenment).
    ActivatedOnceEachTurn,
    /// Only loyalty abilities (e.g. Kasmina, Enigma Sage; Carth).
    LoyaltyOnly,
    /// Activated abilities except loyalty abilities (e.g. Scheming Fence).
    ActivatedExceptLoyalty,
    /// Both activated and triggered abilities (e.g. Idris, Soul of the TARDIS; Koh, the Face Stealer).
    ActivatedAndTriggered,
    /// Only triggered abilities (e.g. Vecna created by The Book of Vile Darkness).
    TriggeredOnly,
    /// All protection keyword abilities (CR 702.16) from matching donors.
    ProtectionKeywords,
    /// All landwalk keyword abilities (CR 702.14) from matching donors.
    LandwalkKeywords,
}

/// Player-level scalar statistic evaluated by [`NumericExpression::PlayerStat`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaticPlayerStat {
    /// Colored mana symbols in the mana costs of permanents controlled by the source controller.
    Devotion(Color),
    /// Mana of the given type currently in the source controller's mana pool.
    ManaInPool(crate::mana::ManaType),
    /// Total unspent mana of all types currently in the source controller's mana pool.
    TotalUnspentMana,
    /// Half the highest life total among opponents, rounded up.
    HalfHighestOpponentLife,
    /// Highest current power among creature cards in the source controller's graveyard.
    OwnGraveyardGreatestCreaturePower,
    /// Total counters of `kind` on other creatures controlled by the source controller.
    OtherControlledCreatureCounters(crate::effects::CounterKind),
    /// Number of cards with cycling in the source controller's graveyard.
    OwnGraveyardWithCycling,
}

/// Condition gating a [`NumericExpression::ConditionalBonus`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StaticBonusCondition {
    /// Active while the source's current controller is the active player.
    DuringControllersTurn,
    /// Active while the source's controller controls at least `minimum` lands.
    ControlledLandsAtLeast(u16),
}

// Keep PermanentSelector inline in NumericExpression::Count to match existing pattern-matching ergonomics.
#[allow(clippy::large_enum_variant)]
/// Per-recipient metric evaluated in Layer 7c for each affected permanent individually.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecipientMetric {
    /// Count battlefield permanents currently attached to the recipient that match `filter`.
    AttachedMatching(Box<crate::program::ObjectFilter>),
    /// Sum of all printed and granted bushido values on the recipient (CR 702.45).
    BushidoTotal,
    /// Number of distinct creature subtypes on the recipient (e.g. Diligent Zookeeper).
    CreatureTypeCount,
    /// Number of counters of `kind` (or all counters when `None`) on the recipient (CR 613.4c / 122.1).
    CounterCount(Option<crate::effects::CounterKind>),
}

/// Numeric expression evaluated in characteristic layers.
// `Count` stores `PermanentSelector` inline by existing wire/API convention.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NumericExpression {
    /// Fixed integer constant.
    Literal(RulesInteger),
    /// Linear combination over battlefield permanents matching `selector`.
    Count {
        selector: PermanentSelector,
        multiplier: RulesInteger,
        offset: RulesInteger,
    },
    /// Count objects in `zone` matching the required card-type mask (empty mask matches any card).
    ZoneCount {
        zone: StaticZone,
        types: crate::program::CardTypeMask,
    },
    /// Counter count on the ability source (`source: None`) or a linked physical permanent (`source: Some(id)`).
    Counters {
        source: Option<ObjectId>,
        kind: crate::effects::CounterKind,
    },
    /// Power or toughness of the last imprinted creature (`total: false`) or sum of all imprinted
    /// creatures (`total: true`) exiled by the linked ability (CR 607.3).
    ImprintedStat {
        stat: crate::program::ObjectStatKind,
        total: bool,
    },
    /// Player-level scalar statistic (devotion, mana in pool, opponent life, graveyard max power).
    PlayerStat(StaticPlayerStat),
    /// Count actual Auras and Equipment currently attached to the source, scaled by `multiplier`.
    AttachedAurasAndEquipment { multiplier: RulesInteger },
    /// Bonus earned while `condition` holds, otherwise zero.
    ConditionalBonus {
        condition: StaticBonusCondition,
        bonus: RulesInteger,
    },
    /// General world-evaluable numeric expression evaluated against the current scratch world.
    Eval(Box<crate::program::ValueExpr>),
    /// Sum of two numeric expressions.
    Add(Box<NumericExpression>, Box<NumericExpression>),
    /// Linear scaling of a numeric expression (`expr * multiplier + offset`).
    Scale {
        expr: Box<NumericExpression>,
        multiplier: RulesInteger,
        offset: RulesInteger,
    },
    /// Upper-bounded numeric expression (`min(expr, max)`).
    Cap {
        expr: Box<NumericExpression>,
        max: RulesInteger,
    },
    /// Metric evaluated per affected recipient in Layer 7c (e.g. Equipment attached to it, bushido).
    PerRecipient(RecipientMetric),
}
impl NumericExpression {
    /// Whether this expression depends on the individual recipient permanent.
    #[must_use]
    pub fn is_per_recipient(&self) -> bool {
        fn eval_references_recipient_source(expr: &crate::program::ValueExpr) -> bool {
            use crate::program::{ObjectFilterFlags, ValueExpr};
            match expr {
                ValueExpr::CountOtherSharingSourceSubtype => true,
                ValueExpr::Count { filter, .. } => filter.any_clause(|c| {
                    c.flags
                        .contains(ObjectFilterFlags::SHARES_CREATURE_TYPE_WITH_SOURCE)
                        || c.flags
                            .contains(ObjectFilterFlags::SHARES_COLOR_WITH_SOURCE)
                        || c.flags
                            .contains(ObjectFilterFlags::SHARES_CARD_TYPE_WITH_SOURCE)
                }),
                _ => false,
            }
        }
        match self {
            Self::PerRecipient(_) => true,
            Self::Eval(expr) => eval_references_recipient_source(expr),
            Self::Add(lhs, rhs) => lhs.is_per_recipient() || rhs.is_per_recipient(),
            Self::Scale { expr, .. } | Self::Cap { expr, .. } => expr.is_per_recipient(),
            _ => false,
        }
    }
    /// Author an unadjusted exact permanent count; wire operands remain explicit.
    pub fn count(selector: PermanentSelector) -> Self {
        Self::Count {
            selector,
            multiplier: 1.into(),
            offset: 0.into(),
        }
    }
    pub(crate) fn validate(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), CharacteristicDefinitionError> {
        match self {
            Self::Literal(_)
            | Self::ZoneCount { .. }
            | Self::Counters { .. }
            | Self::ImprintedStat { .. }
            | Self::PlayerStat(_)
            | Self::AttachedAurasAndEquipment { .. }
            | Self::ConditionalBonus { .. } => Ok(()),
            Self::Count { selector, .. } => selector.validate(vocabulary),
            Self::Eval(expr) => {
                if !expr.is_world_evaluable() {
                    return Err(CharacteristicDefinitionError::UnsupportedTypeOperation);
                }
                expr.validate_world_expr(vocabulary)
                    .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)
            }
            Self::Add(lhs, rhs) => {
                lhs.validate(vocabulary)?;
                rhs.validate(vocabulary)
            }
            Self::Scale { expr, .. } | Self::Cap { expr, .. } => expr.validate(vocabulary),
            Self::PerRecipient(RecipientMetric::AttachedMatching(filter)) => filter
                .validate_vocabulary(vocabulary)
                .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType),
            Self::PerRecipient(
                RecipientMetric::BushidoTotal
                | RecipientMetric::CreatureTypeCount
                | RecipientMetric::CounterCount(_),
            ) => Ok(()),
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NumericPair {
    pub power: NumericExpression,
    pub toughness: NumericExpression,
}
// `BlockingRestriction` embeds an inline `ObjectFilter` (Copy), while `SetPT` embeds `NumericPair`.
#[allow(clippy::large_enum_variant)]
/// Which defender(s) an attack-declaration tax applies to (CR 508.1d).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CombatTaxDefenderScope {
    /// Applies regardless of who or what the creature is attacking (e.g. War Tax).
    #[default]
    Any,
    /// Applies only when attacking the tax's controller (e.g. Summon: Yojimbo).
    TaxControllerOnly,
    /// Applies when attacking the tax's controller or a planeswalker they control (e.g. Forbidding Spirit, Sivitri).
    TaxControllerOrPlaneswalkers,
}

/// Per-creature combat declaration tax (CR 508.1d/508.1h, CR 509.1c/509.1f).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CombatDeclarationTax {
    pub applies_to_attack: bool,
    pub applies_to_block: bool,
    /// Optional filter on the opposing creature (e.g. Hipparion, Heat Wave).
    pub opposing_filter: Option<Box<crate::program::ObjectFilter>>,
    /// When `true`, taxes each creature *blocking* the permanent carrying this tax (e.g. Awesome Presence).
    pub taxes_blockers_of_self: bool,
    /// Defender scope for attack taxes.
    pub defender_scope: CombatTaxDefenderScope,
    /// Generic mana added per taxed declaration.
    pub generic_mana: Option<crate::program::ValueExpr>,
    /// Life cost added per taxed declaration.
    pub life: Option<crate::program::ValueExpr>,
    /// Optional non-mana extra cost (e.g. sacrifice a land, bounce an enchantment) required per declaration.
    pub extra_cost: Option<Box<crate::activated::ExtraActivationCost>>,
    /// Controller of the permanent/ability that created this tax (captured during Layer 6).
    pub tax_controller: Option<SeatId>,
    /// Object ID of the permanent/ability that created this tax (captured during Layer 6).
    pub tax_source: Option<ObjectId>,
}

/// Source of ability stickers inherited by [`StaticPart::GrantStickerAbilities`] (CR 123.5b).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StickerAbilitySource {
    /// Ability stickers on the source permanent of the static ability (e.g. `Pin Collection`).
    SourceObject,
    /// Ability stickers on objects matching any `(filter, zone_mask)` clause
    /// (zone bits from `SelectorZoneScope::ZONE_*`; e.g. `Clandestine Chameleon`).
    MatchingObjects(Vec<(crate::program::ObjectFilter, u8)>),
}

// Embeds `BlockingRestriction` inline to match `ResolvedPart`/`ResolvedPartSpec` without extra boxing.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StaticPart {
    /// Set the affected permanents' controller to the source's current controller.
    ControlSourceController,
    /// Set the affected permanents' controller to the current monarch, if one exists (CR 724.1; e.g. Fealty to the Realm).
    ControlMonarch,
    Text(CreatureTypeTextChange),
    /// Layer 3 effect replacing all color words with the color chosen as the source entered (CR 612.2; e.g. Swirl the Mists).
    AllColorWordsToSourceChosen,
    Names(NameOperation<StaticNameOperand>),
    Type(StaticTypeChange),
    TypeWithSubtypes {
        base: StaticTypeChange,
        artifact_subtypes: SubtypeOperation<
            BTreeSet<crate::program::ArtifactSubtype>,
            crate::program::ArtifactSubtype,
        >,
        enchantment_subtypes: SubtypeOperation<
            BTreeSet<crate::program::EnchantmentSubtype>,
            crate::program::EnchantmentSubtype,
        >,
    },
    Color(ColorOperation<StaticColorOperand>),
    /// A layer-six effect granting one independently captured triggered ability.
    GrantTrigger(Box<TriggeredAbility>),
    GrantActivated(Box<crate::activated::ActivatedAbility>),
    GrantActivatedRestricted {
        ability: Box<crate::activated::ActivatedAbility>,
        restriction: Option<Box<crate::activated::ActivationRestriction>>,
        extra_costs: Vec<crate::activated::ExtraActivationCost>,
        hybrid_symbols: Vec<crate::mana::HybridSymbol>,
        cost_reduction: Option<Box<crate::program::ValueExpr>>,
    },
    /// Grant an activated loyalty ability (CR 606; e.g. Rowan's Talent).
    GrantLoyalty {
        ability: Box<crate::activated::ActivatedAbility>,
        loyalty: Option<i32>,
        variable_loyalty: bool,
    },
    InheritCounteredCreatureAbilities,
    /// Inherit activated (and optionally triggered) abilities from objects in `zone` matching `filter`.
    InheritZoneAbilities {
        zone: StaticZone,
        filter: Box<crate::program::ObjectFilter>,
        scope: InheritAbilityScope,
    },
    InheritExiledCreatureAbilities,
    /// CR 123.5b: Grant all abilities of ability stickers on objects selected by `StickerAbilitySource`.
    GrantStickerAbilities(StickerAbilitySource),
    /// Grant an independent tap ability that adds one mana of any color.
    GrantAnyColorMana,
    GrantFixedColorMana(crate::mana::ManaType),
    /// Grant an independent tap mana ability producing any orthogonal `ManaOutput`.
    GrantMana(Box<crate::mana::ManaOutput>),
    /// Allow each power-up ability of affected permanents to be activated one additional time.
    ExtraPowerUpActivation,
    /// Grant layer-six protection against each subtype selected by this operand.
    GrantSubtypeProtection {
        types: StaticSubtypeOperand,
        creatures_only: bool,
    },
    /// Grant layer-six protection against the color chosen as the source entered the battlefield.
    GrantProtectionChosenColor,
    /// Grant layer-six protection against the player chosen as the source entered the battlefield (e.g. True-Name Nemesis).
    GrantProtectionChosenPlayer,
    /// CR 702.16n: Protection granted by the source Aura does not remove that source Aura from the affected permanent (Green/Red/Black/White/Blue/Flickering/Pentarch Ward, Floating Shield).
    RetainSourceAttachmentOnProtection,
    /// Exempt matching already-attached Auras/Equipment from protection / cant-be-enchanted SBA removal (CR 702.16n).
    RetainAttachments {
        include_equipment: bool,
        controller_only: bool,
        exempt_protection: bool,
        exempt_cant_be_enchanted: bool,
    },
    /// Grant layer-six protection from each color among permanents controlled by the source's controller (Empty-Shrine Kannushi, Pledge of Loyalty).
    GrantProtectionControlledColors,
    /// Grant layer-six basic landwalk for each basic land type among battlefield permanents matching `filter` (e.g. Magnigoth Treefolk).
    LandwalkOfBasicTypesAmong(Box<crate::program::ObjectFilter>),
    Abilities(AbilityChange),
    BlockingRestriction(BlockingRestriction),
    /// Layer 6 per-creature combat declaration tax (CR 508.1d/508.1h, CR 509.1c/509.1f).
    CombatDeclarationTax(Box<CombatDeclarationTax>),
    /// Layer 6 effect granting a static restriction to affected permanents (for example The Book of Exalted Deeds).
    GrantRestriction(Box<StaticRestriction>),
    /// Layer 6 effect granting a static continuous ability to affected permanents (CR 613.1f).
    GrantStatic(Box<StaticContinuousAbility>),
    /// Layer 6 effect granting a zone-change replacement ability to affected permanents (CR 613.1f).
    GrantZoneReplacement {
        ability: Box<crate::program::ZoneReplacementAbility>,
        extra: Option<Box<crate::program::ZoneReplacementExtra>>,
    },
    /// Set each recipient’s base power and toughness to its own mana value.
    SetPTToOwnManaValue,
    SetPT(NumericPair),
    /// Set each recipient's base power in Layer 7b, preserving toughness.
    SetPower(NumericExpression),
    /// Set each recipient's base toughness in Layer 7b, preserving power.
    SetToughness(NumericExpression),
    ModifyPT(NumericPair),
    /// Modify each recipient's power and toughness by exact half-unit increments (e.g. Assquatch `+1½/+1½` = `(3, 3)` halves).
    ModifyPTHalfUnits {
        power_halves: i16,
        toughness_halves: i16,
    },
    /// Modify each recipient's power and toughness by `(power, toughness)` for each of its own
    /// colors (when `per_attached_equipment` is false) or for each Equipment attached to it
    /// (when `per_attached_equipment` is true, e.g. Bruenor Battlehammer).
    ModifyPTPerOwnColor {
        power: RulesInteger,
        toughness: RulesInteger,
        per_attached_equipment: bool,
    },
    SwitchPT,
}
impl StaticPart {
    pub fn bucket(&self) -> CharacteristicBucket {
        match self {
            Self::ControlSourceController | Self::ControlMonarch => CharacteristicBucket::Control,
            Self::Text(_) | Self::AllColorWordsToSourceChosen | Self::Names(_) => {
                CharacteristicBucket::Text
            }
            Self::Type(_) | Self::TypeWithSubtypes { .. } => CharacteristicBucket::Type,
            Self::Color(_) => CharacteristicBucket::Color,
            Self::InheritCounteredCreatureAbilities
            | Self::InheritZoneAbilities { .. }
            | Self::InheritExiledCreatureAbilities
            | Self::GrantStickerAbilities(_)
            | Self::GrantActivated(_)
            | Self::GrantActivatedRestricted { .. }
            | Self::GrantLoyalty { .. }
            | Self::GrantTrigger(_)
            | Self::GrantAnyColorMana
            | Self::GrantFixedColorMana(_)
            | Self::GrantMana(_)
            | Self::ExtraPowerUpActivation
            | Self::GrantSubtypeProtection { .. }
            | Self::GrantProtectionChosenColor
            | Self::GrantProtectionChosenPlayer
            | Self::RetainSourceAttachmentOnProtection
            | Self::RetainAttachments { .. }
            | Self::GrantProtectionControlledColors
            | Self::LandwalkOfBasicTypesAmong(_)
            | Self::Abilities(_)
            | Self::BlockingRestriction(_)
            | Self::CombatDeclarationTax(_)
            | Self::GrantRestriction(_)
            | Self::GrantStatic(_)
            | Self::GrantZoneReplacement { .. } => CharacteristicBucket::Abilities,
            Self::SetPT(_)
            | Self::SetPower(_)
            | Self::SetToughness(_)
            | Self::SetPTToOwnManaValue => CharacteristicBucket::SetPT,
            Self::ModifyPT(_)
            | Self::ModifyPTHalfUnits { .. }
            | Self::ModifyPTPerOwnColor { .. } => CharacteristicBucket::ModifyPT,
            Self::SwitchPT => CharacteristicBucket::SwitchPT,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StaticParts(pub Vec<StaticPart>);
/// Creature subtype definitions use the exact game vocabulary for All.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DefiningCreatureTypes {
    Literal(BTreeSet<CreatureTypeId>),
    All,
}
/// Unconditional self-only defining operations (CR 604.3a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DefiningPart {
    /// Deck admission supplies the physical commander's pregame choice. Game setup moves
    /// the value out of the printed program so copied abilities never copy the choice.
    CommanderChosenColor(Option<Color>),
    CreatureTypes(DefiningCreatureTypes),
    /// Characteristic-defining land subtypes in all zones (CR 205.3i / 604.3; e.g. Planar Nexus).
    LandSubtypes {
        subtypes: BTreeSet<crate::land::LandType>,
        keep_existing: bool,
    },
    Colors(BTreeSet<Color>),
    /// Box present expressions to keep non-PT variants compact. This is a
    /// representation requirement from Clippy, not a measured speedup.
    PowerToughness {
        power: Option<Box<NumericExpression>>,
        toughness: Option<Box<NumericExpression>>,
    },
}
impl DefiningPart {
    /// Evaluation bucket of this unconditional self-only component.
    pub fn bucket(&self) -> CharacteristicBucket {
        match self {
            Self::CreatureTypes(_) | Self::LandSubtypes { .. } => CharacteristicBucket::Type,
            Self::CommanderChosenColor(_) | Self::Colors(_) => CharacteristicBucket::Color,
            Self::PowerToughness { .. } => CharacteristicBucket::DefinePT,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
/// Authored defining parts; admission requires nonempty, unique buckets.
pub struct DefiningParts(pub Vec<DefiningPart>);
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharacteristicDefinitionError {
    UnsupportedTypeOperation,
    MixedCopyParts,
    EmptyParts,
    DuplicateBucket,
    ForeignCreatureType,
    UndefinedCreatureTypeSlot,
    ContradictorySelector,
    EmptyPowerToughnessDefinition,
    InvalidKeywordGrant,
}
pub(super) fn validate_buckets(
    buckets: impl Iterator<Item = CharacteristicBucket>,
) -> Result<(), CharacteristicDefinitionError> {
    let mut found = BTreeSet::new();
    for bucket in buckets {
        if !found.insert(bucket) && bucket != CharacteristicBucket::Abilities {
            return Err(CharacteristicDefinitionError::DuplicateBucket);
        }
    }
    if found.is_empty() {
        return Err(CharacteristicDefinitionError::EmptyParts);
    }
    Ok(())
}
pub(super) fn validate_subtypes(
    subtypes: &BTreeSet<CreatureTypeId>,
    vocabulary: &CreatureTypeVocabulary,
) -> Result<(), CharacteristicDefinitionError> {
    if subtypes
        .iter()
        .any(|value| vocabulary.label(*value).is_none())
    {
        return Err(CharacteristicDefinitionError::ForeignCreatureType);
    }
    Ok(())
}
impl PermanentSelector {
    pub fn validate(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), CharacteristicDefinitionError> {
        if !self.required_types.is_disjoint(&self.forbidden_types)
            || !self
                .required_supertypes
                .is_disjoint(&self.forbidden_supertypes)
        {
            return Err(CharacteristicDefinitionError::ContradictorySelector);
        }
        if self.creature_subtype.is_some()
            && self.creature_subtype == self.forbidden_creature_subtype
        {
            return Err(CharacteristicDefinitionError::ContradictorySelector);
        }
        if !self.required_subtypes.is_disjoint(&self.forbidden_subtypes)
            || self.creature_subtype.is_some_and(|ct| {
                self.forbidden_subtypes
                    .contains(&SelectorSubtype::Creature(ct))
            })
            || self.forbidden_creature_subtype.is_some_and(|ct| {
                self.required_subtypes
                    .contains(&SelectorSubtype::Creature(ct))
            })
            || self
                .land_subtype
                .is_some_and(|lt| self.forbidden_subtypes.contains(&SelectorSubtype::Land(lt)))
            || self.artifact_subtype.is_some_and(|at| {
                self.forbidden_subtypes
                    .contains(&SelectorSubtype::Artifact(at))
            })
            || self.planeswalker_subtype.is_some_and(|pw| {
                self.forbidden_subtypes
                    .contains(&SelectorSubtype::Planeswalker(pw))
            })
            || (self.exclude_auras && self.required_subtypes.contains(&SelectorSubtype::Aura))
        {
            return Err(CharacteristicDefinitionError::ContradictorySelector);
        }
        if self.without_counters
            && (self.any_counter
                || self.plus_one_counter
                || self.minus_one_counter
                || self.minimum_plus_one_counters > 0
                || self.required_counter_kind.is_some())
        {
            return Err(CharacteristicDefinitionError::ContradictorySelector);
        }
        if [
            self.creature_subtype,
            self.forbidden_creature_subtype,
            self.controlled_creatures_and_typed_tokens,
        ]
        .into_iter()
        .flatten()
        .chain(self.any_creature_subtypes.iter().copied())
        .chain(
            self.required_subtypes
                .iter()
                .chain(self.any_subtypes.iter())
                .chain(self.forbidden_subtypes.iter())
                .filter_map(|sub| match sub {
                    SelectorSubtype::Creature(ct) => Some(*ct),
                    SelectorSubtype::Land(_)
                    | SelectorSubtype::Artifact(_)
                    | SelectorSubtype::Enchantment(_)
                    | SelectorSubtype::Planeswalker(_)
                    | SelectorSubtype::Spell(_)
                    | SelectorSubtype::Aura => None,
                }),
        )
        .any(|kind| vocabulary.label(kind).is_none())
        {
            return Err(CharacteristicDefinitionError::ForeignCreatureType);
        }
        if self.enchanted_by_controller_aura && self.forbids_enchanted {
            return Err(CharacteristicDefinitionError::ContradictorySelector);
        }
        if let Some(cond) = &self.source_condition {
            cond.validate_static_world(vocabulary)?;
        }
        if let Some(filter) = self.extra_filter.as_deref() {
            filter
                .validate_vocabulary(vocabulary)
                .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
        }
        for branch in &self.any_of {
            branch.validate(vocabulary)?;
        }
        if self.controlled_creatures_and_typed_tokens.is_some()
            && *self
                != (PermanentSelector {
                    controlled_creatures_and_typed_tokens: self
                        .controlled_creatures_and_typed_tokens,
                    ..Self::default()
                })
        {
            return Err(CharacteristicDefinitionError::ContradictorySelector);
        }
        Ok(())
    }
}

/// Finite type-changing effects operate on battlefield objects only.
pub(super) fn validate_battlefield_types(
    operation: &TypeOperation,
) -> Result<(), CharacteristicDefinitionError> {
    let values = match operation {
        TypeOperation::Keep => return Ok(()),
        TypeOperation::Add(values) | TypeOperation::Remove(values) | TypeOperation::Set(values) => {
            values
        }
    };
    if values
        .iter()
        .any(|value| matches!(value, CardType::Sorcery))
    {
        return Err(CharacteristicDefinitionError::UnsupportedTypeOperation);
    }
    Ok(())
}
impl ResolvedParts {
    /// True when any part in this resolved continuous effect may apply to spells on the stack
    /// (e.g. granted keywords like deathtouch/lifelink/devour, color/text/type/name changes).
    pub(crate) fn allows_stack(&self) -> bool {
        self.0.iter().any(|part| {
            matches!(
                part,
                ResolvedPart::Abilities(_)
                    | ResolvedPart::CompoundAbilities(_)
                    | ResolvedPart::Color(_)
                    | ResolvedPart::Text(_)
                    | ResolvedPart::WordTextChange(_)
                    | ResolvedPart::Type(_)
                    | ResolvedPart::TypeWithSubtypes { .. }
                    | ResolvedPart::Names(_)
                    | ResolvedPart::GrantStatic(_)
                    | ResolvedPart::GrantRestriction(_)
                    | ResolvedPart::GrantTrigger(_)
            )
        })
    }

    pub fn validate(&self) -> Result<(), CharacteristicDefinitionError> {
        for part in &self.0 {
            if let ResolvedPart::Abilities(change) = part {
                change.validate_grants()?;
            }
            if let ResolvedPart::Type(change) = part {
                validate_battlefield_types(&change.types)?;
            }
        }
        if self.0.len() != 1
            && self
                .0
                .iter()
                .any(|part| matches!(part, ResolvedPart::Copy(_)))
        {
            return Err(CharacteristicDefinitionError::MixedCopyParts);
        }
        if self
            .0
            .iter()
            .filter(|part| matches!(part, ResolvedPart::Abilities(_)))
            .count()
            > 1
        {
            return Err(CharacteristicDefinitionError::DuplicateBucket);
        }
        validate_buckets(self.0.iter().map(ResolvedPart::bucket))
    }
}
impl ResolvedPartsSpec {
    pub fn validate(
        &self,
        vocabulary: &CreatureTypeVocabulary,
        defined_slots: &BTreeSet<CreatureTypeSlot>,
    ) -> Result<(), CharacteristicDefinitionError> {
        if self
            .0
            .iter()
            .filter(|part| matches!(part, ResolvedPartSpec::Abilities(_)))
            .count()
            > 1
        {
            return Err(CharacteristicDefinitionError::DuplicateBucket);
        }
        validate_buckets(self.0.iter().map(ResolvedPartSpec::bucket))?;
        for part in &self.0 {
            if matches!(
                part,
                ResolvedPartSpec::BlockingRestriction(
                    BlockingRestriction::BlockerPowerAtLeastSource
                        | BlockingRestriction::BlockerPowerAtLeastPowerOf(_)
                        | BlockingRestriction::CannotBlockObject(_)
                )
            ) {
                return Err(CharacteristicDefinitionError::UnsupportedTypeOperation);
            }
            if let ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::OnlyBlockedBySubtype(kind)
                | BlockingRestriction::CannotBlockSubtype(kind)
                | BlockingRestriction::CannotBeBlockedBySubtype(kind),
            ) = part
            {
                validate_subtypes(&BTreeSet::from([*kind]), vocabulary)?;
            }
            if let ResolvedPartSpec::BlockingRestriction(
                BlockingRestriction::CannotBlockMatching(filter, _)
                | BlockingRestriction::CannotBeBlockedByMatching(filter)
                | BlockingRestriction::OnlyBlockedByMatching(filter)
                | BlockingRestriction::CanBlockOnlyMatching(filter)
                | BlockingRestriction::CannotAttackUnlessDefenderControls(filter)
                | BlockingRestriction::MustBeBlockedByMatching { filter, .. },
            ) = part
            {
                filter
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
            }
            if let ResolvedPartSpec::CombatDeclarationTax(tax) = part {
                if let Some(filter) = tax.opposing_filter.as_deref() {
                    filter
                        .validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                }
                if let Some(expr) = tax.generic_mana.as_ref() {
                    expr.validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                }
                if let Some(expr) = tax.life.as_ref() {
                    expr.validate_vocabulary(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                }
            }
            if let ResolvedPartSpec::GrantStatic(ability) = part {
                super::world_eval::validate_granted_static_ability(ability, vocabulary)?;
            }
            if let ResolvedPartSpec::GrantZoneReplacement {
                ability: replacement,
                ..
            } = part
                && let crate::program::ZoneReplacementSubject::Matching { filter, .. } =
                    &replacement.subject
            {
                filter
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
            }
            if let ResolvedPartSpec::Abilities(change) = part {
                for trigger in &change.granted_triggers {
                    trigger
                        .validate_body(vocabulary)
                        .map_err(|_| CharacteristicDefinitionError::InvalidKeywordGrant)?;
                }
                change.validate_grants()?;
            }
            if let ResolvedPartSpec::Text(change) = part {
                for word in [change.from, change.to] {
                    match word {
                        CreatureTypeWord::Literal(value) if vocabulary.label(value).is_none() => {
                            return Err(CharacteristicDefinitionError::ForeignCreatureType);
                        }
                        CreatureTypeWord::Chosen(slot) if !defined_slots.contains(&slot) => {
                            return Err(CharacteristicDefinitionError::UndefinedCreatureTypeSlot);
                        }
                        CreatureTypeWord::Literal(_) | CreatureTypeWord::Chosen(_) => {}
                    }
                }
            }
            if let ResolvedPartSpec::GrantTrigger(trigger) = part {
                trigger
                    .validate_body(vocabulary)
                    .map_err(|_| CharacteristicDefinitionError::InvalidKeywordGrant)?;
            }
            if let ResolvedPartSpec::InheritAbilitiesFrom { donor, .. } = part {
                donor
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
            }
            if let ResolvedPartSpec::DynamicProtection(DynamicProtectionKind::ColorsOf(query)) =
                part
            {
                query
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
            }
            if let ResolvedPartSpec::GrantActivated(ability)
            | ResolvedPartSpec::GrantActivatedRestricted { ability, .. }
            | ResolvedPartSpec::GrantLoyalty { ability, .. } = part
            {
                if let ResolvedPartSpec::GrantActivatedRestricted {
                    restriction,
                    extra_costs,
                    cost_reduction,
                    ..
                } = part
                {
                    if let Some(restriction) = restriction {
                        restriction
                            .validate(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::InvalidKeywordGrant)?;
                    }
                    for extra in extra_costs {
                        extra
                            .validate(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::InvalidKeywordGrant)?;
                    }
                    if let Some(reduction) = cost_reduction {
                        reduction
                            .validate_vocabulary(vocabulary)
                            .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
                    }
                }
                if !ability.mana_cost.valid() {
                    return Err(CharacteristicDefinitionError::InvalidKeywordGrant);
                }
                let body_context = match ability.source_cost {
                    crate::activated::SourceCost::SacrificeSelected {
                        filter:
                            crate::activated::SelectedSacrificeFilter::Creature
                            | crate::activated::SelectedSacrificeFilter::OtherCreature
                            | crate::activated::SelectedSacrificeFilter::Subtype(_),
                        count: 1,
                        from_graveyard: false,
                        ..
                    }
                    | crate::activated::SourceCost::PayLife {
                        sacrifice:
                            Some(
                                crate::activated::SelectedSacrificeFilter::Creature
                                | crate::activated::SelectedSacrificeFilter::OtherCreature,
                            ),
                        ..
                    } => crate::program::BodyContext::SacrificedCreature,
                    crate::activated::SourceCost::SacrificeSelected {
                        filter: crate::activated::SelectedSacrificeFilter::Matching(filter),
                        count: 1,
                        from_graveyard: false,
                        ..
                    } if filter.guarantees_creature() => {
                        crate::program::BodyContext::SacrificedCreature
                    }
                    crate::activated::SourceCost::PayLife {
                        sacrifice: Some(crate::activated::SelectedSacrificeFilter::Matching(filter)),
                        ..
                    } if filter.guarantees_creature() => {
                        crate::program::BodyContext::SacrificedCreature
                    }
                    crate::activated::SourceCost::PayLife {
                        sacrifice: Some(_), ..
                    }
                    | crate::activated::SourceCost::SacrificeSelected {
                        count: 1,
                        from_graveyard: false,
                        ..
                    } => crate::program::BodyContext::SacrificedPermanent,
                    _ => crate::program::BodyContext::ACTIVATED,
                };
                ability
                    .body
                    .validate_in(vocabulary, body_context)
                    .map_err(|_| CharacteristicDefinitionError::InvalidKeywordGrant)?;
            }
            if let ResolvedPartSpec::Type(change)
            | ResolvedPartSpec::TypeWithSubtypes { base: change, .. } = part
            {
                validate_battlefield_types(&change.types)?;
                match &change.subtypes {
                    SubtypeOperation::Keep => {}
                    SubtypeOperation::Remove(values)
                    | SubtypeOperation::Add(InstructionSubtypeOperand::Literal(values))
                    | SubtypeOperation::Set(InstructionSubtypeOperand::Literal(values)) => {
                        validate_subtypes(values, vocabulary)?
                    }
                    SubtypeOperation::Add(InstructionSubtypeOperand::Chosen(slot))
                    | SubtypeOperation::Set(InstructionSubtypeOperand::Chosen(slot)) => {
                        if !defined_slots.contains(slot) {
                            return Err(CharacteristicDefinitionError::UndefinedCreatureTypeSlot);
                        }
                    }
                }
            }
            if let ResolvedPartSpec::SetPower(expr) | ResolvedPartSpec::SetToughness(expr) = part {
                expr.validate_vocabulary(vocabulary)
                    .map_err(|_| CharacteristicDefinitionError::ForeignCreatureType)?;
            }
        }
        Ok(())
    }
    /// Materialize cursor locals into owned literal data before allocating a
    /// resolved record. Bind player operands to the actual resolving controller
    /// and target owner. No cursor reference survives this call.
    ///
    /// # Errors
    /// Returns `MissingChosenCreatureType` when a required local was not bound.
    /// The enclosing executor validates participant membership and definitions.
    pub fn materialize(
        &self,
        values: &BTreeMap<CreatureTypeSlot, CreatureTypeId>,
        resolving_controller: SeatId,
        target_owner: SeatId,
    ) -> Result<ResolvedParts, CharacteristicInvariantError> {
        self.materialize_with_eval(values, resolving_controller, target_owner, |_| {
            Err(CharacteristicInvariantError::NoEligibleComponent)
        })
    }
    /// Materialize cursor locals and dynamic value expressions at resolution time (CR 611.2c).
    ///
    /// # Errors
    /// Returns an invariant error when a required local or dynamic expression cannot be resolved.
    pub fn materialize_with_eval<F>(
        &self,
        values: &BTreeMap<CreatureTypeSlot, CreatureTypeId>,
        resolving_controller: SeatId,
        target_owner: SeatId,
        eval: F,
    ) -> Result<ResolvedParts, CharacteristicInvariantError>
    where
        F: FnMut(&crate::program::ValueExpr) -> Result<RulesInteger, CharacteristicInvariantError>,
    {
        self.materialize_with_source_and_eval(
            values,
            resolving_controller,
            target_owner,
            None,
            eval,
        )
    }
    /// Materialize cursor locals, source-relative restrictions, and dynamic value expressions at resolution time (CR 611.2c).
    ///
    /// # Errors
    /// Returns an invariant error when a required local, source object, or dynamic expression cannot be resolved.
    pub fn materialize_with_source_and_eval<F>(
        &self,
        values: &BTreeMap<CreatureTypeSlot, CreatureTypeId>,
        resolving_controller: SeatId,
        target_owner: SeatId,
        source_object: Option<ObjectId>,
        eval: F,
    ) -> Result<ResolvedParts, CharacteristicInvariantError>
    where
        F: FnMut(&crate::program::ValueExpr) -> Result<RulesInteger, CharacteristicInvariantError>,
    {
        self.materialize_full(
            values,
            resolving_controller,
            target_owner,
            source_object,
            None,
            None,
            &[],
            None,
            None,
            eval,
        )
    }
    /// Full materialization including resolution-chosen color, basic land type, opponent set, subject object, and exec env.
    #[allow(clippy::too_many_arguments)]
    pub fn materialize_full<F>(
        &self,
        values: &BTreeMap<CreatureTypeSlot, CreatureTypeId>,
        resolving_controller: SeatId,
        target_owner: SeatId,
        source_object: Option<ObjectId>,
        chosen_color: Option<Color>,
        chosen_basic_land_type: Option<crate::land::BasicLandType>,
        opponents: &[SeatId],
        subject_object: Option<ObjectId>,
        env: Option<&crate::toolbox::ExecEnv>,
        mut eval: F,
    ) -> Result<ResolvedParts, CharacteristicInvariantError>
    where
        F: FnMut(&crate::program::ValueExpr) -> Result<RulesInteger, CharacteristicInvariantError>,
    {
        self.0
            .iter()
            .map(|part| {
                Ok(match part {
                    ResolvedPartSpec::Names(change) => ResolvedPart::Names(change.clone()),
                    ResolvedPartSpec::Color(change) => ResolvedPart::Color(change.clone()),
                    ResolvedPartSpec::ChosenColor { add } => {
                        let c = chosen_color
                            .ok_or(CharacteristicInvariantError::NoEligibleComponent)?;
                        let set = BTreeSet::from([c]);
                        ResolvedPart::Color(if *add {
                            ColorOperation::Add(set)
                        } else {
                            ColorOperation::Set(set)
                        })
                    }
                    ResolvedPartSpec::BoundColors { binding, add } => {
                        let mask = env
                            .and_then(|e| e.colors(*binding))
                            .unwrap_or(crate::program::ColorMask::EMPTY);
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
                        ResolvedPart::Color(if *add {
                            ColorOperation::Add(set)
                        } else {
                            ColorOperation::Set(set)
                        })
                    }
                    ResolvedPartSpec::BoundCardName(binding) => {
                        let raw = env
                            .and_then(|e| {
                                e.card_name(*binding)
                                    .or_else(|| e.text(*binding))
                                    .map(str::trim)
                            })
                            .filter(|s| !s.is_empty())
                            .ok_or(CharacteristicInvariantError::NoEligibleComponent)?;
                        let name = spellwake_contracts::names::EnglishCardName::new(raw.to_owned())
                            .map_err(|_| CharacteristicInvariantError::NoEligibleComponent)?;
                        ResolvedPart::Names(NameOperation::Set(ObjectNames::single(name)))
                    }
                    ResolvedPartSpec::ChosenBasicLandType { add } => {
                        let lt = chosen_basic_land_type
                            .ok_or(CharacteristicInvariantError::NoEligibleComponent)?;
                        let set = BTreeSet::from([lt.land_type()]);
                        ResolvedPart::Type(TypeChange {
                            supertypes: TypeOperation::Keep,
                            types: TypeOperation::Keep,
                            subtypes: SubtypeOperation::Keep,
                            land_subtypes: if *add {
                                SubtypeOperation::Add(set)
                            } else {
                                SubtypeOperation::Set(set)
                            },
                        })
                    }
                    ResolvedPartSpec::DynamicProtection(kind) => {
                        let mut ab = AbilityChange::default();
                        if matches!(kind, DynamicProtectionKind::EachOpponent) {
                            for &opp in opponents {
                                ab.granted_keywords.insert(KeywordAbility::ProtectionFrom(
                                    ProtectionFromQuality::Player(opp),
                                ));
                            }
                        }
                        ResolvedPart::Abilities(ab)
                    }
                    ResolvedPartSpec::CannotBeTargetedByColors(mask) => {
                        ResolvedPart::CannotBeTargetedByColors(*mask)
                    }
                    ResolvedPartSpec::CannotBeTargetedBySpellsOfColors(mask) => {
                        ResolvedPart::CannotBeTargetedBySpellsOfColors(*mask)
                    }
                    ResolvedPartSpec::CannotBeTargetedByOpponents => {
                        ResolvedPart::CannotBeTargetedByPlayers(opponents.iter().copied().collect())
                    }
                    ResolvedPartSpec::MustBlockSubject(_) => {
                        let target_id = subject_object
                            .ok_or(CharacteristicInvariantError::NoEligibleComponent)?;
                        ResolvedPart::BlockingRestriction(BlockingRestriction::MustBlockObject(
                            target_id,
                        ))
                    }
                    ResolvedPartSpec::Text(change) => ResolvedPart::Text(CreatureTypeTextChange {
                        from: materialize_word(change.from, values)?,
                        to: materialize_word(change.to, values)?,
                    }),
                    ResolvedPartSpec::WordTextChange(spec) => {
                        let env = env.ok_or(CharacteristicInvariantError::NoEligibleComponent)?;
                        let read_color = |id: crate::toolbox::BindingId| match env.get(id) {
                            Some(crate::toolbox::ExecValue::Colors(mask)) => Color::ALL
                                .into_iter()
                                .find(|&c| mask.contains(c))
                                .ok_or(CharacteristicInvariantError::NoEligibleComponent),
                            _ => Err(CharacteristicInvariantError::NoEligibleComponent),
                        };
                        let read_basic_land = |id: crate::toolbox::BindingId| match env.get(id) {
                            Some(crate::toolbox::ExecValue::CardName(name)) => {
                                match name.as_str() {
                                    "Plains" => Ok(crate::land::BasicLandType::Plains),
                                    "Island" => Ok(crate::land::BasicLandType::Island),
                                    "Swamp" => Ok(crate::land::BasicLandType::Swamp),
                                    "Mountain" => Ok(crate::land::BasicLandType::Mountain),
                                    "Forest" => Ok(crate::land::BasicLandType::Forest),
                                    _ => Err(CharacteristicInvariantError::NoEligibleComponent),
                                }
                            }
                            _ => Err(CharacteristicInvariantError::NoEligibleComponent),
                        };
                        let change = match *spec {
                            WordTextChangeSpec::Color { from, to } => WordTextChange::Color {
                                from: read_color(from)?,
                                to: read_color(to)?,
                            },
                            WordTextChangeSpec::BasicLandType { from, to } => {
                                WordTextChange::BasicLandType {
                                    from: read_basic_land(from)?,
                                    to: read_basic_land(to)?,
                                }
                            }
                            WordTextChangeSpec::SwapPlusMinus => WordTextChange::SwapPlusMinus,
                            WordTextChangeSpec::AdjustNumber {
                                delta_binding,
                                magnitude,
                            } => {
                                let mag = magnitude.unsigned_abs().min(127) as i8;
                                let delta = match env.get(delta_binding) {
                                    Some(crate::toolbox::ExecValue::Int(n)) => {
                                        let zero = spellwake_contracts::RulesInteger::from(0);
                                        if *n < zero {
                                            -(zero.minus(n).to_usize().unwrap_or(1).min(127) as i8)
                                        } else {
                                            n.to_usize().unwrap_or(1).min(127) as i8
                                        }
                                    }
                                    Some(crate::toolbox::ExecValue::OptionIndex(0)) => mag,
                                    Some(crate::toolbox::ExecValue::OptionIndex(1)) => -mag,
                                    _ => mag,
                                };
                                WordTextChange::AdjustNumber { delta }
                            }
                            WordTextChangeSpec::AdjustNumberFixed { delta } => {
                                WordTextChange::AdjustNumber { delta }
                            }
                        };
                        ResolvedPart::WordTextChange(change)
                    }
                    ResolvedPartSpec::Control(recipient) => {
                        ResolvedPart::Control(match recipient {
                            ControlRecipient::ResolvingController => resolving_controller,
                            ControlRecipient::TargetOwner => target_owner,
                        })
                    }
                    ResolvedPartSpec::Type(change) => ResolvedPart::Type(TypeChange {
                        land_subtypes: change.land_subtypes.clone(),
                        supertypes: change.supertypes.clone(),
                        types: change.types.clone(),
                        subtypes: match &change.subtypes {
                            SubtypeOperation::Keep => SubtypeOperation::Keep,
                            SubtypeOperation::Remove(set) => SubtypeOperation::Remove(set.clone()),
                            SubtypeOperation::Add(operand) => {
                                SubtypeOperation::Add(materialize_subtype(operand, values)?)
                            }
                            SubtypeOperation::Set(operand) => {
                                SubtypeOperation::Set(materialize_subtype(operand, values)?)
                            }
                        },
                    }),
                    ResolvedPartSpec::TypeWithSubtypes {
                        base: change,
                        artifact_subtypes,
                        enchantment_subtypes,
                    } => ResolvedPart::TypeWithSubtypes {
                        base: TypeChange {
                            land_subtypes: change.land_subtypes.clone(),
                            supertypes: change.supertypes.clone(),
                            types: change.types.clone(),
                            subtypes: match &change.subtypes {
                                SubtypeOperation::Keep => SubtypeOperation::Keep,
                                SubtypeOperation::Remove(set) => {
                                    SubtypeOperation::Remove(set.clone())
                                }
                                SubtypeOperation::Add(operand) => {
                                    SubtypeOperation::Add(materialize_subtype(operand, values)?)
                                }
                                SubtypeOperation::Set(operand) => {
                                    SubtypeOperation::Set(materialize_subtype(operand, values)?)
                                }
                            },
                        },
                        artifact_subtypes: artifact_subtypes.clone(),
                        enchantment_subtypes: enchantment_subtypes.clone(),
                    },
                    ResolvedPartSpec::GrantTrigger(trigger) => {
                        fn bind_grantor(event: &mut crate::program::TriggerEvent, grantor: SeatId) {
                            match event {
                                crate::program::TriggerEvent::DealsDamage { recipient, .. }
                                | crate::program::TriggerEvent::DealsNoncombatDamage {
                                    recipient,
                                    ..
                                }
                                | crate::program::TriggerEvent::DealsExcessDamage {
                                    recipient,
                                    ..
                                } => {
                                    if matches!(
                                        recipient,
                                        crate::program::DamageTriggerRecipient::Grantor(None)
                                    ) {
                                        *recipient =
                                            crate::program::DamageTriggerRecipient::Grantor(Some(
                                                grantor,
                                            ));
                                    }
                                }
                                crate::program::TriggerEvent::AnyOf(events) => {
                                    for sub in events {
                                        bind_grantor(sub, grantor);
                                    }
                                }
                                _ => {}
                            }
                        }
                        let mut bound = trigger.clone();
                        bind_grantor(&mut bound.condition.event, resolving_controller);
                        ResolvedPart::GrantTrigger(bound)
                    }
                    ResolvedPartSpec::GrantActivated(ability) => {
                        ResolvedPart::GrantActivated(ability.clone())
                    }
                    ResolvedPartSpec::GrantActivatedRestricted {
                        ability,
                        restriction,
                        extra_costs,
                        hybrid_symbols,
                        cost_reduction,
                    } => ResolvedPart::GrantActivatedRestricted {
                        ability: ability.clone(),
                        restriction: restriction.clone(),
                        extra_costs: extra_costs.clone(),
                        hybrid_symbols: hybrid_symbols.clone(),
                        cost_reduction: cost_reduction.clone(),
                    },
                    ResolvedPartSpec::GrantLoyalty {
                        ability,
                        loyalty,
                        variable_loyalty,
                    } => ResolvedPart::GrantLoyalty {
                        ability: ability.clone(),
                        loyalty: *loyalty,
                        variable_loyalty: *variable_loyalty,
                    },
                    ResolvedPartSpec::GrantAnyColorMana => ResolvedPart::GrantAnyColorMana,
                    ResolvedPartSpec::ExtraPowerUpActivation => {
                        ResolvedPart::ExtraPowerUpActivation
                    }
                    ResolvedPartSpec::GrantFixedColorMana(color) => {
                        ResolvedPart::GrantFixedColorMana(*color)
                    }
                    ResolvedPartSpec::GrantMana(output) => ResolvedPart::GrantMana(output.clone()),
                    ResolvedPartSpec::InheritAbilitiesFrom { .. } => {
                        // Expanded into concrete GrantActivated / GrantTrigger / GrantMana parts
                        // by `EffectWindow::materialize_resolved_parts` before calling `materialize_full`.
                        ResolvedPart::Abilities(AbilityChange::default())
                    }
                    ResolvedPartSpec::SetPT(pair) => ResolvedPart::SetPT(pair.clone()),
                    ResolvedPartSpec::Abilities(change) => {
                        let mut resolved = change.clone();
                        if let Some(c) = chosen_color
                            && resolved
                                .granted_keywords
                                .remove(&KeywordAbility::HexproofFrom(HexproofQuality::ChosenColor))
                        {
                            resolved
                                .granted_keywords
                                .insert(KeywordAbility::HexproofFrom(HexproofQuality::Color(c)));
                        }
                        if resolved.grant_chosen_landwalk
                            == Some(ChosenLandwalkSource::ResolutionChosenBasicLandType)
                        {
                            if let Some(lt) = chosen_basic_land_type {
                                resolved
                                    .granted_keywords
                                    .insert(ChosenLandwalkSource::keyword_for_basic(lt));
                            }
                            resolved.grant_chosen_landwalk = None;
                        }
                        ResolvedPart::Abilities(resolved)
                    }
                    ResolvedPartSpec::BlockingRestriction(
                        BlockingRestriction::CannotBlockSource,
                    ) => {
                        let source_id = source_object
                            .ok_or(CharacteristicInvariantError::NoEligibleComponent)?;
                        ResolvedPart::BlockingRestriction(BlockingRestriction::CannotBlockObject(
                            source_id,
                        ))
                    }
                    ResolvedPartSpec::BlockingRestriction(BlockingRestriction::MustBlockSource) => {
                        let source_id = source_object
                            .ok_or(CharacteristicInvariantError::NoEligibleComponent)?;
                        ResolvedPart::BlockingRestriction(BlockingRestriction::MustBlockObject(
                            source_id,
                        ))
                    }
                    ResolvedPartSpec::BlockingRestriction(
                        BlockingRestriction::CannotBeBlockedBySource,
                    ) => {
                        let source_id = source_object
                            .ok_or(CharacteristicInvariantError::NoEligibleComponent)?;
                        ResolvedPart::BlockingRestriction(
                            BlockingRestriction::CannotBeBlockedByObject(source_id),
                        )
                    }
                    ResolvedPartSpec::BlockingRestriction(
                        BlockingRestriction::CannotAttackSourceController,
                    ) => ResolvedPart::BlockingRestriction(
                        BlockingRestriction::CannotAttackPlayer(resolving_controller),
                    ),
                    ResolvedPartSpec::CannotAttackResolvingPlayer(_) => {
                        ResolvedPart::BlockingRestriction(BlockingRestriction::CannotAttackPlayer(
                            resolving_controller,
                        ))
                    }
                    ResolvedPartSpec::OnlyBlockedByFlyingOrBoundPile { .. } => {
                        return Err(CharacteristicInvariantError::NoEligibleComponent);
                    }
                    ResolvedPartSpec::BlockingRestriction(
                        BlockingRestriction::CannotBlockMatching(filter, None),
                    ) => {
                        ResolvedPart::BlockingRestriction(BlockingRestriction::CannotBlockMatching(
                            *filter,
                            Some(resolving_controller),
                        ))
                    }
                    ResolvedPartSpec::BlockingRestriction(value) => {
                        ResolvedPart::BlockingRestriction(value.clone())
                    }
                    ResolvedPartSpec::CombatDeclarationTax(tax) => {
                        let mut resolved = (**tax).clone();
                        resolved.tax_controller = Some(resolving_controller);
                        resolved.tax_source = source_object;
                        if let Some(expr) = resolved.generic_mana.as_ref()
                            && expr.is_chosen_x()
                        {
                            resolved.generic_mana =
                                Some(crate::program::ValueExpr::Literal(eval(expr)?));
                        }
                        if let Some(expr) = resolved.life.as_ref()
                            && expr.is_chosen_x()
                        {
                            resolved.life = Some(crate::program::ValueExpr::Literal(eval(expr)?));
                        }
                        ResolvedPart::CombatDeclarationTax(Box::new(resolved))
                    }
                    ResolvedPartSpec::GrantStatic(ability) => {
                        ResolvedPart::GrantStatic(ability.clone())
                    }
                    ResolvedPartSpec::GrantZoneReplacement { ability, extra } => {
                        ResolvedPart::GrantZoneReplacement {
                            ability: ability.clone(),
                            extra: extra.clone(),
                        }
                    }
                    ResolvedPartSpec::ModifyPT(pair) => ResolvedPart::ModifyPT(pair.clone()),
                    ResolvedPartSpec::ModifyPTHalf {
                        power_halves,
                        toughness_halves,
                    } => ResolvedPart::ModifyPTHalf {
                        power_halves: power_halves.clone(),
                        toughness_halves: toughness_halves.clone(),
                    },
                    ResolvedPartSpec::ModifyPTExpr { power, toughness } => {
                        ResolvedPart::ModifyPT(PowerToughness {
                            power: eval(power)?,
                            toughness: eval(toughness)?,
                        })
                    }
                    ResolvedPartSpec::SetPTExpr { power, toughness } => {
                        ResolvedPart::SetPT(PowerToughness {
                            power: eval(power)?,
                            toughness: eval(toughness)?,
                        })
                    }
                    ResolvedPartSpec::SetPower(power) => ResolvedPart::SetPower(eval(power)?),
                    ResolvedPartSpec::SetToughness(toughness) => {
                        ResolvedPart::SetToughness(eval(toughness)?)
                    }
                    ResolvedPartSpec::SwitchPT => ResolvedPart::SwitchPT,
                })
            })
            .collect::<Result<Vec<_>, _>>()
            .map(|mut parts| {
                parts.sort_by_key(ResolvedPart::bucket);
                ResolvedParts(parts)
            })
    }
}
fn materialize_word(
    word: CreatureTypeWord,
    values: &BTreeMap<CreatureTypeSlot, CreatureTypeId>,
) -> Result<CreatureTypeId, CharacteristicInvariantError> {
    match word {
        CreatureTypeWord::Literal(value) => Ok(value),
        CreatureTypeWord::Chosen(slot) => values.get(&slot).copied().ok_or(
            CharacteristicInvariantError::MissingChosenCreatureType(slot),
        ),
    }
}
fn materialize_subtype(
    operand: &InstructionSubtypeOperand,
    values: &BTreeMap<CreatureTypeSlot, CreatureTypeId>,
) -> Result<BTreeSet<CreatureTypeId>, CharacteristicInvariantError> {
    match operand {
        InstructionSubtypeOperand::Literal(values) => Ok(values.clone()),
        InstructionSubtypeOperand::Chosen(slot) => values
            .get(slot)
            .map(|value| BTreeSet::from([*value]))
            .ok_or(CharacteristicInvariantError::MissingChosenCreatureType(
                *slot,
            )),
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedContinuousEffect {
    pub id: ContinuousEffectId,
    pub timestamp: CharacteristicTimestamp,
    pub creator: StackEntryId,
    pub affected: BTreeSet<ObjectId>,
    /// Physical card identities tracked across zone changes for `ResolvedDuration::Perpetually`.
    pub perpetual_cards: BTreeSet<CardId>,
    pub parts: ResolvedParts,
    pub duration: ResolvedDuration,
    /// Optional watched permanent for target-bound durations (`WhileTargetTapped`,
    /// `WhileTargetHasCounter`, `WhileTargetEnchanted`) when the watched object differs
    /// from the affected object (for example Zygon Infiltrator). When `None`, each
    /// affected object is watched individually.
    pub condition_object: Option<ObjectId>,
    /// Optional trigger-bound related player for `ResolvedDuration::WhileCondition` (e.g. Garland, Royal Kidnapper).
    pub related_player: Option<SeatId>,
    /// Optional trigger-bound subject object for `ResolvedDuration::WhileCondition`.
    pub trigger_subject: Option<ObjectId>,
    /// Controller of the resolving spell or ability that created this continuous effect (CR 109.5).
    pub creator_controller: Option<SeatId>,
}
/// Duration-scoped battlefield static ability installed by a resolving spell or ability (CR 611.2a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemporaryBattlefieldStatic {
    pub id: u64,
    pub controller: SeatId,
    pub source_object: Option<ObjectId>,
    pub timestamp: CharacteristicTimestamp,
    pub duration: ResolvedDuration,
    pub ability: StaticContinuousAbility,
    /// Optional resolution-locked set of affected objects (CR 611.2c).
    pub locked_objects: Option<BTreeSet<ObjectId>>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharacteristicsError {
    EffectIdentityExhausted,
    TimestampExhausted,
    WorldTenureExhausted,
    InvalidInitialWorldCohorts,
    InvalidCounterPlacement,
    InvalidInitialBattlefieldOrder,
    InitialBattlefieldAlreadyRegistered,
    DuplicateBattlefieldTimestamp,
    UnsupportedTimestampProducer,
    InvalidParts(CharacteristicDefinitionError),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CharacteristicInvariantError {
    MissingDefinition(ObjectId),
    MissingBattlefieldTimestamp(ObjectId),
    MissingBattlefieldController(ObjectId),
    DuplicateTimestamp(CharacteristicTimestamp),
    MissingChosenCreatureType(CreatureTypeSlot),
    InvalidResolvedParts(ContinuousEffectId),
    InvalidStaticParts(ObjectId),
    NoEligibleComponent,
    MissingWorldTenure(ObjectId),
    UnexpectedWorldTenure(ObjectId),
}
/// One cohort of objects that most recently gained World at the same actual cut.
/// Ordering is uninterrupted World tenure, independent of effect/object timestamps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct WorldTenure(pub(super) u64);
impl WorldTenure {
    /// Monotonic cohort ordinal within this game's existing characteristic owner.
    pub fn sequence(self) -> u64 {
        self.0
    }
}
/// Actual membership changes at one published cut; retained Worlds emit no change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorldTenureChange {
    Gained {
        object: ObjectId,
        tenure: WorldTenure,
    },
    Lost {
        object: ObjectId,
        tenure: WorldTenure,
    },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DefinedCharacteristics {
    /// Mana value of the current copiable definition, with X equal to zero.
    pub mana_value: RulesInteger,
    /// Colored symbols in the copiable mana cost, independent of color indicators and color effects.
    pub colored_mana_symbols: BTreeMap<Color, RulesInteger>,
    /// Total colored mana symbols counting each hybrid symbol once (CR 107.4e) and combining split faces (CR 709.4b).
    pub total_colored_mana_symbols: RulesInteger,
    /// Copiable printed loyalty used by the battlefield entry replacement.
    pub printed_loyalty: Option<RulesInteger>,
    /// Whether this planeswalker's printed loyalty is `{X}` (enters with `chosen_x` loyalty counters, CR 306.5b).
    pub loyalty_is_x: bool,
    /// Whether this planeswalker's printed loyalty is `*` (enters with 0 base loyalty, set by entry replacement or CDA).
    pub loyalty_is_star: bool,
    pub printed_defense: Option<RulesInteger>,
    pub names: spellwake_contracts::names::ObjectNames,
    pub supertypes: BTreeSet<Supertype>,
    pub types: BTreeSet<CardType>,
    pub creature_subtypes: BTreeSet<CreatureTypeId>,
    pub land_subtypes: BTreeSet<LandType>,
    pub spell_subtypes: BTreeSet<crate::program::SpellSubtype>,
    pub artifact_subtypes: BTreeSet<crate::program::ArtifactSubtype>,
    pub enchantment_subtypes: BTreeSet<crate::program::EnchantmentSubtype>,
    pub planeswalker_subtypes: BTreeSet<crate::program::PlaneswalkerSubtype>,
    pub planar_subtypes: BTreeSet<crate::program::PlanarSubtype>,
    pub colors: BTreeSet<Color>,
    /// Non-WUBRG Un-set colors (e.g. Pink, Gold) carried on the copiable definition.
    pub extra_colors: BTreeSet<super::ExtraColor>,
    pub printed_pt: Option<PrintedPowerToughness>,
    /// Whether this object's copiable definition has an Adventure alternative face (CR 715).
    pub has_adventure: bool,
    pub has_x_in_cost: bool,
    pub has_phyrexian_in_cost: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PrintedAbilityKind {
    Mana(ManaAbilityId),
    Activated(ActivatedAbilityId),
    Triggered(TriggeredAbilityId),
    Continuous(StaticAbilityId),
    ZoneReplacement(crate::program::ZoneReplacementAbilityId),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PrintedAbilityIdentity {
    pub source: ObjectId,
    pub card: Option<CardId>,
    pub kind: PrintedAbilityKind,
}
/// Current surviving printed definition identities after layer 6. Exact ability
/// lookup uses this roster and the evaluated printed text; stack entries and
/// waiting trigger captures own their bodies independently of later changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintedAbilityRoster {
    pub attack_requirement: Option<crate::program::AttackRequirement>,
    pub additional_attack_requirements: Vec<crate::program::AttackRequirement>,
    pub combat_limits: crate::program::CombatDeclarationLimits,
    /// Surviving printed entry-status replacement.
    pub entry_tap: Option<crate::land::EntryTap>,
    /// Whether the printed counter abilities still apply as the permanent enters.
    pub entry_counter_abilities: bool,
    /// Surviving face-up special-action permissions.
    pub face_up: Vec<usize>,
    /// Currently surviving replacement definitions, never inferred from retained text.
    pub zone_replacements: Vec<crate::program::ZoneReplacementAbilityId>,
    /// Whether printed non-activated cast/zone abilities (flashback, escape, disturb, aftermath,
    /// mayhem, harmonize, foretell, graveyard self-cast) were removed in Layer 6 (CR 613.1f).
    pub cast_abilities_removed: bool,
    /// True when a Layer 6 ability-removing effect (e.g. Dress Down / Humility) removed all
    /// abilities, including intrinsic subtype abilities like Saga CR 714.3a (distinguished from
    /// CR 305.7 Layer 4 basic land type overwrites like Blood Moon which only strip rules text).
    pub layer6_all_removed: bool,
    pub source: ObjectId,
    pub card: Option<CardId>,
    pub mana: Vec<ManaAbilityId>,
    pub activated: Vec<ActivatedAbilityId>,
    pub triggered: Vec<TriggeredAbilityId>,
    pub continuous: Option<StaticAbilityId>,
    pub additional_battlefield_abilities: Vec<StaticAbilityId>,
}
impl PrintedAbilityRoster {
    pub(crate) fn empty_emblem(source: ObjectId) -> Self {
        Self {
            attack_requirement: None,
            additional_attack_requirements: Vec::new(),
            combat_limits: crate::program::CombatDeclarationLimits::default(),
            entry_tap: None,
            entry_counter_abilities: false,
            face_up: Vec::new(),
            zone_replacements: Vec::new(),
            cast_abilities_removed: false,
            layer6_all_removed: false,
            source,
            card: None,
            mana: Vec::new(),
            activated: Vec::new(),
            triggered: Vec::new(),
            continuous: None,
            additional_battlefield_abilities: Vec::new(),
        }
    }
    pub(super) fn remove(&mut self, removal: AbilityRemoval) {
        match removal {
            AbilityRemoval::Banding
            | AbilityRemoval::BandsWithOther
            | AbilityRemoval::Flying
            | AbilityRemoval::DamagePrevention
            | AbilityRemoval::AllKeywords => {
                return;
            }
            AbilityRemoval::All => self.mana.clear(),
            AbilityRemoval::NonMana => {}
        }
        self.cast_abilities_removed = true;
        self.attack_requirement = None;
        self.additional_attack_requirements.clear();
        self.combat_limits = Default::default();
        self.entry_tap = None;
        self.entry_counter_abilities = false;
        self.face_up.clear();
        self.zone_replacements.clear();
        self.activated.clear();
        self.triggered.clear();
        self.continuous = None;
        self.additional_battlefield_abilities.clear();
    }
    /// Every surviving printed attack requirement on this permanent.
    pub fn all_attack_requirements(
        &self,
    ) -> impl Iterator<Item = crate::program::AttackRequirement> + '_ {
        self.attack_requirement
            .into_iter()
            .chain(self.additional_attack_requirements.iter().copied())
    }
    pub fn identities(&self) -> Vec<PrintedAbilityIdentity> {
        self.zone_replacements
            .iter()
            .map(|id| PrintedAbilityKind::ZoneReplacement(*id))
            .chain(
                self.mana
                    .iter()
                    .map(|ability| PrintedAbilityKind::Mana(*ability))
                    .chain(
                        self.activated
                            .iter()
                            .map(|ability| PrintedAbilityKind::Activated(*ability)),
                    )
                    .chain(
                        self.triggered
                            .iter()
                            .map(|ability| PrintedAbilityKind::Triggered(*ability)),
                    )
                    .chain(
                        self.continuous
                            .as_ref()
                            .into_iter()
                            .chain(&self.additional_battlefield_abilities)
                            .map(|ability| PrintedAbilityKind::Continuous(*ability)),
                    ),
            )
            .map(|kind| PrintedAbilityIdentity {
                source: self.source,
                card: self.card,
                kind,
            })
            .collect()
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerToughnessEvaluation {
    pub object: ObjectId,
    pub copiable: Option<PrintedPowerToughness>,
    pub base: PowerToughness,
    pub derived: PowerToughness,
    /// Un-set fractional ½-power remainder (`false` for all black-border games).
    pub half_power: bool,
    /// Un-set fractional ½-toughness remainder (`false` for all black-border games).
    pub half_toughness: bool,
    pub applied_effects: Vec<EffectInstanceKey>,
}
/// Scratch copies of the printed ability families containing admitted semantic
/// creature-type words. Counted mana includes its semantic selector. This is
/// not a second definition owner or a roster of granted abilities (CR 612.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintedText {
    pub face_up_abilities: Vec<crate::face_down::FaceUpAbility>,
    pub activation_tables: crate::program::ActivationTables,
    pub zone_replacement_extras: std::collections::BTreeMap<
        crate::program::ZoneReplacementAbilityId,
        crate::program::ZoneReplacementExtra,
    >,
    pub extra_cast_costs: Vec<crate::activated::ExtraActivationCost>,
    /// Copiable keyword abilities, including those suppressed in the current world.
    pub printed_keywords: BTreeSet<KeywordAbility>,
    pub printed_toxic: Option<RulesInteger>,
    /// Static discounts retained with the copiable text.
    pub cast_reductions: Vec<crate::program::CastReduction>,
    pub entry_counter_abilities: Vec<crate::program::EntryCounterAbility>,
    /// Copiable mana-only flashback cost.
    pub plot: Option<crate::mana::ManaCost>,
    /// Card or spell has printed offspring (CR 702.175).
    pub has_offspring: bool,
    pub madness: Option<crate::program::MadnessCost>,
    pub miracle: Option<crate::program::MiracleCost>,
    pub exile_action: Option<crate::program::ExileAction>,
    pub flashback: Option<crate::mana::ManaCost>,
    pub flashback_x_mana_symbols: u8,
    pub flashback_sacrifice_creatures: u8,
    /// Count of untapped white creatures required as the printed flashback price.
    pub flashback_tap_white_creatures: u8,
    /// Life paid only when casting using this flashback cost.
    pub flashback_life: u16,
    /// Additional non-mana costs paid when casting via flashback (CR 702.34).
    pub flashback_extra_costs: Vec<crate::activated::ExtraActivationCost>,
    /// This spell requires discarding one other card as an additional cost.
    pub discard_cast_cost: bool,
    /// Optional filter restricting the card discarded for `discard_cast_cost`.
    pub discard_cast_cost_filter: Option<Box<crate::program::ObjectFilter>>,
    pub graveyard_creature_exile_cost: u8,
    pub graveyard_exile_x_cost: bool,
    pub graveyard_self_cast: Option<crate::program::GraveyardSelfCast>,
    /// Casting this spell requires sacrificing one permanent (creature by default) the caster controls.
    pub sacrifice_creature_cast_cost: bool,
    /// Optional filter restricting the permanent sacrificed for `sacrifice_creature_cast_cost`.
    pub sacrifice_cast_cost_filter: Option<Box<crate::program::ObjectFilter>>,
    pub tap_creatures_cast_cost: bool,
    pub teamwork: Option<u8>,
    /// Reveal a colorless creature card in hand as an additional casting cost.
    pub reveal_colorless_creature_cast_cost: bool,
    pub conditional_cost: Option<crate::program::ConditionalCastCost>,
    pub additional_cast_costs: Vec<crate::program::AdditionalCastCost>,
    /// Semantic replacement definitions; the ability roster separately determines existence.
    pub zone_replacements: Vec<crate::program::ZoneReplacementAbility>,
    pub mana: Vec<ManaAbility>,
    pub activated: Vec<ActivatedAbility>,
    pub triggered: Vec<TriggeredAbility>,
    pub continuous: Option<Box<StaticContinuousAbility>>,
    pub additional_battlefield_abilities: Vec<StaticContinuousAbility>,
    pub static_conditions:
        std::collections::BTreeMap<StaticAbilityId, crate::toolbox::ConditionExpr>,
    pub continues_until_eot_if_leaves: BTreeSet<StaticAbilityId>,
}
impl PrintedText {
    pub(crate) fn from_program(program: &Program) -> Self {
        Self {
            activation_tables: {
                use crate::program::{GIFT_ETB_TRIGGER_ID, GiftKind};
                let mut tables = program.activation_tables.clone();
                // The synthetic trigger has no independent printed text span.
                // Keep the same wording through ordering, placement and copies.
                if let Some(gift) = program.gift
                    && program.permanent().is_some()
                    && !program
                        .triggered
                        .iter()
                        .any(|t| t.id == GIFT_ETB_TRIGGER_ID)
                {
                    let text = match gift {
                        GiftKind::Card => "The gift recipient draws a card.",
                        GiftKind::Fish => {
                            "The gift recipient creates a 1/1 blue Fish creature token."
                        }
                        GiftKind::TappedFish => {
                            "The gift recipient creates a tapped 1/1 blue Fish creature token."
                        }
                        GiftKind::Treasure => "The gift recipient creates a Treasure token.",
                        GiftKind::Food => "The gift recipient creates a Food token.",
                        GiftKind::ExtraTurn => {
                            "The gift recipient takes an extra turn after this one."
                        }
                        GiftKind::Octopus => {
                            "The gift recipient creates an 8/8 blue Octopus creature token."
                        }
                        GiftKind::Monarchy => "The gift recipient becomes the monarch.",
                    };
                    std::sync::Arc::make_mut(&mut tables.oracle_text)
                        .entry(PrintedAbilityKind::Triggered(GIFT_ETB_TRIGGER_ID))
                        .or_insert_with(|| text.into());
                }
                tables
            },
            zone_replacement_extras: program.zone_replacement_extras.clone(),
            extra_cast_costs: program.extra_cast_costs.clone(),
            face_up_abilities: program.face_up_abilities.clone(),
            printed_keywords: program.printed_keywords.clone(),
            printed_toxic: program.printed_toxic.clone(),
            cast_reductions: program.cast_reductions.clone(),
            entry_counter_abilities: program.entry_counter_abilities.clone(),
            plot: program.plot.clone(),
            has_offspring: program.has_offspring,
            madness: program.madness.clone(),
            miracle: program.miracle.clone(),
            exile_action: program.exile_action.clone(),
            flashback: program.flashback.clone(),
            flashback_x_mana_symbols: program.flashback_x_mana_symbols,
            flashback_sacrifice_creatures: program.flashback_sacrifice_creatures,
            flashback_tap_white_creatures: program.flashback_tap_white_creatures,
            flashback_life: program.flashback_life,
            flashback_extra_costs: program.flashback_extra_costs.clone(),
            discard_cast_cost: program.discard_cast_cost,
            discard_cast_cost_filter: program.discard_cast_cost_filter.clone(),
            graveyard_creature_exile_cost: program.graveyard_creature_exile_cost,
            graveyard_exile_x_cost: program.graveyard_exile_x_cost,
            graveyard_self_cast: program.graveyard_self_cast.clone(),
            sacrifice_creature_cast_cost: program.sacrifice_creature_cast_cost,
            sacrifice_cast_cost_filter: program.sacrifice_cast_cost_filter.clone(),
            tap_creatures_cast_cost: program.tap_creatures_cast_cost,
            teamwork: program.teamwork,
            reveal_colorless_creature_cast_cost: program.reveal_colorless_creature_cast_cost,
            conditional_cost: program.conditional_cost.clone(),
            additional_cast_costs: program.additional_cast_costs.clone(),
            zone_replacements: program.zone_replacements.clone(),
            mana: program.mana.clone(),
            activated: program.activated.clone(),
            triggered: {
                let mut triggered = program.triggered.clone();
                if let Some(gift_trig) = program.synthetic_gift_trigger()
                    && !triggered.iter().any(|t| t.id == gift_trig.id)
                {
                    triggered.push(gift_trig);
                }
                triggered
            },
            continuous: program.continuous.clone(),
            additional_battlefield_abilities: program.additional_battlefield_abilities.clone(),
            static_conditions: program.static_conditions.clone(),
            continues_until_eot_if_leaves: program.continues_until_eot_if_leaves.clone(),
        }
    }

    /// Evaluate printed non-static keyword flags (flashback, cycling, mutate, dash, etc.).
    #[must_use]
    pub(crate) fn matches_non_static_keyword_flags(
        &self,
        flags: crate::program::ObjectFilterFlags,
    ) -> bool {
        use crate::{
            activated::{HandDiscardKeyword, SourceCost},
            program::{ConditionalCastCost, EndStepCast, ExileAction, ObjectFilterFlags},
        };
        if flags.contains(ObjectFilterFlags::HAS_FLASHBACK) && self.flashback.is_none() {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_CYCLING)
            && !self.activated.iter().any(|a| {
                matches!(
                    a.source_cost,
                    SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling)
                )
            })
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_MUTATE)
            && !matches!(
                self.conditional_cost,
                Some(
                    ConditionalCastCost::Mutate(_)
                        | crate::program::ConditionalCastCost::MutateHybrid(_)
                )
            )
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_FORETELL)
            && !matches!(self.exile_action, Some(ExileAction::Foretell { .. }))
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_SUSPEND)
            && !matches!(
                self.exile_action,
                Some(ExileAction::Suspend { .. } | ExileAction::SuspendX { .. })
            )
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_PLOT) && self.plot.is_none() {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_OFFSPRING) && !self.has_offspring {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_MADNESS) && self.madness.is_none() {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_MIRACLE) && self.miracle.is_none() {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_DASH)
            && !matches!(
                self.conditional_cost,
                Some(
                    ConditionalCastCost::EndStep {
                        kind: EndStepCast::Dash,
                        ..
                    } | ConditionalCastCost::EndStepExtra {
                        kind: EndStepCast::Dash,
                        ..
                    },
                )
            )
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_BLITZ)
            && !matches!(
                self.conditional_cost,
                Some(
                    ConditionalCastCost::EndStep {
                        kind: EndStepCast::Blitz,
                        ..
                    } | ConditionalCastCost::EndStepExtra {
                        kind: EndStepCast::Blitz,
                        ..
                    },
                )
            )
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_WARP)
            && !matches!(
                self.conditional_cost,
                Some(
                    ConditionalCastCost::EndStep {
                        kind: EndStepCast::Warp,
                        ..
                    } | ConditionalCastCost::EndStepExtra {
                        kind: EndStepCast::Warp,
                        ..
                    },
                )
            )
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_EVOKE)
            && !matches!(
                self.conditional_cost,
                Some(ConditionalCastCost::Evoke(_) | ConditionalCastCost::EvokeExtra { .. })
            )
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_AWAKEN)
            && !matches!(
                self.conditional_cost,
                Some(ConditionalCastCost::Awaken { .. })
            )
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_FREERUNNING)
            && !matches!(
                self.conditional_cost,
                Some(ConditionalCastCost::Freerunning { .. })
            )
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_PROWL)
            && !matches!(self.conditional_cost, Some(ConditionalCastCost::Prowl(_)))
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_BESTOW)
            && !matches!(
                self.conditional_cost,
                Some(ConditionalCastCost::Bestow { .. })
            )
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_HARMONIZE)
            && !matches!(
                self.conditional_cost,
                Some(ConditionalCastCost::Harmonize(_))
            )
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_ESCAPE)
            && !matches!(
                self.conditional_cost,
                Some(ConditionalCastCost::Escape { .. })
            )
        {
            return false;
        }
        true
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectCharacteristics {
    pub(crate) paired_with: Option<ObjectId>,
    pub(crate) tapped: Option<bool>,
    pub(crate) imprinted_cards: Vec<ObjectId>,
    pub(crate) owner: SeatId,
    /// Owner of the physical card if it is designated as a commander, including while copied.
    pub commander_owner: Option<SeatId>,
    /// Copiable attachment subtype, subject to the current artifact or enchantment type.
    pub attachment_kind: Option<crate::attachment::AttachmentKind>,
    /// A token keeps its physical token status through copy and type changes.
    pub is_token: bool,
    /// Object has all card names (`StaticModifierRule::HasAllCardNames`, e.g. Omnipresent Impostor).
    pub has_all_card_names: bool,
    /// Timestamp of the latest Layer 3 text-box modification applied to this permanent (CR 612.5).
    pub text_box_timestamp: Option<CharacteristicTimestamp>,
    /// Host of this exact permanent incarnation, if attached.
    pub attached_to: Option<crate::targets::TargetRef>,
    /// Charge counters currently on this exact incarnation.
    pub charge_counters: RulesInteger,
    /// Blessing counters currently on this exact incarnation.
    pub blessing_counters: RulesInteger,
    /// Positive +1/+1 counter count on this incarnation.
    pub has_plus_one_counter: bool,
    /// Positive -1/-1 counter count on this incarnation.
    pub has_minus_one_counter: bool,
    /// Exact +1/+1 counter count on this incarnation.
    pub plus_one_counters: RulesInteger,
    pub has_any_counter: bool,
    /// Permanent counter kinds currently present with positive count on this incarnation.
    pub present_counter_kinds: BTreeSet<crate::effects::CounterKind>,
    pub attacking: bool,
    pub blocking: bool,
    /// This exact permanent has resolved a saddle ability this turn.
    pub saddled: bool,
    /// True while this physical permanent is face down.
    pub is_face_down: bool,
    /// True while this battlefield permanent is phased out (CR 702.26b).
    pub phased_out: bool,
    /// True if this permanent entered the battlefield during the current turn.
    pub entered_this_turn: bool,
    /// Color chosen as this permanent entered the battlefield, if any.
    pub entry_color: Option<Color>,
    /// True if this permanent attacked during the current turn.
    pub attacked_this_turn: bool,
    /// True if this permanent blocked during the current turn.
    pub blocked_this_turn: bool,
    /// True if this permanent was dealt damage during the current turn.
    pub dealt_damage_this_turn: bool,
    /// True if this permanent was kicked (CR 702.33).
    pub kicked: bool,
    /// True if this permanent is renowned (CR 702.112).
    pub renowned: bool,
    /// True if this permanent is monstrous (CR 701.31).
    pub monstrous: bool,
    /// True if this permanent is suspected (CR 701.58).
    pub suspected: bool,
    /// True if this Case permanent is solved (CR 719.3).
    pub solved: bool,
    /// True if this permanent was exerted this turn (CR 701.39).
    pub exerted: bool,
    /// True if this permanent is a combined/augmented creature (`Grusilda, Monster Masher`).
    pub is_combined: bool,
    /// True if this object currently has an outlaw creature subtype (CR 700.12: Assassin,
    /// Mercenary, Pirate, Rogue, or Warlock).
    pub is_outlaw: bool,
    /// Persistent Alchemy intensity value for this object (defaults to printed starting intensity).
    pub intensity: u32,
    /// Optional printed/physical metadata projected from this object's base program.
    pub printing_metadata: Option<Box<crate::program::PrintingMetadata>>,
    /// Optional extended printed/art/text/format metadata projected from this object's base program.
    pub extended_printing_metadata: Option<Box<crate::program::ExtendedPrintingMetadata>>,
    pub object: ObjectId,
    /// Speed of the controller after applying control-changing effects.
    pub controller_speed: u8,
    /// Derived from this exact physical world, never an independent location owner.
    pub zone: ObjectZone,
    pub defined: DefinedCharacteristics,
    pub current_names: spellwake_contracts::names::ObjectNames,
    pub current_supertypes: BTreeSet<Supertype>,
    pub current_types: BTreeSet<CardType>,
    pub current_creature_subtypes: BTreeSet<CreatureTypeId>,
    pub current_land_subtypes: BTreeSet<LandType>,
    /// Derived planeswalker family after type-changing effects.
    pub current_planeswalker_subtypes: BTreeSet<crate::program::PlaneswalkerSubtype>,
    /// Derived planar subtype family after type-changing effects (CR 205.3n).
    pub current_planar_subtypes: BTreeSet<crate::program::PlanarSubtype>,
    /// Current instant/sorcery subtypes after type-changing effects.
    pub current_spell_subtypes: BTreeSet<crate::program::SpellSubtype>,
    pub current_artifact_subtypes: BTreeSet<crate::program::ArtifactSubtype>,
    pub current_enchantment_subtypes: BTreeSet<crate::program::EnchantmentSubtype>,
    /// Derived basic-land abilities after current type and ability effects.
    pub intrinsic_mana: BTreeSet<BasicLandType>,
    pub current_colors: BTreeSet<Color>,
    /// Derived non-WUBRG Un-set colors (e.g. Pink, Gold).
    pub current_extra_colors: BTreeSet<super::ExtraColor>,
    pub controller: Option<SeatId>,
    pub abilities: PrintedAbilityRoster,
    /// Printed semantic definitions after layer 3; availability is in `abilities`.
    pub printed_text: Box<PrintedText>,
    /// Surviving printed and granted keyword abilities after the layers.
    pub keywords: BTreeSet<KeywordAbility>,
    pub(crate) suppressed_keywords: BTreeSet<KeywordAbility>,
    pub(crate) entry_creature_type: Option<CreatureTypeId>,
    /// Restrictions applied to this attacker, independent of ability removal.
    pub blocking_restrictions: Vec<BlockingRestriction>,
    /// Additional times each power-up ability of this permanent may be activated beyond the base once (additive).
    pub extra_power_up_activations: u32,
    /// Per-creature combat declaration taxes applied to this permanent in Layer 6.
    pub combat_declaration_taxes: Vec<CombatDeclarationTax>,
    /// Static restrictions granted to this permanent by layer-six effects.
    pub granted_restrictions: Vec<StaticRestriction>,
    /// Currently has the granted static ability that this creature cannot be blocked.
    pub granted_unblockable: bool,
    pub static_goad_sources: BTreeSet<ObjectId>,
    /// Active static restriction prevents sacrificing this permanent.
    pub cannot_be_sacrificed: bool,
    /// Active static restriction prevents beaming this permanent up (e.g. Marooned).
    pub cant_be_beamed_up: bool,
    /// Permanent cannot be bounced to pay a granted beam me up cost (e.g. Scotty, Miracle Worker).
    pub cant_be_beamed_up_for_granted: bool,
    /// Map of `SeatId -> include_exile`: triggered abilities controlled by that seat can't cause
    /// them to sacrifice (or exile when `true`) this permanent (CR 101.2, e.g. The Master, Multiplied).
    pub triggered_abilities_cant_cause_sacrifice_or_exile: BTreeMap<SeatId, bool>,
    /// Active static restriction prevents untapping this permanent.
    pub cannot_be_untapped: bool,
    /// Layer-6 ability effect prevents untapping this permanent during its controller's untap step.
    pub doesnt_untap_during_untap_step: bool,
    /// Layer-6 ability effect prevents this permanent from phasing out.
    pub cant_phase_out: bool,
    /// Layer-6 ability effect prevents this permanent from becoming tapped except when declared as an attacker.
    pub cant_become_tapped_except_attacking: bool,
    /// Layer-6 ability effect prevents this permanent from leaving the battlefield.
    pub cant_leave_battlefield: bool,
    /// Layer-6 ability effect prevents this permanent from dying (indestructible, can't be sacrificed, immune to 0-toughness SBA).
    pub cant_die: bool,
    /// Layer-6 ability effect prevents this permanent from being chosen.
    pub cant_be_chosen: bool,
    /// Active static restriction preventing controller's own spells and abilities from destroying, exiling, targeting, or causing sacrifice of this permanent (e.g. A Good Thing).
    pub controller_effects_cant_affect: BTreeMap<SeatId, (bool, bool, bool, bool)>,
    /// Exact half-unit remainder `(power_half, toughness_half)` in `{0, 1}` for lossless fractional P/T math (e.g. Assquatch).
    pub pt_half_remainder: (i8, i8),
    /// Layer-6 ability effect suppresses activating abilities of this permanent.
    pub suppressed_activations: Option<ActivationSuppression>,
    /// Active static restriction lets controller activate tap/untap abilities as though this creature had haste.
    pub activate_as_though_haste: bool,
    /// Active static restriction prevents Aura spells from targeting this permanent.
    pub cannot_be_targeted_by_auras: bool,
    /// Active static restriction prevents spells or abilities of any color in this mask from targeting this permanent.
    pub cannot_be_targeted_by_colors: crate::program::ColorMask,
    /// Active restriction prevents spells (but not abilities) of any color in this mask from targeting this permanent.
    pub cannot_be_targeted_by_spells_of_colors: crate::program::ColorMask,
    /// Active restriction prevents spells or abilities controlled by any of these players from targeting this permanent.
    pub cannot_be_targeted_by_players: BTreeSet<SeatId>,
    /// Active restriction prevents any spell from targeting this permanent (Spectral Shield, Anti-Magic Aura).
    pub cannot_be_targeted_by_spells: bool,
    /// Active restriction prevents any activated ability from targeting this permanent (Peace Talks).
    pub cannot_be_targeted_by_activated_abilities: bool,
    /// Active restrictions preventing spells or abilities lacking a color in each mask from targeting this permanent (Gaea's Revenge: non-green).
    pub cannot_be_targeted_by_non_colors: Vec<crate::program::ColorMask>,
    /// Active restrictions preventing opponents' spells or abilities from sources lacking a color in each mask from targeting this permanent (Thrun, Breaker of Silence).
    pub cannot_be_targeted_by_opponent_non_colors: Vec<crate::program::ColorMask>,
    /// Active restriction prevents spells of any color in this mask controlled by an opponent from targeting this permanent (Fiendslayer Paladin).
    pub cannot_be_targeted_by_opponent_spells_of_colors: crate::program::ColorMask,
    /// Source Aura object IDs that grant "can't be enchanted by other Auras" to this permanent (Anti-Magic Aura).
    pub cannot_be_enchanted_by_other_auras: BTreeSet<ObjectId>,
    pub cannot_be_enchanted: bool,
    pub cannot_be_equipped: bool,
    /// Source Aura object IDs whose protection effect explicitly does not remove them from this permanent (CR 702.16n: Ward cycle).
    pub protection_exempt_attachments: BTreeSet<ObjectId>,
    /// Rules exempting already-attached Auras/Equipment from protection / cant-be-enchanted SBA removal (CR 702.16n).
    pub retained_attachment_rules: Vec<RetainedAttachmentRule>,
    /// Seats that may target this permanent as though it did not have hexproof.
    pub hexproof_ignored_by: BTreeSet<SeatId>,
    pub shroud_ignored_by: BTreeSet<SeatId>,
    /// Sum of surviving printed and granted toxic values (CR 702.164b).
    pub toxic_value: Option<RulesInteger>,
    /// Surviving grants keyed by the exact continuous effect, independent of printed definitions.
    pub granted_exalted: BTreeMap<EffectInstanceKey, u16>,
    /// Each static or resolved effect grants one or more ordinary triggers on this permanent.
    pub granted_triggers: BTreeMap<EffectInstanceKey, Vec<TriggeredAbility>>,
    pub inherited_activation_terms: BTreeMap<EffectInstanceKey, super::ActivationTerms>,
    pub inherited_mana: BTreeMap<EffectInstanceKey, crate::mana::ManaOutput>,
    /// Granting effect key for each Layer 6 granted static ability (`GRANTED_STATIC_ID_FLAG`).
    pub granted_static_origins: BTreeMap<StaticAbilityId, EffectInstanceKey>,
    pub granted_activated: BTreeMap<EffectInstanceKey, crate::activated::ActivatedAbility>,
    /// Surviving independent grants of the tap-for-any-color mana ability.
    pub granted_any_color_mana: BTreeSet<EffectInstanceKey>,
    pub granted_fixed_mana: BTreeMap<EffectInstanceKey, crate::mana::ManaType>,
    /// Exact granting effect and declaration order for every surviving trigger.
    pub granted_combat_keywords:
        BTreeMap<EffectInstanceKey, Vec<crate::program::CombatTriggerKeyword>>,
    /// True when this battlefield permanent is currently a player's Ring-bearer (CR 701.52a).
    pub is_ring_bearer: bool,
    /// True when this battlefield permanent was cast as a spell from its controller's hand.
    pub(crate) cast_from_hand: bool,
    /// Current numeric values in this exact zone. Battlefield noncreatures
    /// have none; nonbattlefield objects may retain their printed PT box.
    pub power_toughness: Option<PowerToughnessEvaluation>,
}
impl ObjectCharacteristics {
    /// True if this object is a face-up Conspiracy in the command zone (CR 315.4 / 702.106).
    #[must_use]
    pub fn is_active_command_conspiracy(&self) -> bool {
        self.zone == ObjectZone::Command
            && !self.is_face_down
            && self.current_types.contains(&CardType::Conspiracy)
    }

    /// Controller for static rules that function on the battlefield or on a face-up
    /// Conspiracy in the command zone (CR 315.4).
    #[must_use]
    pub fn active_rule_controller(&self) -> Option<SeatId> {
        if self.zone == ObjectZone::Battlefield {
            self.controller
        } else if self.is_active_command_conspiracy() {
            Some(self.owner)
        } else {
            None
        }
    }

    /// Whether this object currently has at least one activated ability (CR 602.1).
    #[must_use]
    pub fn has_activated_ability(&self) -> bool {
        !self.abilities.activated.is_empty()
            || !self.abilities.mana.is_empty()
            || !self.intrinsic_mana.is_empty()
    }

    /// Whether a printed activated ability on this object qualifies as a mana ability under
    /// CR 605.1a (2026-09-25), accounting for loyalty costs and any library-moving extra/put-zone
    /// activation costs in `printed_text.activation_tables`.
    #[must_use]
    pub fn is_printed_activated_mana_ability(
        &self,
        ability: &crate::activated::ActivatedAbility,
    ) -> bool {
        let tables = &self.printed_text.activation_tables;
        let is_loyalty = tables.loyalty_costs.contains_key(&ability.id)
            || tables.variable_loyalty_costs.contains(&ability.id);
        if !ability.is_mana_ability(is_loyalty) {
            return false;
        }
        let extra_moves_library = tables.extra_costs.get(&ability.id).is_some_and(|costs| {
            costs
                .iter()
                .any(crate::activated::ExtraActivationCost::moves_library_cards)
        });
        let put_zone_moves_library = tables.put_zone_costs.get(&ability.id).is_some_and(|costs| {
            costs.iter().any(|pzc| {
                matches!(
                    pzc.to_dest,
                    crate::object_identity::ObjectDestination::LibraryTop
                        | crate::object_identity::ObjectDestination::LibraryBottom
                        | crate::object_identity::ObjectDestination::LibraryFromTop(_)
                )
            })
        });
        !extra_moves_library && !put_zone_moves_library
    }

    /// True when this object has no surviving abilities after layers (CR 113.1 / CR 613.1f).
    #[must_use]
    pub fn has_no_abilities(&self) -> bool {
        if self.has_keyword(KeywordAbility::Deworded) {
            return true;
        }
        self.keywords.is_empty()
            && self.intrinsic_mana.is_empty()
            && !self
                .toxic_value
                .as_ref()
                .is_some_and(RulesInteger::is_positive)
            && self.abilities.attack_requirement.is_none()
            && self.abilities.additional_attack_requirements.is_empty()
            && self.abilities.combat_limits == crate::program::CombatDeclarationLimits::default()
            && self.abilities.entry_tap.is_none()
            && !self.abilities.entry_counter_abilities
            && self.abilities.face_up.is_empty()
            && self.abilities.zone_replacements.is_empty()
            && self.abilities.mana.is_empty()
            && self.abilities.activated.is_empty()
            && self.abilities.triggered.is_empty()
            && self.abilities.continuous.is_none()
            && self.abilities.additional_battlefield_abilities.is_empty()
            && self.granted_exalted.is_empty()
            && self.granted_triggers.is_empty()
            && self.inherited_activation_terms.is_empty()
            && self.inherited_mana.is_empty()
            && self.granted_activated.is_empty()
            && self.granted_any_color_mana.is_empty()
            && self.granted_fixed_mana.is_empty()
            && self.granted_combat_keywords.is_empty()
            && self.blocking_restrictions.is_empty()
            && self.combat_declaration_taxes.is_empty()
            && self.granted_restrictions.is_empty()
            && !self.granted_unblockable
            && self.static_goad_sources.is_empty()
            && !self.doesnt_untap_during_untap_step
            && !self.cant_phase_out
            && !self.cant_become_tapped_except_attacking
            && !self.cant_leave_battlefield
            && (self.abilities.cast_abilities_removed
                || self.printed_text.conditional_cost.is_none())
            && !self.defined.has_adventure
    }

    /// True when this object has at least one surviving ability other than keyword abilities
    /// (CR 702: excludes static keywords, toxic, exalted, and combat keyword grants).
    #[must_use]
    pub fn has_non_keyword_abilities(&self) -> bool {
        !self.intrinsic_mana.is_empty()
            || self.abilities.attack_requirement.is_some()
            || !self.abilities.additional_attack_requirements.is_empty()
            || self.abilities.combat_limits != crate::program::CombatDeclarationLimits::default()
            || self.abilities.entry_tap.is_some()
            || self.abilities.entry_counter_abilities
            || !self.abilities.face_up.is_empty()
            || !self.abilities.zone_replacements.is_empty()
            || !self.abilities.mana.is_empty()
            || !self.abilities.activated.is_empty()
            || !self.abilities.triggered.is_empty()
            || self.abilities.continuous.is_some()
            || !self.abilities.additional_battlefield_abilities.is_empty()
            || !self.granted_triggers.is_empty()
            || !self.inherited_activation_terms.is_empty()
            || !self.inherited_mana.is_empty()
            || !self.granted_activated.is_empty()
            || !self.granted_any_color_mana.is_empty()
            || !self.granted_fixed_mana.is_empty()
            || !self.blocking_restrictions.is_empty()
            || !self.combat_declaration_taxes.is_empty()
            || !self.granted_restrictions.is_empty()
            || self.granted_unblockable
            || !self.static_goad_sources.is_empty()
            || self.doesnt_untap_during_untap_step
            || self.cant_phase_out
            || self.cant_become_tapped_except_attacking
            || self.cant_leave_battlefield
            || (!self.abilities.cast_abilities_removed
                && self.printed_text.conditional_cost.is_some())
    }

    /// Evaluate non-static keyword flags (flashback, cycling, foretell, escape, etc.)
    /// against both surviving printed abilities and Layer 6 granted keywords/abilities.
    #[must_use]
    pub(crate) fn matches_non_static_keyword_flags(
        &self,
        flags: crate::program::ObjectFilterFlags,
    ) -> bool {
        use crate::{
            activated::{HandDiscardKeyword, SourceCost},
            program::{ConditionalCastCost, EndStepCast, ExileAction, ObjectFilterFlags},
        };
        if flags.contains(ObjectFilterFlags::HAS_FLASHBACK) {
            let printed =
                !self.abilities.cast_abilities_removed && self.printed_text.flashback.is_some();
            let granted = self.has_keyword(KeywordAbility::FlashbackEqualToManaCost);
            if !printed && !granted {
                return false;
            }
        }
        if flags.contains(ObjectFilterFlags::HAS_CYCLING) {
            let printed = self.printed_text.activated.iter().any(|a| {
                self.abilities.activated.contains(&a.id)
                    && matches!(
                        a.source_cost,
                        SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling)
                    )
            });
            let granted = self.granted_activated.values().any(|a| {
                matches!(
                    a.source_cost,
                    SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling)
                )
            });
            if !printed && !granted {
                return false;
            }
        }
        if flags.contains(ObjectFilterFlags::HAS_FORETELL) {
            let printed = !self.abilities.cast_abilities_removed
                && matches!(
                    self.printed_text.exile_action,
                    Some(ExileAction::Foretell { .. })
                );
            let granted = self
                .keywords
                .iter()
                .any(|kw| matches!(kw, KeywordAbility::ForetellReduced { .. }));
            if !printed && !granted {
                return false;
            }
        }
        if flags.contains(ObjectFilterFlags::HAS_ESCAPE) {
            let printed = !self.abilities.cast_abilities_removed
                && matches!(
                    self.printed_text.conditional_cost,
                    Some(ConditionalCastCost::Escape { .. })
                );
            let granted = self
                .keywords
                .iter()
                .any(|kw| matches!(kw, KeywordAbility::EscapeEqualToManaCost { .. }));
            if !printed && !granted {
                return false;
            }
        }
        if flags.contains(ObjectFilterFlags::HAS_MUTATE)
            && (self.abilities.cast_abilities_removed
                || !matches!(
                    self.printed_text.conditional_cost,
                    Some(
                        ConditionalCastCost::Mutate(_)
                            | crate::program::ConditionalCastCost::MutateHybrid(_)
                    )
                ))
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_SUSPEND)
            && (self.abilities.cast_abilities_removed
                || !matches!(
                    self.printed_text.exile_action,
                    Some(ExileAction::Suspend { .. } | ExileAction::SuspendX { .. })
                ))
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_PLOT)
            && (self.abilities.cast_abilities_removed || self.printed_text.plot.is_none())
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_OFFSPRING)
            && (self.abilities.cast_abilities_removed || !self.printed_text.has_offspring)
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_MADNESS)
            && (self.abilities.cast_abilities_removed || self.printed_text.madness.is_none())
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_MIRACLE)
            && (self.abilities.cast_abilities_removed || self.printed_text.miracle.is_none())
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_DASH)
            && (self.abilities.cast_abilities_removed
                || !matches!(
                    self.printed_text.conditional_cost,
                    Some(
                        ConditionalCastCost::EndStep {
                            kind: EndStepCast::Dash,
                            ..
                        } | ConditionalCastCost::EndStepExtra {
                            kind: EndStepCast::Dash,
                            ..
                        },
                    )
                ))
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_BLITZ)
            && (self.abilities.cast_abilities_removed
                || !matches!(
                    self.printed_text.conditional_cost,
                    Some(
                        ConditionalCastCost::EndStep {
                            kind: EndStepCast::Blitz,
                            ..
                        } | ConditionalCastCost::EndStepExtra {
                            kind: EndStepCast::Blitz,
                            ..
                        },
                    )
                ))
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_WARP)
            && (self.abilities.cast_abilities_removed
                || !matches!(
                    self.printed_text.conditional_cost,
                    Some(
                        ConditionalCastCost::EndStep {
                            kind: EndStepCast::Warp,
                            ..
                        } | ConditionalCastCost::EndStepExtra {
                            kind: EndStepCast::Warp,
                            ..
                        },
                    )
                ))
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_EVOKE)
            && (self.abilities.cast_abilities_removed
                || !matches!(
                    self.printed_text.conditional_cost,
                    Some(ConditionalCastCost::Evoke(_) | ConditionalCastCost::EvokeExtra { .. })
                ))
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_AWAKEN)
            && (self.abilities.cast_abilities_removed
                || !matches!(
                    self.printed_text.conditional_cost,
                    Some(ConditionalCastCost::Awaken { .. })
                ))
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_FREERUNNING)
            && (self.abilities.cast_abilities_removed
                || !matches!(
                    self.printed_text.conditional_cost,
                    Some(ConditionalCastCost::Freerunning { .. })
                ))
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_PROWL)
            && (self.abilities.cast_abilities_removed
                || !matches!(
                    self.printed_text.conditional_cost,
                    Some(ConditionalCastCost::Prowl(_))
                ))
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_BESTOW)
            && (self.abilities.cast_abilities_removed
                || !matches!(
                    self.printed_text.conditional_cost,
                    Some(ConditionalCastCost::Bestow { .. })
                ))
        {
            return false;
        }
        if flags.contains(ObjectFilterFlags::HAS_HARMONIZE)
            && (self.abilities.cast_abilities_removed
                || !matches!(
                    self.printed_text.conditional_cost,
                    Some(ConditionalCastCost::Harmonize(_))
                ))
        {
            return false;
        }
        true
    }

    /// Highest chapter number among this Saga's current chapter abilities (None if it has none, CR 714.4).
    pub(crate) fn final_saga_chapter(&self) -> Option<u8> {
        if !self
            .current_enchantment_subtypes
            .contains(&crate::program::EnchantmentSubtype::Saga)
        {
            return None;
        }
        self.printed_text
            .triggered
            .iter()
            .filter(|ability| self.abilities.triggered.contains(&ability.id))
            .chain(self.granted_triggers.values().flatten())
            .filter_map(|ability| match &*ability.condition.event {
                crate::program::TriggerEvent::CountersChanged {
                    kind: crate::program::CounterTriggerKind::SagaChapter(number),
                    ..
                } => Some(*number),
                _ => None,
            })
            .max()
    }

    /// Current printed combat keyword trigger instances, respecting copy effects and ability removal.
    pub fn combat_trigger_keywords(
        &self,
    ) -> impl Iterator<Item = &crate::program::CombatTriggerKeyword> {
        self.printed_text
            .triggered
            .iter()
            .filter(|ability| self.abilities.triggered.contains(&ability.id))
            .filter_map(TriggeredAbility::as_combat_keyword)
            .chain(self.granted_combat_keywords.values().flatten())
    }

    /// Count independently triggering printed and granted instances of exalted.
    pub fn exalted_instances(&self) -> usize {
        let printed = self
            .printed_text
            .triggered
            .iter()
            .filter(|ability| {
                ability.is_exalted() && self.abilities.triggered.contains(&ability.id)
            })
            .count();
        self.granted_exalted.values().fold(printed, |sum, count| {
            sum.saturating_add(usize::from(*count))
        })
    }

    /// All currently available mana references, in deterministic origin/type order.
    /// This query creates no authored definitions or persistent ability roster.
    pub fn mana_abilities(&self) -> BTreeSet<ManaAbilityRef> {
        self.abilities
            .mana
            .iter()
            .copied()
            .filter(|id| {
                self.printed_text
                    .mana
                    .iter()
                    .any(|ability| ability.id == *id && !ability.output.is_triggered())
            })
            .map(ManaAbilityRef::Printed)
            .chain(
                self.inherited_mana
                    .keys()
                    .copied()
                    .map(ManaAbilityRef::Inherited),
            )
            .chain(
                self.granted_any_color_mana
                    .iter()
                    .copied()
                    .map(ManaAbilityRef::GrantedAnyColor),
            )
            .chain(
                self.granted_fixed_mana
                    .iter()
                    .map(|(effect, color)| ManaAbilityRef::GrantedFixedColor(*effect, *color)),
            )
            .chain(
                self.intrinsic_mana
                    .iter()
                    .copied()
                    .map(ManaAbilityRef::BasicLand),
            )
            .collect()
    }
    pub(super) fn derive_intrinsic_mana(&mut self) {
        self.intrinsic_mana = if self.has_type(CardType::Land) {
            self.current_land_subtypes
                .iter()
                .copied()
                .filter_map(LandType::basic)
                .collect()
        } else {
            BTreeSet::new()
        };
    }
    /// Query a keyword in this exact evaluated world.
    pub fn active_battlefield_rules(&self) -> impl Iterator<Item = &StaticContinuousAbility> {
        let on_field = (self.zone == ObjectZone::Battlefield && !self.phased_out)
            || self.is_active_command_conspiracy();
        self.printed_text
            .continuous
            .as_deref()
            .into_iter()
            .chain(&self.printed_text.additional_battlefield_abilities)
            .filter(move |ability| {
                on_field
                    && (self.abilities.continuous == Some(ability.id())
                        || self
                            .abilities
                            .additional_battlefield_abilities
                            .contains(&ability.id()))
            })
    }
    /// Whether this active plane in the Command zone carries an active printed static rule matching `matches_rule`.
    pub(crate) fn has_active_plane_rule(
        &self,
        matches_rule: impl Fn(&StaticContinuousAbility) -> bool,
    ) -> bool {
        self.zone == ObjectZone::Command
            && self
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&self.printed_text.additional_battlefield_abilities)
                .any(|ability| {
                    matches_rule(ability)
                        && (self.abilities.continuous == Some(ability.id())
                            || self
                                .abilities
                                .additional_battlefield_abilities
                                .contains(&ability.id()))
                })
    }

    pub(crate) fn has_battlefield_rule(
        &self,
        matches_rule: impl Fn(&StaticContinuousAbility) -> bool,
    ) -> bool {
        self.zone == ObjectZone::Battlefield
            && !self.phased_out
            && self
                .printed_text
                .continuous
                .as_deref()
                .into_iter()
                .chain(&self.printed_text.additional_battlefield_abilities)
                .any(|ability| {
                    matches_rule(ability)
                        && (self.abilities.continuous == Some(ability.id())
                            || self
                                .abilities
                                .additional_battlefield_abilities
                                .contains(&ability.id()))
                })
    }

    pub fn has_keyword(&self, keyword: KeywordAbility) -> bool {
        self.keywords.contains(&keyword)
    }
    /// Whether any of the source's colors matches this permanent's current protection abilities.
    pub fn protected_from_colors(&self, colors: &BTreeSet<Color>) -> bool {
        (colors.len() >= 2 && self.has_keyword(KeywordAbility::ProtectionFromMulticolored))
            || colors.iter().any(|color| {
                self.has_keyword(match color {
                    Color::White => KeywordAbility::ProtectionFromWhite,
                    Color::Blue => KeywordAbility::ProtectionFromBlue,
                    Color::Black => KeywordAbility::ProtectionFromBlack,
                    Color::Red => KeywordAbility::ProtectionFromRed,
                    Color::Green => KeywordAbility::ProtectionFromGreen,
                })
            })
    }
    /// Protection from subtype qualities that apply to this actual source.
    pub(crate) fn protected_from_subtypes(
        &self,
        subtypes: &BTreeSet<CreatureTypeId>,
        is_creature: bool,
    ) -> bool {
        self.keywords.iter().any(|keyword| matches!(keyword,
            KeywordAbility::ProtectionFromSubtype(quality) if quality.matches(subtypes, is_creature)))
    }
    /// Unified CR 702.16 protection check covering colors, multicolored, subtypes, card types,
    /// colorless, monocolored, everything, player, mana value, snow, legendary creatures, and opponent qualities.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn protected_from_source(
        &self,
        colors: &BTreeSet<Color>,
        card_types: &BTreeSet<CardType>,
        subtypes: &BTreeSet<CreatureTypeId>,
        supertypes: &BTreeSet<Supertype>,
        mana_value: Option<&RulesInteger>,
        is_creature: bool,
        controller: Option<SeatId>,
    ) -> bool {
        self.protected_from_source_with_teams(
            colors,
            card_types,
            subtypes,
            supertypes,
            mana_value,
            is_creature,
            controller,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn protected_from_source_with_teams(
        &self,
        colors: &BTreeSet<Color>,
        card_types: &BTreeSet<CardType>,
        subtypes: &BTreeSet<CreatureTypeId>,
        supertypes: &BTreeSet<Supertype>,
        mana_value: Option<&RulesInteger>,
        is_creature: bool,
        controller: Option<SeatId>,
        seat_teams: Option<&BTreeMap<SeatId, crate::variants::TeamId>>,
    ) -> bool {
        let is_opp = |owner: SeatId, ctrl: SeatId| {
            seat_teams.map_or(owner != ctrl, |teams| {
                !crate::variants::are_teammates(teams, owner, ctrl)
            })
        };
        if self.protected_from_colors(colors) || self.protected_from_subtypes(subtypes, is_creature)
        {
            return true;
        }
        self.keywords.iter().any(|keyword| match keyword {
            KeywordAbility::ProtectionFrom(ProtectionFromQuality::Colorless) => colors.is_empty(),
            KeywordAbility::ProtectionFrom(ProtectionFromQuality::Monocolored) => colors.len() == 1,
            KeywordAbility::ProtectionFrom(ProtectionFromQuality::CardType(ct)) => {
                card_types.contains(ct)
            }
            KeywordAbility::ProtectionFrom(ProtectionFromQuality::Everything) => true,
            KeywordAbility::ProtectionFrom(ProtectionFromQuality::Player(seat)) => {
                controller == Some(*seat)
            }
            KeywordAbility::ProtectionFrom(ProtectionFromQuality::ManaValueAtMost(max)) => {
                mana_value.is_some_and(|mv| *mv <= i64::from(*max).into())
            }
            KeywordAbility::ProtectionFrom(ProtectionFromQuality::ManaValueAtLeast(min)) => {
                mana_value.is_some_and(|mv| *mv >= i64::from(*min).into())
            }
            KeywordAbility::ProtectionFrom(ProtectionFromQuality::Snow) => {
                supertypes.contains(&Supertype::Snow)
            }
            KeywordAbility::ProtectionFrom(ProtectionFromQuality::LegendaryCreatures) => {
                is_creature && supertypes.contains(&Supertype::Legendary)
            }
            KeywordAbility::ProtectionFrom(ProtectionFromQuality::Opponents) => controller
                .is_some_and(|ctrl| self.controller.is_some_and(|owner| is_opp(owner, ctrl))),
            KeywordAbility::ProtectionFrom(ProtectionFromQuality::OpponentCreatures) => {
                is_creature
                    && controller.is_some_and(|ctrl| {
                        self.controller.is_some_and(|owner| is_opp(owner, ctrl))
                    })
            }
            _ => false,
        })
    }
    /// CR 702.11e: whether any `HexproofFrom` ability on this permanent blocks a source controlled by an opponent.
    pub(crate) fn hexproof_from_source(
        &self,
        colors: &BTreeSet<Color>,
        card_types: &BTreeSet<CardType>,
        subtypes: &BTreeSet<CreatureTypeId>,
        is_ability: bool,
    ) -> bool {
        self.keywords.iter().any(|keyword| match keyword {
            KeywordAbility::HexproofFrom(HexproofQuality::Color(c)) => colors.contains(c),
            KeywordAbility::HexproofFrom(HexproofQuality::Monocolored) => colors.len() == 1,
            KeywordAbility::HexproofFrom(HexproofQuality::Multicolored) => colors.len() >= 2,
            KeywordAbility::HexproofFrom(HexproofQuality::CardType(ct)) => card_types.contains(ct),
            KeywordAbility::HexproofFrom(HexproofQuality::Subtype(st)) => subtypes.contains(st),
            KeywordAbility::HexproofFrom(HexproofQuality::ActivatedOrTriggeredAbility) => {
                is_ability
            }
            KeywordAbility::HexproofFrom(HexproofQuality::EachOfItsColors) => {
                self.current_colors.iter().any(|c| colors.contains(c))
            }
            KeywordAbility::HexproofFrom(HexproofQuality::ChosenColor) => {
                self.entry_color.is_some_and(|c| colors.contains(&c))
            }
            _ => false,
        })
    }

    /// Whether the current type line can retain this shared subtype family.
    pub fn carries_creature_subtypes(&self) -> bool {
        self.current_types
            .iter()
            .copied()
            .any(CardType::carries_creature_subtypes)
    }
    /// The single recipient identity for damage dealt to this permanent (CR 120.1).
    /// Damage consequences apply independently for every applicable permanent type.
    pub fn damage_recipient(&self) -> Option<crate::damage::DamageRecipient> {
        use crate::damage::DamageRecipient;
        if self.zone != crate::object_identity::ObjectZone::Battlefield {
            return None;
        }
        if self.is_creature() {
            Some(DamageRecipient::Creature(self.object))
        } else if self.has_type(CardType::Planeswalker) {
            Some(DamageRecipient::Planeswalker(self.object))
        } else if self.has_type(CardType::Battle) {
            Some(DamageRecipient::Battle(self.object))
        } else {
            None
        }
    }
    pub fn is_creature(&self) -> bool {
        self.current_types.contains(&CardType::Creature)
    }
    pub fn has_type(&self, kind: CardType) -> bool {
        self.current_types.contains(&kind)
    }
}
#[derive(Debug, Clone, Copy)]
pub(crate) struct CharacteristicWorld<'a> {
    pub active_player: SeatId,
    pub active_planes: &'a [ObjectId],
    pub step: Option<crate::turn::Step>,
    pub participants: &'a [SeatId],
    pub life: Option<&'a crate::life::LifeState>,
    pub entry_creature_types: &'a BTreeMap<ObjectId, CreatureTypeId>,
    pub mana: &'a BTreeMap<(SeatId, crate::mana::ManaType), RulesInteger>,
    pub combat: Option<&'a crate::combat::CombatState>,
    pub cards: &'a GameObjects,
    pub programs: &'a BTreeMap<CardId, Program>,
    pub state: &'a CharacteristicState,
    pub vocabulary: &'a CreatureTypeVocabulary,
    pub name_rules: &'a spellwake_contracts::names::NameRules,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EffectInstanceKey {
    /// A donor ability at a deterministic position in one exact evaluated action cut.
    Inherited {
        source: ObjectId,
        ability: StaticAbilityId,
        donor: ObjectId,
        ordinal: usize,
    },
    /// Persistent static effect supplied by a command-zone emblem.
    Emblem(crate::emblem::EmblemId),
    /// One authored battlefield static ability supplied by a command-zone emblem.
    EmblemStatic {
        emblem: crate::emblem::EmblemId,
        ability: StaticAbilityId,
    },
    /// CR 123.5b: Ability sticker placed on a permanent with a CR 613.7 placement timestamp.
    AbilitySticker {
        object: ObjectId,
        ordinal: usize,
    },
    /// CR 123.5c: Power/toughness sticker placed on a permanent with a CR 613.7 placement timestamp.
    PtSticker {
        object: ObjectId,
        ordinal: usize,
    },
    /// Characteristic-defining effect of a printed or copied keyword.
    PrintedKeyword {
        source: ObjectId,
        keyword: KeywordAbility,
    },
    Resolved(ContinuousEffectId),
    Static {
        source: ObjectId,
        ability: StaticAbilityId,
    },
    /// Duration-scoped battlefield static ability installed by a resolving spell or ability.
    TemporaryStatic(u64),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PassBinding {
    NotProcessed,
    Processed(BTreeSet<ObjectId>),
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeneratedComponent {
    pub key: EffectInstanceKey,
    pub bucket: CharacteristicBucket,
    pub present: bool,
    pub affected: BTreeSet<ObjectId>,
    pub generated: BTreeMap<ObjectId, ResolvedPart>,
}
impl GeneratedComponent {
    pub(crate) fn same_semantics(&self, other: &Self) -> bool {
        self.present == other.present
            && self.affected == other.affected
            && self.generated == other.generated
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ComponentWait {
    pub waiting: EffectInstanceKey,
    pub prerequisite: EffectInstanceKey,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentSelection {
    pub bucket: CharacteristicBucket,
    pub generated: Vec<GeneratedComponent>,
    pub original_waits: BTreeSet<ComponentWait>,
    pub strongly_connected: Vec<BTreeSet<EffectInstanceKey>>,
    pub derived_timestamp_waits: BTreeSet<ComponentWait>,
    pub retained_outside_waits: BTreeSet<ComponentWait>,
    pub eligible: Vec<EffectInstanceKey>,
    pub chosen: EffectInstanceKey,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedComponent {
    pub key: EffectInstanceKey,
    pub bucket: CharacteristicBucket,
    pub affected: BTreeSet<ObjectId>,
    pub generated: BTreeMap<ObjectId, ResolvedPart>,
}
/// Derived record at the one physical-counter calculation between represented
/// layer 7c effects and layer 7d. It is not an occurrence or a physical write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CounterApplication {
    pub object: ObjectId,
    pub after_components: usize,
    pub counters: PowerToughnessCounters,
    pub before: PowerToughness,
    pub after: PowerToughness,
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EvaluationTrace {
    pub selections: Vec<ComponentSelection>,
    pub applied: Vec<AppliedComponent>,
    pub counter_applications: Vec<CounterApplication>,
    pub bindings: BTreeMap<EffectInstanceKey, PassBinding>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvaluatedCharacteristics {
    pub objects: BTreeMap<ObjectId, ObjectCharacteristics>,
    pub trace: EvaluationTrace,
    pub(crate) player_color_protection: BTreeMap<SeatId, BTreeSet<Color>>,
    pub(crate) player_granted_keywords: BTreeMap<SeatId, BTreeSet<KeywordAbility>>,
    pub(crate) player_sourced_keywords: BTreeMap<SeatId, Vec<(ObjectId, KeywordAbility)>>,
    pub(crate) player_targeting_restrictions:
        Vec<(SeatId, crate::program::PlayerRelation, bool, bool)>,
    pub(crate) emblem_rules: Vec<(SeatId, StaticContinuousAbility)>,
    /// Active rule-modifying temporary trigger multipliers locked to specific permanents
    /// (CR 603.2d / 613.1f, e.g. `Lwaxana Troi, Charming Guest`), evaluated independently of Layer 6 ability removal.
    pub(crate) temporary_object_trigger_multipliers: Vec<(ObjectId, super::TriggerMultiplierRule)>,
}
impl EvaluatedCharacteristics {
    /// Active protection colors of this player at the evaluated cut.
    pub fn player_protection_colors(&self, player: SeatId) -> impl Iterator<Item = Color> + '_ {
        self.player_color_protection
            .get(&player)
            .into_iter()
            .flatten()
            .copied()
    }

    /// Whether a battlefield ability forbids paying life to cast spells or activate non-mana abilities.
    pub fn life_and_creature_costs_prohibited(&self) -> bool {
        self.objects.values().any(|permanent| {
            permanent.has_battlefield_rule(|rule| {
                matches!(
                    rule,
                    StaticContinuousAbility::Restriction {
                        rule: StaticRestriction::ProhibitLifeAndCreatureCosts(_),
                        ..
                    }
                )
            })
        })
    }

    /// Whether a battlefield ability forbids paying life to activate mana abilities
    /// (Angel of Jubilation, Yasharn — NOT Karn's Sylex where `except_mana` is true).
    pub fn mana_ability_life_costs_prohibited(&self) -> bool {
        self.objects.values().any(|permanent| {
            permanent.has_battlefield_rule(|rule| {
                matches!(
                    rule,
                    StaticContinuousAbility::Restriction {
                        rule: StaticRestriction::ProhibitLifeAndCreatureCosts(
                            super::ProhibitedCostScope::LifeAndCreatures
                                | super::ProhibitedCostScope::LifeAndNonlandPermanents
                                | super::ProhibitedCostScope::LifeOnly { except_mana: false }
                        ),
                        ..
                    }
                )
            })
        })
    }

    /// Whether a battlefield ability forbids sacrificing `card` to cast spells or activate abilities.
    pub fn sacrifice_cost_prohibited(&self, card: &ObjectCharacteristics) -> bool {
        self.objects.values().any(|permanent| {
            permanent.has_battlefield_rule(|rule| {
                let StaticContinuousAbility::Restriction {
                    rule: StaticRestriction::ProhibitLifeAndCreatureCosts(scope),
                    ..
                } = rule
                else {
                    return false;
                };
                match scope {
                    super::ProhibitedCostScope::LifeAndCreatures => card.is_creature(),
                    super::ProhibitedCostScope::LifeAndNonlandPermanents => {
                        !card.has_type(CardType::Land)
                    }
                    super::ProhibitedCostScope::LifeOnly { .. } => false,
                }
            })
        })
    }

    /// Whether a battlefield ability protects a player from opposing sacrifice effects.
    pub(crate) fn ignores_opposing_sacrifices(&self, player: SeatId) -> bool {
        self.objects.values().any(|permanent| {
            permanent.controller == Some(player)
                && permanent.has_battlefield_rule(|rule| {
                    matches!(
                        rule,
                        StaticContinuousAbility::Restriction {
                            rule: StaticRestriction::ProhibitOpponentsCausingSacrifice,
                            ..
                        } | StaticContinuousAbility::OpponentEffectProhibition {
                            kind: super::OpponentEffectProhibitionKind::DiscardOrSacrifice,
                            ..
                        }
                    )
                })
        })
    }

    /// Whether a battlefield ability protects a player from opposing discard effects (Tamiyo, Collector of Tales).
    pub(crate) fn ignores_opposing_discards(&self, player: SeatId) -> bool {
        self.objects.values().any(|permanent| {
            permanent.controller == Some(player)
                && permanent.has_battlefield_rule(|rule| {
                    matches!(
                        rule,
                        StaticContinuousAbility::OpponentEffectProhibition {
                            kind: super::OpponentEffectProhibitionKind::DiscardOrSacrifice,
                            ..
                        }
                    )
                })
        })
    }

    /// Whether an active static restriction or Equipment prohibits sacrificing this permanent.
    pub fn sacrifice_prohibited(&self, object: ObjectId) -> bool {
        if self
            .get(object)
            .is_some_and(|p| p.cannot_be_sacrificed || p.cant_leave_battlefield)
        {
            return true;
        }
        self.get(object).is_some_and(ObjectCharacteristics::is_creature)
            && self.objects.values().any(|equipment| {
                equipment.zone == ObjectZone::Battlefield
                    && !equipment.phased_out
                    && equipment.abilities.all_attack_requirements().any(|req| {
                        req == crate::program::AttackRequirement::EquippedCannotAttackControllerOrBeSacrificed
                    })
                    && equipment.attached_to == Some(crate::targets::TargetRef::Object(object))
            })
    }

    /// Distinct sources of a replicate grant in stable source/ability order.
    pub(crate) fn replicate_grants(
        &self,
        actor: SeatId,
        spell: &ObjectCharacteristics,
    ) -> Vec<EffectInstanceKey> {
        self.objects
            .values()
            .filter(|o| {
                o.zone == ObjectZone::Battlefield && !o.phased_out && o.controller == Some(actor)
            })
            .flat_map(|source| {
                source
                    .printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&source.printed_text.additional_battlefield_abilities)
                    .filter_map(move |rule| {
                        let StaticContinuousAbility::CastPermission {
                            id,
                            permission: CastPermissionRule::SubtypeSpellsHaveReplicate(subtype),
                        } = rule
                        else {
                            return None;
                        };
                        (spell.current_creature_subtypes.contains(subtype)
                            && (source.abilities.continuous == Some(*id)
                                || source
                                    .abilities
                                    .additional_battlefield_abilities
                                    .contains(id)))
                        .then_some(EffectInstanceKey::Static {
                            source: source.object,
                            ability: *id,
                        })
                    })
            })
            .collect()
    }
    pub fn grants_improvise(&self, actor: SeatId) -> bool {
        self.controlled_rules(actor, |a| {
            matches!(
                a,
                StaticContinuousAbility::CostModifier {
                    modifier: SpellCostModifier::NonartifactSpellsHaveImprovise,
                    ..
                }
            )
        }) > 0
    }

    pub(crate) fn controlled_rule_sources<'a>(
        &'a self,
        controller: SeatId,
        predicate: impl Fn(&StaticContinuousAbility) -> bool + Copy + 'a,
    ) -> impl Iterator<Item = ObjectId> + 'a {
        self.objects
            .values()
            .filter(move |permanent| {
                permanent.zone == ObjectZone::Battlefield
                    && !permanent.phased_out
                    && permanent.controller == Some(controller)
            })
            .flat_map(move |permanent| {
                permanent
                    .printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&permanent.printed_text.additional_battlefield_abilities)
                    .filter(move |ability| {
                        predicate(ability)
                            && (permanent.abilities.continuous == Some(ability.id())
                                || permanent
                                    .abilities
                                    .additional_battlefield_abilities
                                    .contains(&ability.id()))
                    })
                    .map(|_| permanent.object)
            })
    }

    pub(crate) fn controlled_rules(
        &self,
        controller: SeatId,
        predicate: impl Fn(&StaticContinuousAbility) -> bool + Copy,
    ) -> usize {
        self.controlled_rule_sources(controller, predicate).count()
            + self
                .emblem_rules
                .iter()
                .filter(|(seat, ability)| *seat == controller && predicate(ability))
                .count()
    }

    /// Threshold for lethal marked damage, including trample assignment, at this exact cut.
    pub(crate) fn lethal_damage_threshold(
        &self,
        creature: &ObjectCharacteristics,
    ) -> Option<RulesInteger> {
        let pt = &creature.power_toughness.as_ref()?.derived;
        let power = creature.controller.is_some_and(|ctrl| {
            self.controlled_rules(ctrl, |ability| {
                matches!(
                    ability,
                    StaticContinuousAbility::DamageRule {
                        rule: StaticDamageRule::LethalUsesPower,
                        ..
                    }
                )
            }) > 0
        });
        Some(if power {
            pt.power.clone().max(1.into())
        } else {
            pt.toughness.clone()
        })
    }

    pub(crate) fn has_other_controlled_creatures(
        &self,
        controller: SeatId,
        source: ObjectId,
    ) -> bool {
        self.objects.values().any(|permanent| {
            permanent.object != source
                && permanent.zone == ObjectZone::Battlefield
                && !permanent.phased_out
                && permanent.controller == Some(controller)
                && permanent.is_creature()
        })
    }

    pub(crate) fn controlled_creature_count(&self, controller: SeatId) -> usize {
        self.objects
            .values()
            .filter(|permanent| {
                permanent.zone == ObjectZone::Battlefield
                    && !permanent.phased_out
                    && permanent.controller == Some(controller)
                    && permanent.is_creature()
            })
            .count()
    }

    pub(crate) fn auras_and_equipment_attached_to(&self, host: ObjectId) -> RulesInteger {
        RulesInteger::from_usize(
            self.objects
                .values()
                .filter(|p| {
                    p.zone == ObjectZone::Battlefield
                        && !p.phased_out
                        && p.attached_to == Some(crate::targets::TargetRef::Object(host))
                        && match p.attachment_kind {
                            Some(crate::attachment::AttachmentKind::Equipment) => {
                                p.has_type(CardType::Artifact)
                            }
                            Some(crate::attachment::AttachmentKind::Aura(_)) => {
                                p.has_type(CardType::Enchantment)
                            }
                            _ => false,
                        }
                })
                .count(),
        )
    }
    pub(crate) fn equipment_attached_to(&self, host: ObjectId) -> RulesInteger {
        RulesInteger::from_usize(
            self.objects
                .values()
                .filter(|object| {
                    object.zone == ObjectZone::Battlefield
                        && !object.phased_out
                        && object.attached_to == Some(crate::targets::TargetRef::Object(host))
                        && object.attachment_kind
                            == Some(crate::attachment::AttachmentKind::Equipment)
                        && object.has_type(CardType::Artifact)
                })
                .count(),
        )
    }

    pub fn get(&self, object: ObjectId) -> Option<&ObjectCharacteristics> {
        self.objects.get(&object)
    }
}
