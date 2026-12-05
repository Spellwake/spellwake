//! Constructed Commander deck admission from the saved catalogue (CR 702.124, 903.3–6).
use super::{Inventory, InventoryCard, OracleId};
use spellwake_contracts::names::{EnglishCardName, NameRules, ObjectNames};
use spellwake_engine::characteristics::Color;
use std::collections::{BTreeMap, BTreeSet};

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
    fn copy_limit(&self) -> usize {
        oracle_singleton_copy_limit(self.name, self.kind, self.text).min(100)
    }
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

/// One face's text fields needed to evaluate hybrid-OR Commander color identity.
#[derive(Debug, Clone, Copy)]
pub struct ColorIdentityFace<'a> {
    pub mana_cost: Option<&'a str>,
    pub oracle_text: Option<&'a str>,
    pub type_line: Option<&'a str>,
}

/// Maps a canonical WUBRG single-letter code to [`Color`].
#[must_use]
pub fn parse_color_code(code: &str) -> Option<Color> {
    match code {
        "W" => Some(Color::White),
        "U" => Some(Color::Blue),
        "B" => Some(Color::Black),
        "R" => Some(Color::Red),
        "G" => Some(Color::Green),
        _ => None,
    }
}

/// Strips parenthesized reminder text (CR 903.4c) before scanning Oracle text for mana symbols.
fn strip_reminder_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    for ch in text.chars() {
        match ch {
            '(' => depth += 1,
            ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(ch),
            _ => {}
        }
    }
    out
}

/// Extracts color-identity clauses from `{...}` mana symbols in `input`.
/// Each returned clause is a non-empty set of colors where **at least one**
/// color in the clause must be present in the commander's color identity.
fn scan_mana_symbol_clauses(
    input: &str,
    clauses: &mut Vec<BTreeSet<Color>>,
    symbol_colors: &mut BTreeSet<Color>,
) {
    let mut rest = input;
    while let Some(open) = rest.find('{') {
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            break;
        };
        let token = &after_open[..close];
        rest = &after_open[close + 1..];

        let mut parts = token.split('/').map(str::trim);
        let mut colors = BTreeSet::new();
        let mut has_generic_alt = false;
        let mut all_valid_parts = true;
        let mut part_count = 0usize;

        for part in &mut parts {
            part_count += 1;
            if let Some(color) = parse_color_code(part) {
                colors.insert(color);
            } else if part == "P" {
                // Phyrexian half does not relax color identity requirements.
            } else if part.chars().all(|c| c.is_ascii_digit()) && !part.is_empty() {
                has_generic_alt = true;
            } else {
                all_valid_parts = false;
                break;
            }
        }

        if !all_valid_parts || part_count == 0 || colors.is_empty() {
            continue;
        }
        symbol_colors.extend(colors.iter().copied());
        // Twobrid symbols like `{2/W}` can be cast with generic mana `{2}`,
        // so under hybrid-OR rules they impose no colored identity requirement.
        if !has_generic_alt {
            clauses.push(colors);
        }
    }
}

/// Checks whether a card in the 99 fits within `commander_identity` under
/// hybrid-OR Commander color identity rules:
/// - Standard colored pips (`{W}`..`{G}`, `{W/P}`..`{G/P}`) require that color.
/// - Two-color hybrid pips (`{W/G}`, `{G/W/P}`, etc.) require at least one of the two colors.
/// - Twobrid pips (`{2/W}`, etc.) can be paid with generic mana and require no specific color.
/// - Basic land subtypes (`Plains`..`Forest`) on lands require that color (CR 903.5d).
/// - Reminder text inside parentheses `(...)` is ignored (CR 903.4c).
/// - Any color in `flat_identity` that never appeared in a mana symbol on any face
///   (e.g., color indicators or characteristic-defining abilities) remains strictly required.
#[must_use]
pub fn card_fits_commander_identity<'a>(
    faces: impl IntoIterator<Item = ColorIdentityFace<'a>>,
    flat_identity: &BTreeSet<Color>,
    commander_identity: &BTreeSet<Color>,
) -> bool {
    let mut clauses: Vec<BTreeSet<Color>> = Vec::new();
    let mut symbol_colors = BTreeSet::new();

    for face in faces {
        if let Some(mana_cost) = face.mana_cost {
            scan_mana_symbol_clauses(mana_cost, &mut clauses, &mut symbol_colors);
        }
        if let Some(oracle_text) = face.oracle_text {
            let stripped = strip_reminder_text(oracle_text);
            scan_mana_symbol_clauses(&stripped, &mut clauses, &mut symbol_colors);
        }
        if let Some(type_line) = face.type_line {
            let (kind, subtypes) = type_line.split_once(" — ").unwrap_or((type_line, ""));
            if kind.split_whitespace().any(|w| w == "Land") {
                for (subtype, color) in [
                    ("Plains", Color::White),
                    ("Island", Color::Blue),
                    ("Swamp", Color::Black),
                    ("Mountain", Color::Red),
                    ("Forest", Color::Green),
                ] {
                    if subtypes.split_whitespace().any(|w| w == subtype) {
                        clauses.push(BTreeSet::from([color]));
                    }
                }
            }
        }
    }

    // Preserve non-symbol identity colors (color indicators, CDAs, back-face indicators).
    for &color in flat_identity {
        if !symbol_colors.contains(&color) {
            clauses.push(BTreeSet::from([color]));
        }
    }

    clauses
        .iter()
        .all(|clause| clause.iter().any(|c| commander_identity.contains(c)))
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
    if library.len() != 100 - commanders.len() {
        return Err(CommanderError::DeckSize);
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
    let mut color_identity = BTreeSet::new();
    if let Some(id) = chosen_colors.keys().find(|id| !commanders.contains(*id)) {
        return Err(CommanderError::ChosenColor(id.clone()));
    }
    for id in commanders {
        color_identity.extend(identity(id)?);
        let requires_choice = face(id)?
            .text
            .contains("choose a color before the game begins.");
        if requires_choice != chosen_colors.contains_key(id) {
            return Err(CommanderError::ChosenColor(id.clone()));
        }
        color_identity.extend(chosen_colors.get(id).copied());
    }
    let mut copies = BTreeMap::<EnglishCardName, usize>::new();
    for (is_commander, id) in commanders
        .iter()
        .map(|id| (true, id))
        .chain(library.iter().map(|id| (false, id)))
    {
        let card = face(id)?;
        let flat_ci = identity(id)?;
        if !is_commander {
            let raw_card = *by_id
                .get(id.as_str())
                .ok_or_else(|| CommanderError::UnknownCard(id.clone()))?;
            let faces = raw_card.faces.iter().map(|f| ColorIdentityFace {
                mana_cost: f.mana_cost.as_deref(),
                oracle_text: f.oracle_text.as_deref(),
                type_line: f.type_line.as_deref(),
            });
            if !card_fits_commander_identity(faces, &flat_ci, &color_identity) {
                return Err(CommanderError::OffColor(id.clone()));
            }
        } else if !flat_ci.is_subset(&color_identity) {
            return Err(CommanderError::OffColor(id.clone()));
        }
        let english = EnglishCardName::new(card.name.into())
            .map_err(|_| CommanderError::MissingSource(id.clone()))?;
        let forms = ObjectNames::single(english);
        for key in rules.comparison_forms(&forms) {
            let count = copies.entry(key.clone()).or_default();
            *count += 1;
            if *count > card.copy_limit() {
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
                    *seeded
                        .program
                        .commander_color_choice_mut()
                        .ok_or(CommanderSeedError::UnrepresentedColorChoice)? = Some(chosen);
                }
                Ok(seeded)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(colors: &[Color]) -> BTreeSet<Color> {
        colors.iter().copied().collect()
    }

    #[test]
    fn hybrid_mana_card_is_legal_in_either_monocolor_commander() {
        let finks = [ColorIdentityFace {
            mana_cost: Some("{1}{G/W}{G/W}"),
            oracle_text: Some("When Kitchen Finks enters, you gain 2 life.\nPersist"),
            type_line: Some("Creature — Ouphe"),
        }];
        let flat = set(&[Color::White, Color::Green]);
        assert!(card_fits_commander_identity(
            finks,
            &flat,
            &set(&[Color::White])
        ));
        assert!(card_fits_commander_identity(
            finks,
            &flat,
            &set(&[Color::Green])
        ));
        assert!(card_fits_commander_identity(
            finks,
            &flat,
            &set(&[Color::White, Color::Green])
        ));
        assert!(!card_fits_commander_identity(
            finks,
            &flat,
            &set(&[Color::Blue])
        ));
        assert!(!card_fits_commander_identity(finks, &flat, &set(&[])));
    }

    #[test]
    fn hybrid_card_with_non_hybrid_ability_still_requires_non_hybrid_color() {
        // Deathrite Shaman: {B/G} cost, but has both {B} and {G} activated abilities.
        let drs = [ColorIdentityFace {
            mana_cost: Some("{B/G}"),
            oracle_text: Some(
                "{T}: Exile target land card from a graveyard.\n{B}, {T}: Exile target instant.\n{G}, {T}: Exile target creature.",
            ),
            type_line: Some("Creature — Elf Shaman"),
        }];
        let flat = set(&[Color::Black, Color::Green]);
        assert!(!card_fits_commander_identity(
            drs,
            &flat,
            &set(&[Color::Black])
        ));
        assert!(!card_fits_commander_identity(
            drs,
            &flat,
            &set(&[Color::Green])
        ));
        assert!(card_fits_commander_identity(
            drs,
            &flat,
            &set(&[Color::Black, Color::Green])
        ));
    }

    #[test]
    fn reminder_text_hybrid_symbols_are_ignored() {
        let blind_obedience = [ColorIdentityFace {
            mana_cost: Some("{1}{W}"),
            oracle_text: Some(
                "Extort (Whenever you cast a spell, you may pay {W/B}. If you do, each opponent loses 1 life and you gain that much life.)",
            ),
            type_line: Some("Enchantment"),
        }];
        let flat = set(&[Color::White]);
        assert!(card_fits_commander_identity(
            blind_obedience,
            &flat,
            &set(&[Color::White])
        ));
        assert!(!card_fits_commander_identity(
            blind_obedience,
            &flat,
            &set(&[Color::Black])
        ));
    }

    #[test]
    fn multi_hybrid_card_requires_one_color_from_each_hybrid_pip() {
        let card = [ColorIdentityFace {
            mana_cost: Some("{W/U}{B/R}"),
            oracle_text: Some(""),
            type_line: Some("Instant"),
        }];
        let flat = set(&[Color::White, Color::Blue, Color::Black, Color::Red]);
        assert!(card_fits_commander_identity(
            card,
            &flat,
            &set(&[Color::White, Color::Red])
        ));
        assert!(card_fits_commander_identity(
            card,
            &flat,
            &set(&[Color::Blue, Color::Black])
        ));
        assert!(!card_fits_commander_identity(
            card,
            &flat,
            &set(&[Color::White, Color::Blue])
        ));
    }

    #[test]
    fn twobrid_pip_allows_any_commander_identity() {
        let reaper_king = [ColorIdentityFace {
            mana_cost: Some("{2/W}{2/U}{2/B}{2/R}{2/G}"),
            oracle_text: Some("Other Scarecrow creatures you control get +1/+1."),
            type_line: Some("Legendary Artifact Creature — Scarecrow"),
        }];
        let flat = set(&[
            Color::White,
            Color::Blue,
            Color::Black,
            Color::Red,
            Color::Green,
        ]);
        assert!(card_fits_commander_identity(reaper_king, &flat, &set(&[])));
        assert!(card_fits_commander_identity(
            reaper_king,
            &flat,
            &set(&[Color::Green])
        ));
    }

    #[test]
    fn non_symbol_color_indicator_remains_strictly_required() {
        // Archangel Avacyn: white front, red back-face color indicator.
        let avacyn = [
            ColorIdentityFace {
                mana_cost: Some("{3}{W}{W}"),
                oracle_text: Some("Flash\nFlying, vigilance"),
                type_line: Some("Legendary Creature — Angel"),
            },
            ColorIdentityFace {
                mana_cost: None,
                oracle_text: Some("Flying"),
                type_line: Some("Legendary Creature — Angel"),
            },
        ];
        let flat = set(&[Color::White, Color::Red]);
        assert!(!card_fits_commander_identity(
            avacyn,
            &flat,
            &set(&[Color::White])
        ));
        assert!(card_fits_commander_identity(
            avacyn,
            &flat,
            &set(&[Color::White, Color::Red])
        ));
    }

    #[test]
    fn phyrexian_hybrid_uses_or_between_its_two_colors() {
        let tamiyo = [ColorIdentityFace {
            mana_cost: Some("{2}{G}{G/U/P}{U}"),
            oracle_text: Some(""),
            type_line: Some("Legendary Planeswalker — Tamiyo"),
        }];
        let flat = set(&[Color::Green, Color::Blue]);
        assert!(card_fits_commander_identity(
            tamiyo,
            &flat,
            &set(&[Color::Green, Color::Blue])
        ));
        // Pure phyrexian hybrid without extra non-hybrid pips:
        let pure_phyrexian_hybrid = [ColorIdentityFace {
            mana_cost: Some("{G/W/P}"),
            oracle_text: Some(""),
            type_line: Some("Instant"),
        }];
        assert!(card_fits_commander_identity(
            pure_phyrexian_hybrid,
            &set(&[Color::Green, Color::White]),
            &set(&[Color::White])
        ));
    }
}
