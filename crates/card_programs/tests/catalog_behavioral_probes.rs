//! Tier B (Wave 6) — Automated Catalog Behavioral Probe Harness.
//!
//! Compiles and executes every card in Spellwake's canonical card catalog (offline
//! `benchmark-oracle-faces.json` by default; full 34,911-card `CataloguePolicy::canonical()`
//! Scryfall JSONL[.gz] snapshot when `SPELLWAKE_PROBE_CATALOG` is set) inside four
//! standardized populated `GameState` sandboxes and enforces five universal behavioral
//! invariants without golden-file lock-in:
//!   1. Zero panics & zero decision deadlocks (bounded budgets).
//!   2. Live `GameState::advance` action-acceptance across matched board sandboxes.
//!   3. Non-noop resolution proof (measurable `GameState` delta beyond stack->graveyard,
//!      measured strictly over the probe's own resolution, plus zone/state proof for permanents & lands).
//!   4. Physical object conservation & CR 704 SBA sanity (`physical_objects()`, zone indexes,
//!      no 0-toughness / lethal-damage survivors, no attachment cycles).
//!   5. Exact `GameState` determinism check (`state1 == state2` across identical seeded replays).
//!
//! Failures are grouped by `(category, signature)` (max 5 sample names per signature) and
//! gated by the ratcheting allowlist at `tests/domains/rules-engine/probe-allowlist.json`
//! (fails immediately on any regression OR any stale allowlist entry).

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Cursor};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use flate2::read::MultiGzDecoder;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use spellwake_card_programs::{
    catalog_support::{compile_card_program_for_audit, vocabulary_with_extra_subtypes},
    custom_card::{CustomCardCompileInput, CustomCardFaceRules, compile_custom_card},
};
use spellwake_content::{
    BulkMetadata, CardBucket, CataloguePolicy, Inventory, inventory as build_inventory,
};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::{CostExileZone, ExtraActivationCost},
    characteristics::{CardType, KeywordAbility},
    checks::CheckDecision,
    combat::{
        AttackDeclaration, BlockDeclaration, CombatDamageAssignment, CombatDecision, CombatRules,
    },
    damage::DamageAllocation,
    effects::{
        CastRecoveryChoice, CopyTargetChoice, CounterKind, DamageDecision, DecisionReply,
        DrawReplacementChoice, DrawReplacementDomain, LibraryChoiceKind, LibraryTopReply,
        OptionalEffectChoice, PileChoice, ResolutionPaymentReply, SeedCard, ZoneOptionalAnswer,
        ZoneReplacementReply, ZoneReplacementRequest,
    },
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    land::{CardNameIndex, EntryChoice, EntryTap},
    mana::{
        CastMode, CastResource, CastingPayment, FloatingMana, ManaCost, ManaPayment, ManaSpend,
        ManaType,
    },
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    opening::{MulliganChoice, OpeningDecision},
    priority::{PriorityPhase, SeatId},
    program::{
        BodyTarget, ExecutableBody, Instruction, ObjectFilter, Program, ProgramKind,
        SingleTargetKind, SplitHalf, TargetBound, TargetZone,
    },
    setup::GameSeed,
    shuffle::EntropyTape,
    stack_window::{StackEntryId, StackKind, WindowPhase},
    targets::TargetRef,
    toolbox::{PromptChoiceReply, ResolvedPromptDomain},
    turn::{Step, TurnStart},
};

#[path = "../../../crates/engine/test_support/creature_vocabulary.rs"]
mod test_vocabulary;

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);
const PROBE_CARD_ID: CardId = CardId(1);
const MAX_DECISIONS: usize = 32;
const MAX_PRIORITY_PASSES: usize = 64;
const MAX_SAMPLES_PER_SIGNATURE: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(clippy::enum_variant_names)]
enum SandboxKind {
    StandardMainBoard,
    StackResponseBoard,
    CombatStepBoard,
    GraveyardZoneBoard,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StackFixtureKind {
    /// Bob casts Divination ({2}{U} Sorcery, untargeted).
    Divination,
    /// Bob casts Lightning Bolt ({R} Instant, targeting Alice's Bear).
    LightningBolt,
    /// Bob casts Grizzly Bears ({1}{G} Creature spell).
    GrizzlyBears,
}

fn select_stack_fixture(oracle_text: &str) -> StackFixtureKind {
    let low = oracle_text.to_ascii_lowercase();
    if low.contains("single target")
        || low.contains("new target")
        || low.contains("change the target")
        || low.contains("mana value 1")
        || low.contains("mana value 1 or less")
        || low.contains("instant spell")
        || low.contains("red spell")
    {
        StackFixtureKind::LightningBolt
    } else if (low.contains("mana value 2")
        || low.contains("mana value 2 or less")
        || (low.contains("creature spell") && !low.contains("noncreature spell"))
        || low.contains("green spell"))
        && !low.contains("noncreature")
    {
        StackFixtureKind::GrizzlyBears
    } else {
        StackFixtureKind::Divination
    }
}

fn is_in_game_only_noncastable_permanent(program: &Program, type_line: &str) -> bool {
    if program.printed_mana_cost().is_some()
        || program.has_type(CardType::Land)
        || matches!(program.kind, ProgramKind::Spell(_))
    {
        return false;
    }
    let tl = type_line.trim();
    tl.starts_with("Token")
        || tl.starts_with("Legendary Token")
        || tl.starts_with("Artifact Token")
        || tl.starts_with("Enchantment Token")
        || tl.starts_with("Emblem")
        || tl == "Plane"
        || tl.starts_with("Plane ")
        || tl.starts_with("Plane —")
        || tl == "Scheme"
        || tl.starts_with("Scheme ")
        || tl.starts_with("Ongoing Scheme")
        || tl == "Vanguard"
        || tl.starts_with("Vanguard ")
        || tl == "Phenomenon"
        || tl.starts_with("Phenomenon ")
        || tl == "Conspiracy"
        || tl.starts_with("Conspiracy ")
        || tl == "Card"
        || tl.starts_with("Card ")
        || tl.starts_with("Hero")
        || tl.starts_with("Dungeon")
        || tl.starts_with("Stickers")
        || tl.starts_with("Attraction")
        || tl.starts_with("Contraption")
        || tl.starts_with("Bounty")
}

/// Named cards referenced by Alchemy/Mystery-Booster conjure & token-copy effects across the
/// canonical catalog. Compiled once from the loaded `Inventory` (plus synthetic Alchemy `Gunk`
/// token-card template) and attached via `GameState::set_conjure_catalog`.
const KNOWN_CONJURE_CARD_NAMES: &[&str] = &[
    "Fblthp, the Lost",
    "Pacifism",
    "Chitterspitter",
    "Black Lotus",
    "Mox Pearl",
    "Mox Sapphire",
    "Mox Jet",
    "Mox Ruby",
    "Mox Emerald",
    "Ancestral Recall",
    "Time Walk",
    "Timetwister",
    "Stab Wound",
    "Midnight Clock",
    "Blood Artist",
    "Elesh Norn, Mother of Machines",
    "Jin-Gitaxias, Progress Tyrant",
    "Sheoldred, the Apocalypse",
    "Urabrask, Heretic Praetor",
    "Vorinclex, Monstrous Raider",
    "Ebon Praetor",
    "Lightning Bolt",
    "Abrupt Decay",
    "Blightning",
    "Bloodbraid Elf",
    "Liliana of the Veil",
    "Tarmogoyf",
    "Sigardian Evangel",
    "Plains",
    "Island",
    "Swamp",
    "Mountain",
    "Forest",
];

fn build_conjure_catalog(inventory: Option<&Inventory>) -> Arc<BTreeMap<String, Arc<Program>>> {
    let vocab = probe_vocab();
    let mut map = BTreeMap::new();
    // Synthetic "Gunk" token-card (colorless sorcery, no mana cost, Cycling {4}) referenced by
    // Gunk Slug & Fludge, Gunk Guardian.
    let mut gunk = compile_fixture(&vocab, "Gunk", "Artifact", None, None, None, "Cycling {4}");
    gunk.card_types = [CardType::Sorcery].into_iter().collect();
    map.insert("gunk".to_owned(), Arc::new(gunk));
    if let Some(inv) = inventory {
        let wanted: BTreeSet<&str> = KNOWN_CONJURE_CARD_NAMES.iter().copied().collect();
        for card in &inv.cards {
            if !wanted.contains(card.name.as_str()) {
                continue;
            }
            let key = card.name.to_ascii_lowercase();
            if map.contains_key(&key) {
                continue;
            }
            let mut nonland = None;
            if let Ok(prog) = compile_card_program_for_audit(card, inv, &vocab, &mut nonland) {
                map.insert(key, Arc::new(*prog));
            }
        }
    }
    // Canonical Power Nine fallback templates (Scryfall bulk lists these under digital `vma`
    // printings, which CataloguePolicy excludes; Oracle of the Alpha conjures all nine).
    let power_nine: &[(&str, &str, &str, &str)] = &[
        (
            "Black Lotus",
            "Artifact",
            "{0}",
            "{T}, Sacrifice Black Lotus: Add three mana of any one color.",
        ),
        ("Mox Pearl", "Artifact", "{0}", "{T}: Add {W}."),
        ("Mox Sapphire", "Artifact", "{0}", "{T}: Add {U}."),
        ("Mox Jet", "Artifact", "{0}", "{T}: Add {B}."),
        ("Mox Ruby", "Artifact", "{0}", "{T}: Add {R}."),
        ("Mox Emerald", "Artifact", "{0}", "{T}: Add {G}."),
        (
            "Ancestral Recall",
            "Instant",
            "{U}",
            "Target player draws three cards.",
        ),
        (
            "Time Walk",
            "Sorcery",
            "{1}{U}",
            "Take an extra turn after this one.",
        ),
        (
            "Timetwister",
            "Sorcery",
            "{2}{U}",
            "Each player shuffles their hand and graveyard into their library, then draws seven cards.",
        ),
    ];
    for &(name, tl, mc, oracle) in power_nine {
        let key = name.to_ascii_lowercase();
        map.entry(key).or_insert_with(|| {
            Arc::new(compile_fixture(
                &vocab,
                name,
                tl,
                Some(mc),
                None,
                None,
                oracle,
            ))
        });
    }
    Arc::new(map)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum FailureCategory {
    CompileUnsupported,
    Panic,
    DecisionDeadlock,
    ActionRejected,
    SilentNoopResolution,
    SbaViolation,
    Nondeterministic,
}

impl FailureCategory {
    fn is_allowlistable(self) -> bool {
        matches!(
            self,
            Self::CompileUnsupported | Self::ActionRejected | Self::SilentNoopResolution
        )
    }
}

#[derive(Debug, Clone)]
struct ProbeCardEntry {
    key: String,
    name: String,
    oracle_text: String,
    type_line: String,
    source: ProbeCardSource,
}

#[derive(Debug, Clone)]
enum ProbeCardSource {
    CustomInput(CustomCardCompileInput),
    InventoryIndex {
        inventory: Arc<Inventory>,
        idx: usize,
    },
}

#[derive(Debug, Clone)]
struct ProbeOutcome {
    key: String,
    name: String,
    failure: Option<(FailureCategory, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct AllowlistEntry {
    name: String,
    category: FailureCategory,
    reason: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ProbeAllowlistFile {
    schema_version: u32,
    description: String,
    entries: BTreeMap<String, AllowlistEntry>,
}

struct SandboxFixtures {
    bear: Program,
    flier: Program,
    artifact: Program,
    enchantment: Program,
    planeswalker: Program,
    plains: Program,
    island: Program,
    swamp: Program,
    mountain: Program,
    forest: Program,
    bolt: Program,
    divination: Program,
    bob_sorcery: Program,
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .to_path_buf()
}

fn probe_vocab() -> Arc<CreatureTypeVocabulary> {
    static VOCAB: OnceLock<Arc<CreatureTypeVocabulary>> = OnceLock::new();
    Arc::clone(VOCAB.get_or_init(|| {
        let path = repo_root().join(
            "tests/domains/rules-engine/benchmarks/reported-cards/creature-vocabulary-20261106.json",
        );
        let base = test_vocabulary::load_vocabulary(&path)
            .expect("pinned benchmark creature vocabulary");
        Arc::new(vocabulary_with_extra_subtypes(&base))
    }))
}

fn compile_fixture(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    loyalty: Option<&str>,
    oracle_text: &str,
) -> Program {
    let input = CustomCardCompileInput {
        layout: "normal".to_owned(),
        rarity: "common".to_owned(),
        set_plugin: None,
        faces: vec![CustomCardFaceRules {
            name: name.to_owned(),
            mana_cost: mana_cost.map(ToOwned::to_owned),
            type_line: type_line.to_owned(),
            oracle_text: oracle_text.to_owned(),
            power: pt.map(|(p, _)| p.to_owned()),
            toughness: pt.map(|(_, t)| t.to_owned()),
            loyalty: loyalty.map(ToOwned::to_owned),
            defense: None,
            color_indicator: None,
        }],
    };
    let compiled = compile_custom_card(&input, vocab);
    *compiled.program.unwrap_or_else(|| {
        panic!(
            "fixture {name} compile failed: {:?}",
            compiled.report.diagnostics
        )
    })
}

fn sandbox_fixtures() -> &'static SandboxFixtures {
    static FIXTURES: OnceLock<SandboxFixtures> = OnceLock::new();
    FIXTURES.get_or_init(|| {
        let v = probe_vocab();
        SandboxFixtures {
            bear: compile_fixture(
                &v,
                "Grizzly Bears",
                "Creature — Bear",
                Some("{1}{G}"),
                Some(("3", "3")),
                None,
                "",
            ),
            flier: compile_fixture(
                &v,
                "Wind Drake",
                "Creature — Drake",
                Some("{2}{U}"),
                Some(("2", "2")),
                None,
                "Flying",
            ),
            artifact: compile_fixture(
                &v,
                "Sol Ring",
                "Artifact",
                Some("{1}"),
                None,
                None,
                "{T}: Add {C}{C}.",
            ),
            enchantment: compile_fixture(
                &v,
                "Glorious Anthem",
                "Enchantment",
                Some("{1}{W}{W}"),
                None,
                None,
                "Creatures you control get +1/+1.",
            ),
            planeswalker: compile_fixture(
                &v,
                "Jace Beleren",
                "Legendary Planeswalker — Jace",
                Some("{1}{U}{U}"),
                None,
                Some("4"),
                "+2: Each player draws a card.\n-1: Target player draws a card.",
            ),
            plains: compile_fixture(
                &v,
                "Plains",
                "Basic Land — Plains",
                None,
                None,
                None,
                "{T}: Add {W}.",
            ),
            island: compile_fixture(
                &v,
                "Island",
                "Basic Land — Island",
                None,
                None,
                None,
                "{T}: Add {U}.",
            ),
            swamp: compile_fixture(
                &v,
                "Swamp",
                "Basic Land — Swamp",
                None,
                None,
                None,
                "{T}: Add {B}.",
            ),
            mountain: compile_fixture(
                &v,
                "Mountain",
                "Basic Land — Mountain",
                None,
                None,
                None,
                "{T}: Add {R}.",
            ),
            forest: compile_fixture(
                &v,
                "Forest",
                "Basic Land — Forest",
                None,
                None,
                None,
                "{T}: Add {G}.",
            ),
            bolt: compile_fixture(
                &v,
                "Lightning Bolt",
                "Instant",
                Some("{R}"),
                None,
                None,
                "Lightning Bolt deals 3 damage to any target.",
            ),
            divination: compile_fixture(
                &v,
                "Divination",
                "Sorcery",
                Some("{2}{U}"),
                None,
                None,
                "Draw two cards.",
            ),
            bob_sorcery: compile_fixture(
                &v,
                "Divination",
                "Sorcery",
                Some("{2}{U}"),
                None,
                None,
                "Draw two cards.",
            ),
        }
    })
}

fn fnv1a64_bytes(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn parse_probe_shard_str(raw: &str) -> Result<Option<(usize, usize)>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let (idx_s, total_s) = trimmed.split_once('/').ok_or_else(|| {
        format!("invalid SPELLWAKE_PROBE_SHARD='{trimmed}': expected '<1-based-index>/<total>'")
    })?;
    if total_s.contains('/') {
        return Err(format!("invalid SPELLWAKE_PROBE_SHARD='{trimmed}'"));
    }
    let idx: usize = idx_s
        .trim()
        .parse()
        .map_err(|_| format!("invalid shard index in SPELLWAKE_PROBE_SHARD='{trimmed}'"))?;
    let total: usize = total_s
        .trim()
        .parse()
        .map_err(|_| format!("invalid shard total in SPELLWAKE_PROBE_SHARD='{trimmed}'"))?;
    if total == 0 || idx == 0 || idx > total {
        return Err(format!(
            "SPELLWAKE_PROBE_SHARD='{trimmed}' out of bounds: require 1 <= idx <= total"
        ));
    }
    Ok(Some((idx, total)))
}

fn parse_probe_shard() -> Option<(usize, usize)> {
    let raw = std::env::var("SPELLWAKE_PROBE_SHARD").ok()?;
    parse_probe_shard_str(&raw).unwrap_or_else(|e| panic!("{e}"))
}

fn body_targets_stack(bt: &BodyTarget) -> bool {
    match bt {
        BodyTarget::Spell { .. }
        | BodyTarget::StackEntry(_)
        | BodyTarget::Object {
            zone: TargetZone::Stack,
            ..
        } => true,
        BodyTarget::MultiTarget(spec) => spec.slots.iter().any(|slot| {
            matches!(
                &slot.kind,
                SingleTargetKind::Spell { .. }
                    | SingleTargetKind::StackEntry(_)
                    | SingleTargetKind::Object {
                        zone: TargetZone::Stack,
                        ..
                    }
            )
        }),
        _ => false,
    }
}

fn select_sandbox(program: &Program, oracle_text: &str, type_line: &str) -> SandboxKind {
    let low = oracle_text.to_ascii_lowercase();
    let tl_low = type_line.to_ascii_lowercase();

    if let ProgramKind::Spell(spell) = &program.kind {
        let targets_stack = body_targets_stack(&spell.body.target)
            || low.contains("counter target")
            || low.contains("copy target instant")
            || low.contains("copy target sorcery")
            || low.contains("change the target of target spell")
            || low.contains("exile target spell");
        if targets_stack {
            return SandboxKind::StackResponseBoard;
        }
    }

    if (tl_low.contains("instant") || program.printed_keywords.contains(&KeywordAbility::Flash))
        && (low.contains("target attacking")
            || low.contains("target blocking")
            || low.contains("attacking creature")
            || low.contains("blocking creature")
            || low.contains("prevent all combat damage")
            || low.contains("cast this spell only during combat")
            || low.contains("cast this spell only before blockers")
            || low.contains("cast this spell only after blockers"))
    {
        return SandboxKind::CombatStepBoard;
    }

    if program.flashback.is_some()
        && program.flashback_sacrifice_creatures == 0
        && program.flashback_tap_white_creatures == 0
        && program.flashback_extra_costs.is_empty()
    {
        return SandboxKind::GraveyardZoneBoard;
    }
    if program.split.as_ref().is_some_and(|s| s.aftermath) {
        return SandboxKind::GraveyardZoneBoard;
    }

    SandboxKind::StandardMainBoard
}

fn build_sandbox_game(
    probe_program: Program,
    sandbox: SandboxKind,
    stack_fixture: StackFixtureKind,
    seed_on_battlefield: bool,
    conjure_catalog: Option<&Arc<BTreeMap<String, Arc<Program>>>>,
) -> Result<(GameState, BTreeSet<CardId>), String> {
    let vocab = probe_vocab();
    let fixtures = sandbox_fixtures();
    let probe_dest = if seed_on_battlefield {
        ObjectDestination::Battlefield { controller: ALICE }
    } else {
        match sandbox {
            SandboxKind::GraveyardZoneBoard => ObjectDestination::Graveyard,
            _ => ObjectDestination::Hand,
        }
    };

    let mut seeds = vec![
        SeedCard {
            card: PROBE_CARD_ID,
            owner: ALICE,
            destination: probe_dest,
            program: probe_program,
        },
        // Alice battlefield: 5 basic lands, 3/3 non-legendary creature, artifact, enchantment, planeswalker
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
            program: fixtures.artifact.clone(),
        },
        SeedCard {
            card: CardId(4),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.enchantment.clone(),
        },
        SeedCard {
            card: CardId(5),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.planeswalker.clone(),
        },
        SeedCard {
            card: CardId(6),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.plains.clone(),
        },
        SeedCard {
            card: CardId(7),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.island.clone(),
        },
        SeedCard {
            card: CardId(8),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.swamp.clone(),
        },
        SeedCard {
            card: CardId(9),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.mountain.clone(),
        },
        SeedCard {
            card: CardId(10),
            owner: ALICE,
            destination: ObjectDestination::Battlefield { controller: ALICE },
            program: fixtures.forest.clone(),
        },
        // Bob battlefield: 5 basic lands, 2/2 creature, 3/3 creature, artifact, enchantment, planeswalker
        SeedCard {
            card: CardId(11),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: fixtures.flier.clone(),
        },
        SeedCard {
            card: CardId(12),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: fixtures.bear.clone(),
        },
        SeedCard {
            card: CardId(13),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: fixtures.artifact.clone(),
        },
        SeedCard {
            card: CardId(14),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: fixtures.enchantment.clone(),
        },
        SeedCard {
            card: CardId(15),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: fixtures.planeswalker.clone(),
        },
        SeedCard {
            card: CardId(16),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: fixtures.plains.clone(),
        },
        SeedCard {
            card: CardId(17),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: fixtures.island.clone(),
        },
        SeedCard {
            card: CardId(18),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: fixtures.swamp.clone(),
        },
        SeedCard {
            card: CardId(19),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: fixtures.mountain.clone(),
        },
        SeedCard {
            card: CardId(20),
            owner: BOB,
            destination: ObjectDestination::Battlefield { controller: BOB },
            program: fixtures.forest.clone(),
        },
        // Alice hand (2 extra cards)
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
        // Bob hand (2 cards; CardId(23) is cast on stack in StackResponseBoard)
        SeedCard {
            card: CardId(23),
            owner: BOB,
            destination: ObjectDestination::Hand,
            program: match stack_fixture {
                StackFixtureKind::Divination => fixtures.bob_sorcery.clone(),
                StackFixtureKind::LightningBolt => fixtures.bolt.clone(),
                StackFixtureKind::GrizzlyBears => fixtures.bear.clone(),
            },
        },
        SeedCard {
            card: CardId(24),
            owner: BOB,
            destination: ObjectDestination::Hand,
            program: fixtures.bear.clone(),
        },
        // Alice graveyard (diverse cards for delve/escape/reanimation)
        SeedCard {
            card: CardId(25),
            owner: ALICE,
            destination: ObjectDestination::Graveyard,
            program: fixtures.bear.clone(),
        },
        SeedCard {
            card: CardId(26),
            owner: ALICE,
            destination: ObjectDestination::Graveyard,
            program: fixtures.bolt.clone(),
        },
        SeedCard {
            card: CardId(27),
            owner: ALICE,
            destination: ObjectDestination::Graveyard,
            program: fixtures.artifact.clone(),
        },
        SeedCard {
            card: CardId(28),
            owner: ALICE,
            destination: ObjectDestination::Graveyard,
            program: fixtures.enchantment.clone(),
        },
        SeedCard {
            card: CardId(29),
            owner: ALICE,
            destination: ObjectDestination::Graveyard,
            program: fixtures.forest.clone(),
        },
        // Bob graveyard (2 cards) + 1 exiled card for exile-targeting spells (e.g. Pull from Eternity)
        SeedCard {
            card: CardId(30),
            owner: BOB,
            destination: ObjectDestination::Graveyard,
            program: fixtures.bear.clone(),
        },
        SeedCard {
            card: CardId(31),
            owner: BOB,
            destination: ObjectDestination::Graveyard,
            program: fixtures.bolt.clone(),
        },
        SeedCard {
            card: CardId(32),
            owner: ALICE,
            destination: ObjectDestination::Exile,
            program: fixtures.bear.clone(),
        },
    ];

    for idx in 0..6u64 {
        let prog = match idx % 3 {
            0 => fixtures.bear.clone(),
            1 => fixtures.forest.clone(),
            _ => fixtures.divination.clone(),
        };
        seeds.push(SeedCard {
            card: CardId(40 + idx),
            owner: ALICE,
            destination: ObjectDestination::LibraryTop,
            program: prog.clone(),
        });
        seeds.push(SeedCard {
            card: CardId(50 + idx),
            owner: BOB,
            destination: ObjectDestination::LibraryTop,
            program: prog,
        });
    }

    let expected_cards: BTreeSet<CardId> = seeds.iter().map(|s| s.card).collect();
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

    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "tier-b-probe".into(),
        vocab.rules_revision().into(),
        "catalogue".into(),
        "programs".into(),
        "catalog-behavioral-probes".into(),
        vocab.id(),
        names.id(),
    )
    .map_err(|e| format!("GameContext::new failed: {e:?}"))?;

    let active = match sandbox {
        SandboxKind::StackResponseBoard => BOB,
        _ => ALICE,
    };
    let start_step = match sandbox {
        SandboxKind::CombatStepBoard => Step::BeginningCombat,
        _ => Step::PrecombatMain,
    };

    let seed = GameSeed::with_uniform_life(
        vec![ALICE, BOB],
        active,
        seeds,
        battlefield_order,
        mana,
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    let mut game = GameState::initialize_scheduled_with_setup(
        GameId(770_001),
        context,
        seed,
        TurnStart {
            number: 4,
            step: start_step,
        },
        |g| {
            g.seed_turn_start_control(ALICE)?;
            g.seed_turn_start_control(BOB)?;
            for pw_card in [CardId(5), CardId(15)] {
                if let Some(pw_oid) = find_object_by_card(g, pw_card) {
                    g.seed_permanent_counter(pw_oid, CounterKind::Loyalty, 4.into())?;
                }
            }
            Ok(())
        },
    )
    .map_err(|e| format!("initialize_scheduled failed: {e:?}"))?
    .into_state()
    .with_entropy(EntropyTape::new(vec![3; 128]));
    if let Some(catalog) = conjure_catalog {
        game.set_conjure_catalog(Arc::clone(catalog));
    }

    match sandbox {
        SandboxKind::StackResponseBoard => {
            let bob_spell_id = find_object_by_card(&game, CardId(23))
                .ok_or_else(|| "missing Bob stack fixture".to_owned())?;
            let (bob_cost, bob_target) = match stack_fixture {
                StackFixtureKind::Divination => {
                    let mut c = ManaCost::generic(2.into());
                    c.required.insert(ManaType::Blue, 1.into());
                    (c, None)
                }
                StackFixtureKind::LightningBolt => {
                    let mut c = ManaCost::free();
                    c.required.insert(ManaType::Red, 1.into());
                    let alice_bear = find_object_by_card(&game, CardId(2))
                        .ok_or_else(|| "missing Alice bear target for Bob Bolt".to_owned())?;
                    (c, Some(TargetRef::Object(alice_bear)))
                }
                StackFixtureKind::GrizzlyBears => {
                    let mut c = ManaCost::generic(1.into());
                    c.required.insert(ManaType::Green, 1.into());
                    (c, None)
                }
            };
            let pay = build_mana_payment(&game, BOB, &bob_cost)
                .ok_or_else(|| "Bob mana payment failed".to_owned())?;
            let cand = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: BOB,
                    command: GameCommand::CastWithResources {
                        spell: bob_spell_id,
                        target: bob_target,
                        payment: CastingPayment {
                            mana: Some(pay),
                            ..Default::default()
                        },
                    },
                })
                .map_err(|e| format!("Bob stack fixture cast failed: {e:?}"))?;
            game = cand.into_state();
            let cand = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: BOB,
                    command: GameCommand::Pass,
                })
                .map_err(|e| format!("Bob priority pass failed: {e:?}"))?;
            game = cand.into_state();
        }
        SandboxKind::CombatStepBoard => {
            let alice_bear = find_object_by_card(&game, CardId(2))
                .ok_or_else(|| "missing Alice bear fixture".to_owned())?;
            let bob_flier = find_object_by_card(&game, CardId(11))
                .ok_or_else(|| "missing Bob flier fixture".to_owned())?;
            for _ in 0..16 {
                if let Some(dec) = game.pending_decision().cloned() {
                    let reply = match dec.frame() {
                        RuleFrame::Combat(CombatDecision::Attackers(_)) => {
                            DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                                attacker: alice_bear,
                                defender: BOB,
                                defending_planeswalker: None,
                            }])
                        }
                        RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                            DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                                blocker: bob_flier,
                                attacker: alice_bear,
                            }])
                        }
                        _ => break,
                    };
                    game = game
                        .advance(GameInput {
                            basis: game.basis().clone(),
                            actor: dec.chooser(),
                            command: GameCommand::Reply {
                                decision: dec.id(),
                                choice: reply,
                            },
                        })
                        .map_err(|e| format!("combat setup decision failed: {e:?}"))?
                        .into_state();
                    continue;
                }
                if game.turn().map(|t| t.position().step) == Some(Step::DeclareBlockers)
                    && current_priority_actor(&game) == Some(ALICE)
                {
                    break;
                }
                let actor = current_priority_actor(&game).unwrap_or(ALICE);
                game = game
                    .advance(GameInput {
                        basis: game.basis().clone(),
                        actor,
                        command: GameCommand::Pass,
                    })
                    .map_err(|e| format!("combat setup pass failed: {e:?}"))?
                    .into_state();
            }
            // CR 500.4 empties floating mana on step transitions (BeginningCombat ->
            // DeclareAttackers -> DeclareBlockers), so replenish floating mana for the
            // DeclareBlockers priority window.
            for seat in [ALICE, BOB] {
                for mt in [
                    ManaType::White,
                    ManaType::Blue,
                    ManaType::Black,
                    ManaType::Red,
                    ManaType::Green,
                    ManaType::Colourless,
                ] {
                    game.seed_floating_mana(seat, mt, 12.into())
                        .map_err(|e| format!("combat mana seed failed: {e:?}"))?;
                }
            }
        }
        SandboxKind::StandardMainBoard | SandboxKind::GraveyardZoneBoard => {}
    }

    Ok((game, expected_cards))
}

fn find_object_by_card(game: &GameState, card: CardId) -> Option<ObjectId> {
    game.execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(card))
        .map(|o| o.id())
}

fn current_priority_actor(game: &GameState) -> Option<SeatId> {
    match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder })
        | WindowPhase::Priority(PriorityPhase::RequiresChecks { candidate: holder }) => {
            Some(holder)
        }
        _ => None,
    }
}

fn build_mana_payment(game: &GameState, actor: SeatId, cost: &ManaCost) -> Option<ManaPayment> {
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
    let mut generic_left = cost.generic.to_usize().unwrap_or(0) as i64;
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

fn candidate_replies(
    game: &GameState,
    frame: &RuleFrame,
    vocab: &CreatureTypeVocabulary,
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
        RuleFrame::EntryChoice(ec) => match ec.rule() {
            EntryTap::AlwaysChooseColor | EntryTap::ChooseColor => {
                out.push(DecisionReply::EntryChoice(EntryChoice::Color(
                    ManaType::Blue,
                )));
            }
            EntryTap::ChooseColorExcept(excl) | EntryTap::AlwaysChooseColorExcept(excl) => {
                let pick = if excl == ManaType::Blue {
                    ManaType::Green
                } else {
                    ManaType::Blue
                };
                out.push(DecisionReply::EntryChoice(EntryChoice::Color(pick)));
            }
            EntryTap::ChooseCreatureType => {
                if let Some(ct) = vocab
                    .resolve_label("Bear")
                    .or_else(|| vocab.resolve_label("Human"))
                {
                    out.push(DecisionReply::EntryChoice(EntryChoice::CreatureType(ct)));
                }
            }
            EntryTap::ChooseOpponent | EntryTap::ChoosePlayer | EntryTap::SiegeProtector => {
                out.push(DecisionReply::EntryChoice(EntryChoice::Opponent(BOB)));
                out.push(DecisionReply::EntryChoice(EntryChoice::Opponent(ALICE)));
            }
            EntryTap::ChooseTwoPlayers => {
                out.push(DecisionReply::EntryChoice(EntryChoice::Players([
                    ALICE, BOB,
                ])));
            }
            EntryTap::UnlessPayLife(_) => {
                out.push(DecisionReply::EntryChoice(EntryChoice::PayLife(true)));
                out.push(DecisionReply::EntryChoice(EntryChoice::PayLife(false)));
            }
            EntryTap::ChoosePermanent { optional, .. } => {
                if let Some(&first) = ec.eligible_reveals().first() {
                    out.push(DecisionReply::EntryChoice(EntryChoice::Reveal(Some(first))));
                }
                if optional || ec.eligible_reveals().is_empty() {
                    out.push(DecisionReply::EntryChoice(EntryChoice::Reveal(None)));
                }
            }
            EntryTap::ReadAhead { .. } => {
                out.push(DecisionReply::EntryChoice(EntryChoice::Chapter(1)));
            }
            EntryTap::UnlessRevealHandLandType(_, _) | EntryTap::UnlessRevealHandSubtype { .. } => {
                out.push(DecisionReply::EntryChoice(EntryChoice::Reveal(None)));
            }
            _ => {
                if !ec.card_names().is_empty() {
                    out.push(DecisionReply::EntryChoice(EntryChoice::CardName(
                        CardNameIndex(0),
                    )));
                }
                out.push(DecisionReply::EntryChoice(EntryChoice::OptionIndex(0)));
                out.push(DecisionReply::EntryChoice(EntryChoice::Color(
                    ManaType::Blue,
                )));
                out.push(DecisionReply::EntryChoice(EntryChoice::Text(
                    "Bear".to_owned(),
                )));
            }
        },
        RuleFrame::TokenEntryChoice(tc) => match tc.rule() {
            EntryTap::AlwaysChooseColor | EntryTap::ChooseColor => {
                out.push(DecisionReply::TokenEntryChoice(EntryChoice::Color(
                    ManaType::Blue,
                )));
            }
            EntryTap::ChooseCreatureType => {
                if let Some(ct) = vocab
                    .resolve_label("Bear")
                    .or_else(|| vocab.resolve_label("Human"))
                {
                    out.push(DecisionReply::TokenEntryChoice(EntryChoice::CreatureType(
                        ct,
                    )));
                }
            }
            _ => {
                out.push(DecisionReply::TokenEntryChoice(EntryChoice::OptionIndex(0)));
                out.push(DecisionReply::TokenEntryChoice(EntryChoice::Color(
                    ManaType::Blue,
                )));
            }
        },
        RuleFrame::TokenAuraChoice(ta) => {
            for &t in ta.domain().iter().take(4) {
                out.push(DecisionReply::TokenAuraChoice(t));
            }
        }
        RuleFrame::ZoneReplacement(zr) => match zr.request() {
            ZoneReplacementRequest::Select { applications } => {
                if let Some(&app) = applications.first() {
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
                out.push(DecisionReply::ZoneReplacement(
                    ZoneReplacementReply::Devour(choices.first().copied()),
                ));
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
                out.push(DecisionReply::ZoneReplacement(
                    ZoneReplacementReply::Amplify(choices.first().copied()),
                ));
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
                let dom = lt.domain_top_first().to_vec();
                out.push(DecisionReply::LibraryTop(LibraryTopReply::Scry {
                    top_first: Vec::new(),
                    bottom_top_first: dom.clone(),
                }));
                out.push(DecisionReply::LibraryTop(LibraryTopReply::Scry {
                    top_first: dom,
                    bottom_top_first: Vec::new(),
                }));
            }
            LibraryChoiceKind::Surveil => {
                let dom = lt.domain_top_first().to_vec();
                out.push(DecisionReply::LibraryTop(LibraryTopReply::Surveil {
                    top_first: Vec::new(),
                    to_graveyard: dom.clone(),
                }));
                out.push(DecisionReply::LibraryTop(LibraryTopReply::Surveil {
                    top_first: dom,
                    to_graveyard: Vec::new(),
                }));
            }
            LibraryChoiceKind::Search => {
                let elig = lt.eligible_results();
                if lt.is_bounded_batch_search() {
                    let take = lt.search_batch_limit().min(elig.len());
                    if take > 0 {
                        out.push(DecisionReply::LibraryTop(
                            LibraryTopReply::SearchWithEntryColors {
                                selected: elig.iter().copied().take(take).collect(),
                                colors: Vec::new(),
                            },
                        ));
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
                out.push(DecisionReply::LibraryTop(
                    LibraryTopReply::SearchHandGraveyard {
                        hand: elig.first().copied(),
                        graveyard: elig.get(1).copied(),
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
            if step_idx >= 4 {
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
            CheckDecision::AssignSector(_) => {
                out.extend((0..3).map(DecisionReply::OptionIndex));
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
                if modal.optional || min == 0 {
                    out.push(DecisionReply::TriggerModes(Vec::new()));
                }
            } else if let Some(slots) = tgt.target_slots() {
                // Attempt 1: pick distinct targets across slots (respects "another target" /
                // DistinctFromSlot constraints on triggers like Blue Dragon & Phantom Blade).
                let mut slot_targets: Vec<Vec<TargetRef>> = Vec::with_capacity(slots.len());
                let mut target_division = Vec::new();
                let mut used_across_slots: BTreeSet<TargetRef> = BTreeSet::new();
                for slot in slots {
                    let count = if let Some(total) = slot.division_total {
                        if slot.minimum == 0 && total > 0 && !slot.targets.is_empty() {
                            1
                        } else {
                            slot.minimum.min(usize::from(total))
                        }
                    } else {
                        slot.minimum
                            .max(1)
                            .min(slot.maximum)
                            .min(slot.targets.len())
                    };
                    let mut chosen: Vec<TargetRef> = Vec::new();
                    for &cand in &slot.targets {
                        if chosen.len() >= count {
                            break;
                        }
                        if used_across_slots.insert(cand) {
                            chosen.push(cand);
                        }
                    }
                    if chosen.len() < slot.minimum {
                        for &cand in &slot.targets {
                            if chosen.len() >= slot.minimum {
                                break;
                            }
                            if !chosen.contains(&cand) {
                                chosen.push(cand);
                            }
                        }
                    }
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
                // Attempt 2: minimum-count distinct fallback (covers optional second slots when
                // only one distinct target is legal).
                let mut min_slots: Vec<Vec<TargetRef>> = Vec::with_capacity(slots.len());
                let mut min_div = Vec::new();
                let mut used_min: BTreeSet<TargetRef> = BTreeSet::new();
                for slot in slots {
                    let count = slot.minimum.min(slot.targets.len());
                    let mut chosen = Vec::new();
                    for &cand in &slot.targets {
                        if chosen.len() >= count {
                            break;
                        }
                        if used_min.insert(cand) {
                            chosen.push(cand);
                        }
                    }
                    if let Some(total) = slot.division_total
                        && !chosen.is_empty()
                    {
                        let k = u16::try_from(chosen.len()).unwrap_or(1);
                        if total >= k {
                            min_div.push(total - (k - 1));
                            min_div.extend(std::iter::repeat_n(1, chosen.len() - 1));
                        }
                    }
                    min_slots.push(chosen);
                }
                out.push(DecisionReply::TriggerSlotTargets {
                    slot_targets: min_slots,
                    target_division: min_div,
                });
            } else if let Some((min, max)) = tgt
                .permanent_target_bounds()
                .or_else(|| tgt.ordered_any_target_bounds())
            {
                let dom = tgt.domain();
                // For 2-target triggers that require distinct controllers (e.g. Vedalken Plotter:
                // "exchange control of target land you control and target land an opponent controls"),
                // try pairing a first-half target with a last-half target first.
                if min <= 2 && max >= 2 && dom.len() >= 2 {
                    let first = dom[0];
                    let last = dom[dom.len() - 1];
                    if first != last {
                        out.push(DecisionReply::TriggerPermanentTargets(vec![first, last]));
                        out.push(DecisionReply::TriggerPermanentTargets(vec![last, first]));
                    }
                }
                let mut cands = dom.to_vec();
                cands.truncate(max.min(cands.len()).max(min.min(cands.len())));
                out.push(DecisionReply::TriggerPermanentTargets(cands));
                let mut min_cands = dom.to_vec();
                min_cands.truncate(min.min(min_cands.len()));
                out.push(DecisionReply::TriggerPermanentTargets(min_cands));
            } else if let Some(&pick) = tgt.domain().first() {
                for &t in tgt.domain().iter().take(6) {
                    out.push(DecisionReply::TriggerTarget(t));
                }
                let _ = pick;
            }
        }
        RuleFrame::Opening(opening) => match opening {
            OpeningDecision::Declare { .. } => {
                out.push(DecisionReply::Mulligan(MulliganChoice::Keep))
            }
            OpeningDecision::Bottom { hand, count, .. } => {
                out.push(DecisionReply::Bottom(
                    hand.iter().copied().take(*count).collect(),
                ));
            }
            OpeningDecision::Companion { .. }
            | OpeningDecision::PregameBattlefield { .. }
            | OpeningDecision::PregameExile { .. } => {
                out.push(DecisionReply::OpeningBattlefield(Vec::new()));
            }
        },
        RuleFrame::CopyTargets(_) => {
            // Try retargeting to a fresh legal target first (required by redirect spells like
            // Bolt Bend / Deflecting Swat / Redirect), then fall back to Retain.
            out.push(DecisionReply::CopyTargets(CopyTargetChoice::Change(
                TargetRef::Player(BOB),
            )));
            out.push(DecisionReply::CopyTargets(CopyTargetChoice::Change(
                TargetRef::Player(ALICE),
            )));
            for obj in game.execution().window().cards().iter() {
                if obj.zone() == ObjectZone::Battlefield {
                    out.push(DecisionReply::CopyTargets(CopyTargetChoice::Change(
                        TargetRef::Object(obj.id()),
                    )));
                    if out.len() >= 10 {
                        break;
                    }
                }
            }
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
                if lo != hi {
                    out.push(DecisionReply::PromptChoice(PromptChoiceReply::Objects(
                        candidates.iter().copied().take(lo).collect(),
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
                if step_idx >= 4
                    && take == 1
                    && let Some(stop_idx) = labels.iter().position(|l| {
                        let low = l.to_ascii_lowercase();
                        low.contains("stop")
                            || low == "no"
                            || low.starts_with("no ")
                            || low.starts_with("no —")
                            || low.contains("decline")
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
                if step_idx >= 4 {
                    out.push(DecisionReply::PromptChoice(PromptChoiceReply::Number(
                        min.clone(),
                    )));
                    out.push(DecisionReply::PromptChoice(PromptChoiceReply::Number(
                        RulesInteger::from(i64::try_from(pick).unwrap_or(1)),
                    )));
                } else {
                    out.push(DecisionReply::PromptChoice(PromptChoiceReply::Number(
                        RulesInteger::from(i64::try_from(pick).unwrap_or(1)),
                    )));
                    out.push(DecisionReply::PromptChoice(PromptChoiceReply::Number(
                        min.clone(),
                    )));
                }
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
            CombatDecision::Attackers(_) => out.push(DecisionReply::DeclareAttackers(Vec::new())),
            CombatDecision::Blockers(_) => out.push(DecisionReply::DeclareBlockers(Vec::new())),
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
        RuleFrame::CreatureType(_) => {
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

/// Capture a deterministic state fingerprint excluding the resolving spell's own stack->graveyard
/// movement so Invariant 3 can prove whether a non-vanilla spell/ability actually did anything.
fn state_fingerprint(game: &GameState, ignore_card: Option<CardId>) -> Result<u64, String> {
    let eval = game
        .execution()
        .evaluated_characteristics()
        .map_err(|e| format!("evaluated_characteristics failed: {e:?}"))?;
    let mut buf = String::with_capacity(2048);
    for seat in [ALICE, BOB] {
        let life = game
            .execution()
            .life_total(seat)
            .cloned()
            .unwrap_or_else(|| 0.into());
        let poison = game.execution().poison_counters(seat);
        let emblems = game
            .execution()
            .emblems()
            .filter(|e| e.controller == seat)
            .count();
        buf.push_str(&format!("P{}:{:?}:{:?}:{}:", seat.0, life, poison, emblems));
        for mt in [
            ManaType::White,
            ManaType::Blue,
            ManaType::Black,
            ManaType::Red,
            ManaType::Green,
            ManaType::Colourless,
        ] {
            let amt = game.execution().mana(seat, mt);
            buf.push_str(&format!("{amt:?},"));
        }
        buf.push(';');
    }
    buf.push_str(&format!(
        "CE:{};TR:{};PS:{};WT:{};AUX:{:?};TURN:{:?};COMBAT:{:?};",
        game.execution().continuous_effects().count(),
        game.execution().temporary_rules_count(),
        game.execution().prevention_shields().count(),
        game.execution().waiting_triggers().count(),
        game.execution().auxiliary_effect_counts(),
        game.turn(),
        game.execution().combat(),
    ));
    let mut objs: Vec<_> = game.execution().window().cards().iter().collect();
    objs.sort_by_key(|o| o.id());
    for obj in objs {
        if ignore_card.is_some() && obj.card_id() == ignore_card {
            continue;
        }
        let oid = obj.id();
        let zone = obj.zone();
        let tapped = obj.tapped();
        let dmg = game.execution().battlefield_marked_damage(oid);
        let counters = game.execution().permanent_total_counters(oid);
        let ev = eval.get(oid);
        let pt = ev
            .and_then(|v| v.power_toughness.as_ref())
            .map(|p| format!("{:?}/{:?}", p.derived.power, p.derived.toughness))
            .unwrap_or_default();
        let att = ev.and_then(|v| v.attached_to);
        let kws = ev.map(|v| v.keywords.len()).unwrap_or(0);
        let types = ev.map(|v| v.current_types.len()).unwrap_or(0);
        let ctrl = ev.and_then(|v| v.controller).map(|s| s.0);
        let goaded = game.execution().is_goaded(oid);
        buf.push_str(&format!(
            "O{:?}:{:?}:{:?}:{:?}:{:?}:{}:{:?}:{}:{}:{:?}:{}|",
            oid, zone, tapped, dmg, counters, pt, att, kws, types, ctrl, goaded
        ));
    }
    // Also capture library order (Scry/Surveil/Brainstorm/Ponder) and remaining stack entries'
    // targets (Bolt Bend / Deflecting Swat / Redirect changing a spell's target on the stack).
    for seat in [ALICE, BOB] {
        let lib = game.execution().window().cards().library(seat);
        buf.push_str(&format!("L{}:{:?};", seat.0, lib));
    }
    for entry in game.execution().window().entries() {
        let is_ignored = ignore_card.is_some()
            && matches!(entry.kind(), StackKind::CardSpell(oid)
                if game.execution().window().cards().get(*oid).and_then(|o| o.card_id()) == ignore_card);
        if !is_ignored {
            buf.push_str(&format!("S{:?}:{:?};", entry.id(), entry.targets()));
        }
    }
    Ok(fnv1a64_bytes(buf.as_bytes()))
}

/// Invariant 4: Physical object conservation, zone-index integrity & CR 704 SBA sanity check.
fn verify_object_conservation_and_sba(
    game: &GameState,
    expected_cards: &BTreeSet<CardId>,
) -> Result<(), String> {
    let eval = game
        .execution()
        .evaluated_characteristics()
        .map_err(|e| format!("SBA eval failed: {e:?}"))?;
    let cards = game.execution().window().cards();
    let mut by_id = BTreeMap::new();
    let mut seen_cards = BTreeSet::new();
    for obj in cards.physical_objects() {
        if by_id.insert(obj.id(), obj).is_some() {
            return Err(format!("duplicate ObjectId {:?} in GameObjects", obj.id()));
        }
        if let Some(cid) = obj.card_id()
            && !seen_cards.insert(cid)
        {
            return Err(format!(
                "duplicate physical CardId {:?} in GameObjects",
                cid
            ));
        }
    }
    let max_seeded_id = expected_cards.iter().map(|c| c.0).max().unwrap_or(0);
    let unexpected_extra: Vec<_> = seen_cards
        .difference(expected_cards)
        .filter(|cid| cid.0 <= max_seeded_id)
        .collect();
    if game.conclusion().is_none() {
        let missing: Vec<_> = expected_cards.difference(&seen_cards).collect();
        if !missing.is_empty() || !unexpected_extra.is_empty() {
            return Err(format!(
                "physical card conservation violated: missing={missing:?} extra={unexpected_extra:?}"
            ));
        }
    } else if !unexpected_extra.is_empty() {
        return Err(format!(
            "unexpected physical CardIds appeared after game conclusion: {unexpected_extra:?}"
        ));
    }
    for seat in [ALICE, BOB] {
        let lib_index = cards.library(seat);
        let mut lib_seen = BTreeSet::new();
        for &oid in lib_index {
            if !lib_seen.insert(oid) {
                return Err(format!(
                    "duplicate ObjectId {:?} in library({:?})",
                    oid, seat
                ));
            }
            let Some(obj) = by_id.get(&oid) else {
                return Err(format!(
                    "library({:?}) references unknown ObjectId {:?}",
                    seat, oid
                ));
            };
            if obj.zone() != ObjectZone::Library(seat) {
                return Err(format!(
                    "library({:?}) contains {:?} whose zone is {:?}",
                    seat,
                    oid,
                    obj.zone()
                ));
            }
        }
        let physical_lib_count = by_id
            .values()
            .filter(|o| o.zone() == ObjectZone::Library(seat))
            .count();
        if physical_lib_count != lib_index.len() {
            return Err(format!(
                "library({:?}) index length {} != physical count {}",
                seat,
                lib_index.len(),
                physical_lib_count
            ));
        }

        let gy_index = cards.graveyard(seat);
        let mut gy_seen = BTreeSet::new();
        for &oid in gy_index {
            if !gy_seen.insert(oid) {
                return Err(format!(
                    "duplicate ObjectId {:?} in graveyard({:?})",
                    oid, seat
                ));
            }
            let Some(obj) = by_id.get(&oid) else {
                return Err(format!(
                    "graveyard({:?}) references unknown ObjectId {:?}",
                    seat, oid
                ));
            };
            if obj.zone() != ObjectZone::Graveyard(seat) {
                return Err(format!(
                    "graveyard({:?}) contains {:?} whose zone is {:?}",
                    seat,
                    oid,
                    obj.zone()
                ));
            }
        }
        let physical_gy_count = by_id
            .values()
            .filter(|o| o.zone() == ObjectZone::Graveyard(seat))
            .count();
        if physical_gy_count != gy_index.len() {
            return Err(format!(
                "graveyard({:?}) index length {} != physical count {}",
                seat,
                gy_index.len(),
                physical_gy_count
            ));
        }
    }
    let mut stack_card_oids = BTreeSet::new();
    for entry in game.execution().window().entries() {
        if let StackKind::CardSpell(oid) = entry.kind() {
            if !stack_card_oids.insert(*oid) {
                return Err(format!(
                    "duplicate stack entry reference to CardSpell ObjectId {:?}",
                    oid
                ));
            }
            let Some(obj) = by_id.get(oid) else {
                return Err(format!(
                    "stack entry {:?} references unknown ObjectId {:?}",
                    entry.id(),
                    oid
                ));
            };
            if obj.zone() != ObjectZone::Stack {
                return Err(format!(
                    "stack entry {:?} references {:?} in zone {:?} instead of Stack",
                    entry.id(),
                    oid,
                    obj.zone()
                ));
            }
        }
    }
    let physical_stack_oids: BTreeSet<ObjectId> = by_id
        .values()
        .filter(|o| o.zone() == ObjectZone::Stack)
        .map(|o| o.id())
        .collect();
    if physical_stack_oids != stack_card_oids {
        let orphaned: Vec<_> = physical_stack_oids.difference(&stack_card_oids).collect();
        return Err(format!(
            "stack zone mismatch: orphaned physical stack objects={orphaned:?}"
        ));
    }
    if game.pending_decision().is_none() {
        for (oid, view) in &eval.objects {
            if view.zone != ObjectZone::Battlefield {
                continue;
            }
            if view.is_creature()
                && let Some(pt) = &view.power_toughness
            {
                if !pt.derived.toughness.is_positive() {
                    return Err(format!(
                        "CR 704.5f violation: creature {:?} survived SBA with toughness {:?}",
                        oid, pt.derived.toughness
                    ));
                }
                let dmg = game
                    .execution()
                    .battlefield_marked_damage(*oid)
                    .unwrap_or_else(|| 0.into());
                if dmg >= pt.derived.toughness && !view.has_keyword(KeywordAbility::Indestructible)
                {
                    return Err(format!(
                        "CR 704.5g violation: creature {:?} survived SBA with lethal damage {:?} >= {:?}",
                        oid, dmg, pt.derived.toughness
                    ));
                }
            }
            let mut cur = *oid;
            let mut visited = BTreeSet::new();
            visited.insert(cur);
            while let Some(TargetRef::Object(host)) = eval.get(cur).and_then(|v| v.attached_to) {
                if !visited.insert(host) {
                    return Err(format!("attachment cycle detected involving {:?}", oid));
                }
                cur = host;
            }
        }
    }
    Ok(())
}

/// Resolve decisions and stack entries strictly until the probe's own stack entry (and anything
/// placed above it) has settled, stopping BEFORE resolving any pre-existing stack entries below it
/// (e.g. Bob's underlying Divination in `StackResponseBoard`), and requiring stable priority.
fn resolve_until_settled(
    game: &mut GameState,
    vocab: &CreatureTypeVocabulary,
    stop_at_stack_prefix: Option<&[StackEntryId]>,
) -> Result<(), (FailureCategory, String)> {
    let mut decisions = 0usize;
    let mut passes = 0usize;
    while game.conclusion().is_none() {
        if let Some(dec) = game.pending_decision().cloned() {
            if decisions >= MAX_DECISIONS {
                return Err((
                    FailureCategory::DecisionDeadlock,
                    format!(
                        "exceeded MAX_DECISIONS={MAX_DECISIONS} on {:?}",
                        std::mem::discriminant(dec.frame())
                    ),
                ));
            }
            decisions += 1;
            let replies = candidate_replies(game, dec.frame(), vocab, decisions);
            let mut advanced = false;
            let mut last_err = String::from("no candidate replies for frame");
            for reply in replies {
                match game.advance(GameInput {
                    basis: game.basis().clone(),
                    actor: dec.chooser(),
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: reply,
                    },
                }) {
                    Ok(cand) => {
                        *game = cand.into_state();
                        advanced = true;
                        break;
                    }
                    Err(e) => {
                        last_err = format!("{e:?}");
                    }
                }
            }
            if !advanced {
                return Err((
                    FailureCategory::DecisionDeadlock,
                    format!(
                        "could not satisfy decision {:?}: {last_err}",
                        std::mem::discriminant(dec.frame())
                    ),
                ));
            }
            continue;
        }
        let entries: Vec<StackEntryId> = game
            .execution()
            .window()
            .entries()
            .iter()
            .map(|e| e.id())
            .collect();
        let priority_ready = matches!(
            game.execution().window().phase(),
            WindowPhase::Priority(PriorityPhase::Ready { .. })
        );
        let stack_settled = match stop_at_stack_prefix {
            Some(prefix) => entries.is_empty() || entries.as_slice() == prefix,
            None => entries.is_empty(),
        };
        if stack_settled && priority_ready {
            break;
        }
        if passes >= MAX_PRIORITY_PASSES {
            return Err((
                FailureCategory::DecisionDeadlock,
                format!(
                    "exceeded MAX_PRIORITY_PASSES={MAX_PRIORITY_PASSES} (entries={}, phase={:?})",
                    entries.len(),
                    game.execution().window().phase()
                ),
            ));
        }
        passes += 1;
        let actor = current_priority_actor(game).unwrap_or(ALICE);
        match game.advance(GameInput {
            basis: game.basis().clone(),
            actor,
            command: GameCommand::Pass,
        }) {
            Ok(cand) => *game = cand.into_state(),
            Err(e) => {
                return Err((
                    FailureCategory::DecisionDeadlock,
                    format!("priority pass failed during resolution: {e:?}"),
                ));
            }
        }
    }
    Ok(())
}

fn build_single_slot_candidates(game: &GameState, kind: &SingleTargetKind) -> Vec<TargetRef> {
    let mut targets = Vec::new();
    let eval = match game.execution().evaluated_characteristics() {
        Ok(e) => e,
        Err(_) => return targets,
    };
    match kind {
        SingleTargetKind::Spell { .. }
        | SingleTargetKind::StackEntry(_)
        | SingleTargetKind::Object {
            zone: TargetZone::Stack,
            ..
        } => {
            for entry in game.execution().window().entries() {
                targets.push(TargetRef::Stack(entry.id()));
            }
        }
        SingleTargetKind::Player { opponents_only } => {
            targets.push(TargetRef::Player(BOB));
            if !*opponents_only {
                targets.push(TargetRef::Player(ALICE));
            }
        }
        SingleTargetKind::PlayerFiltered(_) => {
            targets.push(TargetRef::Player(BOB));
            targets.push(TargetRef::Player(ALICE));
        }
        SingleTargetKind::AnyTarget(_) | SingleTargetKind::PermanentOrPlayer { .. } => {
            targets.push(TargetRef::Player(BOB));
            targets.push(TargetRef::Player(ALICE));
            for obj in game.execution().window().cards().iter() {
                if obj.zone() == ObjectZone::Battlefield
                    && eval
                        .get(obj.id())
                        .is_some_and(|v| v.is_creature() || v.has_type(CardType::Planeswalker))
                {
                    targets.push(TargetRef::Object(obj.id()));
                }
            }
        }
        SingleTargetKind::Object { zone, filter } => {
            let empty_excl = BTreeSet::new();
            let mut matched = Vec::new();
            let mut fallback = Vec::new();
            for obj in game.execution().window().cards().iter() {
                let zone_ok = match zone {
                    TargetZone::Exile { .. } => obj.zone() == ObjectZone::Exile,
                    TargetZone::OwnGraveyard => obj.zone() == ObjectZone::Graveyard(ALICE),
                    TargetZone::AnyGraveyard { opponents_only, .. } => {
                        if *opponents_only {
                            obj.zone() == ObjectZone::Graveyard(BOB)
                        } else {
                            matches!(obj.zone(), ObjectZone::Graveyard(_))
                        }
                    }
                    TargetZone::Hand { own_only } => {
                        if *own_only {
                            obj.zone() == ObjectZone::Hand(ALICE)
                        } else {
                            matches!(obj.zone(), ObjectZone::Hand(_))
                        }
                    }
                    TargetZone::Battlefield => obj.zone() == ObjectZone::Battlefield,
                    _ => matches!(
                        obj.zone(),
                        ObjectZone::Battlefield | ObjectZone::Graveyard(_) | ObjectZone::Exile
                    ),
                };
                if !zone_ok {
                    continue;
                }
                let static_ok = eval.get(obj.id()).is_some_and(|view| {
                    filter.matches_static_characteristics(view, &empty_excl, || {
                        game.execution().permanent_mana_value(obj.id())
                    })
                });
                if static_ok {
                    matched.push(TargetRef::Object(obj.id()));
                } else {
                    fallback.push(TargetRef::Object(obj.id()));
                }
            }
            if matched.is_empty() {
                targets.extend(fallback);
            } else {
                targets.extend(matched);
            }
        }
        SingleTargetKind::SpellOrPermanent { .. } => {
            for entry in game.execution().window().entries() {
                targets.push(TargetRef::Stack(entry.id()));
            }
            for obj in game.execution().window().cards().iter() {
                if obj.zone() == ObjectZone::Battlefield {
                    targets.push(TargetRef::Object(obj.id()));
                }
            }
        }
    }
    targets
}

fn build_legal_targets(game: &GameState, body: &ExecutableBody) -> Vec<TargetRef> {
    let mut targets = Vec::new();
    let eval = match game.execution().evaluated_characteristics() {
        Ok(e) => e,
        Err(_) => return targets,
    };
    if body_targets_stack(&body.target) {
        for entry in game.execution().window().entries() {
            targets.push(TargetRef::Stack(entry.id()));
        }
        return targets;
    }
    match &body.target {
        BodyTarget::None => {}
        BodyTarget::AnyTarget(_) | BodyTarget::Player { .. } => {
            targets.push(TargetRef::Player(BOB));
            targets.push(TargetRef::Player(ALICE));
            for obj in game.execution().window().cards().iter() {
                if obj.zone() == ObjectZone::Battlefield
                    && eval
                        .get(obj.id())
                        .is_some_and(|v| v.is_creature() || v.has_type(CardType::Planeswalker))
                {
                    targets.push(TargetRef::Object(obj.id()));
                }
            }
        }
        BodyTarget::Object { zone, filter } => {
            let empty_excl = BTreeSet::new();
            let mut matched = Vec::new();
            let mut fallback = Vec::new();
            for obj in game.execution().window().cards().iter() {
                let zone_ok = match zone {
                    TargetZone::Exile { .. } => obj.zone() == ObjectZone::Exile,
                    TargetZone::OwnGraveyard => obj.zone() == ObjectZone::Graveyard(ALICE),
                    TargetZone::AnyGraveyard { opponents_only, .. } => {
                        if *opponents_only {
                            obj.zone() == ObjectZone::Graveyard(BOB)
                        } else {
                            matches!(obj.zone(), ObjectZone::Graveyard(_))
                        }
                    }
                    TargetZone::Hand { own_only } => {
                        if *own_only {
                            obj.zone() == ObjectZone::Hand(ALICE)
                        } else {
                            matches!(obj.zone(), ObjectZone::Hand(_))
                        }
                    }
                    TargetZone::Battlefield => obj.zone() == ObjectZone::Battlefield,
                    _ => matches!(
                        obj.zone(),
                        ObjectZone::Battlefield | ObjectZone::Graveyard(_) | ObjectZone::Exile
                    ),
                };
                if !zone_ok {
                    continue;
                }
                let static_ok = eval.get(obj.id()).is_some_and(|view| {
                    filter.matches_static_characteristics(view, &empty_excl, || {
                        game.execution().permanent_mana_value(obj.id())
                    })
                });
                if static_ok {
                    matched.push(TargetRef::Object(obj.id()));
                } else {
                    fallback.push(TargetRef::Object(obj.id()));
                }
            }
            if matched.is_empty() {
                targets.extend(fallback);
            } else {
                targets.extend(matched);
            }
        }
        _ => {
            targets.push(TargetRef::Player(BOB));
            targets.push(TargetRef::Player(ALICE));
            for obj in game.execution().window().cards().iter() {
                if matches!(
                    obj.zone(),
                    ObjectZone::Exile | ObjectZone::Graveyard(_) | ObjectZone::Battlefield
                ) {
                    targets.push(TargetRef::Object(obj.id()));
                }
            }
        }
    }
    targets
}

fn match_alice_zone_objects(
    game: &GameState,
    zone: ObjectZone,
    filter: Option<&ObjectFilter>,
    exclude: &BTreeSet<ObjectId>,
) -> Vec<ObjectId> {
    let eval = match game.execution().evaluated_characteristics() {
        Ok(e) => e,
        Err(_) => return Vec::new(),
    };
    let empty_excl = BTreeSet::new();
    let mut matched = Vec::new();
    let mut fallback = Vec::new();
    for obj in game.execution().window().cards().iter() {
        if obj.zone() != zone || exclude.contains(&obj.id()) {
            continue;
        }
        if zone == ObjectZone::Battlefield
            && eval.get(obj.id()).and_then(|v| v.controller) != Some(ALICE)
        {
            continue;
        }
        let ok = match filter {
            Some(f) => eval.get(obj.id()).is_some_and(|view| {
                f.matches_static_characteristics(view, &empty_excl, || {
                    game.execution().permanent_mana_value(obj.id())
                })
            }),
            None => true,
        };
        if ok {
            matched.push(obj.id());
        } else {
            fallback.push(obj.id());
        }
    }
    if matched.is_empty() {
        fallback
    } else {
        matched
    }
}

fn collect_extra_activation_cost(
    game: &GameState,
    cost: &ExtraActivationCost,
    probe_oid: ObjectId,
    chosen_x: usize,
    used: &mut BTreeSet<ObjectId>,
    out: &mut Vec<CastResource>,
) {
    match cost {
        ExtraActivationCost::SacrificePermanent { filter, count, .. }
        | ExtraActivationCost::TapPermanent { filter, count, .. }
        | ExtraActivationCost::BouncePermanent { filter, count, .. } => {
            let need = count.map_or(chosen_x.max(1), |c| usize::from(c.get()));
            let cands = match_alice_zone_objects(game, ObjectZone::Battlefield, Some(filter), used);
            for oid in cands.into_iter().take(need) {
                used.insert(oid);
                out.push(CastResource::ExtraCost(oid));
            }
        }
        ExtraActivationCost::DiscardCards {
            filter,
            count,
            whole_hand,
            ..
        } => {
            let mut ex = used.clone();
            ex.insert(probe_oid);
            let cands = match_alice_zone_objects(game, ObjectZone::Hand(ALICE), Some(filter), &ex);
            let need = if *whole_hand {
                cands.len()
            } else {
                count.map_or(chosen_x.max(1), |c| usize::from(c.get()))
            };
            for oid in cands.into_iter().take(need) {
                used.insert(oid);
                out.push(CastResource::ExtraCost(oid));
            }
        }
        ExtraActivationCost::ExileObjects {
            zone,
            filter,
            count,
            ..
        } => {
            let need = count.map_or(chosen_x.max(1), |c| usize::from(c.get()));
            let mut ex = used.clone();
            ex.insert(probe_oid);
            let target_zone = match zone {
                CostExileZone::Battlefield => ObjectZone::Battlefield,
                CostExileZone::Hand => ObjectZone::Hand(ALICE),
                CostExileZone::Graveyard
                | CostExileZone::GraveyardTopMatching
                | CostExileZone::BattlefieldOrGraveyard => ObjectZone::Graveyard(ALICE),
                CostExileZone::OutsideTheGame => return,
            };
            let cands = match_alice_zone_objects(game, target_zone, Some(filter), &ex);
            for oid in cands.into_iter().take(need) {
                used.insert(oid);
                out.push(CastResource::ExtraCost(oid));
            }
        }
        ExtraActivationCost::Either(left, right) => {
            let before = out.len();
            collect_extra_activation_cost(game, left, probe_oid, chosen_x, used, out);
            if out.len() == before {
                collect_extra_activation_cost(game, right, probe_oid, chosen_x, used, out);
            }
        }
        _ => {}
    }
}

fn build_extra_cast_resources(
    game: &GameState,
    program: &Program,
    probe_oid: ObjectId,
    chosen_x: usize,
) -> Vec<CastResource> {
    let mut out = Vec::new();
    let mut used = BTreeSet::new();
    used.insert(probe_oid);

    if program.sacrifice_creature_cast_cost {
        let mut cands = match_alice_zone_objects(
            game,
            ObjectZone::Battlefield,
            program.sacrifice_cast_cost_filter.as_ref(),
            &used,
        );
        if program.sacrifice_cast_cost_filter.is_none() {
            // Default filter is Creature (Alice's Bear).
            if let Ok(eval) = game.execution().evaluated_characteristics() {
                cands.retain(|id| eval.get(*id).is_some_and(|v| v.is_creature()));
            }
        }
        if let Some(oid) = cands.into_iter().next() {
            used.insert(oid);
            out.push(CastResource::SacrificeForSpell(oid));
        }
    }
    if program.discard_cast_cost {
        let cands = match_alice_zone_objects(
            game,
            ObjectZone::Hand(ALICE),
            program.discard_cast_cost_filter.as_ref(),
            &used,
        );
        if let Some(oid) = cands.into_iter().next() {
            used.insert(oid);
            out.push(CastResource::DiscardForSpell(oid));
        }
    }
    if program.graveyard_creature_exile_cost > 0 {
        let need = usize::from(program.graveyard_creature_exile_cost);
        let cands = match_alice_zone_objects(game, ObjectZone::Graveyard(ALICE), None, &used);
        for oid in cands.into_iter().take(need) {
            used.insert(oid);
            out.push(CastResource::ExtraCost(oid));
        }
    }
    if program.graveyard_exile_x_cost {
        let need = chosen_x.max(1);
        let cands = match_alice_zone_objects(game, ObjectZone::Graveyard(ALICE), None, &used);
        for oid in cands.into_iter().take(need) {
            used.insert(oid);
            out.push(CastResource::ExtraCost(oid));
        }
    }
    for ec in &program.extra_cast_costs {
        collect_extra_activation_cost(game, ec, probe_oid, chosen_x, &mut used, &mut out);
    }
    out
}

fn try_cast_or_play(
    game: &mut GameState,
    program: &Program,
    probe_oid: ObjectId,
    sandbox: SandboxKind,
) -> Result<bool, String> {
    if program.has_type(CardType::Land) {
        let cand = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: ALICE,
                command: GameCommand::PlayLand { land: probe_oid },
            })
            .map_err(|e| format!("PlayLand rejected: {e:?}"))?;
        *game = cand.into_state();
        return Ok(false);
    }

    let split_half = if let Some(split) = program.split.as_deref() {
        if split.aftermath && sandbox == SandboxKind::GraveyardZoneBoard {
            Some(SplitHalf::Right)
        } else {
            Some(SplitHalf::Left)
        }
    } else {
        None
    };
    let active_prog: &Program = match (program.split.as_deref(), split_half) {
        (Some(split), Some(SplitHalf::Left)) => &split.left,
        (Some(split), Some(SplitHalf::Right)) => &split.right,
        _ => program,
    };

    let x_count = usize::from(active_prog.x_mana_symbols);
    let chosen_x = if x_count > 0 {
        Some(RulesInteger::from(2))
    } else {
        None
    };
    let cost = if sandbox == SandboxKind::GraveyardZoneBoard
        && let Some(fb) = active_prog.flashback.as_ref()
    {
        fb.clone()
    } else {
        let mut c = active_prog
            .printed_mana_cost()
            .cloned()
            .unwrap_or_else(ManaCost::free);
        if x_count > 0 {
            c.generic = c.generic.plus(&RulesInteger::from((x_count as i64) * 2));
        }
        c
    };
    let payment = build_mana_payment(game, ALICE, &cost);
    let extra_objects = build_extra_cast_resources(
        game,
        active_prog,
        probe_oid,
        chosen_x.as_ref().and_then(|x| x.to_usize()).unwrap_or(2),
    );
    let base_payment = CastingPayment {
        mana: payment.clone(),
        chosen_x: chosen_x.clone(),
        split_half,
        objects: extra_objects,
        ..Default::default()
    };

    let mut candidate_cmds: Vec<GameCommand> = Vec::new();
    if let ProgramKind::Spell(spell) = &active_prog.kind {
        let consumed_cost_oids: BTreeSet<ObjectId> = base_payment
            .objects
            .iter()
            .copied()
            .map(CastResource::object)
            .collect();
        let mut targets = build_legal_targets(game, &spell.body);
        if !consumed_cost_oids.is_empty() {
            let filtered: Vec<TargetRef> = targets
                .iter()
                .copied()
                .filter(
                    |t| !matches!(t, TargetRef::Object(oid) if consumed_cost_oids.contains(oid)),
                )
                .collect();
            if !filtered.is_empty() {
                targets = filtered;
            }
        }
        let div_total: Option<u16> = spell.body.target_division_total().or_else(|| {
            spell.body.target_division_expr().map(|_| {
                chosen_x
                    .as_ref()
                    .and_then(|x| x.to_usize())
                    .and_then(|n| u16::try_from(n).ok())
                    .unwrap_or(2)
            })
        });
        let fixed_clauses: Vec<&ExecutableBody> = spell
            .body
            .instructions
            .iter()
            .filter_map(|ins| match ins {
                Instruction::FixedTargetClause(b) => Some(b.as_ref()),
                _ => None,
            })
            .collect();
        if !fixed_clauses.is_empty() {
            let mut fixed_picked = Vec::with_capacity(fixed_clauses.len());
            let mut used_fixed = BTreeSet::new();
            for clause in &fixed_clauses {
                let cands = build_legal_targets(game, clause);
                if let Some(&t) = cands
                    .iter()
                    .find(|c| used_fixed.insert(**c))
                    .or_else(|| cands.first())
                {
                    fixed_picked.push(t);
                }
            }
            if fixed_picked.len() == fixed_clauses.len() {
                let mut fp = base_payment.clone();
                fp.fixed_targets = fixed_picked;
                candidate_cmds.push(GameCommand::CastWithResources {
                    spell: probe_oid,
                    target: None,
                    payment: fp,
                });
            }
        }
        if let Some(modal) = &spell.modes {
            let needed = usize::from(modal.minimum).max(1);
            let total_modes = 1 + modal.additional.len();
            // Try untargeted modes first, then targeted modes with single `target` (never spurious `targets`).
            let mut mode_choices = Vec::new();
            for m_idx in 0..total_modes {
                if mode_choices.len() >= needed {
                    break;
                }
                let body = if m_idx == 0 {
                    &spell.body
                } else {
                    &modal.additional[m_idx - 1]
                };
                let t = build_legal_targets(game, body).into_iter().next();
                mode_choices.push(CastMode {
                    mode: u8::try_from(m_idx).unwrap_or(0),
                    target: t,
                    targets: Vec::new(),
                });
            }
            let mut modal_pay = base_payment.clone();
            modal_pay.modes = mode_choices;
            candidate_cmds.push(GameCommand::CastWithResources {
                spell: probe_oid,
                target: None,
                payment: modal_pay,
            });
            // Also try selecting each individual mode (handles "Choose one — Counter blue spell / Destroy blue permanent")
            if needed == 1 {
                for m_idx in 0..total_modes {
                    let body = if m_idx == 0 {
                        &spell.body
                    } else {
                        &modal.additional[m_idx - 1]
                    };
                    let mode_targets = build_legal_targets(game, body);
                    for t in mode_targets.iter().copied().take(4) {
                        let mut mp = base_payment.clone();
                        mp.modes = vec![CastMode {
                            mode: u8::try_from(m_idx).unwrap_or(0),
                            target: Some(t),
                            targets: Vec::new(),
                        }];
                        candidate_cmds.push(GameCommand::CastWithResources {
                            spell: probe_oid,
                            target: None,
                            payment: mp,
                        });
                    }
                    let mut mp = base_payment.clone();
                    mp.modes = vec![CastMode {
                        mode: u8::try_from(m_idx).unwrap_or(0),
                        target: None,
                        targets: Vec::new(),
                    }];
                    candidate_cmds.push(GameCommand::CastWithResources {
                        spell: probe_oid,
                        target: None,
                        payment: mp,
                    });
                }
            }
        }
        if let BodyTarget::MultiTarget(spec) = &spell.body.target
            && !spec.slots.is_empty()
        {
            if spec.slots.len() == 1 {
                let slot = &spec.slots[0];
                let cands = build_single_slot_candidates(game, &slot.kind);
                let min_n = match &slot.min {
                    TargetBound::Fixed(n) => usize::from(*n),
                    TargetBound::ChosenX => 2,
                    _ => 1,
                };
                if min_n <= 1 {
                    for &t in cands.iter().take(16) {
                        let mut mp = base_payment.clone();
                        mp.slot_targets = vec![vec![t]];
                        if spec.division_slot.is_some() || div_total.is_some() {
                            mp.target_division = vec![div_total.unwrap_or(2).max(1)];
                        }
                        candidate_cmds.push(GameCommand::CastWithResources {
                            spell: probe_oid,
                            target: None,
                            payment: mp,
                        });
                    }
                }
                if min_n >= 2 && cands.len() >= min_n {
                    let mut mp = base_payment.clone();
                    mp.slot_targets = vec![cands.iter().copied().take(min_n).collect()];
                    if let Some(total) = div_total
                        && usize::from(total) >= min_n
                    {
                        let mut shares = vec![total - u16::try_from(min_n - 1).unwrap_or(0)];
                        shares.extend(std::iter::repeat_n(1u16, min_n - 1));
                        mp.target_division = shares;
                    }
                    candidate_cmds.push(GameCommand::CastWithResources {
                        spell: probe_oid,
                        target: None,
                        payment: mp,
                    });
                }
            } else {
                // Multi-slot spell (e.g. Fall of the Hammer, Decimate, Once and Future):
                // try selecting the first distinct candidate per slot.
                let mut picked_slots = Vec::with_capacity(spec.slots.len());
                let mut used = BTreeSet::new();
                for slot in &spec.slots {
                    let cands = build_single_slot_candidates(game, &slot.kind);
                    let min_n = match &slot.min {
                        TargetBound::Fixed(n) => usize::from(*n),
                        _ => 1,
                    };
                    let mut chosen = Vec::new();
                    for &c in &cands {
                        if chosen.len() >= min_n.max(1) {
                            break;
                        }
                        if used.insert(c) {
                            chosen.push(c);
                        }
                    }
                    if chosen.len() < min_n {
                        for &c in &cands {
                            if chosen.len() >= min_n {
                                break;
                            }
                            if !chosen.contains(&c) {
                                chosen.push(c);
                            }
                        }
                    }
                    picked_slots.push(chosen);
                }
                let mut mp = base_payment.clone();
                mp.slot_targets = picked_slots;
                if let Some(total) = div_total
                    && total > 0
                {
                    mp.target_division = vec![total];
                }
                candidate_cmds.push(GameCommand::CastWithResources {
                    spell: probe_oid,
                    target: None,
                    payment: mp,
                });
            }
        }
        if let Some(total) = div_total
            && total > 0
        {
            for &t in targets.iter().take(8) {
                let mut dp = base_payment.clone();
                dp.permanent_targets = vec![t];
                dp.target_division = vec![total];
                candidate_cmds.push(GameCommand::CastWithResources {
                    spell: probe_oid,
                    target: None,
                    payment: dp,
                });
            }
            if targets.len() >= 2 && total >= 2 {
                let mut dp = base_payment.clone();
                dp.permanent_targets = vec![targets[0], targets[1]];
                dp.target_division = vec![total - 1, 1];
                candidate_cmds.push(GameCommand::CastWithResources {
                    spell: probe_oid,
                    target: None,
                    payment: dp,
                });
            }
        }
        // Try multi-permanent targets (1, 2, 3) for `permanent_targets`-based spells (including
        // `up to N target ...` like Life from the Loam, Travel Preparations, Switcheroo) BEFORE
        // falling back to 0-target `target: None`.
        if !targets.is_empty() && spell.body.permanent_target_bounds.is_some() {
            let (min_t, max_t) = spell.body.permanent_target_bounds.unwrap_or((1, 1));
            let min_u = usize::from(min_t);
            let max_u = usize::from(max_t);
            let desired = max_u
                .min(targets.len())
                .max(min_u.min(targets.len()))
                .min(3);
            if desired >= 1 {
                let mut pm = base_payment.clone();
                pm.permanent_targets = targets.iter().copied().take(desired).collect();
                candidate_cmds.push(GameCommand::CastWithResources {
                    spell: probe_oid,
                    target: None,
                    payment: pm,
                });
            }
            for &t in targets.iter().take(6) {
                let mut p1 = base_payment.clone();
                p1.permanent_targets = vec![t];
                candidate_cmds.push(GameCommand::CastWithResources {
                    spell: probe_oid,
                    target: None,
                    payment: p1,
                });
            }
        }
        for t in targets.iter().copied() {
            candidate_cmds.push(GameCommand::CastWithResources {
                spell: probe_oid,
                target: Some(t),
                payment: base_payment.clone(),
            });
        }
        if targets.len() >= 2 {
            let mut p2 = base_payment.clone();
            p2.permanent_targets = vec![targets[0], targets[1]];
            candidate_cmds.push(GameCommand::CastWithResources {
                spell: probe_oid,
                target: None,
                payment: p2,
            });
        }
        for &t in targets.iter().take(4) {
            let mut p1 = base_payment.clone();
            p1.permanent_targets = vec![t];
            candidate_cmds.push(GameCommand::CastWithResources {
                spell: probe_oid,
                target: None,
                payment: p1,
            });
        }
        candidate_cmds.push(GameCommand::CastWithResources {
            spell: probe_oid,
            target: None,
            payment: base_payment.clone(),
        });
    } else {
        if let Some(perm) = active_prog.permanent()
            && perm.attachment.is_some()
        {
            for obj in game.execution().window().cards().iter() {
                if matches!(
                    obj.zone(),
                    ObjectZone::Battlefield | ObjectZone::Graveyard(_)
                ) {
                    candidate_cmds.push(GameCommand::CastWithResources {
                        spell: probe_oid,
                        target: Some(TargetRef::Object(obj.id())),
                        payment: base_payment.clone(),
                    });
                }
            }
            candidate_cmds.push(GameCommand::CastWithResources {
                spell: probe_oid,
                target: Some(TargetRef::Player(BOB)),
                payment: base_payment.clone(),
            });
            candidate_cmds.push(GameCommand::CastWithResources {
                spell: probe_oid,
                target: Some(TargetRef::Player(ALICE)),
                payment: base_payment.clone(),
            });
        }
        candidate_cmds.push(GameCommand::CastWithResources {
            spell: probe_oid,
            target: None,
            payment: base_payment.clone(),
        });
    }

    let mut last_err = String::from("no cast commands constructed");
    for cmd in &candidate_cmds {
        match game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: cmd.clone(),
        }) {
            Ok(cand) => {
                *game = cand.into_state();
                return Ok(true);
            }
            Err(e) => {
                let err_str = format!("{e:?}");
                // Handle static cost reductions (Affinity, Undaunted, Delve, etc.) cleanly:
                if err_str.contains("WrongTotal")
                    && let GameCommand::CastWithResources {
                        spell,
                        target,
                        mut payment,
                    } = cmd.clone()
                {
                    let max_gen = cost.generic.to_usize().unwrap_or(0);
                    for reduced_gen in (0..max_gen).rev() {
                        let mut c = cost.clone();
                        c.generic = RulesInteger::from_usize(reduced_gen);
                        payment.mana = build_mana_payment(game, ALICE, &c);
                        if let Ok(cand) = game.advance(GameInput {
                            basis: game.basis().clone(),
                            actor: ALICE,
                            command: GameCommand::CastWithResources {
                                spell,
                                target,
                                payment: payment.clone(),
                            },
                        }) {
                            *game = cand.into_state();
                            return Ok(true);
                        }
                    }
                }
                last_err = err_str;
            }
        }
    }
    Err(last_err)
}

fn execute_probe_once(
    program: &Program,
    oracle_text: &str,
    type_line: &str,
    conjure_catalog: Option<&Arc<BTreeMap<String, Arc<Program>>>>,
) -> Result<(GameState, Option<String>), (FailureCategory, String)> {
    let vocab = probe_vocab();
    let sandbox = select_sandbox(program, oracle_text, type_line);
    let stack_fixture = select_stack_fixture(oracle_text);
    let in_game_only_bf = is_in_game_only_noncastable_permanent(program, type_line);
    let (mut game, expected_cards) = build_sandbox_game(
        program.clone(),
        sandbox,
        stack_fixture,
        in_game_only_bf,
        conjure_catalog,
    )
    .map_err(|e| (FailureCategory::ActionRejected, e))?;
    if in_game_only_bf {
        // InGameOnly non-castable objects (tokens, emblems, planes, schemes, etc.) cannot be
        // cast from hand under CR 111.1/114.1. Seed directly on the battlefield and verify
        // settlement, characteristics evaluation, physical conservation, SBA, and determinism.
        resolve_until_settled(&mut game, &vocab, None)?;
        verify_object_conservation_and_sba(&game, &expected_cards)
            .map_err(|e| (FailureCategory::SbaViolation, e))?;
        let _ = state_fingerprint(&game, None).map_err(|e| (FailureCategory::SbaViolation, e))?;
        return Ok((game, None));
    }
    let probe_oid = find_object_by_card(&game, PROBE_CARD_ID).ok_or_else(|| {
        (
            FailureCategory::ActionRejected,
            "probe object missing".to_owned(),
        )
    })?;
    let initial_zone = game
        .execution()
        .window()
        .cards()
        .physical_objects()
        .find(|o| o.card_id() == Some(PROBE_CARD_ID))
        .map(|o| o.zone())
        .ok_or_else(|| {
            (
                FailureCategory::SbaViolation,
                "probe physical object missing before action".to_owned(),
            )
        })?;
    let preexisting_stack: Vec<StackEntryId> = game
        .execution()
        .window()
        .entries()
        .iter()
        .map(|e| e.id())
        .collect();
    let pre_action_full_fp =
        state_fingerprint(&game, None).map_err(|e| (FailureCategory::SbaViolation, e))?;

    let is_spell = matches!(program.kind, ProgramKind::Spell(_));
    let on_stack = try_cast_or_play(&mut game, program, probe_oid, sandbox).map_err(|e| {
        (
            FailureCategory::ActionRejected,
            format!("cast/play rejected in {sandbox:?}: {e}"),
        )
    })?;

    let pre_resolution_fp = if on_stack {
        Some(
            state_fingerprint(&game, Some(PROBE_CARD_ID))
                .map_err(|e| (FailureCategory::SbaViolation, e))?,
        )
    } else {
        None
    };

    // Resolve strictly until the probe's own resolution (and anything placed above it) completes,
    // WITHOUT resolving pre-existing stack entries underneath (prevents false passes in StackResponseBoard).
    resolve_until_settled(
        &mut game,
        &vocab,
        (!preexisting_stack.is_empty()).then_some(preexisting_stack.as_slice()),
    )?;

    let post_probe_fp = state_fingerprint(&game, Some(PROBE_CARD_ID))
        .map_err(|e| (FailureCategory::SbaViolation, e))?;
    // Record silent-noop classification without returning early so remaining stack drain,
    // physical conservation / SBA checks, and the second determinism replay ALWAYS run!
    let mut silent_noop: Option<String> = if is_spell
        && let Some(pre_fp) = pre_resolution_fp
        && game.conclusion().is_none()
        && post_probe_fp == pre_fp
    {
        Some(format!(
            "spell resolved in {sandbox:?} with zero measurable GameState delta"
        ))
    } else {
        None
    };

    // Drain any remaining pre-existing stack entries so SBA, conservation, and determinism
    // verify the fully settled post-resolution game state.
    if !preexisting_stack.is_empty() {
        resolve_until_settled(&mut game, &vocab, None)?;
    }
    verify_object_conservation_and_sba(&game, &expected_cards)
        .map_err(|e| (FailureCategory::SbaViolation, e))?;

    // For lands and permanents, prove the card left the stack and either transitioned out of
    // its origin zone or caused a post-cast board delta (covering self-bounce ETB creatures
    // like Dust Elemental without accepting a no-op mana spend).
    if !is_spell && game.conclusion().is_none() {
        let post_full_fp =
            state_fingerprint(&game, None).map_err(|e| (FailureCategory::SbaViolation, e))?;
        let post_zone = game
            .execution()
            .window()
            .cards()
            .physical_objects()
            .find(|o| o.card_id() == Some(PROBE_CARD_ID))
            .map(|o| o.zone());
        let valid_transition = if on_stack {
            post_zone != Some(ObjectZone::Stack)
                && (post_zone != Some(initial_zone)
                    || pre_resolution_fp.is_some_and(|pre| post_probe_fp != pre))
        } else {
            post_full_fp != pre_action_full_fp && post_zone != Some(initial_zone)
        };
        if !valid_transition && silent_noop.is_none() {
            silent_noop = Some(format!(
                "permanent/land action in {sandbox:?} produced no valid zone/state transition (zone={post_zone:?})"
            ));
        }
    }

    Ok((game, silent_noop))
}

fn probe_compiled_program(
    key: &str,
    name: &str,
    program: &Program,
    oracle_text: &str,
    type_line: &str,
    conjure_catalog: Option<&Arc<BTreeMap<String, Arc<Program>>>>,
) -> ProbeOutcome {
    let res = catch_unwind(AssertUnwindSafe(
        || -> Result<(), (FailureCategory, String)> {
            let (s1, noop1) = execute_probe_once(program, oracle_text, type_line, conjure_catalog)?;
            let (s2, noop2) = execute_probe_once(program, oracle_text, type_line, conjure_catalog)?;
            if s1 != s2 {
                return Err((
                    FailureCategory::Nondeterministic,
                    "full GameState diverged across identical seeded replays".to_owned(),
                ));
            }
            if let Some(msg) = noop1.or(noop2) {
                return Err((FailureCategory::SilentNoopResolution, msg));
            }
            Ok(())
        },
    ));
    let failure = match res {
        Ok(Ok(())) => None,
        Ok(Err(f)) => Some(f),
        Err(payload) => {
            let msg = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "non-string panic payload".to_owned());
            Some((FailureCategory::Panic, msg))
        }
    };
    ProbeOutcome {
        key: key.to_owned(),
        name: name.to_owned(),
        failure,
    }
}

fn normalize_signature(msg: &str) -> String {
    let trimmed = msg.trim();
    if trimmed.len() > 96 {
        let mut end = 96;
        while !trimmed.is_char_boundary(end) {
            end -= 1;
        }
        format!("{}...", &trimmed[..end])
    } else {
        trimmed.to_owned()
    }
}

fn load_offline_catalog_entries() -> Vec<ProbeCardEntry> {
    let faces_path = repo_root()
        .join("tests")
        .join("domains")
        .join("rules-engine")
        .join("benchmarks")
        .join("benchmark-oracle-faces.json");
    let raw = std::fs::read_to_string(&faces_path).expect("read benchmark-oracle-faces.json");
    let map: BTreeMap<String, Value> =
        serde_json::from_str(&raw).expect("parse benchmark-oracle-faces.json");
    let mut entries = Vec::with_capacity(map.len());
    for (oracle_id, val) in map {
        let input: CustomCardCompileInput = serde_json::from_value(val).unwrap_or_else(|e| {
            panic!("benchmark-oracle-faces.json entry '{oracle_id}' failed to deserialize: {e}")
        });
        let front = input.faces.first().unwrap_or_else(|| {
            panic!("benchmark-oracle-faces.json entry '{oracle_id}' has empty faces array")
        });
        if front.type_line.starts_with("Token ") || front.type_line.starts_with("Legendary Token ")
        {
            continue;
        }
        entries.push(ProbeCardEntry {
            key: oracle_id,
            name: front.name.clone(),
            oracle_text: front.oracle_text.clone(),
            type_line: front.type_line.clone(),
            source: ProbeCardSource::CustomInput(input),
        });
    }
    entries.sort_by(|a, b| a.key.cmp(&b.key));
    entries
}

#[derive(Deserialize)]
struct ScryfallHeader {
    #[serde(default)]
    id: String,
    #[serde(default)]
    oracle_id: Option<String>,
    #[serde(default)]
    name: String,
    #[serde(default)]
    layout: String,
    #[serde(default)]
    type_line: Option<String>,
    #[serde(default)]
    set: Option<String>,
    #[serde(default)]
    set_name: Option<String>,
    #[serde(default)]
    set_type: Option<String>,
    #[serde(default)]
    digital: Option<bool>,
    #[serde(default)]
    games: Option<Vec<String>>,
    #[serde(default)]
    legalities: BTreeMap<String, String>,
    #[serde(default)]
    card_faces: Option<Vec<Value>>,
}

fn load_scryfall_jsonl_catalog(path: &Path) -> Vec<ProbeCardEntry> {
    let policy = CataloguePolicy::canonical();
    let file = File::open(path).unwrap_or_else(|e| panic!("open {}: {e}", path.display()));
    let reader: Box<dyn BufRead> = if path.extension().and_then(|s| s.to_str()) == Some("gz") {
        Box::new(BufReader::new(MultiGzDecoder::new(file)))
    } else {
        Box::new(BufReader::new(file))
    };
    let mut dedup_lines: BTreeMap<String, ((bool, bool, String), String)> = BTreeMap::new();
    for (line_no, line_res) in reader.lines().enumerate() {
        let line = line_res.unwrap_or_else(|e| {
            panic!(
                "I/O error reading {} line {}: {e}",
                path.display(),
                line_no + 1
            )
        });
        if line.trim().is_empty() {
            continue;
        }
        let hdr: ScryfallHeader = serde_json::from_str(&line).unwrap_or_else(|e| {
            panic!(
                "malformed JSON in {} line {}: {e}",
                path.display(),
                line_no + 1
            )
        });
        let has_paper = hdr
            .games
            .as_ref()
            .is_none_or(|g| g.iter().any(|x| x.eq_ignore_ascii_case("paper")));
        let has_paper_legality = CataloguePolicy::has_paper_format_legality(
            hdr.legalities
                .iter()
                .map(|(fmt, status)| (fmt.as_str(), status.as_str())),
        );
        let bucket = policy.classify_oracle_representative(
            hdr.set.as_deref().unwrap_or(""),
            hdr.set_name.as_deref().unwrap_or(""),
            hdr.set_type.as_deref(),
            hdr.digital.unwrap_or(false),
            has_paper,
            &hdr.layout,
            &hdr.name,
            hdr.type_line.as_deref(),
            has_paper_legality,
        );
        if matches!(bucket, CardBucket::Excluded) {
            continue;
        }
        let key = hdr
            .oracle_id
            .clone()
            .or_else(|| {
                hdr.card_faces
                    .as_ref()
                    .and_then(|fs| fs.first())
                    .and_then(|f| f.get("oracle_id"))
                    .and_then(Value::as_str)
                    .map(ToOwned::to_owned)
            })
            .unwrap_or_else(|| hdr.id.clone());
        let rank = (hdr.digital.unwrap_or(false), !has_paper, hdr.id.clone());
        match dedup_lines.get_mut(&key) {
            Some(existing) if rank < existing.0 => {
                *existing = (rank, line);
            }
            None => {
                dedup_lines.insert(key, (rank, line));
            }
            _ => {}
        }
    }

    let mut jsonl_buf = String::new();
    for (_, line) in dedup_lines.values() {
        jsonl_buf.push_str(line);
        jsonl_buf.push('\n');
    }
    let metadata = BulkMetadata {
        object: "bulk_data".to_owned(),
        id: "tier-b-probe-snapshot".to_owned(),
        kind: "oracle_cards".to_owned(),
        updated_at: "2026-09-25T00:00:00Z".to_owned(),
        jsonl_download_uri: "https://data.scryfall.io/oracle-cards/probe.jsonl.gz".to_owned(),
        compressed_size: jsonl_buf.len().max(1) as u64,
    };
    let inventory = Arc::new(
        build_inventory(Cursor::new(jsonl_buf.as_bytes()), metadata, "0".repeat(64))
            .expect("build_inventory for probe catalog"),
    );
    let mut entries = Vec::with_capacity(inventory.cards.len());
    for (idx, card) in inventory.cards.iter().enumerate() {
        let key = card
            .oracle_id
            .clone()
            .unwrap_or_else(|| card.scryfall_id.clone());
        let oracle_text = card
            .faces
            .first()
            .and_then(|f| f.oracle_text.clone())
            .unwrap_or_default();
        let type_line = card
            .faces
            .first()
            .and_then(|f| f.type_line.clone())
            .unwrap_or_default();
        entries.push(ProbeCardEntry {
            key,
            name: card.name.clone(),
            oracle_text,
            type_line,
            source: ProbeCardSource::InventoryIndex {
                inventory: Arc::clone(&inventory),
                idx,
            },
        });
    }
    entries.sort_by(|a, b| a.key.cmp(&b.key));
    entries
}

fn probe_entry(
    entry: &ProbeCardEntry,
    conjure_catalog: Option<&Arc<BTreeMap<String, Arc<Program>>>>,
) -> ProbeOutcome {
    let vocab = probe_vocab();
    let compiled: Result<Program, String> = match &entry.source {
        ProbeCardSource::CustomInput(input) => {
            let res = compile_custom_card(input, &vocab);
            match res.program {
                Some(p) => Ok(*p),
                None => Err(format!("{:?}", res.report.diagnostics)),
            }
        }
        ProbeCardSource::InventoryIndex { inventory, idx } => {
            let card = &inventory.cards[*idx];
            let mut nonland = None;
            compile_card_program_for_audit(card, inventory, &vocab, &mut nonland)
                .map(|b| *b)
                .map_err(|e| format!("{e:?}"))
        }
    };
    match compiled {
        Ok(program) => probe_compiled_program(
            &entry.key,
            &entry.name,
            &program,
            &entry.oracle_text,
            &entry.type_line,
            conjure_catalog,
        ),
        Err(reason) => ProbeOutcome {
            key: entry.key.clone(),
            name: entry.name.clone(),
            failure: Some((FailureCategory::CompileUnsupported, reason)),
        },
    }
}

type GroupedFailures = BTreeMap<(FailureCategory, String), (usize, Vec<String>)>;

struct RatchetReport {
    regressions: Vec<String>,
    stale: Vec<String>,
    grouped: GroupedFailures,
}

fn evaluate_ratchet(
    outcomes: &[ProbeOutcome],
    allowlist: &ProbeAllowlistFile,
    all_catalog_keys: Option<&BTreeSet<String>>,
) -> RatchetReport {
    let mut regressions = Vec::new();
    let mut stale = Vec::new();
    let mut grouped: GroupedFailures = BTreeMap::new();
    let mut failed_keys = BTreeSet::new();
    let mut executed_keys = BTreeSet::new();

    for out in outcomes {
        executed_keys.insert(out.key.clone());
        if let Some((cat, ref msg)) = out.failure {
            failed_keys.insert(out.key.clone());
            let sig = normalize_signature(msg);
            let slot = grouped
                .entry((cat, sig.clone()))
                .or_insert_with(|| (0, Vec::new()));
            slot.0 += 1;
            if slot.1.len() < MAX_SAMPLES_PER_SIGNATURE {
                slot.1.push(out.name.clone());
            }
            if !cat.is_allowlistable() {
                regressions.push(format!(
                    "{} ({}) UNALLOWLISTABLE [{:?}]: {sig}",
                    out.name, out.key, cat
                ));
            } else {
                match allowlist.entries.get(&out.key) {
                    None => {
                        regressions.push(format!("{} ({}) [{:?}]: {sig}", out.name, out.key, cat));
                    }
                    Some(entry) if entry.category != cat => {
                        regressions.push(format!(
                            "{} ({}) category changed [{:?} -> {:?}]: {sig}",
                            out.name, out.key, entry.category, cat
                        ));
                    }
                    Some(entry) if entry.reason != sig => {
                        regressions.push(format!(
                            "{} ({}) reason changed [{:?}]: '{}' -> '{sig}'",
                            out.name, out.key, cat, entry.reason
                        ));
                    }
                    Some(_) => {}
                }
            }
        }
    }
    for (key, entry) in &allowlist.entries {
        if !entry.category.is_allowlistable() {
            regressions.push(format!(
                "{} ({key}) allowlist contains forbidden severe category [{:?}]",
                entry.name, entry.category
            ));
        }
        if executed_keys.contains(key) {
            if !failed_keys.contains(key) {
                stale.push(format!("{} ({key}) [was {:?}]", entry.name, entry.category));
            }
        } else if let Some(catalog_keys) = all_catalog_keys
            && !catalog_keys.contains(key)
        {
            stale.push(format!(
                "{} ({key}) [orphaned allowlist key not in catalog; was {:?}]",
                entry.name, entry.category
            ));
        }
    }
    RatchetReport {
        regressions,
        stale,
        grouped,
    }
}

fn slice_for_shard<T: Clone>(items: &[T], shard_idx: usize, total_shards: usize) -> Vec<T> {
    items
        .iter()
        .enumerate()
        .filter(|(i, _)| (i % total_shards) == (shard_idx - 1))
        .map(|(_, item)| item.clone())
        .collect()
}

#[test]
fn tier_b_four_sandboxes_exercise_standard_stack_combat_and_graveyard_cards() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let v = probe_vocab();
            let cases = [
                (
                    "bolt",
                    "Lightning Bolt",
                    "Instant",
                    Some("{R}"),
                    "Lightning Bolt deals 3 damage to any target.",
                    SandboxKind::StandardMainBoard,
                ),
                (
                    "divination",
                    "Divination",
                    "Sorcery",
                    Some("{2}{U}"),
                    "Draw two cards.",
                    SandboxKind::StandardMainBoard,
                ),
                (
                    "sol-ring",
                    "Sol Ring",
                    "Artifact",
                    Some("{1}"),
                    "{T}: Add {C}{C}.",
                    SandboxKind::StandardMainBoard,
                ),
                (
                    "plains",
                    "Plains",
                    "Basic Land — Plains",
                    None,
                    "{T}: Add {W}.",
                    SandboxKind::StandardMainBoard,
                ),
                (
                    "counterspell",
                    "Counterspell",
                    "Instant",
                    Some("{U}{U}"),
                    "Counter target spell.",
                    SandboxKind::StackResponseBoard,
                ),
                (
                    "fog",
                    "Fog",
                    "Instant",
                    Some("{G}"),
                    "Prevent all combat damage that would be dealt this turn.",
                    SandboxKind::CombatStepBoard,
                ),
                (
                    "looting",
                    "Faithless Looting",
                    "Sorcery",
                    Some("{R}"),
                    "Draw two cards, then discard two cards.\nFlashback {2}{R}",
                    SandboxKind::GraveyardZoneBoard,
                ),
            ];
            for (key, name, tl, mc, oracle, expected_sb) in cases {
                let prog = compile_fixture(&v, name, tl, mc, None, None, oracle);
                assert_eq!(
                    select_sandbox(&prog, oracle, tl),
                    expected_sb,
                    "{name} selected wrong sandbox"
                );
                let out = probe_compiled_program(key, name, &prog, oracle, tl, None);
                assert!(
                    out.failure.is_none(),
                    "Tier B sandbox probe failed for {name}: {:?}",
                    out.failure
                );
            }
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}

#[test]
fn tier_b_negative_control_detects_silent_noop_and_allowlist_ratchet() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let v = probe_vocab();
            // Valid sorcery whose condition is never met at 20 life -> resolves with zero state delta.
            let noop_prog = compile_fixture(
                &v,
                "Silent Noop Sorcery",
                "Sorcery",
                Some("{U}"),
                None,
                None,
                "If you have 100 or more life, draw a card.",
            );
            let out = probe_compiled_program(
                "noop-test",
                "Silent Noop Sorcery",
                &noop_prog,
                "If you have 100 or more life, draw a card.",
                "Sorcery",
                None,
            );
            assert!(
                matches!(
                    out.failure,
                    Some((FailureCategory::SilentNoopResolution, _))
                ),
                "expected SilentNoopResolution, got {:?}",
                out.failure
            );

            let mut allowlist = ProbeAllowlistFile::default();
            let catalog_keys: BTreeSet<String> = ["noop-test".to_owned()].into_iter().collect();
            let report1 =
                evaluate_ratchet(std::slice::from_ref(&out), &allowlist, Some(&catalog_keys));
            assert_eq!(
                report1.regressions.len(),
                1,
                "unallowlisted failure must trigger regression"
            );
            assert!(report1.stale.is_empty());
            assert_eq!(report1.grouped.len(), 1);

            allowlist.entries.insert(
                "stale-key".to_owned(),
                AllowlistEntry {
                    name: "Now Passing Card".to_owned(),
                    category: FailureCategory::ActionRejected,
                    reason: "fixed".to_owned(),
                },
            );
            allowlist.entries.insert(
                "noop-test".to_owned(),
                AllowlistEntry {
                    name: "Silent Noop Sorcery".to_owned(),
                    category: FailureCategory::SilentNoopResolution,
                    reason: out
                        .failure
                        .as_ref()
                        .map(|(_, m)| normalize_signature(m))
                        .unwrap_or_default(),
                },
            );
            let report2 =
                evaluate_ratchet(std::slice::from_ref(&out), &allowlist, Some(&catalog_keys));
            assert!(report2.regressions.is_empty());
            assert_eq!(
                report2.stale.len(),
                1,
                "stale/orphaned allowlist entry must fail ratchet"
            );

            // Reason drift within the same category must fail ratchet.
            let mut drifted_allowlist = ProbeAllowlistFile::default();
            drifted_allowlist.entries.insert(
                "noop-test".to_owned(),
                AllowlistEntry {
                    name: "Silent Noop Sorcery".to_owned(),
                    category: FailureCategory::SilentNoopResolution,
                    reason: "different old reason".to_owned(),
                },
            );
            let report_drift = evaluate_ratchet(
                std::slice::from_ref(&out),
                &drifted_allowlist,
                Some(&catalog_keys),
            );
            assert_eq!(
                report_drift.regressions.len(),
                1,
                "reason drift within same category must trigger regression"
            );

            // Severe categories (Panic, DecisionDeadlock, SbaViolation, Nondeterministic)
            // can NEVER be allowlisted even if manually inserted into probe-allowlist.json.
            let panic_out = ProbeOutcome {
                key: "panic-key".to_owned(),
                name: "Panicking Card".to_owned(),
                failure: Some((FailureCategory::Panic, "boom".to_owned())),
            };
            let mut panic_allowlist = ProbeAllowlistFile::default();
            panic_allowlist.entries.insert(
                "panic-key".to_owned(),
                AllowlistEntry {
                    name: "Panicking Card".to_owned(),
                    category: FailureCategory::Panic,
                    reason: "boom".to_owned(),
                },
            );
            let panic_keys: BTreeSet<String> = ["panic-key".to_owned()].into_iter().collect();
            let report_panic = evaluate_ratchet(&[panic_out], &panic_allowlist, Some(&panic_keys));
            assert!(
                !report_panic.regressions.is_empty(),
                "severe Panic failure must never be hidden by allowlist"
            );

            // StackResponseBoard negative control: Bob's underlying Divination must NOT mask
            // a silent no-op counterspell!
            let noop_counter = compile_fixture(
                &v,
                "Silent Noop Counter",
                "Instant",
                Some("{U}"),
                None,
                None,
                "If you have 100 or more life, counter target spell.",
            );
            assert_eq!(
                select_sandbox(
                    &noop_counter,
                    "If you have 100 or more life, counter target spell.",
                    "Instant"
                ),
                SandboxKind::StackResponseBoard
            );
            let stack_noop_out = probe_compiled_program(
                "stack-noop-test",
                "Silent Noop Counter",
                &noop_counter,
                "If you have 100 or more life, counter target spell.",
                "Instant",
                None,
            );
            assert!(
                matches!(
                    stack_noop_out.failure,
                    Some((FailureCategory::SilentNoopResolution, _))
                ),
                "StackResponseBoard silent no-op must not be masked by Bob's spell; got {:?}",
                stack_noop_out.failure
            );

            // Category escalation/change must also fail ratchet even when key is allowlisted.
            let mut escalated_allowlist = ProbeAllowlistFile::default();
            escalated_allowlist.entries.insert(
                "noop-test".to_owned(),
                AllowlistEntry {
                    name: "Silent Noop Sorcery".to_owned(),
                    category: FailureCategory::ActionRejected,
                    reason: "old category".to_owned(),
                },
            );
            let report3 = evaluate_ratchet(
                std::slice::from_ref(&out),
                &escalated_allowlist,
                Some(&catalog_keys),
            );
            assert_eq!(
                report3.regressions.len(),
                1,
                "category change must trigger regression"
            );
            assert!(report3.stale.is_empty());

            // Shard-scoped stale detection catches now-passing allowlisted cards even when
            // other catalog keys belong to different shards.
            let two_keys: BTreeSet<String> = ["noop-test".to_owned(), "stale-key".to_owned()]
                .into_iter()
                .collect();
            let passing_outcome = ProbeOutcome {
                key: "stale-key".to_owned(),
                name: "Now Passing Card".to_owned(),
                failure: None,
            };
            let report4 = evaluate_ratchet(&[passing_outcome], &allowlist, Some(&two_keys));
            assert!(report4.regressions.is_empty());
            assert_eq!(
                report4.stale.len(),
                1,
                "shard-scoped stale entry must fail ratchet"
            );
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}

#[test]
fn tier_b_probe_sharding_is_disjoint_and_complete() {
    assert_eq!(parse_probe_shard_str("").unwrap(), None);
    assert_eq!(parse_probe_shard_str("2/4").unwrap(), Some((2, 4)));
    for bad in ["0/4", "5/4", "1/0", "bad", "1/2/3"] {
        assert!(
            parse_probe_shard_str(bad).is_err(),
            "expected err for {bad}"
        );
    }
    let items: Vec<usize> = (0..103).collect();
    let mut seen = BTreeSet::new();
    for s in 1..=4 {
        let part = slice_for_shard(&items, s, 4);
        assert!(!part.is_empty());
        for x in part {
            assert!(seen.insert(x), "duplicate item {x}");
        }
    }
    assert_eq!(seen.len(), items.len());
}

#[test]
fn tier_b_loader_strictness_and_recall_skullcrack_pull_regression() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let v = probe_vocab();
            // 1. Recall: real compiler fix for `<prefix>, then <suffix> for each <prior-action>`.
            // Assert the exact post-resolution zones AND CR 400.7 object-identity reset:
            // 2 cards discarded to graveyard, 2 cards returned from graveyard to hand ->
            // hand=2 with strictly fresh ObjectIds, graveyard=5, and Recall itself exiled.
            let recall_text = "Discard X cards, then return a card from your graveyard to your hand for each card discarded this way. Exile Recall.";
            let recall = compile_fixture(
                &v,
                "Recall",
                "Sorcery",
                Some("{X}{X}{U}"),
                None,
                None,
                recall_text,
            );
            let (pre_recall_game, _) = build_sandbox_game(
                recall.clone(),
                SandboxKind::StandardMainBoard,
                StackFixtureKind::Divination,
                false,
                None,
            )
            .expect("build Recall sandbox");
            let pre_hand_oids: BTreeSet<ObjectId> = pre_recall_game
                .execution()
                .window()
                .cards()
                .physical_objects()
                .filter(|o| {
                    o.zone() == ObjectZone::Hand(ALICE) && o.card_id() != Some(PROBE_CARD_ID)
                })
                .map(|o| o.id())
                .collect();
            assert_eq!(pre_hand_oids.len(), 2);

            let (recall_state, recall_noop) =
                execute_probe_once(&recall, recall_text, "Sorcery", None)
                    .expect("Recall must cast and resolve cleanly");
            assert!(
                recall_noop.is_none(),
                "Recall must not resolve as silent no-op: {recall_noop:?}"
            );
            let recall_zone = recall_state
                .execution()
                .window()
                .cards()
                .physical_objects()
                .find(|o| o.card_id() == Some(PROBE_CARD_ID))
                .map(|o| o.zone());
            assert_eq!(
                recall_zone,
                Some(ObjectZone::Exile),
                "Recall must exile itself on resolution"
            );
            let post_hand_oids: BTreeSet<ObjectId> = recall_state
                .execution()
                .window()
                .cards()
                .physical_objects()
                .filter(|o| o.zone() == ObjectZone::Hand(ALICE))
                .map(|o| o.id())
                .collect();
            let alice_gy_count = recall_state
                .execution()
                .window()
                .cards()
                .graveyard(ALICE)
                .len();
            assert_eq!(
                post_hand_oids.len(),
                2,
                "Recall X=2 must discard 2 cards then return 2 cards from graveyard to hand"
            );
            assert_eq!(
                alice_gy_count, 5,
                "Alice graveyard must return to 5 cards (5 initial + 2 discarded - 2 returned)"
            );
            assert!(
                post_hand_oids.is_disjoint(&pre_hand_oids),
                "Recall must discard original hand incarnations and return fresh CR 400.7 incarnations (pre={pre_hand_oids:?}, post={post_hand_oids:?})"
            );

            // 2. Pull from Eternity & Skullcrack: target enumeration must not truncate exile/player targets.
            let pull = compile_fixture(
                &v,
                "Pull from Eternity",
                "Instant",
                Some("{W}"),
                None,
                None,
                "Put target face-up exiled card into its owner's graveyard.",
            );
            let pull_out = probe_compiled_program(
                "pull-test",
                "Pull from Eternity",
                &pull,
                "Put target face-up exiled card into its owner's graveyard.",
                "Instant",
                None,
            );
            assert!(
                pull_out.failure.is_none(),
                "Pull from Eternity must find seeded exile target: {:?}",
                pull_out.failure
            );

            let skullcrack = compile_fixture(
                &v,
                "Skullcrack",
                "Instant",
                Some("{1}{R}"),
                None,
                None,
                "Players can't gain life this turn. Damage can't be prevented this turn. Skullcrack deals 3 damage to target player or planeswalker.",
            );
            let skull_out = probe_compiled_program(
                "skullcrack-test",
                "Skullcrack",
                &skullcrack,
                "Players can't gain life this turn. Damage can't be prevented this turn. Skullcrack deals 3 damage to target player or planeswalker.",
                "Instant",
                None,
            );
            assert!(
                skull_out.failure.is_none(),
                "Skullcrack must target player/planeswalker cleanly: {:?}",
                skull_out.failure
            );

            // 3. External JSONL loader must fail loudly on malformed JSON instead of truncating.
            let bad_path = std::env::temp_dir().join(format!(
                "spellwake-tier-b-malformed-{}.jsonl",
                std::process::id()
            ));
            std::fs::write(&bad_path, "{not valid json\n").expect("write temp malformed jsonl");
            let caught = catch_unwind(AssertUnwindSafe(|| {
                let _ = load_scryfall_jsonl_catalog(&bad_path);
            }));
            let _ = std::fs::remove_file(&bad_path);
            assert!(
                caught.is_err(),
                "load_scryfall_jsonl_catalog must panic on malformed JSONL instead of skipping"
            );
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}

#[test]
fn tier_b_catalog_behavioral_probes_enforce_ratcheting_allowlist() {
    let external_catalog = std::env::var("SPELLWAKE_PROBE_CATALOG")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    let all_entries = match &external_catalog {
        Some(path) => load_scryfall_jsonl_catalog(Path::new(path)),
        None => load_offline_catalog_entries(),
    };
    assert!(!all_entries.is_empty(), "expected non-empty probe catalog");

    let (shard_idx, total_shards) = parse_probe_shard().unwrap_or((1, 1));
    assert!(
        total_shards <= all_entries.len(),
        "SPELLWAKE_PROBE_SHARD={shard_idx}/{total_shards} exceeds catalog size {}",
        all_entries.len()
    );
    let selected = slice_for_shard(&all_entries, shard_idx, total_shards);
    assert!(
        !selected.is_empty(),
        "SPELLWAKE_PROBE_SHARD={shard_idx}/{total_shards} selected 0 cards"
    );
    let _ = probe_vocab();
    let _ = sandbox_fixtures();
    let conjure_catalog: Arc<BTreeMap<String, Arc<Program>>> = all_entries
        .iter()
        .find_map(|e| match &e.source {
            ProbeCardSource::InventoryIndex { inventory, .. } => {
                Some(build_conjure_catalog(Some(inventory)))
            }
            ProbeCardSource::CustomInput(_) => None,
        })
        .unwrap_or_else(|| build_conjure_catalog(None));

    let worker_count = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(4)
        .min(selected.len())
        .max(1);
    let selected = Arc::new(selected);
    let cursor = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let mut handles = Vec::with_capacity(worker_count);
    for _ in 0..worker_count {
        let selected = Arc::clone(&selected);
        let cursor = Arc::clone(&cursor);
        let conjure_catalog = Arc::clone(&conjure_catalog);
        handles.push(
            std::thread::Builder::new()
                .stack_size(64 * 1024 * 1024)
                .spawn(move || {
                    let mut local = Vec::new();
                    loop {
                        let idx = cursor.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        let Some(entry) = selected.get(idx) else {
                            break;
                        };
                        local.push(probe_entry(entry, Some(&conjure_catalog)));
                    }
                    local
                })
                .expect("spawn probe worker"),
        );
    }
    let mut outcomes = Vec::with_capacity(selected.len());
    for h in handles {
        outcomes.extend(h.join().expect("join probe worker"));
    }
    outcomes.sort_by(|a, b| a.key.cmp(&b.key));

    let allowlist_path = match std::env::var("SPELLWAKE_PROBE_ALLOWLIST")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
    {
        Some(custom) => PathBuf::from(custom),
        None => repo_root()
            .join("tests")
            .join("domains")
            .join("rules-engine")
            .join("probe-allowlist.json"),
    };

    let mut allowlist: ProbeAllowlistFile = if external_catalog.is_some()
        && std::env::var("SPELLWAKE_PROBE_ALLOWLIST")
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .is_none()
    {
        ProbeAllowlistFile::default()
    } else {
        serde_json::from_str(
            &std::fs::read_to_string(&allowlist_path).expect("read probe allowlist"),
        )
        .expect("parse probe allowlist")
    };

    let all_catalog_keys: BTreeSet<String> = all_entries.iter().map(|e| e.key.clone()).collect();

    if std::env::var("SPELLWAKE_PROBE_WRITE_ALLOWLIST").as_deref() == Ok("1")
        && external_catalog.is_none()
        && total_shards == 1
    {
        let allow_new = std::env::var("SPELLWAKE_PROBE_ALLOW_NEW_ENTRIES").as_deref() == Ok("1");
        let pre_report = evaluate_ratchet(&outcomes, &allowlist, Some(&all_catalog_keys));
        let severe: Vec<String> = outcomes
            .iter()
            .filter_map(|o| {
                o.failure.as_ref().and_then(|(cat, msg)| {
                    (!cat.is_allowlistable()).then(|| {
                        format!(
                            "{} ({}) [{:?}]: {}",
                            o.name,
                            o.key,
                            cat,
                            normalize_signature(msg)
                        )
                    })
                })
            })
            .collect();
        assert!(
            severe.is_empty(),
            "refusing to write allowlist with severe unallowlistable failures ({}):\n{}",
            severe.len(),
            severe.join("\n")
        );
        if !allow_new {
            assert!(
                pre_report.regressions.is_empty(),
                "SPELLWAKE_PROBE_WRITE_ALLOWLIST=1 refuses to bless {} new/changed regressions (set SPELLWAKE_PROBE_ALLOW_NEW_ENTRIES=1 only after manual triage):\n{}",
                pre_report.regressions.len(),
                pre_report.regressions.join("\n")
            );
        }
        let mut new_entries = BTreeMap::new();
        for out in &outcomes {
            if let Some((cat, ref msg)) = out.failure {
                new_entries.insert(
                    out.key.clone(),
                    AllowlistEntry {
                        name: out.name.clone(),
                        category: cat,
                        reason: normalize_signature(msg),
                    },
                );
            }
        }
        let file = ProbeAllowlistFile {
            schema_version: 1,
            description: "Ratcheting Tier B behavioral probe allowlist for benchmark-oracle-faces.json. CI fails on any new regression AND on any stale entry that now passes cleanly.".to_owned(),
            entries: new_entries,
        };
        std::fs::write(
            &allowlist_path,
            serde_json::to_string_pretty(&file).expect("serialize allowlist") + "\n",
        )
        .expect("write allowlist");
        allowlist = file;
    }

    let RatchetReport {
        regressions,
        stale,
        grouped,
    } = evaluate_ratchet(&outcomes, &allowlist, Some(&all_catalog_keys));
    let passed = outcomes.iter().filter(|o| o.failure.is_none()).count();
    eprintln!(
        "Tier B behavioral probes (shard {shard_idx}/{total_shards}): {passed}/{} passed, {} failed across {} root-cause signatures (allowlist={})",
        outcomes.len(),
        outcomes.len() - passed,
        grouped.len(),
        allowlist.entries.len(),
    );
    for ((cat, sig), (count, samples)) in &grouped {
        eprintln!(
            "  [{cat:?}] x{count}: {sig} | samples: {}",
            samples.join(", ")
        );
    }

    assert!(
        regressions.is_empty(),
        "Tier B behavioral probe REGRESSIONS ({}):\n{}",
        regressions.len(),
        regressions.join("\n")
    );
    assert!(
        stale.is_empty(),
        "Tier B probe-allowlist.json has STALE entries that now pass — remove them! ({}):\n{}",
        stale.len(),
        stale.join("\n")
    );
}

#[test]
fn tier_b_wave6_engine_and_harness_regressions() {
    type RegressionCase<'a> = (
        &'a str,
        &'a str,
        Option<&'a str>,
        Option<(&'a str, &'a str)>,
        &'a str,
    );
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let v = probe_vocab();
            let conjure = build_conjure_catalog(None);
            let cases: &[RegressionCase<'_>] = &[
                // Engine/compiler fixes for all 7 Effect(InconsistentProgram) cards discovered in full canonical catalog run:
                (
                    "Withdraw",
                    "Instant",
                    Some("{U}{U}"),
                    None,
                    "Return target creature to its owner's hand. Then return another target creature to its owner's hand unless its controller pays {1}.",
                ),
                (
                    "Joust",
                    "Sorcery",
                    Some("{1}{R}"),
                    None,
                    "Choose target creature you control and target creature you don't control. The creature you control gets +2/+1 until end of turn if it's a Knight. Then those creatures fight each other.",
                ),
                (
                    "Hog-Monkey Rampage",
                    "Instant",
                    Some("{1}{R/G}"),
                    None,
                    "Choose target creature you control and target creature an opponent controls. Put a +1/+1 counter on the creature you control if it has power 4 or greater. Then those creatures fight each other.",
                ),
                (
                    "Riddle of Lightning",
                    "Instant",
                    Some("{3}{R}{R}"),
                    None,
                    "Choose any target. Scry 3, then reveal the top card of your library. Riddle of Lightning deals damage equal to that card's mana value to that permanent or player.",
                ),
                (
                    "Erratic Explosion",
                    "Sorcery",
                    Some("{2}{R}"),
                    None,
                    "Choose any target. Reveal cards from the top of your library until you reveal a nonland card. Erratic Explosion deals damage equal to that card's mana value to that permanent or player. Put the revealed cards on the bottom of your library in any order.",
                ),
                (
                    "Explosive Revelation",
                    "Sorcery",
                    Some("{3}{R}{R}"),
                    None,
                    "Choose any target. Reveal cards from the top of your library until you reveal a nonland card. Explosive Revelation deals damage equal to that card's mana value to that permanent or player. Put the nonland card into your hand and the rest on the bottom of your library in any order.",
                ),
                (
                    "Light Up the Night",
                    "Sorcery",
                    Some("{X}{R}"),
                    None,
                    "Light Up the Night deals X damage to any target. It deals X plus 1 damage instead if that target is a creature or planeswalker.\nFlashback—{3}{R}, Remove X loyalty counters from among planeswalkers you control. If you cast this spell this way, X can't be 0.",
                ),
                // Harness fixes for multi-target triggers, bounded Number loops, extra cast costs, divided damage, and UpTo targets:
                (
                    "Blue Dragon",
                    "Creature — Dragon",
                    Some("{5}{U}{U}"),
                    Some(("5", "5")),
                    "Flying\nLightning Breath — When this creature enters, until your next turn, target creature an opponent controls gets -3/-0, up to one other target creature gets -2/-0, and up to one other target creature gets -1/-0.",
                ),
                (
                    "Vedalken Plotter",
                    "Creature — Vedalken Wizard",
                    Some("{2}{U}"),
                    Some(("1", "1")),
                    "When this creature enters, exchange control of target land you control and target land an opponent controls.",
                ),
                (
                    "Plague of Vermin",
                    "Sorcery",
                    Some("{6}{B}"),
                    None,
                    "Starting with you, each player may pay any amount of life. Repeat this process until no one pays life. Each player creates a 1/1 black Rat creature token for each 1 life they paid this way.",
                ),
                (
                    "Bone Splinters",
                    "Sorcery",
                    Some("{B}"),
                    None,
                    "As an additional cost to cast this spell, sacrifice a creature.\nDestroy target creature.",
                ),
                (
                    "Crop Rotation",
                    "Instant",
                    Some("{G}"),
                    None,
                    "As an additional cost to cast this spell, sacrifice a land.\nSearch your library for a land card, put that card onto the battlefield, then shuffle.",
                ),
                (
                    "Electrolyze",
                    "Instant",
                    Some("{1}{U}{R}"),
                    None,
                    "Electrolyze deals 2 damage divided as you choose among one or two targets.\nDraw a card.",
                ),
                (
                    "Life from the Loam",
                    "Sorcery",
                    Some("{1}{G}"),
                    None,
                    "Return up to three target land cards from your graveyard to your hand.\nDredge 3",
                ),
                (
                    "Essence Backlash",
                    "Instant",
                    Some("{2}{U}{R}"),
                    None,
                    "Counter target creature spell. Essence Backlash deals damage equal to that spell's power to its controller.",
                ),
                (
                    "Oracle of the Alpha",
                    "Creature — Bird Wizard",
                    Some("{2}{U}"),
                    Some(("2", "3")),
                    "Flying\nWhen this creature enters, conjure the Power Nine into your library, then shuffle.\nWhenever this creature attacks, scry 1.",
                ),
                (
                    "Barroom Brawl",
                    "Sorcery",
                    Some("{1}{G}"),
                    None,
                    "Target creature you control fights target creature the opponent to your left controls. Then that player may copy this spell and may choose new targets for the copy.",
                ),
            ];
            for &(name, tl, mc, pt, oracle) in cases {
                let prog = compile_fixture(&v, name, tl, mc, pt, None, oracle);
                let out = probe_compiled_program(name, name, &prog, oracle, tl, Some(&conjure));
                assert!(
                    out.failure.is_none(),
                    "Wave 6 regression card '{name}' failed: {:?}",
                    out.failure
                );
            }
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}
