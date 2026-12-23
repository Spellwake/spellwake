//! Immutable physical provenance and guarded printed descriptions for player views.
//! This adapter supplies descriptions only; projection owns visibility and values.
use super::*;
use spellwake_engine::{
    characteristics::ObjectCharacteristics,
    object_identity::GameObject,
    occurrence::{ExecutionBindings, WaitingInstance},
    program::{ExecutableBody, Program},
    stack_window::{StackEntry, StackKind},
    token::TokenEntryPreview,
};

/// Game-scoped immutable descriptions borrowed from an accepted Initial and source.
/// Native roles are labeled as roles, never reconstructed English ability text.
/// Unknown copiable definitions fail rather than receiving a guessed card record.
pub struct NativeImmutableDisplay<'a> {
    programs: &'a NativeProgramSource,
    provenance: &'a NativeInitialProvenance,
    context: spellwake_engine::game::GameContext,
}
impl<'a> NativeImmutableDisplay<'a> {
    /// Compose the exact frozen rules source and physical Initial provenance.
    /// The projector independently checks the resulting game and rules context.
    /// This constructor is not admission, participant Auth or card qualification.
    ///
    /// # Errors
    /// Rejects an invalid retained release/profile or native source context.
    pub fn new(
        programs: &'a NativeProgramSource,
        provenance: &'a NativeInitialProvenance,
    ) -> Result<Self, NativeInitialError> {
        Ok(Self {
            programs,
            provenance,
            context: provenance.display_context(programs)?,
        })
    }
    fn description(
        &self,
        definition: &Program,
    ) -> Result<crate::player_wire::PlayerCharacteristics, NativeProjectionError> {
        if let Some(overlay) = self.provenance.overlay() {
            if let Some(printed) = overlay
                .printed_card(definition)
                .map_err(NativeProjectionError::metadata)?
            {
                return Ok(printed);
            }
            if let Some(token) = overlay
                .token_description(definition, &self.programs.vocabulary)
                .map_err(NativeProjectionError::metadata)?
            {
                return Ok(token);
            }
        }
        if let Some(printed) = self
            .programs
            .printed_card(definition)
            .map_err(NativeProjectionError::metadata)?
        {
            return Ok(printed.characteristics().clone());
        }
        self.programs
            .token_description(definition)
            .map_err(NativeProjectionError::metadata)?
            .ok_or(NativeProjectionError::MissingDisplay)
    }
}
impl NativeDisplaySource for NativeImmutableDisplay<'_> {
    fn context(&self) -> &spellwake_engine::game::GameContext {
        &self.context
    }
    fn scope(&self) -> NativeDisplayScope {
        let (game_id, context_id) = self.provenance.scope();
        NativeDisplayScope::Game {
            game_id,
            context_id,
        }
    }
    fn object(
        &self,
        object: &GameObject,
        definition: &Program,
    ) -> Result<NativeObjectDisplay, NativeProjectionError> {
        #[cfg(debug_assertions)]
        if let Some(origin) = object.developer_printing() {
            return Ok(NativeObjectDisplay {
                definition_id: Some(Uuid::from_bytes(origin.definition)),
                printing_id: Some(Uuid::from_bytes(origin.printing)),
                custom_card_revision_id: None,
                characteristics: self.description(definition)?,
            });
        }
        // A conjured card has an engine identity and no original deck slot.
        // The projector has already authorized this face for the viewer.
        if object.was_conjured() {
            return Ok(NativeObjectDisplay {
                definition_id: None,
                printing_id: None,
                custom_card_revision_id: None,
                characteristics: self.description(definition)?,
            });
        }
        let physical = self.provenance.physical_card(object);
        // A physical card lacking its retained source is corruption, not a token.
        // Shared planar and scheme cards belong to the pinned catalogue, outside player decks.
        if object.zone() == spellwake_engine::object_identity::ObjectZone::Command
            && (definition.has_type(spellwake_engine::program::CardType::Plane)
                || definition.has_type(spellwake_engine::program::CardType::Phenomenon)
                || definition.has_type(spellwake_engine::program::CardType::Scheme))
            && physical.is_none()
        {
            return Ok(NativeObjectDisplay {
                definition_id: None,
                printing_id: None,
                custom_card_revision_id: None,
                characteristics: self.description(definition)?,
            });
        }
        if object.card_id().is_some() && physical.is_none() {
            return Err(NativeProjectionError::MissingDisplay);
        }
        // Tie-break functional reprints by physical custom card revision before falling back.
        let characteristics = if let Some(NativePhysicalCardSource::Custom(custom_entry)) =
            physical.as_ref()
            && let Some(overlay) = self.provenance.overlay()
            && let Some(exact) = overlay
                .printed_card_for_revision(custom_entry.custom_card_revision_id, definition)
                .map_err(NativeProjectionError::metadata)?
        {
            exact
        } else {
            match self.description(definition) {
                Ok(characteristics) => characteristics,
                // Allow physical cards with modified copiable values (e.g. Clones) AND named
                // token copies with modified stats/subtypes (e.g. Offspring 1/1 copies, Embalm,
                // Eternalize, Squad) to synthesize display characteristics instead of bricking
                // projection with MissingDisplay (nameless foreign tokens still fail closed).
                Err(NativeProjectionError::MissingDisplay)
                    if physical.is_some() || !definition.names.is_empty() =>
                {
                    token_display::describe_copy_program(definition, &self.programs.vocabulary)
                        .map_err(|_| NativeProjectionError::MissingDisplay)?
                }
                Err(err) => return Err(err),
            }
        };
        Ok(NativeObjectDisplay {
            definition_id: physical
                .as_ref()
                .and_then(NativePhysicalCardSource::definition_id),
            printing_id: physical
                .as_ref()
                .and_then(NativePhysicalCardSource::printing_id),
            custom_card_revision_id: physical
                .as_ref()
                .and_then(NativePhysicalCardSource::custom_card_revision_id),
            characteristics,
        })
    }
    fn ability(
        &self,
        _: &GameObject,
        _: &ObjectCharacteristics,
        ability: NativeAbilityReference,
    ) -> Result<String, NativeProjectionError> {
        use spellwake_engine::mana::{ManaAbilityRef, ManaType};
        // Basic land type abilities are intrinsic. There may be no printed
        // text at all, and a type can be acquired during play.
        if let NativeAbilityReference::Mana(reference) = ability {
            let kind = match reference {
                ManaAbilityRef::BasicLand(land) => Some(land.mana_type()),
                ManaAbilityRef::GrantedFixedColor(_, color) => Some(color),
                ManaAbilityRef::GrantedAnyColor(_) => {
                    return Ok("{T}: Add one mana of any color.".into());
                }
                _ => None,
            };
            if let Some(kind) = kind {
                let symbol = match kind {
                    ManaType::White => "W",
                    ManaType::Blue => "U",
                    ManaType::Black => "B",
                    ManaType::Red => "R",
                    ManaType::Green => "G",
                    ManaType::Colourless => "C",
                };
                return Ok(format!("{{T}}: Add {{{symbol}}}."));
            }
        }
        Ok(match ability {
            NativeAbilityReference::Mana(_) => "Mana ability",
            NativeAbilityReference::Activated(_) => "Activated ability",
            NativeAbilityReference::Triggered(_) => "Triggered ability",
            NativeAbilityReference::Continuous(_) => "Static ability",
        }
        .into())
    }
    fn stack(
        &self,
        entry: &StackEntry,
        _: Option<&ExecutableBody>,
        _: Option<&ExecutionBindings>,
    ) -> Result<String, NativeProjectionError> {
        Ok(match entry.kind() {
            StackKind::CardSpell(_) => "Card spell",
            StackKind::Speed => "Increase speed",
            StackKind::Monarch => "Monarch ability",
            StackKind::DelayedCopy { .. } => "Delayed triggered ability",
            StackKind::Emblem { .. } => "Emblem ability",
            StackKind::SpellCopy { .. } => "Spell copy",
            StackKind::ActivatedAbility { .. } => "Activated ability",
            StackKind::TriggeredAbility { .. } => "Triggered ability",
        }
        .into())
    }
    fn token_preview(&self, preview: &TokenEntryPreview) -> Result<String, NativeProjectionError> {
        // This is an ordering role, not an allocated object or a printing claim.
        Ok(self.description(&preview.definition)?.name)
    }
    fn trigger(&self, _: &WaitingInstance) -> Result<String, NativeProjectionError> {
        Ok("Triggered ability".into())
    }
    fn prevention_attempt(
        &self,
        attempt: &spellwake_engine::effects::DamageAllocationDomain,
    ) -> Result<String, NativeProjectionError> {
        // Only the permitted occurrence amount is rendered, never retained IDs.
        Ok(format!("{} damage", String::from(attempt.amount().clone())))
    }
}
