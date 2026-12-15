//! Universal composable `StackOp` primitive.
//!
//! Unifies counterspells (to graveyard, exile, library top/bottom, ward source,
//! triggering stack object, or all matching stack objects), stack object copies
//! (interactive target reselection or batch copy), target retargeting, and
//! gaining control of spells on the stack into one orthogonal primitive.

use crate::{
    mana::ManaCost,
    object_identity::ObjectId,
    program::{
        CastCopyKeyword, DefinitionError, EndStepCast, SpellFilter, StackCopyTarget, ValueExpr,
    },
    toolbox::{BindingId, ObjectQuery, PlayerSelector},
};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;

/// Selects which stack object(s) a [`StackOpSpec`] operates on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StackTargetSelector {
    /// The stack target announced for the resolving spell or ability.
    Targeted,
    /// The stack object that caused this triggered ability to trigger.
    Triggering,
    /// Every stack object matching the filter (spells and/or abilities).
    Matching {
        filter: Option<Box<SpellFilter>>,
        include_spells: bool,
        include_abilities: bool,
        opponents_only: bool,
        controlled_only: bool,
    },
    /// Legacy/general copy selector (`TargetSpell`, `TriggeringSpell`, `ResolvingSpell`, etc.).
    CopyTarget(StackCopyTarget),
    /// Resolving source or self-driven keyword cast/copy action (cascade, discover, madness, encore, etc.).
    Source,
    /// Stack entry(s) bound in an [`ExecEnv`](crate::toolbox::ExecEnv) slot (e.g. from `BodyTarget::MultiTarget`).
    Bound(BindingId),
}

impl StackTargetSelector {
    #[must_use]
    pub fn uses_target(&self) -> bool {
        match self {
            Self::Targeted => true,
            Self::Triggering | Self::Matching { .. } | Self::Source | Self::Bound(_) => false,
            Self::CopyTarget(target) => matches!(
                target,
                StackCopyTarget::TargetSpell
                    | StackCopyTarget::TargetAbility
                    | StackCopyTarget::TargetSpellOrAbility
            ),
        }
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        if let Self::Matching {
            filter: Some(spell_filter),
            ..
        } = self
        {
            spell_filter.object.validate_vocabulary(vocabulary)?;
        }
        Ok(())
    }
}

/// Destination for countered card spells (CR 701.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CounterDestination {
    Graveyard,
    Exile,
    Hand,
    Library {
        top: bool,
    },
    /// Countered spell goes onto the battlefield under the countering spell/ability's controller (e.g. Desertion).
    BattlefieldUnderController,
}

/// CR 608.2g immediate cast/play specification executed during resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImmediateCastSpec {
    pub query: ObjectQuery,
    pub caster: PlayerSelector,
    pub optional: bool,
    pub without_paying_mana_cost: bool,
    pub allow_lands: bool,
    pub extra_mana_cost: Option<ManaCost>,
    pub cost_reduction: Option<ManaCost>,
    pub copy_card: bool,
    pub pay_life_equal_to_mv: bool,
    /// When true, pay the card's suspend cost instead of its mana cost (CR 118.9 / The Face of Boe).
    pub pay_suspend_cost: bool,
    pub exile_if_would_go_to_graveyard: bool,
    /// Optional binding updated with `ExecValue::Bool(true/false)` indicating whether a card was cast/played.
    pub bind_succeeded: Option<crate::toolbox::BindingId>,
    /// When true, while paying the mana cost of the spell being cast, the caster may activate mana
    /// abilities only from lands they control (and only for mana spent to play that card, e.g. Word of Command).
    pub land_mana_abilities_only: bool,
    /// Optional binding updated with `ExecValue::Bool(true)` iff a card was cast as a spell
    /// (and `false` if played as a land or not played).
    pub bind_cast_as_spell: Option<crate::toolbox::BindingId>,
    /// When true, cast the card face down as a 2/2 colorless creature spell (CR 708.2).
    pub face_down_creature: bool,
    /// Bonus maximum number of modes the caster may choose if casting a modal spell this way
    /// (e.g. `Your Wish Is My Command`).
    pub bonus_max_modes: u8,
    /// When true, the caster may choose and cast any number of eligible cards from `query`
    /// (CR 608.2g, e.g. `Etali, Primal Storm`: "you may cast any number of spells from among those cards").
    pub allow_multiple: bool,
    /// CR 601.3e / 709.3a: Optional required mana value that the chosen spell face must equal
    /// on the stack (e.g. Powerbalance checking individual split halves rather than off-stack sum).
    pub required_mana_value: Option<Box<ValueExpr>>,
}

impl ImmediateCastSpec {
    #[must_use]
    pub fn new(
        query: ObjectQuery,
        caster: PlayerSelector,
        optional: bool,
        without_paying_mana_cost: bool,
        allow_lands: bool,
    ) -> Self {
        Self {
            query,
            caster,
            optional,
            without_paying_mana_cost,
            allow_lands,
            extra_mana_cost: None,
            cost_reduction: None,
            copy_card: false,
            pay_life_equal_to_mv: false,
            pay_suspend_cost: false,
            exile_if_would_go_to_graveyard: false,
            bind_succeeded: None,
            land_mana_abilities_only: false,
            bind_cast_as_spell: None,
            face_down_creature: false,
            bonus_max_modes: 0,
            allow_multiple: false,
            required_mana_value: None,
        }
    }

    #[must_use]
    pub fn uses_target(&self) -> bool {
        self.query.uses_target()
            || self.caster.uses_target()
            || self
                .required_mana_value
                .as_ref()
                .is_some_and(|e| e.uses_target())
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        self.query.validate_vocabulary(vocabulary)?;
        self.caster.validate_vocabulary(vocabulary)?;
        if let Some(expr) = &self.required_mana_value {
            expr.validate_vocabulary(vocabulary)?;
        }
        Ok(())
    }
}

/// Specification for [`StackOpKind::CreateNamedCardCopy`]: create a copy of a card defined by
/// name (CR 707.13, e.g. Garth One-Eye) from a prior `PromptDomain::Options` binding and
/// optionally cast the copy immediately during resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedCardCopySpec {
    /// Binding holding the chosen option index from a preceding `PromptDomain::Options`.
    pub choice_binding: crate::toolbox::BindingId,
    /// Card names aligned with the option indices.
    pub labels: Vec<String>,
    /// Self-contained card `Program` templates keyed by card name.
    pub templates: Vec<(String, crate::program::Program)>,
    /// Player who creates and may cast the copy.
    pub caster: PlayerSelector,
    /// Whether casting the copy is optional ("You may cast the copy").
    pub optional: bool,
    /// Whether the copy is cast without paying its mana cost.
    pub without_paying_mana_cost: bool,
}

impl NamedCardCopySpec {
    #[must_use]
    pub fn uses_target(&self) -> bool {
        self.caster.uses_target()
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        self.caster.validate_vocabulary(vocabulary)
    }
}

/// Orthogonal stack manipulation operation executed by [`StackOpSpec`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StackOpKind {
    /// Counter selected stack object(s), moving countered card spells to `destination`.
    /// When `ward_source` is true, counters the triggering spell/ability unless ward was paid.
    Counter {
        destination: CounterDestination,
        ward_source: bool,
    },
    /// Copy selected stack object(s) `count` times.
    /// When `interactive_retarget` is true, prompts for new targets via `CopyResolution`.
    /// When `copy_controller` is `Some`, each resolved seat creates and controls `count` copies;
    /// when `None`, the resolving entry's controller creates and controls the copies.
    Copy {
        count: ValueExpr,
        may_choose_new_targets: bool,
        interactive_retarget: bool,
        ability_mode: bool,
        copy_controller: Option<PlayerSelector>,
        exceptions: Option<Box<crate::program::CopyExceptions>>,
        forced_target: Option<Box<crate::toolbox::ObjectQuery>>,
        forced_target_player: Option<PlayerSelector>,
    },
    /// Copy the selected stack object for each other legal target matching `filter`
    /// (and optionally each other player, stack spell, and/or non-battlefield card).
    /// Each copy targets a different one of those objects/players (Zada, Radiate, Precursor Golem,
    /// Glimmervoid Basin).
    CopyForEachOther {
        filter: Box<crate::program::ObjectFilter>,
        include_players: bool,
        include_stack_entries: bool,
        include_non_battlefield_cards: bool,
        copy_controller: Option<PlayerSelector>,
    },
    /// Change targets of a targeted stack object.
    /// When `single_target_only` is true, only applies if the stack object has a single target.
    /// When `new_target` is `Some(query)`:
    /// - A concrete selector (`Source`, `AttachedHost`, etc.) deterministically retargets to that object if legal.
    /// - A `ZoneScan` selector constrains interactive retargeting to legal objects matching that filter.
    Retarget {
        single_target_only: bool,
        new_target: Option<Box<crate::toolbox::ObjectQuery>>,
        /// Optional fixed player target (deterministically retargets to the resolved player if legal).
        new_target_player: Option<Box<crate::toolbox::PlayerSelector>>,
        new_target_player_only: bool,
        /// Optional player who chooses the new targets (defaults to resolving entry controller,
        /// or bound stack entry controller for `StackTargetSelector::Bound`).
        chooser: Option<crate::program::ResolvingPlayer>,
        /// When set, changing targets via this instruction does not trigger abilities of
        /// permanents with this card name (CR 603.2, e.g. Psychic Battle).
        suppress_trigger_source_name: Option<String>,
    },
    /// Reselect targets at random for the selected stack object(s) (and optionally any copies
    /// created earlier in the same resolution, e.g. Chef's Kiss, CR 115.7d).
    /// When `exclude_controller_and_controlled` is true, new targets cannot be the resolving
    /// controller or a permanent they control.
    RetargetAtRandom {
        exclude_controller_and_controlled: bool,
        include_recent_copies: bool,
        single_target_only: bool,
    },
    /// Controller of the resolving effect gains control of the targeted spell on the stack.
    GainControl,
    /// Encore (CR 702.141): create attacking token copies for each opponent.
    Encore,
    /// Cast a defeated Siege battle transformed from exile without paying its mana cost.
    CastDefeatedSiege,
    /// Copy the triggering spell on cast (storm, replicate, storm-like copy keywords).
    CopyOnCast(CastCopyKeyword),
    /// Copy a captured ability from resolution state.
    CopyCapturedAbility,
    /// Choose among found exiled spells (e.g. hideaway/cascade/discover flow).
    ChooseFoundSpell,
    /// Cast a specific found exiled spell by object ID.
    CastFoundSpell(ObjectId),
    /// Delayed end-step cast trigger (e.g. suspend/rebound/flashback-like end-step cast).
    EndStepCast {
        kind: EndStepCast,
        permanent: ObjectId,
        turn: u64,
    },
    /// Rebound cast (CR 702.88) from exile at upkeep.
    ReboundCast(ObjectId),
    /// Madness cast (CR 702.35) from exile.
    MadnessCast,
    /// Miracle cast (CR 702.94) of revealed drawn card.
    MiracleCast(ObjectId),
    /// Cascade (CR 702.85): exile until cheaper nonland spell, optionally cast free.
    Cascade,
    /// Cascade bottom step: put remaining exiled cards on bottom in random order.
    CascadeBottom,
    /// Discover N (CR 701.57): exile until nonland MV <= N, optionally cast free or put into hand.
    Discover {
        player: PlayerSelector,
        value: ValueExpr,
    },
    /// CR 608.2g: immediately cast a spell (or play a land if allowed) from `query` during resolution.
    ImmediateCast(Box<ImmediateCastSpec>),
    /// CR 707.13: create a copy of a card defined by name (from a prior option choice binding)
    /// and optionally cast it immediately during resolution (e.g. Garth One-Eye).
    CreateNamedCardCopy(Box<NamedCardCopySpec>),
    /// Exile the targeted spell from the stack (without countering it) with `count` counters
    /// of `counter_kind` on it, scheduling a recurring upkeep trigger on that spell's
    /// controller's upkeeps to tick down counters and put the card onto the stack as a copy
    /// of the original spell when no counters remain (e.g. Ertai's Meddling).
    DelayExileSpell {
        counter_kind: crate::effects::CounterKind,
        count: Box<ValueExpr>,
    },
    /// Recurring upkeep tick for a spell exiled by `DelayExileSpell`: removes one counter
    /// and, if none remain, puts the exiled card onto the stack as a copy of the original spell.
    TickDelayedExiledSpell(ObjectId),
    /// Attach a turn-face-up-before-events replacement to the most recently cast spell in this
    /// resolution (carried onto the permanent it becomes as it resolves, e.g. Illusionary Mask).
    RegisterTurnFaceUpBeforeEvents {
        flags: crate::face_down::TurnFaceUpBeforeEvents,
    },
}

impl StackOpKind {
    #[must_use]
    pub fn uses_target(&self) -> bool {
        match self {
            Self::Copy {
                count,
                copy_controller,
                ..
            } => {
                count.uses_target()
                    || copy_controller
                        .as_ref()
                        .is_some_and(PlayerSelector::uses_target)
            }
            Self::Discover { player, value } => player.uses_target() || value.uses_target(),
            Self::ImmediateCast(spec) => spec.uses_target(),
            Self::CreateNamedCardCopy(spec) => spec.uses_target(),
            Self::DelayExileSpell { count, .. } => count.uses_target(),
            Self::TickDelayedExiledSpell(_) | Self::RegisterTurnFaceUpBeforeEvents { .. } => false,
            Self::Retarget {
                new_target,
                new_target_player,
                ..
            } => {
                new_target
                    .as_deref()
                    .is_some_and(crate::toolbox::ObjectQuery::uses_target)
                    || new_target_player
                        .as_deref()
                        .is_some_and(PlayerSelector::uses_target)
            }
            Self::Counter { .. }
            | Self::RetargetAtRandom { .. }
            | Self::GainControl
            | Self::Encore
            | Self::CastDefeatedSiege
            | Self::CopyOnCast(_)
            | Self::CopyCapturedAbility
            | Self::ChooseFoundSpell
            | Self::CastFoundSpell(_)
            | Self::EndStepCast { .. }
            | Self::ReboundCast(_)
            | Self::MadnessCast
            | Self::MiracleCast(_)
            | Self::Cascade
            | Self::CascadeBottom => false,
            Self::CopyForEachOther {
                filter,
                copy_controller,
                ..
            } => {
                filter.uses_target_permanent()
                    || copy_controller
                        .as_ref()
                        .is_some_and(PlayerSelector::uses_target)
            }
        }
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        match self {
            Self::Copy {
                count,
                copy_controller,
                ..
            } => {
                count
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
                if let Some(selector) = copy_controller {
                    selector.validate_vocabulary(vocabulary)?;
                }
            }
            Self::Discover { player, value } => {
                player.validate_vocabulary(vocabulary)?;
                value
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
            }
            Self::ImmediateCast(spec) => {
                spec.validate_vocabulary(vocabulary)?;
            }
            Self::CreateNamedCardCopy(spec) => {
                spec.validate_vocabulary(vocabulary)?;
            }
            Self::Retarget {
                new_target,
                new_target_player,
                ..
            } => {
                if let Some(query) = new_target {
                    query.validate_vocabulary(vocabulary)?;
                }
                if let Some(selector) = new_target_player {
                    selector.validate_vocabulary(vocabulary)?;
                }
            }
            Self::DelayExileSpell { count, .. } => {
                count
                    .validate_vocabulary(vocabulary)
                    .map_err(|_| DefinitionError::InvalidInstruction)?;
            }
            _ => {}
        }
        Ok(())
    }
}

/// Complete universal stack-operation specification (`Instruction::StackOp`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StackOpSpec {
    pub target: StackTargetSelector,
    pub op: StackOpKind,
}

impl StackOpSpec {
    /// Counter target spell or ability, moving countered spells to `destination`.
    #[must_use]
    pub fn counter_targeted(destination: CounterDestination) -> Self {
        Self {
            target: StackTargetSelector::Targeted,
            op: StackOpKind::Counter {
                destination,
                ward_source: false,
            },
        }
    }

    /// Counter every stack object matching the given filter criteria.
    #[must_use]
    pub fn counter_matching(
        filter: Option<Box<SpellFilter>>,
        include_spells: bool,
        include_abilities: bool,
        opponents_only: bool,
    ) -> Self {
        Self {
            target: StackTargetSelector::Matching {
                filter,
                include_spells,
                include_abilities,
                opponents_only,
                controlled_only: false,
            },
            op: StackOpKind::Counter {
                destination: CounterDestination::Graveyard,
                ward_source: false,
            },
        }
    }

    /// Copy every stack object matching the given selector criteria (CR 707.10).
    #[must_use]
    pub fn copy_matching(
        target: StackTargetSelector,
        count: ValueExpr,
        may_choose_new_targets: bool,
        copy_controller: Option<PlayerSelector>,
    ) -> Self {
        let ability_mode = matches!(
            &target,
            StackTargetSelector::Matching {
                include_spells: false,
                include_abilities: true,
                ..
            }
        );
        Self {
            target,
            op: StackOpKind::Copy {
                count,
                may_choose_new_targets,
                interactive_retarget: false,
                ability_mode,
                copy_controller,
                exceptions: None,
                forced_target: None,
                forced_target_player: None,
            },
        }
    }

    /// Counter the stack object that caused this triggered ability to trigger.
    #[must_use]
    pub fn counter_triggering() -> Self {
        Self {
            target: StackTargetSelector::Triggering,
            op: StackOpKind::Counter {
                destination: CounterDestination::Graveyard,
                ward_source: false,
            },
        }
    }

    /// Counter the triggering spell/ability unless its controller pays the ward cost.
    #[must_use]
    pub fn counter_ward_source() -> Self {
        Self {
            target: StackTargetSelector::Triggering,
            op: StackOpKind::Counter {
                destination: CounterDestination::Graveyard,
                ward_source: true,
            },
        }
    }

    /// Copy target spell with interactive target reselection.
    #[must_use]
    pub fn copy_targeted_spell() -> Self {
        Self {
            target: StackTargetSelector::Targeted,
            op: StackOpKind::Copy {
                count: ValueExpr::Literal(1.into()),
                may_choose_new_targets: true,
                interactive_retarget: true,
                ability_mode: false,
                copy_controller: None,
                exceptions: None,
                forced_target: None,
                forced_target_player: None,
            },
        }
    }

    /// Copy target activated or triggered ability with interactive target reselection.
    #[must_use]
    pub fn copy_targeted_ability() -> Self {
        Self {
            target: StackTargetSelector::Targeted,
            op: StackOpKind::Copy {
                count: ValueExpr::Literal(1.into()),
                may_choose_new_targets: true,
                interactive_retarget: true,
                ability_mode: true,
                copy_controller: None,
                exceptions: None,
                forced_target: None,
                forced_target_player: None,
            },
        }
    }

    /// Copy a stack object `count` times (batch copy without interactive retarget frame).
    #[must_use]
    pub fn copy_stack(
        target: StackCopyTarget,
        count: ValueExpr,
        may_choose_new_targets: bool,
    ) -> Self {
        Self::copy_stack_for(target, count, may_choose_new_targets, None)
    }

    /// Copy a stack object `count` times under each seat resolved by `copy_controller`
    /// (or the resolving entry's controller when `copy_controller` is `None`).
    #[must_use]
    pub fn copy_stack_for(
        target: StackCopyTarget,
        count: ValueExpr,
        may_choose_new_targets: bool,
        copy_controller: Option<PlayerSelector>,
    ) -> Self {
        Self {
            target: StackTargetSelector::CopyTarget(target),
            op: StackOpKind::Copy {
                count,
                may_choose_new_targets,
                interactive_retarget: false,
                ability_mode: false,
                copy_controller,
                exceptions: None,
                forced_target: None,
                forced_target_player: None,
            },
        }
    }

    /// Choose new targets for target spell or ability (`single_target_only` = ChangeOnlyTarget).
    #[must_use]
    pub fn retarget(single_target_only: bool) -> Self {
        Self {
            target: StackTargetSelector::Targeted,
            op: StackOpKind::Retarget {
                single_target_only,
                new_target: None,
                new_target_player: None,
                new_target_player_only: false,
                chooser: None,
                suppress_trigger_source_name: None,
            },
        }
    }

    /// Change target(s) of a bound spell or ability on the stack.
    #[must_use]
    pub fn retarget_bound(slot: crate::toolbox::BindingId) -> Self {
        Self {
            target: StackTargetSelector::Bound(slot),
            op: StackOpKind::Retarget {
                single_target_only: false,
                new_target: None,
                new_target_player: None,
                new_target_player_only: false,
                chooser: None,
                suppress_trigger_source_name: None,
            },
        }
    }

    /// Change target(s) of the triggering spell or ability on the stack (e.g. Psychic Battle),
    /// optionally specifying who chooses the new targets and a permanent name whose triggers
    /// are suppressed by this target change.
    #[must_use]
    pub fn retarget_triggering(
        chooser: Option<crate::program::ResolvingPlayer>,
        suppress_trigger_source_name: Option<String>,
    ) -> Self {
        Self {
            target: StackTargetSelector::Triggering,
            op: StackOpKind::Retarget {
                single_target_only: false,
                new_target: None,
                new_target_player: None,
                new_target_player_only: false,
                chooser,
                suppress_trigger_source_name,
            },
        }
    }

    /// Change target(s) of target spell or ability with a fixed or filtered new target.
    #[must_use]
    pub fn retarget_to(single_target_only: bool, new_target: crate::toolbox::ObjectQuery) -> Self {
        Self {
            target: StackTargetSelector::Targeted,
            op: StackOpKind::Retarget {
                single_target_only,
                new_target: Some(Box::new(new_target)),
                new_target_player: None,
                new_target_player_only: false,
                chooser: None,
                suppress_trigger_source_name: None,
            },
        }
    }

    /// True if interactive retargeting restricts the new target to a player (e.g. Rebound).
    #[must_use]
    pub fn interactive_retarget_player_only(&self) -> bool {
        matches!(
            &self.op,
            StackOpKind::Retarget {
                new_target_player_only: true,
                ..
            }
        )
    }

    /// True if this `StackOp` is a deterministic fixed-object or fixed-player retarget (no interactive prompt).
    #[must_use]
    pub fn is_deterministic_retarget(&self) -> bool {
        matches!(
            &self.op,
            StackOpKind::Retarget {
                new_target: Some(query),
                ..
            } if !matches!(query.as_ref(), crate::toolbox::ObjectQuery::ZoneScan { .. })
        ) || matches!(
            &self.op,
            StackOpKind::Retarget {
                new_target_player: Some(_),
                ..
            }
        )
    }

    /// Optional filter constraining interactive retarget candidates (from `ZoneScan` new target).
    #[must_use]
    pub fn interactive_retarget_filter(&self) -> Option<crate::program::ObjectFilter> {
        match &self.op {
            StackOpKind::Retarget {
                new_target: Some(query),
                ..
            } => match query.as_ref() {
                crate::toolbox::ObjectQuery::ZoneScan { filter, .. } => Some(**filter),
                _ => None,
            },
            _ => None,
        }
    }

    /// Gain control of target spell on the stack.
    #[must_use]
    pub fn gain_control() -> Self {
        Self {
            target: StackTargetSelector::Targeted,
            op: StackOpKind::GainControl,
        }
    }

    /// True if this `StackOp` uses the interactive `CopyResolution` target-reselection frame.
    #[must_use]
    pub fn is_interactive_copy_or_retarget(&self) -> bool {
        if self.is_deterministic_retarget() {
            return false;
        }
        matches!(
            (&self.target, &self.op),
            (
                StackTargetSelector::Targeted,
                StackOpKind::Copy {
                    interactive_retarget: true,
                    ..
                } | StackOpKind::Retarget { .. }
            ) | (
                StackTargetSelector::Bound(_)
                    | StackTargetSelector::Source
                    | StackTargetSelector::Triggering,
                StackOpKind::Retarget { .. }
            )
        )
    }

    /// True if this `StackOp` requires a bound `TargetRef::Stack` on the resolving entry.
    #[must_use]
    pub fn requires_stack_target(&self) -> bool {
        matches!(self.target, StackTargetSelector::Targeted)
    }

    /// True if this `StackOp` executes through the progress/choice/suspend/cascade runtime handlers.
    #[must_use]
    pub fn is_keyword_cast_or_copy_op(&self) -> bool {
        matches!(
            self.op,
            StackOpKind::Encore
                | StackOpKind::CastDefeatedSiege
                | StackOpKind::CopyOnCast(_)
                | StackOpKind::CopyCapturedAbility
                | StackOpKind::ChooseFoundSpell
                | StackOpKind::CastFoundSpell(_)
                | StackOpKind::EndStepCast { .. }
                | StackOpKind::ReboundCast(_)
                | StackOpKind::MadnessCast
                | StackOpKind::MiracleCast(_)
                | StackOpKind::Cascade
                | StackOpKind::CascadeBottom
                | StackOpKind::Discover { .. }
        )
    }

    #[must_use]
    pub fn encore() -> Self {
        Self {
            target: StackTargetSelector::Source,
            op: StackOpKind::Encore,
        }
    }

    #[must_use]
    pub fn cast_defeated_siege() -> Self {
        Self {
            target: StackTargetSelector::Source,
            op: StackOpKind::CastDefeatedSiege,
        }
    }

    #[must_use]
    pub fn copy_on_cast(kind: CastCopyKeyword) -> Self {
        Self {
            target: StackTargetSelector::Source,
            op: StackOpKind::CopyOnCast(kind),
        }
    }

    #[must_use]
    pub fn copy_captured_ability() -> Self {
        Self {
            target: StackTargetSelector::Source,
            op: StackOpKind::CopyCapturedAbility,
        }
    }

    #[must_use]
    pub fn choose_found_spell() -> Self {
        Self {
            target: StackTargetSelector::Source,
            op: StackOpKind::ChooseFoundSpell,
        }
    }

    #[must_use]
    pub fn cast_found_spell(object: ObjectId) -> Self {
        Self {
            target: StackTargetSelector::Source,
            op: StackOpKind::CastFoundSpell(object),
        }
    }

    #[must_use]
    pub fn end_step_cast(kind: EndStepCast, permanent: ObjectId, turn: u64) -> Self {
        Self {
            target: StackTargetSelector::Source,
            op: StackOpKind::EndStepCast {
                kind,
                permanent,
                turn,
            },
        }
    }

    #[must_use]
    pub fn rebound_cast(object: ObjectId) -> Self {
        Self {
            target: StackTargetSelector::Source,
            op: StackOpKind::ReboundCast(object),
        }
    }

    #[must_use]
    pub fn delay_exile_spell(counter_kind: crate::effects::CounterKind, count: ValueExpr) -> Self {
        Self {
            target: StackTargetSelector::Targeted,
            op: StackOpKind::DelayExileSpell {
                counter_kind,
                count: Box::new(count),
            },
        }
    }

    #[must_use]
    pub fn tick_delayed_exiled_spell(exiled: ObjectId) -> Self {
        Self {
            target: StackTargetSelector::Source,
            op: StackOpKind::TickDelayedExiledSpell(exiled),
        }
    }

    #[must_use]
    pub fn madness_cast() -> Self {
        Self {
            target: StackTargetSelector::Source,
            op: StackOpKind::MadnessCast,
        }
    }

    #[must_use]
    pub fn miracle_cast(object: ObjectId) -> Self {
        Self {
            target: StackTargetSelector::Source,
            op: StackOpKind::MiracleCast(object),
        }
    }

    #[must_use]
    pub fn cascade() -> Self {
        Self {
            target: StackTargetSelector::Source,
            op: StackOpKind::Cascade,
        }
    }

    #[must_use]
    pub fn cascade_bottom() -> Self {
        Self {
            target: StackTargetSelector::Source,
            op: StackOpKind::CascadeBottom,
        }
    }

    #[must_use]
    pub fn discover(value: ValueExpr) -> Self {
        Self::discover_for(
            PlayerSelector::Resolving(crate::program::ResolvingPlayer::Controller),
            value,
        )
    }

    #[must_use]
    pub fn discover_for(player: PlayerSelector, value: ValueExpr) -> Self {
        Self {
            target: StackTargetSelector::Source,
            op: StackOpKind::Discover { player, value },
        }
    }

    #[must_use]
    pub fn immediate_cast(spec: ImmediateCastSpec) -> Self {
        Self {
            target: StackTargetSelector::Source,
            op: StackOpKind::ImmediateCast(Box::new(spec)),
        }
    }

    #[must_use]
    pub fn uses_target(&self) -> bool {
        self.target.uses_target() || self.op.uses_target()
    }

    pub(crate) fn validate_vocabulary(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), DefinitionError> {
        self.target.validate_vocabulary(vocabulary)?;
        self.op.validate_vocabulary(vocabulary)
    }
}
