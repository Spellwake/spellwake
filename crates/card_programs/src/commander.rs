//! Constructed Commander deck admission from the saved catalogue (CR 702.124, 903.3–6).
use super::{Inventory, InventoryCard, OracleId};
use spellwake_contracts::names::{EnglishCardName, NameRules, ObjectNames};
use spellwake_engine::characteristics::{Color, CommanderDeckCard, CommanderDeckRule};
use spellwake_engine::program::Program;
use std::collections::{BTreeMap, BTreeSet};

/// Returns whether any commander program removes the maximum deck size cap (e.g. `Rulebreaker` no-max-deck-size).
#[must_use]
pub fn commander_allows_no_max_deck_size(commander_programs: &[&Program]) -> bool {
    commander_programs.iter().any(|program| {
        program
            .commander_deck_rules()
            .into_iter()
            .any(CommanderDeckRule::allows_no_max_deck_size)
    })
}

/// Returns the total number of extra off-identity chosen colors granted by commander deckbuilding rules.
#[must_use]
pub fn commander_extra_chosen_color_count(commander_programs: &[&Program]) -> u8 {
    commander_programs
        .iter()
        .flat_map(|program| program.commander_deck_rules())
        .map(CommanderDeckRule::extra_chosen_colors)
        .fold(0u8, u8::saturating_add)
}

/// Returns whether `card` with `card_identity` is admitted under `commander_identity` and any
/// [`CommanderDeckRule`]s carried by `commander_programs`.
#[must_use]
pub fn commander_deck_admits_card_color_identity(
    commander_programs: &[&Program],
    card: &CommanderDeckCard,
    card_identity: &BTreeSet<Color>,
    commander_identity: &BTreeSet<Color>,
    extra_chosen: &BTreeSet<Color>,
) -> bool {
    if card_identity.is_subset(commander_identity) {
        return true;
    }
    commander_programs.iter().any(|program| {
        program.commander_deck_rules().into_iter().any(|rule| {
            rule.allows_card_color_identity(card, card_identity, commander_identity, extra_chosen)
        })
    })
}

/// Both commanders are retained separately, including the physical card's chosen color.
#[derive(Debug, PartialEq, Eq)]
pub struct CommanderDeck {
    source_sha256: String,
    commanders: Vec<OracleId>,
    library: Vec<OracleId>,
    color_identity: BTreeSet<Color>,
    chosen_colors: BTreeMap<OracleId, Color>,
}
impl CommanderDeck {
    pub fn commanders(&self) -> &[OracleId] {
        &self.commanders
    }
    pub fn library(&self) -> &[OracleId] {
        &self.library
    }
    pub fn color_identity(&self) -> &BTreeSet<Color> {
        &self.color_identity
    }
    pub fn chosen_colors(&self) -> &BTreeMap<OracleId, Color> {
        &self.chosen_colors
    }
}

/// A pregame designation or deck failed validation against its catalogue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommanderError {
    UnresolvedCatalogue,
    DeckSize,
    CommanderCount,
    UnknownCard(OracleId),
    MissingSource(OracleId),
    IneligibleCard(OracleId),
    IneligibleCommander(OracleId),
    IncompatiblePartners,
    ChosenColor(OracleId),
    OffColor(OracleId),
    CopyLimit(OracleId),
}
impl std::fmt::Display for CommanderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Commander deck admission failed: {self:?}")
    }
}
impl std::error::Error for CommanderError {}

/// Shared singleton copy-limit rule derived from a card's English name, type line,
/// and Oracle text. Used by Commander and Canadian Highlander so basic lands,
/// "any number" cards (Relentless Rats, Hare Apparent, Slime Against Humanity, etc.),
/// Seven Dwarves (7), and Nazgul (9) share one canonical implementation.
#[must_use]
pub fn oracle_singleton_copy_limit(name: &str, type_line: &str, oracle_text: &str) -> usize {
    let (kind, _) = type_line.split_once(" — ").unwrap_or((type_line, ""));
    let has_kind = |word: &str| kind.split_whitespace().any(|segment| segment == word);
    if has_kind("Basic") && has_kind("Land") {
        return usize::MAX;
    }
    if !oracle_text.contains("A deck can have ") {
        return 1;
    }
    let lines = || {
        oracle_text
            .lines()
            .map(|line| line.split(" (").next().unwrap_or(line).trim())
    };
    let any = format!("A deck can have any number of cards named {name}.");
    if lines().any(|line| line == any) {
        return usize::MAX;
    }
    for (word, n) in [
        ("two", 2),
        ("three", 3),
        ("four", 4),
        ("five", 5),
        ("six", 6),
        ("seven", 7),
        ("eight", 8),
        ("nine", 9),
        ("ten", 10),
        ("twelve", 12),
    ] {
        let limit = format!("A deck can have up to {word} cards named {name}.");
        if lines().any(|line| line == limit) {
            return n;
        }
    }
    1
}

struct Face<'a> {
    name: &'a str,
    kind: &'a str,
    types: &'a str,
    text: &'a str,
    mana_cost: Option<&'a str>,
    has_toughness: bool,
}
impl<'a> Face<'a> {
    fn read(card: &'a InventoryCard, id: &OracleId) -> Result<Self, CommanderError> {
        let first = card
            .faces
            .first()
            .ok_or_else(|| CommanderError::MissingSource(id.clone()))?;
        let line = first
            .type_line
            .as_deref()
            .ok_or_else(|| CommanderError::MissingSource(id.clone()))?;
        let (kind, types) = line.split_once(" — ").unwrap_or((line, ""));
        Ok(Self {
            name: &first.name,
            kind,
            types,
            text: first.oracle_text.as_deref().unwrap_or(""),
            mana_cost: first.mana_cost.as_deref(),
            has_toughness: first.toughness.is_some() && first.power.is_some(),
        })
    }
    fn kind(&self, word: &str) -> bool {
        self.kind.split_whitespace().any(|s| s == word)
    }
    fn subtype(&self, word: &str) -> bool {
        self.types.split_whitespace().any(|s| s == word)
    }
    fn lines(&self) -> impl Iterator<Item = &str> {
        self.text
            .lines()
            .map(|line| line.split(" (").next().unwrap_or(line).trim())
    }
    fn independently_eligible(&self) -> bool {
        let explicit = format!("{} can be your commander.", self.name);
        self.lines().any(|s| s == explicit)
            || self.kind("Legendary")
                && (self.kind("Creature")
                    || self.subtype("Vehicle")
                    || self.subtype("Spacecraft") && self.has_toughness)
    }
    fn background(&self) -> bool {
        self.kind("Legendary") && self.kind("Enchantment") && self.subtype("Background")
    }
    fn doctor(&self) -> bool {
        self.kind("Legendary")
            && self.kind("Creature")
            && self.types == "Time Lord Doctor"
            && !self.lines().any(|s| s.eq_ignore_ascii_case("changeling"))
    }
    fn partners(&self, other: &Self, names: &NameRules) -> bool {
        if !self.kind("Legendary") || !other.kind("Legendary") {
            return false;
        }
        self.lines().any(|first| {
            if first == "Choose a Background" {
                return other.background();
            }
            if first == "Doctor's companion" {
                return self.kind("Creature") && other.doctor();
            }
            if !self.independently_eligible() || !other.independently_eligible() {
                return false;
            }
            if first == "Partner" || first.starts_with("Partner—") {
                return other.lines().any(|second| second == first);
            }
            if let Some(partner) = first.strip_prefix("Partner with ") {
                return matching_name(other.name, partner, names)
                    && other
                        .lines()
                        .filter_map(|s| s.strip_prefix("Partner with "))
                        .any(|s| matching_name(self.name, s, names));
            }
            false
        })
    }
    fn copy_limit(&self, no_max_deck_size: bool) -> usize {
        let limit = oracle_singleton_copy_limit(self.name, self.kind, self.text);
        if no_max_deck_size {
            limit
        } else {
            limit.min(100)
        }
    }
    fn mana_value(&self) -> u16 {
        let Some(cost) = self.mana_cost else {
            return 0;
        };
        let mut total = 0u16;
        let mut rest = cost;
        while let Some(open) = rest.find('{') {
            let after = &rest[open + 1..];
            let Some(close) = after.find('}') else {
                break;
            };
            let sym = &after[..close];
            if let Ok(n) = sym.parse::<u16>() {
                total = total.saturating_add(n);
            } else if matches!(sym, "X" | "Y" | "Z") {
                // Variable mana symbols have mana value 0 outside the stack (CR 202.3e).
            } else if let Some((lhs, _)) = sym.split_once('/')
                && let Ok(n) = lhs.parse::<u16>()
            {
                total = total.saturating_add(n);
            } else {
                total = total.saturating_add(1);
            }
            rest = &after[close + 1..];
        }
        total
    }
    fn deck_card_summary(
        &self,
        vocab: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
    ) -> CommanderDeckCard {
        use spellwake_engine::program::{ArtifactSubtype, CardType, EnchantmentSubtype};
        let mut card_types = BTreeSet::new();
        for (word, ty) in [
            ("Artifact", CardType::Artifact),
            ("Battle", CardType::Battle),
            ("Creature", CardType::Creature),
            ("Enchantment", CardType::Enchantment),
            ("Instant", CardType::Instant),
            ("Kindred", CardType::Kindred),
            ("Land", CardType::Land),
            ("Planeswalker", CardType::Planeswalker),
            ("Sorcery", CardType::Sorcery),
        ] {
            if self.kind(word) {
                card_types.insert(ty);
            }
        }
        let mut creature_types = BTreeSet::new();
        let mut artifact_subtypes = BTreeSet::new();
        let mut enchantment_subtypes = BTreeSet::new();
        for sub in self.types.split_whitespace() {
            if let Some(ct) = vocab.resolve_label_normalized_apostrophe(sub) {
                creature_types.insert(ct);
            }
            if sub.eq_ignore_ascii_case("Equipment") {
                artifact_subtypes.insert(ArtifactSubtype::Equipment);
            } else if let Some(at) = crate::v2_lowering::ctx::LowerCtx::lookup_artifact_subtype(sub)
            {
                artifact_subtypes.insert(at);
            }
            if sub.eq_ignore_ascii_case("Aura") {
                enchantment_subtypes.insert(EnchantmentSubtype::Aura);
            } else if let Some(et) =
                crate::v2_lowering::ctx::LowerCtx::lookup_enchantment_subtype(sub)
            {
                enchantment_subtypes.insert(et);
            }
        }
        CommanderDeckCard {
            mana_value: self.mana_value(),
            is_basic: self.kind("Basic"),
            card_types,
            creature_types,
            artifact_subtypes,
            enchantment_subtypes,
        }
    }
}

fn extract_commander_deck_rules(
    face: &Face<'_>,
    vocab: &spellwake_contracts::creature_types::CreatureTypeVocabulary,
) -> Vec<CommanderDeckRule> {
    if !face.text.contains("deck") && !face.text.contains("Rulebreaker") {
        return Vec::new();
    }
    let oracle_vocab =
        spellwake_oracle_compiler::Vocabulary::from_creature_members(vocab.members());
    let type_line = if face.types.is_empty() {
        face.kind.to_owned()
    } else {
        format!("{} — {}", face.kind, face.types)
    };
    let parsed = spellwake_oracle_compiler::v2::compile_face_v2(
        spellwake_oracle_compiler::FaceInput {
            name: face.name,
            type_line: &type_line,
            oracle_text: face.text,
        },
        &oracle_vocab,
    );
    parsed
        .statics
        .iter()
        .filter_map(|st| match st {
            spellwake_oracle_compiler::v2::ir::StaticAbility::CommanderDeckRule(rule) => {
                crate::v2_lowering::static_ability::lower_commander_deck_rule_kind(rule, vocab).ok()
            }
            _ => None,
        })
        .collect()
}
fn matching_name(name: &str, requested: &str, rules: &NameRules) -> bool {
    let (Ok(name), Ok(requested)) = (
        EnglishCardName::new(name.into()),
        EnglishCardName::new(requested.into()),
    ) else {
        return false;
    };
    rules.has_name(&ObjectNames::single(name), &requested)
}

/// Resolve one constructed deck and its optional per-commander pregame color choices.
/// The returned order places commanders face up in the command zone and leaves library shuffling to the native opening.
///
/// # Errors
/// Rejects unresolved or missing source data, unrecognized cards, illegal designations, the wrong deck size,
/// off-color cards, incorrect color choices and duplicate names above their printed limit.
pub fn prepare_deck(
    inventory: &Inventory,
    rules: &NameRules,
    commanders: &[OracleId],
    library: &[OracleId],
    chosen_colors: &BTreeMap<OracleId, Color>,
) -> Result<CommanderDeck, CommanderError> {
    if !inventory.base_format_inventory_resolved {
        return Err(CommanderError::UnresolvedCatalogue);
    }
    if !(1..=2).contains(&commanders.len()) {
        return Err(CommanderError::CommanderCount);
    }
    let by_id: BTreeMap<_, _> = inventory
        .cards
        .iter()
        .filter_map(|c| Some((c.oracle_id.as_deref()?, c)))
        .collect();
    let face = |id: &OracleId| {
        let card = *by_id
            .get(id.as_str())
            .ok_or_else(|| CommanderError::UnknownCard(id.clone()))?;
        if card.legalities.get("commander") != Some(&spellwake_content::Legality::Legal) {
            return Err(CommanderError::IneligibleCard(id.clone()));
        }
        Face::read(card, id)
    };
    let identity = |id: &OracleId| {
        inventory
            .source_color_identity(id.as_str())
            .ok_or_else(|| CommanderError::MissingSource(id.clone()))?
            .iter()
            .map(|c| match c.as_str() {
                "W" => Ok(Color::White),
                "U" => Ok(Color::Blue),
                "B" => Ok(Color::Black),
                "R" => Ok(Color::Red),
                "G" => Ok(Color::Green),
                _ => Err(CommanderError::MissingSource(id.clone())),
            })
            .collect::<Result<BTreeSet<_>, _>>()
    };
    let one = face(&commanders[0])?;
    if let Some(second) = commanders.get(1) {
        let two = face(second)?;
        if !one.partners(&two, rules) && !two.partners(&one, rules) {
            return Err(CommanderError::IncompatiblePartners);
        }
    } else if !one.independently_eligible() {
        return Err(CommanderError::IneligibleCommander(commanders[0].clone()));
    }
    let has_any_commander_deck_rule_hint = commanders.iter().any(|id| {
        face(id).is_ok_and(|f| f.text.contains("deck") || f.text.contains("Rulebreaker"))
    });
    let deck_vocab = if has_any_commander_deck_rule_hint {
        let mut members: Vec<String> = spellwake_oracle_compiler::vocab::EXTRA_CREATURE_SUBTYPES
            .iter()
            .map(|s| (*s).to_owned())
            .collect();
        for id in commanders.iter().chain(library) {
            if let Ok(f) = face(id) {
                for word in f.types.split_whitespace() {
                    if !word.is_empty() {
                        members.push(word.to_owned());
                    }
                }
            }
        }
        members.sort();
        members.dedup();
        spellwake_contracts::creature_types::CreatureTypeVocabulary::new(
            "commander-deck-validation".to_owned(),
            [0u8; 32],
            members,
        )
        .ok()
    } else {
        None
    };
    let mut per_commander_rules: BTreeMap<&OracleId, Vec<CommanderDeckRule>> = BTreeMap::new();
    let mut all_commander_rules: Vec<CommanderDeckRule> = Vec::new();
    if let Some(ref vocab) = deck_vocab {
        for id in commanders {
            let f = face(id)?;
            let rs = extract_commander_deck_rules(&f, vocab);
            all_commander_rules.extend(rs.iter().cloned());
            per_commander_rules.insert(id, rs);
        }
    }
    let no_max_deck_size = all_commander_rules
        .iter()
        .any(CommanderDeckRule::allows_no_max_deck_size);
    let min_library = 100 - commanders.len();
    if if no_max_deck_size {
        library.len() < min_library
    } else {
        library.len() != min_library
    } {
        return Err(CommanderError::DeckSize);
    }
    let mut color_identity = BTreeSet::new();
    let mut extra_chosen = BTreeSet::new();
    if let Some(id) = chosen_colors.keys().find(|id| !commanders.contains(*id)) {
        return Err(CommanderError::ChosenColor(id.clone()));
    }
    for id in commanders {
        let base_id = identity(id)?;
        color_identity.extend(&base_id);
        let requires_choice = face(id)?
            .text
            .contains("choose a color before the game begins.");
        let extra_rule_colors = per_commander_rules.get(id).map_or(0u8, |rs| {
            rs.iter()
                .map(CommanderDeckRule::extra_chosen_colors)
                .fold(0u8, u8::saturating_add)
        });
        if requires_choice {
            let Some(&chosen) = chosen_colors.get(id) else {
                return Err(CommanderError::ChosenColor(id.clone()));
            };
            color_identity.insert(chosen);
        } else if extra_rule_colors > 0 {
            if let Some(&chosen) = chosen_colors.get(id) {
                if base_id.contains(&chosen) {
                    return Err(CommanderError::ChosenColor(id.clone()));
                }
                extra_chosen.insert(chosen);
            }
        } else if chosen_colors.contains_key(id) {
            return Err(CommanderError::ChosenColor(id.clone()));
        }
    }
    if extra_chosen.iter().any(|c| color_identity.contains(c)) {
        return Err(CommanderError::ChosenColor(commanders[0].clone()));
    }
    let mut copies = BTreeMap::<EnglishCardName, usize>::new();
    for id in commanders.iter().chain(library) {
        let card = face(id)?;
        let mut required = identity(id)?;
        if card.kind("Land") {
            for (name, color) in [
                ("Plains", Color::White),
                ("Island", Color::Blue),
                ("Swamp", Color::Black),
                ("Mountain", Color::Red),
                ("Forest", Color::Green),
            ] {
                if card.subtype(name) {
                    required.insert(color);
                }
            }
        }
        if !required.is_subset(&color_identity) {
            let admitted_by_rule = deck_vocab.as_ref().is_some_and(|vocab| {
                let summary = card.deck_card_summary(vocab);
                all_commander_rules.iter().any(|rule| {
                    rule.allows_card_color_identity(
                        &summary,
                        &required,
                        &color_identity,
                        &extra_chosen,
                    )
                })
            });
            if !admitted_by_rule {
                return Err(CommanderError::OffColor(id.clone()));
            }
        }
        let english = EnglishCardName::new(card.name.into())
            .map_err(|_| CommanderError::MissingSource(id.clone()))?;
        let forms = ObjectNames::single(english);
        for key in rules.comparison_forms(&forms) {
            let count = copies.entry(key.clone()).or_default();
            *count += 1;
            if *count > card.copy_limit(no_max_deck_size) {
                return Err(CommanderError::CopyLimit(id.clone()));
            }
        }
    }
    Ok(CommanderDeck {
        source_sha256: inventory.compressed_sha256.clone(),
        commanders: commanders.to_vec(),
        library: library.to_vec(),
        color_identity,
        chosen_colors: chosen_colors.clone(),
    })
}

/// Failure to materialize a validated deck as native physical cards.
#[derive(Debug)]
pub enum CommanderSeedError {
    SourceMismatch,
    PhysicalIdExhausted,
    UnrepresentedColorChoice,
    MissingDefinition {
        card: OracleId,
        error: super::RegistryError,
    },
}
impl std::fmt::Display for CommanderSeedError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cannot materialize Commander deck: {self:?}")
    }
}
impl std::error::Error for CommanderSeedError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::MissingDefinition { error, .. } => Some(error),
            _ => None,
        }
    }
}
impl CommanderDeck {
    /// Materialize every validated identity, retaining a different physical designation for each commander.
    /// Pass the resulting cards to the engine's Commander opening.
    ///
    /// # Errors
    /// Rejects a different source, an unsupported chosen-color definition, a missing native card or exhausted physical IDs.
    pub fn seed_cards(
        &self,
        registry: &super::Registry,
        owner: super::SeatId,
        first: super::CardId,
    ) -> Result<Vec<super::SeedCard>, CommanderSeedError> {
        use super::{CardId, ObjectDestination};
        if registry.coverage().source_sha256 != self.source_sha256 {
            return Err(CommanderSeedError::SourceMismatch);
        }
        self.commanders
            .iter()
            .map(|id| (id, ObjectDestination::Command))
            .chain(
                self.library
                    .iter()
                    .map(|id| (id, ObjectDestination::LibraryBottom)),
            )
            .enumerate()
            .map(|(index, (card, destination))| {
                let physical = first
                    .0
                    .checked_add(
                        u64::try_from(index)
                            .map_err(|_| CommanderSeedError::PhysicalIdExhausted)?,
                    )
                    .ok_or(CommanderSeedError::PhysicalIdExhausted)?;
                let mut seeded = registry
                    .seed(card, CardId(physical), owner, destination)
                    .map_err(|error| CommanderSeedError::MissingDefinition {
                        card: card.clone(),
                        error,
                    })?;
                if destination == ObjectDestination::Command
                    && let Some(&chosen) = self.chosen_colors.get(card)
                {
                    if let Some(slot) = seeded.program.commander_color_choice_mut() {
                        *slot = Some(chosen);
                    } else if !seeded
                        .program
                        .commander_deck_rules()
                        .into_iter()
                        .any(|r| r.extra_chosen_colors() > 0)
                    {
                        return Err(CommanderSeedError::UnrepresentedColorChoice);
                    }
                }
                Ok(seeded)
            })
            .collect()
    }
}
