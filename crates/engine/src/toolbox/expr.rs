//! Universal composable boolean [`ConditionExpr`] algebra.
//!
//! Shared across effects (`Instruction::BranchCondition`), triggers (`TriggerSpec::intervening_if`),
//! static abilities (`PermanentSelector::source_condition`, `StaticContinuousAbility`),
//! replacement abilities, and activated ability restrictions (`ActivationRestriction::Condition`).

use crate::{
    characteristics::{Color, ControllerSelector, KeywordAbility, PermanentSelector},
    effects::CounterKind,
    program::{
        BodyContext, CardType, Comparison, CounterSubjectRef, DefinitionError, MatchObjectRef,
        ObjectClause, ObjectColorFilter, ObjectFilter, ObjectFilterFlags, ObjectStatKind,
        PhaseCheck, PlayerStatExpr, PowerFilter, PreviousTurnCastCondition, ResolutionCondition,
        ResolvingPlayer, SourceStateExpr, SplitHalf, StatAggregate, ValueExpr, ValueZone,
    },
    toolbox::{
        env::BindingId,
        query::{ObjectQuery, PlayerSelector},
        tags::{TagKey, TagValue},
    },
    turn::Step,
};
use spellwake_contracts::{
    RulesInteger,
    creature_types::{CreatureTypeId, CreatureTypeVocabulary},
};

/// Composable boolean expression evaluated against live game state, world snapshots, and [`crate::toolbox::ExecEnv`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConditionExpr {
    /// Constant boolean literal.
    Always(bool),
    /// Numeric comparison between any two [`ValueExpr`]s.
    Compare {
        left: Box<ValueExpr>,
        op: Comparison,
        right: Box<ValueExpr>,
    },
    /// Read a boolean flag from [`crate::toolbox::ExecEnv`] (defaults to `false` if unset).
    BoundBool(BindingId),
    /// True if any object resolved by `query` currently has at least one counter of the
    /// `CounterKind` bound at `kind_binding` in [`crate::toolbox::ExecEnv`] (false if unbound).
    ObjectHasBoundCounterKind {
        query: Box<ObjectQuery>,
        kind_binding: BindingId,
    },
    /// True if `query` resolves to at least one object.
    NonEmpty(Box<ObjectQuery>),
    /// True if every object returned by `query` (and at least one when `require_non_empty`) matches `filter`.
    AllMatch {
        query: Box<ObjectQuery>,
        filter: Box<ObjectFilter>,
        require_non_empty: bool,
    },
    /// True if at least one object returned by `query` matches `filter`.
    AnyMatch {
        query: Box<ObjectQuery>,
        filter: Box<ObjectFilter>,
    },
    /// True if at least one object returned by `query` carries `key` (matching `value` if specified).
    HasTag {
        query: Box<ObjectQuery>,
        key: TagKey,
        value: Option<TagValue>,
    },
    /// Logical conjunction (short-circuiting).
    And(Vec<ConditionExpr>),
    /// Logical disjunction (short-circuiting).
    Or(Vec<ConditionExpr>),
    /// Logical negation.
    Not(Box<ConditionExpr>),
    /// Typed resolution-time scalar comparison condition.
    Resolution(Box<ResolutionCondition>),
    /// True while the source Room permanent has the specified door half unlocked (CR 709.5).
    RoomDoorUnlocked(SplitHalf),
    /// Compare the source Class permanent's current level against `level` (CR 716).
    ClassLevel { op: Comparison, level: u8 },
    /// Compare the count of battlefield permanents matching `selector` against `count`.
    SelectorCount {
        selector: Box<PermanentSelector>,
        op: Comparison,
        count: u16,
    },
    /// Compare the number of seats resolved by `selector` against `count`.
    PlayerCount {
        selector: Box<PlayerSelector>,
        op: Comparison,
        count: u16,
    },
    /// True while the source Aura or Equipment is attached to a permanent matching `selector`.
    AttachedHostMatches(Box<PermanentSelector>),
    /// True when the previous turn's cast pattern matches `expected` (Innistrad transform triggers).
    PreviousTurnCasts(PreviousTurnCastCondition),
    /// True when the triggering activated ability occurrence is not a mana ability.
    TriggeringAbilityNotMana,
    /// True while the controller controls the source's meld pair (unsupported legacy guard).
    ControlsMeldPair,
    /// True while the controller controls at least `minimum` battlefield permanents matching `filter`
    /// that share a name.
    ControlsSameNameCount {
        filter: Box<ObjectFilter>,
        minimum: u8,
    },
    /// True while any single active opponent lost at least `minimum` life this turn.
    AnyOpponentLostLifeAtLeast(u8),
    /// True when the resolving spell or ability's chosen target is a player.
    TargetIsPlayer,
    /// True when at least `min_count` distinct damage sources matching `source_filter` each dealt
    /// at least `min_damage` damage (combat-only when `combat_only`) this turn to the specified
    /// recipient(s). When both `recipient_player` and `recipient_object` are `None`, any recipient
    /// qualifies.
    TurnDamageSources {
        source_filter: Box<ObjectFilter>,
        recipient_player: Option<Box<PlayerSelector>>,
        recipient_object: Option<Box<ObjectQuery>>,
        combat_only: bool,
        min_count: u16,
        min_damage: u16,
    },
    /// True when the two creatures resolved by `subject` could legally exchange blocking
    /// relationships (`as_attackers == false`: two blockers exchanging the attackers each is
    /// blocking; `as_attackers == true`: two attackers exchanging the blockers blocking each).
    EachCouldExchangeBlockers {
        subject: Box<ObjectQuery>,
        as_attackers: bool,
    },
    /// True when any spell on the stack resolved by `subject` would destroy a battlefield
    /// permanent matching `filter` if it resolved right now (CR 701.8, e.g. Equinox).
    SpellWouldDestroy {
        subject: Box<ObjectQuery>,
        filter: Box<ObjectFilter>,
    },
    /// True when `subject` resolves to one or more objects and all of them share at least one
    /// standard MTG card type (CR 300.1, e.g. `All Good Things...`).
    AllShareCardType { subject: Box<ObjectQuery> },
    /// True when at least one object resolved by `query` has an activated ability whose cost and
    /// executable body match `ability` (`Oddric, Lunar Marquis`).
    AnyObjectHasActivatedAbility {
        query: Box<ObjectQuery>,
        ability: Box<crate::activated::ActivatedAbility>,
    },
}

impl ConditionExpr {
    pub fn materialize_instance_tags(&mut self, instance_id: u64) {
        match self {
            Self::Compare { left, right, .. } => {
                left.materialize_instance_tags(instance_id);
                right.materialize_instance_tags(instance_id);
            }
            Self::ObjectHasBoundCounterKind { query, .. }
            | Self::NonEmpty(query)
            | Self::AllMatch { query, .. }
            | Self::AnyMatch { query, .. }
            | Self::AnyObjectHasActivatedAbility { query, .. } => {
                query.materialize_instance_tags(instance_id);
            }
            Self::HasTag { query, key, .. } => {
                query.materialize_instance_tags(instance_id);
                key.materialize_for_instance(instance_id);
            }
            Self::And(cs) | Self::Or(cs) => {
                for c in cs {
                    c.materialize_instance_tags(instance_id);
                }
            }
            Self::Not(c) => c.materialize_instance_tags(instance_id),
            Self::PlayerCount { selector, .. } => selector.materialize_instance_tags(instance_id),
            Self::TurnDamageSources {
                recipient_player,
                recipient_object,
                ..
            } => {
                if let Some(p) = recipient_player {
                    p.materialize_instance_tags(instance_id);
                }
                if let Some(q) = recipient_object {
                    q.materialize_instance_tags(instance_id);
                }
            }
            Self::EachCouldExchangeBlockers { subject, .. }
            | Self::SpellWouldDestroy { subject, .. }
            | Self::AllShareCardType { subject } => {
                subject.materialize_instance_tags(instance_id);
            }
            Self::Always(_)
            | Self::BoundBool(_)
            | Self::Resolution(_)
            | Self::RoomDoorUnlocked(_)
            | Self::ClassLevel { .. }
            | Self::SelectorCount { .. }
            | Self::AttachedHostMatches(_)
            | Self::PreviousTurnCasts(_)
            | Self::TriggeringAbilityNotMana
            | Self::ControlsMeldPair
            | Self::ControlsSameNameCount { .. }
            | Self::AnyOpponentLostLifeAtLeast(_)
            | Self::TargetIsPlayer => {}
        }
    }

    /// Construct a numeric comparison condition.
    #[must_use]
    pub fn compare(left: ValueExpr, op: Comparison, right: ValueExpr) -> Self {
        Self::Compare {
            left: Box::new(left),
            op,
            right: Box::new(right),
        }
    }

    /// Construct a condition from a [`ResolutionCondition`].
    #[must_use]
    pub fn from_resolution(cond: ResolutionCondition) -> Self {
        Self::compare(cond.left, cond.comparison, cond.right)
    }

    /// Logical conjunction of two conditions, flattening nested `And`s.
    #[must_use]
    pub fn and(a: Self, b: Self) -> Self {
        match (a, b) {
            (Self::And(mut xs), Self::And(ys)) => {
                xs.extend(ys);
                Self::And(xs)
            }
            (Self::And(mut xs), other) => {
                xs.push(other);
                Self::And(xs)
            }
            (other, Self::And(mut ys)) => {
                ys.insert(0, other);
                Self::And(ys)
            }
            (x, y) => Self::And(vec![x, y]),
        }
    }

    /// Logical disjunction of two conditions, flattening nested `Or`s.
    #[must_use]
    pub fn or(a: Self, b: Self) -> Self {
        match (a, b) {
            (Self::Or(mut xs), Self::Or(ys)) => {
                xs.extend(ys);
                Self::Or(xs)
            }
            (Self::Or(mut xs), other) => {
                xs.push(other);
                Self::Or(xs)
            }
            (other, Self::Or(mut ys)) => {
                ys.insert(0, other);
                Self::Or(ys)
            }
            (x, y) => Self::Or(vec![x, y]),
        }
    }

    /// Logical negation.
    #[must_use]
    pub fn negated(self) -> Self {
        Self::Not(Box::new(self))
    }

    fn ge(expr: ValueExpr, n: i64) -> Self {
        Self::compare(expr, Comparison::GreaterOrEqual, ValueExpr::literal(n))
    }

    fn eq_int(expr: ValueExpr, n: i64) -> Self {
        Self::compare(expr, Comparison::Equal, ValueExpr::literal(n))
    }

    /// Currently during a specific turn step.
    #[must_use]
    pub fn during_step(step: Step) -> Self {
        Self::ge(
            ValueExpr::PlayerStat(PlayerStatExpr::IsInStep { step, player: None }),
            1,
        )
    }

    /// Currently during a specific step of the controller's turn.
    #[must_use]
    pub fn during_own_step(step: Step) -> Self {
        Self::ge(
            ValueExpr::PlayerStat(PlayerStatExpr::IsInStep {
                step,
                player: Some(ResolvingPlayer::Controller),
            }),
            1,
        )
    }

    /// Currently during the combat phase.
    #[must_use]
    pub fn during_combat() -> Self {
        Self::ge(
            ValueExpr::PlayerStat(PlayerStatExpr::IsInPhase {
                phase: PhaseCheck::Combat,
                player: None,
            }),
            1,
        )
    }

    /// It is currently the controller's turn.
    #[must_use]
    pub fn controllers_turn() -> Self {
        Self::ge(
            ValueExpr::PlayerStat(PlayerStatExpr::PlayerIsActivePlayer(
                crate::program::ResolvingPlayer::Controller,
            )),
            1,
        )
    }

    /// It is currently an opponent's turn.
    #[must_use]
    pub fn opponents_turn() -> Self {
        Self::eq_int(
            ValueExpr::PlayerStat(PlayerStatExpr::PlayerIsActivePlayer(
                crate::program::ResolvingPlayer::Controller,
            )),
            0,
        )
    }

    /// Morbid: at least one creature died this turn.
    #[must_use]
    pub fn morbid() -> Self {
        Self::ge(
            ValueExpr::PlayerStat(PlayerStatExpr::CreaturesDiedThisTurn),
            1,
        )
    }

    /// Delirium: four or more card types among cards in controller's graveyard.
    #[must_use]
    pub fn delirium() -> Self {
        Self::ge(
            ValueExpr::PlayerStat(PlayerStatExpr::GraveyardDistinctCardTypes(
                crate::program::AffectedPlayers::One(crate::program::ResolvingPlayer::Controller),
            )),
            4,
        )
    }

    /// Controller has the city's blessing.
    #[must_use]
    pub fn has_city_blessing() -> Self {
        Self::ge(
            ValueExpr::PlayerStat(PlayerStatExpr::ControllerHasDesignation(
                crate::characteristics::ThresholdDesignation::CitysBlessing,
            )),
            1,
        )
    }

    /// Controller has an enduring story (Storied).
    #[must_use]
    pub fn has_enduring_story() -> Self {
        Self::ge(
            ValueExpr::PlayerStat(PlayerStatExpr::ControllerHasDesignation(
                crate::characteristics::ThresholdDesignation::EnduringStory,
            )),
            1,
        )
    }

    /// Controller (or an opponent if `opponent` is true) is the monarch.
    #[must_use]
    pub fn monarch(opponent: bool) -> Self {
        let stat = if opponent {
            PlayerStatExpr::OpponentIsMonarch
        } else {
            PlayerStatExpr::ControllerIsMonarch
        };
        Self::ge(ValueExpr::PlayerStat(stat), 1)
    }

    /// Controller has strictly fewer than `limit` cards in hand.
    #[must_use]
    pub fn hand_size_below(limit: u8) -> Self {
        Self::compare(
            ValueExpr::PlayerStat(PlayerStatExpr::PlayerHandSize(ResolvingPlayer::Controller)),
            Comparison::Less,
            ValueExpr::literal(i64::from(limit)),
        )
    }

    /// Controller has no cards in hand.
    #[must_use]
    pub fn empty_hand() -> Self {
        Self::eq_int(
            ValueExpr::PlayerStat(PlayerStatExpr::PlayerHandSize(ResolvingPlayer::Controller)),
            0,
        )
    }

    /// Controller controls at least `minimum` permanents with creature subtype `kind`.
    #[must_use]
    pub fn controls_subtype(kind: CreatureTypeId, minimum: u16) -> Self {
        Self::ge(ValueExpr::controlled_subtype(kind), i64::from(minimum))
    }

    /// An opponent controls at least one permanent with creature subtype `kind`.
    #[must_use]
    pub fn opponent_controls_subtype(kind: CreatureTypeId) -> Self {
        Self::ge(
            ValueExpr::count_battlefield(ObjectFilter::any().opposing().with_subtype(kind)),
            1,
        )
    }

    /// Controller controls at least `minimum` permanents matching `filter`.
    #[must_use]
    pub fn controls_matching(filter: ObjectFilter, minimum: u16) -> Self {
        Self::ge(
            ValueExpr::count_player_battlefield(ResolvingPlayer::Controller, filter),
            i64::from(minimum),
        )
    }

    /// Controller controls exactly `count` creatures.
    #[must_use]
    pub fn controlled_creature_count(count: u16) -> Self {
        Self::eq_int(
            ValueExpr::count_battlefield(ObjectFilter::creature().controlled()),
            i64::from(count),
        )
    }

    /// Controller controls no creatures other than the ability source.
    #[must_use]
    pub fn no_other_controlled_creatures() -> Self {
        Self::eq_int(
            ValueExpr::count_battlefield(
                ObjectFilter::creature()
                    .controlled()
                    .other_than_ability_source(),
            ),
            0,
        )
    }

    /// Controller controls a creature with power at least `minimum`.
    #[must_use]
    pub fn controlled_creature_power_at_least(minimum: u16) -> Self {
        Self::ge(
            ValueExpr::count_battlefield(
                ObjectFilter::creature()
                    .controlled()
                    .with_power(PowerFilter::AtLeast(minimum as i16)),
            ),
            1,
        )
    }

    /// Total power of creatures controller controls is at least `minimum`.
    #[must_use]
    pub fn total_controlled_power_at_least(minimum: u16) -> Self {
        Self::ge(
            ValueExpr::aggregate(
                ObjectFilter::creature().controlled(),
                ObjectStatKind::Power,
                StatAggregate::Sum,
            ),
            i64::from(minimum),
        )
    }

    /// Controller controls their own commander on the battlefield.
    #[must_use]
    pub fn controls_own_commander() -> Self {
        Self::ge(
            ValueExpr::count_battlefield(
                ObjectFilter::any()
                    .controlled()
                    .owned()
                    .with_flags(ObjectFilterFlags::COMMANDER_ONLY),
            ),
            1,
        )
    }

    /// Controller controls an artifact tied for the greatest mana value among all artifacts.
    #[must_use]
    pub fn controls_greatest_artifact() -> Self {
        Self::and(
            Self::ge(ValueExpr::controlled_type(CardType::Artifact), 1),
            Self::compare(
                ValueExpr::aggregate(
                    ObjectFilter::artifact().controlled(),
                    ObjectStatKind::ManaValue,
                    StatAggregate::Max,
                ),
                Comparison::GreaterOrEqual,
                ValueExpr::aggregate(
                    ObjectFilter::artifact(),
                    ObjectStatKind::ManaValue,
                    StatAggregate::Max,
                ),
            ),
        )
    }

    /// Source permanent has at least one loyalty counter.
    #[must_use]
    pub fn source_has_loyalty() -> Self {
        Self::source_counter_at_least(CounterKind::Loyalty, 1)
    }

    /// Source permanent has at least `minimum` counters of `kind`.
    #[must_use]
    pub fn source_counter_at_least(kind: CounterKind, minimum: u16) -> Self {
        Self::ge(
            ValueExpr::counters(CounterSubjectRef::AbilitySource, Some(kind)),
            i64::from(minimum),
        )
    }

    /// Source permanent's Impending cost was paid (CR 702.176a, including spell copies).
    #[must_use]
    pub fn source_impending_paid() -> Self {
        Self::ge(
            ValueExpr::SourceState(crate::program::SourceStateExpr::ImpendingPaid),
            1,
        )
    }

    /// Source permanent has at least `minimum` total counters of any kind.
    #[must_use]
    pub fn source_any_counter_at_least(minimum: u16) -> Self {
        Self::ge(
            ValueExpr::counters(CounterSubjectRef::AbilitySource, None),
            i64::from(minimum),
        )
    }

    /// Source permanent matches `filter`.
    #[must_use]
    pub fn source_matches(filter: ObjectFilter) -> Self {
        Self::ge(
            ValueExpr::object_matches(MatchObjectRef::AbilitySource, filter),
            1,
        )
    }

    /// Source permanent currently has `keyword`.
    #[must_use]
    pub fn source_has_keyword(keyword: KeywordAbility) -> Self {
        Self::source_matches(ObjectFilter::any().with_keyword(keyword))
    }

    /// Source permanent is tapped.
    #[must_use]
    pub fn source_is_tapped() -> Self {
        Self::source_matches(ObjectFilter::Clause(ObjectClause::any().tapped()))
    }

    /// Source permanent is untapped.
    #[must_use]
    pub fn source_is_untapped() -> Self {
        Self::source_matches(ObjectFilter::Clause(ObjectClause::any().untapped()))
    }

    /// Source permanent is equipped.
    #[must_use]
    pub fn source_is_equipped() -> Self {
        Self::source_matches(ObjectFilter::any().with_flags(ObjectFilterFlags::EQUIPPED))
    }

    /// Source permanent is enchanted.
    #[must_use]
    pub fn source_is_enchanted() -> Self {
        Self::source_matches(ObjectFilter::any().with_flags(ObjectFilterFlags::ENCHANTED))
    }

    /// Source permanent is unrenowned.
    #[must_use]
    pub fn unrenowned_source() -> Self {
        Self::eq_int(ValueExpr::SourceState(SourceStateExpr::Renowned), 0)
    }

    /// Source permanent is saddled.
    #[must_use]
    pub fn source_saddled() -> Self {
        Self::ge(ValueExpr::SourceState(SourceStateExpr::Saddled), 1)
    }

    /// Source permanent did not attack this turn.
    #[must_use]
    pub fn source_did_not_attack_this_turn() -> Self {
        Self::eq_int(ValueExpr::SourceState(SourceStateExpr::AttackedThisTurn), 0)
    }

    /// Source permanent entered the battlefield this turn.
    #[must_use]
    pub fn source_entered_this_turn() -> Self {
        Self::ge(ValueExpr::SourceState(SourceStateExpr::EnteredThisTurn), 1)
    }

    /// Source permanent is paired via soulbond.
    #[must_use]
    pub fn source_paired() -> Self {
        Self::ge(ValueExpr::SourceState(SourceStateExpr::Paired), 1)
    }

    /// Source Case permanent is solved.
    #[must_use]
    pub fn source_is_solved() -> Self {
        Self::ge(ValueExpr::SourceState(SourceStateExpr::Solved), 1)
    }

    /// Source Case permanent is not solved.
    #[must_use]
    pub fn source_is_unsolved() -> Self {
        Self::eq_int(ValueExpr::SourceState(SourceStateExpr::Solved), 0)
    }

    /// Source permanent is prepared.
    #[must_use]
    pub fn source_is_prepared() -> Self {
        Self::ge(ValueExpr::SourceState(SourceStateExpr::Prepared), 1)
    }

    /// Source permanent is harnessed (CR 701.64).
    #[must_use]
    pub fn source_is_harnessed() -> Self {
        Self::ge(ValueExpr::SourceState(SourceStateExpr::Harnessed), 1)
    }
    /// Source permanent is motivated (`Lazier Goblin`).
    #[must_use]
    pub fn source_is_motivated() -> Self {
        Self::ge(ValueExpr::SourceState(SourceStateExpr::Motivated), 1)
    }

    /// Source permanent's entry option index equals `option`.
    #[must_use]
    pub fn source_entry_option(option: u8) -> Self {
        Self::ge(
            ValueExpr::SourceState(SourceStateExpr::EntryOptionChosen(option)),
            1,
        )
    }

    /// Source Class permanent is at least `min` level.
    #[must_use]
    pub const fn source_class_level_at_least(min: u8) -> Self {
        Self::ClassLevel {
            op: Comparison::GreaterOrEqual,
            level: min,
        }
    }

    /// Source Class permanent is at exactly `level`.
    #[must_use]
    pub const fn source_class_level_exact(level: u8) -> Self {
        Self::ClassLevel {
            op: Comparison::Equal,
            level,
        }
    }

    /// Source Room permanent has the specified door locked.
    #[must_use]
    pub fn room_door_locked(half: SplitHalf) -> Self {
        Self::RoomDoorUnlocked(half).negated()
    }

    /// Controller has not activated a loyalty ability this turn.
    #[must_use]
    pub fn no_loyalty_activation_this_turn() -> Self {
        Self::eq_int(
            ValueExpr::PlayerStat(PlayerStatExpr::LoyaltyActivatedThisTurn),
            0,
        )
    }

    /// Controller created a token this turn.
    #[must_use]
    pub fn created_token_this_turn() -> Self {
        Self::ge(
            ValueExpr::PlayerStat(PlayerStatExpr::CreatedTokensThisTurn),
            1,
        )
    }

    /// An opponent controls more lands than controller.
    #[must_use]
    pub fn opponent_has_more_lands() -> Self {
        Self::ge(
            ValueExpr::PlayerStat(PlayerStatExpr::OpponentsWithMoreLandsThanController),
            1,
        )
    }

    /// The related/damaged player controls more lands than controller.
    #[must_use]
    pub fn defending_player_has_more_lands() -> Self {
        Self::compare(
            ValueExpr::count_player_battlefield(
                ResolvingPlayer::UniqueRelatedPlayer,
                ObjectFilter::land(),
            ),
            Comparison::Greater,
            ValueExpr::count_battlefield(ObjectFilter::land().controlled()),
        )
    }

    /// `color` is the most common permanent color on the battlefield (or tied if `or_tied`).
    #[must_use]
    pub fn most_common_permanent_color(color: Color, or_tied: bool) -> Self {
        const ALL: [Color; 5] = [
            Color::White,
            Color::Blue,
            Color::Black,
            Color::Red,
            Color::Green,
        ];
        let op = if or_tied {
            Comparison::GreaterOrEqual
        } else {
            Comparison::Greater
        };
        let target = ValueExpr::count_battlefield(
            ObjectFilter::any().with_color(ObjectColorFilter::has(color)),
        );
        Self::And(
            ALL.into_iter()
                .filter(|&other| other != color)
                .map(|other| {
                    Self::compare(
                        target.clone(),
                        op,
                        ValueExpr::count_battlefield(
                            ObjectFilter::any().with_color(ObjectColorFilter::has(other)),
                        ),
                    )
                })
                .collect(),
        )
    }

    /// Controller controls at least `minimum` permanents matching `selector`.
    #[must_use]
    pub fn controls_selector_at_least(mut selector: PermanentSelector, minimum: u16) -> Self {
        if selector.controller == ControllerSelector::Any {
            selector.controller = ControllerSelector::SourceController;
        }
        Self::SelectorCount {
            selector: Box::new(selector),
            op: Comparison::GreaterOrEqual,
            count: minimum,
        }
    }

    /// Opponents control at least `minimum` permanents matching `selector`.
    #[must_use]
    pub fn opponent_controls_selector_at_least(
        mut selector: PermanentSelector,
        minimum: u16,
    ) -> Self {
        if selector.controller == ControllerSelector::Any {
            selector.controller = ControllerSelector::Opponents;
        }
        Self::SelectorCount {
            selector: Box::new(selector),
            op: Comparison::GreaterOrEqual,
            count: minimum,
        }
    }

    /// Whether this condition depends on an announced target.
    #[must_use]
    pub fn uses_target(&self) -> bool {
        match self {
            Self::Always(_)
            | Self::BoundBool(_)
            | Self::RoomDoorUnlocked(_)
            | Self::ClassLevel { .. }
            | Self::SelectorCount { .. }
            | Self::AttachedHostMatches(_)
            | Self::PreviousTurnCasts(_)
            | Self::TriggeringAbilityNotMana
            | Self::ControlsMeldPair
            | Self::AnyOpponentLostLifeAtLeast(_) => false,
            Self::TargetIsPlayer => true,
            Self::PlayerCount { selector, .. } => selector.uses_target(),
            Self::Compare { left, right, .. } => left.uses_target() || right.uses_target(),
            Self::Resolution(cond) => cond.left.uses_target() || cond.right.uses_target(),
            Self::NonEmpty(q)
            | Self::HasTag { query: q, .. }
            | Self::ObjectHasBoundCounterKind { query: q, .. }
            | Self::EachCouldExchangeBlockers { subject: q, .. }
            | Self::AllShareCardType { subject: q }
            | Self::AnyObjectHasActivatedAbility { query: q, .. } => q.uses_target(),
            Self::AllMatch { query, filter, .. }
            | Self::AnyMatch { query, filter }
            | Self::SpellWouldDestroy {
                subject: query,
                filter,
            } => query.uses_target() || filter.uses_target_permanent(),
            Self::ControlsSameNameCount { filter, .. } => filter.uses_target_permanent(),
            Self::And(cs) | Self::Or(cs) => cs.iter().any(Self::uses_target),
            Self::Not(c) => c.uses_target(),
            Self::TurnDamageSources {
                recipient_player,
                recipient_object,
                ..
            } => {
                recipient_player
                    .as_deref()
                    .is_some_and(PlayerSelector::uses_target)
                    || recipient_object
                        .as_deref()
                        .is_some_and(ObjectQuery::uses_target)
            }
        }
    }

    /// Whether this condition references `ResolvingPlayer::DefendingPlayer` or
    /// `ControllerFilter::DefendingPlayer`.
    #[must_use]
    pub fn references_defending_player(&self) -> bool {
        self.references_resolving_player(crate::program::ResolvingPlayer::DefendingPlayer)
    }

    /// Whether this condition references `role` (or its matching `ControllerFilter`).
    #[must_use]
    pub fn references_resolving_player(&self, role: crate::program::ResolvingPlayer) -> bool {
        match self {
            Self::Always(_)
            | Self::BoundBool(_)
            | Self::RoomDoorUnlocked(_)
            | Self::ClassLevel { .. }
            | Self::PreviousTurnCasts(_)
            | Self::TriggeringAbilityNotMana
            | Self::ControlsMeldPair
            | Self::AnyOpponentLostLifeAtLeast(_)
            | Self::AttachedHostMatches(_)
            | Self::SelectorCount { .. }
            | Self::TargetIsPlayer => false,
            Self::ControlsSameNameCount { filter, .. } => filter.has_resolving_player_role(role),
            Self::PlayerCount { selector, .. } => selector.references_resolving_player(role),
            Self::Compare { left, right, .. } => {
                left.references_resolving_player(role) || right.references_resolving_player(role)
            }
            Self::Resolution(cond) => {
                cond.left.references_resolving_player(role)
                    || cond.right.references_resolving_player(role)
            }
            Self::NonEmpty(q)
            | Self::HasTag { query: q, .. }
            | Self::ObjectHasBoundCounterKind { query: q, .. }
            | Self::EachCouldExchangeBlockers { subject: q, .. }
            | Self::AllShareCardType { subject: q }
            | Self::AnyObjectHasActivatedAbility { query: q, .. } => {
                q.references_resolving_player(role)
            }
            Self::AllMatch { query, filter, .. }
            | Self::AnyMatch { query, filter }
            | Self::SpellWouldDestroy {
                subject: query,
                filter,
            } => query.references_resolving_player(role) || filter.has_resolving_player_role(role),
            Self::And(cs) | Self::Or(cs) => cs.iter().any(|c| c.references_resolving_player(role)),
            Self::Not(c) => c.references_resolving_player(role),
            Self::TurnDamageSources {
                source_filter,
                recipient_player,
                recipient_object,
                ..
            } => {
                source_filter.has_resolving_player_role(role)
                    || recipient_player
                        .as_deref()
                        .is_some_and(|p| p.references_resolving_player(role))
                    || recipient_object
                        .as_deref()
                        .is_some_and(|o| o.references_resolving_player(role))
            }
        }
    }

    /// Whether this condition reads state tied to a battlefield source permanent.
    #[must_use]
    pub fn uses_source(&self) -> bool {
        match self {
            Self::Always(_)
            | Self::BoundBool(_)
            | Self::ObjectHasBoundCounterKind { .. }
            | Self::TargetIsPlayer
            | Self::PreviousTurnCasts(_)
            | Self::TriggeringAbilityNotMana
            | Self::ControlsMeldPair
            | Self::AnyOpponentLostLifeAtLeast(_) => false,
            Self::RoomDoorUnlocked(_) | Self::ClassLevel { .. } | Self::AttachedHostMatches(_) => {
                true
            }
            Self::SelectorCount { selector, .. } => selector_uses_source(selector),
            Self::PlayerCount { .. } => false,
            Self::Compare { left, right, .. } => {
                left.references_ability_source() || right.references_ability_source()
            }
            Self::Resolution(cond) => {
                cond.left.references_ability_source() || cond.right.references_ability_source()
            }
            Self::ControlsSameNameCount { filter, .. } => filter.references_source(),
            Self::NonEmpty(_)
            | Self::AllMatch { .. }
            | Self::AnyMatch { .. }
            | Self::HasTag { .. }
            | Self::EachCouldExchangeBlockers { .. }
            | Self::SpellWouldDestroy { .. }
            | Self::AllShareCardType { .. }
            | Self::AnyObjectHasActivatedAbility { .. } => true,
            Self::And(cs) | Self::Or(cs) => cs.iter().any(Self::uses_source),
            Self::Not(c) => c.uses_source(),
            Self::TurnDamageSources {
                source_filter,
                recipient_object,
                ..
            } => source_filter.references_source() || recipient_object.is_some(),
        }
    }

    /// Whether this condition can be evaluated against a pure world snapshot without a stack cursor.
    #[must_use]
    pub fn is_world_evaluable(&self) -> bool {
        match self {
            Self::Always(_)
            | Self::RoomDoorUnlocked(_)
            | Self::ClassLevel { .. }
            | Self::SelectorCount { .. }
            | Self::PlayerCount { .. }
            | Self::AttachedHostMatches(_)
            | Self::PreviousTurnCasts(_)
            | Self::TriggeringAbilityNotMana
            | Self::ControlsMeldPair
            | Self::ControlsSameNameCount { .. }
            | Self::AnyOpponentLostLifeAtLeast(_) => true,
            Self::Compare { left, right, .. } => {
                left.is_world_evaluable() && right.is_world_evaluable()
            }
            Self::Resolution(cond) => cond.is_world_evaluable(),
            Self::BoundBool(_)
            | Self::ObjectHasBoundCounterKind { .. }
            | Self::TargetIsPlayer
            | Self::NonEmpty(_)
            | Self::AllMatch { .. }
            | Self::AnyMatch { .. }
            | Self::HasTag { .. }
            | Self::EachCouldExchangeBlockers { .. }
            | Self::SpellWouldDestroy { .. }
            | Self::AllShareCardType { .. }
            | Self::AnyObjectHasActivatedAbility { .. } => false,
            Self::And(cs) | Self::Or(cs) => cs.iter().all(Self::is_world_evaluable),
            Self::Not(c) => c.is_world_evaluable(),
            Self::TurnDamageSources {
                recipient_player,
                recipient_object,
                ..
            } => {
                let player_ok = recipient_player.as_deref().is_none_or(|sel| {
                    matches!(
                        sel,
                        PlayerSelector::Resolving(
                            crate::program::ResolvingPlayer::Controller
                                | crate::program::ResolvingPlayer::ActivePlayer
                                | crate::program::ResolvingPlayer::UniqueRelatedPlayer
                        ) | PlayerSelector::Group(
                            crate::program::AffectedPlayers::EachOpponent
                                | crate::program::AffectedPlayers::EachPlayer
                        )
                    )
                });
                let object_ok = recipient_object.as_deref().is_none_or(|q| {
                    matches!(
                        q,
                        ObjectQuery::Source
                            | ObjectQuery::AttachedHost
                            | ObjectQuery::TriggerSubject
                            | ObjectQuery::ZoneScan {
                                zone: crate::toolbox::QueryZone::Battlefield,
                                ..
                            }
                    )
                });
                player_ok && object_ok
            }
        }
    }

    /// If this condition checks `CounterCount(AbilitySource, kind) >= 1`, return `Some(kind)`.
    #[must_use]
    pub fn source_counter_at_least_one(&self) -> Option<Option<CounterKind>> {
        match self {
            Self::Compare {
                left,
                op: Comparison::GreaterOrEqual,
                right,
            } if right.as_literal() == Some(&RulesInteger::from(1)) => match left.as_ref() {
                ValueExpr::CounterCount {
                    subject: CounterSubjectRef::AbilitySource,
                    kind,
                } => Some(*kind),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether this condition is specifically a `SourceHasKeyword` check (emblem guard).
    #[must_use]
    pub fn is_source_keyword_check(&self) -> bool {
        matches!(
            self,
            Self::Compare {
                left,
                op: Comparison::GreaterOrEqual,
                right,
            } if matches!(
                left.as_ref(),
                ValueExpr::ObjectMatches {
                    subject: MatchObjectRef::AbilitySource,
                    filter,
                } if matches!(
                    filter.as_ref(),
                    ObjectFilter::Clause(c) if c.keyword.is_some()
                )
            ) && right.as_literal() == Some(&RulesInteger::from(1))
        )
    }

    /// Whether this condition checks `SourceStateExpr::AttackedThisTurn == 0`.
    #[must_use]
    pub fn is_source_did_not_attack_this_turn(&self) -> bool {
        *self == Self::source_did_not_attack_this_turn()
    }

    /// Extract `n` if this condition is `hand_size < n` (for `n` in `0..=255`).
    #[must_use]
    pub fn as_hand_size_below(&self) -> Option<u8> {
        match self {
            Self::Compare {
                left,
                op: Comparison::Less,
                right,
            } if matches!(
                left.as_ref(),
                ValueExpr::PlayerStat(PlayerStatExpr::PlayerHandSize(ResolvingPlayer::Controller))
            ) =>
            {
                right
                    .as_literal()
                    .and_then(|v| v.to_usize().and_then(|n| u8::try_from(n).ok()))
            }
            _ => None,
        }
    }

    /// Extract `min` if this condition is `total_controlled_power >= min`.
    #[must_use]
    pub fn as_total_controlled_power_at_least(&self) -> Option<u16> {
        match self {
            Self::Compare {
                left,
                op: Comparison::GreaterOrEqual,
                right,
            } if *left.as_ref()
                == ValueExpr::aggregate(
                    ObjectFilter::creature().controlled(),
                    ObjectStatKind::Power,
                    StatAggregate::Sum,
                ) =>
            {
                right
                    .as_literal()
                    .and_then(|v| v.to_usize().and_then(|n| u16::try_from(n).ok()))
            }
            _ => None,
        }
    }

    /// Extract `min` if this condition is `controlled_creature_power_at_least(min)`.
    #[must_use]
    pub fn as_controlled_creature_power_at_least(&self) -> Option<u16> {
        match self {
            Self::Compare {
                left,
                op: Comparison::GreaterOrEqual,
                right,
            } if right.as_literal() == Some(&RulesInteger::from(1)) => match left.as_ref() {
                ValueExpr::Count {
                    zone: ValueZone::Battlefield,
                    controller_scope: None,
                    filter,
                } => match filter.as_ref() {
                    ObjectFilter::Clause(c) if matches!(c.power, PowerFilter::AtLeast(p) if p >= 0) =>
                    {
                        let PowerFilter::AtLeast(p) = c.power else {
                            return None;
                        };
                        let min = u16::try_from(p).ok()?;
                        (*self == Self::controlled_creature_power_at_least(min)).then_some(min)
                    }
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        }
    }

    /// Extract `count` if this condition is `controlled_creature_count(count)`.
    #[must_use]
    pub fn as_controlled_creature_count(&self) -> Option<u16> {
        match self {
            Self::Compare {
                left,
                op: Comparison::Equal,
                right,
            } if *left.as_ref()
                == ValueExpr::count_battlefield(ObjectFilter::creature().controlled()) =>
            {
                right
                    .as_literal()
                    .and_then(|v| v.to_usize().and_then(|n| u16::try_from(n).ok()))
            }
            _ => None,
        }
    }

    /// Extract `(kind, minimum)` if this condition is `source_counter_at_least(kind, minimum)`.
    #[must_use]
    pub fn as_source_counter_at_least(&self) -> Option<(CounterKind, u8)> {
        match self {
            Self::Compare {
                left,
                op: Comparison::GreaterOrEqual,
                right,
            } => match left.as_ref() {
                ValueExpr::CounterCount {
                    subject: CounterSubjectRef::AbilitySource,
                    kind: Some(kind),
                } => right
                    .as_literal()
                    .and_then(|v| v.to_usize().and_then(|n| u8::try_from(n).ok()))
                    .map(|min| (*kind, min)),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether this condition is an impossible `hand_size < 0` check (validation guard).
    #[must_use]
    pub fn is_zero_hand_size_below(&self) -> bool {
        self.as_hand_size_below() == Some(0)
    }

    /// Rewrite all embedded creature subtype references for text-changing effects (CR 612).
    pub(crate) fn rewrite_creature_type(&mut self, from: CreatureTypeId, to: CreatureTypeId) {
        match self {
            Self::Compare { left, right, .. } => {
                left.rewrite_creature_type(from, to);
                right.rewrite_creature_type(from, to);
            }
            Self::Resolution(cond) => cond.rewrite_creature_type(from, to),
            Self::SelectorCount { selector, .. } | Self::AttachedHostMatches(selector) => {
                crate::characteristics::rewrite_selector_creature_type(
                    crate::characteristics::CreatureTypeTextChange { from, to },
                    selector,
                );
            }
            Self::PlayerCount { selector, .. } => {
                if let PlayerSelector::StatExtremum {
                    stat: crate::toolbox::PlayerExtremumStat::ControlledObjects(filter),
                    ..
                } = selector.as_mut()
                {
                    filter.rewrite_creature_type(from, to);
                }
            }
            Self::ControlsSameNameCount { filter, .. }
            | Self::AllMatch { filter, .. }
            | Self::AnyMatch { filter, .. } => {
                filter.rewrite_creature_type(from, to);
            }
            Self::And(cs) | Self::Or(cs) => {
                for c in cs {
                    c.rewrite_creature_type(from, to);
                }
            }
            Self::Not(c) => c.rewrite_creature_type(from, to),
            Self::Always(_)
            | Self::BoundBool(_)
            | Self::ObjectHasBoundCounterKind { .. }
            | Self::TargetIsPlayer
            | Self::NonEmpty(_)
            | Self::HasTag { .. }
            | Self::RoomDoorUnlocked(_)
            | Self::ClassLevel { .. }
            | Self::PreviousTurnCasts(_)
            | Self::TriggeringAbilityNotMana
            | Self::ControlsMeldPair
            | Self::AnyOpponentLostLifeAtLeast(_)
            | Self::EachCouldExchangeBlockers { .. }
            | Self::AllShareCardType { .. }
            | Self::AnyObjectHasActivatedAbility { .. } => {}
            Self::TurnDamageSources { source_filter, .. }
            | Self::SpellWouldDestroy {
                filter: source_filter,
                ..
            } => {
                source_filter.rewrite_creature_type(from, to);
            }
        }
    }

    /// Validate all nested expressions and queries against `vocabulary`.
    ///
    /// # Errors
    /// Returns [`DefinitionError`] if any nested filter or expression is invalid.
    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::Always(_)
            | Self::TargetIsPlayer
            | Self::BoundBool(_)
            | Self::RoomDoorUnlocked(_)
            | Self::ClassLevel { .. }
            | Self::PreviousTurnCasts(_)
            | Self::TriggeringAbilityNotMana
            | Self::ControlsMeldPair
            | Self::AnyOpponentLostLifeAtLeast(_) => Ok(()),
            Self::Compare { left, right, .. } => {
                left.validate_vocabulary(vocabulary)?;
                right.validate_vocabulary(vocabulary)
            }
            Self::Resolution(cond) => {
                cond.left.validate_vocabulary(vocabulary)?;
                cond.right.validate_vocabulary(vocabulary)
            }
            Self::SelectorCount { selector, .. } | Self::AttachedHostMatches(selector) => {
                selector.validate(vocabulary).map_err(|err| match err {
                    crate::characteristics::CharacteristicDefinitionError::ForeignCreatureType => {
                        DefinitionError::ForeignCreatureType
                    }
                    _ => DefinitionError::InvalidInstruction,
                })
            }
            Self::PlayerCount { selector, .. } => selector.validate_vocabulary(vocabulary),
            Self::ControlsSameNameCount { filter, minimum } => {
                if *minimum == 0 {
                    return Err(DefinitionError::InvalidInstruction);
                }
                filter.validate_vocabulary(vocabulary)
            }
            Self::NonEmpty(q)
            | Self::HasTag { query: q, .. }
            | Self::ObjectHasBoundCounterKind { query: q, .. }
            | Self::EachCouldExchangeBlockers { subject: q, .. }
            | Self::AllShareCardType { subject: q }
            | Self::AnyObjectHasActivatedAbility { query: q, .. } => {
                q.validate_vocabulary(vocabulary)
            }
            Self::AllMatch { query, filter, .. }
            | Self::AnyMatch { query, filter }
            | Self::SpellWouldDestroy {
                subject: query,
                filter,
            } => {
                query.validate_vocabulary(vocabulary)?;
                filter.validate_vocabulary(vocabulary)
            }
            Self::And(cs) | Self::Or(cs) => {
                for c in cs {
                    c.validate_vocabulary(vocabulary)?;
                }
                Ok(())
            }
            Self::Not(c) => c.validate_vocabulary(vocabulary),
            Self::TurnDamageSources {
                source_filter,
                recipient_object,
                ..
            } => {
                source_filter.validate_vocabulary(vocabulary)?;
                if let Some(q) = recipient_object.as_deref() {
                    q.validate_vocabulary(vocabulary)?;
                }
                Ok(())
            }
        }
    }

    /// Validate a condition used in a static ability (pure world-evaluable).
    ///
    /// # Errors
    /// Returns [`crate::characteristics::CharacteristicDefinitionError`] if any subtype is foreign
    /// or any operand cannot be evaluated against a static world snapshot.
    pub(crate) fn validate_static_world(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), crate::characteristics::CharacteristicDefinitionError> {
        use crate::characteristics::CharacteristicDefinitionError;
        let map_err = |err: DefinitionError| match err {
            DefinitionError::ForeignCreatureType => {
                CharacteristicDefinitionError::ForeignCreatureType
            }
            _ => CharacteristicDefinitionError::ContradictorySelector,
        };
        match self {
            Self::SelectorCount {
                op: Comparison::GreaterOrEqual,
                count: 0,
                ..
            } => Err(CharacteristicDefinitionError::ContradictorySelector),
            Self::SelectorCount { selector, .. } | Self::AttachedHostMatches(selector) => {
                selector.validate(vocabulary)
            }
            Self::PlayerCount { selector, .. } => {
                selector.validate_vocabulary(vocabulary).map_err(map_err)
            }
            Self::Compare { left, right, .. } => {
                left.validate_world_condition(vocabulary).map_err(map_err)?;
                right.validate_world_condition(vocabulary).map_err(map_err)
            }
            Self::Resolution(cond) => cond.validate_world(vocabulary).map_err(map_err),
            Self::ControlsSameNameCount { filter, minimum } => {
                if *minimum == 0 {
                    return Err(CharacteristicDefinitionError::ContradictorySelector);
                }
                filter.validate_vocabulary(vocabulary).map_err(map_err)
            }
            Self::And(cs) | Self::Or(cs) => {
                for c in cs {
                    c.validate_static_world(vocabulary)?;
                }
                Ok(())
            }
            Self::Not(c) => c.validate_static_world(vocabulary),
            Self::Always(_)
            | Self::RoomDoorUnlocked(_)
            | Self::ClassLevel { .. }
            | Self::PreviousTurnCasts(_)
            | Self::TriggeringAbilityNotMana
            | Self::ControlsMeldPair
            | Self::AnyOpponentLostLifeAtLeast(_) => Ok(()),
            Self::BoundBool(_)
            | Self::ObjectHasBoundCounterKind { .. }
            | Self::TargetIsPlayer
            | Self::NonEmpty(_)
            | Self::AllMatch { .. }
            | Self::AnyMatch { .. }
            | Self::HasTag { .. }
            | Self::EachCouldExchangeBlockers { .. }
            | Self::SpellWouldDestroy { .. }
            | Self::AllShareCardType { .. }
            | Self::AnyObjectHasActivatedAbility { .. } => {
                Err(CharacteristicDefinitionError::ContradictorySelector)
            }
            Self::TurnDamageSources { .. } => {
                if self.is_world_evaluable() {
                    Ok(())
                } else {
                    Err(CharacteristicDefinitionError::ContradictorySelector)
                }
            }
        }
    }

    /// Validate a trigger intervening-if condition.
    ///
    /// # Errors
    /// Returns [`DefinitionError`] if any operand cannot be evaluated at trigger time or has a foreign subtype.
    pub(crate) fn validate_trigger_world(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::Compare { left, right, .. } => {
                left.validate_trigger_world_condition(vocabulary)?;
                right.validate_trigger_world_condition(vocabulary)
            }
            Self::Resolution(cond) => cond.validate_trigger_world(vocabulary),
            Self::SelectorCount { selector, .. } | Self::AttachedHostMatches(selector) => {
                selector.validate(vocabulary).map_err(|err| match err {
                    crate::characteristics::CharacteristicDefinitionError::ForeignCreatureType => {
                        DefinitionError::ForeignCreatureType
                    }
                    _ => DefinitionError::InvalidInstruction,
                })
            }
            Self::PlayerCount { selector, .. } => selector.validate_vocabulary(vocabulary),
            Self::ControlsSameNameCount { filter, minimum } => {
                if *minimum == 0 {
                    return Err(DefinitionError::InvalidInstruction);
                }
                filter.validate_vocabulary(vocabulary)
            }
            Self::And(cs) | Self::Or(cs) => {
                for c in cs {
                    c.validate_trigger_world(vocabulary)?;
                }
                Ok(())
            }
            Self::Not(c) => c.validate_trigger_world(vocabulary),
            Self::Always(_)
            | Self::RoomDoorUnlocked(_)
            | Self::ClassLevel { .. }
            | Self::PreviousTurnCasts(_)
            | Self::TriggeringAbilityNotMana
            | Self::ControlsMeldPair
            | Self::AnyOpponentLostLifeAtLeast(_) => Ok(()),
            Self::BoundBool(_)
            | Self::ObjectHasBoundCounterKind { .. }
            | Self::TargetIsPlayer
            | Self::NonEmpty(_)
            | Self::AllMatch { .. }
            | Self::AnyMatch { .. }
            | Self::HasTag { .. }
            | Self::EachCouldExchangeBlockers { .. }
            | Self::SpellWouldDestroy { .. }
            | Self::AllShareCardType { .. }
            | Self::AnyObjectHasActivatedAbility { .. } => Err(DefinitionError::InvalidInstruction),
            Self::TurnDamageSources { .. } => {
                if self.is_world_evaluable() {
                    Ok(())
                } else {
                    Err(DefinitionError::InvalidInstruction)
                }
            }
        }
    }

    /// Validate a condition in an activated-ability or body context.
    ///
    /// # Errors
    /// Returns [`DefinitionError`] if any operand is unsupported in `context` or references a foreign subtype.
    pub(crate) fn validate_in_context(
        &self,
        context: BodyContext,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::Compare { left, right, .. } => ResolutionCondition {
                left: left.as_ref().clone(),
                comparison: Comparison::Equal,
                right: right.as_ref().clone(),
            }
            .validate(context, vocabulary),
            Self::Resolution(cond) => cond.validate(context, vocabulary),
            Self::And(cs) | Self::Or(cs) => {
                for c in cs {
                    c.validate_in_context(context, vocabulary)?;
                }
                Ok(())
            }
            Self::Not(c) => c.validate_in_context(context, vocabulary),
            other => other.validate_vocabulary(vocabulary),
        }
    }
}

fn controller_selector_uses_source(ctrl: ControllerSelector) -> bool {
    matches!(
        ctrl,
        ControllerSelector::SourceItself
            | ControllerSelector::SourcePair
            | ControllerSelector::SelfAtMaxSpeed
            | ControllerSelector::EnchantedPlayer
            | ControllerSelector::ChosenPlayer
            | ControllerSelector::ChallengeDeck
            | ControllerSelector::ChallengeHeroes
    )
}

fn selector_uses_source(sel: &PermanentSelector) -> bool {
    use crate::characteristics::{CombatSelector, NameFilter, SelectorZoneScope};
    sel.attached_to_source
        || sel.exclude_source
        || sel.matches_source_entry_type
        || sel.matches_source_entry_color
        || sel.draft_filter.is_some()
        || sel.source_has_imprinted_creature
        || sel.attached_to_source_permanent
        || sel.attached_to_source_host
        || sel.paired_with_source
        || sel.station_at.is_some()
        || sel
            .source_condition
            .as_ref()
            .is_some_and(ConditionExpr::uses_source)
        || controller_selector_uses_source(sel.controller)
        || match sel.zone_scope {
            SelectorZoneScope::Stack(ctrl)
            | SelectorZoneScope::Hand(ctrl)
            | SelectorZoneScope::Graveyard(ctrl)
            | SelectorZoneScope::Library(ctrl)
            | SelectorZoneScope::Exile(ctrl)
            | SelectorZoneScope::MultiZone { owner: ctrl, .. } => {
                controller_selector_uses_source(ctrl)
            }
            SelectorZoneScope::Battlefield | SelectorZoneScope::NonBattlefield(_) => false,
        }
        || sel.enchanted_by_controller_aura
        || matches!(
            sel.combat_role,
            Some(CombatSelector::AttackingChosenPlayer | CombatSelector::AttackingOpponents)
        )
        || matches!(
            sel.name,
            NameFilter::SharesWithSource
                | NameFilter::DifferentFromSource
                | NameFilter::MatchesSourceChosenName
        )
        || sel.extra_filter.is_some()
        || sel.any_of.iter().any(selector_uses_source)
}
