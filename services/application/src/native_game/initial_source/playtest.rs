//! Universal mid-game Custom Card Playtest sandbox constructor.
//!
//! Builds a single rich, Vintage-legal 60-card sandbox deck for the player (56 curated
//! official cards + 4 copies of the custom card) and a comprehensive 5-color 60-card
//! Basic Bot opponent deck covering every color and card type, then seeds a deterministic
//! Turn 5 Precombat Main Phase board state so any playable custom card can be tested
//! against virtually any interaction right out of the box.

use super::root::NativeScheduledPermanentSeed;
use super::*;
use crate::native_game::preparation_source::NativeReservedGameSource;
use num_traits::ToPrimitive;
use spellwake_card_programs::custom_card::SetRulesPlugin;
use spellwake_content::{InventoryCard, Legality};
use std::collections::{BTreeMap, BTreeSet};

const PLAYTEST_START_TURN: u32 = 5;
const PLAYTEST_HUMAN_OFFICIAL_COUNT: usize = 56;
const PLAYTEST_BOT_OFFICIAL_COUNT: usize = 60;

/// Returns `true` for main-deck custom card layouts that can be playtested in hand.
/// Auxiliary non-deck layouts (tokens, emblems, dungeons, planes, schemes, conspiracies)
/// cannot be seeded as normal spells/permanents in a 60-card hand/library.
pub fn is_playtestable_custom_layout(layout: &str) -> bool {
    matches!(
        layout,
        "normal"
            | "transform"
            | "modal_dfc"
            | "adventure"
            | "omen"
            | "split"
            | "room"
            | "aftermath"
            | "flip"
            | "planeswalker"
            | "saga"
            | "class"
            | "case"
            | "mutate"
            | "prototype"
            | "leveler"
            | "station"
            | "meld"
    )
}

/// Official deck entry returned for SQL playtest deck materialization.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaytestDeckEntry {
    pub oracle_ref: String,
    pub quantity: u8,
}

/// Complete official card allocations for both seats of a custom card playtest match.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaytestDeckPlan {
    /// 56 official cards (paired with 4 copies of the custom card = 60-card deck).
    pub human_official: Vec<PlaytestDeckEntry>,
    /// 60 official cards for the Basic Bot opponent.
    pub bot_official: Vec<PlaytestDeckEntry>,
}

#[derive(Clone, Copy)]
enum ProtectorTarget {
    Human,
    Opponent,
}

#[derive(Clone, Copy)]
struct SandboxSlot {
    /// Ordered candidate card names; first approved Vintage-legal card wins.
    candidates: &'static [&'static str],
    loyalty: Option<u32>,
    defense: Option<u32>,
    plus_one_counters: Option<u32>,
    battle_protector: Option<ProtectorTarget>,
}

impl SandboxSlot {
    const fn simple(candidates: &'static [&'static str]) -> Self {
        Self {
            candidates,
            loyalty: None,
            defense: None,
            plus_one_counters: None,
            battle_protector: None,
        }
    }

    const fn planeswalker(candidates: &'static [&'static str], loyalty: u32) -> Self {
        Self {
            candidates,
            loyalty: Some(loyalty),
            defense: None,
            plus_one_counters: None,
            battle_protector: None,
        }
    }

    const fn with_plus_one(candidates: &'static [&'static str], count: u32) -> Self {
        Self {
            candidates,
            loyalty: None,
            defense: None,
            plus_one_counters: Some(count),
            battle_protector: None,
        }
    }

    const fn battle(
        candidates: &'static [&'static str],
        defense: u32,
        protector: ProtectorTarget,
    ) -> Self {
        Self {
            candidates,
            loyalty: None,
            defense: Some(defense),
            plus_one_counters: None,
            battle_protector: Some(protector),
        }
    }

    fn has_seed_metadata(self) -> bool {
        self.loyalty.is_some()
            || self.defense.is_some()
            || self.plus_one_counters.is_some()
            || self.battle_protector.is_some()
    }
}

// ---------------------------------------------------------------------------
// Universal Human Sandbox Roster (21 BF + 6 Hand + 6 GY + 23 Library = 56)
// Paired with 4 copies of the custom card (1 Hand + 1 Exile + 2 Library) = 60.
// ---------------------------------------------------------------------------

const HUMAN_BATTLEFIELD_SPECS: &[SandboxSlot] = &[
    // Lands: all 5 basic land types + colorless basic + 5-color nonbasic + duals (9 mana out)
    SandboxSlot::simple(&["Plains"]),
    SandboxSlot::simple(&["Island"]),
    SandboxSlot::simple(&["Swamp"]),
    SandboxSlot::simple(&["Mountain"]),
    SandboxSlot::simple(&["Forest"]),
    SandboxSlot::simple(&["Wastes"]),
    SandboxSlot::simple(&["City of Brass", "Mana Confluence", "Command Tower"]),
    SandboxSlot::simple(&["Volcanic Island", "Steam Vents"]),
    SandboxSlot::simple(&["Savannah", "Temple Garden"]),
    // Artifacts: infinite colorless combo + any-color mana filter + Top + universal sac outlet
    SandboxSlot::simple(&["Basalt Monolith"]),
    SandboxSlot::simple(&["Rings of Brighthearth"]),
    SandboxSlot::simple(&["Energy Refractor", "Gemstone Array", "Prismite"]),
    SandboxSlot::simple(&["Sensei's Divining Top"]),
    SandboxSlot::simple(&["Claws of Gix"]),
    // Creatures: big body, color-changer (+1/+1 counter), creature-type changer, 5-color creature
    SandboxSlot::simple(&["Colossal Dreadmaw"]),
    SandboxSlot::with_plus_one(&["Scuttlemutt"], 1),
    SandboxSlot::simple(&["Imagecrafter"]),
    SandboxSlot::simple(&["Transguild Courier"]),
    // Planeswalker (ult-ready at 12 loyalty), chill enchantment (haste), and Siege Battle
    SandboxSlot::planeswalker(&["Jace, the Mind Sculptor"], 12),
    SandboxSlot::simple(&["Fervor", "Glorious Anthem", "Exploration"]),
    SandboxSlot::battle(
        &["Invasion of Zendikar // Awakened Skyclave"],
        3,
        ProtectorTarget::Opponent,
    ),
];

const HUMAN_HAND_SPECS: &[SandboxSlot] = &[
    SandboxSlot::simple(&["Demonic Tutor"]),
    SandboxSlot::simple(&["Coalition Victory"]),
    SandboxSlot::simple(&["Black Lotus", "Jeweled Lotus", "Mana Crypt"]),
    SandboxSlot::simple(&["Squee, Goblin Nabob"]),
    SandboxSlot::simple(&["Fabled Passage", "Evolving Wilds"]),
    SandboxSlot::simple(&["Pull from Eternity"]),
];

const HUMAN_GRAVEYARD_SPECS: &[SandboxSlot] = &[
    SandboxSlot::simple(&["Vampire Nighthawk"]),
    SandboxSlot::simple(&["Lightning Bolt"]),
    SandboxSlot::simple(&["Ponder"]),
    SandboxSlot::simple(&["Solemn Simulacrum"]),
    SandboxSlot::simple(&["Rancor"]),
    SandboxSlot::simple(&["Badlands", "Blood Crypt"]),
];

const HUMAN_LIBRARY_SPECS: &[SandboxSlot] = &[
    // Board wipes
    SandboxSlot::simple(&["Wrath of God"]),
    SandboxSlot::simple(&["Damnation"]),
    SandboxSlot::simple(&["Farewell"]),
    SandboxSlot::simple(&["Blasphemous Act"]),
    SandboxSlot::simple(&["Toxic Deluge"]),
    SandboxSlot::simple(&["Cyclonic Rift"]),
    // Moved-to-library enchantments & value engines
    SandboxSlot::simple(&["Courser of Kruphix"]),
    SandboxSlot::simple(&["Sylvan Library"]),
    SandboxSlot::simple(&["Rhystic Study"]),
    // Recursion, exile recovery, and tutors
    SandboxSlot::simple(&["Regrowth"]),
    SandboxSlot::simple(&["Reanimate"]),
    SandboxSlot::simple(&["Eternal Witness"]),
    SandboxSlot::simple(&["Riftsweeper"]),
    SandboxSlot::simple(&["Vampiric Tutor"]),
    SandboxSlot::simple(&["Enlightened Tutor"]),
    // Interaction & removal
    SandboxSlot::simple(&["Swords to Plowshares"]),
    SandboxSlot::simple(&["Counterspell"]),
    SandboxSlot::simple(&["Vandalblast"]),
    SandboxSlot::simple(&["Nature's Claim"]),
    // Extra sandbox staples (exile/graveyard Squee, all-types changeling, ETB/equip)
    SandboxSlot::simple(&["Squee, the Immortal"]),
    SandboxSlot::simple(&["Amoeboid Changeling"]),
    SandboxSlot::simple(&["Panharmonicon"]),
    SandboxSlot::simple(&["Lightning Greaves"]),
];

// ---------------------------------------------------------------------------
// Universal Basic Bot Opponent Roster (19 BF + 4 Hand + 6 GY + 31 Lib = 60)
// Covers every color, basic & nonbasic lands of every color, and every permanent type.
// ---------------------------------------------------------------------------

const BOT_BATTLEFIELD_SPECS: &[SandboxSlot] = &[
    // Lands: all 5 basics + Triomes covering all 5 colors + indestructible Artifact Land
    SandboxSlot::simple(&["Plains"]),
    SandboxSlot::simple(&["Island"]),
    SandboxSlot::simple(&["Swamp"]),
    SandboxSlot::simple(&["Mountain"]),
    SandboxSlot::simple(&["Forest"]),
    SandboxSlot::simple(&["Indatha Triome"]),
    SandboxSlot::simple(&["Ketria Triome"]),
    SandboxSlot::simple(&["Raugrin Triome"]),
    SandboxSlot::simple(&["Darksteel Citadel"]),
    // Creatures: all 5 colors + colorless Artifact Creature
    SandboxSlot::simple(&["Serra Angel"]),
    SandboxSlot::simple(&["Air Elemental"]),
    SandboxSlot::simple(&["Vampire Nighthawk"]),
    SandboxSlot::simple(&["Shivan Dragon"]),
    SandboxSlot::simple(&["Grizzly Bears"]),
    SandboxSlot::simple(&["Ornithopter"]),
    // Artifact, Enchantment, Planeswalker, and Battle
    SandboxSlot::simple(&["Swiftfoot Boots"]),
    SandboxSlot::simple(&["Exploration", "Prismatic Omen", "Abundance"]),
    SandboxSlot::planeswalker(&["Elspeth, Sun's Champion"], 4),
    SandboxSlot::battle(
        &["Invasion of Tarkir // Defiant Thundermaw"],
        5,
        ProtectorTarget::Human,
    ),
];

const BOT_HAND_SPECS: &[SandboxSlot] = &[
    SandboxSlot::simple(&["Swords to Plowshares"]),
    SandboxSlot::simple(&["Lightning Bolt"]),
    SandboxSlot::simple(&["Giant Growth"]),
    SandboxSlot::simple(&["Glorious Anthem"]),
];

const BOT_GRAVEYARD_SPECS: &[SandboxSlot] = &[
    SandboxSlot::simple(&["Savannah Lions"]),
    SandboxSlot::simple(&["Opt"]),
    SandboxSlot::simple(&["Divination"]),
    SandboxSlot::simple(&["Prophetic Prism"]),
    SandboxSlot::simple(&["Pacifism"]),
    SandboxSlot::simple(&["Forest"]),
];

const BOT_LIBRARY_SPECS: &[SandboxSlot] = &[
    // 10 basics (2 of each WUBRG)
    SandboxSlot::simple(&["Plains"]),
    SandboxSlot::simple(&["Plains"]),
    SandboxSlot::simple(&["Island"]),
    SandboxSlot::simple(&["Island"]),
    SandboxSlot::simple(&["Swamp"]),
    SandboxSlot::simple(&["Swamp"]),
    SandboxSlot::simple(&["Mountain"]),
    SandboxSlot::simple(&["Mountain"]),
    SandboxSlot::simple(&["Forest"]),
    SandboxSlot::simple(&["Forest"]),
    // 21 diverse 5-color creatures and interactive spells
    SandboxSlot::simple(&["Youthful Knight"]),
    SandboxSlot::simple(&["Wind Drake"]),
    SandboxSlot::simple(&["Child of Night"]),
    SandboxSlot::simple(&["Goblin Piker"]),
    SandboxSlot::simple(&["Centaur Courser"]),
    SandboxSlot::simple(&["Walking Corpse"]),
    SandboxSlot::simple(&["Hill Giant"]),
    SandboxSlot::simple(&["Craw Wurm"]),
    SandboxSlot::simple(&["Coral Merfolk"]),
    SandboxSlot::simple(&["White Knight"]),
    SandboxSlot::simple(&["Goblin Guide"]),
    SandboxSlot::simple(&["Birds of Paradise"]),
    SandboxSlot::simple(&["Elvish Mystic"]),
    SandboxSlot::simple(&["Shock"]),
    SandboxSlot::simple(&["Counterspell"]),
    SandboxSlot::simple(&["Murder"]),
    SandboxSlot::simple(&["Doom Blade"]),
    SandboxSlot::simple(&["Disenchant"]),
    SandboxSlot::simple(&["Raise the Alarm"]),
    SandboxSlot::simple(&["Harmonize"]),
    SandboxSlot::simple(&["Lava Spike"]),
];

const BASIC_FALLBACK_NAMES: [&str; 5] = ["Plains", "Island", "Swamp", "Mountain", "Forest"];

fn is_basic_land_name(name: &str) -> bool {
    matches!(
        name,
        "Plains"
            | "Island"
            | "Swamp"
            | "Mountain"
            | "Forest"
            | "Wastes"
            | "Snow-Covered Plains"
            | "Snow-Covered Island"
            | "Snow-Covered Swamp"
            | "Snow-Covered Mountain"
            | "Snow-Covered Forest"
    )
}

fn is_vintage_legal(card: &InventoryCard) -> bool {
    matches!(
        card.legalities.get("vintage"),
        Some(Legality::Legal | Legality::Restricted)
    )
}

fn find_approved_by_name(
    programs: &NativeProgramSource,
    manifest: &AdmissionManifest,
    name: &str,
) -> Option<OracleId> {
    programs
        .catalogue
        .iter()
        .find(|(oracle, card)| {
            card.name.eq_ignore_ascii_case(name)
                && is_vintage_legal(card)
                && manifest.has_approved_oracle(oracle)
        })
        .map(|(oracle, _)| oracle.clone())
}

fn resolve_basic_fallbacks(
    programs: &NativeProgramSource,
    manifest: &AdmissionManifest,
) -> Vec<OracleId> {
    BASIC_FALLBACK_NAMES
        .iter()
        .filter_map(|name| find_approved_by_name(programs, manifest, name))
        .collect()
}

fn build_roster_entries(
    programs: &NativeProgramSource,
    manifest: &AdmissionManifest,
    basics: &[OracleId],
    sections: &[&[SandboxSlot]],
    target_total: usize,
) -> Result<Vec<PlaytestDeckEntry>, NativeInitialError> {
    let mut counts: BTreeMap<OracleId, u8> = BTreeMap::new();
    let mut used_nonbasics: BTreeSet<OracleId> = BTreeSet::new();
    let mut total = 0usize;

    for section in sections {
        for slot in *section {
            if total >= target_total {
                break;
            }
            for &candidate_name in slot.candidates {
                let Some(oracle) = find_approved_by_name(programs, manifest, candidate_name) else {
                    continue;
                };
                let is_basic = is_basic_land_name(candidate_name);
                if !is_basic && !used_nonbasics.insert(oracle.clone()) {
                    continue;
                }
                let entry = counts.entry(oracle).or_insert(0);
                *entry = entry.saturating_add(1);
                total += 1;
                break;
            }
        }
    }

    let mut cursor = 0usize;
    while total < target_total {
        if basics.is_empty() {
            return Err(NativeInitialError::ForeignSource);
        }
        let oracle = basics[cursor % basics.len()].clone();
        let entry = counts.entry(oracle).or_insert(0);
        *entry = entry.saturating_add(1);
        total += 1;
        cursor += 1;
    }

    Ok(counts
        .into_iter()
        .map(|(oracle, quantity)| PlaytestDeckEntry {
            oracle_ref: format!("scryfall:oracle:{}", oracle.as_str()),
            quantity,
        })
        .collect())
}

/// Build the universal Vintage-legal 60-card sandbox decks for both the human tester
/// (56 curated official cards + 4 copies of the custom card) and the Basic Bot opponent
/// (60 curated 5-color official cards covering every color and card type).
///
/// # Errors
/// Returns `NativeInitialError::ForeignSource` if the active catalogue lacks basic lands
/// to assemble legal 60-card decks.
pub(crate) fn build_playtest_deck_plan(
    programs: &NativeProgramSource,
    manifest: &AdmissionManifest,
) -> Result<PlaytestDeckPlan, NativeInitialError> {
    let basics = resolve_basic_fallbacks(programs, manifest);
    if basics.is_empty() {
        return Err(NativeInitialError::ForeignSource);
    }

    let human_official = build_roster_entries(
        programs,
        manifest,
        &basics,
        &[
            HUMAN_BATTLEFIELD_SPECS,
            HUMAN_HAND_SPECS,
            HUMAN_GRAVEYARD_SPECS,
            HUMAN_LIBRARY_SPECS,
        ],
        PLAYTEST_HUMAN_OFFICIAL_COUNT,
    )?;

    let bot_official = build_roster_entries(
        programs,
        manifest,
        &basics,
        &[
            BOT_BATTLEFIELD_SPECS,
            BOT_HAND_SPECS,
            BOT_GRAVEYARD_SPECS,
            BOT_LIBRARY_SPECS,
        ],
        PLAYTEST_BOT_OFFICIAL_COUNT,
    )?;

    Ok(PlaytestDeckPlan {
        human_official,
        bot_official,
    })
}

struct SeatCardOccurrence {
    oracle: OracleId,
    entry_id: Uuid,
    name: String,
    is_custom: bool,
}

fn shuffle_with_entropy<T>(items: &mut [T], entropy: &[NativeRevision], offset: usize) {
    if items.len() < 2 || entropy.is_empty() {
        return;
    }
    let mut cursor = offset;
    for i in (1..items.len()).rev() {
        let word = entropy[cursor % entropy.len()].get();
        cursor = cursor.wrapping_add(1);
        let j = usize::try_from(word % u64::try_from(i + 1).unwrap_or(1)).unwrap_or(0);
        items.swap(i, j);
    }
}

fn pull_matching_slot(
    pool: &mut Vec<SeatCardOccurrence>,
    slot: SandboxSlot,
) -> Option<SeatCardOccurrence> {
    for &candidate in slot.candidates {
        if let Some(idx) = pool
            .iter()
            .position(|o| !o.is_custom && o.name.eq_ignore_ascii_case(candidate))
        {
            return Some(pool.remove(idx));
        }
    }
    None
}

fn pull_custom(pool: &mut Vec<SeatCardOccurrence>) -> Option<SeatCardOccurrence> {
    let idx = pool.iter().position(|o| o.is_custom)?;
    Some(pool.remove(idx))
}

fn expand_seat_occurrences(
    source: &NativeProgramSource,
    seat: &crate::native_game::preparation_source::NativeReservedSeat,
) -> Result<Vec<SeatCardOccurrence>, NativeInitialError> {
    let mut out = Vec::new();
    for entry in &seat.entries {
        if entry.section.as_str() != "main" {
            continue;
        }
        let oracle_raw = entry
            .oracle_ref
            .as_str()
            .strip_prefix("scryfall:oracle:")
            .unwrap_or(entry.oracle_ref.as_str());
        let oracle = OracleId::try_from(oracle_raw.to_owned())
            .map_err(|_| NativeInitialError::ForeignSource)?;
        let card = source
            .source_card(&oracle)
            .ok_or(NativeInitialError::ForeignSource)?;
        let qty = entry
            .quantity
            .integer()
            .to_usize()
            .ok_or(NativeInitialError::Invalid)?;
        for _ in 0..qty {
            out.push(SeatCardOccurrence {
                oracle: oracle.clone(),
                entry_id: entry.entry_id,
                name: card.name.clone(),
                is_custom: false,
            });
        }
    }
    for ce in &seat.custom_entries {
        if ce.section.as_str() != "main" {
            continue;
        }
        let oracle = OracleId::try_from(ce.custom_card_revision_id.to_string())
            .map_err(|_| NativeInitialError::ForeignSource)?;
        let qty = ce
            .quantity
            .integer()
            .to_usize()
            .ok_or(NativeInitialError::Invalid)?;
        for _ in 0..qty {
            out.push(SeatCardOccurrence {
                oracle: oracle.clone(),
                entry_id: ce.entry_id,
                name: ce.name.clone(),
                is_custom: true,
            });
        }
    }
    Ok(out)
}

/// Materialize the universal deterministic Turn 5 Precombat Main Phase sandbox opening for
/// a reserved 2-seat custom card playtest match.
///
/// # Errors
/// Rejects invalid 2-seat playtest reservations, missing custom cards, or engine setup failures.
pub(crate) fn prepare_custom_playtest_opening(
    context_id: Uuid,
    source: &NativeProgramSource,
    reservation: &NativeReservedGameSource,
    first_player_seat_id: Uuid,
    entropy: Vec<NativeRevision>,
    set_plugin: Option<&SetRulesPlugin>,
) -> Result<PreparedNativeOpening, NativeInitialError> {
    let r = reservation.metadata();
    if r.seats.len() != 2 || !r.allow_custom_cards || r.competitive {
        return Err(NativeInitialError::ForeignSource);
    }

    let human_seat = r
        .seats
        .iter()
        .find(|s| s.seat_id == first_player_seat_id)
        .ok_or(NativeInitialError::ForeignSource)?;
    let bot_seat = r
        .seats
        .iter()
        .find(|s| s.seat_id != first_player_seat_id)
        .ok_or(NativeInitialError::ForeignSource)?;
    let custom_entry = human_seat
        .custom_entries
        .first()
        .ok_or(NativeInitialError::ForeignSource)?;
    let compiled = spellwake_card_programs::custom_card::compile_custom_card(
        &spellwake_card_programs::custom_card::CustomCardCompileInput {
            layout: custom_entry.layout.clone(),
            rarity: custom_entry.rarity.clone(),
            faces: custom_entry.faces_rules.clone(),
            set_plugin: set_plugin.cloned(),
        },
        &source.vocabulary,
    );
    if !compiled.report.stage2_playable || compiled.report.rules_sha256 != custom_entry.rules_sha256
    {
        return Err(NativeInitialError::ForeignSource);
    }

    let human_seat_id = human_seat.seat_id;
    let bot_seat_id = bot_seat.seat_id;
    let mut participants = Vec::with_capacity(2);
    let mut selection = Vec::with_capacity(2);
    let mut scheduled_permanents = Vec::new();

    for (seat_idx, seat) in r.seats.iter().enumerate() {
        let is_human = seat.seat_id == human_seat_id;
        let mut pool = expand_seat_occurrences(source, seat)?;
        let mut cards = Vec::with_capacity(pool.len());
        let mut entry_ids = Vec::with_capacity(pool.len());

        let mut place = |occ: SeatCardOccurrence, zone: NativeInitialZone| -> usize {
            let card_idx = cards.len();
            cards.push(NativeInitialCard {
                oracle_id: occ.oracle,
                zone,
            });
            entry_ids.push(occ.entry_id);
            card_idx
        };

        let record_seed = |seeds: &mut Vec<NativeScheduledPermanentSeed>,
                           slot: SandboxSlot,
                           card_index: usize| {
            if !slot.has_seed_metadata() {
                return;
            }
            let protector = slot.battle_protector.map(|target| match target {
                ProtectorTarget::Human => human_seat_id,
                ProtectorTarget::Opponent => bot_seat_id,
            });
            seeds.push(NativeScheduledPermanentSeed {
                seat_index: seat_idx,
                card_index,
                loyalty: slot.loyalty,
                defense: slot.defense,
                plus_one_counters: slot.plus_one_counters,
                battle_protector_seat_id: protector,
            });
        };

        if is_human {
            // 1. Human Battlefield (all 5 basic land types, duals, City of Brass, Wastes,
            //    infinite mana combo + refractor, Top, Claws of Gix, Dreadmaw, Scuttlemutt +1/+1,
            //    Imagecrafter, Transguild Courier, JTMS @ 12 loyalty, Fervor, Invasion of Zendikar).
            for &slot in HUMAN_BATTLEFIELD_SPECS {
                if let Some(occ) = pull_matching_slot(&mut pool, slot) {
                    let card_idx = place(occ, NativeInitialZone::Battlefield);
                    record_seed(&mut scheduled_permanents, slot, card_idx);
                }
            }

            // 2. Human Hand: 1 copy of the custom card + Demonic Tutor + Coalition Victory +
            //    Black Lotus (or fallback) + Squee, Goblin Nabob + Fabled Passage + Pull from Eternity.
            if let Some(custom) = pull_custom(&mut pool) {
                place(custom, NativeInitialZone::Hand);
            }
            for &slot in HUMAN_HAND_SPECS {
                if let Some(occ) = pull_matching_slot(&mut pool, slot) {
                    place(occ, NativeInitialZone::Hand);
                }
            }

            // 3. Human Exile: 1 face-up copy of the custom card (pair with Pull from Eternity!).
            if let Some(custom) = pull_custom(&mut pool) {
                place(custom, NativeInitialZone::Exile);
            }

            // 4. Human Graveyard: 1 of each card type (creature, instant, sorcery, artifact, enchantment, land).
            for &slot in HUMAN_GRAVEYARD_SPECS {
                if let Some(occ) = pull_matching_slot(&mut pool, slot) {
                    place(occ, NativeInitialZone::Graveyard);
                }
            }
        } else {
            // 1. Bot Battlefield: all 5 basics + Triomes + Darksteel Citadel + creatures of every
            //    color & colorless + Swiftfoot Boots + Glorious Anthem + Elspeth @ 4 + Invasion of Tarkir @ 5.
            for &slot in BOT_BATTLEFIELD_SPECS {
                if let Some(occ) = pull_matching_slot(&mut pool, slot) {
                    let card_idx = place(occ, NativeInitialZone::Battlefield);
                    record_seed(&mut scheduled_permanents, slot, card_idx);
                }
            }

            // 2. Bot Hand (4 interactive cards).
            for &slot in BOT_HAND_SPECS {
                if let Some(occ) = pull_matching_slot(&mut pool, slot) {
                    place(occ, NativeInitialZone::Hand);
                }
            }

            // 3. Bot Graveyard (6 cards covering every card type).
            for &slot in BOT_GRAVEYARD_SPECS {
                if let Some(occ) = pull_matching_slot(&mut pool, slot) {
                    place(occ, NativeInitialZone::Graveyard);
                }
            }
        }

        // 5. Shuffle remaining cards (including the 2 remaining copies of the custom card for human
        //    + stacked board-wipe/tutor/synergy toolbox) deterministically into the seat's library.
        shuffle_with_entropy(&mut pool, &entropy, seat_idx * 128);
        for rem in pool {
            place(rem, NativeInitialZone::Library);
        }

        participants.push(NativeInitialParticipant {
            seat_id: seat.seat_id,
            life: 20.into(),
            cards,
        });
        selection.push(NativeInitialSelection {
            seat_id: seat.seat_id,
            entry_ids,
        });
    }

    let spec = NativeInitialSpec {
        first_player_seat_id,
        participants,
        entropy,
        playing_for_ante: false,
    };
    prepare_playtest_initial(
        context_id,
        source,
        reservation,
        spec,
        selection,
        NativeScheduledStart {
            turn: PLAYTEST_START_TURN,
            step: NativeScheduledStep::PrecombatMain,
        },
        scheduled_permanents,
        set_plugin,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn universal_sandbox_slot_counts_hit_exact_60_card_decks() {
        let human_official = HUMAN_BATTLEFIELD_SPECS.len()
            + HUMAN_HAND_SPECS.len()
            + HUMAN_GRAVEYARD_SPECS.len()
            + HUMAN_LIBRARY_SPECS.len();
        assert_eq!(human_official, PLAYTEST_HUMAN_OFFICIAL_COUNT);
        assert_eq!(human_official + 4, 60);

        let bot_official = BOT_BATTLEFIELD_SPECS.len()
            + BOT_HAND_SPECS.len()
            + BOT_GRAVEYARD_SPECS.len()
            + BOT_LIBRARY_SPECS.len();
        assert_eq!(bot_official, PLAYTEST_BOT_OFFICIAL_COUNT);
    }

    #[test]
    fn human_sandbox_nonbasic_slots_are_singleton_for_vintage_restricted_safety() {
        let mut seen = BTreeSet::new();
        for section in [
            HUMAN_BATTLEFIELD_SPECS,
            HUMAN_HAND_SPECS,
            HUMAN_GRAVEYARD_SPECS,
            HUMAN_LIBRARY_SPECS,
        ] {
            for slot in section {
                let primary = slot.candidates[0];
                if !is_basic_land_name(primary) {
                    assert!(
                        seen.insert(primary),
                        "duplicate non-basic card in human sandbox roster: {primary}"
                    );
                }
            }
        }
    }

    #[test]
    fn playtestable_layout_rejects_auxiliary_non_deck_layouts() {
        assert!(is_playtestable_custom_layout("normal"));
        assert!(is_playtestable_custom_layout("transform"));
        assert!(is_playtestable_custom_layout("planeswalker"));
        assert!(is_playtestable_custom_layout("saga"));
        assert!(!is_playtestable_custom_layout("token"));
        assert!(!is_playtestable_custom_layout("emblem"));
        assert!(!is_playtestable_custom_layout("plane"));
        assert!(!is_playtestable_custom_layout("scheme"));
        assert!(!is_playtestable_custom_layout("conspiracy"));
    }
}
