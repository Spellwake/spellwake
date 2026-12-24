//! Unified engine-owned effective ability representation across all origins
//! (printed, intrinsic, variant-rule, static/continuous grant, temporary grant,
//! inherited, emblem, sticker) and all ability families (mana, activated,
//! triggered, continuous).
use super::{
    ActivationTerms, EffectInstanceKey, EvaluatedCharacteristics, ObjectCharacteristics,
    PrintedAbilityKind, ResolvedDuration, StaticAbilityId, StaticContinuousAbility,
};
use crate::{
    activated::{
        ActivatedAbility, ActivatedAbilityId, ActivationRestriction, HandDiscardKeyword,
        PowerAbility, SourceCost,
    },
    effects::EffectWindow,
    mana::{ManaAbilityRef, ManaCost, ManaOutput, ManaType},
    object_identity::{ObjectId, ObjectZone},
    priority::SeatId,
    program::{BodyTarget, Instruction, TriggeredAbility, TriggeredAbilityId},
    stack_window::StackEntryId,
};

/// Unified identity for a printed or granted activated ability on an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ActivatedAbilityKey {
    Printed(ActivatedAbilityId),
    Granted {
        effect: EffectInstanceKey,
        ability: ActivatedAbilityId,
    },
}

impl ActivatedAbilityKey {
    /// Source-local `ActivatedAbilityId` for this ability.
    #[must_use]
    pub const fn ability_id(self) -> ActivatedAbilityId {
        match self {
            Self::Printed(id) => id,
            Self::Granted { ability, .. } => ability,
        }
    }

    /// Granting continuous/temporary effect key, if this ability was granted.
    #[must_use]
    pub const fn granting_effect(self) -> Option<EffectInstanceKey> {
        match self {
            Self::Printed(_) => None,
            Self::Granted { effect, .. } => Some(effect),
        }
    }

    /// Whether this activated ability originates from a grant or inheritance effect.
    #[must_use]
    pub const fn is_granted(self) -> bool {
        matches!(self, Self::Granted { .. })
    }

    /// Whether this is the synthetic Emperor/variant creature deployment ability.
    #[must_use]
    pub fn is_deploy_creature(self) -> bool {
        matches!(self, Self::Printed(id) if id == crate::variants::DEPLOY_CREATURE)
    }
}

/// Unified identity for a printed or granted triggered ability on an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TriggeredAbilityKey {
    Printed(TriggeredAbilityId),
    Granted {
        effect: EffectInstanceKey,
        ordinal: usize,
        ability: TriggeredAbilityId,
    },
}

impl TriggeredAbilityKey {
    /// Source-local `TriggeredAbilityId` for this trigger.
    #[must_use]
    pub const fn ability_id(self) -> TriggeredAbilityId {
        match self {
            Self::Printed(id) => id,
            Self::Granted { ability, .. } => ability,
        }
    }

    /// Granting effect key, if this trigger was granted.
    #[must_use]
    pub const fn granting_effect(self) -> Option<EffectInstanceKey> {
        match self {
            Self::Printed(_) => None,
            Self::Granted { effect, .. } => Some(effect),
        }
    }

    /// Whether this triggered ability originates from a grant or inheritance effect.
    #[must_use]
    pub const fn is_granted(self) -> bool {
        matches!(self, Self::Granted { .. })
    }
}

/// Unified engine-owned identity for any effective ability on an object, across
/// all ability families and all origins.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EffectiveAbilityId {
    Mana(ManaAbilityRef),
    Activated(ActivatedAbilityKey),
    Triggered(TriggeredAbilityKey),
    Continuous(StaticAbilityId),
}

/// Engine-owned provenance and expiration metadata for an effective ability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectiveAbilityOrigin {
    /// Printed or copied directly on the object's current face.
    Printed,
    /// Intrinsic subtype ability (e.g. basic land type mana ability, CR 305.6).
    Intrinsic,
    /// Synthetic format/variant rule ability (e.g. Emperor deployment).
    VariantRule,
    /// Granted by an ongoing continuous/static effect on the battlefield or command zone.
    ContinuousEffect {
        effect: EffectInstanceKey,
        source_object: Option<ObjectId>,
        duration: Option<ResolvedDuration>,
    },
    /// Granted by a duration-scoped resolving spell/ability or temporary battlefield static.
    TemporaryGrant {
        effect: EffectInstanceKey,
        source_object: Option<ObjectId>,
        creator_stack_entry: Option<StackEntryId>,
        duration: ResolvedDuration,
    },
    /// Inherited from another object's abilities in Layer 6.
    Inherited {
        effect: EffectInstanceKey,
        source_object: ObjectId,
        donor_object: ObjectId,
    },
    /// Granted by a command-zone emblem.
    EmblemGrant {
        effect: EffectInstanceKey,
        emblem: crate::emblem::EmblemId,
    },
    /// Granted by a placed ability sticker (CR 123.5b).
    StickerGrant {
        effect: EffectInstanceKey,
        source_object: ObjectId,
    },
}

impl EffectiveAbilityOrigin {
    /// True when the ability comes from the object's own printed/copied text.
    #[must_use]
    pub const fn is_printed(&self) -> bool {
        matches!(self, Self::Printed)
    }

    /// True when the ability was granted or inherited by an external effect.
    #[must_use]
    pub const fn is_granted(&self) -> bool {
        matches!(
            self,
            Self::ContinuousEffect { .. }
                | Self::TemporaryGrant { .. }
                | Self::Inherited { .. }
                | Self::EmblemGrant { .. }
                | Self::StickerGrant { .. }
        )
    }

    /// The `EffectInstanceKey` that granted this ability, if any.
    #[must_use]
    pub const fn effect_key(&self) -> Option<EffectInstanceKey> {
        match self {
            Self::ContinuousEffect { effect, .. }
            | Self::TemporaryGrant { effect, .. }
            | Self::Inherited { effect, .. }
            | Self::EmblemGrant { effect, .. }
            | Self::StickerGrant { effect, .. } => Some(*effect),
            Self::Printed | Self::Intrinsic | Self::VariantRule => None,
        }
    }

    /// Expiration/duration metadata for granted abilities, if any.
    #[must_use]
    pub const fn duration(&self) -> Option<&ResolvedDuration> {
        match self {
            Self::ContinuousEffect { duration, .. } => duration.as_ref(),
            Self::TemporaryGrant { duration, .. } => Some(duration),
            _ => None,
        }
    }

    /// Source object that created or sustains this grant, if known.
    #[must_use]
    pub const fn source_object(&self) -> Option<ObjectId> {
        match self {
            Self::ContinuousEffect { source_object, .. }
            | Self::TemporaryGrant { source_object, .. } => *source_object,
            Self::Inherited { source_object, .. } | Self::StickerGrant { source_object, .. } => {
                Some(*source_object)
            }
            Self::Printed | Self::Intrinsic | Self::VariantRule | Self::EmblemGrant { .. } => None,
        }
    }
}

/// Engine-owned semantic role/kind for an effective ability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EffectiveAbilityKind {
    Mana,
    Activated,
    ActivatedUntargeted,
    Crew,
    TapChosenPermanent,
    Station,
    Saddle,
    Cycling,
    Ninjutsu,
    Transmute,
    Triggered,
    Continuous,
}

/// Engine-owned loyalty display prefix for planeswalker / granted loyalty abilities.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectiveLoyaltyPrefix {
    VariableNegX,
    Fixed(i32),
}

/// Engine-owned display semantics for an effective ability.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveAbilityDisplay {
    /// Engine-owned semantic role label (e.g. `"{T}: Add {W}."`, `"Encore"`, `"Activated ability"`).
    pub base_label: String,
    /// Engine-owned oracle text for this ability when visible to the viewer.
    pub oracle_text: Option<String>,
    /// Optional loyalty cost prefix (`+1`, `-2`, `−X`) applied to the display label.
    pub loyalty_prefix: Option<EffectiveLoyaltyPrefix>,
}

impl EffectiveAbilityDisplay {
    /// Format a base label with any engine-owned loyalty prefix.
    #[must_use]
    pub fn format_label(&self, base_override: Option<String>) -> String {
        let label = base_override.unwrap_or_else(|| self.base_label.clone());
        match self.loyalty_prefix {
            Some(EffectiveLoyaltyPrefix::VariableNegX) => format!("−X: {label}"),
            Some(EffectiveLoyaltyPrefix::Fixed(n)) if n > 0 => format!("+{n}: {label}"),
            Some(EffectiveLoyaltyPrefix::Fixed(n)) => format!("{n}: {label}"),
            None => label,
        }
    }
}

/// Zone where an effective ability may be activated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EffectiveAbilityZone {
    Battlefield,
    Hand,
    Graveyard,
    Exile,
    Command,
    Stack,
}

/// Engine-owned activation input requirements, timing, and zone constraints.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveAbilityInput {
    /// Zones from which this ability can be activated. Empty means any zone.
    pub zones: Vec<EffectiveAbilityZone>,
    pub taps_source: bool,
    pub chosen_x: bool,
    pub loyalty_x: bool,
    pub needs_target: bool,
    pub multiple_targets: bool,
    /// True when activating requires selecting cost objects (from source cost,
    /// printed/inherited extra costs, or active battlefield activation surcharges).
    pub selected_cost: bool,
    pub sorcery_speed: bool,
    pub once_per_turn: bool,
    pub max_per_turn: Option<u8>,
    /// True when an opponent or non-controller player may be permitted to activate this ability.
    pub allow_non_controller_activation: bool,
}

/// Family-specific engine-owned payload attached to an [`EffectiveAbility`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectiveAbilityDetails {
    Mana {
        output: Option<Box<ManaOutput>>,
    },
    Activated {
        definition: Option<Box<ActivatedAbility>>,
        terms: Box<ActivationTerms>,
        power_up_cost: Option<ManaCost>,
        exhausted: bool,
        class_level_unavailable: bool,
    },
    Triggered {
        definition: Option<Box<TriggeredAbility>>,
    },
    Continuous {
        definition: Option<Box<StaticContinuousAbility>>,
    },
}

/// Single unified engine-owned representation of any effective ability on an object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveAbility {
    pub id: EffectiveAbilityId,
    pub source: ObjectId,
    pub kind: EffectiveAbilityKind,
    pub origin: EffectiveAbilityOrigin,
    pub display: EffectiveAbilityDisplay,
    pub input: Option<EffectiveAbilityInput>,
    pub exhausted: bool,
    pub details: EffectiveAbilityDetails,
}

impl EffectiveAbility {
    /// Whether this effective ability is an activated non-mana ability.
    #[must_use]
    pub const fn is_activated(&self) -> bool {
        matches!(self.id, EffectiveAbilityId::Activated(_))
    }

    /// Underlying activated ability definition, if this is an activated ability.
    #[must_use]
    pub fn activated_definition(&self) -> Option<&ActivatedAbility> {
        match &self.details {
            EffectiveAbilityDetails::Activated { definition, .. } => definition.as_deref(),
            _ => None,
        }
    }

    /// Activation terms, if this is an activated ability.
    #[must_use]
    pub fn activation_terms(&self) -> Option<&ActivationTerms> {
        match &self.details {
            EffectiveAbilityDetails::Activated { terms, .. } => Some(terms),
            _ => None,
        }
    }

    /// Mana output specification, if this is a mana ability.
    #[must_use]
    pub fn mana_output(&self) -> Option<&ManaOutput> {
        match &self.details {
            EffectiveAbilityDetails::Mana { output } => output.as_deref(),
            _ => None,
        }
    }

    /// Current effective Power-Up mana cost, if this is a battlefield Power-Up ability.
    #[must_use]
    pub const fn power_up_cost(&self) -> Option<&ManaCost> {
        match &self.details {
            EffectiveAbilityDetails::Activated { power_up_cost, .. } => power_up_cost.as_ref(),
            _ => None,
        }
    }
}

/// Engine-derived keyword abilities carried by surviving triggered abilities
/// (so downstream projection never inspects `body.instructions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DerivedTriggeredKeyword {
    Myriad,
    Annihilator,
    Fading,
    Vanishing,
    Persist,
    Undying,
    Echo,
    CumulativeUpkeep,
    Extort,
    Graft,
    Modular,
    Soulshift,
    Mentor,
    Increment,
    Evolve,
    Backup,
}

fn classify_activated_kind(ability: Option<&ActivatedAbility>) -> EffectiveAbilityKind {
    match ability.map(|a| (a.source_cost, a.body.target.as_ref())) {
        Some((
            SourceCost::Power {
                kind: PowerAbility::Crew,
                ..
            },
            _,
        )) => EffectiveAbilityKind::Crew,
        Some((cost, _)) if cost.uses_contributors_origin() && cost.power_cost().is_none() => {
            EffectiveAbilityKind::TapChosenPermanent
        }
        Some((
            SourceCost::Power {
                kind: PowerAbility::Station,
                ..
            },
            _,
        )) => EffectiveAbilityKind::Station,
        Some((
            SourceCost::Power {
                kind: PowerAbility::Saddle,
                ..
            },
            _,
        )) => EffectiveAbilityKind::Saddle,
        Some((SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling), _)) => {
            EffectiveAbilityKind::Cycling
        }
        Some((SourceCost::Ninjutsu { .. }, _)) => EffectiveAbilityKind::Ninjutsu,
        Some((SourceCost::HandDiscardSelf(HandDiscardKeyword::Transmute), _)) => {
            EffectiveAbilityKind::Transmute
        }
        Some((_, BodyTarget::None)) => EffectiveAbilityKind::ActivatedUntargeted,
        _ => EffectiveAbilityKind::Activated,
    }
}

fn mana_symbol(kind: ManaType) -> &'static str {
    match kind {
        ManaType::White => "W",
        ManaType::Blue => "U",
        ManaType::Black => "B",
        ManaType::Red => "R",
        ManaType::Green => "G",
        ManaType::Colourless => "C",
    }
}

fn granted_activated_base_label(granted: &ActivatedAbility) -> &'static str {
    match granted.body.instructions.as_slice() {
        [Instruction::StackOp(spec)] if matches!(spec.op, crate::toolbox::StackOpKind::Encore) => {
            "Encore"
        }
        [Instruction::MutateObject(spec)]
            if matches!(spec.op, crate::toolbox::ObjectMutation::Regenerate)
                && (matches!(spec.source, crate::toolbox::ObjectQuery::Source)
                    || matches!(
                        &spec.source,
                        crate::toolbox::ObjectQuery::EffectSubject(s)
                            if matches!(s.as_ref(), crate::program::EffectSubject::AbilitySource)
                    )) =>
        {
            "Regenerate this permanent"
        }
        [Instruction::MutateObject(spec)]
            if matches!(spec.op, crate::toolbox::ObjectMutation::Regenerate)
                && (matches!(spec.source, crate::toolbox::ObjectQuery::Targets)
                    || matches!(
                        &spec.source,
                        crate::toolbox::ObjectQuery::EffectSubject(s)
                            if matches!(s.as_ref(), crate::program::EffectSubject::TargetObject)
                    )) =>
        {
            "Regenerate target permanent"
        }
        [Instruction::ZoneOp(spec)]
            if matches!(
                (&spec.source, &spec.destination),
                (
                    crate::toolbox::ObjectQuery::Targets,
                    crate::toolbox::ZoneDest::Graveyard {
                        semantics: crate::toolbox::GraveyardSemantics::Destroy { .. },
                    },
                )
            ) =>
        {
            "Destroy target permanent"
        }
        _ => "Granted activated ability",
    }
}

fn is_sorcery_speed_restriction(restriction: &ActivationRestriction) -> bool {
    match restriction {
        ActivationRestriction::Sorcery => true,
        ActivationRestriction::All(items) => items.iter().any(is_sorcery_speed_restriction),
        _ => false,
    }
}

fn activation_allows_non_controller(restriction: Option<&ActivationRestriction>) -> bool {
    restriction
        .is_some_and(|r| r.is_any_player() || r.is_only_opponents() || r.only_player().is_some())
}

fn activation_zones(
    cost: SourceCost,
    restriction: Option<&ActivationRestriction>,
) -> Vec<EffectiveAbilityZone> {
    use EffectiveAbilityZone as Zone;
    if restriction.is_some_and(ActivationRestriction::is_any_zone) {
        Vec::new()
    } else if restriction.is_some_and(ActivationRestriction::is_only_from_command_zone) {
        vec![Zone::Command]
    } else if restriction.is_some_and(ActivationRestriction::is_only_from_exile) {
        vec![Zone::Exile]
    } else if restriction.is_some_and(ActivationRestriction::is_only_from_stack) {
        vec![Zone::Stack]
    } else if restriction.is_some_and(ActivationRestriction::is_only_from_hand) {
        vec![Zone::Hand]
    } else if cost.is_from_graveyard() {
        vec![Zone::Graveyard]
    } else {
        match cost {
            SourceCost::Ninjutsu { from_command: true } => vec![Zone::Hand, Zone::Command],
            SourceCost::HandDiscardSelf(_) | SourceCost::Ninjutsu { .. } => vec![Zone::Hand],
            _ => vec![Zone::Battlefield],
        }
    }
}

fn class_target_level(ability: &ActivatedAbility) -> Option<u8> {
    match ability.body.instructions.as_slice() {
        [Instruction::MutateObject(spec)] => match spec.op {
            crate::toolbox::ObjectMutation::StateMarker(
                crate::toolbox::ObjectStateMarkerOp::AdvanceClassLevel(target),
            ) => Some(target),
            _ => None,
        },
        _ => None,
    }
}

fn derive_triggered_keyword(ability: &TriggeredAbility) -> Option<DerivedTriggeredKeyword> {
    use crate::program::{
        AttackTriggerMode, CounterKeyword, GrowthKeyword, ObjectFilter, TransferKeyword,
        TriggerEvent, TriggerKeywordEvent, UpkeepKeyword,
    };
    match &*ability.condition.event {
        TriggerEvent::Attacks {
            subject,
            mode:
                AttackTriggerMode::Individual {
                    capture_defender: true,
                },
        } if *subject == ObjectFilter::self_object() => {
            if ability.body.instructions.iter().any(|op| {
                matches!(
                    op,
                    Instruction::MutateObject(spec)
                        if matches!(spec.op, crate::toolbox::ObjectMutation::Myriad)
                )
            }) {
                Some(DerivedTriggeredKeyword::Myriad)
            } else if ability.body.instructions.iter().any(|op| {
                matches!(
                    op,
                    Instruction::ZoneOp(spec) if spec.as_group_sacrifice().is_some()
                )
            }) {
                Some(DerivedTriggeredKeyword::Annihilator)
            } else {
                None
            }
        }
        TriggerEvent::Keyword(TriggerKeywordEvent::Counter(k)) => match k {
            CounterKeyword::Fading(_) => Some(DerivedTriggeredKeyword::Fading),
            CounterKeyword::Vanishing(_) => Some(DerivedTriggeredKeyword::Vanishing),
            CounterKeyword::Persist => Some(DerivedTriggeredKeyword::Persist),
            CounterKeyword::Undying => Some(DerivedTriggeredKeyword::Undying),
            _ => None,
        },
        TriggerEvent::Keyword(TriggerKeywordEvent::Upkeep(UpkeepKeyword::Echo)) => {
            Some(DerivedTriggeredKeyword::Echo)
        }
        TriggerEvent::Keyword(TriggerKeywordEvent::Upkeep(UpkeepKeyword::CumulativeUpkeep)) => {
            Some(DerivedTriggeredKeyword::CumulativeUpkeep)
        }
        _ => match ability.body.instructions.as_slice() {
            [_, Instruction::MutatePlayer(spec)]
                if matches!(
                    spec.op,
                    crate::toolbox::PlayerMutation::KeywordAction(
                        crate::toolbox::PlayerKeywordAction::ExtortDrain
                    )
                ) =>
            {
                Some(DerivedTriggeredKeyword::Extort)
            }
            [_, Instruction::MutateObject(spec)] => match &spec.op {
                crate::toolbox::ObjectMutation::ResolveTransfer(key) => Some(match key {
                    TransferKeyword::Graft(_) => DerivedTriggeredKeyword::Graft,
                    TransferKeyword::Modular(_) => DerivedTriggeredKeyword::Modular,
                    TransferKeyword::Soulshift(_) => DerivedTriggeredKeyword::Soulshift,
                }),
                _ => None,
            },
            [Instruction::MutateObject(spec)] => match &spec.op {
                crate::toolbox::ObjectMutation::ResolveGrowth(key) => Some(match key {
                    GrowthKeyword::Mentor => DerivedTriggeredKeyword::Mentor,
                    GrowthKeyword::Increment => DerivedTriggeredKeyword::Increment,
                    GrowthKeyword::Evolve => DerivedTriggeredKeyword::Evolve,
                    GrowthKeyword::Backup { .. } => DerivedTriggeredKeyword::Backup,
                }),
                _ => None,
            },
            _ => None,
        },
    }
}

impl ObjectCharacteristics {
    /// Unified ordered list of all effective activated ability keys (printed + granted).
    #[must_use]
    pub fn effective_activated_keys(&self) -> Vec<ActivatedAbilityKey> {
        self.abilities
            .activated
            .iter()
            .copied()
            .map(ActivatedAbilityKey::Printed)
            .chain(self.granted_activated.iter().map(|(&effect, ab)| {
                ActivatedAbilityKey::Granted {
                    effect,
                    ability: ab.id,
                }
            }))
            .collect()
    }

    /// Unified ordered list of all effective triggered ability keys (printed + granted).
    #[must_use]
    pub fn effective_triggered_keys(&self) -> Vec<TriggeredAbilityKey> {
        self.abilities
            .triggered
            .iter()
            .copied()
            .map(TriggeredAbilityKey::Printed)
            .chain(self.granted_triggers.iter().flat_map(|(&effect, list)| {
                list.iter()
                    .enumerate()
                    .map(move |(ordinal, trig)| TriggeredAbilityKey::Granted {
                        effect,
                        ordinal,
                        ability: trig.id,
                    })
            }))
            .collect()
    }

    /// All currently effective ability identities across mana, activated, triggered,
    /// and continuous families, unifying printed and granted origins.
    #[must_use]
    pub fn effective_ability_ids(&self) -> Vec<EffectiveAbilityId> {
        self.mana_abilities()
            .into_iter()
            .map(EffectiveAbilityId::Mana)
            .chain(
                self.effective_activated_keys()
                    .into_iter()
                    .map(EffectiveAbilityId::Activated),
            )
            .chain(
                self.effective_triggered_keys()
                    .into_iter()
                    .map(EffectiveAbilityId::Triggered),
            )
            .chain(
                self.abilities
                    .continuous
                    .into_iter()
                    .chain(
                        self.abilities
                            .additional_battlefield_abilities
                            .iter()
                            .copied(),
                    )
                    .map(EffectiveAbilityId::Continuous),
            )
            .collect()
    }

    /// Whether `id` is currently an active effective ability on this object.
    #[must_use]
    pub fn has_effective_ability(&self, id: EffectiveAbilityId) -> bool {
        match id {
            EffectiveAbilityId::Mana(reference) => self.mana_abilities().contains(&reference),
            EffectiveAbilityId::Activated(ActivatedAbilityKey::Printed(ability)) => {
                self.abilities.activated.contains(&ability)
            }
            EffectiveAbilityId::Activated(ActivatedAbilityKey::Granted { effect, ability }) => self
                .granted_activated
                .get(&effect)
                .is_some_and(|ab| ab.id == ability),
            EffectiveAbilityId::Triggered(TriggeredAbilityKey::Printed(ability)) => {
                self.abilities.triggered.contains(&ability)
            }
            EffectiveAbilityId::Triggered(TriggeredAbilityKey::Granted {
                effect,
                ordinal,
                ability,
            }) => self
                .granted_triggers
                .get(&effect)
                .and_then(|list| list.get(ordinal))
                .is_some_and(|trig| trig.id == ability),
            EffectiveAbilityId::Continuous(ability) => {
                self.abilities.continuous == Some(ability)
                    || self
                        .abilities
                        .additional_battlefield_abilities
                        .contains(&ability)
            }
        }
    }

    /// Look up the effective activated ability definition and resolved activation terms
    /// for either a printed or granted activated ability key.
    #[must_use]
    pub fn effective_activated(
        &self,
        key: ActivatedAbilityKey,
    ) -> Option<(&ActivatedAbility, ActivationTerms)> {
        match key {
            ActivatedAbilityKey::Printed(id) => {
                if !self.abilities.activated.contains(&id) {
                    return None;
                }
                let definition = self.printed_text.activated.iter().find(|a| a.id == id)?;
                Some((definition, self.activation_terms(id, None)))
            }
            ActivatedAbilityKey::Granted { effect, ability } => {
                let definition = self
                    .granted_activated
                    .get(&effect)
                    .filter(|ab| ab.id == ability)?;
                Some((definition, self.activation_terms(ability, Some(effect))))
            }
        }
    }

    /// Whether a non-controller player may be permitted to activate `key` according to
    /// its engine-owned activation terms.
    #[must_use]
    pub fn effective_activated_allows_non_controller(&self, key: ActivatedAbilityKey) -> bool {
        let terms = match key {
            ActivatedAbilityKey::Printed(id) => {
                if !self.abilities.activated.contains(&id) {
                    return false;
                }
                self.activation_terms(id, None)
            }
            ActivatedAbilityKey::Granted { effect, ability } => {
                if !self
                    .granted_activated
                    .get(&effect)
                    .is_some_and(|ab| ab.id == ability)
                {
                    return false;
                }
                self.activation_terms(ability, Some(effect))
            }
        };
        activation_allows_non_controller(terms.restriction.as_ref())
    }

    /// Engine-owned default display label for an effective ability on this object.
    #[must_use]
    pub fn effective_ability_label(&self, id: EffectiveAbilityId) -> String {
        match id {
            EffectiveAbilityId::Mana(reference) => match reference {
                ManaAbilityRef::BasicLand(land) => {
                    format!("{{T}}: Add {{{}}}.", mana_symbol(land.mana_type()))
                }
                ManaAbilityRef::GrantedFixedColor(_, color) => {
                    format!("{{T}}: Add {{{}}}.", mana_symbol(color))
                }
                ManaAbilityRef::GrantedAnyColor(_) => "{T}: Add one mana of any color.".into(),
                _ => "Mana ability".into(),
            },
            EffectiveAbilityId::Activated(key) => {
                if key.is_deploy_creature() {
                    return "{T}: Deploy to teammate".into();
                }
                match key {
                    ActivatedAbilityKey::Printed(_) => "Activated ability".into(),
                    ActivatedAbilityKey::Granted { effect, .. } => self
                        .granted_activated
                        .get(&effect)
                        .map_or("Granted activated ability", granted_activated_base_label)
                        .into(),
                }
            }
            EffectiveAbilityId::Triggered(_) => "Triggered ability".into(),
            EffectiveAbilityId::Continuous(_) => "Static ability".into(),
        }
    }

    /// Keyword abilities derived from surviving printed and granted triggered abilities.
    #[must_use]
    pub fn derived_triggered_keywords(&self) -> Vec<DerivedTriggeredKeyword> {
        self.printed_text
            .triggered
            .iter()
            .filter(|a| self.abilities.triggered.contains(&a.id))
            .chain(self.granted_triggers.values().flatten())
            .filter_map(derive_triggered_keyword)
            .collect()
    }
}

impl EffectWindow {
    fn resolve_effect_origin(&self, effect: EffectInstanceKey) -> EffectiveAbilityOrigin {
        match effect {
            EffectInstanceKey::Inherited { source, donor, .. } => {
                EffectiveAbilityOrigin::Inherited {
                    effect,
                    source_object: source,
                    donor_object: donor,
                }
            }
            EffectInstanceKey::Emblem(emblem) | EffectInstanceKey::EmblemStatic { emblem, .. } => {
                EffectiveAbilityOrigin::EmblemGrant { effect, emblem }
            }
            EffectInstanceKey::AbilitySticker { object, .. }
            | EffectInstanceKey::PtSticker { object, .. } => EffectiveAbilityOrigin::StickerGrant {
                effect,
                source_object: object,
            },
            EffectInstanceKey::Static { source, .. }
            | EffectInstanceKey::PrintedKeyword { source, .. } => {
                EffectiveAbilityOrigin::ContinuousEffect {
                    effect,
                    source_object: Some(source),
                    duration: None,
                }
            }
            EffectInstanceKey::Resolved(id) => {
                if let Some(resolved) = self.characteristic_state().resolved_effect(id) {
                    let duration = resolved.duration.clone();
                    if matches!(
                        duration,
                        ResolvedDuration::NoStatedDuration | ResolvedDuration::Perpetually
                    ) {
                        EffectiveAbilityOrigin::ContinuousEffect {
                            effect,
                            source_object: None,
                            duration: Some(duration),
                        }
                    } else {
                        EffectiveAbilityOrigin::TemporaryGrant {
                            effect,
                            source_object: None,
                            creator_stack_entry: Some(resolved.creator),
                            duration,
                        }
                    }
                } else {
                    EffectiveAbilityOrigin::ContinuousEffect {
                        effect,
                        source_object: None,
                        duration: None,
                    }
                }
            }
            EffectInstanceKey::TemporaryStatic(id) => {
                if let Some(temp) = self.characteristic_state().temporary_statics.get(&id) {
                    EffectiveAbilityOrigin::TemporaryGrant {
                        effect,
                        source_object: temp.source_object,
                        creator_stack_entry: None,
                        duration: temp.duration.clone(),
                    }
                } else {
                    EffectiveAbilityOrigin::ContinuousEffect {
                        effect,
                        source_object: None,
                        duration: None,
                    }
                }
            }
        }
    }

    fn effective_selected_cost(
        &self,
        evaluated: &EvaluatedCharacteristics,
        current: &ObjectCharacteristics,
        ability: &ActivatedAbility,
        terms: &ActivationTerms,
        actor: SeatId,
    ) -> bool {
        if ability.source_cost.uses_selected_cost_origin()
            || terms
                .extra_costs
                .iter()
                .any(crate::activated::ExtraActivationCost::uses_selected_objects)
        {
            return true;
        }
        let minimum = ability.body.permanent_target_bounds().map_or_else(
            || {
                usize::from(
                    !matches!(*ability.body.target, BodyTarget::None)
                        && !ability.body.is_up_to_one_target(),
                )
            },
            |(min, _)| min,
        );
        if self
            .activation_extra_costs(
                actor,
                evaluated,
                current,
                ability,
                minimum,
                terms.extra_costs.clone(),
            )
            .is_ok_and(|costs| {
                costs
                    .iter()
                    .any(crate::activated::ExtraActivationCost::uses_selected_objects)
            })
        {
            return true;
        }
        if (ability.body.is_up_to_one_target()
            || ability.body.permanent_target_bounds() == Some((0, 1)))
            && self
                .activation_extra_costs(
                    actor,
                    evaluated,
                    current,
                    ability,
                    1,
                    terms.extra_costs.clone(),
                )
                .is_ok_and(|costs| {
                    costs
                        .iter()
                        .any(crate::activated::ExtraActivationCost::uses_selected_objects)
                })
        {
            return true;
        }
        false
    }

    /// Build a single engine-owned [`EffectiveAbility`] for `id` on `current`.
    #[must_use]
    pub fn effective_ability(
        &self,
        evaluated: &EvaluatedCharacteristics,
        current: &ObjectCharacteristics,
        id: EffectiveAbilityId,
        viewer: Option<SeatId>,
        is_face_down: bool,
    ) -> Option<EffectiveAbility> {
        if !current.has_effective_ability(id) {
            return None;
        }
        let visible_text = !is_face_down;
        let actor = viewer.or(current.controller).unwrap_or(current.owner);
        let table = &current.printed_text.activation_tables;
        let oracle_for = |kind| {
            visible_text
                .then(|| table.oracle_text.get(&kind).map(ToString::to_string))
                .flatten()
        };
        let face_down_role = |ability_id| match ability_id {
            EffectiveAbilityId::Mana(_) => "Mana ability",
            EffectiveAbilityId::Activated(_) => "Activated ability",
            EffectiveAbilityId::Triggered(_) => "Triggered ability",
            EffectiveAbilityId::Continuous(_) => "Static ability",
        };
        match id {
            EffectiveAbilityId::Mana(reference) => {
                let origin = match reference {
                    ManaAbilityRef::Printed(_) | ManaAbilityRef::PayLifeRule(_) => {
                        EffectiveAbilityOrigin::Printed
                    }
                    ManaAbilityRef::BasicLand(_) => EffectiveAbilityOrigin::Intrinsic,
                    ManaAbilityRef::GrantedAnyColor(key)
                    | ManaAbilityRef::GrantedFixedColor(key, _)
                    | ManaAbilityRef::Inherited(key) => self.resolve_effect_origin(key),
                    ManaAbilityRef::Emblem(emblem, _) => EffectiveAbilityOrigin::EmblemGrant {
                        effect: EffectInstanceKey::Emblem(emblem),
                        emblem,
                    },
                };
                let oracle_text = match reference {
                    ManaAbilityRef::Printed(mana_id) => {
                        oracle_for(PrintedAbilityKind::Mana(mana_id))
                    }
                    ManaAbilityRef::PayLifeRule(static_id) => {
                        oracle_for(PrintedAbilityKind::Continuous(static_id))
                    }
                    _ => None,
                };
                let output = current
                    .mana_output(reference)
                    .map(std::borrow::Cow::into_owned);
                let input = if visible_text {
                    output.as_ref().map(|out| EffectiveAbilityInput {
                        zones: vec![EffectiveAbilityZone::Battlefield],
                        taps_source: out.taps_source(),
                        chosen_x: false,
                        loyalty_x: false,
                        needs_target: false,
                        multiple_targets: false,
                        selected_cost: false,
                        sorcery_speed: false,
                        once_per_turn: false,
                        max_per_turn: None,
                        allow_non_controller_activation: false,
                    })
                } else {
                    None
                };
                let base_label = if is_face_down {
                    face_down_role(id).into()
                } else {
                    current.effective_ability_label(id)
                };
                Some(EffectiveAbility {
                    id,
                    source: current.object,
                    kind: EffectiveAbilityKind::Mana,
                    origin,
                    display: EffectiveAbilityDisplay {
                        base_label,
                        oracle_text,
                        loyalty_prefix: None,
                    },
                    input,
                    exhausted: false,
                    details: EffectiveAbilityDetails::Mana {
                        output: output.map(Box::new),
                    },
                })
            }
            EffectiveAbilityId::Activated(key) => {
                if key.is_deploy_creature() {
                    let terms = current.activation_terms(key.ability_id(), None);
                    return Some(EffectiveAbility {
                        id,
                        source: current.object,
                        kind: EffectiveAbilityKind::Activated,
                        origin: EffectiveAbilityOrigin::VariantRule,
                        display: EffectiveAbilityDisplay {
                            base_label: "{T}: Deploy to teammate".into(),
                            oracle_text: None,
                            loyalty_prefix: None,
                        },
                        input: Some(EffectiveAbilityInput {
                            zones: vec![EffectiveAbilityZone::Battlefield],
                            taps_source: true,
                            chosen_x: false,
                            loyalty_x: false,
                            needs_target: true,
                            multiple_targets: false,
                            selected_cost: false,
                            sorcery_speed: true,
                            once_per_turn: false,
                            max_per_turn: None,
                            allow_non_controller_activation: false,
                        }),
                        exhausted: false,
                        details: EffectiveAbilityDetails::Activated {
                            definition: None,
                            terms: Box::new(terms),
                            power_up_cost: None,
                            exhausted: false,
                            class_level_unavailable: false,
                        },
                    });
                }
                let (definition, terms, origin) = match key {
                    ActivatedAbilityKey::Printed(ab_id) => {
                        let def = current
                            .printed_text
                            .activated
                            .iter()
                            .find(|a| a.id == ab_id)
                            .cloned();
                        let terms = current.activation_terms(ab_id, None);
                        (def, terms, EffectiveAbilityOrigin::Printed)
                    }
                    ActivatedAbilityKey::Granted { effect, ability } => {
                        let def = current.granted_activated.get(&effect).cloned();
                        let terms = current.activation_terms(ability, Some(effect));
                        let origin = self.resolve_effect_origin(effect);
                        (def, terms, origin)
                    }
                };
                let kind = classify_activated_kind(definition.as_ref());
                let loyalty_prefix = if terms.variable_loyalty {
                    Some(EffectiveLoyaltyPrefix::VariableNegX)
                } else {
                    terms.loyalty.map(EffectiveLoyaltyPrefix::Fixed)
                };
                let power_up_cost = if current.zone == ObjectZone::Battlefield
                    && terms.restriction == Some(ActivationRestriction::PowerUp)
                {
                    definition
                        .as_ref()
                        .map(|def| self.power_up_mana_cost(current.object, &def.mana_cost))
                } else {
                    None
                };
                let ability_exhausted =
                    self.activation_exhausted(current, key.ability_id(), &terms);
                let class_level_unavailable = current.zone == ObjectZone::Battlefield
                    && definition
                        .as_ref()
                        .and_then(class_target_level)
                        .is_some_and(|target| {
                            target != self.class_level(current.object).saturating_add(1)
                        });
                let exhausted = ability_exhausted || class_level_unavailable;
                let restriction = terms.restriction.as_ref();
                let show_input = visible_text || key.is_granted();
                let input = show_input
                    .then(|| {
                        definition.as_ref().map(|ab| EffectiveAbilityInput {
                            zones: activation_zones(ab.source_cost, restriction),
                            taps_source: ab.source_cost.taps_source(),
                            chosen_x: terms.x_mana_symbols > 0
                                || ab.source_cost.uses_chosen_x()
                                || terms.extra_costs.iter().any(|c| c.uses_chosen_x()),
                            loyalty_x: terms.variable_loyalty,
                            needs_target: !matches!(*ab.body.target, BodyTarget::None),
                            multiple_targets: matches!(*ab.body.target, BodyTarget::MultiTarget(_))
                                || ab.body.permanent_target_bounds().is_some()
                                || ab.body.graveyard_target_bounds().is_some(),
                            selected_cost: self
                                .effective_selected_cost(evaluated, current, ab, &terms, actor),
                            sorcery_speed: restriction.is_some_and(is_sorcery_speed_restriction),
                            once_per_turn: restriction
                                .is_some_and(ActivationRestriction::has_once_each_turn),
                            max_per_turn: restriction.and_then(ActivationRestriction::max_per_turn),
                            allow_non_controller_activation: activation_allows_non_controller(
                                restriction,
                            ),
                        })
                    })
                    .flatten();
                let base_label = if is_face_down && !key.is_granted() {
                    face_down_role(id).into()
                } else {
                    current.effective_ability_label(id)
                };
                let oracle_text = visible_text
                    .then(|| terms.oracle_text.as_deref().map(str::to_owned))
                    .flatten();
                Some(EffectiveAbility {
                    id,
                    source: current.object,
                    kind,
                    origin,
                    display: EffectiveAbilityDisplay {
                        base_label,
                        oracle_text,
                        loyalty_prefix,
                    },
                    input,
                    exhausted,
                    details: EffectiveAbilityDetails::Activated {
                        definition: definition.map(Box::new),
                        terms: Box::new(terms),
                        power_up_cost,
                        exhausted: ability_exhausted,
                        class_level_unavailable,
                    },
                })
            }
            EffectiveAbilityId::Triggered(key) => {
                let (definition, origin, oracle_text) = match key {
                    TriggeredAbilityKey::Printed(trig_id) => {
                        let def = current
                            .printed_text
                            .triggered
                            .iter()
                            .find(|t| t.id == trig_id)
                            .cloned();
                        (
                            def,
                            EffectiveAbilityOrigin::Printed,
                            oracle_for(PrintedAbilityKind::Triggered(trig_id)),
                        )
                    }
                    TriggeredAbilityKey::Granted {
                        effect, ordinal, ..
                    } => {
                        let def = current
                            .granted_triggers
                            .get(&effect)
                            .and_then(|list| list.get(ordinal))
                            .cloned();
                        (def, self.resolve_effect_origin(effect), None)
                    }
                };
                let base_label = if is_face_down {
                    face_down_role(id).into()
                } else {
                    current.effective_ability_label(id)
                };
                Some(EffectiveAbility {
                    id,
                    source: current.object,
                    kind: EffectiveAbilityKind::Triggered,
                    origin,
                    display: EffectiveAbilityDisplay {
                        base_label,
                        oracle_text,
                        loyalty_prefix: None,
                    },
                    input: None,
                    exhausted: false,
                    details: EffectiveAbilityDetails::Triggered {
                        definition: definition.map(Box::new),
                    },
                })
            }
            EffectiveAbilityId::Continuous(static_id) => {
                let definition = current
                    .printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&current.printed_text.additional_battlefield_abilities)
                    .find(|rule| rule.id() == static_id)
                    .cloned();
                let origin = if let Some(&effect) = current.granted_static_origins.get(&static_id) {
                    self.resolve_effect_origin(effect)
                } else if super::world_eval::is_granted_static_id(static_id) {
                    EffectiveAbilityOrigin::ContinuousEffect {
                        effect: EffectInstanceKey::Static {
                            source: current.object,
                            ability: static_id,
                        },
                        source_object: Some(current.object),
                        duration: None,
                    }
                } else {
                    EffectiveAbilityOrigin::Printed
                };
                let base_label = if is_face_down {
                    face_down_role(id).into()
                } else {
                    current.effective_ability_label(id)
                };
                let oracle_text = if origin.is_printed() {
                    oracle_for(PrintedAbilityKind::Continuous(static_id))
                } else {
                    None
                };
                Some(EffectiveAbility {
                    id,
                    source: current.object,
                    kind: EffectiveAbilityKind::Continuous,
                    origin,
                    display: EffectiveAbilityDisplay {
                        base_label,
                        oracle_text,
                        loyalty_prefix: None,
                    },
                    input: None,
                    exhausted: false,
                    details: EffectiveAbilityDetails::Continuous {
                        definition: definition.map(Box::new),
                    },
                })
            }
        }
    }

    /// Return all effective abilities currently on `current` in deterministic order,
    /// unifying printed and granted abilities across mana, activated, triggered, and continuous families.
    #[must_use]
    pub fn effective_abilities(
        &self,
        evaluated: &EvaluatedCharacteristics,
        current: &ObjectCharacteristics,
        viewer: Option<SeatId>,
        is_face_down: bool,
    ) -> Vec<EffectiveAbility> {
        current
            .effective_ability_ids()
            .into_iter()
            .filter_map(|id| self.effective_ability(evaluated, current, id, viewer, is_face_down))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        characteristics::{
            ControllerSelector, PermanentSelector, StaticContinuousAbility, StaticPart, StaticParts,
        },
        combat::CombatRules,
        effects::{EffectWindow, SeedCard},
        land::LandType,
        mana::{ManaAbility, ManaAbilityId},
        object_identity::{CardId, ObjectDestination},
        program::{
            ExecutableBody, ObjectFilter, Program, TriggerEvent, TriggerGrouping, TriggerSpec,
            TriggeredAbility, TriggeredAbilityId,
        },
        setup::{GameSeed, StartingLife},
        toolbox::MutateObjectSpec,
        variants::TableVariant,
    };
    use std::{
        collections::{BTreeMap, BTreeSet},
        sync::Arc,
    };

    fn test_window(cards: Vec<(u64, SeatId, ObjectDestination, Program)>) -> EffectWindow {
        let mut seed_cards = Vec::new();
        let mut bf_order = Vec::new();
        for (id, owner, destination, program) in cards {
            if matches!(destination, ObjectDestination::Battlefield { .. }) {
                bf_order.push(CardId(id));
            }
            seed_cards.push(SeedCard {
                card: CardId(id),
                owner,
                destination,
                program,
            });
        }
        let vocabulary = Arc::new(
            spellwake_contracts::creature_types::CreatureTypeVocabulary::new(
                "effective-ability-test".into(),
                [0u8; 32],
                vec!["Bear".into(), "Elf".into()],
            )
            .expect("vocab"),
        );
        EffectWindow::new(GameSeed {
            seats: vec![SeatId(0), SeatId(1)],
            active: SeatId(0),
            combat_rules: CombatRules::UnrestrictedFreeForAll,
            cards: seed_cards,
            initial_battlefield_order: bf_order,
            initial_world_cohorts: Vec::new(),
            mana: Vec::new(),
            life: vec![
                StartingLife {
                    player: SeatId(0),
                    total: 20.into(),
                },
                StartingLife {
                    player: SeatId(1),
                    total: 20.into(),
                },
            ],
            creature_vocabulary: vocabulary,
            name_rules: Arc::new(spellwake_contracts::names::NameRules::literal_names()),
            table_variant: TableVariant::StandardFfa,
            seat_teams: BTreeMap::new(),
            range_of_influence: None,
            planechase: None,
            archenemy: None,
            emperor: None,
            kingdoms: None,
        })
        .expect("effect window setup")
    }

    #[test]
    fn effective_abilities_unify_all_families_origins_and_class_exhaustion() {
        let mut class_card = Program::enchantment(None);
        let lv2 = ActivatedAbility {
            id: ActivatedAbilityId(1),
            mana_cost: ManaCost::free(),
            source_cost: SourceCost::None,
            body: ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::MutateObject(Box::new(
                    MutateObjectSpec::advance_class_level(2),
                ))],
            ),
        };
        let lv3 = ActivatedAbility {
            id: ActivatedAbilityId(2),
            mana_cost: ManaCost::free(),
            source_cost: SourceCost::None,
            body: ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::MutateObject(Box::new(
                    MutateObjectSpec::advance_class_level(3),
                ))],
            ),
        };
        class_card.activated.push(lv2);
        class_card.activated.push(lv3);
        class_card.mana.push(ManaAbility {
            id: ManaAbilityId(5),
            output: ManaOutput::Fixed([(ManaType::Green, 1.into())].into()),
        });
        class_card.triggered.push(TriggeredAbility {
            id: TriggeredAbilityId(6),
            condition: TriggerSpec::new(TriggerEvent::LeavesBattlefield {
                subject: ObjectFilter::self_object(),
            }),
            grouping: TriggerGrouping::EachOccurrence,
            body: ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::DrawCards(Box::new(
                    crate::toolbox::DrawCardsSpec::simple(
                        crate::toolbox::PlayerSelector::Resolving(
                            crate::program::ResolvingPlayer::Controller,
                        ),
                        crate::program::ValueExpr::literal(1),
                    ),
                ))],
            ),
        });
        let granted_trig = TriggeredAbility {
            id: TriggeredAbilityId(88),
            condition: TriggerSpec::new(TriggerEvent::LeavesBattlefield {
                subject: ObjectFilter::self_object(),
            }),
            grouping: TriggerGrouping::EachOccurrence,
            body: ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::DrawCards(Box::new(
                    crate::toolbox::DrawCardsSpec::simple(
                        crate::toolbox::PlayerSelector::Resolving(
                            crate::program::ResolvingPlayer::Controller,
                        ),
                        crate::program::ValueExpr::literal(1),
                    ),
                ))],
            ),
        };
        class_card.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
            id: StaticAbilityId(9),
            selector: PermanentSelector {
                controller: ControllerSelector::SourceItself,
                ..Default::default()
            },
            parts: StaticParts(vec![
                StaticPart::GrantAnyColorMana,
                StaticPart::GrantTrigger(Box::new(granted_trig)),
            ]),
        }));

        let forest = Program::land(BTreeSet::from([LandType::Forest]), vec![]);
        let board = ObjectDestination::Battlefield {
            controller: SeatId(0),
        };
        let window = test_window(vec![
            (1, SeatId(0), board, class_card),
            (2, SeatId(0), board, forest),
        ]);
        let evaluated = window.evaluated_characteristics_shared().unwrap();

        let class_obj = window.window().cards().current_identity(CardId(1)).unwrap();
        let list = window.effective_abilities(
            &evaluated,
            evaluated.get(class_obj).unwrap(),
            Some(SeatId(0)),
            false,
        );
        // Printed mana + granted any-color mana + 2 class activated + printed trigger + granted trigger + static
        assert!(list.iter().any(|a| {
            matches!(
                a.id,
                EffectiveAbilityId::Mana(ManaAbilityRef::Printed(ManaAbilityId(5)))
            ) && a.origin == EffectiveAbilityOrigin::Printed
        }));
        assert!(list.iter().any(|a| {
            matches!(
                a.id,
                EffectiveAbilityId::Mana(ManaAbilityRef::GrantedAnyColor(_))
            ) && a.origin.is_granted()
                && a.display.base_label == "{T}: Add one mana of any color."
        }));
        let ab_lv2 = list
            .iter()
            .find(|a| {
                a.id == EffectiveAbilityId::Activated(ActivatedAbilityKey::Printed(
                    ActivatedAbilityId(1),
                ))
            })
            .unwrap();
        let ab_lv3 = list
            .iter()
            .find(|a| {
                a.id == EffectiveAbilityId::Activated(ActivatedAbilityKey::Printed(
                    ActivatedAbilityId(2),
                ))
            })
            .unwrap();
        assert!(!ab_lv2.exhausted, "level 2 is available from level 1");
        assert!(ab_lv3.exhausted, "level 3 is unavailable at level 1");
        assert!(list.iter().any(|a| {
            matches!(
                a.id,
                EffectiveAbilityId::Triggered(TriggeredAbilityKey::Granted {
                    ability: TriggeredAbilityId(88),
                    ..
                })
            ) && a.origin.is_granted()
        }));
        assert!(list.iter().any(|a| {
            a.id == EffectiveAbilityId::Continuous(StaticAbilityId(9))
                && a.origin == EffectiveAbilityOrigin::Printed
        }));

        let forest_obj = window.window().cards().current_identity(CardId(2)).unwrap();
        let forest_list = window.effective_abilities(
            &evaluated,
            evaluated.get(forest_obj).unwrap(),
            Some(SeatId(0)),
            false,
        );
        assert_eq!(forest_list.len(), 1);
        assert_eq!(forest_list[0].origin, EffectiveAbilityOrigin::Intrinsic);
        assert_eq!(forest_list[0].display.base_label, "{T}: Add {G}.");
    }
}
