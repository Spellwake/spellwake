//! Literal creation templates with name provenance (CR 111.3, 111.4 and 612.2a).
//! Program remains the sole characteristic/capability definition. Materialized
//! objects own that Program; the template's name source is instruction semantics.
use crate::{
    characteristics::CreatureTypeTextChange,
    land::LandType,
    program::{DefinitionError, Program},
};
use spellwake_contracts::{
    creature_types::{CreatureTypeId, CreatureTypeVocabulary},
    names::{EnglishCardName, NameDefinitionError, ObjectNames},
};
use std::collections::BTreeSet;
#[cfg(test)]
mod tests;

/// Players who create each literal group in a simultaneous instruction.
/// The current participant model is free-for-all; teams and targeted recipients
/// require their own represented relationship/operand contracts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenRecipients {
    CombatDamageSourceController,
    /// Last known controller of the target this resolution exiled.
    ExiledTargetController,
    /// Controller of the legal target before this spell attempts to destroy it.
    RememberedTargetController,
    Controller,
    EachPlayer,
    EachOpponent,
    /// A single resolving participant (such as target player, target opponent, or target permanent's controller).
    Player(crate::program::ResolvingPlayer),
    /// Each controller of a permanent destroyed/moved by the preceding group destruction/move instruction.
    DestroyedPermanentControllers,
}

/// The ordered resolution phases of a multiplayer token offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemptingTokenPhase {
    Initial,
    Opponents,
    Reward,
}

/// Copiable token sizing. A value may be fixed at creation or track a permanent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenSize {
    /// Evaluate once while resolving the creating effect.
    AtCreation(crate::program::ValueExpr),
    /// Evaluate independent power and toughness expressions once while resolving the creating effect.
    AtCreationPair {
        power: Box<crate::program::ValueExpr>,
        toughness: Box<crate::program::ValueExpr>,
    },
    /// Continually read counters on the exact source of the creating ability.
    AbilitySourceCounters(crate::effects::CounterKind),
}

/// Which defending player or planeswalker an attacking token or token copy may attack.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AttackingDefenderScope {
    #[default]
    AnyLegal,
    Player(crate::program::ResolvingPlayer),
    PlayerOrTheirPlaneswalker(crate::program::ResolvingPlayer),
    /// CR 509.4b: Put the token onto the battlefield blocking the resolving spell/ability's target
    /// attacking creature (bypassing declare-blockers restrictions).
    BlockingTarget,
    /// CR 509.4b: Put the token onto the battlefield blocking the triggering attacking creature.
    BlockingTriggerSubject,
}

/// One authored group; every group in a CreateTokens instruction enters together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenCreation {
    /// Initial tapped status specified by the creating effect. It is not copiable.
    pub enters_tapped: bool,
    pub definition: TokenDefinition,
    pub amount: crate::program::ValueExpr,
    /// A size expression that overrides the template's base power and toughness.
    pub base_size: Option<TokenSize>,
    pub recipients: TokenRecipients,
    /// When `Some`, tokens in this group enter tapped and attacking according to the scope.
    pub attacking_defender: Option<AttackingDefenderScope>,
}
impl TokenCreation {
    /// Create one token for the resolving controller through the batch mechanism.
    pub fn one(definition: TokenDefinition) -> Self {
        Self {
            definition,
            amount: crate::program::ValueExpr::Literal(1.into()),
            base_size: None,
            enters_tapped: false,
            recipients: TokenRecipients::Controller,
            attacking_defender: None,
        }
    }
}

/// Ephemeral coordinate in one bound creation instruction, never an ObjectId.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct TokenBatchMember(usize);
impl TokenBatchMember {
    /// Construct a requested coordinate; the issued frame validates membership.
    pub fn new(ordinal: usize) -> Self {
        Self(ordinal)
    }
    pub fn ordinal(self) -> usize {
        self.0
    }
}

/// Owned creation preview. No actual incarnation has been allocated yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenEntryPreview {
    pub enters_tapped: bool,
    pub member: TokenBatchMember,
    pub creator: crate::priority::SeatId,
    pub definition: Program,
}

/// One pre-entry decision for a token preview, before any token is created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenEntryChoiceFrame {
    pub(crate) revision: u64,
    pub(crate) chooser: crate::priority::SeatId,
    pub(crate) member: TokenBatchMember,
    pub(crate) preview: Box<TokenEntryPreview>,
    pub(crate) rule: crate::land::EntryTap,
    pub(crate) eligible_reveals: Vec<crate::object_identity::ObjectId>,
    pub(crate) card_names: Option<std::sync::Arc<crate::land::NonlandCardNames>>,
}
impl TokenEntryChoiceFrame {
    pub fn card_names(&self) -> &[spellwake_contracts::names::EnglishCardName] {
        self.card_names
            .as_ref()
            .map_or(&[], |names| names.options())
    }

    /// Before the public name vocabulary, token choices indexed only the template.
    pub fn legacy_card_name_index(
        &self,
        index: crate::land::CardNameIndex,
    ) -> Option<crate::land::CardNameIndex> {
        let name = self.preview.definition.nonland_card_names()?.get(index)?;
        self.card_names()
            .binary_search(name)
            .ok()
            .map(crate::land::CardNameIndex)
    }

    /// Revision at which this preview was issued.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// The controller who makes this token's entry decision.
    pub fn chooser(&self) -> crate::priority::SeatId {
        self.chooser
    }
    /// Stable coordinate within the current simultaneous token batch.
    pub fn member(&self) -> TokenBatchMember {
        self.member
    }
    /// Complete authored preview of this pending token.
    pub fn preview(&self) -> &TokenEntryPreview {
        &self.preview
    }
    /// The entry rule defining the available decision.
    pub fn rule(&self) -> crate::land::EntryTap {
        self.rule
    }
    /// The chooser's private hand-card domain for an optional reveal.
    pub fn eligible_reveals(&self) -> &[crate::object_identity::ObjectId] {
        &self.eligible_reveals
    }
}

/// A pending Aura token’s non-targeted attachment decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenAuraChoiceFrame {
    pub(crate) revision: u64,
    pub(crate) chooser: crate::priority::SeatId,
    pub(crate) preview: Box<TokenEntryPreview>,
    pub(crate) domain: Vec<crate::targets::TargetRef>,
}

impl TokenAuraChoiceFrame {
    /// Revision at which the Aura preview and its attachment choices were issued.
    pub fn revision(&self) -> u64 {
        self.revision
    }
    /// The Aura’s controller as it enters.
    pub fn chooser(&self) -> crate::priority::SeatId {
        self.chooser
    }
    /// The token that will enter attached.
    pub fn preview(&self) -> &TokenEntryPreview {
        &self.preview
    }
    /// The currently legal permanents or players to attach to.
    pub fn domain(&self) -> &[crate::targets::TargetRef] {
        &self.domain
    }
}

/// An untargeted choice of who or what one token attacks as its entire batch enters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenDefenderFrame {
    pub(crate) revision: u64,
    pub(crate) entry: crate::stack_window::StackEntryId,
    pub(crate) instruction: usize,
    pub(crate) member: TokenBatchMember,
    pub(crate) chooser: crate::priority::SeatId,
    pub(crate) defenders:
        std::collections::BTreeMap<crate::targets::TargetRef, crate::priority::SeatId>,
}
impl TokenDefenderFrame {
    pub fn chooser(&self) -> crate::priority::SeatId {
        self.chooser
    }
    pub fn member(&self) -> TokenBatchMember {
        self.member
    }
    pub fn defenders(&self) -> impl Iterator<Item = crate::targets::TargetRef> + '_ {
        self.defenders.keys().copied()
    }
}

/// Executor-issued earliest-to-latest order for one APNAP player's newcomers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenTimestampOrder {
    pub(crate) revision: u64,
    pub(crate) entry: crate::stack_window::StackEntryId,
    pub(crate) instruction: usize,
    pub(crate) chooser: crate::priority::SeatId,
    pub(crate) members: Vec<TokenEntryPreview>,
}
impl TokenTimestampOrder {
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn entry(&self) -> crate::stack_window::StackEntryId {
        self.entry
    }
    pub fn instruction(&self) -> usize {
        self.instruction
    }
    pub fn chooser(&self) -> crate::priority::SeatId {
        self.chooser
    }
    pub fn members(&self) -> &[TokenEntryPreview] {
        &self.members
    }
}

/// Authored subtype words in name order, independent of set iteration order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TokenSubtype {
    Artifact(crate::program::ArtifactSubtype),
    Enchantment(crate::program::EnchantmentSubtype),
    Creature(CreatureTypeId),
    Land(LandType),
    Supplemental(crate::program::SupplementalSubtype),
}
/// A specified proper name is never inferred from its spelling or suffix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenName {
    Specified(EnglishCardName),
    Default { ordered_subtypes: Vec<TokenSubtype> },
}
/// Immutable validated authored template. Its Program is nameless until birth.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenDefinition {
    program: Program,
    name: TokenName,
    use_source_chosen_color: bool,
    use_source_chosen_creature_type: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// Template admission or materialization failure, before any token is inserted.
pub enum TokenDefinitionError {
    Definition(DefinitionError),
    NotPermanent,
    TemplateHasNames,
    DuplicateSubtype,
    SubtypeCoverage,
    ForeignCreatureType,
    Name(NameDefinitionError),
}
impl TokenDefinition {
    /// Construct a literal template with one exact name source.
    ///
    /// # Errors
    /// Rejects invalid/nonpermanent Programs, pre-materialized names, duplicate
    /// or foreign subtype words and default lists not covering the Program sets.
    pub fn new(
        program: Program,
        name: TokenName,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<Self, TokenDefinitionError> {
        let value = Self {
            program,
            name,
            use_source_chosen_color: false,
            use_source_chosen_creature_type: false,
        };
        value.validate(vocabulary)?;
        Ok(value)
    }
    /// Inherit the color chosen as the creating source entered the battlefield.
    #[must_use]
    pub fn with_source_chosen_color(mut self, value: bool) -> Self {
        self.use_source_chosen_color = value;
        self
    }
    /// Inherit the creature type chosen as the creating source entered the battlefield.
    #[must_use]
    pub fn with_source_chosen_creature_type(mut self, value: bool) -> Self {
        self.use_source_chosen_creature_type = value;
        self
    }
    /// Whether this token inherits the creating source's chosen entry color.
    #[must_use]
    pub const fn uses_source_chosen_color(&self) -> bool {
        self.use_source_chosen_color
    }
    /// Whether this token inherits the creating source's chosen entry creature type.
    #[must_use]
    pub const fn uses_source_chosen_creature_type(&self) -> bool {
        self.use_source_chosen_creature_type
    }
    /// The immutable nameless template, before the creation-time name is applied.
    pub fn program(&self) -> &Program {
        &self.program
    }
    /// The authored name source, retained through future text-changing effects.
    pub fn name(&self) -> &TokenName {
        &self.name
    }
    /// Validate against the enclosing game's actual creature vocabulary.
    ///
    /// # Errors
    /// Returns the same definition/name/subtype errors as `new`.
    pub fn validate(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<(), TokenDefinitionError> {
        self.program
            .validate(vocabulary)
            .map_err(TokenDefinitionError::Definition)?;
        if self.program.permanent().is_none() {
            return Err(TokenDefinitionError::NotPermanent);
        }
        if !self.program.names.is_empty() {
            return Err(TokenDefinitionError::TemplateHasNames);
        }
        if let TokenName::Default { ordered_subtypes } = &self.name {
            let mut supplied = BTreeSet::new();
            for word in ordered_subtypes {
                if let TokenSubtype::Creature(value) = word
                    && vocabulary.label(*value).is_none()
                {
                    return Err(TokenDefinitionError::ForeignCreatureType);
                }
                if !supplied.insert(*word) {
                    return Err(TokenDefinitionError::DuplicateSubtype);
                }
            }
            let expected = self
                .program
                .creature_subtypes
                .iter()
                .copied()
                .map(TokenSubtype::Creature)
                .chain(
                    self.program
                        .artifact_subtypes
                        .iter()
                        .copied()
                        .map(TokenSubtype::Artifact),
                )
                .chain(
                    self.program
                        .enchantment_subtypes
                        .iter()
                        .copied()
                        .map(TokenSubtype::Enchantment),
                )
                .chain(
                    self.program
                        .land_subtypes
                        .iter()
                        .copied()
                        .map(TokenSubtype::Land),
                )
                .chain(
                    self.program
                        .supplemental_subtypes
                        .iter()
                        .copied()
                        .map(TokenSubtype::Supplemental),
                )
                .collect();
            if supplied != expected {
                return Err(TokenDefinitionError::SubtypeCoverage);
            }
        }
        Ok(())
    }
    /// Produce one independently owned baseline with its final singular name.
    ///
    /// # Errors
    /// Rejects a foreign vocabulary or invalid template; invalid generated name
    /// representation is returned as `Name` rather than silently substituted.
    pub fn materialize(
        &self,
        vocabulary: &CreatureTypeVocabulary,
    ) -> Result<Program, TokenDefinitionError> {
        self.materialize_with_source_choices(vocabulary, None, None)
    }
    /// Produce one independently owned baseline with its final singular name, applying any
    /// runtime-chosen color or creature type inherited from the creating source.
    ///
    /// # Errors
    /// Rejects a foreign vocabulary or invalid template; invalid generated name
    /// representation is returned as `Name` rather than silently substituted.
    pub fn materialize_with_source_choices(
        &self,
        vocabulary: &CreatureTypeVocabulary,
        chosen_color: Option<crate::characteristics::Color>,
        chosen_creature_type: Option<CreatureTypeId>,
    ) -> Result<Program, TokenDefinitionError> {
        self.validate(vocabulary)?;
        let mut program = self.program.clone();
        if self.use_source_chosen_color
            && let Some(color) = chosen_color
        {
            program
                .effect_defined_colors
                .get_or_insert_default()
                .insert(color);
        }
        let extra_ct = if self.use_source_chosen_creature_type {
            chosen_creature_type
        } else {
            None
        };
        if let Some(ct) = extra_ct {
            if vocabulary.label(ct).is_none() {
                return Err(TokenDefinitionError::ForeignCreatureType);
            }
            program.creature_subtypes.insert(ct);
        }
        let name = match &self.name {
            TokenName::Specified(name) => name.clone(),
            TokenName::Default { ordered_subtypes } => {
                let mut subtypes = ordered_subtypes.clone();
                if let Some(ct) = extra_ct {
                    let word = TokenSubtype::Creature(ct);
                    if !subtypes.contains(&word) {
                        subtypes.push(word);
                    }
                }
                let mut words = subtypes
                    .iter()
                    .map(|word| match word {
                        TokenSubtype::Creature(value) => vocabulary
                            .label(*value)
                            .ok_or(TokenDefinitionError::ForeignCreatureType),
                        TokenSubtype::Land(value) => Ok(value.rules_label()),
                        TokenSubtype::Artifact(value) => Ok(value.wire_label()),
                        TokenSubtype::Enchantment(value) => Ok(value.wire_label()),
                        TokenSubtype::Supplemental(value) => Ok(value.wire_label()),
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                words.push("Token");
                EnglishCardName::new(words.join(" ")).map_err(TokenDefinitionError::Name)?
            }
        };
        program.names = ObjectNames::single(name);
        Ok(program)
    }
    /// Rewrite literal creature-type words in the creating ability, retaining
    /// proper names and first-surviving default-name word order (CR 612.2a).
    /// This transforms the template, never a token that has already been born.
    pub(crate) fn rewrite_creature_types(&mut self, change: CreatureTypeTextChange) {
        crate::characteristics::rewrite_program_creature_types(change, &mut self.program);
        if let TokenName::Default { ordered_subtypes } = &mut self.name {
            for word in ordered_subtypes.iter_mut() {
                if *word == TokenSubtype::Creature(change.from) {
                    *word = TokenSubtype::Creature(change.to);
                }
            }
            let mut seen = BTreeSet::new();
            ordered_subtypes.retain(|word| seen.insert(*word));
        }
    }
    /// Rewrite color words in this token creation template (CR 612.2 / Layer 3).
    pub(crate) fn rewrite_color_word(
        &mut self,
        from: Option<crate::characteristics::Color>,
        to: crate::characteristics::Color,
    ) {
        if let Some(colors) = &mut self.program.effect_defined_colors {
            match from {
                Some(f) => {
                    if colors.remove(&f) {
                        colors.insert(to);
                    }
                }
                None => {
                    if !colors.is_empty() {
                        colors.clear();
                        colors.insert(to);
                    }
                }
            }
        }
    }
}
