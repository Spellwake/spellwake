//! Live 4-Player Commander (100-card pods with Command Zone, Commander Tax, Commander Damage,
//! and Opening Mulligan flow) and Two-Headed Giant (2v2 shared life, team opponents, team
//! combat/blocking, and team loss expansion) soak & CR regression test suite.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::{HandDiscardKeyword, SourceCost},
    characteristics::{CardType, Color},
    checks::CheckDecision,
    combat::{
        AttackDeclaration, BlockDeclaration, CombatDamageAssignment, CombatDecision, CombatRules,
    },
    damage::{DamageAllocation, DamageRecipient},
    effects::{
        CastRecoveryChoice, CopyTargetChoice, DamageDecision, DecisionReply, DrawReplacementChoice,
        DrawReplacementDomain, EffectError, LibraryChoiceKind, LibraryTopReply,
        OptionalEffectChoice, ResolutionPaymentReply, SeedCard, ZoneOptionalAnswer,
        ZoneReplacementReply, ZoneReplacementRequest,
    },
    game::{
        GameCommand, GameContext, GameError, GameId, GameInput, GameState, OpeningSetup, RuleFrame,
    },
    land::{CardNameIndex, EntryChoice, EntryTap},
    mana::{
        CastResource, CastingPayment, FloatingMana, ManaAbilityRef, ManaCost, ManaPayment,
        ManaSpend, ManaType,
    },
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    occurrence::TriggerError,
    opening::{MulliganChoice, OpeningDecision},
    priority::{PriorityPhase, SeatId},
    program::{Program, ProgramKind},
    setup::GameSeed,
    shuffle::EntropyTape,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{PromptChoiceReply, ResolvedPromptDomain},
    turn::{Step, TurnStart},
    variants::{TableVariant, TeamId, are_teammates},
};

const P0: SeatId = SeatId(0);
const P1: SeatId = SeatId(1);
const P2: SeatId = SeatId(2);
const P3: SeatId = SeatId(3);

fn with_large_stack<F: FnOnce() + Send + 'static>(f: F) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn 64 MiB stack thread");
    handle.join().expect("thread join");
}

#[derive(Clone)]
struct SplitMix64(u64);

impl SplitMix64 {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        if bound <= 1 {
            return 0;
        }
        usize::try_from(self.next_u64() % u64::try_from(bound).unwrap_or(1)).unwrap_or(0)
    }

    fn next_bool(&mut self) -> bool {
        (self.next_u64() & 1) == 0
    }

    fn shuffle<T>(&mut self, slice: &mut [T]) {
        for i in (1..slice.len()).rev() {
            let j = self.next_usize(i + 1);
            slice.swap(i, j);
        }
    }

    fn entropy_tape(&mut self, len: usize) -> EntropyTape {
        let words = (0..len).map(|_| self.next_u64()).collect();
        EntropyTape::new(words)
    }
}

fn mp_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Angel",
        "Assassin",
        "Bear",
        "Beast",
        "Bird",
        "Cat",
        "Cleric",
        "Construct",
        "Demon",
        "Dragon",
        "Druid",
        "Elemental",
        "Elf",
        "Giant",
        "Goblin",
        "Human",
        "Knight",
        "Merfolk",
        "Monk",
        "Ogre",
        "Rogue",
        "Saproling",
        "Scout",
        "Shaman",
        "Soldier",
        "Spirit",
        "Treefolk",
        "Vampire",
        "Warrior",
        "Wizard",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("mp-commander-2hg-soak".into(), [77u8; 32], members)
            .expect("vocab"),
    )
}

#[derive(Clone, Copy)]
struct CardSpec {
    name: &'static str,
    type_line: &'static str,
    mana_cost: Option<&'static str>,
    pt: Option<(&'static str, &'static str)>,
    oracle_text: &'static str,
}

fn compile_spec(vocab: &CreatureTypeVocabulary, spec: &CardSpec) -> Program {
    let card = InventoryCard {
        scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
        oracle_id: Some("00000000-0000-0000-0000-000000000077".to_string()),
        name: spec.name.to_string(),
        layout: "normal".to_string(),
        faces: vec![CatalogFace {
            name: spec.name.to_string(),
            type_line: Some(spec.type_line.to_string()),
            oracle_text: Some(spec.oracle_text.to_string()),
            mana_cost: spec.mana_cost.map(str::to_string),
            power: spec.pt.map(|(p, _)| p.to_string()),
            toughness: spec.pt.map(|(_, t)| t.to_string()),
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "mp-commander-2hg-soak",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {}: {e:?}", spec.name));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {}: {e:?}", spec.name));
    program
}

// ---------------------------------------------------------------------------
// Basic lands, mana rocks, and synthetic Commander/2HG staple archetypes
// ---------------------------------------------------------------------------

const PLAINS: CardSpec = CardSpec {
    name: "Plains",
    type_line: "Basic Land \u{2014} Plains",
    mana_cost: None,
    pt: None,
    oracle_text: "({T}: Add {W}.)",
};
const ISLAND: CardSpec = CardSpec {
    name: "Island",
    type_line: "Basic Land \u{2014} Island",
    mana_cost: None,
    pt: None,
    oracle_text: "({T}: Add {U}.)",
};
const SWAMP: CardSpec = CardSpec {
    name: "Swamp",
    type_line: "Basic Land \u{2014} Swamp",
    mana_cost: None,
    pt: None,
    oracle_text: "({T}: Add {B}.)",
};
const MOUNTAIN: CardSpec = CardSpec {
    name: "Mountain",
    type_line: "Basic Land \u{2014} Mountain",
    mana_cost: None,
    pt: None,
    oracle_text: "({T}: Add {R}.)",
};
const FOREST: CardSpec = CardSpec {
    name: "Forest",
    type_line: "Basic Land \u{2014} Forest",
    mana_cost: None,
    pt: None,
    oracle_text: "({T}: Add {G}.)",
};

const COMMAND_SPIRE: CardSpec = CardSpec {
    name: "Command Spire",
    type_line: "Land",
    mana_cost: None,
    pt: None,
    oracle_text: "{T}: Add one mana of any color in your commander's color identity.",
};

const ARCANE_SEAL: CardSpec = CardSpec {
    name: "Arcane Seal",
    type_line: "Artifact",
    mana_cost: Some("{2}"),
    pt: None,
    oracle_text: "{T}: Add one mana of any color in your commander's color identity.",
};

const SOLAR_BAND: CardSpec = CardSpec {
    name: "Solar Band",
    type_line: "Artifact",
    mana_cost: Some("{1}"),
    pt: None,
    oracle_text: "{T}: Add {C}{C}.",
};

const BOROS_COMMANDER: CardSpec = CardSpec {
    name: "Aurelia, Sunblade Captain",
    type_line: "Legendary Creature \u{2014} Angel Knight",
    mana_cost: Some("{1}{R}{W}"),
    pt: Some(("3", "3")),
    oracle_text: "Flying, vigilance, haste\nWhenever Aurelia, Sunblade Captain attacks, creatures you control get +1/+0 until end of turn.",
};

const DIMIR_COMMANDER: CardSpec = CardSpec {
    name: "Veyra, Mist Archivist",
    type_line: "Legendary Creature \u{2014} Vampire Wizard",
    mana_cost: Some("{1}{U}{B}"),
    pt: Some(("2", "4")),
    oracle_text: "Flying\nWhenever Veyra, Mist Archivist enters or attacks, each opponent loses 1 life and you draw a card.",
};

const GOLGARI_COMMANDER: CardSpec = CardSpec {
    name: "Thornmaw, Rot Sovereign",
    type_line: "Legendary Creature \u{2014} Treefolk Shaman",
    mana_cost: Some("{1}{B}{G}"),
    pt: Some(("3", "4")),
    oracle_text: "Trample\nWhenever another creature you control dies, create a 1/1 green Saproling creature token and you gain 1 life.",
};

const AZORIUS_COMMANDER: CardSpec = CardSpec {
    name: "Kaelen, Sky Magistrate",
    type_line: "Legendary Creature \u{2014} Human Soldier",
    mana_cost: Some("{1}{W}{U}"),
    pt: Some(("2", "3")),
    oracle_text: "Flying\nWhenever Kaelen, Sky Magistrate enters, draw a card and create a 1/1 white Soldier creature token.",
};

struct CommanderArchetype {
    commander: CardSpec,
    identity: &'static [Color],
    basics: &'static [CardSpec],
    spells: &'static [CardSpec],
}

const BOROS_SPELLS: &[CardSpec] = &[
    CardSpec {
        name: "Sunfire Bolt",
        type_line: "Instant",
        mana_cost: Some("{R}"),
        pt: None,
        oracle_text: "Sunfire Bolt deals 3 damage to any target.",
    },
    CardSpec {
        name: "Exile to Plow",
        type_line: "Instant",
        mana_cost: Some("{W}"),
        pt: None,
        oracle_text: "Exile target creature. Its controller gains life equal to its power.",
    },
    CardSpec {
        name: "Legion Vanguard",
        type_line: "Creature \u{2014} Human Soldier",
        mana_cost: Some("{1}{W}"),
        pt: Some(("2", "2")),
        oracle_text: "First strike\nWhenever Legion Vanguard enters, create a 1/1 white Soldier creature token.",
    },
    CardSpec {
        name: "Flame Raider",
        type_line: "Creature \u{2014} Goblin Warrior",
        mana_cost: Some("{1}{R}"),
        pt: Some(("2", "1")),
        oracle_text: "Haste\nWhenever Flame Raider attacks, it deals 1 damage to each opponent.",
    },
    CardSpec {
        name: "Day of Reckoning",
        type_line: "Sorcery",
        mana_cost: Some("{2}{W}{W}"),
        pt: None,
        oracle_text: "Destroy all creatures.",
    },
    CardSpec {
        name: "Banner of Valor",
        type_line: "Enchantment",
        mana_cost: Some("{1}{W}"),
        pt: None,
        oracle_text: "Creatures you control get +1/+1.",
    },
    CardSpec {
        name: "Ember Volley",
        type_line: "Sorcery",
        mana_cost: Some("{2}{R}"),
        pt: None,
        oracle_text: "Ember Volley deals 2 damage to each opponent and each creature they control.",
    },
    CardSpec {
        name: "Skyknight Escort",
        type_line: "Creature \u{2014} Human Knight",
        mana_cost: Some("{2}{W}"),
        pt: Some(("2", "3")),
        oracle_text: "Flying, lifelink",
    },
    CardSpec {
        name: "Swift Boots",
        type_line: "Artifact \u{2014} Equipment",
        mana_cost: Some("{2}"),
        pt: None,
        oracle_text: "Equipped creature has hexproof and haste.\nEquip {1}",
    },
    CardSpec {
        name: "Warhorn Rally",
        type_line: "Instant",
        mana_cost: Some("{1}{R}"),
        pt: None,
        oracle_text: "Target creature gets +3/+1 and gains trample until end of turn.",
    },
];

const DIMIR_SPELLS: &[CardSpec] = &[
    CardSpec {
        name: "Arcane Rebuttal",
        type_line: "Instant",
        mana_cost: Some("{U}{U}"),
        pt: None,
        oracle_text: "Counter target spell.",
    },
    CardSpec {
        name: "Nightblade Execution",
        type_line: "Instant",
        mana_cost: Some("{1}{B}"),
        pt: None,
        oracle_text: "Destroy target nonblack creature.",
    },
    CardSpec {
        name: "Siphon Tide",
        type_line: "Sorcery",
        mana_cost: Some("{1}{B}"),
        pt: None,
        oracle_text: "Each opponent loses 2 life. You gain 2 life.",
    },
    CardSpec {
        name: "Deep Study",
        type_line: "Sorcery",
        mana_cost: Some("{2}{U}"),
        pt: None,
        oracle_text: "Draw two cards.",
    },
    CardSpec {
        name: "Dread Curse",
        type_line: "Enchantment",
        mana_cost: Some("{2}{B}"),
        pt: None,
        oracle_text: "Creatures your opponents control get -1/-1.",
    },
    CardSpec {
        name: "Gloom Stalker",
        type_line: "Creature \u{2014} Vampire Rogue",
        mana_cost: Some("{1}{B}"),
        pt: Some(("2", "1")),
        oracle_text: "Menace, lifelink",
    },
    CardSpec {
        name: "Mist Drake",
        type_line: "Creature \u{2014} Merfolk Wizard",
        mana_cost: Some("{2}{U}"),
        pt: Some(("2", "2")),
        oracle_text: "Flying\nWhen Mist Drake enters, scry 2.",
    },
    CardSpec {
        name: "Soul Tithe",
        type_line: "Instant",
        mana_cost: Some("{2}{B}"),
        pt: None,
        oracle_text: "Target opponent sacrifices a creature and loses 2 life.",
    },
    CardSpec {
        name: "Aether Bounce",
        type_line: "Instant",
        mana_cost: Some("{1}{U}"),
        pt: None,
        oracle_text: "Return target creature to its owner's hand.",
    },
    CardSpec {
        name: "Shadow Envoy",
        type_line: "Creature \u{2014} Human Assassin",
        mana_cost: Some("{2}{B}"),
        pt: Some(("2", "3")),
        oracle_text: "Deathtouch",
    },
];

const GOLGARI_SPELLS: &[CardSpec] = &[
    CardSpec {
        name: "Canopy Mystic",
        type_line: "Creature \u{2014} Elf Druid",
        mana_cost: Some("{G}"),
        pt: Some(("1", "1")),
        oracle_text: "{T}: Add {G}.",
    },
    CardSpec {
        name: "Wild Rampant",
        type_line: "Sorcery",
        mana_cost: Some("{1}{G}"),
        pt: None,
        oracle_text: "Search your library for a basic land card, put that card onto the battlefield tapped, then shuffle.",
    },
    CardSpec {
        name: "Blighted Fang",
        type_line: "Instant",
        mana_cost: Some("{1}{B}"),
        pt: None,
        oracle_text: "Destroy target creature.",
    },
    CardSpec {
        name: "Spore Sprout",
        type_line: "Sorcery",
        mana_cost: Some("{2}{G}"),
        pt: None,
        oracle_text: "Create two 1/1 green Saproling creature tokens.",
    },
    CardSpec {
        name: "Briar Crusher",
        type_line: "Creature \u{2014} Beast",
        mana_cost: Some("{2}{G}"),
        pt: Some(("3", "3")),
        oracle_text: "Trample",
    },
    CardSpec {
        name: "Venom Leech",
        type_line: "Creature \u{2014} Zombie Shaman",
        mana_cost: Some("{1}{B}"),
        pt: Some(("2", "2")),
        oracle_text: "Whenever Venom Leech dies, each opponent loses 2 life.",
    },
    CardSpec {
        name: "Mire Harvest",
        type_line: "Sorcery",
        mana_cost: Some("{1}{B}"),
        pt: None,
        oracle_text: "You draw two cards and you lose 2 life.",
    },
    CardSpec {
        name: "Verdant Surge",
        type_line: "Instant",
        mana_cost: Some("{G}"),
        pt: None,
        oracle_text: "Target creature gets +3/+3 until end of turn.",
    },
    CardSpec {
        name: "Mossback Giant",
        type_line: "Creature \u{2014} Giant",
        mana_cost: Some("{3}{G}"),
        pt: Some(("4", "4")),
        oracle_text: "Reach, trample",
    },
    CardSpec {
        name: "Plague Windfall",
        type_line: "Sorcery",
        mana_cost: Some("{2}{B}{G}"),
        pt: None,
        oracle_text: "Destroy target artifact, enchantment, or creature.",
    },
];

const AZORIUS_SPELLS: &[CardSpec] = &[
    CardSpec {
        name: "Cloud Sentinel",
        type_line: "Creature \u{2014} Bird Soldier",
        mana_cost: Some("{1}{W}"),
        pt: Some(("2", "1")),
        oracle_text: "Flying",
    },
    CardSpec {
        name: "Sky Scholar",
        type_line: "Creature \u{2014} Human Wizard",
        mana_cost: Some("{1}{U}"),
        pt: Some(("1", "3")),
        oracle_text: "When Sky Scholar enters, draw a card.",
    },
    CardSpec {
        name: "Gale Denial",
        type_line: "Instant",
        mana_cost: Some("{1}{U}"),
        pt: None,
        oracle_text: "Counter target spell unless its controller pays {2}.",
    },
    CardSpec {
        name: "Judgement Seal",
        type_line: "Instant",
        mana_cost: Some("{1}{W}"),
        pt: None,
        oracle_text: "Destroy target tapped creature.",
    },
    CardSpec {
        name: "Aegis Aura",
        type_line: "Enchantment \u{2014} Aura",
        mana_cost: Some("{1}{W}"),
        pt: None,
        oracle_text: "Enchant creature\nEnchanted creature gets +2/+2 and has vigilance.",
    },
    CardSpec {
        name: "Windborne Drake",
        type_line: "Creature \u{2014} Spirit",
        mana_cost: Some("{2}{U}"),
        pt: Some(("2", "3")),
        oracle_text: "Flying, vigilance",
    },
    CardSpec {
        name: "Council Insight",
        type_line: "Instant",
        mana_cost: Some("{2}{U}"),
        pt: None,
        oracle_text: "Draw two cards, then discard a card.",
    },
    CardSpec {
        name: "Sanctuary Cleric",
        type_line: "Creature \u{2014} Human Cleric",
        mana_cost: Some("{1}{W}"),
        pt: Some(("1", "2")),
        oracle_text: "Whenever another creature enters under your control, you gain 1 life.",
    },
    CardSpec {
        name: "Frost Snare",
        type_line: "Instant",
        mana_cost: Some("{1}{U}"),
        pt: None,
        oracle_text: "Tap target creature. Draw a card.",
    },
    CardSpec {
        name: "Radiant Angel",
        type_line: "Creature \u{2014} Angel",
        mana_cost: Some("{3}{W}"),
        pt: Some(("3", "4")),
        oracle_text: "Flying, lifelink",
    },
];

const POD_ARCHETYPES: &[CommanderArchetype] = &[
    CommanderArchetype {
        commander: BOROS_COMMANDER,
        identity: &[Color::White, Color::Red],
        basics: &[PLAINS, MOUNTAIN],
        spells: BOROS_SPELLS,
    },
    CommanderArchetype {
        commander: DIMIR_COMMANDER,
        identity: &[Color::Blue, Color::Black],
        basics: &[ISLAND, SWAMP],
        spells: DIMIR_SPELLS,
    },
    CommanderArchetype {
        commander: GOLGARI_COMMANDER,
        identity: &[Color::Black, Color::Green],
        basics: &[SWAMP, FOREST],
        spells: GOLGARI_SPELLS,
    },
    CommanderArchetype {
        commander: AZORIUS_COMMANDER,
        identity: &[Color::White, Color::Blue],
        basics: &[PLAINS, ISLAND],
        spells: AZORIUS_SPELLS,
    },
];

// ---------------------------------------------------------------------------
// Generic fault-checking, mana payment, decision reply, and priority driver
// ---------------------------------------------------------------------------

fn assert_no_engine_fault(err: &GameError, context: &str) {
    match err {
        GameError::Effect(EffectError::InconsistentProgram) => {
            panic!("ENGINE FAULT (InconsistentProgram) at {context}: {err:?}");
        }
        GameError::Effect(EffectError::Trigger(TriggerError::InvalidWorld)) => {
            panic!("ENGINE FAULT (TriggerError::InvalidWorld) at {context}: {err:?}");
        }
        _ => {}
    }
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

fn build_decision_replies(
    game: &GameState,
    frame: &RuleFrame,
    rng: &mut SplitMix64,
    seat_teams: &BTreeMap<SeatId, TeamId>,
    return_commanders_always: bool,
) -> Vec<DecisionReply> {
    let mut replies = Vec::new();
    match frame {
        RuleFrame::Opening(opening) => match opening {
            OpeningDecision::Declare {
                taken,
                can_mulligan,
                ..
            } => {
                // Take occasional free first mulligan in multiplayer so London mulligan & bottoming
                // are actually exercised during soak runs.
                if *can_mulligan && *taken == 0 && rng.next_usize(100) < 25 {
                    replies.push(DecisionReply::Mulligan(MulliganChoice::Mulligan));
                }
                replies.push(DecisionReply::Mulligan(MulliganChoice::Keep));
            }
            OpeningDecision::Bottom { count, hand, .. } => {
                let mut cards = hand.clone();
                rng.shuffle(&mut cards);
                cards.truncate((*count).min(cards.len()));
                replies.push(DecisionReply::Bottom(cards));
            }
            OpeningDecision::Companion { .. } => {
                replies.push(DecisionReply::OpeningBattlefield(vec![]))
            }
            OpeningDecision::PregameBattlefield { eligible, .. } => {
                replies.push(DecisionReply::OpeningBattlefield(eligible.clone()));
            }
            OpeningDecision::PregameExile { .. } => {
                replies.push(DecisionReply::OpeningBattlefield(vec![]));
            }
        },
        RuleFrame::Combat(combat) => match combat {
            CombatDecision::Attackers(atk) => {
                let attacker_seat = atk.chooser();
                // In team games (2HG), a player must NEVER be offered a teammate as a legal defender!
                if !seat_teams.is_empty() {
                    for &def in atk.defenders() {
                        assert!(
                            !are_teammates(seat_teams, attacker_seat, def),
                            "CR 805.2/810.7a violation: seat {attacker_seat:?} was offered teammate {def:?} as an attack defender!"
                        );
                    }
                }
                let eligible = atk.eligible_attackers();
                let defenders = atk.defenders();
                if !eligible.is_empty() && !defenders.is_empty() {
                    let mut chosen = Vec::new();
                    let limit = if atk.single_attacker() {
                        1
                    } else {
                        eligible.len()
                    };
                    for &creature in eligible.iter().take(limit) {
                        let must = atk.required_attacks().contains_key(&creature);
                        if must || rng.next_usize(100) < 75 {
                            let forbidden = atk.forbidden_defenders().get(&creature);
                            let legal_defs: Vec<SeatId> = defenders
                                .iter()
                                .copied()
                                .filter(|&d| {
                                    forbidden.is_none_or(|f| !f.contains(&TargetRef::Player(d)))
                                })
                                .collect();
                            if !legal_defs.is_empty() {
                                let def = legal_defs[rng.next_usize(legal_defs.len())];
                                chosen.push(AttackDeclaration {
                                    attacker: creature,
                                    defender: def,
                                    defending_planeswalker: None,
                                });
                            }
                        }
                    }
                    if !chosen.is_empty() {
                        replies.push(DecisionReply::DeclareAttackers(chosen));
                    }
                }
                replies.push(DecisionReply::DeclareAttackers(vec![]));
            }
            CombatDecision::Blockers(blk) => {
                let eligible = blk.eligible_blockers();
                let attackers = blk.attackers();
                if !eligible.is_empty() && !attackers.is_empty() {
                    let mut chosen = Vec::new();
                    let limit = if blk.single_blocker() {
                        1
                    } else {
                        eligible.len()
                    };
                    for &blocker in eligible.iter().take(limit) {
                        let legal = blk.legal_attackers(blocker);
                        if !legal.is_empty() && rng.next_usize(100) < 65 {
                            let target_atk = legal[rng.next_usize(legal.len())];
                            chosen.push(BlockDeclaration {
                                blocker,
                                attacker: target_atk,
                            });
                        }
                    }
                    if !chosen.is_empty() {
                        replies.push(DecisionReply::DeclareBlockers(chosen));
                    }
                }
                replies.push(DecisionReply::DeclareBlockers(vec![]));
            }
            CombatDecision::DamageAssignments(dmg) => {
                let mut all_assignments = Vec::new();
                for domain in dmg.domains() {
                    let mut remaining = domain.power().to_usize().unwrap_or(0) as i64;
                    let blockers: Vec<DamageRecipient> = domain
                        .recipients()
                        .iter()
                        .copied()
                        .filter(|r| matches!(r, DamageRecipient::Creature(_)))
                        .collect();
                    let non_blockers: Vec<DamageRecipient> = domain
                        .recipients()
                        .iter()
                        .copied()
                        .filter(|r| !matches!(r, DamageRecipient::Creature(_)))
                        .collect();
                    for (i, &rec) in blockers.iter().enumerate() {
                        let is_last = i + 1 == blockers.len();
                        let need = if is_last && non_blockers.is_empty() {
                            remaining
                        } else if let DamageRecipient::Creature(bid) = rec {
                            if let Some(lethal) = domain.trample_lethal().get(&bid) {
                                (lethal.to_usize().unwrap_or(0) as i64).min(remaining)
                            } else {
                                remaining
                            }
                        } else {
                            remaining
                        };
                        if need > 0 {
                            all_assignments.push(CombatDamageAssignment {
                                source: domain.source(),
                                target: rec,
                                amount: RulesInteger::from(need),
                            });
                            remaining -= need;
                        }
                    }
                    if remaining > 0
                        && let Some(&rec) = non_blockers.first()
                    {
                        all_assignments.push(CombatDamageAssignment {
                            source: domain.source(),
                            target: rec,
                            amount: RulesInteger::from(remaining),
                        });
                    }
                }
                replies.push(DecisionReply::AssignCombatDamage(all_assignments));
            }
        },
        RuleFrame::Damage(dmg) => match dmg {
            DamageDecision::Order(ord) => {
                let apps = ord.applications();
                if !apps.is_empty() {
                    let pick = apps[rng.next_usize(apps.len())];
                    replies.push(DecisionReply::DamageOrder(pick));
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
                replies.push(DecisionReply::AllocatePrevention(allocs));
            }
        },
        RuleFrame::Triggers(order) => {
            let mut instances = order.instances().to_vec();
            rng.shuffle(&mut instances);
            replies.push(DecisionReply::OrderTriggers(instances));
        }
        RuleFrame::TriggerTarget(tgt) => {
            if let Some((min, max)) = tgt.permanent_target_bounds() {
                let mut cands: Vec<TargetRef> = tgt.domain().to_vec();
                rng.shuffle(&mut cands);
                let hi = max.min(cands.len());
                let lo = min.min(hi);
                let count = if hi > lo {
                    lo + rng.next_usize(hi - lo + 1)
                } else {
                    lo
                };
                cands.truncate(count);
                replies.push(DecisionReply::TriggerPermanentTargets(cands));
            } else {
                let legal = tgt.domain();
                if !legal.is_empty() {
                    let pick = legal[rng.next_usize(legal.len())];
                    replies.push(DecisionReply::TriggerTarget(pick));
                }
            }
        }
        RuleFrame::CopyTargets(_) => {
            replies.push(DecisionReply::CopyTargets(CopyTargetChoice::Retain));
        }
        RuleFrame::Checks(check) => match check {
            CheckDecision::CleanupDiscard(d) | CheckDecision::CleanupSelect(d) => {
                let mut hand = d.domain().to_vec();
                rng.shuffle(&mut hand);
                hand.truncate(d.required().min(hand.len()));
                replies.push(DecisionReply::Discard(hand));
            }
            CheckDecision::Legend(frame) => {
                if let Some(conflict) = frame.conflicts().first() {
                    let dom = conflict.domain();
                    if !dom.is_empty() {
                        let keep = dom[rng.next_usize(dom.len())];
                        replies.push(DecisionReply::KeepLegend {
                            conflict: conflict.id(),
                            keep,
                        });
                    }
                }
            }
            CheckDecision::GraveyardOrder(og) => {
                let mut cards = og.domain().to_vec();
                rng.shuffle(&mut cards);
                replies.push(DecisionReply::OrderGraveyard(cards));
            }
            CheckDecision::ReturnCommanders(rc) => {
                if return_commanders_always || rng.next_usize(100) < 90 {
                    replies.push(DecisionReply::ReturnCommanders(rc.domain().to_vec()));
                } else {
                    replies.push(DecisionReply::ReturnCommanders(vec![]));
                }
            }
            CheckDecision::AssignSector(_) => {
                replies.extend((0..3).map(DecisionReply::OptionIndex));
            }
            CheckDecision::BattleProtector(bp) => {
                if let Some(&opp) = bp.domain().first() {
                    replies.push(DecisionReply::OpponentChoice(opp));
                }
            }
        },
        RuleFrame::LibraryTop(lt) => match lt.kind() {
            LibraryChoiceKind::Scry => {
                let mut dom = lt.domain_top_first().to_vec();
                let split = rng.next_usize(dom.len() + 1);
                let bottom = dom.split_off(split);
                replies.push(DecisionReply::LibraryTop(LibraryTopReply::Scry {
                    top_first: dom,
                    bottom_top_first: bottom,
                }));
            }
            LibraryChoiceKind::Surveil => {
                let mut dom = lt.domain_top_first().to_vec();
                let split = rng.next_usize(dom.len() + 1);
                let gy = dom.split_off(split);
                replies.push(DecisionReply::LibraryTop(LibraryTopReply::Surveil {
                    top_first: dom,
                    to_graveyard: gy,
                }));
            }
            LibraryChoiceKind::Search => {
                let picked = lt.eligible_results().first().copied();
                replies.push(DecisionReply::LibraryTop(LibraryTopReply::Search {
                    selected: picked,
                }));
            }
        },
        RuleFrame::OptionalEffect(_) => {
            replies.push(DecisionReply::OptionalEffect(if rng.next_bool() {
                OptionalEffectChoice::Take
            } else {
                OptionalEffectChoice::Decline
            }));
            replies.push(DecisionReply::OptionalEffect(OptionalEffectChoice::Decline));
        }
        RuleFrame::PromptChoice(pf) => match &pf.domain {
            ResolvedPromptDomain::Objects {
                candidates,
                min,
                max,
                ..
            } => {
                let mut cands = candidates.clone();
                rng.shuffle(&mut cands);
                let hi = (*max).min(cands.len());
                let lo = (*min).min(hi);
                let count = if hi > lo {
                    lo + rng.next_usize(hi - lo + 1)
                } else {
                    lo
                };
                cands.truncate(count);
                replies.push(DecisionReply::PromptChoice(PromptChoiceReply::Objects(
                    cands,
                )));
            }
            ResolvedPromptDomain::Players {
                candidates,
                min,
                max,
            } => {
                let mut cands = candidates.clone();
                rng.shuffle(&mut cands);
                let hi = usize::from(*max).min(cands.len());
                let lo = usize::from(*min).min(hi);
                let count = if hi > lo {
                    lo + rng.next_usize(hi - lo + 1)
                } else {
                    lo
                };
                cands.truncate(count);
                replies.push(DecisionReply::PromptChoice(PromptChoiceReply::Players(
                    cands,
                )));
            }
            ResolvedPromptDomain::Options {
                labels, min, max, ..
            } => {
                let hi = usize::from(*max).min(labels.len());
                let lo = usize::from(*min).min(hi);
                let count = if hi > lo {
                    lo + rng.next_usize(hi - lo + 1)
                } else {
                    lo
                };
                let mut idxs: Vec<u8> =
                    (0..u8::try_from(labels.len()).unwrap_or(u8::MAX)).collect();
                rng.shuffle(&mut idxs);
                idxs.truncate(count);
                replies.push(DecisionReply::PromptChoice(PromptChoiceReply::Options(
                    idxs,
                )));
            }
            ResolvedPromptDomain::Number { min, max } => {
                let lo = min.to_usize().unwrap_or(0);
                let hi = max.to_usize().unwrap_or(lo).min(lo.saturating_add(4));
                let pick = lo + rng.next_usize(hi.saturating_sub(lo) + 1);
                replies.push(DecisionReply::PromptChoice(PromptChoiceReply::Number(
                    RulesInteger::from(i64::try_from(pick).unwrap_or(1)),
                )));
            }
            ResolvedPromptDomain::Color { allowed } => {
                let list: Vec<ManaType> = allowed.iter().copied().collect();
                if !list.is_empty() {
                    let pick = list[rng.next_usize(list.len())];
                    replies.push(DecisionReply::PromptChoice(PromptChoiceReply::Color(pick)));
                }
            }
            ResolvedPromptDomain::Targets {
                candidates,
                min,
                max,
            } => {
                let mut cands = candidates.clone();
                rng.shuffle(&mut cands);
                let hi = (*max).min(cands.len());
                let lo = (*min).min(hi);
                let count = if hi > lo {
                    lo + rng.next_usize(hi - lo + 1)
                } else {
                    lo
                };
                cands.truncate(count);
                replies.push(DecisionReply::PromptChoice(PromptChoiceReply::Targets(
                    cands,
                )));
            }
            _ => {}
        },
        RuleFrame::EntryChoice(ec) => match ec.rule() {
            EntryTap::ChooseColor => {
                let colors = [
                    ManaType::White,
                    ManaType::Blue,
                    ManaType::Black,
                    ManaType::Red,
                    ManaType::Green,
                ];
                replies.push(DecisionReply::EntryChoice(EntryChoice::Color(
                    colors[rng.next_usize(colors.len())],
                )));
            }
            EntryTap::ChooseOpponent => {
                let opps: Vec<SeatId> = game
                    .execution()
                    .window()
                    .participants()
                    .iter()
                    .copied()
                    .filter(|&s| s != ec.chooser() && !are_teammates(seat_teams, ec.chooser(), s))
                    .collect();
                if !opps.is_empty() {
                    replies.push(DecisionReply::EntryChoice(EntryChoice::Opponent(
                        opps[rng.next_usize(opps.len())],
                    )));
                }
            }
            _ if !ec.card_names().is_empty() => {
                let idx = rng.next_usize(ec.card_names().len());
                replies.push(DecisionReply::EntryChoice(EntryChoice::CardName(
                    CardNameIndex(idx),
                )));
            }
            _ => {}
        },
        RuleFrame::CounterReplacement(cr) => {
            replies.push(DecisionReply::ApplyCounterDoublersFirst(
                rng.next_usize(cr.doublers() + 1),
            ));
        }
        RuleFrame::ZoneReplacement(zr) => match zr.request() {
            ZoneReplacementRequest::Select { applications } => {
                if !applications.is_empty() {
                    let pick = applications[rng.next_usize(applications.len())];
                    replies.push(DecisionReply::ZoneReplacement(
                        ZoneReplacementReply::Select(pick),
                    ));
                }
            }
            ZoneReplacementRequest::ConfirmOptional { .. } => {
                replies.push(DecisionReply::ZoneReplacement(
                    ZoneReplacementReply::Optional(if rng.next_bool() {
                        ZoneOptionalAnswer::Apply
                    } else {
                        ZoneOptionalAnswer::Decline
                    }),
                ));
            }
            _ => {}
        },
        RuleFrame::ReplacementChooser(rc) => {
            let cands = rc.candidates();
            if !cands.is_empty() {
                replies.push(DecisionReply::ReplacementChooser(
                    cands[rng.next_usize(cands.len())],
                ));
            }
        }
        RuleFrame::TokenDefender(td) => {
            let defs: Vec<TargetRef> = td.defenders().collect();
            if !defs.is_empty() {
                replies.push(DecisionReply::TokenDefender(
                    defs[rng.next_usize(defs.len())],
                ));
            }
        }
        RuleFrame::CastRecovery(_) => {
            replies.push(DecisionReply::CastRecovery(CastRecoveryChoice::Abandon));
        }
        RuleFrame::ResolutionPayment(_) => {
            replies.push(DecisionReply::ResolutionPayment(
                ResolutionPaymentReply::Decline,
            ));
        }
        RuleFrame::ResolutionSelect(rs) => {
            let mut cands = rs.domain().to_vec();
            rng.shuffle(&mut cands);
            cands.truncate(rs.required().min(cands.len()));
            replies.push(DecisionReply::SelectResolution(cands));
        }
        RuleFrame::ResolutionGraveyardOrder(rgo) => {
            let mut cards = rgo.domain().to_vec();
            rng.shuffle(&mut cards);
            replies.push(DecisionReply::OrderResolutionGraveyard(cards));
        }
        RuleFrame::OpponentChoice(oc) => {
            let opps = oc.opponents();
            if !opps.is_empty() {
                replies.push(DecisionReply::OpponentChoice(
                    opps[rng.next_usize(opps.len())],
                ));
            }
        }
        RuleFrame::OptionIndex(oi) => {
            let pick = rng.next_usize(oi.labels().len().max(1));
            replies.push(DecisionReply::OptionIndex(u8::try_from(pick).unwrap_or(0)));
        }
        RuleFrame::DrawReplacement(dr) => match &dr.domain {
            DrawReplacementDomain::Dredge(cards) => {
                let pick = if !cards.is_empty() && rng.next_bool() {
                    Some(cards[rng.next_usize(cards.len())])
                } else {
                    None
                };
                replies.push(DecisionReply::DrawReplacement(
                    DrawReplacementChoice::Dredge(pick),
                ));
            }
            DrawReplacementDomain::Collector(seats) => {
                if let Some(&s) = seats.first() {
                    replies.push(DecisionReply::DrawReplacement(
                        DrawReplacementChoice::Collector(s),
                    ));
                }
            }
            DrawReplacementDomain::OrderSources(sources) => {
                if let Some(&src) = sources.first() {
                    replies.push(DecisionReply::DrawReplacement(
                        DrawReplacementChoice::Source(src),
                    ));
                }
            }
            _ => {
                replies.push(DecisionReply::DrawReplacement(DrawReplacementChoice::Draw));
            }
        },
        RuleFrame::TimestampOrder(ts) => {
            replies.push(DecisionReply::TimestampOrder(
                ts.members().iter().map(|m| m.member).collect(),
            ));
        }
        RuleFrame::ManaColor(mc) => {
            let colors: Vec<ManaType> = mc.colors().iter().copied().collect();
            if !colors.is_empty() {
                let pick = colors[rng.next_usize(colors.len())];
                replies.push(DecisionReply::ManaColor(pick));
            }
        }
        RuleFrame::ResolutionManaColor(rmc) => {
            let colors: Vec<ManaType> = rmc.colors().iter().copied().collect();
            if !colors.is_empty() {
                let pick = colors[rng.next_usize(colors.len())];
                replies.push(DecisionReply::ManaColor(pick));
            }
        }
        RuleFrame::TransformOrder(tr) => {
            replies.push(DecisionReply::TransformOrder(tr.objects().to_vec()));
        }
        _ => {}
    }
    replies
}

fn collect_priority_candidates(
    game: &GameState,
    actor: SeatId,
    rng: &mut SplitMix64,
) -> Vec<GameCommand> {
    let mut candidates = Vec::new();
    let eval = match game.execution().evaluated_characteristics() {
        Ok(ev) => ev,
        Err(_) => return vec![GameCommand::Pass],
    };

    let all_seats: Vec<SeatId> = game.execution().window().participants().to_vec();
    let bf_objects: Vec<ObjectId> = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield)
        .map(|o| o.id())
        .collect();
    let stack_entries: Vec<_> = game
        .execution()
        .window()
        .entries()
        .iter()
        .map(|e| e.id())
        .collect();

    let mut targets: Vec<TargetRef> = Vec::new();
    for &seat in &all_seats {
        targets.push(TargetRef::Player(seat));
    }
    for &id in &bf_objects {
        targets.push(TargetRef::Object(id));
    }
    for &eid in &stack_entries {
        targets.push(TargetRef::Stack(eid));
    }

    // 1. Play lands from hand (sorcery speed: active player, main phase, empty stack)
    let step = game.turn().map(|t| t.position().step);
    let is_main_phase = matches!(step, Some(Step::PrecombatMain | Step::PostcombatMain));
    let is_sorcery_window = is_main_phase
        && game.execution().window().active_player() == actor
        && stack_entries.is_empty();

    if is_sorcery_window {
        for obj in game.execution().window().cards().iter() {
            if obj.zone() == ObjectZone::Hand(actor)
                && eval
                    .get(obj.id())
                    .is_some_and(|c| c.has_type(CardType::Land))
            {
                candidates.push(GameCommand::PlayLand { land: obj.id() });
                break;
            }
        }
    }

    let programs: BTreeMap<CardId, &Program> = game.execution().programs().collect();

    // 2. Cast spells: Command Zone FIRST, then Hand / Exile (so commanders are cast as soon as affordable!)
    let controlled_creatures: Vec<ObjectId> = bf_objects
        .iter()
        .copied()
        .filter(|&id| {
            eval.get(id)
                .is_some_and(|c| c.controller == Some(actor) && c.has_type(CardType::Creature))
        })
        .collect();

    let mut castable_objs: Vec<_> = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|obj| {
            obj.zone() == ObjectZone::Hand(actor)
                || obj.zone() == ObjectZone::Exile
                || (obj.zone() == ObjectZone::Command && obj.owner() == actor)
        })
        .collect();
    // Put Command Zone cards first so commanders are always prioritized when affordable
    castable_objs.sort_by_key(|o| {
        if o.zone() == ObjectZone::Command {
            0u8
        } else {
            1u8
        }
    });

    for obj in castable_objs {
        let Some(cid) = obj.card_id() else {
            continue;
        };
        let Some(&prog) = programs.get(&cid) else {
            continue;
        };
        let Some(chars) = eval.get(obj.id()) else {
            continue;
        };
        if chars.has_type(CardType::Land) {
            continue;
        }
        if !is_sorcery_window && !chars.has_type(CardType::Instant) {
            continue;
        }
        let cmd_tax: i64 = if obj.zone() == ObjectZone::Command {
            game.execution().commander_record(cid).map_or(0, |r| {
                (r.command_zone_casts().to_usize().unwrap_or(0) as i64) * 2
            })
        } else {
            0
        };
        // Cycling in hand
        if obj.zone() == ObjectZone::Hand(actor) {
            for ab in &prog.activated {
                if matches!(
                    ab.source_cost,
                    SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling)
                ) && let Some(mana) = build_mana_payment_for_cost(game, actor, &ab.mana_cost, 0)
                {
                    candidates.push(GameCommand::Cycle {
                        source: obj.id(),
                        ability: ab.id,
                        payment: Some(mana),
                    });
                }
            }
        }

        for extra_gen in [cmd_tax, cmd_tax + 1] {
            let Some(cost) = prog.printed_mana_cost() else {
                break;
            };
            let Some(payment) = build_mana_payment_for_cost(game, actor, cost, extra_gen) else {
                continue;
            };
            if prog.sacrifice_creature_cast_cost {
                for &sac in controlled_creatures.iter().take(2) {
                    candidates.push(GameCommand::CastWithResources {
                        spell: obj.id(),
                        target: None,
                        payment: CastingPayment {
                            mana: Some(payment.clone()),
                            objects: vec![CastResource::SacrificeForSpell(sac)],
                            ..Default::default()
                        },
                    });
                }
            } else if matches!(&prog.kind, ProgramKind::Spell(spell) if spell.body.requires_target())
                || matches!(&prog.kind, ProgramKind::Permanent(perm) if perm.attachment.is_some())
            {
                let mut sampled_targets = targets.clone();
                rng.shuffle(&mut sampled_targets);
                for target in sampled_targets.into_iter().take(4) {
                    candidates.push(GameCommand::CastPaid {
                        spell: obj.id(),
                        target,
                        payment: payment.clone(),
                    });
                }
            } else {
                candidates.push(GameCommand::CastUntargeted {
                    spell: obj.id(),
                    payment: Some(payment.clone()),
                });
            }
            break;
        }
    }

    // 3. Activated abilities on battlefield (including Equip!)
    if is_sorcery_window {
        for &id in &bf_objects {
            let Some(chars) = eval.get(id) else {
                continue;
            };
            if chars.controller != Some(actor) {
                continue;
            }
            for ab in &chars.printed_text.activated {
                let Some(pay) = build_mana_payment_for_cost(game, actor, &ab.mana_cost, 0) else {
                    continue;
                };
                if ab.body.requires_target() {
                    for &target in controlled_creatures.iter().take(2) {
                        candidates.push(GameCommand::ActivateAbility {
                            source: id,
                            ability: ab.id,
                            target: TargetRef::Object(target),
                            payment: Some(pay.clone()),
                        });
                    }
                } else {
                    candidates.push(GameCommand::ActivateUntargetedAbility {
                        source: id,
                        ability: ab.id,
                        payment: Some(pay),
                    });
                }
            }
        }
    }

    // 4. Tap untapped mana sources during PrecombatMain (to fund spells & commanders)
    if step == Some(Step::PrecombatMain) && is_sorcery_window {
        for obj in game.execution().window().cards().iter() {
            if obj.zone() != ObjectZone::Battlefield || obj.controller() != Some(actor) {
                continue;
            }
            if obj.tapped() == Some(true) {
                continue;
            }
            let Some(chars) = eval.get(obj.id()) else {
                continue;
            };
            if let Some(blt) = chars.current_land_subtypes.iter().find_map(|lt| lt.basic()) {
                candidates.push(GameCommand::ActivateMana {
                    source: obj.id(),
                    ability: ManaAbilityRef::BasicLand(blt),
                });
                break;
            }
            if let Some(mana_ab) = chars.printed_text.mana.first() {
                candidates.push(GameCommand::ActivateMana {
                    source: obj.id(),
                    ability: ManaAbilityRef::Printed(mana_ab.id),
                });
                break;
            }
        }
    }

    candidates.push(GameCommand::Pass);
    candidates
}

#[derive(Default)]
struct MpSoakMetrics {
    plies: usize,
    non_pass_actions: usize,
    spells_cast: usize,
    commander_casts: usize,
    return_commander_prompts: usize,
    combat_declarations: usize,
    ended: bool,
}

fn build_100_card_commander_pod(
    vocab: &Arc<CreatureTypeVocabulary>,
    seed_val: u64,
) -> (
    GameContext,
    OpeningSetup,
    BTreeMap<SeatId, BTreeSet<Color>>,
    BTreeSet<CardId>,
) {
    let mut rng = SplitMix64::new(seed_val);
    let seats = vec![P0, P1, P2, P3];
    let mut cards = Vec::with_capacity(400);
    let mut identities: BTreeMap<SeatId, BTreeSet<Color>> = BTreeMap::new();
    let mut commander_cids = BTreeSet::new();
    let mut next_cid = 1u64;

    let spire_prog = compile_spec(vocab, &COMMAND_SPIRE);
    let seal_prog = compile_spec(vocab, &ARCANE_SEAL);
    let solar_prog = compile_spec(vocab, &SOLAR_BAND);

    for (idx, arch) in POD_ARCHETYPES.iter().enumerate() {
        let owner = seats[idx];
        identities.insert(owner, arch.identity.iter().copied().collect());

        // 1 Commander in Command Zone
        let cmd_cid = CardId(next_cid);
        next_cid += 1;
        commander_cids.insert(cmd_cid);
        cards.push(SeedCard {
            card: cmd_cid,
            owner,
            destination: ObjectDestination::Command,
            program: compile_spec(vocab, &arch.commander),
        });

        // 99 library cards: 42 lands (2 Command Spire + 40 basics) + 6 mana rocks + 51 spells
        let basic_progs: Vec<Program> =
            arch.basics.iter().map(|b| compile_spec(vocab, b)).collect();
        let spell_progs: Vec<Program> =
            arch.spells.iter().map(|s| compile_spec(vocab, s)).collect();

        let mut deck_progs: Vec<Program> = Vec::with_capacity(99);
        for _ in 0..4 {
            deck_progs.push(spire_prog.clone());
        }
        for i in 0..38 {
            deck_progs.push(basic_progs[i % basic_progs.len()].clone());
        }
        for _ in 0..3 {
            deck_progs.push(seal_prog.clone());
        }
        for _ in 0..3 {
            deck_progs.push(solar_prog.clone());
        }
        let mut s_idx = 0usize;
        while deck_progs.len() < 99 {
            deck_progs.push(spell_progs[s_idx % spell_progs.len()].clone());
            s_idx += 1;
        }
        rng.shuffle(&mut deck_progs);
        for prog in deck_progs {
            cards.push(SeedCard {
                card: CardId(next_cid),
                owner,
                destination: ObjectDestination::LibraryTop,
                program: prog,
            });
            next_cid += 1;
        }
    }

    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        format!("cmdr-soak-{seed_val}"),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "mp-commander-soak-v1".into(),
        "commander-4p".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let seed = GameSeed::with_uniform_life(
        seats,
        P0,
        cards,
        vec![],
        vec![],
        40.into(),
        CombatRules::UnrestrictedFreeForAll,
        Arc::clone(vocab),
        names,
    );
    let setup = OpeningSetup {
        seed,
        entropy: rng.entropy_tape(4096),
    };
    (context, setup, identities, commander_cids)
}

fn run_commander_pod_soak(
    vocab: &Arc<CreatureTypeVocabulary>,
    seed_val: u64,
    max_plies: usize,
) -> MpSoakMetrics {
    let (context, setup, identities, commander_cids) =
        build_100_card_commander_pod(vocab, seed_val);
    let initial_state = GameState::initialize_commander_opening_with_identities(
        GameId(seed_val.into()),
        context.clone(),
        setup.clone(),
        identities.clone(),
    )
    .expect("initialize 4-player 100-card Commander pod")
    .into_state();

    let mut state = initial_state.clone();
    let mut rng = SplitMix64::new(seed_val ^ 0xA5A5_5A5A_1234_5678);
    let mut transcript: Vec<GameInput> = Vec::with_capacity(max_plies);
    let mut metrics = MpSoakMetrics::default();
    let empty_teams = BTreeMap::new();

    for ply in 0..max_plies {
        if state.conclusion().is_some() {
            break;
        }
        let chosen = if let Some(decision) = state.pending_decision() {
            if matches!(
                decision.frame(),
                RuleFrame::Checks(CheckDecision::ReturnCommanders(_))
            ) {
                metrics.return_commander_prompts += 1;
            }
            if matches!(decision.frame(), RuleFrame::Combat(_)) {
                metrics.combat_declarations += 1;
            }
            let did = decision.id();
            let chooser = decision.chooser();
            let replies =
                build_decision_replies(&state, decision.frame(), &mut rng, &empty_teams, true);
            let mut legal = Vec::new();
            for reply in replies {
                let input = GameInput {
                    basis: state.basis().clone(),
                    actor: chooser,
                    command: GameCommand::Reply {
                        decision: did,
                        choice: reply,
                    },
                };
                match state.advance(input.clone()) {
                    Ok(cand) => legal.push((input, cand)),
                    Err(err) => assert_no_engine_fault(
                        &err,
                        &format!(
                            "cmdr seed={seed_val} ply={ply} frame={:?}",
                            decision.frame()
                        ),
                    ),
                }
            }
            assert!(
                !legal.is_empty(),
                "Commander soak deadlock: no legal reply for seed={seed_val} ply={ply} frame={:?}",
                decision.frame()
            );
            let pick = rng.next_usize(legal.len());
            legal.swap_remove(pick)
        } else {
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                state.execution().window().phase()
            else {
                break;
            };
            let cands = collect_priority_candidates(&state, holder, &mut rng);
            let mut picked = None;
            for cmd in cands {
                let input = GameInput {
                    basis: state.basis().clone(),
                    actor: holder,
                    command: cmd,
                };
                match state.advance(input.clone()) {
                    Ok(cand) => {
                        let is_cmd_cast = match input.command {
                            GameCommand::CastUntargeted { spell, .. }
                            | GameCommand::CastPaid { spell, .. } => state
                                .execution()
                                .window()
                                .cards()
                                .get(spell)
                                .is_some_and(|o| {
                                    o.zone() == ObjectZone::Command
                                        && o.card_id().is_some_and(|c| commander_cids.contains(&c))
                                }),
                            _ => false,
                        };
                        if is_cmd_cast {
                            metrics.commander_casts += 1;
                        }
                        picked = Some((input, cand));
                        break;
                    }
                    Err(err) => assert_no_engine_fault(
                        &err,
                        &format!("cmdr seed={seed_val} ply={ply} priority probe"),
                    ),
                }
            }
            picked.expect("Pass must always be legal when holding priority")
        };

        let (input, cand) = chosen;
        state = cand.into_state();
        if !matches!(input.command, GameCommand::Pass) {
            metrics.non_pass_actions += 1;
        }
        if matches!(
            input.command,
            GameCommand::CastUntargeted { .. }
                | GameCommand::CastPaid { .. }
                | GameCommand::CastWithResources { .. }
        ) {
            metrics.spells_cast += 1;
        }
        transcript.push(input);
        metrics.plies += 1;
    }

    // 100% Deterministic Replay Equivalence
    let mut replay = GameState::initialize_commander_opening_with_identities(
        GameId(seed_val.into()),
        context,
        setup,
        identities,
    )
    .expect("re-init commander replay")
    .into_state();
    assert_eq!(replay, initial_state);
    for (idx, inp) in transcript.into_iter().enumerate() {
        replay = replay
            .advance(inp)
            .unwrap_or_else(|e| panic!("Commander replay failed at ply {idx}: {e:?}"))
            .into_state();
    }
    assert_eq!(
        replay, state,
        "Commander replay diverged for seed={seed_val}"
    );
    metrics.ended = state.conclusion().is_some();
    metrics
}

fn run_two_headed_giant_soak(
    vocab: &Arc<CreatureTypeVocabulary>,
    seed_val: u64,
    max_plies: usize,
) -> MpSoakMetrics {
    let mut rng = SplitMix64::new(seed_val);
    let seats = vec![P0, P1, P2, P3];
    let seat_teams = BTreeMap::from([
        (P0, TeamId(0)),
        (P1, TeamId(0)),
        (P2, TeamId(1)),
        (P3, TeamId(1)),
    ]);

    let mut cards = Vec::new();
    let mut next_cid = 1u64;
    for (idx, arch) in POD_ARCHETYPES.iter().enumerate() {
        let owner = seats[idx];
        let basic_progs: Vec<Program> =
            arch.basics.iter().map(|b| compile_spec(vocab, b)).collect();
        let spell_progs: Vec<Program> =
            arch.spells.iter().map(|s| compile_spec(vocab, s)).collect();
        let mut deck_progs: Vec<Program> = Vec::with_capacity(40);
        for i in 0..18 {
            deck_progs.push(basic_progs[i % basic_progs.len()].clone());
        }
        for i in 0..22 {
            deck_progs.push(spell_progs[i % spell_progs.len()].clone());
        }
        rng.shuffle(&mut deck_progs);
        for prog in deck_progs {
            cards.push(SeedCard {
                card: CardId(next_cid),
                owner,
                destination: ObjectDestination::LibraryTop,
                program: prog,
            });
            next_cid += 1;
        }
    }

    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        format!("2hg-soak-{seed_val}"),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "mp-2hg-soak-v1".into(),
        "two-headed-giant".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let mut seed = GameSeed::with_uniform_life(
        seats,
        P0,
        cards,
        vec![],
        vec![],
        30.into(),
        CombatRules::UnrestrictedFreeForAll,
        Arc::clone(vocab),
        names,
    );
    seed.table_variant = TableVariant::TwoHeadedGiant;
    seed.seat_teams = seat_teams.clone();
    let setup = OpeningSetup {
        seed,
        entropy: rng.entropy_tape(4096),
    };

    let initial_state =
        GameState::initialize_opening(GameId(seed_val.into()), context.clone(), setup.clone())
            .expect("init 2HG opening soak game")
            .into_state();

    let mut state = initial_state.clone();
    let mut transcript = Vec::with_capacity(max_plies);
    let mut metrics = MpSoakMetrics::default();

    for ply in 0..max_plies {
        // Assert shared team life total invariant on EVERY ply (CR 810.6)!
        let l0 = state.execution().life_total(P0).cloned();
        let l1 = state.execution().life_total(P1).cloned();
        let l2 = state.execution().life_total(P2).cloned();
        let l3 = state.execution().life_total(P3).cloned();
        assert_eq!(
            l0, l1,
            "2HG CR 810.6 Team 0 shared life desync at seed={seed_val} ply={ply}: P0={l0:?} P1={l1:?}"
        );
        assert_eq!(
            l2, l3,
            "2HG CR 810.6 Team 1 shared life desync at seed={seed_val} ply={ply}: P2={l2:?} P3={l3:?}"
        );

        if state.conclusion().is_some() {
            break;
        }

        let chosen = if let Some(decision) = state.pending_decision() {
            if matches!(decision.frame(), RuleFrame::Combat(_)) {
                metrics.combat_declarations += 1;
            }
            let did = decision.id();
            let chooser = decision.chooser();
            let replies =
                build_decision_replies(&state, decision.frame(), &mut rng, &seat_teams, true);
            let mut legal = Vec::new();
            for reply in replies {
                let input = GameInput {
                    basis: state.basis().clone(),
                    actor: chooser,
                    command: GameCommand::Reply {
                        decision: did,
                        choice: reply,
                    },
                };
                match state.advance(input.clone()) {
                    Ok(cand) => legal.push((input, cand)),
                    Err(err) => assert_no_engine_fault(
                        &err,
                        &format!("2hg seed={seed_val} ply={ply} frame={:?}", decision.frame()),
                    ),
                }
            }
            assert!(
                !legal.is_empty(),
                "2HG soak deadlock: no legal reply for seed={seed_val} ply={ply} frame={:?}",
                decision.frame()
            );
            let pick = rng.next_usize(legal.len());
            legal.swap_remove(pick)
        } else {
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                state.execution().window().phase()
            else {
                break;
            };
            let cands = collect_priority_candidates(&state, holder, &mut rng);
            let mut picked = None;
            for cmd in cands {
                let input = GameInput {
                    basis: state.basis().clone(),
                    actor: holder,
                    command: cmd,
                };
                match state.advance(input.clone()) {
                    Ok(cand) => {
                        picked = Some((input, cand));
                        break;
                    }
                    Err(err) => assert_no_engine_fault(
                        &err,
                        &format!("2hg seed={seed_val} ply={ply} priority probe"),
                    ),
                }
            }
            picked.expect("Pass must always be legal when holding priority")
        };

        let (input, cand) = chosen;
        state = cand.into_state();
        if !matches!(input.command, GameCommand::Pass) {
            metrics.non_pass_actions += 1;
        }
        if matches!(
            input.command,
            GameCommand::CastUntargeted { .. }
                | GameCommand::CastPaid { .. }
                | GameCommand::CastWithResources { .. }
        ) {
            metrics.spells_cast += 1;
        }
        transcript.push(input);
        metrics.plies += 1;
    }

    // 100% Deterministic Replay Equivalence
    let mut replay = GameState::initialize_opening(GameId(seed_val.into()), context, setup)
        .expect("re-init 2HG replay")
        .into_state();
    assert_eq!(replay, initial_state);
    for (idx, inp) in transcript.into_iter().enumerate() {
        replay = replay
            .advance(inp)
            .unwrap_or_else(|e| panic!("2HG replay failed at ply {idx}: {e:?}"))
            .into_state();
    }
    assert_eq!(replay, state, "2HG replay diverged for seed={seed_val}");
    metrics.ended = state.conclusion().is_some();
    metrics
}

fn pass_priority(game: &GameState) -> GameState {
    let WindowPhase::Priority(PriorityPhase::Ready { holder }) = game.execution().window().phase()
    else {
        panic!(
            "expected PriorityPhase::Ready, got {:?}",
            game.execution().window().phase()
        );
    };
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor: holder,
        command: GameCommand::Pass,
    })
    .expect("pass priority")
    .into_state()
}

fn spend(mana: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: mana
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: RulesInteger::from(amount),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    }
}

fn find_card(game: &GameState, cid: CardId) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(cid)
        .unwrap_or_else(|| panic!("missing card {cid:?}"))
}

// ---------------------------------------------------------------------------
// Soak Tests
// ---------------------------------------------------------------------------

#[test]
fn soak_real_4p_100card_commander_pods_with_command_zone_and_replay() {
    with_large_stack(|| {
        let vocab = mp_vocab();
        let mut total_plies = 0usize;
        let mut total_spells = 0usize;
        let mut total_cmd_casts = 0usize;
        let mut total_combat = 0usize;
        for seed in 1u64..=2 {
            let m = run_commander_pod_soak(&vocab, 50_000 + seed, 420);
            assert!(
                m.plies >= 40 || m.ended,
                "4P Commander pod seed={seed} stalled early ({} plies)",
                m.plies
            );
            total_plies += m.plies;
            total_spells += m.spells_cast;
            total_cmd_casts += m.commander_casts;
            total_combat += m.combat_declarations;
        }
        eprintln!(
            "[mp soak 4p-100card-commander] 2 pods: plies={total_plies}, spells={total_spells}, cmd_casts={total_cmd_casts}, combat={total_combat}"
        );
        assert!(
            total_plies >= 700,
            "Expected >= 700 plies, got {total_plies}"
        );
        assert!(
            total_spells >= 8,
            "Expected >= 8 spells cast, got {total_spells}"
        );
        assert!(
            total_cmd_casts >= 1,
            "Expected commanders actually cast from Command Zone, got {total_cmd_casts}"
        );
    });
}

#[test]
fn soak_two_headed_giant_matches_shared_life_team_opponents_and_replay() {
    with_large_stack(|| {
        let vocab = mp_vocab();
        let mut total_plies = 0usize;
        let mut total_spells = 0usize;
        let mut total_combat = 0usize;
        for seed in 1u64..=2 {
            let m = run_two_headed_giant_soak(&vocab, 60_000 + seed, 420);
            assert!(
                m.plies >= 40 || m.ended,
                "2HG match seed={seed} stalled early ({} plies)",
                m.plies
            );
            total_plies += m.plies;
            total_spells += m.spells_cast;
            total_combat += m.combat_declarations;
        }
        eprintln!(
            "[mp soak 2hg] 2 matches: plies={total_plies}, spells={total_spells}, combat={total_combat}"
        );
        assert!(
            total_plies >= 700,
            "Expected >= 700 2HG plies, got {total_plies}"
        );
        assert!(
            total_spells >= 8,
            "Expected >= 8 2HG spells cast, got {total_spells}"
        );
    });
}

// ---------------------------------------------------------------------------
// Targeted CR Multiplayer / Commander / 2HG Regression Tests
// ---------------------------------------------------------------------------

#[test]
fn two_headed_giant_opponents_exclude_teammate_in_combat_targeting_statics_and_blocks() {
    with_large_stack(|| {
        let vocab = mp_vocab();
        let names = Arc::new(NameRules::literal_names());
        let seat_teams = BTreeMap::from([
            (P0, TeamId(0)),
            (P1, TeamId(0)),
            (P2, TeamId(1)),
            (P3, TeamId(1)),
        ]);

        let bear_p = compile_spec(
            &vocab,
            &CardSpec {
                name: "Test Bear",
                type_line: "Creature \u{2014} Bear",
                mana_cost: Some("{1}{G}"),
                pt: Some(("2", "2")),
                oracle_text: "Haste",
            },
        );
        let dread_curse_p = compile_spec(
            &vocab,
            &CardSpec {
                name: "Dread Curse",
                type_line: "Enchantment",
                mana_cost: Some("{2}{B}"),
                pt: None,
                oracle_text: "Creatures your opponents control get -1/-1.",
            },
        );
        let siphon_p = compile_spec(
            &vocab,
            &CardSpec {
                name: "Siphon Tide",
                type_line: "Sorcery",
                mana_cost: Some("{1}{B}"),
                pt: None,
                oracle_text: "Each opponent loses 2 life.",
            },
        );
        let target_opp_p = compile_spec(
            &vocab,
            &CardSpec {
                name: "Mind Poke",
                type_line: "Sorcery",
                mana_cost: Some("{B}"),
                pt: None,
                oracle_text: "Target opponent loses 2 life.",
            },
        );

        let cards = vec![
            // P0 (Team 0) controls attacker (CardId 1), Dread Curse (CardId 2), Siphon Tide (CardId 6), Mind Poke (CardId 7)
            SeedCard {
                card: CardId(1),
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: bear_p.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: dread_curse_p,
            },
            // P1 (Team 0 teammate!) controls a 2/2 Bear (CardId 3)
            SeedCard {
                card: CardId(3),
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear_p.clone(),
            },
            // P2 (Team 1 opponent) controls a 2/2 Bear (CardId 4)
            SeedCard {
                card: CardId(4),
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: bear_p.clone(),
            },
            // P3 (Team 1 opponent) controls a 2/2 Bear (CardId 5)
            SeedCard {
                card: CardId(5),
                owner: P3,
                destination: ObjectDestination::Battlefield { controller: P3 },
                program: bear_p,
            },
            SeedCard {
                card: CardId(6),
                owner: P0,
                destination: ObjectDestination::Hand,
                program: siphon_p,
            },
            SeedCard {
                card: CardId(7),
                owner: P0,
                destination: ObjectDestination::Hand,
                program: target_opp_p,
            },
        ];

        let mut seed = GameSeed::with_uniform_life(
            vec![P0, P1, P2, P3],
            P0,
            cards,
            vec![CardId(1), CardId(2), CardId(3), CardId(4), CardId(5)],
            vec![FloatingMana {
                player: P0,
                mana_type: ManaType::Black,
                amount: 6.into(),
            }],
            30.into(),
            CombatRules::UnrestrictedFreeForAll,
            Arc::clone(&vocab),
            Arc::clone(&names),
        );
        seed.table_variant = TableVariant::TwoHeadedGiant;
        seed.seat_teams = seat_teams;

        let context = GameContext::new(
            "2hg-rules".into(),
            vocab.rules_revision().into(),
            "0000000000000000000000000000000000000000000000000000000000000000".into(),
            "mp-2hg-rules".into(),
            "2hg".into(),
            vocab.id(),
            names.id(),
        )
        .expect("context");

        let mut game = GameState::initialize_scheduled(
            GameId(9901u64.into()),
            context,
            seed,
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        )
        .expect("init 2hg")
        .into_state();

        // 1. Static debuff ("Creatures your opponents control get -1/-1"):
        //    Teammate P1's Bear MUST stay 2/2; opponents P2 & P3's Bears MUST be 1/1!
        let eval = game.execution().evaluated_characteristics().expect("eval");
        let p1_bear = eval.get(find_card(&game, CardId(3))).expect("p1 bear");
        let p2_bear = eval.get(find_card(&game, CardId(4))).expect("p2 bear");
        let p3_bear = eval.get(find_card(&game, CardId(5))).expect("p3 bear");
        assert_eq!(
            p1_bear
                .power_toughness
                .as_ref()
                .map(|pt| (&pt.derived.power, &pt.derived.toughness)),
            Some((&RulesInteger::from(2), &RulesInteger::from(2))),
            "CR 102.2/805.2: teammate P1's creature must NOT get -1/-1 from P0's opponent-only static!"
        );
        assert_eq!(
            p2_bear
                .power_toughness
                .as_ref()
                .map(|pt| (&pt.derived.power, &pt.derived.toughness)),
            Some((&RulesInteger::from(1), &RulesInteger::from(1))),
            "Opponent P2's creature must get -1/-1"
        );
        assert_eq!(
            p3_bear
                .power_toughness
                .as_ref()
                .map(|pt| (&pt.derived.power, &pt.derived.toughness)),
            Some((&RulesInteger::from(1), &RulesInteger::from(1))),
            "Opponent P3's creature must get -1/-1"
        );

        // 2. "Target opponent loses 2 life" MUST reject targeting teammate P1!
        let mind_poke = find_card(&game, CardId(7));
        let bad_target_res = game.advance(GameInput {
            basis: game.basis().clone(),
            actor: P0,
            command: GameCommand::CastPaid {
                spell: mind_poke,
                target: TargetRef::Player(P1),
                payment: spend(&[(ManaType::Black, 1)]),
            },
        });
        assert!(
            bad_target_res.is_err(),
            "CR 102.2/805.2: 'Target opponent' must reject targeting teammate P1!"
        );

        // 3. "Each opponent loses 2 life" hits P2 + P3 => Team 1 loses 4 shared life (30 -> 26),
        //    while Team 0 (P0 + P1) remains untouched at 30!
        let siphon = find_card(&game, CardId(6));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: siphon,
                    payment: Some(spend(&[(ManaType::Black, 2)])),
                },
            })
            .expect("cast siphon")
            .into_state();
        for _ in 0..8 {
            if game.execution().window().entries().is_empty() {
                break;
            }
            game = pass_priority(&game);
        }
        assert_eq!(game.execution().life_total(P0).cloned(), Some(30.into()));
        assert_eq!(game.execution().life_total(P1).cloned(), Some(30.into()));
        assert_eq!(
            game.execution().life_total(P2).cloned(),
            Some(26.into()),
            "CR 810.9a: Each opponent loses 2 hits both Team 1 heads for 4 total shared life loss"
        );
        assert_eq!(game.execution().life_total(P3).cloned(), Some(26.into()));

        // 4. Advance to Declare Attackers: P0's offered defenders MUST be [P2, P3] (NEVER P1!).
        for _ in 0..20 {
            if let Some(dec) = game.pending_decision()
                && matches!(dec.frame(), RuleFrame::Combat(CombatDecision::Attackers(_)))
            {
                break;
            }
            game = pass_priority(&game);
        }
        let atk_dec = game.pending_decision().expect("declare attackers decision");
        let RuleFrame::Combat(CombatDecision::Attackers(atk_frame)) = atk_dec.frame() else {
            panic!("expected AttackersDecision");
        };
        assert!(
            !atk_frame.defenders().contains(&P1),
            "CR 805.2/810.7a: teammate P1 must NEVER be an eligible defender!"
        );
        assert_eq!(atk_frame.defenders(), &[P2, P3]);

        // 5. P0 attacks P2 with CardId(1). Under CR 810.7b, teammate P3 MUST ALSO be able to block it!
        let p0_bear = find_card(&game, CardId(1));
        let atk_did = atk_dec.id();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: atk_did,
                    choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: p0_bear,
                        defender: P2,
                        defending_planeswalker: None,
                    }]),
                },
            })
            .expect("declare attacker against P2")
            .into_state();

        // Under CR 805.10 / 810.7, teammate P1 declares attackers simultaneously in the same
        // Declare Attackers step. P1's offered defenders must also exclude teammate P0.
        let p1_atk_dec = game
            .pending_decision()
            .expect("CR 805.10: teammate P1 must receive simultaneous DeclareAttackers decision");
        assert_eq!(p1_atk_dec.chooser(), P1);
        let RuleFrame::Combat(CombatDecision::Attackers(p1_atk_frame)) = p1_atk_dec.frame() else {
            panic!("expected AttackersDecision for P1");
        };
        assert!(!p1_atk_frame.defenders().contains(&P0));
        assert_eq!(p1_atk_frame.defenders(), &[P2, P3]);
        let p1_atk_did = p1_atk_dec.id();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P1,
                command: GameCommand::Reply {
                    decision: p1_atk_did,
                    choice: DecisionReply::DeclareAttackers(vec![]),
                },
            })
            .expect("P1 declines to attack")
            .into_state();

        // Advance to Declare Blockers
        for _ in 0..12 {
            if let Some(dec) = game.pending_decision()
                && matches!(dec.frame(), RuleFrame::Combat(CombatDecision::Blockers(_)))
            {
                break;
            }
            game = pass_priority(&game);
        }
        // P2 declines to block; then P3 (teammate on Team 1!) MUST get a BlockersDecision and block p0_bear!
        let p2_blk_dec = game.pending_decision().expect("P2 blockers decision");
        assert_eq!(p2_blk_dec.chooser(), P2);
        let p2_did = p2_blk_dec.id();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P2,
                command: GameCommand::Reply {
                    decision: p2_did,
                    choice: DecisionReply::DeclareBlockers(vec![]),
                },
            })
            .expect("P2 declines block")
            .into_state();

        let p3_blk_dec = game
            .pending_decision()
            .expect("CR 810.7b: Team 1 teammate P3 must receive BlockersDecision for attacker targeting P2!");
        assert_eq!(p3_blk_dec.chooser(), P3);
        let p3_did = p3_blk_dec.id();
        let p3_bear_id = find_card(&game, CardId(5));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P3,
                command: GameCommand::Reply {
                    decision: p3_did,
                    choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                        blocker: p3_bear_id,
                        attacker: p0_bear,
                    }]),
                },
            })
            .expect("CR 810.7b: teammate P3 must legally block creature attacking P2!")
            .into_state();

        // Verify attacker is marked blocked (so Team 1 takes 0 combat damage!)
        let combat = game.execution().combat().expect("active combat");
        assert_eq!(
            combat.attacker(p0_bear).expect("attacker").block_status(),
            spellwake_engine::combat::BlockStatus::Blocked
        );
    });
}

#[test]
fn commander_tax_and_return_commanders_across_destroy_and_exile() {
    with_large_stack(|| {
        let vocab = mp_vocab();
        let names = Arc::new(NameRules::literal_names());
        let cmdr_p = compile_spec(
            &vocab,
            &CardSpec {
                name: "Test Commander",
                type_line: "Legendary Creature \u{2014} Human Knight",
                mana_cost: Some("{1}{W}"),
                pt: Some(("2", "2")),
                oracle_text: "",
            },
        );
        let murder_p = compile_spec(
            &vocab,
            &CardSpec {
                name: "Kill Spell",
                type_line: "Instant",
                mana_cost: Some("{B}"),
                pt: None,
                oracle_text: "Destroy target creature.",
            },
        );
        let exile_p = compile_spec(
            &vocab,
            &CardSpec {
                name: "Exile Spell",
                type_line: "Instant",
                mana_cost: Some("{W}"),
                pt: None,
                oracle_text: "Exile target creature.",
            },
        );

        let cards = vec![
            SeedCard {
                card: CardId(1),
                owner: P0,
                destination: ObjectDestination::Command,
                program: cmdr_p,
            },
            SeedCard {
                card: CardId(2),
                owner: P1,
                destination: ObjectDestination::Hand,
                program: murder_p,
            },
            SeedCard {
                card: CardId(3),
                owner: P1,
                destination: ObjectDestination::Hand,
                program: exile_p,
            },
        ];

        let seed = GameSeed::with_uniform_life(
            vec![P0, P1, P2, P3],
            P0,
            cards,
            vec![],
            vec![
                FloatingMana {
                    player: P0,
                    mana_type: ManaType::White,
                    amount: 15.into(),
                },
                FloatingMana {
                    player: P1,
                    mana_type: ManaType::Black,
                    amount: 5.into(),
                },
                FloatingMana {
                    player: P1,
                    mana_type: ManaType::White,
                    amount: 5.into(),
                },
            ],
            40.into(),
            CombatRules::UnrestrictedFreeForAll,
            Arc::clone(&vocab),
            Arc::clone(&names),
        );
        let context = GameContext::new(
            "cmdr-tax".into(),
            vocab.rules_revision().into(),
            "0000000000000000000000000000000000000000000000000000000000000000".into(),
            "cmdr-tax".into(),
            "commander".into(),
            vocab.id(),
            names.id(),
        )
        .expect("context");

        let mut game = GameState::initialize_scheduled(
            GameId(9902u64.into()),
            context,
            seed,
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        )
        .expect("init")
        .into_state();
        game.designate_commanders(BTreeSet::from([CardId(1)]));

        // 1st cast from Command Zone: costs {1}{W} (0 tax)
        let cmdr_obj = find_card(&game, CardId(1));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: cmdr_obj,
                    payment: Some(spend(&[(ManaType::White, 2)])),
                },
            })
            .expect("1st commander cast")
            .into_state();
        for _ in 0..8 {
            if game.execution().window().entries().is_empty() {
                break;
            }
            game = pass_priority(&game);
        }
        let cmdr_bf = find_card(&game, CardId(1));
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(cmdr_bf)
                .unwrap()
                .zone(),
            ObjectZone::Battlefield
        );
        assert_eq!(
            game.execution()
                .commander_record(CardId(1))
                .unwrap()
                .command_zone_casts(),
            &RulesInteger::from(1)
        );

        // P0 passes -> P1 destroys commander -> ReturnCommanders SBA -> P0 returns to Command Zone
        game = pass_priority(&game);
        let murder = find_card(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: murder,
                    target: TargetRef::Object(cmdr_bf),
                    payment: spend(&[(ManaType::Black, 1)]),
                },
            })
            .expect("cast destroy")
            .into_state();
        for _ in 0..10 {
            if game.pending_decision().is_some() {
                break;
            }
            game = pass_priority(&game);
        }
        let rc_dec = game
            .pending_decision()
            .expect("ReturnCommanders SBA after destroy");
        let RuleFrame::Checks(CheckDecision::ReturnCommanders(rc_frame)) = rc_dec.frame() else {
            panic!("expected ReturnCommanders, got {:?}", rc_dec.frame());
        };
        let rc_did = rc_dec.id();
        let rc_objs = rc_frame.domain().to_vec();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: rc_did,
                    choice: DecisionReply::ReturnCommanders(rc_objs),
                },
            })
            .expect("return commander to command zone")
            .into_state();
        let cmdr_cz2 = find_card(&game, CardId(1));
        assert_eq!(
            game.execution()
                .window()
                .cards()
                .get(cmdr_cz2)
                .unwrap()
                .zone(),
            ObjectZone::Command
        );

        // 2nd cast from Command Zone: paying {1}{W} (2 mana) MUST FAIL (needs {3}{W} = 4 mana)!
        let underpaid = game.advance(GameInput {
            basis: game.basis().clone(),
            actor: P0,
            command: GameCommand::CastUntargeted {
                spell: cmdr_cz2,
                payment: Some(spend(&[(ManaType::White, 2)])),
            },
        });
        assert!(
            underpaid.is_err(),
            "CR 903.8: 2nd cast must enforce +{{2}} commander tax"
        );

        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: cmdr_cz2,
                    payment: Some(spend(&[(ManaType::White, 4)])),
                },
            })
            .expect("2nd commander cast with +2 tax")
            .into_state();
        for _ in 0..8 {
            if game.execution().window().entries().is_empty() {
                break;
            }
            game = pass_priority(&game);
        }
        let cmdr_bf2 = find_card(&game, CardId(1));
        assert_eq!(
            game.execution()
                .commander_record(CardId(1))
                .unwrap()
                .command_zone_casts(),
            &RulesInteger::from(2)
        );

        // P0 passes -> P1 exiles commander -> ReturnCommanders SBA -> return -> 3rd cast costs {5}{W} (6 mana)
        game = pass_priority(&game);
        let exile = find_card(&game, CardId(3));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: exile,
                    target: TargetRef::Object(cmdr_bf2),
                    payment: spend(&[(ManaType::White, 1)]),
                },
            })
            .expect("cast exile")
            .into_state();
        for _ in 0..10 {
            if game.pending_decision().is_some() {
                break;
            }
            game = pass_priority(&game);
        }
        let rc2_dec = game
            .pending_decision()
            .expect("ReturnCommanders SBA after exile");
        let RuleFrame::Checks(CheckDecision::ReturnCommanders(rc2_frame)) = rc2_dec.frame() else {
            panic!("expected ReturnCommanders after exile");
        };
        let rc2_did = rc2_dec.id();
        let rc2_objs = rc2_frame.domain().to_vec();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: rc2_did,
                    choice: DecisionReply::ReturnCommanders(rc2_objs),
                },
            })
            .expect("return exiled commander")
            .into_state();
        let cmdr_cz3 = find_card(&game, CardId(1));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: cmdr_cz3,
                    payment: Some(spend(&[(ManaType::White, 6)])),
                },
            })
            .expect("3rd commander cast with +4 tax")
            .into_state();
        assert_eq!(
            game.execution()
                .commander_record(CardId(1))
                .unwrap()
                .command_zone_casts(),
            &RulesInteger::from(3)
        );
    });
}

#[test]
fn commander_21_combat_damage_eliminates_seat_and_remaining_three_continue() {
    with_large_stack(|| {
        let vocab = mp_vocab();
        let names = Arc::new(NameRules::literal_names());
        let titan_cmdr = compile_spec(
            &vocab,
            &CardSpec {
                name: "Titan Warlord",
                type_line: "Legendary Creature \u{2014} Giant Warrior",
                mana_cost: Some("{4}{R}{R}"),
                pt: Some(("21", "21")),
                oracle_text: "Haste",
            },
        );
        let bear_p = compile_spec(
            &vocab,
            &CardSpec {
                name: "Bystander Bear",
                type_line: "Creature \u{2014} Bear",
                mana_cost: Some("{1}{G}"),
                pt: Some(("2", "2")),
                oracle_text: "",
            },
        );
        let cards = vec![
            SeedCard {
                card: CardId(1),
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: titan_cmdr,
            },
            SeedCard {
                card: CardId(2),
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear_p,
            },
        ];
        let seed = GameSeed::with_uniform_life(
            vec![P0, P1, P2, P3],
            P0,
            cards,
            vec![CardId(1), CardId(2)],
            vec![],
            40.into(),
            CombatRules::UnrestrictedFreeForAll,
            Arc::clone(&vocab),
            Arc::clone(&names),
        );
        let context = GameContext::new(
            "cmdr-21-dmg".into(),
            vocab.rules_revision().into(),
            "0000000000000000000000000000000000000000000000000000000000000000".into(),
            "cmdr-21-dmg".into(),
            "commander".into(),
            vocab.id(),
            names.id(),
        )
        .expect("context");

        let mut game = GameState::initialize_scheduled(
            GameId(9903u64.into()),
            context,
            seed,
            TurnStart {
                number: 1,
                step: Step::BeginningCombat,
            },
        )
        .expect("init")
        .into_state();
        game.designate_commanders(BTreeSet::from([CardId(1)]));

        // Pass to Declare Attackers
        for _ in 0..8 {
            if game.pending_decision().is_some() {
                break;
            }
            game = pass_priority(&game);
        }
        let atk_dec = game.pending_decision().expect("declare attackers");
        let atk_did = atk_dec.id();
        let titan_id = find_card(&game, CardId(1));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: atk_did,
                    choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: titan_id,
                        defender: P1,
                        defending_planeswalker: None,
                    }]),
                },
            })
            .expect("attack P1 with 21/21 commander")
            .into_state();

        // Advance to P1 blockers and decline to block
        for _ in 0..10 {
            if let Some(dec) = game.pending_decision()
                && matches!(dec.frame(), RuleFrame::Combat(CombatDecision::Blockers(_)))
            {
                break;
            }
            game = pass_priority(&game);
        }
        let blk_dec = game.pending_decision().expect("P1 blockers");
        let blk_did = blk_dec.id();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P1,
                command: GameCommand::Reply {
                    decision: blk_did,
                    choice: DecisionReply::DeclareBlockers(vec![]),
                },
            })
            .expect("P1 no blocks")
            .into_state();

        // Advance through Combat Damage -> P1 takes 21 commander combat damage (at 19 life, still > 0!)
        // and MUST be eliminated by CR 903.10a while P0, P2, P3 continue!
        for _ in 0..12 {
            if !game.execution().window().participants().contains(&P1) {
                break;
            }
            game = pass_priority(&game);
        }
        assert!(
            game.conclusion().is_none(),
            "3 players still remain after P1 dies to 21 commander damage!"
        );
        assert_eq!(
            game.execution().window().participants(),
            &[P0, P2, P3],
            "CR 903.10a: P1 must be eliminated at 19 life after 21 commander combat damage!"
        );
        // P1's Bear must have left the game (CR 800.4a)
        assert!(
            game.execution()
                .window()
                .cards()
                .current_identity(CardId(2))
                .is_none(),
            "CR 800.4a: eliminated player P1's permanents must leave the game"
        );
        // Remaining 3 players continue priority cleanly
        game = pass_priority(&game);
        assert!(game.conclusion().is_none());
    });
}

#[test]
fn four_player_concession_mid_turn_preserves_remaining_table() {
    with_large_stack(|| {
        let vocab = mp_vocab();
        let names = Arc::new(NameRules::literal_names());
        let bear_p = compile_spec(
            &vocab,
            &CardSpec {
                name: "Table Bear",
                type_line: "Creature \u{2014} Bear",
                mana_cost: Some("{1}{G}"),
                pt: Some(("2", "2")),
                oracle_text: "",
            },
        );
        let bolt_p = compile_spec(
            &vocab,
            &CardSpec {
                name: "Table Bolt",
                type_line: "Instant",
                mana_cost: Some("{R}"),
                pt: None,
                oracle_text: "Table Bolt deals 3 damage to any target.",
            },
        );
        let cards = vec![
            SeedCard {
                card: CardId(1),
                owner: P1,
                destination: ObjectDestination::Battlefield { controller: P1 },
                program: bear_p,
            },
            SeedCard {
                card: CardId(2),
                owner: P1,
                destination: ObjectDestination::Hand,
                program: bolt_p,
            },
        ];
        let seed = GameSeed::with_uniform_life(
            vec![P0, P1, P2, P3],
            P0,
            cards,
            vec![CardId(1)],
            vec![FloatingMana {
                player: P1,
                mana_type: ManaType::Red,
                amount: 2.into(),
            }],
            40.into(),
            CombatRules::UnrestrictedFreeForAll,
            Arc::clone(&vocab),
            Arc::clone(&names),
        );
        let context = GameContext::new(
            "mp-concede".into(),
            vocab.rules_revision().into(),
            "0000000000000000000000000000000000000000000000000000000000000000".into(),
            "mp-concede".into(),
            "ffa".into(),
            vocab.id(),
            names.id(),
        )
        .expect("context");

        let mut game = GameState::initialize_scheduled(
            GameId(9904u64.into()),
            context,
            seed,
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        )
        .expect("init")
        .into_state();

        // P0 passes -> P1 casts Table Bolt targeting P2 -> P1 immediately concedes while Bolt is on stack!
        game = pass_priority(&game);
        let bolt = find_card(&game, CardId(2));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P1,
                command: GameCommand::CastPaid {
                    spell: bolt,
                    target: TargetRef::Player(P2),
                    payment: spend(&[(ManaType::Red, 1)]),
                },
            })
            .expect("P1 casts bolt")
            .into_state();
        assert_eq!(game.execution().window().entries().len(), 1);

        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P1,
                command: GameCommand::Concede,
            })
            .expect("P1 concedes in 4P pod")
            .into_state();

        // CR 800.4a: P1's battlefield Bear AND P1's stack spell cease to exist; P2 stays at 40 life!
        assert!(
            game.conclusion().is_none(),
            "3 players remain after P1 concedes"
        );
        assert_eq!(game.execution().window().participants(), &[P0, P2, P3]);
        assert!(
            game.execution().window().entries().is_empty(),
            "CR 800.4a: conceding player's spell on the stack must leave the game"
        );
        assert!(
            game.execution()
                .window()
                .cards()
                .current_identity(CardId(1))
                .is_none(),
            "CR 800.4a: conceding player's permanent must leave the game"
        );
        assert_eq!(game.execution().life_total(P2).cloned(), Some(40.into()));
    });
}

#[test]
fn two_headed_giant_each_other_player_hits_teammate_and_cross_team_blocker_cap_enforced() {
    with_large_stack(|| {
        let vocab = mp_vocab();
        let names = Arc::new(NameRules::literal_names());

        let pulse_p = compile_spec(
            &vocab,
            &CardSpec {
                name: "Table Pulse",
                type_line: "Sorcery",
                mana_cost: Some("{B}"),
                pt: None,
                oracle_text: "Each other player loses 2 life.",
            },
        );
        let stalker_p = compile_spec(
            &vocab,
            &CardSpec {
                name: "Lone Stalker",
                type_line: "Creature \u{2014} Rogue",
                mana_cost: Some("{1}{G}"),
                pt: Some(("3", "3")),
                oracle_text: "Haste\nLone Stalker can't be blocked by more than one creature.",
            },
        );
        let guard_p = compile_spec(
            &vocab,
            &CardSpec {
                name: "Team Guard",
                type_line: "Creature \u{2014} Human Soldier",
                mana_cost: Some("{1}{W}"),
                pt: Some(("2", "2")),
                oracle_text: "",
            },
        );

        let cards = vec![
            SeedCard {
                card: CardId(1),
                owner: P0,
                destination: ObjectDestination::Hand,
                program: pulse_p,
            },
            SeedCard {
                card: CardId(2),
                owner: P0,
                destination: ObjectDestination::Battlefield { controller: P0 },
                program: stalker_p,
            },
            SeedCard {
                card: CardId(3),
                owner: P2,
                destination: ObjectDestination::Battlefield { controller: P2 },
                program: guard_p.clone(),
            },
            SeedCard {
                card: CardId(4),
                owner: P3,
                destination: ObjectDestination::Battlefield { controller: P3 },
                program: guard_p,
            },
        ];

        let mut seed = GameSeed::with_uniform_life(
            vec![P0, P1, P2, P3],
            P0,
            cards,
            vec![CardId(2), CardId(3), CardId(4)],
            vec![FloatingMana {
                player: P0,
                mana_type: ManaType::Black,
                amount: 2.into(),
            }],
            30.into(),
            CombatRules::UnrestrictedFreeForAll,
            Arc::clone(&vocab),
            Arc::clone(&names),
        );
        seed.table_variant = TableVariant::TwoHeadedGiant;
        seed.seat_teams = BTreeMap::from([
            (P0, TeamId(0)),
            (P1, TeamId(0)),
            (P2, TeamId(1)),
            (P3, TeamId(1)),
        ]);
        let context = GameContext::new(
            "thg-peer-fixes".into(),
            vocab.rules_revision().into(),
            "0000000000000000000000000000000000000000000000000000000000000000".into(),
            "thg-peer-fixes".into(),
            "two_headed_giant".into(),
            vocab.id(),
            names.id(),
        )
        .expect("context");

        let mut game = GameState::initialize_scheduled(
            GameId(9905u64.into()),
            context,
            seed,
            TurnStart {
                number: 1,
                step: Step::PrecombatMain,
            },
        )
        .expect("init")
        .into_state();

        // 1. CR 102.2: "Each other player loses 2 life" MUST still hit teammate P1 (Team 0: 30 -> 28)
        //    as well as opponents P2 and P3 (Team 1: 30 -> 26).
        let pulse = find_card(&game, CardId(1));
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::CastUntargeted {
                    spell: pulse,
                    payment: Some(spend(&[(ManaType::Black, 1)])),
                },
            })
            .expect("cast Each other player loses 2 life")
            .into_state();
        for _ in 0..8 {
            if game.execution().window().entries().is_empty() {
                break;
            }
            game = pass_priority(&game);
        }
        assert_eq!(
            game.execution().life_total(P0).cloned(),
            Some(28.into()),
            "Team 0 must lose 2 life because P1 is an 'other player' (not an opponent)"
        );
        assert_eq!(game.execution().life_total(P1).cloned(), Some(28.into()));
        assert_eq!(
            game.execution().life_total(P2).cloned(),
            Some(26.into()),
            "Team 1 must lose 4 total life (2 from P2 + 2 from P3)"
        );
        assert_eq!(game.execution().life_total(P3).cloned(), Some(26.into()));

        // 2. Advance to Declare Attackers: P0 attacks P2 with Lone Stalker (AtMostOneBlocker).
        for _ in 0..12 {
            if let Some(dec) = game.pending_decision()
                && matches!(dec.frame(), RuleFrame::Combat(CombatDecision::Attackers(_)))
            {
                break;
            }
            game = pass_priority(&game);
        }
        let stalker = find_card(&game, CardId(2));
        let p2_guard = find_card(&game, CardId(3));
        let p3_guard = find_card(&game, CardId(4));
        let atk_did = game.pending_decision().expect("attackers").id();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P0,
                command: GameCommand::Reply {
                    decision: atk_did,
                    choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: stalker,
                        defender: P2,
                        defending_planeswalker: None,
                    }]),
                },
            })
            .expect("declare stalker attacking P2")
            .into_state();

        // Advance to P2's blocker decision: P2 blocks Lone Stalker with p2_guard.
        for _ in 0..10 {
            if let Some(dec) = game.pending_decision()
                && matches!(dec.frame(), RuleFrame::Combat(CombatDecision::Blockers(_)))
            {
                break;
            }
            game = pass_priority(&game);
        }
        let p2_dec = game.pending_decision().expect("P2 blockers");
        assert_eq!(p2_dec.chooser(), P2);
        let p2_did = p2_dec.id();
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: P2,
                command: GameCommand::Reply {
                    decision: p2_did,
                    choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                        blocker: p2_guard,
                        attacker: stalker,
                    }]),
                },
            })
            .expect("P2 legally blocks Lone Stalker")
            .into_state();

        // Now P3 gets a blocker decision (CR 810.7b): because P2 ALREADY blocked Lone Stalker,
        // cross-teammate AtMostOneBlocker MUST forbid P3 from also blocking Lone Stalker!
        if let Some(p3_dec) = game.pending_decision()
            && let RuleFrame::Combat(CombatDecision::Blockers(blk)) = p3_dec.frame()
        {
            assert_eq!(p3_dec.chooser(), P3);
            assert!(
                !blk.legal_attackers(p3_guard).contains(&stalker),
                "CR 810.7b + AtMostOneBlocker: P3's legal_attackers must exclude attacker already blocked by teammate P2!"
            );
            let illegal = game.advance(GameInput {
                basis: game.basis().clone(),
                actor: P3,
                command: GameCommand::Reply {
                    decision: p3_dec.id(),
                    choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                        blocker: p3_guard,
                        attacker: stalker,
                    }]),
                },
            });
            assert!(
                illegal.is_err(),
                "CR 810.7b + AtMostOneBlocker: double-blocking across teammates MUST be rejected!"
            );
        }
    });
}
