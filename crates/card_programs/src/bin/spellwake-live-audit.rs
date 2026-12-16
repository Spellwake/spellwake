//! All-34,911 Live GameState Execution Audit Harness.
//!
//! Compiles every canonical engine-supported card from a Scryfall JSONL[.gz] snapshot through
//! the exact production pipeline (`compile_card_program_for_audit`) and executes it inside a
//! rich, deterministic live `GameState` sandbox:
//!   1. Play / cast from hand (including stack-targeting counterspells, modal spells, X spells,
//!      multi-target spells, and additional-cost payments) and resolve all stack entries & prompts.
//!   2. Evaluate characteristics (`evaluated_characteristics()`), activate mana abilities and
//!      activated abilities, and resolve all resulting stack entries & prompts.
//!   3. Advance through combat (attack/block/damage), end step, next upkeep, and permanent death
//!      to exercise static layers, combat triggers, step triggers, and dies/LTB triggers.
//!
//! Reports panics, engine invariant faults, characteristic evaluation errors, prompt stalls,
//! and coverage metrics as structured JSON + JSONL.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Cursor, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use spellwake_card_programs::catalog_support::{
    compile_card_program_for_audit, vocabulary_with_extra_subtypes,
};
use spellwake_content::{
    BulkMetadata, CardBucket, CataloguePolicy, InventoryCard, inventory as build_inventory,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::SourceCost,
    characteristics::CardType,
    checks::CheckDecision,
    combat::{
        AttackDeclaration, BlockDeclaration, CombatDamageAssignment, CombatDecision, CombatRules,
    },
    damage::DamageAllocation,
    effects::{
        CastRecoveryChoice, CopyTargetChoice, DamageDecision, DecisionReply, DrawReplacementChoice,
        DrawReplacementDomain, EffectError, LibraryChoiceKind, LibraryTopReply,
        OptionalEffectChoice, PileChoice, ResolutionPaymentReply, SeedCard, ZoneOptionalAnswer,
        ZoneReplacementReply, ZoneReplacementRequest,
    },
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState, RuleFrame},
    land::{CardNameIndex, EntryChoice, EntryTap},
    mana::{
        CastMode, CastingPayment, FloatingMana, ManaAbilityRef, ManaCost, ManaPayment, ManaSpend,
        ManaType,
    },
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    occurrence::TriggerError,
    opening::{MulliganChoice, OpeningDecision},
    priority::{PriorityPhase, SeatId},
    program::{BodyTarget, Program, ProgramKind},
    setup::GameSeed,
    shuffle::EntropyTape,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{PromptChoiceReply, ResolvedPromptDomain},
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);
const MAX_RESOLUTION_STEPS: usize = 64;

#[derive(Deserialize)]
struct RawCardFace {
    #[serde(default)]
    oracle_id: Option<String>,
}

#[derive(Deserialize)]
struct RawCardHeader {
    #[serde(default)]
    id: String,
    #[serde(default)]
    oracle_id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    layout: String,
    #[serde(default)]
    set: Option<String>,
    #[serde(default)]
    set_name: Option<String>,
    #[serde(default)]
    set_type: Option<String>,
    #[serde(default)]
    type_line: Option<String>,
    #[serde(default)]
    digital: Option<bool>,
    #[serde(default)]
    games: Option<Vec<String>>,
    #[serde(default)]
    legalities: BTreeMap<String, String>,
    #[serde(default)]
    card_faces: Option<Vec<RawCardFace>>,
}

struct DedupRecord {
    bucket: CardBucket,
    subcategory: &'static str,
    is_base: bool,
    is_reversible: bool,
    line: String,
}

fn bucket_rank(bucket: CardBucket) -> u8 {
    match bucket {
        CardBucket::Collectible => 2,
        CardBucket::InGameOnly => 1,
        CardBucket::Excluded => 0,
    }
}

fn is_ordinary_base_format(legalities: &BTreeMap<String, String>) -> bool {
    CataloguePolicy::canonical().base_formats.iter().any(|fmt| {
        matches!(
            legalities.get(fmt.as_str()).map(String::as_str),
            Some("legal" | "restricted")
        )
    })
}

fn classify_header(policy: &CataloguePolicy, raw: &RawCardHeader) -> CardBucket {
    let has_paper = raw
        .games
        .as_ref()
        .is_none_or(|games| games.iter().any(|g| g.eq_ignore_ascii_case("paper")));
    policy.classify_printing_full(
        raw.set.as_deref().unwrap_or(""),
        raw.set_name.as_deref().unwrap_or(""),
        raw.set_type.as_deref(),
        raw.digital.unwrap_or(false),
        has_paper,
        &raw.layout,
        &raw.name,
        raw.type_line.as_deref(),
    )
}

fn classify_subcategory(
    policy: &CataloguePolicy,
    bucket: CardBucket,
    raw: &RawCardHeader,
) -> &'static str {
    let set_code = raw.set.as_deref().unwrap_or("").trim();
    let layout = raw.layout.trim();
    let contains_ci =
        |list: &[String], needle: &str| list.iter().any(|entry| entry.eq_ignore_ascii_case(needle));

    match bucket {
        CardBucket::Collectible => {
            if contains_ci(&policy.sticker_sheet_set_codes, set_code) {
                "collectible:sticker_sheets"
            } else if contains_ci(&policy.playtest_set_codes, set_code) {
                "collectible:playtest"
            } else if contains_ci(&policy.official_un_set_codes, set_code) {
                "collectible:un_sets"
            } else if contains_ci(&policy.included_collector_memorabilia_set_codes, set_code) {
                "collectible:collector_memorabilia"
            } else if is_ordinary_base_format(&raw.legalities) {
                "collectible:black_border_base_formats"
            } else {
                "collectible:black_border_other_or_banned"
            }
        }
        CardBucket::InGameOnly => {
            let g = &policy.in_game_only;
            if contains_ci(&g.planechase_layouts, layout)
                || contains_ci(&g.planechase_set_codes, set_code)
                || raw
                    .set_type
                    .as_deref()
                    .is_some_and(|st| contains_ci(&g.planechase_set_types, st))
            {
                "in_game_only:planechase"
            } else if contains_ci(&g.archenemy_layouts, layout)
                || contains_ci(&g.archenemy_set_codes, set_code)
                || raw
                    .set_type
                    .as_deref()
                    .is_some_and(|st| contains_ci(&g.archenemy_set_types, st))
            {
                "in_game_only:archenemy"
            } else if contains_ci(&g.pve_challenge_set_codes, set_code) {
                "in_game_only:pve_challenge"
            } else if layout.eq_ignore_ascii_case("emblem") {
                "in_game_only:emblem"
            } else if contains_ci(&g.token_and_emblem_layouts, layout)
                || raw
                    .set_type
                    .as_deref()
                    .is_some_and(|st| contains_ci(&g.token_set_types, st))
            {
                "in_game_only:token"
            } else {
                "in_game_only:other"
            }
        }
        CardBucket::Excluded => "excluded",
    }
}

fn canonical_card_key(raw: &RawCardHeader, seq: usize) -> String {
    if let Some(oid) = raw.oracle_id.as_deref()
        && !oid.trim().is_empty()
    {
        return oid.to_owned();
    }
    if let Some(faces) = raw.card_faces.as_ref() {
        let face_oids: Vec<&str> = faces
            .iter()
            .filter_map(|f| f.oracle_id.as_deref())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if let Some(&first_oid) = face_oids.first() {
            if raw.layout == "reversible_card" && face_oids.iter().all(|oid| *oid == first_oid) {
                return first_oid.to_owned();
            }
            return format!("face-oracle:{first_oid}");
        }
    }
    if !raw.id.trim().is_empty() {
        return format!("id:{}", raw.id);
    }
    format!("seq:{seq}")
}

fn load_creature_vocabulary(path: &Path) -> Result<Arc<CreatureTypeVocabulary>, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    let val: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("malformed vocab JSON: {e}"))?;
    let mut types = Vec::new();
    if let Some(arr) = val.get("members").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(s) = item.as_str() {
                types.push(s.to_owned());
            }
        }
    } else if let Some(arr) = val.get("entries").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(label) = item.get("canonical_label").and_then(|v| v.as_str()) {
                types.push(label.to_owned());
            }
        }
    } else if let Some(arr) = val.get("creature_types").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(s) = item.as_str() {
                types.push(s.to_owned());
            }
        }
    } else if let Some(arr) = val.as_array() {
        for item in arr {
            if let Some(s) = item.as_str() {
                types.push(s.to_owned());
            }
        }
    }
    if types.is_empty() {
        return Err("no creature types found in vocabulary file".to_owned());
    }
    types.sort();
    types.dedup();
    let base = CreatureTypeVocabulary::new("live-audit-v1".to_owned(), [0u8; 32], types)
        .map_err(|e| format!("failed to construct CreatureTypeVocabulary: {e:?}"))?;
    Ok(Arc::new(vocabulary_with_extra_subtypes(&base)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StressBoardPreset {
    Neutral,
    LayersAndHate,
    DoublersAndSuppression,
}

impl StressBoardPreset {
    fn tag(self) -> &'static str {
        match self {
            Self::Neutral => "neutral",
            Self::LayersAndHate => "stress_layers_hate",
            Self::DoublersAndSuppression => "stress_doublers_solemnity",
        }
    }
}

struct SandboxPrograms {
    bear: Program,
    myr: Program,
    flier: Program,
    enchantment: Program,
    artifact: Program,
    planeswalker: Program,
    plains: Program,
    island: Program,
    swamp: Program,
    mountain: Program,
    forest: Program,
    nonbasic_land: Program,
    bolt: Program,
    dummy_instant: Program,
    divination: Program,
    aura: Program,
    murder: Program,
    // Hostile stress-board fixtures (Wave 7)
    humility: Program,
    blood_moon: Program,
    rest_in_peace: Program,
    torpor_orb: Program,
    grafdiggers_cage: Program,
    panharmonicon: Program,
    doubling_season: Program,
    solemnity: Program,
}

fn compile_fixture(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    loyalty: Option<&str>,
    oracle_text: &str,
) -> Result<Program, String> {
    let mut obj = serde_json::json!({
        "object": "card",
        "id": format!("fixture-{name}"),
        "oracle_id": format!("fixture:{name}"),
        "name": name,
        "layout": "normal",
        "type_line": type_line,
        "oracle_text": oracle_text,
        "legalities": { "vintage": "legal" },
    });
    if let Some(mc) = mana_cost {
        obj["mana_cost"] = serde_json::json!(mc);
    }
    if let Some((p, t)) = pt {
        obj["power"] = serde_json::json!(p);
        obj["toughness"] = serde_json::json!(t);
    }
    if let Some(l) = loyalty {
        obj["loyalty"] = serde_json::json!(l);
    }
    let line = serde_json::to_string(&obj).map_err(|e| format!("fixture json '{name}': {e}"))?;
    let inv = build_inventory(
        Cursor::new(line.as_bytes()),
        BulkMetadata {
            object: "bulk_data".to_owned(),
            id: format!("fixture-{name}"),
            kind: "oracle_cards".to_owned(),
            updated_at: "2026-01-01T00:00:00Z".to_owned(),
            jsonl_download_uri: "https://data.scryfall.io/oracle-cards/fixture.jsonl.gz".to_owned(),
            compressed_size: line.len().max(1) as u64,
        },
        "0".repeat(64),
    )
    .map_err(|e| format!("fixture inventory '{name}': {e:?}"))?;
    let card = inv
        .cards
        .first()
        .ok_or_else(|| format!("fixture '{name}' missing from inventory"))?;
    let mut nonland = None;
    let prog = compile_card_program_for_audit(card, &inv, vocab, &mut nonland)
        .map_err(|e| format!("fixture '{name}' failed: {e}"))?;
    Ok(*prog)
}

fn build_sandbox_programs(vocab: &CreatureTypeVocabulary) -> Result<SandboxPrograms, String> {
    Ok(SandboxPrograms {
        bear: compile_fixture(
            vocab,
            "Grizzly Bears",
            "Creature — Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            None,
            "",
        )?,
        myr: compile_fixture(
            vocab,
            "Silver Myr",
            "Artifact Creature — Myr",
            Some("{2}"),
            Some(("1", "1")),
            None,
            "{T}: Add {U}.",
        )?,
        flier: compile_fixture(
            vocab,
            "Wind Drake",
            "Creature — Drake",
            Some("{2}{U}"),
            Some(("2", "2")),
            None,
            "Flying",
        )?,
        enchantment: compile_fixture(
            vocab,
            "Glorious Anthem",
            "Enchantment",
            Some("{1}{W}{W}"),
            None,
            None,
            "Creatures you control get +1/+1.",
        )?,
        artifact: compile_fixture(
            vocab,
            "Sol Ring",
            "Artifact",
            Some("{1}"),
            None,
            None,
            "{T}: Add {C}{C}.",
        )?,
        planeswalker: compile_fixture(
            vocab,
            "Jace Beleren",
            "Legendary Planeswalker — Jace",
            Some("{1}{U}{U}"),
            None,
            Some("3"),
            "+2: Each player draws a card.\n-1: Target player draws a card.",
        )?,
        plains: compile_fixture(
            vocab,
            "Plains",
            "Basic Land — Plains",
            None,
            None,
            None,
            "{T}: Add {W}.",
        )?,
        island: compile_fixture(
            vocab,
            "Island",
            "Basic Land — Island",
            None,
            None,
            None,
            "{T}: Add {U}.",
        )?,
        swamp: compile_fixture(
            vocab,
            "Swamp",
            "Basic Land — Swamp",
            None,
            None,
            None,
            "{T}: Add {B}.",
        )?,
        mountain: compile_fixture(
            vocab,
            "Mountain",
            "Basic Land — Mountain",
            None,
            None,
            None,
            "{T}: Add {R}.",
        )?,
        forest: compile_fixture(
            vocab,
            "Forest",
            "Basic Land — Forest",
            None,
            None,
            None,
            "{T}: Add {G}.",
        )?,
        nonbasic_land: compile_fixture(vocab, "Wastes", "Land", None, None, None, "{T}: Add {C}.")?,
        bolt: compile_fixture(
            vocab,
            "Lightning Bolt",
            "Instant",
            Some("{R}"),
            None,
            None,
            "Lightning Bolt deals 3 damage to any target.",
        )?,
        dummy_instant: compile_fixture(
            vocab,
            "Healing Salve",
            "Instant",
            Some("{W}"),
            None,
            None,
            "You gain 1 life.",
        )?,
        divination: compile_fixture(
            vocab,
            "Divination",
            "Sorcery",
            Some("{2}{U}"),
            None,
            None,
            "Draw two cards.",
        )?,
        aura: compile_fixture(
            vocab,
            "Holy Strength",
            "Enchantment — Aura",
            Some("{W}"),
            None,
            None,
            "Enchant creature\nEnchanted creature gets +1/+2.",
        )?,
        murder: compile_fixture(
            vocab,
            "Murder",
            "Instant",
            Some("{1}{B}{B}"),
            None,
            None,
            "Destroy target creature.",
        )?,
        humility: compile_fixture(
            vocab,
            "Humility",
            "Enchantment",
            Some("{2}{W}{W}"),
            None,
            None,
            "All creatures lose all abilities and have base power and toughness 1/1.",
        )?,
        blood_moon: compile_fixture(
            vocab,
            "Blood Moon",
            "Enchantment",
            Some("{2}{R}"),
            None,
            None,
            "Nonbasic lands are Mountains.",
        )?,
        rest_in_peace: compile_fixture(
            vocab,
            "Rest in Peace",
            "Enchantment",
            Some("{1}{W}"),
            None,
            None,
            "If a card or token would be put into a graveyard from anywhere, exile it instead.",
        )?,
        torpor_orb: compile_fixture(
            vocab,
            "Torpor Orb",
            "Artifact",
            Some("{2}"),
            None,
            None,
            "Creatures entering don't cause abilities to trigger.",
        )?,
        grafdiggers_cage: compile_fixture(
            vocab,
            "Grafdigger's Cage",
            "Artifact",
            Some("{1}"),
            None,
            None,
            "Creature cards in graveyards and libraries can't enter the battlefield.\nPlayers can't cast spells from graveyards or libraries.",
        )?,
        panharmonicon: compile_fixture(
            vocab,
            "Panharmonicon",
            "Artifact",
            Some("{4}"),
            None,
            None,
            "If an artifact or creature entering causes a triggered ability of a permanent you control to trigger, that ability triggers an additional time.",
        )?,
        doubling_season: compile_fixture(
            vocab,
            "Doubling Season",
            "Enchantment",
            Some("{4}{G}"),
            None,
            None,
            "If an effect would create one or more tokens under your control, it creates twice that many of those tokens instead.\nIf an effect would put one or more counters on a permanent you control, it puts twice that many of those counters on that permanent instead.",
        )?,
        solemnity: compile_fixture(
            vocab,
            "Solemnity",
            "Enchantment",
            Some("{2}{W}"),
            None,
            None,
            "Players can't get counters.\nCounters can't be put on artifacts, creatures, enchantments, or lands.",
        )?,
    })
}

fn build_sandbox_game(
    vocab: Arc<CreatureTypeVocabulary>,
    names: Arc<NameRules>,
    fixtures: &SandboxPrograms,
    test_program: Program,
    test_dest: ObjectDestination,
    preset: StressBoardPreset,
) -> Result<GameState, String> {
    let mut seeds = vec![
        // Card under test is always CardId(1)
        SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: test_dest,
            program: test_program,
        },
        // Alice battlefield: rich mix of permanent types
        SeedCard {
            card: CardId(2),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.bear.clone(),
        },
        SeedCard {
            card: CardId(3),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.myr.clone(),
        },
        SeedCard {
            card: CardId(4),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.flier.clone(),
        },
        SeedCard {
            card: CardId(5),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.enchantment.clone(),
        },
        SeedCard {
            card: CardId(6),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.artifact.clone(),
        },
        SeedCard {
            card: CardId(7),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.planeswalker.clone(),
        },
        SeedCard {
            card: CardId(8),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.plains.clone(),
        },
        SeedCard {
            card: CardId(9),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.island.clone(),
        },
        SeedCard {
            card: CardId(10),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.swamp.clone(),
        },
        SeedCard {
            card: CardId(11),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.mountain.clone(),
        },
        SeedCard {
            card: CardId(12),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.forest.clone(),
        },
        SeedCard {
            card: CardId(13),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.nonbasic_land.clone(),
        },
        // Bob battlefield
        SeedCard {
            card: CardId(14),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: fixtures.bear.clone(),
        },
        SeedCard {
            card: CardId(15),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: fixtures.flier.clone(),
        },
        SeedCard {
            card: CardId(16),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: fixtures.artifact.clone(),
        },
        SeedCard {
            card: CardId(17),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: fixtures.enchantment.clone(),
        },
        SeedCard {
            card: CardId(18),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: fixtures.planeswalker.clone(),
        },
        SeedCard {
            card: CardId(19),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: fixtures.forest.clone(),
        },
        SeedCard {
            card: CardId(20),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: fixtures.mountain.clone(),
        },
        // Alice hand (for discard / reveal / additional costs)
        SeedCard {
            card: CardId(21),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: fixtures.bear.clone(),
        },
        SeedCard {
            card: CardId(22),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: fixtures.bolt.clone(),
        },
        SeedCard {
            card: CardId(23),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: fixtures.murder.clone(),
        },
        // Bob hand (includes dummy instant for counterspell tests)
        SeedCard {
            card: CardId(24),
            owner: BOB,
            destination: ObjectDestination::Hand,
            program: fixtures.dummy_instant.clone(),
        },
        SeedCard {
            card: CardId(25),
            owner: BOB,
            destination: ObjectDestination::Hand,
            program: fixtures.bear.clone(),
        },
        // Alice graveyard (diverse types for reanimate, flashback, delve, delirium, escape)
        SeedCard {
            card: CardId(26),
            owner: ALICE,
            destination: ObjectDestination::Graveyard,
            program: fixtures.bear.clone(),
        },
        SeedCard {
            card: CardId(27),
            owner: ALICE,
            destination: ObjectDestination::Graveyard,
            program: fixtures.bolt.clone(),
        },
        SeedCard {
            card: CardId(28),
            owner: ALICE,
            destination: ObjectDestination::Graveyard,
            program: fixtures.divination.clone(),
        },
        SeedCard {
            card: CardId(29),
            owner: ALICE,
            destination: ObjectDestination::Graveyard,
            program: fixtures.artifact.clone(),
        },
        SeedCard {
            card: CardId(30),
            owner: ALICE,
            destination: ObjectDestination::Graveyard,
            program: fixtures.enchantment.clone(),
        },
        SeedCard {
            card: CardId(31),
            owner: ALICE,
            destination: ObjectDestination::Graveyard,
            program: fixtures.forest.clone(),
        },
        // Bob graveyard
        SeedCard {
            card: CardId(32),
            owner: BOB,
            destination: ObjectDestination::Graveyard,
            program: fixtures.bear.clone(),
        },
        SeedCard {
            card: CardId(33),
            owner: BOB,
            destination: ObjectDestination::Graveyard,
            program: fixtures.bolt.clone(),
        },
        SeedCard {
            card: CardId(34),
            owner: BOB,
            destination: ObjectDestination::Graveyard,
            program: fixtures.forest.clone(),
        },
        // Exile
        SeedCard {
            card: CardId(35),
            owner: ALICE,
            destination: ObjectDestination::Exile,
            program: fixtures.bear.clone(),
        },
        SeedCard {
            card: CardId(36),
            owner: BOB,
            destination: ObjectDestination::Exile,
            program: fixtures.bear.clone(),
        },
    ];
    match preset {
        StressBoardPreset::Neutral => {}
        StressBoardPreset::LayersAndHate => {
            seeds.push(SeedCard {
                card: CardId(900),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: fixtures.humility.clone(),
            });
            seeds.push(SeedCard {
                card: CardId(901),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: fixtures.blood_moon.clone(),
            });
            seeds.push(SeedCard {
                card: CardId(902),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: fixtures.rest_in_peace.clone(),
            });
            seeds.push(SeedCard {
                card: CardId(903),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: fixtures.torpor_orb.clone(),
            });
            seeds.push(SeedCard {
                card: CardId(904),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: fixtures.grafdiggers_cage.clone(),
            });
        }
        StressBoardPreset::DoublersAndSuppression => {
            seeds.push(SeedCard {
                card: CardId(910),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: fixtures.panharmonicon.clone(),
            });
            seeds.push(SeedCard {
                card: CardId(911),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: fixtures.doubling_season.clone(),
            });
            seeds.push(SeedCard {
                card: CardId(912),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: fixtures.solemnity.clone(),
            });
        }
    }
    // Alice library (10 diverse cards)
    let lib_cards = [
        &fixtures.bear,
        &fixtures.forest,
        &fixtures.bolt,
        &fixtures.artifact,
        &fixtures.aura,
        &fixtures.divination,
        &fixtures.plains,
        &fixtures.flier,
        &fixtures.enchantment,
        &fixtures.myr,
    ];
    for (idx, prog) in lib_cards.iter().enumerate() {
        seeds.push(SeedCard {
            card: CardId(40 + idx as u64),
            owner: ALICE,
            destination: ObjectDestination::LibraryTop,
            program: (*prog).clone(),
        });
    }
    // Bob library (6 cards)
    for idx in 0..6u64 {
        seeds.push(SeedCard {
            card: CardId(60 + idx),
            owner: BOB,
            destination: ObjectDestination::LibraryTop,
            program: if idx % 2 == 0 {
                fixtures.bear.clone()
            } else {
                fixtures.forest.clone()
            },
        });
    }

    let battlefield_order: Vec<CardId> = seeds
        .iter()
        .filter(|s| matches!(s.destination, ObjectDestination::Battlefield { .. }))
        .map(|s| s.card)
        .collect();
    let mut mana = Vec::new();
    for seat in [ALICE, BOB] {
        for mt in [
            ManaType::White,
            ManaType::Blue,
            ManaType::Black,
            ManaType::Red,
            ManaType::Green,
            ManaType::Colourless,
        ] {
            mana.push(FloatingMana {
                player: seat,
                mana_type: mt,
                amount: 12.into(),
            });
        }
    }

    let context = GameContext::new(
        "live-audit".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "all-34911-live-audit".into(),
        vocab.id(),
        names.id(),
    )
    .map_err(|e| format!("GameContext::new failed: {e:?}"))?;

    let seed = GameSeed::with_uniform_life(
        vec![ALICE, BOB],
        ALICE,
        seeds,
        battlefield_order,
        mana,
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    let game = GameState::initialize_scheduled(
        GameId(990_001),
        context,
        seed,
        TurnStart {
            number: 3,
            step: Step::PrecombatMain,
        },
    )
    .map_err(|e| format!("initialize_scheduled failed: {e:?}"))?
    .into_state()
    .with_entropy(EntropyTape::new(vec![3; 128]));
    Ok(game)
}

fn is_engine_invariant_fault(err: &GameError) -> bool {
    matches!(
        err,
        GameError::Effect(
            EffectError::InconsistentProgram
                | EffectError::Trigger(TriggerError::InvalidWorld)
                | EffectError::WrongResolutionFrame
                | EffectError::UnknownObject
                | EffectError::CharacteristicInvariant(_)
        ) | GameError::UnexpectedKernelPhase
            | GameError::RevisionExhausted
            | GameError::DecisionIdentityExhausted
    )
}

fn build_mana_payment_for_cost(
    game: &GameState,
    actor: SeatId,
    cost: &ManaCost,
    extra_generic: i64,
) -> Option<ManaPayment> {
    let mut avail: BTreeMap<ManaType, i64> = BTreeMap::new();
    for mt in [
        ManaType::White,
        ManaType::Blue,
        ManaType::Black,
        ManaType::Red,
        ManaType::Green,
        ManaType::Colourless,
    ] {
        let amt = game.execution().mana(actor, mt).to_usize().unwrap_or(0) as i64;
        if amt > 0 {
            avail.insert(mt, amt);
        }
    }
    let mut spend: BTreeMap<ManaType, i64> = BTreeMap::new();
    for (&mt, req) in &cost.required {
        let need = req.to_usize().unwrap_or(0) as i64;
        if need == 0 {
            continue;
        }
        let have = avail.get(&mt).copied().unwrap_or(0);
        if have < need {
            return None;
        }
        avail.insert(mt, have - need);
        *spend.entry(mt).or_default() += need;
    }
    let mut generic_left = cost.generic.to_usize().unwrap_or(0) as i64 + extra_generic;
    for mt in [
        ManaType::Colourless,
        ManaType::White,
        ManaType::Blue,
        ManaType::Black,
        ManaType::Red,
        ManaType::Green,
    ] {
        if generic_left <= 0 {
            break;
        }
        let have = avail.get(&mt).copied().unwrap_or(0);
        if have > 0 {
            let take = have.min(generic_left);
            avail.insert(mt, have - take);
            *spend.entry(mt).or_default() += take;
            generic_left -= take;
        }
    }
    if generic_left > 0 {
        return None;
    }
    Some(ManaPayment {
        spend: spend
            .into_iter()
            .filter(|(_, amt)| *amt > 0)
            .map(|(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    })
}

fn build_exhaustive_replies(
    game: &GameState,
    frame: &RuleFrame,
    vocab: &CreatureTypeVocabulary,
    attack_card_id: Option<ObjectId>,
    step_idx: usize,
) -> Vec<DecisionReply> {
    let mut out = Vec::new();
    match frame {
        RuleFrame::Mutation(_) => {
            out.push(DecisionReply::MutateOnTop(true));
            out.push(DecisionReply::MutateOnTop(false));
        }
        RuleFrame::CounterReplacement(cr) => {
            out.push(DecisionReply::ApplyCounterDoublersFirst(cr.doublers()));
            out.push(DecisionReply::ApplyCounterDoublersFirst(0));
        }
        RuleFrame::CastRecovery(_) => {
            out.push(DecisionReply::CastRecovery(CastRecoveryChoice::Abandon));
        }
        RuleFrame::LinkedAuraChoice(f) => {
            for &t in f.domain().iter().take(4) {
                out.push(DecisionReply::LinkedAuraChoice(t));
            }
        }
        RuleFrame::LinkedReturnOrder(f) => {
            out.push(DecisionReply::LinkedReturnOrder(f.objects().to_vec()));
        }
        RuleFrame::EntryChoice(ec) => {
            push_entry_choice_replies(
                game,
                ec.chooser(),
                ec.rule(),
                ec.card_names().len(),
                ec.eligible_reveals(),
                vocab,
                false,
                &mut out,
            );
        }
        RuleFrame::TokenEntryChoice(tc) => {
            push_entry_choice_replies(
                game,
                tc.chooser(),
                tc.rule(),
                tc.card_names().len(),
                tc.eligible_reveals(),
                vocab,
                true,
                &mut out,
            );
        }
        RuleFrame::TokenAuraChoice(ta) => {
            for &t in ta.domain().iter().take(4) {
                out.push(DecisionReply::TokenAuraChoice(t));
            }
        }
        RuleFrame::ZoneReplacement(zr) => match zr.request() {
            ZoneReplacementRequest::Select { applications } => {
                for &app in applications.iter().take(3) {
                    out.push(DecisionReply::ZoneReplacement(
                        ZoneReplacementReply::Select(app),
                    ));
                }
            }
            ZoneReplacementRequest::ConfirmOptional { .. } => {
                out.push(DecisionReply::ZoneReplacement(
                    ZoneReplacementReply::Optional(ZoneOptionalAnswer::Apply),
                ));
                out.push(DecisionReply::ZoneReplacement(
                    ZoneReplacementReply::Optional(ZoneOptionalAnswer::Decline),
                ));
            }
            ZoneReplacementRequest::Devour { choices, .. } => {
                if let Some(&first) = choices.first() {
                    out.push(DecisionReply::ZoneReplacement(
                        ZoneReplacementReply::Devour(Some(first)),
                    ));
                }
                out.push(DecisionReply::ZoneReplacement(
                    ZoneReplacementReply::Devour(None),
                ));
            }
            ZoneReplacementRequest::DevourGraveyardOrder { choices } => {
                if let Some(&first) = choices.first() {
                    out.push(DecisionReply::ZoneReplacement(
                        ZoneReplacementReply::DevourGraveyardOrder(first),
                    ));
                }
            }
            ZoneReplacementRequest::Amplify { choices, .. } => {
                if let Some(&first) = choices.first() {
                    out.push(DecisionReply::ZoneReplacement(
                        ZoneReplacementReply::Amplify(Some(first)),
                    ));
                }
                out.push(DecisionReply::ZoneReplacement(
                    ZoneReplacementReply::Amplify(None),
                ));
            }
            ZoneReplacementRequest::EntryController { opponents, .. } => {
                if let Some(&opp) = opponents.first() {
                    out.push(DecisionReply::ZoneReplacement(
                        ZoneReplacementReply::EntryController(opp),
                    ));
                }
            }
            ZoneReplacementRequest::EntryCopy {
                donors,
                battlefield_donors,
                ..
            } => {
                if let Some(&first) = donors.first() {
                    out.push(DecisionReply::ZoneReplacement(
                        ZoneReplacementReply::EntryCopy(Some(first)),
                    ));
                }
                if let Some(&(perm, _)) = battlefield_donors.first() {
                    out.push(DecisionReply::ZoneReplacement(
                        ZoneReplacementReply::EntryCopyFromPermanent(perm),
                    ));
                }
                out.push(DecisionReply::ZoneReplacement(
                    ZoneReplacementReply::EntryCopy(None),
                ));
            }
        },
        RuleFrame::LibraryTop(lt) => match lt.kind() {
            LibraryChoiceKind::Scry => {
                out.push(DecisionReply::LibraryTop(LibraryTopReply::Scry {
                    top_first: lt.domain_top_first().to_vec(),
                    bottom_top_first: Vec::new(),
                }));
            }
            LibraryChoiceKind::Surveil => {
                out.push(DecisionReply::LibraryTop(LibraryTopReply::Surveil {
                    top_first: lt.domain_top_first().to_vec(),
                    to_graveyard: Vec::new(),
                }));
            }
            LibraryChoiceKind::Search => {
                let elig = lt.eligible_results();
                if lt.is_bounded_batch_search() {
                    let limit = lt.search_batch_limit();
                    let take = limit.min(elig.len());
                    if take > 0 {
                        out.push(DecisionReply::LibraryTop(
                            LibraryTopReply::SearchWithEntryColors {
                                selected: elig.iter().copied().take(take).collect(),
                                colors: Vec::new(),
                            },
                        ));
                        if take > 1 {
                            out.push(DecisionReply::LibraryTop(
                                LibraryTopReply::SearchWithEntryColors {
                                    selected: vec![elig[0]],
                                    colors: Vec::new(),
                                },
                            ));
                        }
                    }
                    out.push(DecisionReply::LibraryTop(
                        LibraryTopReply::SearchWithEntryColors {
                            selected: Vec::new(),
                            colors: Vec::new(),
                        },
                    ));
                }
                out.push(DecisionReply::LibraryTop(LibraryTopReply::Search {
                    selected: elig.first().copied(),
                }));
                out.push(DecisionReply::LibraryTop(LibraryTopReply::Search {
                    selected: None,
                }));
                if elig.len() >= 2 {
                    out.push(DecisionReply::LibraryTop(
                        LibraryTopReply::SearchBattlefield {
                            selected_in_timestamp_order: elig.iter().copied().take(2).collect(),
                        },
                    ));
                }
                if elig.len() >= 3 {
                    out.push(DecisionReply::LibraryTop(
                        LibraryTopReply::SearchBattlefield {
                            selected_in_timestamp_order: elig.iter().copied().take(3).collect(),
                        },
                    ));
                }
                if let Some(&first) = elig.first() {
                    out.push(DecisionReply::LibraryTop(
                        LibraryTopReply::SearchBattlefield {
                            selected_in_timestamp_order: vec![first],
                        },
                    ));
                }
                out.push(DecisionReply::LibraryTop(
                    LibraryTopReply::SearchBattlefield {
                        selected_in_timestamp_order: Vec::new(),
                    },
                ));
                out.push(DecisionReply::LibraryTop(LibraryTopReply::SearchSplit {
                    battlefield: elig.first().copied(),
                    hand: elig.get(1).copied(),
                }));
                out.push(DecisionReply::LibraryTop(LibraryTopReply::SearchSplit {
                    battlefield: elig.first().copied(),
                    hand: None,
                }));
                out.push(DecisionReply::LibraryTop(LibraryTopReply::SearchSplit {
                    battlefield: None,
                    hand: None,
                }));
                out.push(DecisionReply::LibraryTop(
                    LibraryTopReply::SearchHandGraveyard {
                        hand: elig.first().copied(),
                        graveyard: elig.get(1).copied(),
                    },
                ));
                out.push(DecisionReply::LibraryTop(
                    LibraryTopReply::SearchHandGraveyard {
                        hand: None,
                        graveyard: None,
                    },
                ));
            }
        },
        RuleFrame::ResolutionSelect(rs) => {
            let mut cands = rs.domain().to_vec();
            cands.truncate(rs.required().min(cands.len()));
            out.push(DecisionReply::SelectResolution(cands));
        }
        RuleFrame::ResolutionGraveyardOrder(rgo) => {
            out.push(DecisionReply::OrderResolutionGraveyard(
                rgo.domain().to_vec(),
            ));
        }
        RuleFrame::OptionalEffect(_) => {
            if step_idx >= 8 {
                out.push(DecisionReply::OptionalEffect(OptionalEffectChoice::Decline));
                out.push(DecisionReply::OptionalEffect(OptionalEffectChoice::Take));
            } else {
                out.push(DecisionReply::OptionalEffect(OptionalEffectChoice::Take));
                out.push(DecisionReply::OptionalEffect(OptionalEffectChoice::Decline));
            }
        }
        RuleFrame::ReplacementChooser(rc) => {
            if let Some(&seat) = rc.candidates().first() {
                out.push(DecisionReply::ReplacementChooser(seat));
            }
        }
        RuleFrame::ResolutionPayment(_) => {
            out.push(DecisionReply::ResolutionPayment(
                ResolutionPaymentReply::Decline,
            ));
        }
        RuleFrame::MyriadDefender(md) => {
            if let Some(d) = md.defenders().next() {
                out.push(DecisionReply::MyriadDefender(Some(d)));
            }
            out.push(DecisionReply::MyriadDefender(None));
        }
        RuleFrame::ReselectAttackDefender(ad) => {
            if let Some(d) = ad.defenders().next() {
                out.push(DecisionReply::ReselectAttackDefender(Some(d)));
            }
            out.push(DecisionReply::ReselectAttackDefender(None));
        }
        RuleFrame::TokenDefender(td) => {
            if let Some(d) = td.defenders().next() {
                out.push(DecisionReply::TokenDefender(d));
            }
        }
        RuleFrame::TransformOrder(tr) => {
            out.push(DecisionReply::TransformOrder(tr.objects().to_vec()));
        }
        RuleFrame::UntapKeepTapped(uk) => {
            out.push(DecisionReply::UntapKeepTapped(Vec::new()));
            out.push(DecisionReply::UntapKeepTapped(uk.objects().to_vec()));
        }
        RuleFrame::TimestampOrder(ts) => {
            out.push(DecisionReply::TimestampOrder(
                ts.members().iter().map(|m| m.member).collect(),
            ));
        }
        RuleFrame::Checks(check) => match check {
            CheckDecision::CleanupDiscard(d) | CheckDecision::CleanupSelect(d) => {
                let mut hand = d.domain().to_vec();
                hand.truncate(d.required().min(hand.len()));
                out.push(DecisionReply::Discard(hand));
            }
            CheckDecision::Legend(frame) => {
                if let Some(conflict) = frame.conflicts().first()
                    && let Some(&keep) = conflict.domain().first()
                {
                    out.push(DecisionReply::KeepLegend {
                        conflict: conflict.id(),
                        keep,
                    });
                }
            }
            CheckDecision::GraveyardOrder(og) => {
                out.push(DecisionReply::OrderGraveyard(og.domain().to_vec()));
            }
            CheckDecision::ReturnCommanders(rc) => {
                out.push(DecisionReply::ReturnCommanders(rc.domain().to_vec()));
            }
            CheckDecision::BattleProtector(bp) => {
                if let Some(&opp) = bp.domain().first() {
                    out.push(DecisionReply::OpponentChoice(opp));
                }
            }
        },
        RuleFrame::Triggers(order) => {
            out.push(DecisionReply::OrderTriggers(order.instances().to_vec()));
        }
        RuleFrame::TriggerTarget(tgt) => {
            if let Some(modal) = tgt.modal() {
                let min = usize::from(modal.minimum);
                if modal.optional || min == 0 {
                    out.push(DecisionReply::TriggerModes(Vec::new()));
                }
                let mut picked = Vec::new();
                for mode in &modal.modes {
                    if picked.len() >= min.max(1) {
                        break;
                    }
                    if let Some((m_min, _)) = mode.multiple {
                        if mode.targets.len() >= m_min {
                            picked.push(CastMode {
                                mode: mode.index,
                                target: None,
                                targets: mode.targets.iter().copied().take(m_min).collect(),
                            });
                        }
                    } else if mode.target_required {
                        if let Some(&t) = mode.targets.first() {
                            picked.push(CastMode {
                                mode: mode.index,
                                target: Some(t),
                                targets: Vec::new(),
                            });
                        }
                    } else {
                        picked.push(CastMode {
                            mode: mode.index,
                            target: None,
                            targets: Vec::new(),
                        });
                    }
                }
                if !picked.is_empty() {
                    out.push(DecisionReply::TriggerModes(picked));
                }
            } else if let Some(slots) = tgt.target_slots() {
                let mut slot_targets: Vec<Vec<TargetRef>> = Vec::with_capacity(slots.len());
                let mut target_division = Vec::new();
                for slot in slots {
                    let min = slot.minimum;
                    let count = if let Some(total) = slot.division_total {
                        if min == 0 && total > 0 && !slot.targets.is_empty() {
                            1
                        } else {
                            min.min(usize::from(total))
                        }
                    } else {
                        min
                    };
                    let chosen: Vec<TargetRef> = slot
                        .targets
                        .iter()
                        .copied()
                        .filter(|cand| {
                            !slot.relations.iter().any(|rel| {
                                matches!(
                                    rel,
                                    spellwake_engine::program::TargetSlotRelation::DistinctFromSlot(
                                        prior
                                    ) if slot_targets
                                        .get(usize::from(*prior))
                                        .is_some_and(|prev| prev.contains(cand))
                                )
                            })
                        })
                        .take(count)
                        .collect();
                    if let Some(total) = slot.division_total
                        && !chosen.is_empty()
                    {
                        let k = u16::try_from(chosen.len()).unwrap_or(1);
                        if total >= k {
                            target_division.push(total - (k - 1));
                            target_division.extend(std::iter::repeat_n(1, chosen.len() - 1));
                        }
                    }
                    slot_targets.push(chosen);
                }
                out.push(DecisionReply::TriggerSlotTargets {
                    slot_targets,
                    target_division,
                });
            } else if let Some((min, max)) = tgt
                .permanent_target_bounds()
                .or_else(|| tgt.ordered_any_target_bounds())
            {
                let dom = tgt.domain();
                let mut cands = dom.to_vec();
                cands.truncate(max.min(cands.len()).max(min.min(cands.len())));
                out.push(DecisionReply::TriggerPermanentTargets(cands));
                let mut min_cands = dom.to_vec();
                min_cands.truncate(min.min(min_cands.len()));
                out.push(DecisionReply::TriggerPermanentTargets(min_cands));
                // Also try distinct pairs (including head+tail for cross-controller/player pairs)
                // when multi-target constraints reject the prefix slice.
                if min <= 2 && max >= 2 && dom.len() >= 2 {
                    out.push(DecisionReply::TriggerPermanentTargets(vec![
                        dom[0],
                        dom[dom.len() - 1],
                    ]));
                    out.push(DecisionReply::TriggerPermanentTargets(vec![
                        dom[dom.len() - 1],
                        dom[0],
                    ]));
                    for i in 0..dom.len().min(6) {
                        for j in (i + 1)..dom.len().min(6) {
                            out.push(DecisionReply::TriggerPermanentTargets(vec![dom[i], dom[j]]));
                        }
                    }
                }
                if min <= 1 && max >= 1 {
                    for &t in dom.iter().take(6) {
                        out.push(DecisionReply::TriggerPermanentTargets(vec![t]));
                    }
                }
            } else if let Some(&pick) = tgt.domain().first() {
                out.push(DecisionReply::TriggerTarget(pick));
            }
        }
        RuleFrame::Opening(opening) => match opening {
            OpeningDecision::Declare { .. } => {
                out.push(DecisionReply::Mulligan(MulliganChoice::Keep));
            }
            OpeningDecision::Bottom { hand, count, .. } => {
                out.push(DecisionReply::Bottom(
                    hand.iter().copied().take(*count).collect(),
                ));
            }
            OpeningDecision::PregameBattlefield { .. } | OpeningDecision::PregameExile { .. } => {
                out.push(DecisionReply::OpeningBattlefield(Vec::new()));
            }
        },
        RuleFrame::CopyTargets(_) => {
            out.push(DecisionReply::CopyTargets(CopyTargetChoice::Retain));
        }
        RuleFrame::Damage(dmg) => match dmg {
            DamageDecision::Order(order) => {
                if let Some(&app) = order.applications().first() {
                    out.push(DecisionReply::DamageOrder(app));
                }
            }
            DamageDecision::Allocation(frame) => {
                let mut allocs = Vec::new();
                let mut rem = frame.required().to_usize().unwrap_or(0) as i64;
                for dom in frame.eligible() {
                    if rem <= 0 {
                        break;
                    }
                    let take = rem.min(dom.amount().to_usize().unwrap_or(0) as i64);
                    if take > 0 {
                        allocs.push(DamageAllocation {
                            attempt: dom.attempt(),
                            amount: RulesInteger::from(take),
                        });
                        rem -= take;
                    }
                }
                out.push(DecisionReply::AllocatePrevention(allocs));
            }
        },
        RuleFrame::ManaColor(mc) => {
            if let Some(&c) = mc.colors().iter().next() {
                out.push(DecisionReply::ManaColor(c));
            }
        }
        RuleFrame::ResolutionManaColor(rmc) => {
            if rmc.split().is_some() {
                out.push(DecisionReply::SplitMana(1.into()));
                out.push(DecisionReply::SplitMana(0.into()));
            }
            if let Some(&c) = rmc.colors().iter().next() {
                out.push(DecisionReply::ManaColor(c));
            }
        }
        RuleFrame::OptionIndex(oi) => {
            for idx in 0..oi.labels().len().min(3) {
                out.push(DecisionReply::OptionIndex(u8::try_from(idx).unwrap_or(0)));
            }
        }
        RuleFrame::PromptChoice(pf) => match &pf.domain {
            ResolvedPromptDomain::Objects {
                candidates,
                min,
                max,
                ..
            } => {
                let hi = (*max).min(candidates.len());
                let lo = (*min).min(candidates.len());
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Objects(
                    candidates.iter().copied().take(hi).collect(),
                )));
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Objects(
                    candidates.iter().copied().take(lo).collect(),
                )));
                for k in (lo..=hi).rev().take(6) {
                    out.push(DecisionReply::PromptChoice(PromptChoiceReply::Objects(
                        candidates.iter().copied().take(k).collect(),
                    )));
                }
            }
            ResolvedPromptDomain::Players {
                candidates,
                min,
                max,
            } => {
                let take = usize::from(*max)
                    .min(candidates.len())
                    .max(usize::from(*min).min(candidates.len()));
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Players(
                    candidates.iter().copied().take(take).collect(),
                )));
            }
            ResolvedPromptDomain::Options {
                labels, min, max, ..
            } => {
                let take = usize::from(*min)
                    .min(labels.len())
                    .max(1.min(usize::from(*max).min(labels.len())));
                if take == 1
                    && let Some(stop_idx) = labels.iter().position(|l| {
                        let low = l.to_ascii_lowercase();
                        low.contains("stop") || low == "no" || low.contains("decline")
                    })
                {
                    out.push(DecisionReply::PromptChoice(PromptChoiceReply::Options(
                        vec![u8::try_from(stop_idx).unwrap_or(0)],
                    )));
                }
                let idxs: Vec<u8> = (0..take).map(|i| u8::try_from(i).unwrap_or(0)).collect();
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Options(
                    idxs,
                )));
                if *min == 0 {
                    out.push(DecisionReply::PromptChoice(PromptChoiceReply::Options(
                        Vec::new(),
                    )));
                }
            }
            ResolvedPromptDomain::Number { min, max } => {
                let lo = min.to_usize().unwrap_or(0);
                let hi = max.to_usize().unwrap_or(lo);
                let pick = lo.saturating_add(1).min(hi);
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Number(
                    RulesInteger::from(i64::try_from(pick).unwrap_or(1)),
                )));
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Number(
                    min.clone(),
                )));
            }
            ResolvedPromptDomain::Color { allowed } => {
                if let Some(&c) = allowed.iter().next() {
                    out.push(DecisionReply::PromptChoice(PromptChoiceReply::Color(c)));
                }
            }
            ResolvedPromptDomain::CardType { allowed } => {
                if let Some(&ct) = allowed.first() {
                    out.push(DecisionReply::PromptChoice(PromptChoiceReply::CardType(ct)));
                }
            }
            ResolvedPromptDomain::CardName { .. } => {
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::CardName(
                    "Grizzly Bears".to_owned(),
                )));
            }
            ResolvedPromptDomain::Text { .. } => {
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Text(
                    "a".to_owned(),
                )));
            }
            ResolvedPromptDomain::Targets {
                candidates,
                min,
                max,
            } => {
                let take = (*max)
                    .min(candidates.len())
                    .max((*min).min(candidates.len()));
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Targets(
                    candidates.iter().copied().take(take.min(2)).collect(),
                )));
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Targets(
                    candidates
                        .iter()
                        .copied()
                        .take((*min).min(candidates.len()))
                        .collect(),
                )));
            }
            ResolvedPromptDomain::CreatureType { allowed } => {
                if let Some(&ct) = allowed.first() {
                    out.push(DecisionReply::PromptChoice(
                        PromptChoiceReply::CreatureType(ct),
                    ));
                }
            }
            ResolvedPromptDomain::BasicLandType { allowed } => {
                if let Some(&blt) = allowed.first() {
                    out.push(DecisionReply::PromptChoice(
                        PromptChoiceReply::BasicLandType(blt),
                    ));
                }
            }
            ResolvedPromptDomain::PlaneswalkerType { allowed } => {
                if let Some(&pw) = allowed.first() {
                    out.push(DecisionReply::PromptChoice(
                        PromptChoiceReply::PlaneswalkerType(pw),
                    ));
                }
            }
            ResolvedPromptDomain::Artist => {
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Artist(
                    "Chris Rahn".to_owned(),
                )));
            }
            ResolvedPromptDomain::ArtistExcluding(excl) => {
                let pick = if excl == "Chris Rahn" {
                    "Rebecca Guay"
                } else {
                    "Chris Rahn"
                };
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Artist(
                    pick.to_owned(),
                )));
            }
            ResolvedPromptDomain::Partition {
                candidates,
                pile_count,
                min_per_pile,
            } => {
                let count = usize::from((*pile_count).max(1));
                let mut piles = vec![Vec::new(); count];
                let min_p = usize::from(*min_per_pile);
                let mut idx = 0usize;
                for pile in &mut piles {
                    for _ in 0..min_p {
                        if let Some(&obj) = candidates.get(idx) {
                            pile.push(obj);
                            idx += 1;
                        }
                    }
                }
                while let Some(&obj) = candidates.get(idx) {
                    piles[idx % count].push(obj);
                    idx += 1;
                }
                out.push(DecisionReply::PromptChoice(PromptChoiceReply::Partition(
                    piles,
                )));
            }
            ResolvedPromptDomain::Distribute { candidates, total } => {
                let mut dist = BTreeMap::new();
                if let Some(&first) = candidates.first() {
                    dist.insert(first, *total);
                }
                out.push(DecisionReply::PromptChoice(
                    PromptChoiceReply::Distribution(dist),
                ));
            }
        },
        RuleFrame::RevealedPiles(rp) => match rp.choice() {
            PileChoice::Divide(domain) => {
                let half = domain.len() / 2;
                out.push(DecisionReply::SelectResolution(
                    domain.iter().copied().take(half).collect(),
                ));
                out.push(DecisionReply::SelectResolution(domain.clone()));
            }
            PileChoice::Take { .. } => {
                out.push(DecisionReply::ChoosePile(1));
                out.push(DecisionReply::ChoosePile(2));
            }
            PileChoice::GraveyardOrder(domain) | PileChoice::BottomOrder(domain) => {
                out.push(DecisionReply::OrderResolutionGraveyard(domain.clone()));
            }
        },
        RuleFrame::DrawReplacement(dr) => match &dr.domain {
            DrawReplacementDomain::Dredge(cards) => {
                if let Some(&c) = cards.first() {
                    out.push(DecisionReply::DrawReplacement(
                        DrawReplacementChoice::Dredge(Some(c)),
                    ));
                }
                out.push(DecisionReply::DrawReplacement(
                    DrawReplacementChoice::Dredge(None),
                ));
            }
            DrawReplacementDomain::Collector(seats) => {
                if let Some(&s) = seats.first() {
                    out.push(DecisionReply::DrawReplacement(
                        DrawReplacementChoice::Collector(s),
                    ));
                }
            }
            DrawReplacementDomain::OrderSources(sources) => {
                if let Some(&src) = sources.first() {
                    out.push(DecisionReply::DrawReplacement(
                        DrawReplacementChoice::Source(src),
                    ));
                }
            }
            DrawReplacementDomain::RevealOpponentPayLife { .. } => {
                out.push(DecisionReply::DrawReplacement(
                    DrawReplacementChoice::PayLifeToMill(false),
                ));
                out.push(DecisionReply::DrawReplacement(
                    DrawReplacementChoice::PayLifeToMill(true),
                ));
            }
            DrawReplacementDomain::Miracle { .. } => {
                out.push(DecisionReply::DrawReplacement(
                    DrawReplacementChoice::Miracle(false),
                ));
            }
            DrawReplacementDomain::LandKind => {
                out.push(DecisionReply::DrawReplacement(DrawReplacementChoice::Land));
            }
            DrawReplacementDomain::Bottom(cards) => {
                out.push(DecisionReply::DrawReplacement(
                    DrawReplacementChoice::Bottom(cards.clone()),
                ));
            }
            DrawReplacementDomain::OpponentLibrary(seats) => {
                if let Some(&s) = seats.first() {
                    out.push(DecisionReply::DrawReplacement(
                        DrawReplacementChoice::OpponentLibrary(s),
                    ));
                }
            }
        },
        RuleFrame::OpponentChoice(oc) => {
            if let Some(&opp) = oc.opponents().first() {
                out.push(DecisionReply::OpponentChoice(opp));
            }
        }
        RuleFrame::DamageSourceChoice(dsc) => {
            if let Some(&src) = dsc.sources().first() {
                out.push(DecisionReply::ChooseDamageSource(src));
            }
        }
        RuleFrame::Combat(combat) => match combat {
            CombatDecision::Attackers(atk) => {
                if let Some(&def) = atk.defenders().first() {
                    if !atk.required_attacks().is_empty() {
                        let req_decls: Vec<AttackDeclaration> = atk
                            .required_attacks()
                            .iter()
                            .filter_map(|(&attacker, allowed)| {
                                let chosen = allowed
                                    .iter()
                                    .copied()
                                    .next()
                                    .unwrap_or(TargetRef::Player(def));
                                match chosen {
                                    TargetRef::Player(seat) => Some(AttackDeclaration {
                                        attacker,
                                        defender: seat,
                                        defending_planeswalker: None,
                                    }),
                                    TargetRef::Object(pw) => Some(AttackDeclaration {
                                        attacker,
                                        defender: def,
                                        defending_planeswalker: Some(pw),
                                    }),
                                    TargetRef::Stack(_) => None,
                                }
                            })
                            .collect();
                        out.push(DecisionReply::DeclareAttackers(req_decls));
                    }
                    if let Some(target_atk) = attack_card_id
                        && atk.eligible_attackers().contains(&target_atk)
                    {
                        out.push(DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: target_atk,
                            defender: def,
                            defending_planeswalker: None,
                        }]));
                    }
                    if let Some(&first_atk) = atk.eligible_attackers().first() {
                        out.push(DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                            attacker: first_atk,
                            defender: def,
                            defending_planeswalker: None,
                        }]));
                    }
                }
                out.push(DecisionReply::DeclareAttackers(Vec::new()));
            }
            CombatDecision::Blockers(blk) => {
                if let (Some(&b), Some(&a)) =
                    (blk.eligible_blockers().first(), blk.attackers().first())
                {
                    out.push(DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                        blocker: b,
                        attacker: a,
                    }]));
                }
                out.push(DecisionReply::DeclareBlockers(Vec::new()));
            }
            CombatDecision::DamageAssignments(frame) => {
                let mut assigns = Vec::new();
                for dom in frame.domains() {
                    let rem = dom.power().to_usize().unwrap_or(0) as i64;
                    if rem > 0
                        && let Some(&first) = dom.recipients().first()
                    {
                        assigns.push(CombatDamageAssignment {
                            source: dom.source(),
                            target: first,
                            amount: RulesInteger::from(rem),
                        });
                    }
                }
                out.push(DecisionReply::AssignCombatDamage(assigns));
            }
        },
        RuleFrame::Proliferate(pr) => {
            out.push(DecisionReply::Proliferate(
                pr.domain().keys().copied().take(2).collect(),
            ));
            out.push(DecisionReply::Proliferate(Vec::new()));
        }
        RuleFrame::CreatureType(_ct) => {
            if let Some(id) = vocab
                .resolve_label("Bear")
                .or_else(|| vocab.resolve_label("Human"))
            {
                out.push(DecisionReply::CreatureType(id));
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn push_entry_choice_replies(
    game: &GameState,
    chooser: SeatId,
    rule: EntryTap,
    card_name_count: usize,
    eligible_reveals: &[ObjectId],
    vocab: &CreatureTypeVocabulary,
    is_token: bool,
    out: &mut Vec<DecisionReply>,
) {
    let wrap = |c: EntryChoice| {
        if is_token {
            DecisionReply::TokenEntryChoice(c)
        } else {
            DecisionReply::EntryChoice(c)
        }
    };
    match rule {
        EntryTap::ChooseColor | EntryTap::AlwaysChooseColor => {
            out.push(wrap(EntryChoice::Color(ManaType::Green)));
        }
        EntryTap::ChooseColorExcept(excl) | EntryTap::AlwaysChooseColorExcept(excl) => {
            let pick = if excl == ManaType::Green {
                ManaType::White
            } else {
                ManaType::Green
            };
            out.push(wrap(EntryChoice::Color(pick)));
        }
        EntryTap::ChooseOpponent | EntryTap::ChoosePlayer | EntryTap::SiegeProtector => {
            let opp = if chooser == ALICE { BOB } else { ALICE };
            out.push(wrap(EntryChoice::Opponent(opp)));
            out.push(wrap(EntryChoice::Opponent(chooser)));
        }
        EntryTap::ChoosePermanent { optional, .. } => {
            if let Some(&obj) = eligible_reveals.first() {
                out.push(wrap(EntryChoice::Reveal(Some(obj))));
            }
            if optional || eligible_reveals.is_empty() {
                out.push(wrap(EntryChoice::Reveal(None)));
            }
        }
        EntryTap::ChooseTwoPlayers => {
            out.push(wrap(EntryChoice::Players([ALICE, BOB])));
        }
        EntryTap::ChooseCreatureType => {
            if let Some(ct) = vocab
                .resolve_label("Bear")
                .or_else(|| vocab.resolve_label("Human"))
            {
                out.push(wrap(EntryChoice::CreatureType(ct)));
            }
        }
        EntryTap::ReadAhead { .. } => {
            out.push(wrap(EntryChoice::Chapter(1)));
        }
        EntryTap::UnlessPayLife(_) => {
            out.push(wrap(EntryChoice::PayLife(true)));
            out.push(wrap(EntryChoice::PayLife(false)));
        }
        EntryTap::UnlessRevealHandLandType(_, _) | EntryTap::UnlessRevealHandSubtype { .. } => {
            out.push(wrap(EntryChoice::Reveal(None)));
        }
        _ => {
            if card_name_count > 0 {
                out.push(wrap(EntryChoice::CardName(CardNameIndex(0))));
            }
            out.push(wrap(EntryChoice::OptionIndex(0)));
            out.push(wrap(EntryChoice::Color(ManaType::Green)));
            out.push(wrap(EntryChoice::Text("Bear".to_owned())));
            let _ = game;
        }
    }
}

fn priority_holder(game: &GameState) -> Option<SeatId> {
    match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder })
        | WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate: holder }) => {
            Some(holder)
        }
        _ => None,
    }
}

fn settle_stack_and_prompts(
    mut game: GameState,
    vocab: &CreatureTypeVocabulary,
    attack_card_id: Option<ObjectId>,
    stage: &'static str,
) -> Result<GameState, (String, String)> {
    for step_idx in 0..MAX_RESOLUTION_STEPS {
        if game.outcome().is_some() {
            return Ok(game);
        }
        if let Some(pending) = game.pending_decision() {
            let chooser = pending.chooser();
            let id = pending.id();
            let frame = pending.frame().clone();
            let replies = build_exhaustive_replies(&game, &frame, vocab, attack_card_id, step_idx);
            let mut progressed = false;
            let mut last_err: Option<GameError> = None;
            for choice in replies {
                match game.advance(GameInput {
                    basis: game.basis().clone(),
                    actor: chooser,
                    command: GameCommand::Reply {
                        decision: id,
                        choice,
                    },
                }) {
                    Ok(v) => {
                        game = v.into_state();
                        progressed = true;
                        break;
                    }
                    Err(err) => {
                        if is_engine_invariant_fault(&err) {
                            return Err((
                                format!("invariant_fault:{stage}"),
                                format!("{err:?} on frame {frame:?}"),
                            ));
                        }
                        last_err = Some(err);
                    }
                }
            }
            if !progressed {
                return Err((
                    format!("prompt_stall:{stage}"),
                    format!("unanswered frame {frame:?}; last_err={last_err:?}"),
                ));
            }
            continue;
        }
        if game.execution().window().entries().is_empty() {
            return Ok(game);
        }
        let Some(holder) = priority_holder(&game) else {
            return Err((
                format!("phase_stall:{stage}"),
                format!("phase={:?}", game.execution().window().phase()),
            ));
        };
        match game.advance(GameInput {
            basis: game.basis().clone(),
            actor: holder,
            command: GameCommand::Pass,
        }) {
            Ok(v) => game = v.into_state(),
            Err(err) => {
                if is_engine_invariant_fault(&err) {
                    return Err((format!("invariant_fault:{stage}"), format!("{err:?}")));
                }
                return Err((format!("pass_err:{stage}"), format!("{err:?}")));
            }
        }
    }
    if game.pending_decision().is_some() {
        return Err((
            format!("prompt_loop:{stage}"),
            format!(
                "exceeded {MAX_RESOLUTION_STEPS} steps; pending={:?}",
                game.pending_decision().map(|p| p.frame().clone())
            ),
        ));
    }
    Ok(game)
}

fn find_card_object(game: &GameState, card_id: CardId) -> Option<ObjectId> {
    game.execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(card_id))
        .map(|o| o.id())
}

fn try_cast_or_play_from_hand(
    mut game: GameState,
    program: &Program,
    vocab: &CreatureTypeVocabulary,
) -> Result<(GameState, bool), (String, String)> {
    let Some(spell_id) = find_card_object(&game, CardId(1)) else {
        return Ok((game, false));
    };

    // 1. Lands: PlayLand
    if program.has_type(CardType::Land) {
        match game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::PlayLand { land: spell_id },
        }) {
            Ok(v) => {
                let g = settle_stack_and_prompts(v.into_state(), vocab, None, "play_land")?;
                return Ok((g, true));
            }
            Err(err) if is_engine_invariant_fault(&err) => {
                return Err(("invariant_fault:play_land".to_owned(), format!("{err:?}")));
            }
            Err(_) => return Ok((game, false)),
        }
    }

    // 2. If spell targets a spell on stack, have Bob cast dummy instant first and pass to Alice
    let needs_stack_target = match &program.kind {
        ProgramKind::Spell(spell) => matches!(
            spell.body.target,
            BodyTarget::Spell { .. }
                | BodyTarget::StackEntry(_)
                | BodyTarget::SpellOrPermanent { .. }
        ),
        _ => false,
    };
    if needs_stack_target
        && let Some(bob_spell) = find_card_object(&game, CardId(24))
        && let Ok(v1) = game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::Pass,
        })
    {
        let g1 = v1.into_state();
        let bob_pay = ManaPayment {
            spend: vec![ManaSpend {
                mana_type: ManaType::White,
                amount: 1.into(),
            }],
            from_lots: BTreeMap::new(),
        };
        if let Ok(v2) = g1.advance(GameInput {
            basis: g1.basis().clone(),
            actor: BOB,
            command: GameCommand::CastWithResources {
                spell: bob_spell,
                target: None,
                payment: CastingPayment {
                    mana: Some(bob_pay),
                    ..Default::default()
                },
            },
        }) {
            let g2 = v2.into_state();
            if let Ok(v3) = g2.advance(GameInput {
                basis: g2.basis().clone(),
                actor: BOB,
                command: GameCommand::Pass,
            }) {
                game = v3.into_state();
            }
        }
    }

    // Build candidate mana payment (including X=2 if X in cost)
    let printed_cost = program
        .printed_mana_cost()
        .cloned()
        .unwrap_or_else(ManaCost::free);
    let x_count = usize::from(program.x_mana_symbols);
    let chosen_x = if x_count > 0 { Some(2.into()) } else { None };
    let extra_x = (x_count as i64) * 2;
    let mana_pay = build_mana_payment_for_cost(&game, ALICE, &printed_cost, extra_x)
        .or_else(|| build_mana_payment_for_cost(&game, ALICE, &printed_cost, 0));

    let base_payment = CastingPayment {
        mana: mana_pay.clone(),
        chosen_x,
        ..Default::default()
    };

    // Gather candidate targets across battlefield, stack, graveyard, players
    let mut target_pool: Vec<TargetRef> = Vec::new();
    for entry in game.execution().window().entries() {
        target_pool.push(TargetRef::Stack(entry.id()));
    }
    for obj in game.execution().window().cards().iter() {
        if obj.id() != spell_id
            && matches!(
                obj.zone(),
                ObjectZone::Battlefield | ObjectZone::Graveyard(_) | ObjectZone::Exile
            )
        {
            target_pool.push(TargetRef::Object(obj.id()));
        }
    }
    target_pool.push(TargetRef::Player(BOB));
    target_pool.push(TargetRef::Player(ALICE));

    let mut commands: Vec<GameCommand> = Vec::new();

    // Try modal casts if modal
    if let ProgramKind::Spell(spell) = &program.kind
        && let Some(ref sm) = spell.modes
    {
        let min_modes = usize::from(sm.minimum.max(1));
        let total_modes = sm.additional.len() + 1;
        let untargeted_modes: Vec<CastMode> = (0..min_modes.min(total_modes))
            .map(|i| CastMode {
                mode: u8::try_from(i).unwrap_or(0),
                target: None,
                targets: Vec::new(),
            })
            .collect();
        let mut p_modal = base_payment.clone();
        p_modal.modes = untargeted_modes;
        commands.push(GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: p_modal,
        });
        for &t in target_pool.iter().take(10) {
            let targeted_modes: Vec<CastMode> = (0..min_modes.min(total_modes))
                .map(|i| CastMode {
                    mode: u8::try_from(i).unwrap_or(0),
                    target: Some(t),
                    targets: vec![t],
                })
                .collect();
            let mut p_modal = base_payment.clone();
            p_modal.modes = targeted_modes;
            commands.push(GameCommand::CastWithResources {
                spell: spell_id,
                target: None,
                payment: p_modal,
            });
        }
    }

    // Try untargeted CastWithResources
    commands.push(GameCommand::CastWithResources {
        spell: spell_id,
        target: None,
        payment: base_payment.clone(),
    });
    // Try single-target CastWithResources
    for &t in target_pool.iter().take(18) {
        commands.push(GameCommand::CastWithResources {
            spell: spell_id,
            target: Some(t),
            payment: base_payment.clone(),
        });
    }
    // Try 2-target permanent_targets
    if target_pool.len() >= 2 {
        let mut p2 = base_payment.clone();
        p2.permanent_targets = vec![target_pool[0], target_pool[1]];
        commands.push(GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: p2,
        });
        let creatures: Vec<TargetRef> = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| {
                o.zone() == ObjectZone::Battlefield
                    && matches!(o.card_id(), Some(CardId(2) | CardId(14)))
            })
            .map(|o| TargetRef::Object(o.id()))
            .collect();
        if creatures.len() >= 2 {
            let mut pc = base_payment.clone();
            pc.permanent_targets = creatures;
            commands.push(GameCommand::CastWithResources {
                spell: spell_id,
                target: None,
                payment: pc,
            });
        }
    }

    for cmd in commands {
        match game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: cmd,
        }) {
            Ok(v) => {
                let g = settle_stack_and_prompts(v.into_state(), vocab, None, "cast_resolve")?;
                return Ok((g, true));
            }
            Err(err) => {
                if is_engine_invariant_fault(&err) {
                    return Err(("invariant_fault:cast".to_owned(), format!("{err:?}")));
                }
            }
        }
    }
    Ok((game, false))
}

fn exercise_battlefield_permanent(
    mut game: GameState,
    program: &Program,
    vocab: &CreatureTypeVocabulary,
) -> Result<GameState, (String, String)> {
    // 1. Characteristic evaluation across all layers
    if let Err(err) = game.execution().evaluated_characteristics() {
        return Err(("eval_error:battlefield".to_owned(), format!("{err:?}")));
    }

    let Some(_perm_id) = find_card_object(&game, CardId(1)) else {
        return Ok(game);
    };

    // 2. Activate mana abilities
    for mana_ab in program.mana.iter().take(2) {
        let Some(perm_id) = find_card_object(&game, CardId(1)).filter(|&id| {
            game.execution()
                .window()
                .cards()
                .get(id)
                .is_some_and(|o| o.zone() == ObjectZone::Battlefield)
        }) else {
            break;
        };
        let cmd = GameCommand::ActivateMana {
            source: perm_id,
            ability: ManaAbilityRef::Printed(mana_ab.id),
        };
        match game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: cmd,
        }) {
            Ok(v) => {
                game = settle_stack_and_prompts(v.into_state(), vocab, None, "mana_ability")?;
            }
            Err(err) if is_engine_invariant_fault(&err) => {
                return Err((
                    "invariant_fault:mana_ability".to_owned(),
                    format!("{err:?}"),
                ));
            }
            Err(_) => {}
        }
    }

    // 3. Activate first 2 activated abilities
    for ab in program.activated.iter().take(2) {
        if matches!(
            ab.source_cost,
            SourceCost::Sacrifice | SourceCost::TapSacrifice
        ) {
            continue;
        }
        let Some(perm_id) = find_card_object(&game, CardId(1)).filter(|&id| {
            game.execution()
                .window()
                .cards()
                .get(id)
                .is_some_and(|o| o.zone() == ObjectZone::Battlefield)
        }) else {
            break;
        };
        let targets: Vec<TargetRef> = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Battlefield && o.id() != perm_id)
            .take(8)
            .map(|o| TargetRef::Object(o.id()))
            .chain([TargetRef::Player(BOB), TargetRef::Player(ALICE)])
            .collect();
        let pay = build_mana_payment_for_cost(&game, ALICE, &ab.mana_cost, 0);
        let mut cmds = vec![GameCommand::ActivateUntargetedAbility {
            source: perm_id,
            ability: ab.id,
            payment: pay.clone(),
        }];
        if let Some(ref p) = pay {
            for &t in targets.iter().take(6) {
                cmds.push(GameCommand::ActivateAbility {
                    source: perm_id,
                    ability: ab.id,
                    target: t,
                    payment: Some(p.clone()),
                });
            }
        }
        for cmd in cmds {
            match game.advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: cmd,
            }) {
                Ok(v) => {
                    game =
                        settle_stack_and_prompts(v.into_state(), vocab, None, "activate_ability")?;
                    break;
                }
                Err(err) if is_engine_invariant_fault(&err) => {
                    return Err((
                        "invariant_fault:activate_ability".to_owned(),
                        format!("{err:?}"),
                    ));
                }
                Err(_) => {}
            }
        }
    }

    // 4. Advance through Combat + End Step + Next Turn Upkeep (exercises combat/step/upkeep triggers)
    let atk_id = find_card_object(&game, CardId(1));
    let mut step_budget = 36usize;
    while step_budget > 0 && game.outcome().is_none() {
        step_budget -= 1;
        if game.pending_decision().is_some() || !game.execution().window().entries().is_empty() {
            game = settle_stack_and_prompts(game, vocab, atk_id, "turn_cycle")?;
            continue;
        }
        if let Some(turn) = game.turn()
            && turn.position().number >= 4
            && turn.position().step == Step::PrecombatMain
        {
            break;
        }
        let Some(holder) = priority_holder(&game) else {
            break;
        };
        match game.advance(GameInput {
            basis: game.basis().clone(),
            actor: holder,
            command: GameCommand::Pass,
        }) {
            Ok(v) => game = v.into_state(),
            Err(err) if is_engine_invariant_fault(&err) => {
                return Err(("invariant_fault:turn_cycle".to_owned(), format!("{err:?}")));
            }
            Err(_) => break,
        }
    }

    // 5. Destroy permanent if creature on battlefield (exercises dies / LTB triggers)
    if let (Some(perm_id), Some(murder_id)) = (
        find_card_object(&game, CardId(1)),
        find_card_object(&game, CardId(23)),
    ) && game
        .execution()
        .window()
        .cards()
        .get(perm_id)
        .is_some_and(|o| o.zone() == ObjectZone::Battlefield)
        && priority_holder(&game) == Some(ALICE)
    {
        let pay = ManaPayment {
            spend: vec![
                ManaSpend {
                    mana_type: ManaType::Black,
                    amount: 2.into(),
                },
                ManaSpend {
                    mana_type: ManaType::Colourless,
                    amount: 1.into(),
                },
            ],
            from_lots: BTreeMap::new(),
        };
        match game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: murder_id,
                target: Some(TargetRef::Object(perm_id)),
                payment: CastingPayment {
                    mana: Some(pay),
                    ..Default::default()
                },
            },
        }) {
            Ok(v) => {
                game = settle_stack_and_prompts(v.into_state(), vocab, None, "dies_trigger")?;
            }
            Err(err) if is_engine_invariant_fault(&err) => {
                return Err((
                    "invariant_fault:dies_trigger".to_owned(),
                    format!("{err:?}"),
                ));
            }
            Err(_) => {}
        }
    }

    Ok(game)
}

#[derive(Serialize)]
struct LiveAuditFailure {
    name: String,
    subcategory: String,
    layout: String,
    category: String,
    detail: String,
}

#[derive(Serialize)]
struct LiveAuditSummary {
    elapsed_secs: f64,
    total_cards: usize,
    compiled_ok: usize,
    compiled_failed: usize,
    cast_or_played_ok: usize,
    battlefield_exercised: usize,
    panics: usize,
    invariant_faults: usize,
    eval_errors: usize,
    prompt_stalls: usize,
    other_errors: usize,
    failure_clusters: BTreeMap<String, usize>,
}

struct SemanticProbeSnapshot {
    alice_life: RulesInteger,
    bob_life: RulesInteger,
    alice_poison: RulesInteger,
    bob_poison: RulesInteger,
    alice_xp: RulesInteger,
    bob_xp: RulesInteger,
    alice_library_len: usize,
    bob_library_len: usize,
    bf_count: usize,
    continuous_effects_len: usize,
    waiting_triggers_len: usize,
    next_effect: u64,
    next_shield: u64,
    next_multiplier: u64,
    next_batch: u64,
    next_attempt: u64,
    next_world_tenure: u64,
    outcome_present: bool,
    alice_mana: BTreeMap<ManaType, RulesInteger>,
    bob_mana: BTreeMap<ManaType, RulesInteger>,
    #[allow(clippy::type_complexity)]
    other_objects: Vec<(
        ObjectId,
        ObjectZone,
        Option<SeatId>,
        Option<bool>,
        bool,
        bool,
        bool,
        RulesInteger,
    )>,
}

fn capture_probe_snapshot(game: &GameState) -> SemanticProbeSnapshot {
    let exec = game.execution();
    let cards = exec.window().cards();
    let alice_life = exec
        .life_total(ALICE)
        .cloned()
        .unwrap_or_else(|| RulesInteger::from(20));
    let bob_life = exec
        .life_total(BOB)
        .cloned()
        .unwrap_or_else(|| RulesInteger::from(20));
    let alice_poison = exec.poison_counters(ALICE);
    let bob_poison = exec.poison_counters(BOB);
    let alice_xp = exec.experience_counters(ALICE);
    let bob_xp = exec.experience_counters(BOB);
    let alice_library_len = cards
        .iter()
        .filter(|o| o.zone() == ObjectZone::Library(ALICE))
        .count();
    let bob_library_len = cards
        .iter()
        .filter(|o| o.zone() == ObjectZone::Library(BOB))
        .count();
    let bf_count = cards
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield)
        .count();
    let continuous_effects_len = exec.continuous_effects().count();
    let waiting_triggers_len = exec.waiting_triggers().count();
    let counters = exec.operational_counters();
    let outcome_present = game.outcome().is_some();
    let mana_types = [
        ManaType::White,
        ManaType::Blue,
        ManaType::Black,
        ManaType::Red,
        ManaType::Green,
        ManaType::Colourless,
    ];
    let alice_mana = mana_types
        .iter()
        .map(|&mt| (mt, exec.mana(ALICE, mt)))
        .collect();
    let bob_mana = mana_types
        .iter()
        .map(|&mt| (mt, exec.mana(BOB, mt)))
        .collect();
    let mut other_objects: Vec<_> = cards
        .iter()
        .filter(|o| o.card_id() != Some(CardId(1)))
        .map(|o| {
            (
                o.id(),
                o.zone(),
                o.controller(),
                o.tapped(),
                o.transformed(),
                o.face_down().is_some(),
                cards.phased_out_under(o.id()).is_some(),
                exec.permanent_total_counters(o.id()),
            )
        })
        .collect();
    other_objects.sort_by_key(|entry| entry.0);
    SemanticProbeSnapshot {
        alice_life,
        bob_life,
        alice_poison,
        bob_poison,
        alice_xp,
        bob_xp,
        alice_library_len,
        bob_library_len,
        bf_count,
        continuous_effects_len,
        waiting_triggers_len,
        next_effect: counters.next_effect,
        next_shield: counters.next_shield,
        next_multiplier: counters.next_multiplier,
        next_batch: counters.next_batch,
        next_attempt: counters.next_attempt,
        next_world_tenure: counters.next_world_tenure,
        outcome_present,
        alice_mana,
        bob_mana,
        other_objects,
    }
}

fn has_observable_spell_delta(
    before: &SemanticProbeSnapshot,
    after: &SemanticProbeSnapshot,
) -> bool {
    if before.alice_life != after.alice_life
        || before.bob_life != after.bob_life
        || before.alice_poison != after.alice_poison
        || before.bob_poison != after.bob_poison
        || before.alice_xp != after.alice_xp
        || before.bob_xp != after.bob_xp
        || before.alice_library_len != after.alice_library_len
        || before.bob_library_len != after.bob_library_len
        || before.bf_count != after.bf_count
        || before.continuous_effects_len != after.continuous_effects_len
        || before.waiting_triggers_len != after.waiting_triggers_len
        || before.next_effect != after.next_effect
        || before.next_shield != after.next_shield
        || before.next_multiplier != after.next_multiplier
        || before.next_batch != after.next_batch
        || before.next_attempt != after.next_attempt
        || before.next_world_tenure != after.next_world_tenure
        || before.outcome_present != after.outcome_present
        || before.other_objects != after.other_objects
        || before.bob_mana != after.bob_mana
    {
        return true;
    }
    // Check if Alice's floating mana increased in any color (e.g., rituals)
    for (mt, after_amt) in &after.alice_mana {
        if let Some(before_amt) = before.alice_mana.get(mt)
            && after_amt > before_amt
        {
            return true;
        }
    }
    false
}

fn strip_reminder_text_live(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut depth = 0u32;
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

fn check_noop_spell(
    card: &InventoryCard,
    prog: &Program,
    before: &SemanticProbeSnapshot,
    after: &GameState,
) -> Result<(), (String, String)> {
    if card.faces.len() != 1 {
        return Ok(());
    }
    let ProgramKind::Spell(spell) = &prog.kind else {
        return Ok(());
    };
    let Some(oracle_raw) = card.faces[0].oracle_text.as_deref() else {
        return Ok(());
    };
    let oracle_clean = strip_reminder_text_live(oracle_raw);
    let trimmed = oracle_clean.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    // Only inspect spells that actually finished resolving (CardId(1) is no longer on the stack or in hand).
    if let Some(obj_id) = find_card_object(after, CardId(1))
        && let Some(obj) = after.execution().window().cards().get(obj_id)
        && matches!(obj.zone(), ObjectZone::Hand(_) | ObjectZone::Stack)
    {
        return Ok(());
    }
    let after_snap = capture_probe_snapshot(after);
    if has_observable_spell_delta(before, &after_snap) {
        return Ok(());
    }
    let lower = trimmed.to_ascii_lowercase();
    let is_conditional = [
        "if ",
        "unless ",
        "may ",
        "when ",
        "whenever ",
        "counter target",
        "instead",
        "prevent ",
        "look at",
        "reveal ",
        "scry ",
        "surveil ",
        "shuffle ",
        "target spell",
        "choose ",
        "x ",
        "untap ",
        "can't ",
        "until ",
        "for each ",
        "at the beginning",
        "next time",
        "extra turn",
        "additional combat",
        "end the turn",
        "you win",
        "you can't lose",
        "players can't",
        "spells you cast",
        "creatures you control",
        "creatures can't",
        "this turn",
        "until end of turn",
        "take ",
        "search ",
    ]
    .iter()
    .any(|kw| lower.contains(kw));
    let category = if is_conditional {
        "noop_suspect:conditional"
    } else {
        "noop_suspect:unconditional"
    };
    Err((
        category.to_owned(),
        format!(
            "Resolved spell produced zero observable state delta (ir_insns={}): {}",
            spell.body.instructions.len(),
            trimmed
                .replace('\n', " / ")
                .chars()
                .take(140)
                .collect::<String>()
        ),
    ))
}

fn check_semantic_probes(
    card: &InventoryCard,
    prog: &Program,
    before: &SemanticProbeSnapshot,
    after: &GameState,
) -> Result<(), (String, String)> {
    if card.faces.len() != 1 {
        return Ok(());
    }
    let ProgramKind::Spell(spell) = &prog.kind else {
        return Ok(());
    };
    if spell.modes.is_some() {
        return Ok(());
    }
    let Some(oracle) = card.faces[0].oracle_text.as_deref() else {
        return Ok(());
    };
    let lower = oracle.to_ascii_lowercase();
    // Skip conditional/optional/replacement/counter/modal/copy/delayed-only texts to keep probe signal ultra-clean
    for guard in [
        "if ",
        "unless ",
        "may ",
        "choose ",
        "instead",
        "prevent ",
        "can't ",
        "counter target",
        "at the beginning of",
        "until ",
        "when ",
        "whenever ",
        "sacrifice ",
        "discard ",
        "exile ",
        "split second",
        "storm",
        "cascade",
        "splice",
        "entwine",
        "kicker",
        "cleave",
        "overload",
        "buyback",
        "convoke",
        "delve",
        "proliferate",
        "flip a coin",
        "roll a d",
        "you lose",
        "pay ",
        "x ",
        "target spell",
    ] {
        if lower.contains(guard) {
            return Ok(());
        }
    }
    let after_snap = capture_probe_snapshot(after);
    // Probe 1: Unconditional "destroy all creatures."
    if lower.lines().any(|l| l.trim() == "destroy all creatures.")
        && let Some(bob_bear) = find_card_object(after, CardId(14))
        && after
            .execution()
            .window()
            .cards()
            .get(bob_bear)
            .is_some_and(|o| o.zone() == ObjectZone::Battlefield)
    {
        return Err((
            "semantic_probe:destroy_all_creatures".to_owned(),
            format!(
                "Bob's Grizzly Bears survived after resolving '{}'",
                card.name
            ),
        ));
    }
    // Probe 2: Unconditional "you gain N life." (standalone line, fixed integer)
    for line in lower.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("you gain ")
            && let Some(num_str) = rest.strip_suffix(" life.")
            && let Ok(n) = num_str.parse::<i64>()
            && n > 0
            && after_snap.alice_life < before.alice_life.plus(&RulesInteger::from(n))
        {
            return Err((
                "semantic_probe:gain_life".to_owned(),
                format!(
                    "expected Alice life >= {:?} (delta +{n}), got {:?}",
                    before.alice_life.plus(&RulesInteger::from(n)),
                    after_snap.alice_life
                ),
            ));
        }
    }
    // Probe 3: Unconditional "draw a card." / "draw two cards." / "draw three cards."
    for line in lower.lines().map(str::trim) {
        let expected_draws = match line {
            "draw a card." => Some(1usize),
            "draw two cards." => Some(2usize),
            "draw three cards." => Some(3usize),
            _ => None,
        };
        if let Some(n) = expected_draws
            && before
                .alice_library_len
                .saturating_sub(after_snap.alice_library_len)
                < n
        {
            return Err((
                "semantic_probe:draw_cards".to_owned(),
                format!(
                    "expected >= {n} cards drawn from Alice library (before={}, after={})",
                    before.alice_library_len, after_snap.alice_library_len
                ),
            ));
        }
    }
    // Probe 4: Unconditional "create a/two/three ... token(s)."
    for line in lower.lines().map(str::trim) {
        if line.starts_with("create ")
            && line.contains(" token")
            && !lower.contains("destroy")
            && !lower.contains("return ")
            && after_snap.bf_count <= before.bf_count
        {
            return Err((
                "semantic_probe:create_tokens".to_owned(),
                format!(
                    "expected battlefield count > {} after token creation, got {}",
                    before.bf_count, after_snap.bf_count
                ),
            ));
        }
    }
    // Probe 5: Unconditional "each opponent loses N life" / "target opponent loses N life"
    // (sentence-scoped so multi-sentence cards like Blood Tithe / Bump in the Night are evaluated).
    for sentence in lower.split(['\n', '.']).map(str::trim) {
        let rest = sentence
            .strip_prefix("each opponent loses ")
            .or_else(|| sentence.strip_prefix("target opponent loses "));
        if let Some(rest) = rest
            && let Some(num_str) = rest.strip_suffix(" life")
            && let Ok(n) = num_str.parse::<i64>()
            && n > 0
            && after_snap.bob_life >= before.bob_life
        {
            return Err((
                "semantic_probe:opponent_loses_life".to_owned(),
                format!(
                    "expected Bob life < {:?} (delta -{n}), got {:?}",
                    before.bob_life, after_snap.bob_life
                ),
            ));
        }
    }
    // Probe 6: Unconditional "destroy target creature."
    if lower
        .lines()
        .any(|l| l.trim() == "destroy target creature.")
        && !lower.contains("create ")
        && after_snap.bf_count >= before.bf_count
    {
        return Err((
            "semantic_probe:destroy_target_creature".to_owned(),
            format!(
                "expected battlefield count < {} after destroying target creature, got {}",
                before.bf_count, after_snap.bf_count
            ),
        ));
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct AuditRunModes {
    stress_boards: bool,
    semantic_probes: bool,
    noop_detector: bool,
}

struct LiveAuditConfig<'a> {
    snapshot: &'a Path,
    vocab_path: &'a Path,
    out_dir: &'a Path,
    limit: Option<usize>,
    card_filter: Option<&'a str>,
    threads: usize,
    modes: AuditRunModes,
    sample_every: usize,
}

struct AuditCardContext<'a> {
    inventory: &'a spellwake_content::Inventory,
    vocab: &'a Arc<CreatureTypeVocabulary>,
    names: &'a Arc<NameRules>,
    fixtures: &'a SandboxPrograms,
    modes: AuditRunModes,
}

fn audit_single_card(
    card: &InventoryCard,
    subcat: &'static str,
    ctx: &AuditCardContext<'_>,
    nonland_names: &mut Option<Arc<spellwake_engine::land::NonlandCardNames>>,
) -> (bool, bool, bool, Option<LiveAuditFailure>) {
    let AuditCardContext {
        inventory,
        vocab,
        names,
        fixtures,
        modes,
    } = ctx;
    let AuditRunModes {
        stress_boards,
        semantic_probes,
        noop_detector,
    } = *modes;
    let prog = match compile_card_program_for_audit(card, inventory, vocab, nonland_names) {
        Ok(p) => *p,
        Err(reason) => {
            return (
                false,
                false,
                false,
                Some(LiveAuditFailure {
                    name: card.name.clone(),
                    subcategory: subcat.to_owned(),
                    layout: card.layout.clone(),
                    category: "compile_failed".to_owned(),
                    detail: reason,
                }),
            );
        }
    };

    let is_permanent = prog.permanent().is_some()
        && !prog.has_type(CardType::Instant)
        && !prog.has_type(CardType::Sorcery);

    let presets: &[StressBoardPreset] = if stress_boards {
        &[
            StressBoardPreset::LayersAndHate,
            StressBoardPreset::DoublersAndSuppression,
        ]
    } else {
        &[StressBoardPreset::Neutral]
    };

    let res = catch_unwind(AssertUnwindSafe(|| {
        let mut cast_ok = false;
        let mut bf_ok = false;

        for &preset in presets {
            let mut preset_bf_ok = false;
            // Scenario A: Cast / play from hand
            if !matches!(
                subcat,
                "in_game_only:emblem"
                    | "in_game_only:planechase"
                    | "in_game_only:archenemy"
                    | "in_game_only:token"
                    | "collectible:sticker_sheets"
            ) {
                let game = build_sandbox_game(
                    Arc::clone(vocab),
                    Arc::clone(names),
                    fixtures,
                    prog.clone(),
                    ObjectDestination::Hand,
                    preset,
                )
                .map_err(|e| (format!("setup_error:{}", preset.tag()), e))?;
                let probe_before =
                    if (semantic_probes || noop_detector) && preset == StressBoardPreset::Neutral {
                        Some(capture_probe_snapshot(&game))
                    } else {
                        None
                    };
                let (after_cast, did_cast) = try_cast_or_play_from_hand(game, &prog, vocab)
                    .map_err(|(c, d)| {
                        if preset == StressBoardPreset::Neutral {
                            (c, d)
                        } else {
                            (format!("{}:{c}", preset.tag()), d)
                        }
                    })?;
                if did_cast {
                    cast_ok = true;
                    if let Some(before) = probe_before {
                        if semantic_probes {
                            check_semantic_probes(card, &prog, &before, &after_cast)?;
                        }
                        if noop_detector {
                            check_noop_spell(card, &prog, &before, &after_cast)?;
                        }
                    }
                    if is_permanent {
                        let _ = exercise_battlefield_permanent(after_cast, &prog, vocab).map_err(
                            |(c, d)| {
                                if preset == StressBoardPreset::Neutral {
                                    (c, d)
                                } else {
                                    (format!("{}:{c}", preset.tag()), d)
                                }
                            },
                        )?;
                        bf_ok = true;
                        preset_bf_ok = true;
                    }
                }
            }

            // Scenario B: Direct battlefield exercise for permanents that didn't enter in Scenario A
            if is_permanent && !preset_bf_ok {
                let game = build_sandbox_game(
                    Arc::clone(vocab),
                    Arc::clone(names),
                    fixtures,
                    prog.clone(),
                    ObjectDestination::Battlefield { controller: ALICE },
                    preset,
                )
                .map_err(|e| (format!("setup_error:{}", preset.tag()), e))?;
                let _ = exercise_battlefield_permanent(game, &prog, vocab).map_err(|(c, d)| {
                    if preset == StressBoardPreset::Neutral {
                        (c, d)
                    } else {
                        (format!("{}:{c}", preset.tag()), d)
                    }
                })?;
                bf_ok = true;
            }
        }

        Ok::<(bool, bool), (String, String)>((cast_ok, bf_ok))
    }));

    match res {
        Ok(Ok((cast_ok, bf_ok))) => (true, cast_ok, bf_ok, None),
        Ok(Err((category, detail))) => (
            true,
            false,
            false,
            Some(LiveAuditFailure {
                name: card.name.clone(),
                subcategory: subcat.to_owned(),
                layout: card.layout.clone(),
                category,
                detail,
            }),
        ),
        Err(payload) => {
            let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                (*s).to_owned()
            } else if let Some(s) = payload.downcast_ref::<String>() {
                s.clone()
            } else {
                "non-string panic payload".to_owned()
            };
            (
                true,
                false,
                false,
                Some(LiveAuditFailure {
                    name: card.name.clone(),
                    subcategory: subcat.to_owned(),
                    layout: card.layout.clone(),
                    category: "panic".to_owned(),
                    detail: msg,
                }),
            )
        }
    }
}

fn run_live_audit(config: &LiveAuditConfig<'_>) -> Result<ExitCode, String> {
    let LiveAuditConfig {
        snapshot,
        vocab_path,
        out_dir,
        limit,
        card_filter,
        threads,
        modes,
        sample_every,
    } = *config;
    let AuditRunModes {
        stress_boards,
        semantic_probes,
        noop_detector,
    } = modes;
    let start = Instant::now();
    let vocabulary = load_creature_vocabulary(vocab_path)?;
    let names = Arc::new(NameRules::literal_names());
    let fixtures = Arc::new(build_sandbox_programs(&vocabulary)?);
    let policy = CataloguePolicy::canonical();

    let mut deduped: BTreeMap<String, DedupRecord> = BTreeMap::new();
    let mut seq = 0usize;
    let mut handle_line = |line: String, line_num: usize| -> Result<(), String> {
        if line.trim().is_empty() {
            return Ok(());
        }
        seq += 1;
        let header: RawCardHeader = serde_json::from_str(&line)
            .map_err(|e| format!("malformed JSONL at line {line_num}: {e}"))?;
        let bucket = classify_header(policy, &header);
        let is_base = is_ordinary_base_format(&header.legalities);
        let is_reversible = header.layout == "reversible_card";
        let key = canonical_card_key(&header, seq);
        let subcategory = classify_subcategory(policy, bucket, &header);
        match deduped.get_mut(&key) {
            Some(existing) => {
                let new_rank = bucket_rank(bucket);
                let old_rank = bucket_rank(existing.bucket);
                let replace = if new_rank != old_rank {
                    new_rank > old_rank
                } else if is_base != existing.is_base {
                    is_base && !existing.is_base
                } else {
                    !is_reversible && existing.is_reversible
                };
                if replace {
                    *existing = DedupRecord {
                        bucket,
                        subcategory,
                        is_base,
                        is_reversible,
                        line,
                    };
                }
            }
            None => {
                deduped.insert(
                    key,
                    DedupRecord {
                        bucket,
                        subcategory,
                        is_base,
                        is_reversible,
                        line,
                    },
                );
            }
        }
        Ok(())
    };

    let is_gz = snapshot
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("gz"));
    let file =
        File::open(snapshot).map_err(|e| format!("failed to open {}: {e}", snapshot.display()))?;
    if is_gz {
        let reader = BufReader::new(GzDecoder::new(file));
        for (idx, line_res) in reader.lines().enumerate() {
            let line = line_res.map_err(|e| format!("i/o error at line {}: {e}", idx + 1))?;
            handle_line(line, idx + 1)?;
        }
    } else {
        let reader = BufReader::new(file);
        for (idx, line_res) in reader.lines().enumerate() {
            let line = line_res.map_err(|e| format!("i/o error at line {}: {e}", idx + 1))?;
            handle_line(line, idx + 1)?;
        }
    }

    let mut jsonl_buf = String::new();
    let mut subcats: Vec<&'static str> = Vec::new();
    for rec in deduped.into_values() {
        if !rec.bucket.is_engine_supported() {
            continue;
        }
        jsonl_buf.push_str(&rec.line);
        jsonl_buf.push('\n');
        subcats.push(rec.subcategory);
    }

    let metadata = BulkMetadata {
        object: "bulk_data".to_owned(),
        id: "live-audit-snapshot".to_owned(),
        kind: "oracle_cards".to_owned(),
        updated_at: "2026-12-13T00:00:00Z".to_owned(),
        jsonl_download_uri: "https://data.scryfall.io/oracle-cards/live-audit.jsonl.gz".to_owned(),
        compressed_size: jsonl_buf.len().max(1) as u64,
    };
    let inventory = Arc::new(
        build_inventory(Cursor::new(jsonl_buf.as_bytes()), metadata, "0".repeat(64))
            .map_err(|e| format!("build_inventory failed: {e}"))?,
    );

    let mut indices: Vec<usize> = (0..inventory.cards.len())
        .filter(|&idx| {
            idx.is_multiple_of(sample_every.max(1))
                && card_filter.is_none_or(|needle| {
                    inventory.cards[idx]
                        .name
                        .to_ascii_lowercase()
                        .contains(&needle.to_ascii_lowercase())
                })
        })
        .collect();
    if let Some(n) = limit {
        indices.truncate(n);
    }
    let total_cards = indices.len();
    eprintln!(
        "Loaded {total_cards} cards in {:.1}s; running live GameState audit across {threads} threads...",
        start.elapsed().as_secs_f64()
    );

    let cursor = AtomicUsize::new(0);
    let compiled_ok = AtomicUsize::new(0);
    let compiled_failed = AtomicUsize::new(0);
    let cast_or_played_ok = AtomicUsize::new(0);
    let battlefield_exercised = AtomicUsize::new(0);

    let indices_ref = &indices;
    let subcats_ref = &subcats;
    let all_failures: Vec<LiveAuditFailure> = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(threads);
        for tid in 0..threads {
            let inv = Arc::clone(&inventory);
            let voc = Arc::clone(&vocabulary);
            let nms = Arc::clone(&names);
            let fix = Arc::clone(&fixtures);
            let cursor_ref = &cursor;
            let c_ok = &compiled_ok;
            let c_fail = &compiled_failed;
            let cast_ok_cnt = &cast_or_played_ok;
            let bf_ok_cnt = &battlefield_exercised;
            let handle = std::thread::Builder::new()
                .name(format!("live-audit-{tid}"))
                .stack_size(64 * 1024 * 1024)
                .spawn_scoped(scope, move || {
                    let mut local_failures = Vec::new();
                    let mut nonland_names = None;
                    loop {
                        let pos = cursor_ref.fetch_add(1, Ordering::Relaxed);
                        if pos >= indices_ref.len() {
                            break;
                        }
                        let idx = indices_ref[pos];
                        let card = &inv.cards[idx];
                        let subcat = subcats_ref[idx];
                        let ctx = AuditCardContext {
                            inventory: &inv,
                            vocab: &voc,
                            names: &nms,
                            fixtures: &fix,
                            modes: AuditRunModes {
                                stress_boards,
                                semantic_probes,
                                noop_detector,
                            },
                        };
                        let (comp, cast, bf, fail) =
                            audit_single_card(card, subcat, &ctx, &mut nonland_names);
                        if comp {
                            c_ok.fetch_add(1, Ordering::Relaxed);
                        } else {
                            c_fail.fetch_add(1, Ordering::Relaxed);
                        }
                        if cast {
                            cast_ok_cnt.fetch_add(1, Ordering::Relaxed);
                        }
                        if bf {
                            bf_ok_cnt.fetch_add(1, Ordering::Relaxed);
                        }
                        if let Some(f) = fail {
                            local_failures.push(f);
                        }
                        if (pos + 1).is_multiple_of(5000) {
                            eprintln!("  progress: {}/{total_cards} cards...", pos + 1);
                        }
                    }
                    local_failures
                })
                .expect("spawn live audit worker");
            handles.push(handle);
        }
        let mut merged = Vec::new();
        for h in handles {
            merged.extend(h.join().expect("worker join"));
        }
        merged
    });

    std::fs::create_dir_all(out_dir)
        .map_err(|e| format!("failed to create {}: {e}", out_dir.display()))?;
    let jsonl_path = out_dir.join("live-audit-failures.jsonl");
    let mut writer = BufWriter::new(
        File::create(&jsonl_path)
            .map_err(|e| format!("failed to create {}: {e}", jsonl_path.display()))?,
    );
    let mut panics = 0usize;
    let mut invariant_faults = 0usize;
    let mut eval_errors = 0usize;
    let mut prompt_stalls = 0usize;
    let mut other_errors = 0usize;
    let mut clusters: BTreeMap<String, usize> = BTreeMap::new();

    for f in &all_failures {
        if f.category == "panic" {
            panics += 1;
        } else if f.category.starts_with("invariant_fault") {
            invariant_faults += 1;
        } else if f.category.starts_with("eval_error") {
            eval_errors += 1;
        } else if f.category.starts_with("prompt_stall") || f.category.starts_with("prompt_loop") {
            prompt_stalls += 1;
        } else {
            other_errors += 1;
        }
        let sig = format!(
            "{} | {}",
            f.category,
            f.detail.chars().take(90).collect::<String>()
        );
        *clusters.entry(sig).or_default() += 1;
        let line = serde_json::to_string(f).map_err(|e| e.to_string())?;
        writeln!(writer, "{line}").map_err(|e| e.to_string())?;
    }
    writer.flush().map_err(|e| e.to_string())?;

    let summary = LiveAuditSummary {
        elapsed_secs: start.elapsed().as_secs_f64(),
        total_cards,
        compiled_ok: compiled_ok.load(Ordering::Relaxed),
        compiled_failed: compiled_failed.load(Ordering::Relaxed),
        cast_or_played_ok: cast_or_played_ok.load(Ordering::Relaxed),
        battlefield_exercised: battlefield_exercised.load(Ordering::Relaxed),
        panics,
        invariant_faults,
        eval_errors,
        prompt_stalls,
        other_errors,
        failure_clusters: clusters,
    };
    let summary_json = serde_json::to_string_pretty(&summary).map_err(|e| e.to_string())?;
    let summary_path = out_dir.join("live-audit-summary.json");
    std::fs::write(&summary_path, &summary_json)
        .map_err(|e| format!("failed to write {}: {e}", summary_path.display()))?;
    println!("{summary_json}");
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut snapshot: Option<PathBuf> = None;
    let mut vocab: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut limit: Option<usize> = None;
    let mut card_filter: Option<String> = None;
    let mut threads: usize = std::thread::available_parallelism()
        .map(|n| n.get().min(8))
        .unwrap_or(4);
    let mut stress_boards = false;
    let mut semantic_probes = false;
    let mut noop_detector = false;
    let mut sample_every: usize = 1;

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--snapshot" if i + 1 < args.len() => {
                snapshot = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--vocab" if i + 1 < args.len() => {
                vocab = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--out-dir" if i + 1 < args.len() => {
                out_dir = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--limit" if i + 1 < args.len() => {
                limit = args[i + 1].parse().ok();
                i += 2;
            }
            "--card" if i + 1 < args.len() => {
                card_filter = Some(args[i + 1].clone());
                i += 2;
            }
            "--threads" if i + 1 < args.len() => {
                if let Ok(n) = args[i + 1].parse::<usize>()
                    && n >= 1
                {
                    threads = n;
                }
                i += 2;
            }
            "--stress-boards" => {
                stress_boards = true;
                i += 1;
            }
            "--semantic-probes" => {
                semantic_probes = true;
                i += 1;
            }
            "--noop-detector" => {
                noop_detector = true;
                i += 1;
            }
            "--sample-every" if i + 1 < args.len() => {
                if let Ok(n) = args[i + 1].parse::<usize>()
                    && n >= 1
                {
                    sample_every = n;
                }
                i += 2;
            }
            other => {
                eprintln!("Unknown arg: {other}");
                return ExitCode::FAILURE;
            }
        }
    }

    let (Some(snap), Some(voc), Some(out)) = (snapshot, vocab, out_dir) else {
        eprintln!(
            "Usage: spellwake-live-audit --snapshot <cards.jsonl.gz> --vocab <vocab.json> --out-dir <dir> [--limit N] [--card <name>] [--threads N] [--stress-boards] [--semantic-probes] [--sample-every N]"
        );
        return ExitCode::FAILURE;
    };

    std::thread::Builder::new()
        .name("spellwake-live-audit".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let config = LiveAuditConfig {
                snapshot: &snap,
                vocab_path: &voc,
                out_dir: &out,
                limit,
                card_filter: card_filter.as_deref(),
                threads,
                modes: AuditRunModes {
                    stress_boards,
                    semantic_probes,
                    noop_detector,
                },
                sample_every,
            };
            match run_live_audit(&config) {
                Ok(code) => code,
                Err(err) => {
                    eprintln!("Error: {err}");
                    ExitCode::FAILURE
                }
            }
        })
        .expect("spawn live audit main thread")
        .join()
        .expect("live audit main thread panicked")
}
