//! Heterogeneous multi-target specification (`BodyTarget::MultiTarget`) and binding-reference
//! analysis for whole-body validation.

use super::{
    AffectedPlayers, AnyTargetKind, BodyTarget, DefinitionError, ExecutableBody, Instruction,
    ObjectFilter, SpellFilter, StackTargetKind, TargetZone, ValueExpr, ValueObjectRef, ValueZone,
};
use crate::toolbox::{
    BindingId, ConditionExpr, DamageSourceQuery, DamageTargetQuery, ObjectQuery, PlayerSelector,
    PromptDomain, QuerySlice, QueryZone, StackOpKind, StackTargetSelector, ZoneController,
    ZoneDest, ZoneSelection,
};
use spellwake_contracts::creature_types::{CreatureTypeId, CreatureTypeVocabulary};
use std::collections::BTreeSet;

/// Cross-slot or aggregate constraint enforced across chosen targets in a [`MultiTargetSpec`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetRelationConstraint {
    SameController,
    DifferentControllers,
    DifferentManaValues,
    DifferentCardTypes,
    SharedCardType,
    MaxTotalPower(Box<ValueExpr>),
    MinTotalPower(Box<ValueExpr>),
    DifferentNames,
    NoSharedCreatureType,
}

/// Complete heterogeneous multi-target announcement contract (`BodyTarget::MultiTarget`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MultiTargetSpec {
    pub slots: Vec<TargetSlotSpec>,
    pub division_slot: Option<(u8, ValueExpr)>,
    pub scale_additional_cost_beyond_first: bool,
    pub constraints: Vec<TargetRelationConstraint>,
}

impl MultiTargetSpec {
    /// Create a multi-target specification with the given ordered target slots.
    #[must_use]
    pub fn new(slots: Vec<TargetSlotSpec>) -> Self {
        Self {
            slots,
            division_slot: None,
            scale_additional_cost_beyond_first: false,
            constraints: Vec::new(),
        }
    }

    /// Add a cross-target relation or aggregate power constraint.
    #[must_use]
    pub fn with_constraint(mut self, constraint: TargetRelationConstraint) -> Self {
        self.constraints.push(constraint);
        self
    }

    /// Attach a divided-effect share slot `(slot_index, total_expr)`.
    #[must_use]
    pub fn with_division_slot(mut self, slot_index: u8, total: ValueExpr) -> Self {
        self.division_slot = Some((slot_index, total));
        self
    }

    /// Mark that additional costs scale per target chosen beyond the first (e.g. Strive).
    #[must_use]
    pub const fn with_scale_additional_cost_beyond_first(mut self) -> Self {
        self.scale_additional_cost_beyond_first = true;
        self
    }

    /// Bind source-relative targeting filters to the exact permanent incarnation.
    pub(crate) fn with_ability_source(mut self, source: crate::object_identity::ObjectId) -> Self {
        for slot in &mut self.slots {
            slot.kind = slot.kind.with_ability_source(source);
            if let Some(widened) = &mut slot.kicker_widened_kind {
                **widened = widened.with_ability_source(source);
            }
        }
        self
    }

    pub(crate) fn rewrite_creature_type(&mut self, from: CreatureTypeId, to: CreatureTypeId) {
        for slot in &mut self.slots {
            slot.kind.rewrite_creature_type(from, to);
            if let Some(widened) = &mut slot.kicker_widened_kind {
                widened.rewrite_creature_type(from, to);
            }
            slot.min.rewrite_creature_type(from, to);
            slot.max.rewrite_creature_type(from, to);
        }
        if let Some((_, expr)) = &mut self.division_slot {
            expr.rewrite_creature_type(from, to);
        }
        for constraint in &mut self.constraints {
            if let TargetRelationConstraint::MaxTotalPower(expr)
            | TargetRelationConstraint::MinTotalPower(expr) = constraint
            {
                expr.rewrite_creature_type(from, to);
            }
        }
    }

    pub(crate) fn validate(
        &self,
        vocabulary: &CreatureTypeVocabulary,
        instructions: &[Instruction],
    ) -> Result<(), DefinitionError> {
        if self.slots.is_empty() || self.slots.len() > usize::from(u8::MAX) {
            return Err(DefinitionError::InvalidInstruction);
        }
        let mut seen_bindings = BTreeSet::new();
        for (idx, slot) in self.slots.iter().enumerate() {
            if !seen_bindings.insert(slot.bind_to) {
                return Err(DefinitionError::InvalidInstruction);
            }
            slot.kind.validate_vocabulary(vocabulary)?;
            if let Some(widened) = &slot.kicker_widened_kind {
                widened.validate_vocabulary(vocabulary)?;
            }
            slot.min.validate_vocabulary(vocabulary)?;
            slot.max.validate_vocabulary(vocabulary)?;
            if let TargetBound::Fixed(0) = slot.max {
                return Err(DefinitionError::InvalidInstruction);
            }
            if let (TargetBound::Fixed(lo), TargetBound::Fixed(hi)) = (&slot.min, &slot.max)
                && lo > hi
            {
                return Err(DefinitionError::InvalidInstruction);
            }
            if let Some(TargetChooser::ControllerOfSlot(ref_idx)) = slot.chooser
                && usize::from(ref_idx) >= idx
            {
                return Err(DefinitionError::InvalidInstruction);
            }
            for relation in &slot.relations {
                let ref_idx = usize::from(relation.referenced_slot());
                if ref_idx >= idx {
                    return Err(DefinitionError::InvalidInstruction);
                }
                if matches!(relation, TargetSlotRelation::OwnedByPlayerSlot(_))
                    && !matches!(
                        self.slots[ref_idx].kind,
                        SingleTargetKind::Player { .. }
                            | SingleTargetKind::PlayerFiltered(_)
                            | SingleTargetKind::AnyTarget(_)
                    )
                {
                    return Err(DefinitionError::InvalidInstruction);
                }
            }
        }
        if let Some((div_idx, expr)) = &self.division_slot {
            if usize::from(*div_idx) >= self.slots.len() {
                return Err(DefinitionError::InvalidInstruction);
            }
            expr.validate_vocabulary(vocabulary)
                .map_err(|_| DefinitionError::InvalidInstruction)?;
        }
        for constraint in &self.constraints {
            if let TargetRelationConstraint::MaxTotalPower(expr)
            | TargetRelationConstraint::MinTotalPower(expr) = constraint
            {
                expr.validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
            }
        }
        let mut referenced = BTreeSet::new();
        collect_instructions_bindings(instructions, &mut referenced);
        for slot in &self.slots {
            for rel in &slot.relations {
                if let Some(target_slot) = self.slots.get(usize::from(rel.referenced_slot())) {
                    referenced.insert(target_slot.bind_to);
                }
            }
        }
        if let Some((div_idx, _)) = self.division_slot
            && let Some(slot) = self.slots.get(usize::from(div_idx))
        {
            referenced.insert(slot.bind_to);
        }
        for slot in &self.slots {
            if !slot.condition_only && !referenced.contains(&slot.bind_to) {
                return Err(DefinitionError::PhantomTarget);
            }
        }
        Ok(())
    }
}

/// Non-controller player choosing targets for a [`TargetSlotSpec`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetChooser {
    Opponent,
    RelatedPlayer,
    /// The controller of the object (or the player) chosen for earlier slot `u8`.
    ControllerOfSlot(u8),
}

/// Filter applied to a targeted player slot via [`SingleTargetKind::PlayerFiltered`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayerTargetFilter {
    DeploymentTeammate,
    ExcludeTriggerController,
    /// Exclude the controller of the ability's source permanent (`Hangman`).
    ExcludeSourceController,
    DealtDamageBySourceThisTurn {
        combat_only: bool,
        opponents_only: bool,
    },
    DealtDamageBySourcePreviously {
        combat_only: bool,
        opponents_only: bool,
    },
    OpponentsOnly,
    ExcludeRelated,
    MoreLifeThanRelated,
    MoreLandsThanRelated,
    MoreCreaturesThanRelated,
    MoreCardsInHandThanRelated,
    FewerCreaturesInGyThanRelated,
    OpponentWhoseTurnItIs,
    LostLifeThisTurn,
    ExcludeSourceOwner,
}

/// One typed slot inside a [`MultiTargetSpec`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetSlotSpec {
    pub kind: SingleTargetKind,
    pub min: TargetBound,
    pub max: TargetBound,
    pub bind_to: BindingId,
    pub relations: Vec<TargetSlotRelation>,
    pub per_player: Option<AffectedPlayers>,
    pub per_player_condition: Option<Box<ConditionExpr>>,
    pub chooser: Option<TargetChooser>,
    pub kicker_widened_kind: Option<Box<SingleTargetKind>>,
    pub kicker_widened_max: Option<TargetBound>,
    pub condition_only: bool,
}

impl TargetSlotSpec {
    /// Construct a slot with explicit min/max bounds and binding ID.
    #[must_use]
    pub fn new(
        kind: SingleTargetKind,
        min: TargetBound,
        max: TargetBound,
        bind_to: BindingId,
    ) -> Self {
        Self {
            kind,
            min,
            max,
            bind_to,
            relations: Vec::new(),
            per_player: None,
            per_player_condition: None,
            chooser: None,
            kicker_widened_kind: None,
            kicker_widened_max: None,
            condition_only: false,
        }
    }

    /// Mark this target slot as used only for targeting/condition checks (exempt from phantom-target rejection).
    #[must_use]
    pub const fn with_condition_only(mut self) -> Self {
        self.condition_only = true;
        self
    }

    /// Delegate choosing this target slot to `chooser` instead of the spell/ability controller.
    #[must_use]
    pub const fn with_chooser(mut self, chooser: TargetChooser) -> Self {
        self.chooser = Some(chooser);
        self
    }

    /// Widen this target slot's kind when an optional kicker/additional cost is paid.
    #[must_use]
    pub fn with_kicker_widened_kind(mut self, kind: SingleTargetKind) -> Self {
        self.kicker_widened_kind = Some(Box::new(kind));
        self
    }

    /// Widen this target slot's maximum bound when an optional kicker/additional cost is paid.
    #[must_use]
    pub fn with_kicker_widened_max(mut self, max: TargetBound) -> Self {
        self.kicker_widened_max = Some(max);
        self
    }

    /// Construct a mandatory single-target slot (`min = 1`, `max = 1`).
    #[must_use]
    pub fn single(kind: SingleTargetKind, bind_to: BindingId) -> Self {
        Self::new(kind, TargetBound::Fixed(1), TargetBound::Fixed(1), bind_to)
    }

    /// Construct an optional up-to-`max` target slot (`min = 0`, `max = max`).
    #[must_use]
    pub fn up_to(kind: SingleTargetKind, max: u16, bind_to: BindingId) -> Self {
        Self::new(
            kind,
            TargetBound::Fixed(0),
            TargetBound::Fixed(max),
            bind_to,
        )
    }

    /// Add a cross-slot relational constraint referencing an earlier slot `j < i`.
    #[must_use]
    pub fn with_relation(mut self, relation: TargetSlotRelation) -> Self {
        self.relations.push(relation);
        self
    }

    /// Expand this slot once per matching seat in APNAP order.
    #[must_use]
    pub const fn with_per_player(mut self, players: AffectedPlayers) -> Self {
        self.per_player = Some(players);
        self
    }

    /// Filter seats expanded by [`Self::with_per_player`] using a per-seat [`ConditionExpr`]
    /// evaluated with [`BindingId::LOOP_PLAYER`] bound to the candidate seat.
    #[must_use]
    pub fn with_per_player_condition(mut self, cond: ConditionExpr) -> Self {
        self.per_player_condition = Some(Box::new(cond));
        self
    }
}

/// Single-slot target kind mirroring the non-empty, non-multi variants of [`BodyTarget`].
// `Copy` enum stored on the heap inside `BodyTarget::MultiTarget(Box<MultiTargetSpec>)`; boxing fields would break `Copy`.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SingleTargetKind {
    Object {
        zone: TargetZone,
        filter: ObjectFilter,
    },
    Player {
        opponents_only: bool,
    },
    /// Target a player restricted by [`PlayerTargetFilter`].
    PlayerFiltered(PlayerTargetFilter),
    AnyTarget(AnyTargetKind),
    Spell {
        filter: SpellFilter,
        include_abilities: bool,
    },
    StackEntry(StackTargetKind),
    SpellOrPermanent {
        spell: SpellFilter,
        permanent: ObjectFilter,
    },
    /// Target a permanent matching `permanent` or a player (or opponent when `opponents_only` is true).
    PermanentOrPlayer {
        permanent: ObjectFilter,
        opponents_only: bool,
    },
}

impl SingleTargetKind {
    pub const SINGLE_PERMANENT: Self = Self::Object {
        zone: TargetZone::Battlefield,
        filter: ObjectFilter::any(),
    };
    pub const SINGLE_CREATURE: Self = Self::Object {
        zone: TargetZone::Battlefield,
        filter: ObjectFilter::creature(),
    };
    pub const SINGLE_PLAYER: Self = Self::Player {
        opponents_only: false,
    };
    pub const SINGLE_OPPONENT: Self = Self::Player {
        opponents_only: true,
    };
    pub const SINGLE_ANY_TARGET: Self = Self::AnyTarget(AnyTargetKind::Any);

    /// Project this single-slot kind into its equivalent [`BodyTarget`].
    #[must_use]
    pub const fn as_body_target(self) -> BodyTarget {
        match self {
            Self::Object { zone, filter } => BodyTarget::Object { zone, filter },
            Self::Player { opponents_only } => BodyTarget::Player { opponents_only },
            Self::PlayerFiltered(filter) => BodyTarget::Player {
                opponents_only: matches!(
                    filter,
                    PlayerTargetFilter::OpponentsOnly | PlayerTargetFilter::OpponentWhoseTurnItIs
                ),
            },
            Self::AnyTarget(kind) => BodyTarget::AnyTarget(kind),
            Self::Spell {
                filter,
                include_abilities,
            } => BodyTarget::Spell {
                filter,
                include_abilities,
            },
            Self::StackEntry(kind) => BodyTarget::StackEntry(kind),
            Self::SpellOrPermanent { spell, permanent } => {
                BodyTarget::SpellOrPermanent { spell, permanent }
            }
            // PermanentOrPlayer lives on SingleTargetKind; project to AnyTarget for legacy BodyTarget callers.
            Self::PermanentOrPlayer { .. } => BodyTarget::AnyTarget(AnyTargetKind::Any),
        }
    }

    /// Convert a single-target [`BodyTarget`] into [`SingleTargetKind`], returning `None` for
    /// `BodyTarget::None` and `BodyTarget::MultiTarget`.
    #[must_use]
    pub const fn from_body_target(target: &BodyTarget) -> Option<Self> {
        match *target {
            BodyTarget::Object { zone, filter } => Some(Self::Object { zone, filter }),
            BodyTarget::Player { opponents_only } => Some(Self::Player { opponents_only }),
            BodyTarget::AnyTarget(kind) => Some(Self::AnyTarget(kind)),
            BodyTarget::Spell {
                filter,
                include_abilities,
            } => Some(Self::Spell {
                filter,
                include_abilities,
            }),
            BodyTarget::StackEntry(kind) => Some(Self::StackEntry(kind)),
            BodyTarget::SpellOrPermanent { spell, permanent } => {
                Some(Self::SpellOrPermanent { spell, permanent })
            }
            BodyTarget::None | BodyTarget::MultiTarget(_) => None,
        }
    }

    pub(crate) fn with_ability_source(self, source: crate::object_identity::ObjectId) -> Self {
        match self {
            Self::Object {
                zone: TargetZone::Battlefield,
                filter,
            } => Self::Object {
                zone: TargetZone::Battlefield,
                filter: filter.with_ability_source(source),
            },
            Self::SpellOrPermanent { spell, permanent } => Self::SpellOrPermanent {
                spell,
                permanent: permanent.with_ability_source(source),
            },
            Self::StackEntry(StackTargetKind::FilteredAbility {
                activated_only,
                triggered_only,
                controller,
                source_filter,
                single_target_only,
            }) => Self::StackEntry(StackTargetKind::FilteredAbility {
                activated_only,
                triggered_only,
                controller,
                source_filter: source_filter.map(|f| f.with_ability_source(source)),
                single_target_only,
            }),
            Self::StackEntry(StackTargetKind::LoyaltyAbility { source_filter }) => {
                Self::StackEntry(StackTargetKind::LoyaltyAbility {
                    source_filter: source_filter.map(|f| f.with_ability_source(source)),
                })
            }
            other => other,
        }
    }

    pub(crate) fn rewrite_creature_type(&mut self, from: CreatureTypeId, to: CreatureTypeId) {
        match self {
            Self::Object { filter, .. } => filter.rewrite_creature_type(from, to),
            Self::Spell { filter, .. } => filter.rewrite_creature_type(from, to),
            Self::SpellOrPermanent { spell, permanent } => {
                spell.rewrite_creature_type(from, to);
                permanent.rewrite_creature_type(from, to);
            }
            Self::StackEntry(
                StackTargetKind::FilteredAbility {
                    source_filter: Some(filter),
                    ..
                }
                | StackTargetKind::LoyaltyAbility {
                    source_filter: Some(filter),
                },
            ) => filter.rewrite_creature_type(from, to),
            _ => {}
        }
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::Object { filter, .. } => filter.validate_vocabulary(vocabulary),
            Self::Spell { filter, .. } => filter.object.validate_vocabulary(vocabulary),
            Self::SpellOrPermanent { spell, permanent } => {
                spell.object.validate_vocabulary(vocabulary)?;
                permanent.validate_vocabulary(vocabulary)
            }
            Self::StackEntry(
                StackTargetKind::FilteredAbility {
                    source_filter: Some(filter),
                    ..
                }
                | StackTargetKind::LoyaltyAbility {
                    source_filter: Some(filter),
                },
            ) => filter.validate_vocabulary(vocabulary),
            Self::PermanentOrPlayer { permanent, .. } => permanent.validate_vocabulary(vocabulary),
            Self::Player { .. }
            | Self::PlayerFiltered(_)
            | Self::AnyTarget(_)
            | Self::StackEntry(_) => Ok(()),
        }
    }
}

/// Cardinality bound for one [`TargetSlotSpec`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetBound {
    Fixed(u16),
    ChosenX,
    /// Un-set (`The Ultimate Nightmare of Wizards of the Coast® Customer Service`): `{Y}` variable target count.
    ChosenY,
    /// Un-set (`The Ultimate Nightmare of Wizards of the Coast® Customer Service`): `{Z}` variable target count.
    ChosenZ,
    KickerCount {
        base: u16,
    },
    Dynamic(Box<ValueExpr>),
    AnyNumber,
}

impl TargetBound {
    pub(crate) fn rewrite_creature_type(&mut self, from: CreatureTypeId, to: CreatureTypeId) {
        if let Self::Dynamic(expr) = self {
            expr.rewrite_creature_type(from, to);
        }
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        if let Self::Dynamic(expr) = self {
            expr.validate_vocabulary(vocabulary)
                .map_err(|_| DefinitionError::InvalidInstruction)?;
        }
        Ok(())
    }
}

/// Cross-slot targeting relation evaluated against an earlier slot `j < i`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetSlotRelation {
    DistinctFromSlot(u8),
    SameControllerAsSlot(u8),
    OwnedByPlayerSlot(u8),
    OwnedByControllerOfSlot(u8),
    DifferentControllerFromSlot(u8),
    SharesCardTypeWithSlot(u8),
    BlockedBySlotThisTurn(u8),
    /// Candidate permanent is controlled by a player to whom the object in `slot` dealt damage
    /// during the current combat phase (`combat_only` restricts to combat damage).
    ControlledByPlayerDamagedBySlotThisCombat {
        slot: u8,
        combat_only: bool,
    },
}

impl TargetSlotRelation {
    /// Index of the earlier slot referenced by this relation.
    #[must_use]
    pub const fn referenced_slot(self) -> u8 {
        match self {
            Self::DistinctFromSlot(j)
            | Self::SameControllerAsSlot(j)
            | Self::OwnedByPlayerSlot(j)
            | Self::OwnedByControllerOfSlot(j)
            | Self::DifferentControllerFromSlot(j)
            | Self::SharesCardTypeWithSlot(j)
            | Self::BlockedBySlotThisTurn(j)
            | Self::ControlledByPlayerDamagedBySlotThisCombat { slot: j, .. } => j,
        }
    }

    /// Rebase the referenced slot index by `offset` (used when composing multiple
    /// `BodyTarget::MultiTarget` modes into a single stack entry).
    #[must_use]
    pub fn checked_shift_slot(self, offset: u8) -> Option<Self> {
        let shifted = self.referenced_slot().checked_add(offset)?;
        Some(match self {
            Self::DistinctFromSlot(_) => Self::DistinctFromSlot(shifted),
            Self::SameControllerAsSlot(_) => Self::SameControllerAsSlot(shifted),
            Self::OwnedByPlayerSlot(_) => Self::OwnedByPlayerSlot(shifted),
            Self::OwnedByControllerOfSlot(_) => Self::OwnedByControllerOfSlot(shifted),
            Self::DifferentControllerFromSlot(_) => Self::DifferentControllerFromSlot(shifted),
            Self::SharesCardTypeWithSlot(_) => Self::SharesCardTypeWithSlot(shifted),
            Self::BlockedBySlotThisTurn(_) => Self::BlockedBySlotThisTurn(shifted),
            Self::ControlledByPlayerDamagedBySlotThisCombat { combat_only, .. } => {
                Self::ControlledByPlayerDamagedBySlotThisCombat {
                    slot: shifted,
                    combat_only,
                }
            }
        })
    }
}

pub(super) fn collect_instructions_bindings(
    instructions: &[Instruction],
    out: &mut BTreeSet<BindingId>,
) {
    for inst in instructions {
        collect_instruction_bindings(inst, out);
    }
}

fn collect_body_bindings(body: &ExecutableBody, out: &mut BTreeSet<BindingId>) {
    collect_instructions_bindings(&body.instructions, out);
    if let Some(modes) = &body.triggered_modes {
        if let Some(prefix) = &modes.prefix {
            collect_body_bindings(prefix, out);
        }
        if let Some(suffix) = &modes.suffix {
            collect_body_bindings(suffix, out);
        }
        for option in &modes.options {
            collect_body_bindings(option, out);
        }
    }
}

fn collect_instruction_bindings(inst: &Instruction, out: &mut BTreeSet<BindingId>) {
    match inst {
        Instruction::ScheduleDelayedEventTrigger { body, .. }
        | Instruction::ScheduleDelayedStepTrigger { body, .. }
        | Instruction::EmitReflexiveTrigger { body }
        | Instruction::FixedTargetClause(body) => collect_body_bindings(body, out),
        Instruction::RepeatLoop(spec) => {
            if let Some(count) = &spec.count {
                collect_value_expr_bindings(count, out);
            }
            if let Some(cond) = &spec.continue_if {
                collect_condition_bindings(cond, out);
            }
            if let Some(p) = &spec.optional_repeat_by {
                collect_player_selector_bindings(p, out);
            }
            collect_body_bindings(&spec.body, out);
        }
        Instruction::CreateTokens { creations } => {
            for creation in creations {
                collect_value_expr_bindings(&creation.amount, out);
            }
        }
        Instruction::ZoneOp(spec) => {
            collect_object_query_bindings(&spec.source, out);
            collect_zone_selection_bindings(&spec.selection, out);
            collect_zone_dest_bindings(&spec.destination, out);
            if let Some(p) = &spec.shuffle_library {
                collect_player_selector_bindings(p, out);
            }
            if let Some(p) = &spec.actor {
                collect_player_selector_bindings(p, out);
            }
        }
        Instruction::DrawCards(spec) => {
            collect_player_selector_bindings(&spec.players, out);
            if let Some(owner) = &spec.library_owner {
                collect_player_selector_bindings(owner, out);
            }
            collect_value_expr_bindings(&spec.amount, out);
        }
        Instruction::MutateObject(spec) => {
            collect_object_query_bindings(&spec.source, out);
            collect_zone_selection_bindings(&spec.selection, out);
            collect_object_mutation_bindings(&spec.op, out);
        }
        Instruction::AdjustLife(spec) => {
            collect_player_selector_bindings(&spec.players, out);
            match &spec.op {
                crate::toolbox::LifeOp::Gain(v)
                | crate::toolbox::LifeOp::Lose(v)
                | crate::toolbox::LifeOp::GainHalfUnits(v)
                | crate::toolbox::LifeOp::LoseHalfUnits(v)
                | crate::toolbox::LifeOp::Set(v)
                | crate::toolbox::LifeOp::Pay(v) => collect_value_expr_bindings(v, out),
                crate::toolbox::LifeOp::Drain {
                    amount, gain_to, ..
                } => {
                    collect_value_expr_bindings(amount, out);
                    collect_player_selector_bindings(gain_to, out);
                }
                crate::toolbox::LifeOp::ExchangeTotals { other } => {
                    collect_player_selector_bindings(other, out);
                }
                crate::toolbox::LifeOp::ExchangeWithStat { object, .. } => {
                    collect_object_query_bindings(object, out);
                }
                crate::toolbox::LifeOp::LoseHalf { .. } => {}
                crate::toolbox::LifeOp::RedistributeTotals { assignment } => {
                    out.insert(*assignment);
                }
            }
        }
        Instruction::DealDamage(spec) => {
            match &spec.source {
                DamageSourceQuery::Objects(q) => collect_object_query_bindings(q, out),
                DamageSourceQuery::EntrySource => {}
            }
            collect_damage_target_query_bindings(&spec.recipients, out);
            if let super::DamageAmountSpec::Expr(v)
            | super::DamageAmountSpec::HalfUnits(v)
            | super::DamageAmountSpec::PiUnits(v) = &spec.amount
            {
                collect_value_expr_bindings(v, out);
            }
        }
        Instruction::MutatePlayer(spec) => {
            collect_player_selector_bindings(&spec.players, out);
            collect_player_mutation_bindings(&spec.op, out);
        }
        Instruction::ApplyContinuous(spec) => {
            if let Some(q) = &spec.selector {
                collect_object_query_bindings(q, out);
            }
            if let Some(cond) = &spec.condition {
                collect_condition_bindings(cond, out);
            }
            if let Some(p) = &spec.as_emblem {
                collect_player_selector_bindings(p, out);
            }
            match &spec.payload {
                crate::toolbox::ContinuousPayload::DynamicBoost {
                    power, toughness, ..
                } => {
                    collect_value_expr_bindings(power, out);
                    collect_value_expr_bindings(toughness, out);
                }
                crate::toolbox::ContinuousPayload::SkipTurns { player, count } => {
                    collect_player_selector_bindings(player, out);
                    collect_value_expr_bindings(count, out);
                }
                crate::toolbox::ContinuousPayload::SkipStep { player, .. } => {
                    collect_player_selector_bindings(player, out);
                }
                crate::toolbox::ContinuousPayload::BecomeCopy { donor, .. } => {
                    collect_object_query_bindings(donor, out);
                }
                crate::toolbox::ContinuousPayload::ExchangeStat { other, .. } => {
                    collect_object_query_bindings(other, out);
                }
                crate::toolbox::ContinuousPayload::ExchangeTextBox { other: Some(other) } => {
                    collect_object_query_bindings(other, out);
                }
                crate::toolbox::ContinuousPayload::PlayPermission { player, .. } => {
                    collect_player_selector_bindings(player, out);
                }
                crate::toolbox::ContinuousPayload::ResolvedParts(parts) => {
                    for part in &parts.0 {
                        if let crate::characteristics::ResolvedPartSpec::MustBlockSubject(
                            super::MoveSubjectRef::Bound(slot),
                        ) = part
                        {
                            out.insert(*slot);
                        }
                    }
                }
                crate::toolbox::ContinuousPayload::TemporaryRule(rule) => {
                    collect_temporary_rule_bindings(rule, out);
                }
                _ => {}
            }
        }
        Instruction::PromptChoice(spec) => {
            collect_player_selector_bindings(&spec.chooser, out);
            match &spec.domain {
                PromptDomain::Objects {
                    query, min, max, ..
                } => {
                    collect_object_query_bindings(query, out);
                    collect_value_expr_bindings(min, out);
                    collect_value_expr_bindings(max, out);
                }
                PromptDomain::Players { selector, .. } => {
                    collect_player_selector_bindings(selector, out);
                }
                PromptDomain::CardName { filter, .. } => {
                    if let Some(value) = filter.as_ref().and_then(|f| f.mana_value.as_ref()) {
                        collect_value_expr_bindings(value, out);
                    }
                }
                PromptDomain::Number { min, max } => {
                    collect_value_expr_bindings(min, out);
                    collect_value_expr_bindings(max, out);
                }
                PromptDomain::Partition { query, .. } | PromptDomain::CounterKindOn { query } => {
                    collect_object_query_bindings(query, out);
                }
                PromptDomain::AttackedDefenders {
                    attacker_controller,
                } => {
                    collect_player_selector_bindings(attacker_controller, out);
                }
                PromptDomain::ManaPayment {
                    extra_generic,
                    from_object,
                    ..
                } => {
                    collect_value_expr_bindings(extra_generic, out);
                    if let Some(q) = from_object {
                        collect_object_query_bindings(q, out);
                    }
                }
                PromptDomain::SnowManaPayment { amount, .. } => {
                    collect_value_expr_bindings(amount, out);
                }
                PromptDomain::YesNo {
                    against: Some(selector),
                    ..
                } => {
                    collect_player_selector_bindings(selector, out);
                }
                _ => {}
            }
            for branch in &spec.option_branches {
                collect_body_bindings(branch, out);
            }
        }
        Instruction::BranchCondition { condition, .. } => {
            collect_condition_bindings(condition, out);
        }
        Instruction::ForEach { query, body, .. } => {
            collect_object_query_bindings(query, out);
            collect_body_bindings(body, out);
        }
        Instruction::ForEachPlayerQuery { selector, body, .. } => {
            collect_player_selector_bindings(selector, out);
            collect_body_bindings(body, out);
        }
        Instruction::SetObjectTag { query, .. } => {
            collect_object_query_bindings(query, out);
        }
        Instruction::UpdateStateTrack { key, op } => {
            match key.scope.unwrap_inner() {
                crate::toolbox::StateTrackScope::Player(p) => {
                    collect_player_selector_bindings(p, out);
                }
                crate::toolbox::StateTrackScope::Object(q) => {
                    collect_object_query_bindings(q, out);
                }
                crate::toolbox::StateTrackScope::Global
                | crate::toolbox::StateTrackScope::ResolvingInstance { .. } => {}
            }
            match op {
                crate::toolbox::StateTrackOp::SetInt(v)
                | crate::toolbox::StateTrackOp::AddInt(v) => {
                    collect_value_expr_bindings(v, out);
                }
                crate::toolbox::StateTrackOp::SetSeat(p) => {
                    collect_player_selector_bindings(p, out);
                }
                crate::toolbox::StateTrackOp::SetObjects(q) => {
                    collect_object_query_bindings(q, out);
                }
                _ => {}
            }
        }
        Instruction::StackOp(spec) => {
            if let StackTargetSelector::Bound(id) = spec.target {
                out.insert(id);
            }
            match &spec.op {
                StackOpKind::Copy {
                    count,
                    copy_controller,
                    ..
                } => {
                    collect_value_expr_bindings(count, out);
                    if let Some(p) = copy_controller {
                        collect_player_selector_bindings(p, out);
                    }
                }
                StackOpKind::CopyForEachOther {
                    filter,
                    copy_controller,
                    ..
                } => {
                    collect_object_filter_bindings(filter, out);
                    if let Some(p) = copy_controller {
                        collect_player_selector_bindings(p, out);
                    }
                }
                StackOpKind::Discover { player, value } => {
                    collect_player_selector_bindings(player, out);
                    collect_value_expr_bindings(value, out);
                }
                StackOpKind::ImmediateCast(imm) => {
                    collect_object_query_bindings(&imm.query, out);
                    collect_player_selector_bindings(&imm.caster, out);
                }
                _ => {}
            }
        }
        Instruction::SearchLibrary { filter } => {
            if let super::SearchCount::UpToExpr(v) | super::SearchCount::ExactExpr(v) =
                &filter.count
            {
                collect_value_expr_bindings(v, out);
            }
            let mut visit_matcher = |matcher: &super::SearchCardMatcher| match matcher {
                super::SearchCardMatcher::Filtered(f) => collect_object_filter_bindings(f, out),
                super::SearchCardMatcher::SameNameAs { extra: Some(f), .. } => {
                    collect_object_filter_bindings(f, out);
                }
                _ => {}
            };
            visit_matcher(&filter.matcher);
            for slot in &filter.conjunctive_slots {
                visit_matcher(slot);
            }
        }
        Instruction::BindEnv { binding, .. } => {
            out.insert(*binding);
        }
        Instruction::Jump { .. }
        | Instruction::OptionalSequence { .. }
        | Instruction::SideDeckOp(_) => {}
    }
}

fn collect_damage_target_query_bindings(
    recipients: &DamageTargetQuery,
    out: &mut BTreeSet<BindingId>,
) {
    match recipients {
        DamageTargetQuery::BoundTargets(id) => {
            out.insert(*id);
        }
        DamageTargetQuery::Objects(q) => collect_object_query_bindings(q, out),
        DamageTargetQuery::Players(p) => collect_player_selector_bindings(p, out),
        DamageTargetQuery::Both { objects, players } => {
            collect_object_query_bindings(objects, out);
            collect_player_selector_bindings(players, out);
        }
        DamageTargetQuery::Fight { first, second } => {
            collect_object_query_bindings(first, out);
            collect_object_query_bindings(second, out);
        }
        DamageTargetQuery::Divided { total, .. } => {
            collect_value_expr_bindings(total, out);
        }
        DamageTargetQuery::ExcessToController {
            inner,
            excess_rider,
            ..
        } => {
            collect_damage_target_query_bindings(inner, out);
            if let Some(rider) = excess_rider {
                collect_body_bindings(rider, out);
            }
        }
        _ => {}
    }
}

fn collect_object_clause_bindings(clause: &super::ObjectClause, out: &mut BTreeSet<BindingId>) {
    if let Some(id) = clause.bound_color_filter {
        out.insert(id);
    }
    if let Some(rel) = clause.bound_relation {
        out.insert(rel.binding);
    }
    if let Some(slot) = clause
        .name_rule
        .and_then(super::NameRuleFilter::letter_binding)
    {
        out.insert(slot);
    }
}

fn collect_object_filter_bindings(filter: &super::ObjectFilter, out: &mut BTreeSet<BindingId>) {
    match filter {
        super::ObjectFilter::Clause(c) => collect_object_clause_bindings(c, out),
        super::ObjectFilter::Either(a, b) => {
            collect_object_clause_bindings(a, out);
            collect_object_clause_bindings(b, out);
        }
        super::ObjectFilter::AnyOf { clauses, len } => {
            for clause in clauses.iter().take(usize::from(*len)) {
                collect_object_clause_bindings(clause, out);
            }
        }
    }
}

fn collect_object_query_bindings(query: &ObjectQuery, out: &mut BTreeSet<BindingId>) {
    match query {
        ObjectQuery::Bound(id) => {
            out.insert(*id);
        }
        ObjectQuery::BoundFiltered { binding, filter } => {
            out.insert(*binding);
            collect_object_filter_bindings(filter, out);
        }
        ObjectQuery::ZoneScan {
            zone,
            filter,
            slice,
        } => {
            collect_query_zone_bindings(zone, out);
            collect_object_filter_bindings(filter, out);
            match slice {
                QuerySlice::Top(v)
                | QuerySlice::Bottom(v)
                | QuerySlice::AllButBottom(v)
                | QuerySlice::UntilTotalManaValue(v) => collect_value_expr_bindings(v, out),
                QuerySlice::UntilMatch {
                    filter,
                    count,
                    max_cards,
                    ..
                } => {
                    collect_object_filter_bindings(filter, out);
                    collect_value_expr_bindings(count, out);
                    if let Some(max_expr) = max_cards {
                        collect_value_expr_bindings(max_expr, out);
                    }
                }
                QuerySlice::All => {}
            }
        }
        ObjectQuery::Filtered { source, filter } => {
            collect_object_query_bindings(source, out);
            collect_object_filter_bindings(filter, out);
        }
        ObjectQuery::Take { source, count, .. } => {
            collect_object_query_bindings(source, out);
            collect_value_expr_bindings(count, out);
        }
        ObjectQuery::Union(qs) => {
            for q in qs {
                collect_object_query_bindings(q, out);
            }
        }
        ObjectQuery::Difference(a, b) | ObjectQuery::Intersect(a, b) => {
            collect_object_query_bindings(a, out);
            collect_object_query_bindings(b, out);
        }
        ObjectQuery::NameExtremum { source, among, .. } => {
            collect_object_query_bindings(source, out);
            if let Some(a) = among {
                collect_object_query_bindings(a, out);
            }
        }
        ObjectQuery::StateTrackObjects { key, .. } => match key.scope.unwrap_inner() {
            crate::toolbox::StateTrackScope::Global
            | crate::toolbox::StateTrackScope::ResolvingInstance { .. } => {}
            crate::toolbox::StateTrackScope::Player(p) => collect_player_selector_bindings(p, out),
            crate::toolbox::StateTrackScope::Object(q) => collect_object_query_bindings(q, out),
        },
        _ => {}
    }
}

fn collect_query_zone_bindings(zone: &QueryZone, out: &mut BTreeSet<BindingId>) {
    match zone {
        QueryZone::BattlefieldControlledBy(p)
        | QueryZone::Hand(p)
        | QueryZone::Library(p)
        | QueryZone::Graveyard(p)
        | QueryZone::ExileOwnedBy(p)
        | QueryZone::OutsideTheGame(p) => collect_player_selector_bindings(p, out),
        QueryZone::Battlefield
        | QueryZone::Exile
        | QueryZone::Stack
        | QueryZone::Command
        | QueryZone::Ante
        | QueryZone::HandContainingSource
        | QueryZone::AllZones => {}
    }
}

fn collect_player_selector_bindings(sel: &PlayerSelector, out: &mut BTreeSet<BindingId>) {
    match sel {
        PlayerSelector::Bound(id) => {
            out.insert(*id);
        }
        PlayerSelector::OwnersOf(q)
        | PlayerSelector::ControllersOf(q)
        | PlayerSelector::ExilersOf(q) => {
            collect_object_query_bindings(q, out);
        }
        PlayerSelector::Filtered { base, condition } => {
            collect_player_selector_bindings(base, out);
            collect_condition_bindings(condition, out);
        }
        PlayerSelector::StatExtremum { base, stat, .. } => {
            collect_player_selector_bindings(base, out);
            match stat {
                crate::toolbox::PlayerExtremumStat::ControlledObjects(filter) => {
                    collect_object_filter_bindings(filter, out);
                }
                crate::toolbox::PlayerExtremumStat::BoundSnapshotsMaxManaValue(slot) => {
                    out.insert(*slot);
                }
                _ => {}
            }
        }
        PlayerSelector::DealtCombatDamageByNameThisGame { base, .. }
        | PlayerSelector::WithDesignation { base, .. }
        | PlayerSelector::SeatingNeighbor { base, .. }
        | PlayerSelector::TeamMembersOf { base, .. } => {
            collect_player_selector_bindings(base, out);
        }
        PlayerSelector::AttackedByController
        | PlayerSelector::SubgameWinners
        | PlayerSelector::SubgameNonWinners
        | PlayerSelector::VotersFor(_)
        | PlayerSelector::TeamMembers { .. }
        | PlayerSelector::TabletopUnGamePlayers => {}
        PlayerSelector::LastDamageSourceController {
            source_filter,
            recipient,
            ..
        } => {
            collect_object_filter_bindings(source_filter, out);
            collect_player_selector_bindings(recipient, out);
        }
        PlayerSelector::LastBlockedByAttackerController {
            attackers,
            blockers,
        } => {
            collect_object_query_bindings(attackers, out);
            collect_object_query_bindings(blockers, out);
        }
        PlayerSelector::WithoutBound { base, exclude } => {
            collect_player_selector_bindings(base, out);
            out.insert(*exclude);
        }
        PlayerSelector::Union(sels) => {
            for sel in sels {
                collect_player_selector_bindings(sel, out);
            }
        }
        PlayerSelector::Group(crate::program::AffectedPlayers::BoundSlot(id)) => {
            out.insert(*id);
        }
        PlayerSelector::Resolving(_)
        | PlayerSelector::Fixed(_)
        | PlayerSelector::Group(_)
        | PlayerSelector::EachOtherOpponent
        | PlayerSelector::EachDefendingPlayer => {}
    }
}

fn collect_zone_selection_bindings(sel: &ZoneSelection, out: &mut BTreeSet<BindingId>) {
    match sel {
        ZoneSelection::Prompt {
            chooser, min, max, ..
        } => {
            collect_player_selector_bindings(chooser, out);
            collect_value_expr_bindings(min, out);
            collect_value_expr_bindings(max, out);
        }
        ZoneSelection::Random { count, chooser } => {
            collect_value_expr_bindings(count, out);
            collect_player_selector_bindings(chooser, out);
        }
        ZoneSelection::All => {}
    }
}

fn collect_zone_dest_bindings(dest: &ZoneDest, out: &mut BTreeSet<BindingId>) {
    match dest {
        ZoneDest::Battlefield {
            controller: ZoneController::Player(p),
            ..
        } => {
            collect_player_selector_bindings(p, out);
        }
        ZoneDest::Exile {
            viewer: Some(p), ..
        } => collect_player_selector_bindings(p, out),
        _ => {}
    }
}

fn collect_object_mutation_bindings(
    op: &crate::toolbox::ObjectMutation,
    out: &mut BTreeSet<BindingId>,
) {
    use crate::toolbox::{AttachOp, ControlOp, CounterOp, ObjectMutation};
    match op {
        ObjectMutation::Counters(CounterOp::Add { amount, .. })
        | ObjectMutation::Counters(CounterOp::Remove { amount, .. }) => {
            collect_value_expr_bindings(amount, out);
        }
        ObjectMutation::Counters(CounterOp::AddBoundKind {
            kind_binding,
            amount,
        }) => {
            out.insert(*kind_binding);
            collect_value_expr_bindings(amount, out);
        }
        ObjectMutation::Counters(CounterOp::Move { to, amount, .. }) => {
            collect_object_query_bindings(to, out);
            if let Some(v) = amount {
                collect_value_expr_bindings(v, out);
            }
        }
        ObjectMutation::Attach(AttachOp::ToObject { host, .. }) => {
            collect_object_query_bindings(host, out);
        }
        ObjectMutation::Attach(AttachOp::ToPlayer { player }) => {
            collect_player_selector_bindings(player, out);
        }
        ObjectMutation::Control(ControlOp::Gain { controller, .. }) => {
            collect_player_selector_bindings(controller, out);
        }
        ObjectMutation::Combat(crate::toolbox::ObjectCombatOp::ChangeAttackDefender(defender)) => {
            collect_player_selector_bindings(defender, out);
        }
        ObjectMutation::Combat(crate::toolbox::ObjectCombatOp::PutBlockingTarget(attacker)) => {
            collect_object_query_bindings(attacker, out);
        }
        ObjectMutation::Combat(crate::toolbox::ObjectCombatOp::SwapBlockersBetweenAttackers {
            attackers,
        }) => {
            collect_object_query_bindings(attackers, out);
        }
        ObjectMutation::Control(
            ControlOp::Exchange { other } | ControlOp::ExchangeOwnership { other },
        ) => {
            collect_object_query_bindings(other, out);
        }
        ObjectMutation::Control(ControlOp::ChangeOwnership { new_owner }) => {
            collect_player_selector_bindings(new_owner, out);
        }
        ObjectMutation::TokenAttach(crate::toolbox::TokenAttachOp::CreateCopy(spec)) => {
            collect_value_expr_bindings(&spec.count, out);
        }
        _ => {}
    }
}

fn collect_player_mutation_bindings(
    op: &crate::toolbox::PlayerMutation,
    out: &mut BTreeSet<BindingId>,
) {
    use crate::toolbox::PlayerMutation;
    match op {
        PlayerMutation::Counter { amount, .. } => {
            collect_value_expr_bindings(amount, out);
        }
        PlayerMutation::BindResolutionX(v) => {
            collect_value_expr_bindings(v, out);
        }
        PlayerMutation::LibraryTop(crate::toolbox::LibraryTopAction::Scry(v))
        | PlayerMutation::LibraryTop(crate::toolbox::LibraryTopAction::Surveil(v)) => {
            collect_value_expr_bindings(v, out);
        }
        PlayerMutation::KeywordAction(crate::toolbox::PlayerKeywordAction::Amass {
            amount,
            ..
        })
        | PlayerMutation::KeywordAction(crate::toolbox::PlayerKeywordAction::Blight { amount })
        | PlayerMutation::KeywordAction(crate::toolbox::PlayerKeywordAction::CollectEvidence {
            minimum: amount,
        })
        | PlayerMutation::KeywordAction(crate::toolbox::PlayerKeywordAction::Incubate {
            count: amount,
        }) => {
            collect_value_expr_bindings(amount, out);
        }
        PlayerMutation::CommitSubgameOutcome {
            winners_binding, ..
        } => {
            out.insert(*winners_binding);
        }
        PlayerMutation::CommitPhysicalFlip {
            turned_over_binding,
            touched_binding,
        } => {
            out.insert(*turned_over_binding);
            if let Some(tb) = touched_binding {
                out.insert(*tb);
            }
        }
        _ => {}
    }
}

fn collect_condition_bindings(cond: &ConditionExpr, out: &mut BTreeSet<BindingId>) {
    match cond {
        ConditionExpr::BoundBool(id) => {
            out.insert(*id);
        }
        ConditionExpr::Compare { left, right, .. } => {
            collect_value_expr_bindings(left, out);
            collect_value_expr_bindings(right, out);
        }
        ConditionExpr::ObjectHasBoundCounterKind {
            query,
            kind_binding,
        } => {
            collect_object_query_bindings(query, out);
            out.insert(*kind_binding);
        }
        ConditionExpr::NonEmpty(q)
        | ConditionExpr::AllMatch { query: q, .. }
        | ConditionExpr::AnyMatch { query: q, .. }
        | ConditionExpr::HasTag { query: q, .. } => collect_object_query_bindings(q, out),
        ConditionExpr::And(cs) | ConditionExpr::Or(cs) => {
            for c in cs {
                collect_condition_bindings(c, out);
            }
        }
        ConditionExpr::Not(c) => collect_condition_bindings(c, out),
        ConditionExpr::Resolution(rc) => {
            collect_value_expr_bindings(&rc.left, out);
            collect_value_expr_bindings(&rc.right, out);
        }
        ConditionExpr::Always(_)
        | ConditionExpr::TargetIsPlayer
        | ConditionExpr::RoomDoorUnlocked(_)
        | ConditionExpr::ClassLevel { .. }
        | ConditionExpr::SelectorCount { .. }
        | ConditionExpr::AttachedHostMatches(_)
        | ConditionExpr::PreviousTurnCasts(_)
        | ConditionExpr::TriggeringAbilityNotMana
        | ConditionExpr::ControlsMeldPair
        | ConditionExpr::ControlsSameNameCount { .. }
        | ConditionExpr::AnyOpponentLostLifeAtLeast(_)
        | ConditionExpr::TurnDamageSources { .. } => {}
        ConditionExpr::EachCouldExchangeBlockers { subject, .. }
        | ConditionExpr::SpellWouldDestroy { subject, .. }
        | ConditionExpr::AllShareCardType { subject }
        | ConditionExpr::AnyObjectHasActivatedAbility { query: subject, .. } => {
            collect_object_query_bindings(subject, out);
        }
        ConditionExpr::PlayerCount { selector, .. } => {
            collect_player_selector_bindings(selector, out);
        }
    }
}

fn collect_value_expr_bindings(expr: &ValueExpr, out: &mut BTreeSet<BindingId>) {
    match expr {
        ValueExpr::BoundInt(id)
        | ValueExpr::BoundCount { binding: id, .. }
        | ValueExpr::BoundStat { binding: id, .. } => {
            out.insert(*id);
        }
        ValueExpr::Count { zone, .. }
        | ValueExpr::OpponentMaxCount { zone, .. }
        | ValueExpr::OpponentMinCount { zone, .. }
        | ValueExpr::AnyPlayerMaxCount { zone, .. }
        | ValueExpr::ZoneAggregate { zone, .. } => {
            if let ValueZone::Bound(id) = zone {
                out.insert(*id);
            }
        }
        ValueExpr::ObjectStat {
            subject: ValueObjectRef::BoundObject(id),
            ..
        } => {
            out.insert(*id);
        }
        ValueExpr::QueryCount(q) | ValueExpr::QueryAggregate { query: q, .. } => {
            collect_object_query_bindings(q, out);
        }
        ValueExpr::StateTrackInt(key) => match key.scope.unwrap_inner() {
            crate::toolbox::StateTrackScope::Player(p) => {
                collect_player_selector_bindings(p, out);
            }
            crate::toolbox::StateTrackScope::Object(q) => {
                collect_object_query_bindings(q, out);
            }
            crate::toolbox::StateTrackScope::Global
            | crate::toolbox::StateTrackScope::ResolvingInstance { .. } => {}
        },
        ValueExpr::LastCountersPlaced { .. } => {}
        ValueExpr::ChoiceHistoryCount {
            chooser: Some(p), ..
        } => collect_player_selector_bindings(p, out),
        ValueExpr::TurnEvent(_) => {}
        ValueExpr::Add(a, b) | ValueExpr::Sub(a, b) | ValueExpr::Mul(a, b) => {
            collect_value_expr_bindings(a, out);
            collect_value_expr_bindings(b, out);
        }
        ValueExpr::Scale { expr: inner, .. } | ValueExpr::UnaryMath { expr: inner, .. } => {
            collect_value_expr_bindings(inner, out);
        }
        ValueExpr::Conditional {
            left,
            right,
            then_value,
            else_value,
            ..
        } => {
            collect_value_expr_bindings(left, out);
            collect_value_expr_bindings(right, out);
            collect_value_expr_bindings(then_value, out);
            collect_value_expr_bindings(else_value, out);
        }
        _ => {}
    }
}

fn collect_affected_players_bindings(
    players: &super::AffectedPlayers,
    out: &mut BTreeSet<BindingId>,
) {
    if let super::AffectedPlayers::BoundSlot(id) = players {
        out.insert(*id);
    }
}

fn collect_damage_recipient_bindings(
    recipient: &crate::characteristics::StaticDamageRecipient,
    out: &mut BTreeSet<BindingId>,
) {
    match recipient {
        crate::characteristics::StaticDamageRecipient::BoundTarget(id) => {
            out.insert(*id);
        }
        crate::characteristics::StaticDamageRecipient::MatchingPermanent(f)
        | crate::characteristics::StaticDamageRecipient::MatchingPermanentOrPlayer {
            permanent: f,
            ..
        } => {
            collect_object_filter_bindings(f, out);
        }
        _ => {}
    }
}

fn collect_temporary_rule_bindings(rule: &super::TemporaryRuleKind, out: &mut BTreeSet<BindingId>) {
    use super::TemporaryRuleKind;
    match rule {
        TemporaryRuleKind::PlayerCantGainLife { players }
        | TemporaryRuleKind::TemporaryPlayerRestriction { players, .. }
        | TemporaryRuleKind::CantActivateAbilities { players, .. }
        | TemporaryRuleKind::PayCostAnyTimeAsInstant { players, .. }
        | TemporaryRuleKind::PlayerGrantKeyword { players, .. }
        | TemporaryRuleKind::CastMaxMoreSpellsThisTurn { players, .. } => {
            collect_affected_players_bindings(players, out);
        }
        TemporaryRuleKind::IgnoreShroudForPlayer { player, .. } => {
            collect_affected_players_bindings(&super::AffectedPlayers::One(*player), out);
        }
        TemporaryRuleKind::MaxSpeedCap(_) => {}
        TemporaryRuleKind::CantCastSpells {
            players, filter, ..
        }
        | TemporaryRuleKind::CantPlayLands { players, filter } => {
            collect_affected_players_bindings(players, out);
            if let Some(f) = filter {
                collect_object_filter_bindings(f, out);
            }
        }
        TemporaryRuleKind::SpellCostModifier {
            players,
            filter,
            amount,
            ..
        } => {
            collect_affected_players_bindings(players, out);
            collect_object_filter_bindings(filter, out);
            collect_value_expr_bindings(amount, out);
        }
        TemporaryRuleKind::ExileReplacement {
            players, filter, ..
        } => {
            collect_affected_players_bindings(players, out);
            if let Some(f) = filter {
                collect_object_filter_bindings(f, out);
            }
        }
        TemporaryRuleKind::PreventDamageShield {
            amount,
            source,
            recipient,
            followup,
            ..
        } => {
            if let Some(v) = amount {
                collect_value_expr_bindings(v, out);
            }
            if let Some(f) = source {
                collect_object_filter_bindings(f, out);
            }
            collect_damage_recipient_bindings(recipient, out);
            if let Some(crate::characteristics::DamagePreventFollowup::InlineBody(body)) =
                followup.as_deref()
            {
                collect_instructions_bindings(&body.instructions, out);
            }
        }
        TemporaryRuleKind::RedirectNextDamage {
            amount,
            source,
            from,
            to,
            ..
        } => {
            if let Some(v) = amount {
                collect_value_expr_bindings(v, out);
            }
            if let Some(f) = source {
                collect_object_filter_bindings(f, out);
            }
            collect_damage_recipient_bindings(from, out);
            if let crate::characteristics::DamageRedirectTarget::BoundTarget(id) = to {
                out.insert(*id);
            }
        }
        TemporaryRuleKind::TemporaryStatic {
            condition,
            players,
            ability,
            ..
        } => {
            if let Some(c) = condition {
                collect_condition_bindings(c, out);
            }
            if let Some(p) = players {
                collect_affected_players_bindings(p, out);
            }
            if let crate::characteristics::StaticContinuousAbility::EventReplacement {
                event: crate::characteristics::ReplaceableEvent::RollDice { player, .. },
                ..
            } = ability.as_ref()
            {
                collect_affected_players_bindings(player, out);
            }
            if let crate::characteristics::StaticContinuousAbility::DamageRule {
                rule:
                    crate::characteristics::StaticDamageRule::ModifyDamage {
                        source, recipient, ..
                    }
                    | crate::characteristics::StaticDamageRule::ConditionalModifyDamage {
                        source,
                        recipient,
                        ..
                    },
                ..
            } = ability.as_ref()
            {
                if let Some(f) = source {
                    collect_object_filter_bindings(f, out);
                }
                collect_damage_recipient_bindings(recipient, out);
            }
        }
        TemporaryRuleKind::PreventHalfDamageShield {
            half_amount,
            recipient,
            ..
        } => {
            collect_value_expr_bindings(half_amount, out);
            collect_damage_recipient_bindings(recipient, out);
        }
        _ => {}
    }
}
