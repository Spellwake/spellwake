//! Printed Scryfall frame metadata lowering (`CatalogFace` -> base `Program`).
//!
//! This is the ONLY module in `v2_lowering` permitted to inspect Scryfall printed frame fields
//! (`type_line`, `mana_cost`, `power`, `toughness`, `color_indicator`, `loyalty`, `defense`).
//! It NEVER inspects `oracle_text`.

use std::collections::BTreeSet;
use std::num::NonZeroU8;

use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{
    creature_types::{CreatureTypeId, CreatureTypeVocabulary},
    names::{EnglishCardName, ObjectNames},
};
use spellwake_engine::{
    activated::ExtraActivationCost,
    attachment::AttachmentKind,
    characteristics::{Color, PrintedPowerToughness, PrintedStat},
    land::{EntryTap, LandType},
    mana::{HybridAlternative, HybridSymbol, ManaCost, ManaType},
    program::{
        ArtifactSubtype, BodyTarget, CardType, EnchantmentSubtype, ExecutableBody,
        PermanentDefinition, PlanarSubtype, PlaneswalkerSubtype, Program, ProgramKind,
        SpellDefinition, SpellSubtype, Supertype, SupplementalSubtype,
    },
};

use crate::v2_lowering::error::{LowerResult, LoweringError};

/// Source-verified frame metadata options passed into single-face base program construction.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FaceMetaOptions {
    pub printed_loyalty: Option<u16>,
    pub loyalty_is_x: bool,
    pub loyalty_is_star: bool,
    pub allow_missing_loyalty: bool,
    pub printed_defense: Option<u16>,
    pub color_indicator: Option<Vec<String>>,
    pub allow_empty_mana_cost: bool,
}

/// Structured breakdown of a printed `type_line`.
#[derive(Debug, Clone, Default)]
pub(crate) struct ParsedTypeLine {
    pub supertypes: BTreeSet<Supertype>,
    pub card_types: BTreeSet<CardType>,
    pub creature_subtypes: BTreeSet<CreatureTypeId>,
    pub land_subtypes: BTreeSet<LandType>,
    pub artifact_subtypes: BTreeSet<ArtifactSubtype>,
    pub enchantment_subtypes: BTreeSet<EnchantmentSubtype>,
    pub spell_subtypes: BTreeSet<SpellSubtype>,
    pub planeswalker_subtypes: BTreeSet<PlaneswalkerSubtype>,
    pub planar_subtypes: BTreeSet<PlanarSubtype>,
    pub supplemental_subtypes: BTreeSet<SupplementalSubtype>,
    pub is_aura: bool,
    pub is_equipment: bool,
    pub is_fortification: bool,
    pub is_vehicle: bool,
    pub is_siege: bool,
}

/// Build the skeleton [`Program`] for one printed card face from its frame metadata.
///
/// For spells, `SpellDefinition::body` starts empty and MUST be populated by `card.rs` from
/// `CompiledFaceV2::spell_effects`. For Auras, `PermanentDefinition::attachment` starts as `None`
/// and MUST be populated by `keywords.rs` from `KeywordKind::Enchant` before validation.
pub(crate) fn build_base_program(
    card: &InventoryCard,
    face: &CatalogFace,
    opts: &FaceMetaOptions,
    vocab: &CreatureTypeVocabulary,
) -> LowerResult<Program> {
    let type_line = face
        .type_line
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or(LoweringError::InvalidMetadata("v2:meta:missing-type-line"))?;

    let types = parse_type_line(type_line, vocab)?;
    let is_spell = (types.card_types.contains(&CardType::Instant)
        || types.card_types.contains(&CardType::Sorcery)
        || types.card_types.contains(&CardType::Event))
        && !types.card_types.iter().any(|t| t.is_permanent());
    let is_creature = types.card_types.contains(&CardType::Creature);
    let is_planeswalker = types.card_types.contains(&CardType::Planeswalker);
    let is_battle = types.card_types.contains(&CardType::Battle);

    if is_planeswalker
        && opts.printed_loyalty.is_none()
        && !opts.loyalty_is_x
        && !opts.loyalty_is_star
        && !opts.allow_missing_loyalty
    {
        return Err(LoweringError::InvalidMetadata("v2:meta:missing-loyalty"));
    }
    if is_battle && (!types.is_siege || opts.printed_defense.is_none()) {
        return Err(LoweringError::InvalidMetadata("v2:meta:unsupported-battle"));
    }

    let (casting_cost, x_symbols, y_symbols, z_symbols, hybrid_symbols, extra_mana_costs) = {
        let raw_cost = face.mana_cost.as_deref().unwrap_or("").trim();
        if raw_cost.is_empty() {
            // CR 118.6: Lands and non-land faces with no printed mana cost (e.g. Suspend spells,
            // transform back faces, flip backs) are legal with `casting_cost: None` or
            // `uncastable_mana_cost: true`.
            let _ = opts.allow_empty_mana_cost;
            (None, 0u8, 0u8, 0u8, Vec::new(), Vec::new())
        } else {
            let parsed = parse_printed_mana_cost_full(raw_cost)?;
            (
                Some(parsed.cost),
                parsed.x_symbols,
                parsed.y_symbols,
                parsed.z_symbols,
                parsed.hybrids,
                parsed.extra_costs,
            )
        }
    };

    let mut program = if is_spell {
        let (cost, uncastable_mana_cost) = match casting_cost {
            Some(c) => (c, false),
            None => (ManaCost::free(), true),
        };
        let mut p = Program::new(
            types.card_types,
            types.creature_subtypes,
            BTreeSet::new(),
            ProgramKind::Spell(SpellDefinition {
                cost,
                uncastable_mana_cost,
                x_mana_allowed_types: BTreeSet::new(),
                x_mana_max_one_per_color: false,
                body: ExecutableBody::new(BodyTarget::None, Vec::new()),
                modes: None,
            }),
        );
        p.spell_subtypes = types.spell_subtypes;
        p.supplemental_subtypes = types.supplemental_subtypes;
        p
    } else {
        let is_spacecraft = types
            .artifact_subtypes
            .contains(&ArtifactSubtype::Spacecraft);
        let is_paired_creature_half_without_pt = is_creature
            && face.power.is_none()
            && face.toughness.is_none()
            && types
                .supplemental_subtypes
                .contains(&SupplementalSubtype::TheBiggestBaddestNastiest);
        let printed_pt = if is_paired_creature_half_without_pt {
            None
        } else if is_creature
            || types.is_vehicle
            || (is_spacecraft && face.power.is_some() && face.toughness.is_some())
        {
            let p_raw = face
                .power
                .as_deref()
                .ok_or(LoweringError::InvalidMetadata("v2:meta:missing-power"))?;
            let t_raw = face
                .toughness
                .as_deref()
                .ok_or(LoweringError::InvalidMetadata("v2:meta:missing-toughness"))?;
            Some(PrintedPowerToughness {
                power: parse_printed_stat(p_raw)?,
                toughness: parse_printed_stat(t_raw)?,
            })
        } else {
            None
        };
        let attachment = if types.is_equipment {
            Some(AttachmentKind::Equipment)
        } else if types.is_fortification {
            Some(AttachmentKind::Fortification)
        } else {
            // Aura attachment restriction is wired by `keywords.rs` from `KeywordKind::Enchant`.
            None
        };
        let mut p = Program::new(
            types.card_types,
            types.creature_subtypes,
            types.land_subtypes,
            ProgramKind::Permanent(PermanentDefinition {
                as_enters_body: None,
                entry_tap_unless_pay_life: None,
                x_mana_allowed_types: std::collections::BTreeSet::new(),
                x_mana_max_one_per_color: false,
                entry_tap: types.is_siege.then_some(EntryTap::SiegeProtector),
                attachment,
                printed_pt,
                casting_cost,
            }),
        );
        p.artifact_subtypes = types.artifact_subtypes;
        if p.artifact_subtypes.contains(&ArtifactSubtype::Attraction) {
            // CR 717.2: Every Attraction card has six lights numbered 1..=6; light 1 is never lit
            // and light 6 is always lit, with additional lights among 2..=5 varying by printing.
            // Oracle-level compilation has no per-printing light mask, so light 2..=6 (0b0111_1100).
            p.attraction_lights = (1u8 << 2) | (1u8 << 3) | (1u8 << 4) | (1u8 << 5) | (1u8 << 6);
        }
        p.enchantment_subtypes = types.enchantment_subtypes;
        p.planeswalker_subtypes = types.planeswalker_subtypes;
        p.planar_subtypes = types.planar_subtypes;
        p.supplemental_subtypes = types.supplemental_subtypes;
        p.printed_loyalty = if is_planeswalker && !opts.loyalty_is_x && !opts.loyalty_is_star {
            opts.printed_loyalty.map(|n| i64::from(n).into())
        } else {
            None
        };
        p.loyalty_is_x = is_planeswalker && opts.loyalty_is_x;
        p.loyalty_is_star = is_planeswalker && opts.loyalty_is_star;
        p.printed_defense = opts.printed_defense.map(|n| i64::from(n).into());
        p
    };

    let face_name = if face.name.trim().is_empty() {
        card.name.clone()
    } else {
        face.name.clone()
    };
    program.names = ObjectNames::single(
        EnglishCardName::new(face_name)
            .map_err(|_| LoweringError::InvalidMetadata("v2:meta:bad-face-name"))?,
    );
    program.supertypes = types.supertypes;
    program.x_mana_symbols = x_symbols;
    program.y_mana_symbols = y_symbols;
    program.z_mana_symbols = z_symbols;
    program.hybrid_symbols = hybrid_symbols;

    program.extra_cast_costs.extend(extra_mana_costs);

    let effective_indicator = opts
        .color_indicator
        .as_deref()
        .or(face.color_indicator.as_deref());
    if let Some(ind) = effective_indicator {
        let colors = parse_color_indicator(ind)?;
        if !colors.is_empty() {
            program.color_indicator = Some(colors);
        }
    }

    Ok(program)
}

/// Parse a Scryfall printed mana cost string (e.g. `"{2}{W}{U}"`, `"{X}{R/G}"`, `"{2/W}"`, `"{B/P}"`)
/// into `(ManaCost, x_mana_symbols, hybrid_symbols)`.
pub(crate) fn parse_mana_cost_str(raw: &str) -> LowerResult<(ManaCost, u8, Vec<HybridSymbol>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(LoweringError::InvalidMetadata("v2:meta:empty-mana-cost"));
    }
    let inner = trimmed
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .ok_or(LoweringError::InvalidMetadata("v2:meta:bad-mana-cost"))?;

    let mut cost = ManaCost::free();
    let mut x_count: u8 = 0;
    let mut hybrids = Vec::new();

    for sym in inner.split("}{") {
        let sym = sym.trim();
        if sym.is_empty() {
            return Err(LoweringError::InvalidMetadata("v2:meta:bad-mana-cost"));
        }
        if let Some((first_s, second_s)) = sym.split_once('/') {
            // Three-way Phyrexian hybrid symbols like `{G/U/P}`, `{G/W/P}`, `{R/G/P}`, `{R/W/P}`.
            if let Some((mid_s, third_s)) = second_s.split_once('/') {
                if third_s != "P" {
                    return Err(LoweringError::Unsupported("v2:meta:phyrexian-hybrid-mana"));
                }
                let first = parse_colored_mana_code(first_s)?;
                let second = parse_colored_mana_code(mid_s)?;
                hybrids.push(HybridSymbol {
                    first,
                    alternative: HybridAlternative::ManaOrTwoLife(second),
                });
                add_required_mana(&mut cost, first, 1);
                continue;
            }
            if first_s == "2" {
                let first = parse_colored_mana_code(second_s)?;
                hybrids.push(HybridSymbol {
                    first,
                    alternative: HybridAlternative::TwoGeneric,
                });
                add_required_mana(&mut cost, first, 1);
                continue;
            }
            if first_s == "C" && second_s == "P" {
                hybrids.push(HybridSymbol {
                    first: ManaType::Colourless,
                    alternative: HybridAlternative::TwoLife,
                });
                add_required_mana(&mut cost, ManaType::Colourless, 1);
                continue;
            }
            if first_s == "C" {
                let first = parse_colored_mana_code(second_s)?;
                hybrids.push(HybridSymbol {
                    first,
                    alternative: HybridAlternative::Mana(ManaType::Colourless),
                });
                add_required_mana(&mut cost, first, 1);
                continue;
            }
            let first = parse_colored_mana_code(first_s)?;
            let alternative = if second_s == "P" {
                HybridAlternative::TwoLife
            } else if second_s == "C" {
                HybridAlternative::Mana(ManaType::Colourless)
            } else {
                HybridAlternative::Mana(parse_colored_mana_code(second_s)?)
            };
            hybrids.push(HybridSymbol { first, alternative });
            add_required_mana(&mut cost, first, 1);
            continue;
        }
        match sym {
            "X" => {
                x_count = x_count
                    .checked_add(1)
                    .ok_or(LoweringError::InvalidMetadata("v2:meta:mana-x-overflow"))?;
            }
            "W" => add_required_mana(&mut cost, ManaType::White, 1),
            "U" => add_required_mana(&mut cost, ManaType::Blue, 1),
            "B" => add_required_mana(&mut cost, ManaType::Black, 1),
            "R" => add_required_mana(&mut cost, ManaType::Red, 1),
            "G" => add_required_mana(&mut cost, ManaType::Green, 1),
            "C" => add_required_mana(&mut cost, ManaType::Colourless, 1),
            "S" => return Err(LoweringError::Unsupported("v2:meta:snow-mana-cost")),
            _ => {
                if !sym.bytes().all(|b| b.is_ascii_digit()) {
                    return Err(LoweringError::InvalidMetadata(
                        "v2:meta:unknown-mana-symbol",
                    ));
                }
                let n: i64 = sym
                    .parse()
                    .map_err(|_| LoweringError::InvalidMetadata("v2:meta:bad-generic-mana"))?;
                cost.generic = cost.generic.plus(&n.into());
            }
        }
    }

    Ok((cost, x_count, hybrids))
}

struct ParsedPrintedManaCost {
    cost: ManaCost,
    x_symbols: u8,
    y_symbols: u8,
    z_symbols: u8,
    hybrids: Vec<HybridSymbol>,
    extra_costs: Vec<ExtraActivationCost>,
}

fn parse_printed_mana_cost_full(raw: &str) -> LowerResult<ParsedPrintedManaCost> {
    let trimmed = raw.trim();
    let inner = trimmed
        .strip_prefix('{')
        .and_then(|s| s.strip_suffix('}'))
        .ok_or(LoweringError::InvalidMetadata("v2:meta:bad-mana-cost"))?;

    let mut stripped = String::with_capacity(trimmed.len());
    let mut snow_count: u8 = 0;
    let mut legendary_count: u8 = 0;
    let mut land_drop_count: u8 = 0;
    let mut y_symbols: u8 = 0;
    let mut z_symbols: u8 = 0;
    let mut half_mana_counts: std::collections::BTreeMap<ManaType, u8> =
        std::collections::BTreeMap::new();

    for sym in inner.split("}{") {
        let s = sym.trim();
        if s.eq_ignore_ascii_case("S") {
            snow_count = snow_count
                .checked_add(1)
                .ok_or(LoweringError::InvalidMetadata("v2:meta:snow-overflow"))?;
        } else if s.eq_ignore_ascii_case("L") {
            legendary_count = legendary_count
                .checked_add(1)
                .ok_or(LoweringError::InvalidMetadata("v2:meta:snow-overflow"))?;
        } else if s.eq_ignore_ascii_case("D") {
            land_drop_count = land_drop_count
                .checked_add(1)
                .ok_or(LoweringError::InvalidMetadata("v2:meta:snow-overflow"))?;
        } else if s.eq_ignore_ascii_case("Y") {
            y_symbols = y_symbols
                .checked_add(1)
                .ok_or(LoweringError::InvalidMetadata("v2:meta:mana-x-overflow"))?;
        } else if s.eq_ignore_ascii_case("Z") {
            z_symbols = z_symbols
                .checked_add(1)
                .ok_or(LoweringError::InvalidMetadata("v2:meta:mana-x-overflow"))?;
        } else if let Some(half_mt) = match s {
            "HW" | "hw" => Some(ManaType::White),
            "HU" | "hu" => Some(ManaType::Blue),
            "HB" | "hb" => Some(ManaType::Black),
            "HR" | "hr" => Some(ManaType::Red),
            "HG" | "hg" => Some(ManaType::Green),
            _ => None,
        } {
            let entry = half_mana_counts.entry(half_mt).or_insert(0);
            *entry = entry
                .checked_add(1)
                .ok_or(LoweringError::InvalidMetadata("v2:meta:snow-overflow"))?;
        } else {
            stripped.push('{');
            stripped.push_str(s);
            stripped.push('}');
        }
    }

    let (cost, x_symbols, hybrids) = if stripped.is_empty() {
        (ManaCost::free(), 0, Vec::new())
    } else {
        parse_mana_cost_str(&stripped)?
    };
    let mut extra_costs = Vec::new();
    if let Some(nz) = NonZeroU8::new(snow_count) {
        extra_costs.push(ExtraActivationCost::PaySnowMana(nz));
    }
    if let Some(nz) = NonZeroU8::new(legendary_count) {
        extra_costs.push(ExtraActivationCost::PayLegendaryMana(nz));
    }
    if let Some(nz) = NonZeroU8::new(land_drop_count) {
        extra_costs.push(ExtraActivationCost::PayLandDrop(nz));
    }
    for (mana_type, cnt) in half_mana_counts {
        if let Some(count) = NonZeroU8::new(cnt) {
            extra_costs.push(ExtraActivationCost::PayHalfMana { mana_type, count });
        }
    }
    Ok(ParsedPrintedManaCost {
        cost,
        x_symbols,
        y_symbols,
        z_symbols,
        hybrids,
        extra_costs,
    })
}

/// Parse a Scryfall color indicator array (`["W", "U", ...]`) into engine [`Color`] values.
pub(crate) fn parse_color_indicator(ind: &[String]) -> LowerResult<BTreeSet<Color>> {
    let mut colors = BTreeSet::new();
    for c in ind {
        let color = match c.as_str() {
            "W" => Color::White,
            "U" => Color::Blue,
            "B" => Color::Black,
            "R" => Color::Red,
            "G" => Color::Green,
            _ => {
                return Err(LoweringError::InvalidMetadata(
                    "v2:meta:bad-color-indicator",
                ));
            }
        };
        colors.insert(color);
    }
    Ok(colors)
}

/// Parse a printed `type_line` string into typed supertypes, card types, and subtypes.
pub(crate) fn parse_type_line(
    line: &str,
    vocab: &CreatureTypeVocabulary,
) -> LowerResult<ParsedTypeLine> {
    if line.trim() == "Scariest Creature You'll Ever See" {
        let mut parsed = ParsedTypeLine::default();
        parsed.card_types.insert(CardType::Creature);
        parsed
            .supplemental_subtypes
            .insert(SupplementalSubtype::ScariestYoullEverSee);
        return Ok(parsed);
    }

    let (types_part, subtypes_part) = line
        .split_once(" \u{2014} ")
        .or_else(|| line.split_once('\u{2014}'))
        .unwrap_or((line, ""));
    let mut parsed = ParsedTypeLine::default();
    let mut saw_token_prefix = false;
    let mut saw_summon_prefix = false;
    let mut summon_trailing_subtypes: Vec<&str> = Vec::new();

    for token in types_part.split_whitespace() {
        if saw_summon_prefix && subtypes_part.trim().is_empty() {
            summon_trailing_subtypes.push(token);
            continue;
        }
        match token {
            "Basic" => {
                parsed.supertypes.insert(Supertype::Basic);
            }
            "Legendary" => {
                parsed.supertypes.insert(Supertype::Legendary);
            }
            "Snow" => {
                parsed.supertypes.insert(Supertype::Snow);
            }
            "World" => {
                parsed.supertypes.insert(Supertype::World);
            }
            "Ongoing" => {
                parsed.supertypes.insert(Supertype::Ongoing);
            }
            "Elite" => {
                parsed.supertypes.insert(Supertype::Elite);
            }
            "Host" => {
                parsed.supertypes.insert(Supertype::Host);
            }
            "Poly" => {
                parsed.supertypes.insert(Supertype::Poly);
            }
            "Elemental" => {
                parsed
                    .supplemental_subtypes
                    .insert(SupplementalSubtype::ElementalSpell);
            }
            "Token" => {
                saw_token_prefix = true;
            }
            "Creature" | "Eaturecray" => {
                parsed.card_types.insert(CardType::Creature);
            }
            "Summon" => {
                parsed.card_types.insert(CardType::Creature);
                saw_summon_prefix = true;
            }
            "Artifact" => {
                parsed.card_types.insert(CardType::Artifact);
            }
            "Enchantment" => {
                parsed.card_types.insert(CardType::Enchantment);
            }
            "Land" => {
                parsed.card_types.insert(CardType::Land);
            }
            "Instant" | "instant" => {
                parsed.card_types.insert(CardType::Instant);
            }
            "Sorcery" => {
                parsed.card_types.insert(CardType::Sorcery);
            }
            "Kindred" | "Tribal" => {
                parsed.card_types.insert(CardType::Kindred);
            }
            "Planeswalker" => {
                parsed.card_types.insert(CardType::Planeswalker);
            }
            "Battle" => {
                parsed.card_types.insert(CardType::Battle);
            }
            "Stickers" => {
                parsed.card_types.insert(CardType::Stickers);
            }
            "Emblem" => {
                parsed.card_types.insert(CardType::Emblem);
            }
            "Plane" => {
                parsed.card_types.insert(CardType::Plane);
            }
            "Phenomenon" => {
                parsed.card_types.insert(CardType::Phenomenon);
            }
            "Scheme" => {
                parsed.card_types.insert(CardType::Scheme);
            }
            "Conspiracy" => {
                parsed.card_types.insert(CardType::Conspiracy);
            }
            "Dungeon" => {
                parsed.card_types.insert(CardType::Dungeon);
            }
            "Card" => {
                parsed.card_types.insert(CardType::HelperCard);
            }
            "Boss" => {
                parsed.card_types.insert(CardType::Boss);
            }
            "Event" => {
                parsed.card_types.insert(CardType::Event);
            }
            _ => {
                return Err(LoweringError::InvalidMetadata("v2:meta:unknown-card-type"));
            }
        }
    }

    if parsed.card_types.is_empty() && saw_token_prefix {
        parsed.card_types.insert(CardType::HelperCard);
    }

    if parsed.card_types.is_empty() {
        return Err(LoweringError::InvalidMetadata("v2:meta:empty-card-types"));
    }

    if (parsed.supertypes.contains(&Supertype::Host)
        && !parsed.card_types.contains(&CardType::Creature))
        || (parsed.supertypes.contains(&Supertype::Poly)
            && !parsed.card_types.contains(&CardType::Artifact))
        || (parsed
            .supplemental_subtypes
            .contains(&SupplementalSubtype::ElementalSpell)
            && !parsed.card_types.contains(&CardType::Instant)
            && !parsed.card_types.contains(&CardType::Sorcery))
    {
        return Err(LoweringError::InvalidMetadata("v2:meta:unknown-card-type"));
    }

    let is_creature_family = parsed.card_types.contains(&CardType::Creature)
        || parsed.card_types.contains(&CardType::Kindred);
    let is_land = parsed.card_types.contains(&CardType::Land);
    let is_artifact = parsed.card_types.contains(&CardType::Artifact);
    let is_enchantment = parsed.card_types.contains(&CardType::Enchantment);
    let is_planeswalker = parsed.card_types.contains(&CardType::Planeswalker);
    let is_emblem = parsed.card_types.contains(&CardType::Emblem);
    let is_plane = parsed.card_types.contains(&CardType::Plane);
    let is_battle = parsed.card_types.contains(&CardType::Battle);
    let is_conspiracy = parsed.card_types.contains(&CardType::Conspiracy);
    let is_dungeon = parsed.card_types.contains(&CardType::Dungeon);
    let is_spell = parsed.card_types.contains(&CardType::Instant)
        || parsed.card_types.contains(&CardType::Sorcery);

    if is_plane
        && !subtypes_part.trim().is_empty()
        && let Some(pt) = PlanarSubtype::from_label(subtypes_part)
    {
        parsed.planar_subtypes.insert(pt);
        return Ok(parsed);
    }
    if is_conspiracy
        && !subtypes_part.trim().is_empty()
        && let Some(st) = SupplementalSubtype::from_conspiracy_phrase(subtypes_part)
    {
        parsed.supplemental_subtypes.insert(st);
        return Ok(parsed);
    }
    if is_creature_family
        && !subtypes_part.trim().is_empty()
        && let Some(st) = SupplementalSubtype::from_creature_phrase(subtypes_part)
    {
        parsed.supplemental_subtypes.insert(st);
        return Ok(parsed);
    }

    let sub_tokens: Vec<&str> = if !summon_trailing_subtypes.is_empty() {
        summon_trailing_subtypes
    } else {
        subtypes_part.split_whitespace().collect()
    };
    let mut i = 0usize;
    while i < sub_tokens.len() {
        let tok = sub_tokens[i];
        if is_battle && tok == "Siege" {
            parsed.is_siege = true;
            i += 1;
            continue;
        }
        if is_land && tok == "Urza's" {
            parsed.land_subtypes.insert(LandType::Urzas);
            i += 1;
            continue;
        }
        if is_land && tok == "Power-Plant" {
            parsed.land_subtypes.insert(LandType::PowerPlant);
            i += 1;
            continue;
        }
        if is_enchantment && tok == "Aura" {
            parsed.is_aura = true;
            parsed.enchantment_subtypes.insert(EnchantmentSubtype::Aura);
            i += 1;
            continue;
        }
        if is_artifact && tok == "Equipment" {
            parsed.is_equipment = true;
            parsed.artifact_subtypes.insert(ArtifactSubtype::Equipment);
            i += 1;
            continue;
        }
        if is_artifact && tok == "Fortification" {
            parsed.is_fortification = true;
            parsed
                .artifact_subtypes
                .insert(ArtifactSubtype::Fortification);
            i += 1;
            continue;
        }
        if is_artifact && tok == "Vehicle" {
            parsed.is_vehicle = true;
            parsed.artifact_subtypes.insert(ArtifactSubtype::Vehicle);
            i += 1;
            continue;
        }
        if is_creature_family
            && i + 1 < sub_tokens.len()
            && let Some(ct) = vocab.resolve_label_normalized_apostrophe(&format!(
                "{} {}",
                sub_tokens[i],
                sub_tokens[i + 1]
            ))
        {
            parsed.creature_subtypes.insert(ct);
            i += 2;
            continue;
        }
        if is_land && let Some(lt) = parse_land_subtype(tok) {
            parsed.land_subtypes.insert(lt);
            i += 1;
            continue;
        }
        if is_artifact && let Some(at) = ArtifactSubtype::from_wire_label(tok) {
            parsed.artifact_subtypes.insert(at);
            i += 1;
            continue;
        }
        if is_enchantment && let Some(et) = EnchantmentSubtype::from_wire_label(tok) {
            parsed.enchantment_subtypes.insert(et);
            i += 1;
            continue;
        }
        if is_spell && let Some(st) = SpellSubtype::from_wire_label(tok) {
            parsed.spell_subtypes.insert(st);
            i += 1;
            continue;
        }
        if (is_planeswalker || is_emblem)
            && let Some(pt) = PlaneswalkerSubtype::from_label(tok)
        {
            parsed.planeswalker_subtypes.insert(pt);
            i += 1;
            continue;
        }
        if is_creature_family && let Some(ct) = vocab.resolve_label_normalized_apostrophe(tok) {
            parsed.creature_subtypes.insert(ct);
            i += 1;
            continue;
        }
        if is_land && let Some(st) = SupplementalSubtype::from_land_token(tok) {
            parsed.supplemental_subtypes.insert(st);
            i += 1;
            continue;
        }
        if is_artifact && let Some(st) = SupplementalSubtype::from_artifact_token(tok) {
            parsed.supplemental_subtypes.insert(st);
            i += 1;
            continue;
        }
        if is_enchantment && let Some(st) = SupplementalSubtype::from_enchantment_token(tok) {
            parsed.supplemental_subtypes.insert(st);
            i += 1;
            continue;
        }
        if is_spell && let Some(st) = SupplementalSubtype::from_spell_token(tok) {
            parsed.supplemental_subtypes.insert(st);
            i += 1;
            continue;
        }
        if (is_planeswalker || is_emblem)
            && let Some(st) = SupplementalSubtype::from_planeswalker_token(tok)
        {
            parsed.supplemental_subtypes.insert(st);
            i += 1;
            continue;
        }
        if is_creature_family && let Some(st) = SupplementalSubtype::from_creature_token(tok) {
            parsed.supplemental_subtypes.insert(st);
            i += 1;
            continue;
        }
        if is_dungeon && let Some(st) = SupplementalSubtype::from_dungeon_token(tok) {
            parsed.supplemental_subtypes.insert(st);
            i += 1;
            continue;
        }
        return Err(LoweringError::InvalidMetadata(
            "v2:meta:unsupported-subtype",
        ));
    }

    Ok(parsed)
}

/// Parse a printed power or toughness string (`"2"`, `"*"`, `"*+1"`, `"1+*"`, `"7-*"`, `"-1"`,
/// `"1.5"`, `"2.5"`, `"½"`, `"*²"`, `"∞"`, `"?"`).
pub(crate) fn parse_printed_stat(raw: &str) -> LowerResult<PrintedStat> {
    let t = raw.trim();
    if t == "*" {
        return Ok(PrintedStat::Star {
            multiplier: 1.into(),
            offset: 0.into(),
        });
    }
    if t == "*\u{00B2}" {
        return Ok(PrintedStat::StarSquared);
    }
    if t == "\u{221E}" {
        return Ok(PrintedStat::Infinity);
    }
    if t == "?" {
        return Ok(PrintedStat::QuestionMark);
    }
    if matches!(t, "\u{00BD}" | "+\u{00BD}" | ".5" | "+.5") {
        return Ok(PrintedStat::HalfInteger { halves: 1.into() });
    }
    if matches!(t, "-\u{00BD}" | "-.5") {
        return Ok(PrintedStat::HalfInteger {
            halves: (-1).into(),
        });
    }
    if let Some(prefix) = t.strip_suffix(".5").or_else(|| t.strip_suffix('\u{00BD}')) {
        let (neg, digits) = if let Some(rest) = prefix.strip_prefix('-') {
            (true, rest)
        } else {
            (false, prefix.strip_prefix('+').unwrap_or(prefix))
        };
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return Err(LoweringError::InvalidMetadata("v2:meta:bad-pt"));
        }
        let whole: i64 = digits
            .parse()
            .map_err(|_| LoweringError::InvalidMetadata("v2:meta:bad-pt"))?;
        let abs_halves = whole
            .checked_mul(2)
            .and_then(|v| v.checked_add(1))
            .ok_or(LoweringError::InvalidMetadata("v2:meta:bad-pt"))?;
        let halves = if neg { -abs_halves } else { abs_halves };
        return Ok(PrintedStat::HalfInteger {
            halves: halves.into(),
        });
    }
    if let Some(off) = t.strip_prefix("*+").or_else(|| t.strip_suffix("+*")) {
        let n: i64 = off
            .parse()
            .map_err(|_| LoweringError::InvalidMetadata("v2:meta:bad-pt"))?;
        return Ok(PrintedStat::Star {
            multiplier: 1.into(),
            offset: n.into(),
        });
    }
    if let Some(off) = t.strip_suffix("-*") {
        let n: i64 = off
            .parse()
            .map_err(|_| LoweringError::InvalidMetadata("v2:meta:bad-pt"))?;
        return Ok(PrintedStat::Star {
            multiplier: (-1).into(),
            offset: n.into(),
        });
    }
    let n: i64 = t
        .parse()
        .map_err(|_| LoweringError::InvalidMetadata("v2:meta:bad-pt"))?;
    Ok(PrintedStat::Number(n.into()))
}

fn parse_colored_mana_code(code: &str) -> LowerResult<ManaType> {
    match code {
        "W" => Ok(ManaType::White),
        "U" => Ok(ManaType::Blue),
        "B" => Ok(ManaType::Black),
        "R" => Ok(ManaType::Red),
        "G" => Ok(ManaType::Green),
        _ => Err(LoweringError::InvalidMetadata("v2:meta:bad-mana-color")),
    }
}

fn add_required_mana(cost: &mut ManaCost, mana: ManaType, qty: i64) {
    let entry = cost.required.entry(mana).or_insert_with(|| 0.into());
    *entry = entry.plus(&qty.into());
}

fn parse_land_subtype(label: &str) -> Option<LandType> {
    match label {
        "Plains" => Some(LandType::Plains),
        "Island" => Some(LandType::Island),
        "Swamp" => Some(LandType::Swamp),
        "Mountain" => Some(LandType::Mountain),
        "Forest" => Some(LandType::Forest),
        "Cave" => Some(LandType::Cave),
        "Desert" => Some(LandType::Desert),
        "Dimension" => Some(LandType::Dimension),
        "Gate" => Some(LandType::Gate),
        "Lair" => Some(LandType::Lair),
        "Locus" => Some(LandType::Locus),
        "Mine" => Some(LandType::Mine),
        "Planet" => Some(LandType::Planet),
        "Power-Plant" => Some(LandType::PowerPlant),
        "Sphere" => Some(LandType::Sphere),
        "Tower" => Some(LandType::Tower),
        "Town" => Some(LandType::Town),
        "Urza's" => Some(LandType::Urzas),
        _ => None,
    }
}
