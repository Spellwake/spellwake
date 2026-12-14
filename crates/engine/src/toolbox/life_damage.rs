//! Universal composable `AdjustLife`, `DealDamage`, and `MutatePlayer` primitives.

use crate::{
    day_night::DayNight,
    effects::CounterKind,
    program::{
        AffectedPlayers, ChosenHandAction, CoinFlipMode, CombatUntapGroup, DamageAmountSpec,
        DamageRecipientsRef, DefinitionError, DieRollBand, DieRollMode, EffectManaYield,
        ExecutableBody, ExtremeLifeTieMode, InterveningCondition, LookTopKeepDest, LookTopRestDest,
        ObjectFilter, PowerDamageSource, ResolvingPlayer, ValueExpr,
    },
    toolbox::{
        env::BindingId,
        query::{ObjectQuery, PlayerSelector},
    },
};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;

/// Life total mutation executed by [`AdjustLifeSpec`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LifeOp {
    Gain(ValueExpr),
    Lose(ValueExpr),
    /// Gain life in exact half-units (e.g. `5` = `2½` life, `1 * WordsInName` = `½` per word).
    GainHalfUnits(ValueExpr),
    /// Lose life in exact half-units (e.g. `5` = `2½` life).
    LoseHalfUnits(ValueExpr),
    Set(ValueExpr),
    Pay(ValueExpr),
    Drain {
        amount: ValueExpr,
        gain_to: PlayerSelector,
        per_loss: bool,
    },
    LoseHalf {
        round_up: bool,
    },
    /// Exchange life totals between the first player in `spec.players` and the first in `other` (CR 701.10a, 119.5).
    ExchangeTotals {
        other: Box<PlayerSelector>,
    },
    /// Exchange the first player in `spec.players`'s life total with `object`'s `stat` (CR 701.10a).
    ExchangeWithStat {
        object: Box<ObjectQuery>,
        stat: crate::program::ObjectStatKind,
    },
    /// Redistribute life totals among `spec.players` according to the ordered player permutation
    /// bound at `assignment`: `players[i]` receives the current life total of `assigned[i]` (CR 701.10, 119.5).
    RedistributeTotals {
        assignment: BindingId,
    },
}

impl LifeOp {
    #[must_use]
    pub fn uses_target(&self) -> bool {
        match self {
            Self::Gain(v)
            | Self::Lose(v)
            | Self::GainHalfUnits(v)
            | Self::LoseHalfUnits(v)
            | Self::Set(v)
            | Self::Pay(v) => v.uses_target(),
            Self::Drain {
                amount, gain_to, ..
            } => amount.uses_target() || gain_to.uses_target(),
            Self::LoseHalf { .. } | Self::RedistributeTotals { .. } => false,
            Self::ExchangeTotals { other } => other.uses_target(),
            Self::ExchangeWithStat { object, .. } => object.uses_target(),
        }
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::Gain(v)
            | Self::Lose(v)
            | Self::GainHalfUnits(v)
            | Self::LoseHalfUnits(v)
            | Self::Set(v)
            | Self::Pay(v) => v
                .validate_vocabulary(vocabulary)
                .map_err(|_| DefinitionError::InvalidInstruction),
            Self::Drain {
                amount, gain_to, ..
            } => {
                amount
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
                gain_to.validate_vocabulary(vocabulary)
            }
            Self::LoseHalf { .. } | Self::RedistributeTotals { .. } => Ok(()),
            Self::ExchangeTotals { other } => other.validate_vocabulary(vocabulary),
            Self::ExchangeWithStat { object, .. } => object.validate_vocabulary(vocabulary),
        }
    }
}

/// Specification for `Instruction::AdjustLife`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdjustLifeSpec {
    pub players: PlayerSelector,
    pub op: LifeOp,
    pub bind_amount: Option<BindingId>,
}

impl AdjustLifeSpec {
    #[must_use]
    pub const fn new(players: PlayerSelector, op: LifeOp) -> Self {
        Self {
            players,
            op,
            bind_amount: None,
        }
    }

    #[must_use]
    pub const fn gain(players: PlayerSelector, amount: ValueExpr) -> Self {
        Self::new(players, LifeOp::Gain(amount))
    }

    #[must_use]
    pub const fn lose(players: PlayerSelector, amount: ValueExpr) -> Self {
        Self::new(players, LifeOp::Lose(amount))
    }

    #[must_use]
    pub const fn set(players: PlayerSelector, amount: ValueExpr) -> Self {
        Self::new(players, LifeOp::Set(amount))
    }

    #[must_use]
    pub const fn pay(players: PlayerSelector, amount: ValueExpr) -> Self {
        Self::new(players, LifeOp::Pay(amount))
    }

    #[must_use]
    pub const fn drain(
        players: PlayerSelector,
        amount: ValueExpr,
        gain_to: PlayerSelector,
        per_loss: bool,
    ) -> Self {
        Self::new(
            players,
            LifeOp::Drain {
                amount,
                gain_to,
                per_loss,
            },
        )
    }

    #[must_use]
    pub const fn lose_half(players: PlayerSelector, round_up: bool) -> Self {
        Self::new(players, LifeOp::LoseHalf { round_up })
    }

    #[must_use]
    pub fn exchange_totals(first: PlayerSelector, second: PlayerSelector) -> Self {
        Self::new(
            first,
            LifeOp::ExchangeTotals {
                other: Box::new(second),
            },
        )
    }

    #[must_use]
    pub fn exchange_with_stat(
        player: PlayerSelector,
        object: ObjectQuery,
        stat: crate::program::ObjectStatKind,
    ) -> Self {
        Self::new(
            player,
            LifeOp::ExchangeWithStat {
                object: Box::new(object),
                stat,
            },
        )
    }

    #[must_use]
    pub fn uses_target(&self) -> bool {
        self.players.uses_target() || self.op.uses_target()
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        self.players.validate_vocabulary(vocabulary)?;
        self.op.validate_vocabulary(vocabulary)
    }
}

/// Source selector for [`DealDamageSpec`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DamageSourceQuery {
    EntrySource,
    Objects(ObjectQuery),
}

impl DamageSourceQuery {
    #[must_use]
    pub fn uses_target(&self) -> bool {
        match self {
            Self::EntrySource => false,
            Self::Objects(q) => q.uses_target(),
        }
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::EntrySource => Ok(()),
            Self::Objects(q) => q.validate_vocabulary(vocabulary),
        }
    }
}

/// Recipient selector for [`DealDamageSpec`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DamageTargetQuery {
    Targets,
    Objects(ObjectQuery),
    Players(PlayerSelector),
    Both {
        objects: ObjectQuery,
        players: PlayerSelector,
    },
    Relative(Box<DamageRecipientsRef>),
    /// Announced multi-targets (`min_targets..=max_targets`) dealt `spec.amount`.
    AnnouncedTargets {
        min_targets: u16,
        max_targets: u16,
    },
    /// Power-based damage source/recipient pair (`DamageFromPower`).
    FromPower(PowerDamageSource),
    /// First remembered creature deals its power as damage to second (with optional trample overflow).
    CreaturePowerToOther {
        trample_overflow: bool,
    },
    /// Damage target permanent's controller's creatures (optionally including target & exiling if dies).
    TargetControllersCreatures {
        include_target: bool,
        require_damaged_creatures_to_attack: bool,
    },
    /// Ordered targets: `first` damage to target 0, `others` damage to remaining targets.
    OrderedTargets {
        first: spellwake_contracts::RulesInteger,
        others: spellwake_contracts::RulesInteger,
    },
    /// Divide 3 damage automatically across 1..=3 ordered targets (3 / 2+1 / 1+1+1).
    DivideThree,
    /// Divide `total` damage among announced targets (`max_targets` optional cap).
    Divided {
        total: Box<ValueExpr>,
        max_targets: Option<u16>,
    },
    /// Triggered/activated ability granted by another permanent dealing damage from that permanent.
    FromGrantingPermanent,
    /// CR 701.12: Two resolved creatures deal damage equal to their powers to each other simultaneously.
    Fight {
        first: Box<ObjectQuery>,
        second: Box<ObjectQuery>,
    },
    /// CR 701.12: Pair each creature in `first` 1-to-1 with a distinct creature in `second` and fight simultaneously.
    FightPairwise {
        first: Box<ObjectQuery>,
        second: Box<ObjectQuery>,
    },
    /// CR 120.4: Divide `total` damage evenly, rounded down, among all resolved recipients in `objects`.
    DividedEvenly {
        objects: Box<ObjectQuery>,
        total: Box<ValueExpr>,
    },
    /// CR 120.4: Divide `total` damage as `chooser` chooses among any number of resolved objects in `objects`.
    DividedAmong {
        objects: Box<ObjectQuery>,
        chooser: PlayerSelector,
        total: Box<ValueExpr>,
    },
    /// Damage recipients extracted from a bound [`ExecValue::Targets`] / `Objects` / `Players` slot.
    BoundTargets(BindingId),
    /// Wrap any recipient query so excess damage dealt to a creature overflows to its controller (CR 120.4a),
    /// optionally executing `excess_rider` when positive excess damage is dealt.
    ExcessToController {
        inner: Box<DamageTargetQuery>,
        require_trample: bool,
        excess_rider: Option<Box<crate::program::ExecutableBody>>,
    },
}

impl DamageTargetQuery {
    #[must_use]
    pub fn uses_target(&self) -> bool {
        match self {
            Self::Targets
            | Self::AnnouncedTargets { .. }
            | Self::CreaturePowerToOther { .. }
            | Self::TargetControllersCreatures { .. }
            | Self::OrderedTargets { .. }
            | Self::DivideThree
            | Self::Divided { .. } => true,
            Self::FromPower(_) => true,
            Self::FromGrantingPermanent | Self::BoundTargets(_) => false,
            Self::ExcessToController { inner, .. } => inner.uses_target(),
            Self::Fight { first, second } | Self::FightPairwise { first, second } => {
                first.uses_target() || second.uses_target()
            }
            Self::DividedEvenly { objects, total } => objects.uses_target() || total.uses_target(),
            Self::DividedAmong {
                objects,
                chooser,
                total,
            } => objects.uses_target() || chooser.uses_target() || total.uses_target(),
            Self::Objects(q) => q.uses_target(),
            Self::Players(p) => p.uses_target(),
            Self::Both { objects, players } => objects.uses_target() || players.uses_target(),
            Self::Relative(r) => match r.as_ref() {
                DamageRecipientsRef::Target | DamageRecipientsRef::TargetController => true,
                DamageRecipientsRef::Group(g) => match g {
                    crate::program::DamageGroup::ControllerAndTargetCreature => true,
                    crate::program::DamageGroup::Filtered(f) => {
                        crate::toolbox::query::filter_uses_target(f)
                    }
                    crate::program::DamageGroup::FilteredAndPlayers { filter, players } => {
                        crate::toolbox::query::filter_uses_target(filter)
                            || PlayerSelector::Group(*players).uses_target()
                    }
                    crate::program::DamageGroup::AffectedPlayers(players) => {
                        PlayerSelector::Group(*players).uses_target()
                    }
                    _ => false,
                },
                _ => false,
            },
        }
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::Targets
            | Self::AnnouncedTargets { .. }
            | Self::FromPower(_)
            | Self::CreaturePowerToOther { .. }
            | Self::TargetControllersCreatures { .. }
            | Self::OrderedTargets { .. }
            | Self::DivideThree
            | Self::FromGrantingPermanent
            | Self::BoundTargets(_) => Ok(()),
            Self::ExcessToController { inner, .. } => inner.validate_vocabulary(vocabulary),
            Self::Fight { first, second } | Self::FightPairwise { first, second } => {
                first.validate_vocabulary(vocabulary)?;
                second.validate_vocabulary(vocabulary)
            }
            Self::DividedEvenly { objects, total } => {
                objects.validate_vocabulary(vocabulary)?;
                total
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)
            }
            Self::DividedAmong {
                objects,
                chooser,
                total,
            } => {
                objects.validate_vocabulary(vocabulary)?;
                chooser.validate_vocabulary(vocabulary)?;
                total
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)
            }
            Self::Divided { total, .. } => total
                .validate_vocabulary(vocabulary)
                .map_err(|_| DefinitionError::InvalidInstruction),
            Self::Objects(q) => q.validate_vocabulary(vocabulary),
            Self::Players(p) => p.validate_vocabulary(vocabulary),
            Self::Both { objects, players } => {
                objects.validate_vocabulary(vocabulary)?;
                players.validate_vocabulary(vocabulary)
            }
            Self::Relative(r) => match r.as_ref() {
                DamageRecipientsRef::Group(g) => {
                    if matches!(
                        g,
                        crate::program::DamageGroup::CreaturesExcept(kind)
                            | crate::program::DamageGroup::CreaturesOfSubtype(kind)
                            if vocabulary.label(*kind).is_none()
                    ) {
                        return Err(DefinitionError::ForeignCreatureType);
                    }
                    if let crate::program::DamageGroup::Filtered(filter)
                    | crate::program::DamageGroup::FilteredAndPlayers { filter, .. } = g
                    {
                        filter.validate_vocabulary(vocabulary)?;
                    }
                    Ok(())
                }
                _ => Ok(()),
            },
        }
    }
}

/// Replacement policy for permanents damaged or targeted by a `DealDamage` instruction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ExileIfDiesMode {
    /// Do not install an exile-instead-of-dying replacement.
    #[default]
    None,
    /// "If a creature dealt damage this way would die this turn, exile it instead."
    /// Applies only to creatures that actually received positive damage.
    CreatureDealtDamage,
    /// "If a creature or planeswalker / permanent dealt damage this way would die this turn,
    /// exile it instead." Applies to any permanent that actually received positive damage.
    AnyDealtDamage,
    /// "If that creature would die this turn, exile it instead."
    /// Applies to the targeted creature even if damage is prevented or 0.
    TargetedCreature,
    /// "If that creature or planeswalker / permanent would die this turn, exile it instead."
    /// Applies to the targeted permanent even if damage is prevented or 0.
    TargetedPermanent,
}

impl ExileIfDiesMode {
    #[must_use]
    pub const fn is_active(self) -> bool {
        !matches!(self, Self::None)
    }

    #[must_use]
    pub const fn creature_only(self) -> bool {
        matches!(self, Self::CreatureDealtDamage | Self::TargetedCreature)
    }

    #[must_use]
    pub const fn even_if_prevented(self) -> bool {
        matches!(self, Self::TargetedCreature | Self::TargetedPermanent)
    }
}

/// Specification for `Instruction::DealDamage`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DealDamageSpec {
    pub source: DamageSourceQuery,
    pub recipients: DamageTargetQuery,
    pub amount: DamageAmountSpec,
    pub exile_if_dies: ExileIfDiesMode,
}

impl DealDamageSpec {
    pub fn materialize_instance_tags(&mut self, instance_id: u64) {
        if let DamageSourceQuery::Objects(q) = &mut self.source {
            q.materialize_instance_tags(instance_id);
        }
        match &mut self.recipients {
            DamageTargetQuery::Objects(q) => q.materialize_instance_tags(instance_id),
            DamageTargetQuery::Players(p) => p.materialize_instance_tags(instance_id),
            DamageTargetQuery::Both { objects, players } => {
                objects.materialize_instance_tags(instance_id);
                players.materialize_instance_tags(instance_id);
            }
            DamageTargetQuery::ExcessToController { inner, .. } => {
                if let DamageTargetQuery::Objects(q) = inner.as_mut() {
                    q.materialize_instance_tags(instance_id);
                }
            }
            DamageTargetQuery::Fight { first, second }
            | DamageTargetQuery::FightPairwise { first, second } => {
                first.materialize_instance_tags(instance_id);
                second.materialize_instance_tags(instance_id);
            }
            DamageTargetQuery::DividedEvenly { objects, total } => {
                objects.materialize_instance_tags(instance_id);
                total.materialize_instance_tags(instance_id);
            }
            DamageTargetQuery::DividedAmong {
                objects,
                chooser,
                total,
            } => {
                objects.materialize_instance_tags(instance_id);
                chooser.materialize_instance_tags(instance_id);
                total.materialize_instance_tags(instance_id);
            }
            DamageTargetQuery::Divided { total, .. } => {
                total.materialize_instance_tags(instance_id);
            }
            DamageTargetQuery::Targets
            | DamageTargetQuery::Relative(_)
            | DamageTargetQuery::AnnouncedTargets { .. }
            | DamageTargetQuery::FromPower(_)
            | DamageTargetQuery::CreaturePowerToOther { .. }
            | DamageTargetQuery::TargetControllersCreatures { .. }
            | DamageTargetQuery::OrderedTargets { .. }
            | DamageTargetQuery::DivideThree
            | DamageTargetQuery::FromGrantingPermanent
            | DamageTargetQuery::BoundTargets(_) => {}
        }
        if let DamageAmountSpec::Expr(v)
        | DamageAmountSpec::HalfUnits(v)
        | DamageAmountSpec::PiUnits(v) = &mut self.amount
        {
            v.materialize_instance_tags(instance_id);
        }
    }

    #[must_use]
    pub const fn new(
        source: DamageSourceQuery,
        recipients: DamageTargetQuery,
        amount: DamageAmountSpec,
    ) -> Self {
        Self {
            source,
            recipients,
            amount,
            exile_if_dies: ExileIfDiesMode::None,
        }
    }

    /// Wrap this spec's recipients so excess damage to a creature overflows to its controller (CR 120.4a).
    pub fn wrap_excess_to_controller(&mut self, require_trample: bool) {
        self.wrap_excess_to_controller_with_rider(require_trample, None);
    }

    /// Wrap this spec's recipients so excess damage to a creature overflows to its controller (CR 120.4a),
    /// optionally running `excess_rider` when positive excess damage is dealt.
    pub fn wrap_excess_to_controller_with_rider(
        &mut self,
        require_trample: bool,
        excess_rider: Option<crate::program::ExecutableBody>,
    ) {
        let inner = std::mem::replace(&mut self.recipients, DamageTargetQuery::Targets);
        self.recipients = DamageTargetQuery::ExcessToController {
            inner: Box::new(inner),
            require_trample,
            excess_rider: excess_rider.map(Box::new),
        };
    }

    #[must_use]
    pub fn announced_targets(amount: ValueExpr, min_targets: u16, max_targets: u16) -> Self {
        Self::new(
            DamageSourceQuery::EntrySource,
            DamageTargetQuery::AnnouncedTargets {
                min_targets,
                max_targets,
            },
            DamageAmountSpec::Expr(amount),
        )
    }

    #[must_use]
    pub fn from_power(source: PowerDamageSource) -> Self {
        Self::new(
            DamageSourceQuery::EntrySource,
            DamageTargetQuery::FromPower(source),
            DamageAmountSpec::Expr(ValueExpr::Literal(0.into())),
        )
    }

    #[must_use]
    pub fn creature_power_to_other(trample_overflow: bool) -> Self {
        Self::new(
            DamageSourceQuery::EntrySource,
            DamageTargetQuery::CreaturePowerToOther { trample_overflow },
            DamageAmountSpec::Expr(ValueExpr::Literal(0.into())),
        )
    }

    #[must_use]
    pub fn target_controllers_creatures(
        amount: ValueExpr,
        include_target: bool,
        require_damaged_creatures_to_attack: bool,
    ) -> Self {
        Self::new(
            DamageSourceQuery::EntrySource,
            DamageTargetQuery::TargetControllersCreatures {
                include_target,
                require_damaged_creatures_to_attack,
            },
            DamageAmountSpec::Expr(amount),
        )
    }

    #[must_use]
    pub fn ordered_targets(
        first: spellwake_contracts::RulesInteger,
        others: spellwake_contracts::RulesInteger,
    ) -> Self {
        Self::new(
            DamageSourceQuery::EntrySource,
            DamageTargetQuery::OrderedTargets { first, others },
            DamageAmountSpec::Expr(ValueExpr::Literal(0.into())),
        )
    }

    #[must_use]
    pub fn divide_three() -> Self {
        Self::new(
            DamageSourceQuery::EntrySource,
            DamageTargetQuery::DivideThree,
            DamageAmountSpec::Expr(ValueExpr::Literal(3.into())),
        )
    }

    #[must_use]
    pub fn from_granting_permanent(amount: spellwake_contracts::RulesInteger) -> Self {
        Self::new(
            DamageSourceQuery::EntrySource,
            DamageTargetQuery::FromGrantingPermanent,
            DamageAmountSpec::Expr(ValueExpr::Literal(amount)),
        )
    }

    #[must_use]
    pub fn divided(total: ValueExpr, max_targets: Option<u16>) -> Self {
        Self::new(
            DamageSourceQuery::EntrySource,
            DamageTargetQuery::Divided {
                total: Box::new(total),
                max_targets,
            },
            DamageAmountSpec::Expr(ValueExpr::Literal(0.into())),
        )
    }

    /// CR 701.12: Two resolved creatures deal damage equal to their powers to each other simultaneously.
    #[must_use]
    pub fn fight(first: ObjectQuery, second: ObjectQuery) -> Self {
        Self::new(
            DamageSourceQuery::EntrySource,
            DamageTargetQuery::Fight {
                first: Box::new(first),
                second: Box::new(second),
            },
            DamageAmountSpec::Expr(ValueExpr::literal(0)),
        )
    }

    /// CR 701.12: Pair each creature in `first` 1-to-1 with a distinct creature in `second` and fight simultaneously.
    #[must_use]
    pub fn fight_pairwise(first: ObjectQuery, second: ObjectQuery) -> Self {
        Self::new(
            DamageSourceQuery::EntrySource,
            DamageTargetQuery::FightPairwise {
                first: Box::new(first),
                second: Box::new(second),
            },
            DamageAmountSpec::Expr(ValueExpr::literal(0)),
        )
    }

    /// CR 120.4: Deal `total` damage divided evenly, rounded down, among all resolved objects in `objects`.
    #[must_use]
    pub fn divided_evenly(
        source: DamageSourceQuery,
        objects: ObjectQuery,
        total: ValueExpr,
    ) -> Self {
        Self::new(
            source,
            DamageTargetQuery::DividedEvenly {
                objects: Box::new(objects),
                total: Box::new(total),
            },
            DamageAmountSpec::Expr(ValueExpr::literal(0)),
        )
    }

    /// CR 120.4: Deal `total` damage divided as `chooser` chooses among any number of resolved objects in `objects`.
    #[must_use]
    pub fn divided_among(
        source: DamageSourceQuery,
        objects: ObjectQuery,
        chooser: PlayerSelector,
        total: ValueExpr,
    ) -> Self {
        Self::new(
            source,
            DamageTargetQuery::DividedAmong {
                objects: Box::new(objects),
                chooser,
                total: Box::new(total),
            },
            DamageAmountSpec::Expr(ValueExpr::literal(0)),
        )
    }

    #[must_use]
    pub fn uses_target(&self) -> bool {
        self.source.uses_target()
            || self.recipients.uses_target()
            || matches!(
                &self.amount,
                DamageAmountSpec::Expr(e)
                    | DamageAmountSpec::HalfUnits(e)
                    | DamageAmountSpec::PiUnits(e)
                    if e.uses_target()
            )
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        self.source.validate_vocabulary(vocabulary)?;
        self.recipients.validate_vocabulary(vocabulary)?;
        if let DamageAmountSpec::Expr(e)
        | DamageAmountSpec::HalfUnits(e)
        | DamageAmountSpec::PiUnits(e) = &self.amount
        {
            e.validate_vocabulary(vocabulary)
                .map_err(|_| DefinitionError::InvalidInstruction)?;
        }
        Ok(())
    }
}

/// Game-ending outcomes executed by [`PlayerMutation::GameOutcome`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerGameOutcome {
    Win,
    Lose,
    Draw,
}

/// Scope of a CR 718 player-control override ("you control target player during their next ...").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnControlScope {
    /// Control the target player during their next turn (Mindslaver, Sorin Markov, Worst Fears).
    NextTurn,
    /// Control the target player during their next combat phase (Secret of Bloodbending).
    NextCombatPhase,
    /// Control the target player until the currently resolving stack entry finishes resolving
    /// (CR 718, e.g. Word of Command).
    UntilSourceFinishesResolving,
    /// Control the target player while the spell most recently cast during this resolution
    /// is resolving (CR 718, e.g. Word of Command).
    WhileLastCastSpellResolves,
}

/// Turn-structure mutations executed by [`PlayerMutation::TurnFlow`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnFlowOp {
    TakeExtraTurn,
    /// CR 500.7 / 904.8: Take an extra turn after this one during which schemes can't be set in
    /// motion (e.g. All in Good Time).
    TakeExtraTurnNoSchemes,
    EndTurn,
    /// Playtest (`Do-Over`): restart the current turn from the untap step, clearing the stack and
    /// resetting turn-scoped counters while keeping already-exiled objects in exile.
    RestartTurn,
    /// CR 721.2: End the combat phase (remove all attackers/blockers, exile stack, advance to postcombat main).
    EndCombatPhase,
    /// Schedule an additional combat phase after this phase (`untap` specifies which creatures untap;
    /// `followed_by_main` distinguishes combat+main from combat-only).
    AdditionalCombat {
        untap: CombatUntapGroup,
        followed_by_main: bool,
    },
    /// Grant an additional loyalty ability activation this turn for all planeswalkers controlled by the player.
    AdditionalLoyaltyActivation,
    /// Grant an additional loyalty ability activation this turn specifically for the resolving ability's source planeswalker.
    AdditionalLoyaltyActivationForSource,
    /// CR 718: `controller` controls the target player(s) during their next turn or combat phase.
    /// When `extra_turn_after` is true (CR 500.7, e.g. Emrakul, the Promised End), an extra turn
    /// for the controlled player is added directly after the controlled turn without using a
    /// delayed triggered ability (so it cannot be countered and still occurs if the turn ends early).
    ControlPlayerTurn {
        controller: PlayerSelector,
        scope: TurnControlScope,
        extra_turn_after: bool,
    },
    /// CR 500.8: Schedule `count` additional steps (or additional beginning phases when `is_beginning_phase` is true).
    AdditionalStep {
        step: crate::turn::Step,
        is_beginning_phase: bool,
        after_phase: bool,
        count: ValueExpr,
    },
    /// Reverse the game's turn order (CR 800.4 / Aeon Engine).
    ReverseTurnOrder,
    /// CR 725: Restart the game, optionally keeping exiled cards matching `keep_exiled` in exile
    /// and binding their object IDs to `bind_preserved` (e.g. Karn Liberated).
    RestartGame {
        keep_exiled: Option<Box<crate::program::ObjectFilter>>,
        bind_preserved: Option<crate::toolbox::BindingId>,
    },
    /// CR 705.1: The selected player chooses how each player votes this turn (e.g. Illusion of Choice).
    ChooseHowPlayersVote,
}

/// Player designation and global-clock mutations executed by [`PlayerMutation::Designation`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerDesignationOp {
    BecomeMonarch,
    Ascend,
    IncreaseSpeed,
    /// Set each selected player's speed to 1 if they currently have no speed (CR 702.179).
    StartSpeedIfNone,
    /// Reduce each selected player's speed by `amount`, without reducing it below `floor` (CR 702.179).
    ReduceSpeed {
        amount: u8,
        floor: u8,
    },
    SetDayNight(DayNight),
    /// Take the initiative and queue the CR 726.2 venture-into-Undercity trigger.
    TakeInitiative,
    /// CR 309.6 / CR 704.5t: Complete and remove a player's active dungeon after its bottommost
    /// room trigger finishes resolving.
    CompleteDungeon(crate::characteristics::DungeonId),
    /// Claim the active Commander Bounty (`Wanted!`), resetting reward level to 1 and marking
    /// the bounty as claimed this turn.
    ClaimBounty,
    /// The Ring tempts you (CR 701.52).
    RingTemptsYou,
    /// Planeswalk to a new plane (CR 701.25).
    Planeswalk,
    /// Orthogonal Planechase planar-deck scan/reveal/reorder operation (CR 901).
    PlanarDeckOp(PlanarDeckOp),
    /// Trigger chaos ensues on the current plane (CR 701.25 / Planechase).
    ChaosEnsues,
    /// Roll the planar die (CR 901.9; no effect outside a Planechase game).
    RollPlanarDie,
    /// Set the triggering scheme in motion again (CR 701.25b; e.g. My Laughter Echoes).
    /// Re-emits [`RulesOccurrence::SchemeSetInMotion`] for the scheme captured in
    /// `TriggerRelated::SchemeSetInMotion` without moving it from its current zone.
    SetTriggeringSchemeInMotionAgain,
    /// CR 614.1a / 904.8: The next time this player would set a scheme in motion, set `count`
    /// schemes in motion instead (e.g. Plots That Span Centuries).
    ReplaceNextSetSchemeInMotion {
        count: u8,
    },
}

/// Orthogonal Planechase planar-deck scan/reveal/reorder operations (CR 901).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanarDeckOp {
    /// Reveal the top card of the planar deck; the actor may put it on the bottom (Stairs to Infinity).
    RevealTopOptionalBottom,
    /// Reveal the top `count` cards of the planar deck, trigger each revealed plane card's chaos
    /// ability, then put the revealed cards on the bottom of the planar deck (in any order chosen
    /// by the actor when `any_order_bottom` is true) (Pools of Becoming).
    RevealTopTriggerChaos { count: u8, any_order_bottom: bool },
    /// Reveal cards from the top of the planar deck until `plane_count` plane cards are revealed,
    /// trigger chaos on each revealed plane card, then put all revealed cards on the bottom (in
    /// any order chosen by the actor when `any_order_bottom` is true)
    /// (The Fertile Lands of Saulvinia).
    RevealUntilPlanesTriggerChaos {
        plane_count: u8,
        any_order_bottom: bool,
    },
    /// Reveal cards from the top of the planar deck until `plane_count` plane cards are revealed;
    /// the actor chooses one of those plane cards to put on top, and puts the rest of the revealed
    /// cards on the bottom (in a random order when `random_rest_bottom` is true) (Interplanar Tunnel).
    RevealUntilPlanesChooseTop {
        plane_count: u8,
        random_rest_bottom: bool,
    },
}

/// Top-of-library manipulation actions executed by [`PlayerMutation::LibraryTop`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LibraryTopAction {
    /// Scry N (CR 701.18).
    Scry(ValueExpr),
    /// Surveil N (CR 701.42).
    Surveil(ValueExpr),
    /// Mill N (CR 701.13).
    Mill(ValueExpr),
    /// Optionally reveal the top card of controller's library.
    MayRevealTop,
    /// Manifest the top N cards of library (CR 701.34).
    ManifestTop(ValueExpr),
    /// Manifest dread (CR 701.62).
    ManifestDread,
    /// Reveal the next unrevealed card from the top of the player's library, appending it to `bind_to`.
    /// Sets `last_action_succeeded = true` iff a card was revealed (Unfinity: Push Your Luck).
    RevealNextToBinding { bind_to: BindingId },
}

/// Dice-rolling and coin-flipping actions executed by [`PlayerMutation::RandomEvent`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RandomEventOp {
    /// Roll `count` dice with `sides` faces, combine via `mode`, and splice matching `bands` (CR 706).
    RollDie {
        sides: std::num::NonZeroU16,
        count: ValueExpr,
        mode: DieRollMode,
        bonus: Option<ValueExpr>,
        bands: Vec<DieRollBand>,
    },
    /// Flip coins using `mode` with optional win/lose bodies or lose jump destination (CR 705).
    FlipCoins {
        mode: CoinFlipMode,
        win_body: Option<Box<ExecutableBody>>,
        lose_body: Option<Box<ExecutableBody>>,
        lose_destination: Option<usize>,
    },
    /// Roll `count` dice with `sides` faces and store those `(sides, value)` results on each object
    /// matched by `target` (e.g. Centaur of Attention).
    RollDieAndStore {
        sides: std::num::NonZeroU16,
        count: ValueExpr,
        target: Box<super::ObjectQuery>,
    },
    /// Prompt the player to choose any subset of stored die results on `target` and reroll them in place.
    RerollStoredResults { target: Box<super::ObjectQuery> },
    /// Reroll `sides`-sided dice among players in `contenders` tied for the lowest (`highest = false`)
    /// or highest (`highest = true`) `last_roll_result` until a unique extremum exists (CR 706).
    /// Non-tied players keep their prior `last_roll_result`; tied contenders reroll in seat order,
    /// respecting die-roll replacement effects and emitting `DieRolled` occurrences. When `bind_winner`
    /// is set, binds `ExecValue::Players(vec![winner])` (or empty if no contenders had a roll).
    BreakDieRollTies {
        contenders: Box<super::PlayerSelector>,
        sides: std::num::NonZeroU16,
        highest: bool,
        bind_winner: Option<super::BindingId>,
    },
    /// Choose a counter kind at random from `kinds` that `subject` does not already have on it
    /// and put one counter of that kind on `subject` (e.g. Crystalline Giant).
    PutRandomMissingCounter {
        subject: Box<super::ObjectQuery>,
        kinds: Vec<crate::effects::CounterKind>,
    },
}

/// Domain for [`PlayerKeywordAction::SecretChoice`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretChoiceDomain {
    /// Each chooser secretly picks one of the named `options`.
    NamedOptions(Vec<String>),
    /// Each chooser secretly picks a number `>= min`.
    Number { min: u16 },
    /// Each chooser secretly picks one object from `query`; the union is bound to `bind_to`.
    Object {
        query: Box<super::ObjectQuery>,
        bind_to: super::BindingId,
    },
}

/// Characteristic-noting action executed by [`PlayerKeywordAction::NoteCharacteristic`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteCharacteristicAction {
    /// Copy the activation mana spent on the source permanent into its noted mana slots.
    ActivationMana,
    /// Note one creature type of the triggering spell that has not yet been noted on the source.
    UnnotedCreatureTypeFromTrigger,
    /// Note the number and kind of counters on the ability's target creature (e.g. Tawnos's Coffin).
    CountersOnTarget,
}

/// Keyword actions executed by [`PlayerMutation::KeywordAction`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerKeywordAction {
    /// Proliferate (CR 701.27).
    Proliferate,
    /// Clash with an opponent (CR 701.23).
    Clash,
    /// Bolster N (CR 701.32).
    Bolster(u16),
    /// Populate (CR 701.30).
    Populate,
    /// Amass subtype N (CR 701.44).
    Amass {
        army: spellwake_contracts::creature_types::CreatureTypeId,
        subtype: spellwake_contracts::creature_types::CreatureTypeId,
        amount: ValueExpr,
    },
    /// Blight N (choose a controlled creature to get N -1/-1 counters).
    Blight { amount: ValueExpr },
    /// Collect evidence N (CR 701.59).
    CollectEvidence { minimum: ValueExpr },
    /// Incubate `count` (CR 701.51).
    Incubate { count: ValueExpr },
    /// Demonstrate (CR 702.144).
    Demonstrate,
    /// Ripple N (CR 702.60).
    Ripple(u8),
    /// Extort (CR 702.101): optionally pay {W/B}, each opponent loses 1 life and you gain that much.
    ExtortDrain,
    /// Learn (CR 701.45a): reveal a Lesson from outside the game into hand, or discard a card to draw a card, or do nothing.
    Learn,
    /// Emit a [`RulesOccurrence::KeywordCostResolved`] event for the resolving ability's source object.
    EmitKeywordCostOutcome {
        keyword: crate::program::KeywordCostKind,
        paid: bool,
    },
    /// Run a CR turn-order life-bidding auction among `spec.players` (optionally including target's controller).
    BidLife {
        initial_bid: u16,
        any_initial: bool,
        include_target_controller: bool,
    },
    /// Note a characteristic on the resolving ability's source object.
    NoteCharacteristic(NoteCharacteristicAction),
    /// Conduct a simultaneous secret choice among `spec.players` (optionally including target player).
    SecretChoice {
        domain: SecretChoiceDomain,
        include_target_player: bool,
    },
    /// Force each selected player to activate a mana ability of each untapped land they control (Drain Power, Pygmy Hippo).
    ForceActivateAllLandManaAbilities,
    /// Add to each selected player's mana pool the mana most recently emptied by `EmptyManaPool` (Drain Power).
    AddManaLostThisWay,
    /// CR 107.3c: Double the chosen value of X on the triggering spell currently on the stack (Unbound Flourishing).
    DoubleTriggerSpellX,
    /// CR 107.3c: Set the chosen value of X on the triggering spell or activated ability currently on the stack (Glava, Five-Advents Mage).
    SetTriggerStackX(u32),
    /// Pay a waterbend cost during effect resolution (optionally tapping untapped artifacts and
    /// creatures controlled by the player to pay {1} generic each, then paying remaining mana and
    /// emitting `PlayerTriggerAction::Waterbended`).
    PayWaterbend {
        mana: crate::mana::ManaCost,
        x_symbols: u8,
        optional: bool,
        helpers: Option<super::BindingId>,
        bind_paid: Option<super::BindingId>,
    },
    /// Playtest (`Boulder Jockey`): pay `{D}` by giving up remaining land drop(s) this turn.
    PayLandDrop {
        count: u8,
        bind_paid: Option<super::BindingId>,
    },
    /// Un-set (`Flaccify`): atomically pay a mana cost that includes half-mana symbols (`{½}`, `{HR}`, etc.).
    PayManaWithHalf {
        fixed: crate::mana::ManaCost,
        half_generic: u8,
        half_colored: Vec<(crate::mana::ManaType, u8)>,
        bind_paid: Option<super::BindingId>,
    },
    /// Roll a six-sided die to visit your Attractions (CR 701.49a).
    RollToVisitAttractions,
    /// Claim the prize of the resolving Attraction (Unfinity CR 701.51).
    ClaimAttractionPrize,
    /// Playtest (`All-Star Kicker`): one player on the team gives a permanent they control
    /// or a card in their hand to another player on the same team.
    PassTheBall,
    /// CR 702.174 Gift: deliver the promised gift of `GiftKind` to the chosen opponent.
    DeliverGift(crate::program::GiftKind),
}

/// Player-level state transition executed by [`MutatePlayerSpec`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlayerMutation {
    /// Add (`pay: false`) or pay/remove (`pay: true`) player counters of `kind`.
    Counter {
        kind: CounterKind,
        amount: ValueExpr,
        pay: bool,
    },
    /// Win, lose, or draw the game.
    GameOutcome(PlayerGameOutcome),
    /// Turn-structure mutation (extra turn, end turn, additional combat, extra loyalty activation).
    TurnFlow(TurnFlowOp),
    /// Designation or global-clock mutation (monarch, ascend, speed, day/night, initiative, Ring).
    Designation(PlayerDesignationOp),
    /// Venture into a dungeon (CR 701.46; `undercity` forces Undercity).
    VentureIntoDungeon { undercity: bool },
    /// Top-of-library manipulation (scry, surveil, mill, reveal top, manifest, manifest dread).
    LibraryTop(LibraryTopAction),
    /// Random event resolution (roll dice or flip coins).
    RandomEvent(RandomEventOp),
    /// Add mana to the selected player's mana pool.
    AddMana(EffectManaYield),
    /// Empty all unspent mana from the selected player's mana pool (Worldpurge, Power Sink, Mana Short).
    EmptyManaPool,
    /// Write one of the triggering creature's creature types onto each selected player's buddy list (`Champion of the Hareish`).
    WriteTriggerSubjectTypeOnBuddyList,
    /// Record the letter bound in `slot` onto the resolving source's noted-letters set (`Abstract Iguanart`).
    RecordNotedLetterFromSlot(crate::toolbox::BindingId),
    /// Record each selected player's last chosen named option for the resolving source object
    /// (case-insensitive, e.g. Two Streams Facility's `"green anchor"` / `"red waterfall"`).
    SetNamedChoice { label: String },
    /// Swap each selected player's recorded named option for the resolving source object between
    /// `first` and `second` (e.g. Two Streams Facility chaos ability).
    SwapNamedChoice { first: String, second: String },
    /// Reveal cards from the top of the planar deck until `plane_count` non-phenomenon plane cards
    /// are revealed, planeswalk to them (keeping current planes if `keep_current_planes`), and put
    /// all other revealed cards on the bottom of the planar deck (Norn's Seedcore, Spatial Merging).
    PlaneswalkRevealUntil {
        plane_count: std::num::NonZeroU8,
        keep_current_planes: bool,
    },
    /// Planeswalk directly to a specific named plane in the planar deck (e.g. `Seek Bolas's Counsel`).
    PlaneswalkToNamed { plane_name: String },
    /// Player keyword action (proliferate, clash, bolster, populate, amass, blight, etc.).
    KeywordAction(PlayerKeywordAction),
    /// Watch the next spell or loyalty ability (`loyalty_only`: next loyalty only vs spell or loyalty twice).
    WatchNextSpellOrLoyalty { loyalty_only: bool },
    /// Select the player with highest/lowest life total into `chosen_player`.
    SelectExtremeLife {
        highest: bool,
        tie_mode: ExtremeLifeTieMode,
    },
    /// Choose one of `last_moved_objects` into `last_moved_objects`.
    ChooseOneLastMoved,
    /// Behold a permanent/hand card matching `filter` (`optional` allows declining).
    Behold {
        filter: Box<ObjectFilter>,
        optional: bool,
    },
    /// Vote on `options` (`secret` hides votes until reveal).
    /// Conduct a council/secret vote among selected players over named options or a typed [`VoteDomain`].
    Vote {
        options: Vec<String>,
        domain: Option<Box<VoteDomain>>,
        secret: bool,
    },
    /// Offer controller to place `amount` counters on source, branching to `placed_destination` or `declined_destination`.
    OfferSourceCounters {
        amount: spellwake_contracts::RulesInteger,
        placed_destination: usize,
        declined_destination: usize,
    },
    /// Choose `count` cards matching filter from a revealed hand and apply `action`.
    ChooseRevealedHandCard {
        minimum_mana_value: u16,
        nonland_only: bool,
        filter: Option<Box<ObjectFilter>>,
        count: std::num::NonZeroU8,
        action: ChosenHandAction,
    },
    /// Reveal top `count` cards, divide into two piles, and move chosen/other piles to destinations.
    RevealTopTwoPiles {
        count: ValueExpr,
        controller_divides: bool,
        target_opponent: bool,
        chosen_dest: LookTopKeepDest,
        other_dest: LookTopRestDest,
    },
    /// Offer each player in `spec.players` (APNAP) to perform `cost_body`; first to accept runs `paid_body`, else `declined_body`.
    OfferAnyPlayer {
        cost_body: Box<ExecutableBody>,
        paid_body: Box<ExecutableBody>,
        declined_body: Option<Box<ExecutableBody>>,
    },
    /// Sacrifice permanents at random until a land is sacrificed.
    SacrificeRandomUntilLand,
    /// Exile one permanent per player until the resolving source leaves the battlefield.
    ExileOnePerPlayerUntilSourceLeaves,
    /// Bind X on the currently resolving stack entry to `ValueExpr`.
    BindResolutionX(ValueExpr),
    /// Check an intervening-if condition during resolution; abort if false.
    RequireCondition(InterveningCondition),
    /// Remove all counters of `kind` from each selected player (e.g. poison counters).
    LoseAllCounters(CounterKind),
    /// Unfinity (`Sole Performer`): add `{T}` tap symbols that can be spent to pay `{T}` costs.
    AddTapSymbols(u8),
    /// Unstable (`Clocknapper`): steal the chosen phase from `target_player` during their next turn.
    StealPhaseNextTurn {
        target_player: Box<PlayerSelector>,
        phase_binding: Option<super::BindingId>,
    },
    /// Choose a random Magic card name (Discord, Lord of Disharmony) and bind it to `bind_to`.
    ChooseRandomCardName {
        nonland_only: bool,
        bind_to: super::BindingId,
    },
    /// Remove the resolving source emblem from the command zone.
    RemoveSourceEmblem,
    /// Conjure one or more real non-token card objects from the named-card catalog into a zone.
    ConjureCards(Box<ConjureSpec>),
    /// CR 725: Commit the subgame outcome from `winners_binding` and shuffle all players' libraries (Shahrazad).
    CommitSubgameOutcome {
        winners_binding: crate::toolbox::BindingId,
        shuffle_libraries: bool,
    },
    /// Honor-system physical dexterity flip commit (`Chaos Orb`, `Falling Star`):
    /// records whether the flip turned over completely (`turned_over_binding` option index 0)
    /// and which permanents were touched (`touched_binding`).
    CommitPhysicalFlip {
        turned_over_binding: crate::toolbox::BindingId,
        touched_binding: Option<crate::toolbox::BindingId>,
    },
    /// Atomically exchange control of all permanents and/or cards in hands, libraries, and
    /// graveyards between each selected player and the first player in `other` (`Mirror Mirror`).
    ExchangeControlAndZones {
        other: Box<PlayerSelector>,
        include_permanents: bool,
        include_hands: bool,
        include_libraries: bool,
        include_graveyards: bool,
    },
    /// Mark that the player who wins this game also wins the match (`Snap Judgment`).
    SetGameWinnerWinsMatch,
    /// Clear commander designation on all commanders owned by each selected player except `keep` (`You're in Command`).
    RemoveOtherCommanders {
        keep: Box<crate::toolbox::ObjectQuery>,
    },
    /// Randomly redistribute cards in `exiled_binding` to players matching their prior controlled counts
    /// and return them to the battlefield under each recipient's control (`Gerrymandering`).
    RedistributeExiledByPriorController {
        exiled_binding: crate::toolbox::BindingId,
    },
    /// Scan `zone`, reveal cards at random via `EntropyTape` until one matches `until_filter`,
    /// and bind the matching card to `bind_found` (`Wormhole Warp`).
    RevealRandomFromZoneUntil {
        zone: Box<crate::toolbox::QueryZone>,
        until_filter: Box<ObjectFilter>,
        bind_found: crate::toolbox::BindingId,
    },
    /// Turn selected permanents face down and shuffle their order via `EntropyTape` (`Jalum Grifter`).
    ShuffleObjectsFaceDown {
        objects: Box<crate::toolbox::ObjectQuery>,
        bind_shuffled: crate::toolbox::BindingId,
    },
    /// Move or reset a named counter on a printed track and emit `RulesOccurrence::CounterTrackMoved` (`Water Gun Balloon Game`).
    UpdateCounterTrack {
        counter_type: String,
        steps: i32,
        set_position: Option<String>,
        reset_all: bool,
    },
    /// Copy chapter `chapter` of the Saga card in `source_object` onto the stack under the selected player's control (`The Many Deeds of Belzenlok`).
    CopySagaChapter {
        source_object: Box<crate::toolbox::ObjectQuery>,
        chapter: u8,
    },
    /// Switch `step` between the resolving ability's controller and each selected opponent (`Chronobot`).
    SwitchStepWithOpponent {
        step: crate::turn::Step,
        while_source_on_battlefield: bool,
    },
    /// Convert each selected player's hand into an ordered revealed program (`The Grand Calcutron`).
    HandBecomesProgram,
    /// Reveal and place the object(s) in `object` into each selected player's program (`The Grand Calcutron`).
    PlaceInProgram {
        object: Box<crate::toolbox::ObjectQuery>,
    },
    /// Transform cards owned by each selected player that aren't on the battlefield into `replacement` (`Bombardment`).
    TransformOwnedOffBattlefieldCards {
        replacement: std::sync::Arc<crate::program::Program>,
        until_end_of_turn: bool,
    },
    /// Initialize (if needed) and deterministically shuffle each selected player's 5-card basic-land whammy deck (`Whammy Burn`).
    ShuffleWhammyDeck,
    /// Reveal the next card from each selected player's whammy deck, appending it to `last_moved_objects`;
    /// sets `last_action_succeeded = !matched_stop && has_more_cards` (`Whammy Burn`).
    RevealNextWhammyCard { stop_filter: Box<ObjectFilter> },
    /// Exile cards from the bottom of each selected player's library until `count` cards matching `filter`
    /// have been exiled or the library is empty (`Memory Test`).
    ExileFromLibraryBottomUntil {
        filter: Box<ObjectFilter>,
        count: u32,
    },
    /// Delete the first letter of each selected player's name until end of turn (`Stet, Draconic Proofreader`).
    DeleteFirstLetterOfName,
    /// Shuffle each selected player's library and deal it round-robin into `count` sub-libraries (`Split Screen`).
    SplitLibrary { count: u8 },
    /// Clear split sub-libraries for each selected player and shuffle their library (`Split Screen`).
    MergeLibraries,
    /// Add `delta` (+1 or -1) to the most recent die roll result in resolution state (`Scooch`).
    AdjustLastDieRoll { delta: i8 },
    /// Conjure a copy of the card named in `card_name_binding` into exile and grant each selected
    /// player permission to cast it for `duration` (spending mana of any type when `any_type_mana`) (`Discord, Lord of Disharmony`).
    GrantCastCopyOfNamedCard {
        card_name_binding: crate::toolbox::BindingId,
        duration: crate::characteristics::ResolvedDuration,
        any_type_mana: bool,
    },
}

/// Destination zone for conjured cards (`PlayerMutation::ConjureCards`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConjureDestination {
    Hand,
    LibraryTop,
    LibraryBottom,
    Battlefield,
    Graveyard,
    Exile,
}

/// Specification for [`PlayerMutation::ConjureCards`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConjureSpec {
    /// Number of copies per listed card (or number of random draws when `random` is true).
    pub count: ValueExpr,
    /// Canonical card names to conjure.
    pub card_names: Vec<String>,
    /// When true, uniformly sample `count` names from `card_names` via `EntropyTape`.
    pub random: bool,
    pub destination: ConjureDestination,
    /// Optional target permanent to attach each conjured Aura to on battlefield entry.
    pub attached_to: Option<Box<crate::toolbox::ObjectQuery>>,
    /// When true, publicly reveal the conjured card(s).
    pub reveal: bool,
}

impl PlayerMutation {
    #[must_use]
    pub fn uses_target(&self) -> bool {
        match self {
            Self::Counter { amount, .. }
            | Self::LibraryTop(
                LibraryTopAction::Scry(amount)
                | LibraryTopAction::Surveil(amount)
                | LibraryTopAction::Mill(amount)
                | LibraryTopAction::ManifestTop(amount),
            )
            | Self::KeywordAction(
                PlayerKeywordAction::Incubate { count: amount }
                | PlayerKeywordAction::Blight { amount }
                | PlayerKeywordAction::CollectEvidence { minimum: amount },
            ) => amount.uses_target(),
            Self::Behold { filter, .. } => crate::toolbox::query::filter_uses_target(filter),
            Self::AddMana(yield_kind) => yield_kind.uses_target(),
            Self::GameOutcome(_)
            | Self::TurnFlow(_)
            | Self::Designation(_)
            | Self::VentureIntoDungeon { .. }
            | Self::LibraryTop(
                LibraryTopAction::MayRevealTop
                | LibraryTopAction::ManifestDread
                | LibraryTopAction::RevealNextToBinding { .. },
            )
            | Self::KeywordAction(
                PlayerKeywordAction::Proliferate
                | PlayerKeywordAction::Clash
                | PlayerKeywordAction::Bolster(_)
                | PlayerKeywordAction::Populate
                | PlayerKeywordAction::Demonstrate
                | PlayerKeywordAction::Ripple(_)
                | PlayerKeywordAction::ExtortDrain
                | PlayerKeywordAction::Learn
                | PlayerKeywordAction::EmitKeywordCostOutcome { .. }
                | PlayerKeywordAction::BidLife { .. }
                | PlayerKeywordAction::NoteCharacteristic(_)
                | PlayerKeywordAction::SecretChoice { .. }
                | PlayerKeywordAction::ForceActivateAllLandManaAbilities
                | PlayerKeywordAction::AddManaLostThisWay
                | PlayerKeywordAction::PayWaterbend { .. }
                | PlayerKeywordAction::PayLandDrop { .. }
                | PlayerKeywordAction::PayManaWithHalf { .. }
                | PlayerKeywordAction::RollToVisitAttractions
                | PlayerKeywordAction::ClaimAttractionPrize
                | PlayerKeywordAction::PassTheBall
                | PlayerKeywordAction::DeliverGift(_),
            ) => false,
            Self::KeywordAction(PlayerKeywordAction::Amass { amount, .. }) => amount.uses_target(),
            Self::WatchNextSpellOrLoyalty { .. }
            | Self::SelectExtremeLife { .. }
            | Self::ChooseOneLastMoved
            | Self::Vote { .. }
            | Self::OfferSourceCounters { .. }
            | Self::RequireCondition(_)
            | Self::LoseAllCounters(_)
            | Self::AddTapSymbols(_)
            | Self::ChooseRandomCardName { .. }
            | Self::RemoveSourceEmblem
            | Self::CommitSubgameOutcome { .. }
            | Self::CommitPhysicalFlip { .. }
            | Self::DeleteFirstLetterOfName
            | Self::SplitLibrary { .. }
            | Self::MergeLibraries
            | Self::AdjustLastDieRoll { .. }
            | Self::GrantCastCopyOfNamedCard { .. } => false,
            Self::StealPhaseNextTurn { target_player, .. } => target_player.uses_target(),
            Self::SacrificeRandomUntilLand
            | Self::ExileOnePerPlayerUntilSourceLeaves
            | Self::ChooseRevealedHandCard { .. } => true,
            Self::RandomEvent(RandomEventOp::RollDie { count, bands, .. }) => {
                count.uses_target()
                    || bands.iter().any(|b| {
                        b.body
                            .instructions
                            .iter()
                            .any(crate::program::Instruction::uses_mode_target)
                    })
            }
            Self::RandomEvent(RandomEventOp::RollDieAndStore { count, target, .. }) => {
                count.uses_target() || target.uses_target()
            }
            Self::RandomEvent(RandomEventOp::RerollStoredResults { target }) => {
                target.uses_target()
            }
            Self::RandomEvent(RandomEventOp::PutRandomMissingCounter { subject, .. }) => {
                subject.uses_target()
            }
            Self::RandomEvent(RandomEventOp::FlipCoins {
                mode,
                win_body,
                lose_body,
                ..
            }) => {
                matches!(mode, CoinFlipMode::Count(v) if v.uses_target())
                    || win_body.as_deref().is_some_and(|b| {
                        b.instructions
                            .iter()
                            .any(crate::program::Instruction::uses_mode_target)
                    })
                    || lose_body.as_deref().is_some_and(|b| {
                        b.instructions
                            .iter()
                            .any(crate::program::Instruction::uses_mode_target)
                    })
            }
            Self::RevealTopTwoPiles {
                count,
                target_opponent,
                ..
            } => *target_opponent || count.uses_target(),
            Self::OfferAnyPlayer {
                cost_body,
                paid_body,
                declined_body,
            } => {
                cost_body
                    .instructions
                    .iter()
                    .any(crate::program::Instruction::uses_mode_target)
                    || paid_body
                        .instructions
                        .iter()
                        .any(crate::program::Instruction::uses_mode_target)
                    || declined_body.as_deref().is_some_and(|b| {
                        b.instructions
                            .iter()
                            .any(crate::program::Instruction::uses_mode_target)
                    })
            }
            Self::BindResolutionX(expr) => expr.uses_target(),
            Self::ConjureCards(spec) => {
                spec.count.uses_target()
                    || spec
                        .attached_to
                        .as_deref()
                        .is_some_and(crate::toolbox::ObjectQuery::uses_target)
            }
            Self::RandomEvent(RandomEventOp::BreakDieRollTies { contenders, .. }) => {
                contenders.uses_target()
            }
            Self::ExchangeControlAndZones { other, .. } => other.uses_target(),
            Self::RemoveOtherCommanders { keep } => keep.uses_target(),
            Self::RevealRandomFromZoneUntil { zone, .. } => zone.uses_target(),
            Self::ShuffleObjectsFaceDown { objects, .. } => objects.uses_target(),
            Self::CopySagaChapter { source_object, .. } => source_object.uses_target(),
            Self::PlaceInProgram { object } => object.uses_target(),
            Self::SetGameWinnerWinsMatch
            | Self::SwitchStepWithOpponent { .. }
            | Self::HandBecomesProgram
            | Self::TransformOwnedOffBattlefieldCards { .. }
            | Self::ShuffleWhammyDeck
            | Self::RevealNextWhammyCard { .. }
            | Self::ExileFromLibraryBottomUntil { .. }
            | Self::RedistributeExiledByPriorController { .. }
            | Self::UpdateCounterTrack { .. }
            | Self::EmptyManaPool
            | Self::WriteTriggerSubjectTypeOnBuddyList
            | Self::RecordNotedLetterFromSlot(_)
            | Self::SetNamedChoice { .. }
            | Self::SwapNamedChoice { .. }
            | Self::PlaneswalkRevealUntil { .. }
            | Self::PlaneswalkToNamed { .. }
            | Self::KeywordAction(
                PlayerKeywordAction::DoubleTriggerSpellX | PlayerKeywordAction::SetTriggerStackX(_),
            ) => false,
        }
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::Counter { amount, .. }
            | Self::LibraryTop(
                LibraryTopAction::Scry(amount)
                | LibraryTopAction::Surveil(amount)
                | LibraryTopAction::Mill(amount)
                | LibraryTopAction::ManifestTop(amount),
            )
            | Self::KeywordAction(
                PlayerKeywordAction::Incubate { count: amount }
                | PlayerKeywordAction::Blight { amount }
                | PlayerKeywordAction::CollectEvidence { minimum: amount },
            ) => amount
                .validate_vocabulary(vocabulary)
                .map_err(|_| DefinitionError::InvalidInstruction),
            Self::Behold { filter, .. } => filter.validate_vocabulary(vocabulary),
            Self::KeywordAction(PlayerKeywordAction::Amass {
                army,
                subtype,
                amount,
            }) => {
                if vocabulary.label(*army).is_none() || vocabulary.label(*subtype).is_none() {
                    return Err(DefinitionError::ForeignCreatureType);
                }
                amount
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)
            }
            Self::AddMana(yield_kind) => yield_kind.validate_vocabulary(vocabulary),
            Self::RandomEvent(RandomEventOp::RollDieAndStore { count, target, .. }) => {
                count
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
                target.validate_vocabulary(vocabulary)
            }
            Self::RandomEvent(RandomEventOp::RerollStoredResults { target }) => {
                target.validate_vocabulary(vocabulary)
            }
            Self::RandomEvent(RandomEventOp::BreakDieRollTies { contenders, .. }) => {
                contenders.validate_vocabulary(vocabulary)
            }
            Self::RandomEvent(RandomEventOp::RollDie { count, .. })
            | Self::RevealTopTwoPiles { count, .. }
            | Self::BindResolutionX(count) => count
                .validate_vocabulary(vocabulary)
                .map_err(|_| DefinitionError::InvalidInstruction),
            Self::ChooseRevealedHandCard { filter, .. } => {
                if let Some(f) = filter {
                    f.validate_vocabulary(vocabulary)?;
                }
                Ok(())
            }
            Self::Vote {
                domain: Some(domain),
                ..
            } => {
                if let VoteDomain::Objects { query, .. } = domain.as_ref() {
                    query.validate_vocabulary(vocabulary)?;
                }
                Ok(())
            }
            Self::ConjureCards(spec) => {
                if spec.card_names.is_empty()
                    || spec.card_names.iter().any(|name| name.trim().is_empty())
                {
                    return Err(DefinitionError::InvalidInstruction);
                }
                if spec.attached_to.is_some() && spec.destination != ConjureDestination::Battlefield
                {
                    return Err(DefinitionError::InvalidInstruction);
                }
                spec.count
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
                if let Some(attached) = spec.attached_to.as_deref() {
                    attached.validate_vocabulary(vocabulary)?;
                }
                Ok(())
            }
            Self::PlaceInProgram { object } => object.validate_vocabulary(vocabulary),
            Self::RevealNextWhammyCard { stop_filter }
            | Self::ExileFromLibraryBottomUntil {
                filter: stop_filter,
                ..
            } => stop_filter.validate_vocabulary(vocabulary),
            _ => Ok(()),
        }
    }
}

/// Candidate domain for `PlayerMutation::Vote` (CR 701.32).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoteDomain {
    /// Fixed named choices (e.g. "time" or "money").
    Named(Vec<String>),
    /// Objects returned by `query` (e.g. Council's Judgment, Custodi Squire, Vault 11, Trap the Trespassers).
    Objects {
        query: Box<crate::toolbox::ObjectQuery>,
        allow_abstain: bool,
        bind_most: Option<crate::toolbox::BindingId>,
        bind_any: Option<crate::toolbox::BindingId>,
    },
    /// Players in the game (optionally excluding each voter themselves: Círdan, Mob Verdict).
    Players { exclude_self: bool },
    /// Colors in `ColorMask` (Council Guardian).
    Colors(crate::program::ColorMask),
}

/// Specification for `Instruction::MutatePlayer`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MutatePlayerSpec {
    pub players: PlayerSelector,
    pub op: PlayerMutation,
}

impl MutatePlayerSpec {
    #[must_use]
    pub const fn new(players: PlayerSelector, op: PlayerMutation) -> Self {
        Self { players, op }
    }

    #[must_use]
    pub const fn add_counter(
        players: PlayerSelector,
        kind: CounterKind,
        amount: ValueExpr,
    ) -> Self {
        Self::new(
            players,
            PlayerMutation::Counter {
                kind,
                amount,
                pay: false,
            },
        )
    }

    #[must_use]
    pub const fn pay_counter(
        players: PlayerSelector,
        kind: CounterKind,
        amount: ValueExpr,
    ) -> Self {
        Self::new(
            players,
            PlayerMutation::Counter {
                kind,
                amount,
                pay: true,
            },
        )
    }

    #[must_use]
    pub const fn win_game(players: PlayerSelector) -> Self {
        Self::new(players, PlayerMutation::GameOutcome(PlayerGameOutcome::Win))
    }

    #[must_use]
    pub const fn lose_game(players: PlayerSelector) -> Self {
        Self::new(
            players,
            PlayerMutation::GameOutcome(PlayerGameOutcome::Lose),
        )
    }

    #[must_use]
    pub const fn draw_game() -> Self {
        Self::new(
            PlayerSelector::Group(crate::program::AffectedPlayers::EachPlayer),
            PlayerMutation::GameOutcome(PlayerGameOutcome::Draw),
        )
    }

    #[must_use]
    pub const fn take_extra_turn(players: PlayerSelector) -> Self {
        Self::new(players, PlayerMutation::TurnFlow(TurnFlowOp::TakeExtraTurn))
    }

    /// Deliver a CR 702.174 promised gift to the opponent chosen when casting the source spell.
    #[must_use]
    pub const fn deliver_gift(kind: crate::program::GiftKind) -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::KeywordAction(PlayerKeywordAction::DeliverGift(kind)),
        )
    }

    #[must_use]
    pub const fn end_turn() -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::TurnFlow(TurnFlowOp::EndTurn),
        )
    }

    #[must_use]
    pub const fn become_monarch(players: PlayerSelector) -> Self {
        Self::new(
            players,
            PlayerMutation::Designation(PlayerDesignationOp::BecomeMonarch),
        )
    }

    #[must_use]
    pub const fn ascend() -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::Designation(PlayerDesignationOp::Ascend),
        )
    }

    #[must_use]
    pub const fn increase_speed() -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::Designation(PlayerDesignationOp::IncreaseSpeed),
        )
    }

    #[must_use]
    pub const fn set_day_night(clock: DayNight) -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::Designation(PlayerDesignationOp::SetDayNight(clock)),
        )
    }

    #[must_use]
    pub fn resolving_player(&self) -> Option<crate::program::ResolvingPlayer> {
        match &self.players {
            PlayerSelector::Resolving(p)
            | PlayerSelector::Group(crate::program::AffectedPlayers::One(p)) => Some(*p),
            _ => None,
        }
    }

    #[must_use]
    pub fn is_progress_or_choice_op(&self) -> bool {
        self.is_pass_c_or_selection_op()
            || matches!(
                self.op,
                PlayerMutation::KeywordAction(PlayerKeywordAction::ExtortDrain)
                    | PlayerMutation::RandomEvent(_)
                    | PlayerMutation::LibraryTop(LibraryTopAction::MayRevealTop)
                    | PlayerMutation::OfferSourceCounters { .. }
                    | PlayerMutation::ChooseRevealedHandCard { .. }
                    | PlayerMutation::RevealTopTwoPiles { .. }
                    | PlayerMutation::OfferAnyPlayer { .. }
                    | PlayerMutation::SacrificeRandomUntilLand
                    | PlayerMutation::ExileOnePerPlayerUntilSourceLeaves
                    | PlayerMutation::BindResolutionX(_)
                    | PlayerMutation::RequireCondition(_)
            )
    }

    #[must_use]
    pub fn is_pass_c_or_selection_op(&self) -> bool {
        matches!(
            self.op,
            PlayerMutation::Designation(
                PlayerDesignationOp::TakeInitiative
                    | PlayerDesignationOp::CompleteDungeon(_)
                    | PlayerDesignationOp::RingTemptsYou
            ) | PlayerMutation::VentureIntoDungeon { .. }
                | PlayerMutation::ChooseOneLastMoved
                | PlayerMutation::Behold { .. }
                | PlayerMutation::LibraryTop(
                    LibraryTopAction::ManifestDread | LibraryTopAction::ManifestTop(_),
                )
                | PlayerMutation::Vote { .. }
                | PlayerMutation::KeywordAction(
                    PlayerKeywordAction::Incubate { .. }
                        | PlayerKeywordAction::Demonstrate
                        | PlayerKeywordAction::Ripple(_)
                        | PlayerKeywordAction::Clash
                        | PlayerKeywordAction::Bolster(_)
                        | PlayerKeywordAction::Populate
                        | PlayerKeywordAction::Amass { .. }
                        | PlayerKeywordAction::Blight { .. }
                        | PlayerKeywordAction::CollectEvidence { .. }
                        | PlayerKeywordAction::Learn
                        | PlayerKeywordAction::EmitKeywordCostOutcome { .. }
                        | PlayerKeywordAction::BidLife { .. }
                        | PlayerKeywordAction::NoteCharacteristic(_)
                        | PlayerKeywordAction::SecretChoice { .. }
                        | PlayerKeywordAction::ForceActivateAllLandManaAbilities
                        | PlayerKeywordAction::AddManaLostThisWay
                        | PlayerKeywordAction::PayWaterbend { .. }
                        | PlayerKeywordAction::PayLandDrop { .. }
                        | PlayerKeywordAction::PayManaWithHalf { .. }
                        | PlayerKeywordAction::RollToVisitAttractions
                        | PlayerKeywordAction::ClaimAttractionPrize
                        | PlayerKeywordAction::PassTheBall
                )
        )
    }

    #[must_use]
    pub const fn additional_loyalty_activation() -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::TurnFlow(TurnFlowOp::AdditionalLoyaltyActivation),
        )
    }

    #[must_use]
    pub const fn additional_combat(untap: CombatUntapGroup) -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::TurnFlow(TurnFlowOp::AdditionalCombat {
                untap,
                followed_by_main: true,
            }),
        )
    }

    #[must_use]
    pub const fn additional_combat_only(untap: CombatUntapGroup) -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::TurnFlow(TurnFlowOp::AdditionalCombat {
                untap,
                followed_by_main: false,
            }),
        )
    }

    #[must_use]
    pub const fn watch_next_spell_or_loyalty(loyalty_only: bool) -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::WatchNextSpellOrLoyalty { loyalty_only },
        )
    }

    #[must_use]
    pub const fn take_initiative(player: crate::program::ResolvingPlayer) -> Self {
        Self::new(
            PlayerSelector::Resolving(player),
            PlayerMutation::Designation(PlayerDesignationOp::TakeInitiative),
        )
    }

    #[must_use]
    pub const fn venture_into_dungeon(
        player: crate::program::ResolvingPlayer,
        undercity: bool,
    ) -> Self {
        Self::new(
            PlayerSelector::Resolving(player),
            PlayerMutation::VentureIntoDungeon { undercity },
        )
    }

    #[must_use]
    pub const fn ring_tempts_you() -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::Designation(PlayerDesignationOp::RingTemptsYou),
        )
    }

    #[must_use]
    pub const fn select_extreme_life(highest: bool, tie_mode: ExtremeLifeTieMode) -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::SelectExtremeLife { highest, tie_mode },
        )
    }

    #[must_use]
    pub const fn choose_one_last_moved(chooser: crate::program::ResolvingPlayer) -> Self {
        Self::new(
            PlayerSelector::Resolving(chooser),
            PlayerMutation::ChooseOneLastMoved,
        )
    }

    #[must_use]
    pub fn behold(filter: ObjectFilter, optional: bool) -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::Behold {
                filter: Box::new(filter),
                optional,
            },
        )
    }

    #[must_use]
    pub fn manifest_top(player: crate::program::ResolvingPlayer, amount: ValueExpr) -> Self {
        Self::new(
            PlayerSelector::Resolving(player),
            PlayerMutation::LibraryTop(LibraryTopAction::ManifestTop(amount)),
        )
    }

    #[must_use]
    pub const fn manifest_dread() -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::LibraryTop(LibraryTopAction::ManifestDread),
        )
    }

    #[must_use]
    pub fn incubate(count: ValueExpr) -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::KeywordAction(PlayerKeywordAction::Incubate { count }),
        )
    }

    #[must_use]
    pub const fn demonstrate() -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::KeywordAction(PlayerKeywordAction::Demonstrate),
        )
    }

    #[must_use]
    pub const fn ripple(n: u8) -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::KeywordAction(PlayerKeywordAction::Ripple(n)),
        )
    }

    #[must_use]
    pub fn vote(options: Vec<String>, secret: bool) -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::Vote {
                options,
                domain: None,
                secret,
            },
        )
    }

    #[must_use]
    pub fn vote_domain(players: PlayerSelector, domain: VoteDomain, secret: bool) -> Self {
        Self::new(
            players,
            PlayerMutation::Vote {
                options: Vec::new(),
                domain: Some(Box::new(domain)),
                secret,
            },
        )
    }

    #[must_use]
    pub const fn proliferate() -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::KeywordAction(PlayerKeywordAction::Proliferate),
        )
    }

    #[must_use]
    pub const fn clash(chooser: crate::program::ResolvingPlayer) -> Self {
        Self::new(
            PlayerSelector::Resolving(chooser),
            PlayerMutation::KeywordAction(PlayerKeywordAction::Clash),
        )
    }

    #[must_use]
    pub fn learn(players: PlayerSelector) -> Self {
        Self::new(
            players,
            PlayerMutation::KeywordAction(PlayerKeywordAction::Learn),
        )
    }

    #[must_use]
    pub const fn bolster(amount: u16) -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::KeywordAction(PlayerKeywordAction::Bolster(amount)),
        )
    }

    #[must_use]
    pub const fn populate() -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::KeywordAction(PlayerKeywordAction::Populate),
        )
    }

    #[must_use]
    pub fn amass(
        army: spellwake_contracts::creature_types::CreatureTypeId,
        subtype: spellwake_contracts::creature_types::CreatureTypeId,
        amount: u16,
    ) -> Self {
        Self::new(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            PlayerMutation::KeywordAction(PlayerKeywordAction::Amass {
                army,
                subtype,
                amount: ValueExpr::Literal(i64::from(amount).into()),
            }),
        )
    }

    #[must_use]
    pub fn amass_dynamic(
        player: PlayerSelector,
        army: spellwake_contracts::creature_types::CreatureTypeId,
        subtype: spellwake_contracts::creature_types::CreatureTypeId,
        amount: ValueExpr,
    ) -> Self {
        Self::new(
            player,
            PlayerMutation::KeywordAction(PlayerKeywordAction::Amass {
                army,
                subtype,
                amount,
            }),
        )
    }

    #[must_use]
    pub fn blight(player: crate::program::ResolvingPlayer, amount: ValueExpr) -> Self {
        Self::new(
            PlayerSelector::Resolving(player),
            PlayerMutation::KeywordAction(PlayerKeywordAction::Blight { amount }),
        )
    }

    #[must_use]
    pub fn collect_evidence(player: crate::program::ResolvingPlayer, minimum: ValueExpr) -> Self {
        Self::new(
            PlayerSelector::Resolving(player),
            PlayerMutation::KeywordAction(PlayerKeywordAction::CollectEvidence { minimum }),
        )
    }

    #[must_use]
    pub fn add_mana(player: crate::program::ResolvingPlayer, yield_kind: EffectManaYield) -> Self {
        Self::new(
            PlayerSelector::Resolving(player),
            PlayerMutation::AddMana(yield_kind),
        )
    }

    #[must_use]
    pub fn scry(player: crate::program::ResolvingPlayer, amount: ValueExpr) -> Self {
        Self::new(
            PlayerSelector::Resolving(player),
            PlayerMutation::LibraryTop(LibraryTopAction::Scry(amount)),
        )
    }

    #[must_use]
    pub fn surveil(player: crate::program::ResolvingPlayer, amount: ValueExpr) -> Self {
        Self::new(
            PlayerSelector::Resolving(player),
            PlayerMutation::LibraryTop(LibraryTopAction::Surveil(amount)),
        )
    }

    #[must_use]
    pub fn mill(player: crate::program::ResolvingPlayer, amount: ValueExpr) -> Self {
        Self::new(
            PlayerSelector::Resolving(player),
            PlayerMutation::LibraryTop(LibraryTopAction::Mill(amount)),
        )
    }

    #[must_use]
    pub fn extort_drain() -> Self {
        Self::new(
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            PlayerMutation::KeywordAction(PlayerKeywordAction::ExtortDrain),
        )
    }

    #[must_use]
    pub fn roll_die(
        player: ResolvingPlayer,
        sides: std::num::NonZeroU16,
        count: ValueExpr,
        mode: DieRollMode,
        bands: Vec<DieRollBand>,
    ) -> Self {
        Self::new(
            PlayerSelector::Resolving(player),
            PlayerMutation::RandomEvent(RandomEventOp::RollDie {
                sides,
                count,
                mode,
                bonus: None,
                bands,
            }),
        )
    }

    #[must_use]
    pub fn flip_coins(
        player: ResolvingPlayer,
        mode: CoinFlipMode,
        win_body: Option<Box<ExecutableBody>>,
        lose_body: Option<Box<ExecutableBody>>,
        lose_destination: Option<usize>,
    ) -> Self {
        Self::new(
            PlayerSelector::Resolving(player),
            PlayerMutation::RandomEvent(RandomEventOp::FlipCoins {
                mode,
                win_body,
                lose_body,
                lose_destination,
            }),
        )
    }

    #[must_use]
    pub fn may_reveal_library_top() -> Self {
        Self::new(
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            PlayerMutation::LibraryTop(LibraryTopAction::MayRevealTop),
        )
    }

    #[must_use]
    pub fn offer_source_counters(
        amount: spellwake_contracts::RulesInteger,
        placed_destination: usize,
        declined_destination: usize,
    ) -> Self {
        Self::new(
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            PlayerMutation::OfferSourceCounters {
                amount,
                placed_destination,
                declined_destination,
            },
        )
    }

    #[must_use]
    pub fn choose_revealed_hand_card(
        minimum_mana_value: u16,
        nonland_only: bool,
        filter: Option<Box<ObjectFilter>>,
        count: std::num::NonZeroU8,
        action: ChosenHandAction,
    ) -> Self {
        Self::new(
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            PlayerMutation::ChooseRevealedHandCard {
                minimum_mana_value,
                nonland_only,
                filter,
                count,
                action,
            },
        )
    }

    #[must_use]
    pub fn reveal_top_two_piles(
        count: ValueExpr,
        controller_divides: bool,
        target_opponent: bool,
        chosen_dest: LookTopKeepDest,
        other_dest: LookTopRestDest,
    ) -> Self {
        Self::new(
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            PlayerMutation::RevealTopTwoPiles {
                count,
                controller_divides,
                target_opponent,
                chosen_dest,
                other_dest,
            },
        )
    }

    #[must_use]
    pub fn offer_any_player(
        players: AffectedPlayers,
        cost_body: ExecutableBody,
        paid_body: ExecutableBody,
        declined_body: Option<ExecutableBody>,
    ) -> Self {
        Self::new(
            PlayerSelector::Group(players),
            PlayerMutation::OfferAnyPlayer {
                cost_body: Box::new(cost_body),
                paid_body: Box::new(paid_body),
                declined_body: declined_body.map(Box::new),
            },
        )
    }

    #[must_use]
    pub fn sacrifice_random_until_land() -> Self {
        Self::new(
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            PlayerMutation::SacrificeRandomUntilLand,
        )
    }

    #[must_use]
    pub fn exile_one_per_player_until_source_leaves() -> Self {
        Self::new(
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            PlayerMutation::ExileOnePerPlayerUntilSourceLeaves,
        )
    }

    #[must_use]
    pub fn bind_resolution_x(amount: ValueExpr) -> Self {
        Self::new(
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            PlayerMutation::BindResolutionX(amount),
        )
    }

    #[must_use]
    pub fn require_condition(condition: InterveningCondition) -> Self {
        Self::new(
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            PlayerMutation::RequireCondition(condition),
        )
    }

    #[must_use]
    pub fn uses_target(&self) -> bool {
        self.players.uses_target() || self.op.uses_target()
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        self.players.validate_vocabulary(vocabulary)?;
        self.op.validate_vocabulary(vocabulary)
    }
}
