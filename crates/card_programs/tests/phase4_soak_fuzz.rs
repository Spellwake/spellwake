//! Phase 4 Automated Real-Deck AI-vs-AI & 4-Player Commander Soak / Fuzz Harness.
//!
//! Plays deterministic random legal-command games across representative Standard, Modern, and
//! 4-player Commander decks compiled live through `compile_v2_with_reason` + `Program::validate`.
//!
//! For every single game and ply, asserts:
//! 1. Zero panics and zero stack overflows.
//! 2. Zero `EffectError::InconsistentProgram` or `EffectError::Trigger(TriggerError::InvalidWorld)`
//!    errors during either legal-command probing or command execution.
//! 3. Every offered legal command succeeds cleanly and matches its probed candidate state.
//! 4. 100% deterministic replay equivalence: replaying the exact `Vec<GameInput>` transcript from
//!    the identical initial `GameSeed` reproduces the exact final `GameState` (`PartialEq`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    activated::{HandDiscardKeyword, SourceCost},
    characteristics::CardType,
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
    game::{GameCommand, GameContext, GameError, GameId, GameInput, GameState, RuleFrame},
    land::{BasicLandType, CardNameIndex, EntryChoice, EntryTap},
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
};

const ALICE: SeatId = SeatId(0);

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
}

fn soak_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Advisor",
        "Angel",
        "Assassin",
        "Bear",
        "Beast",
        "Berserker",
        "Bird",
        "Borg",
        "Cleric",
        "Crocodile",
        "Demon",
        "Dinosaur",
        "Doctor",
        "Dog",
        "Dragon",
        "Druid",
        "Dryad",
        "Elemental",
        "Elephant",
        "Elf",
        "Faerie",
        "Fish",
        "Fox",
        "Giant",
        "Gnome",
        "Goblin",
        "Hero",
        "Horror",
        "Human",
        "Knight",
        "Monk",
        "Mutant",
        "Ninja",
        "Nymph",
        "Phyrexian",
        "Praetor",
        "Scout",
        "Shaman",
        "Soldier",
        "Sphinx",
        "Spider",
        "Spirit",
        "Vampire",
        "Vulcan",
        "Warlock",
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
        CreatureTypeVocabulary::new("phase4-soak-fuzz".into(), [42u8; 32], members).expect("vocab"),
    )
}

#[derive(Clone)]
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
        oracle_id: Some("00000000-0000-0000-0000-000000000042".to_string()),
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
        program_evidence: "phase4-soak-fuzz",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {}: {e:?}", spec.name));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {}: {e:?}", spec.name));
    program
}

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

const STANDARD_BOROS_AGGRO: &[CardSpec] = &[
    PLAINS,
    PLAINS,
    PLAINS,
    PLAINS,
    PLAINS,
    MOUNTAIN,
    MOUNTAIN,
    MOUNTAIN,
    MOUNTAIN,
    MOUNTAIN,
    CardSpec {
        name: "Savannah Lions",
        type_line: "Creature \u{2014} Beast",
        mana_cost: Some("{W}"),
        pt: Some(("2", "1")),
        oracle_text: "",
    },
    CardSpec {
        name: "Soul Warden",
        type_line: "Creature \u{2014} Human Cleric",
        mana_cost: Some("{W}"),
        pt: Some(("1", "1")),
        oracle_text: "Whenever another creature enters, you gain 1 life.",
    },
    CardSpec {
        name: "Monastery Swiftspear",
        type_line: "Creature \u{2014} Human Monk",
        mana_cost: Some("{R}"),
        pt: Some(("1", "2")),
        oracle_text: "Haste\nProwess",
    },
    CardSpec {
        name: "Shock",
        type_line: "Instant",
        mana_cost: Some("{R}"),
        pt: None,
        oracle_text: "Shock deals 2 damage to any target.",
    },
    CardSpec {
        name: "Lightning Strike",
        type_line: "Instant",
        mana_cost: Some("{1}{R}"),
        pt: None,
        oracle_text: "Lightning Strike deals 3 damage to any target.",
    },
    CardSpec {
        name: "Lava Coil",
        type_line: "Sorcery",
        mana_cost: Some("{1}{R}"),
        pt: None,
        oracle_text: "Lava Coil deals 4 damage to target creature. If that creature would die this turn, exile it instead.",
    },
    CardSpec {
        name: "Stormblood Berserker",
        type_line: "Creature \u{2014} Human Berserker",
        mana_cost: Some("{1}{R}"),
        pt: Some(("1", "1")),
        oracle_text: "Bloodthirst 2 (If an opponent was dealt damage this turn, this creature enters with two +1/+1 counters on it.)\nMenace",
    },
    CardSpec {
        name: "Akrasan Squire",
        type_line: "Creature \u{2014} Human Soldier",
        mana_cost: Some("{W}"),
        pt: Some(("1", "1")),
        oracle_text: "Exalted",
    },
    CardSpec {
        name: "Serra Angel",
        type_line: "Creature \u{2014} Angel",
        mana_cost: Some("{3}{W}{W}"),
        pt: Some(("4", "4")),
        oracle_text: "Flying, vigilance",
    },
    CardSpec {
        name: "Anim Pakal, Thousandth Moon",
        type_line: "Legendary Creature \u{2014} Human Soldier",
        mana_cost: Some("{1}{R}{W}"),
        pt: Some(("1", "2")),
        oracle_text: "Whenever you attack with one or more non-Gnome creatures, put a +1/+1 counter on Anim Pakal, then create X 1/1 colorless Gnome artifact creature tokens that are tapped and attacking, where X is the number of +1/+1 counters on Anim Pakal.",
    },
];

const STANDARD_SIMIC_MIDRANGE: &[CardSpec] = &[
    ISLAND,
    ISLAND,
    ISLAND,
    ISLAND,
    ISLAND,
    FOREST,
    FOREST,
    FOREST,
    FOREST,
    FOREST,
    CardSpec {
        name: "Llanowar Elves",
        type_line: "Creature \u{2014} Elf Druid",
        mana_cost: Some("{G}"),
        pt: Some(("1", "1")),
        oracle_text: "{T}: Add {G}.",
    },
    CardSpec {
        name: "Grizzly Bears",
        type_line: "Creature \u{2014} Bear",
        mana_cost: Some("{1}{G}"),
        pt: Some(("2", "2")),
        oracle_text: "",
    },
    CardSpec {
        name: "Elvish Visionary",
        type_line: "Creature \u{2014} Elf Shaman",
        mana_cost: Some("{1}{G}"),
        pt: Some(("1", "1")),
        oracle_text: "When this creature enters, draw a card.",
    },
    CardSpec {
        name: "Hardened Scales",
        type_line: "Enchantment",
        mana_cost: Some("{G}"),
        pt: None,
        oracle_text: "If one or more +1/+1 counters would be put on a creature you control, that many plus one +1/+1 counters are put on it instead.",
    },
    CardSpec {
        name: "Giant Growth",
        type_line: "Instant",
        mana_cost: Some("{G}"),
        pt: None,
        oracle_text: "Target creature gets +3/+3 until end of turn.",
    },
    CardSpec {
        name: "Opt",
        type_line: "Instant",
        mana_cost: Some("{U}"),
        pt: None,
        oracle_text: "Scry 1.\nDraw a card.",
    },
    CardSpec {
        name: "Counterspell",
        type_line: "Instant",
        mana_cost: Some("{U}{U}"),
        pt: None,
        oracle_text: "Counter target spell.",
    },
    CardSpec {
        name: "Divination",
        type_line: "Sorcery",
        mana_cost: Some("{2}{U}"),
        pt: None,
        oracle_text: "Draw two cards.",
    },
    CardSpec {
        name: "Rescuer Sphinx",
        type_line: "Creature \u{2014} Sphinx",
        mana_cost: Some("{2}{U}"),
        pt: Some(("3", "2")),
        oracle_text: "Flying\nAs this creature enters, you may return a nonland permanent you control to its owner's hand. If you do, this creature enters with a +1/+1 counter on it.",
    },
    CardSpec {
        name: "Doubling Season",
        type_line: "Enchantment",
        mana_cost: Some("{4}{G}"),
        pt: None,
        oracle_text: "If an effect would create one or more tokens under your control, it creates twice that many of those tokens instead.\nIf an effect would put one or more counters on a permanent you control, it puts twice that many of those counters on that permanent instead.",
    },
];

const MODERN_INTERACTIVE_DECK: &[CardSpec] = &[
    MOUNTAIN,
    MOUNTAIN,
    MOUNTAIN,
    ISLAND,
    ISLAND,
    ISLAND,
    SWAMP,
    SWAMP,
    FOREST,
    PLAINS,
    CardSpec {
        name: "Lightning Bolt",
        type_line: "Instant",
        mana_cost: Some("{R}"),
        pt: None,
        oracle_text: "Lightning Bolt deals 3 damage to any target.",
    },
    CardSpec {
        name: "Sanctum Prelate",
        type_line: "Creature \u{2014} Human Cleric",
        mana_cost: Some("{1}{W}{W}"),
        pt: Some(("2", "2")),
        oracle_text: "As this creature enters, choose a number.\nNoncreature spells with mana value equal to the chosen number can't be cast.",
    },
    CardSpec {
        name: "Sorcerous Spyglass",
        type_line: "Artifact",
        mana_cost: Some("{2}"),
        pt: None,
        oracle_text: "As this artifact enters, look at an opponent's hand, then choose any card name.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.",
    },
    CardSpec {
        name: "Phyrexian Revoker",
        type_line: "Artifact Creature \u{2014} Phyrexian Horror",
        mana_cost: Some("{2}"),
        pt: Some(("2", "1")),
        oracle_text: "As this creature enters, choose a nonland card name.\nActivated abilities of sources with the chosen name can't be activated.",
    },
    CardSpec {
        name: "Curator of Mysteries",
        type_line: "Creature \u{2014} Sphinx",
        mana_cost: Some("{2}{U}{U}"),
        pt: Some(("4", "4")),
        oracle_text: "Flying\nWhenever you cycle or discard another card, scry 1.\nCycling {U} ({U}, Discard this card: Draw a card.)",
    },
    CardSpec {
        name: "Rampaging War Mammoth",
        type_line: "Creature \u{2014} Elephant",
        mana_cost: Some("{5}{R}{R}"),
        pt: Some(("9", "7")),
        oracle_text: "Trample\nCycling {X}{2}{R} ({X}{2}{R}, Discard this card: Draw a card.)\nWhen you cycle this card, destroy up to X target artifacts.",
    },
    CardSpec {
        name: "Glistener Elf",
        type_line: "Creature \u{2014} Phyrexian Elf Warrior",
        mana_cost: Some("{G}"),
        pt: Some(("1", "1")),
        oracle_text: "Infect",
    },
    CardSpec {
        name: "Village Rites",
        type_line: "Instant",
        mana_cost: Some("{B}"),
        pt: None,
        oracle_text: "As an additional cost to cast this spell, sacrifice a creature.\nDraw two cards.",
    },
    CardSpec {
        name: "Blood Moon",
        type_line: "Enchantment",
        mana_cost: Some("{2}{R}"),
        pt: None,
        oracle_text: "Nonbasic lands are Mountains.",
    },
    CardSpec {
        name: "Dryad of the Ilysian Grove",
        type_line: "Enchantment Creature \u{2014} Nymph Dryad",
        mana_cost: Some("{2}{G}"),
        pt: Some(("2", "4")),
        oracle_text: "You may play an additional land on each of your turns.\nLands you control are every basic land type in addition to their other types.",
    },
];

const COMMANDER_POD_DECK: &[CardSpec] = &[
    PLAINS,
    PLAINS,
    ISLAND,
    ISLAND,
    SWAMP,
    SWAMP,
    MOUNTAIN,
    MOUNTAIN,
    FOREST,
    FOREST,
    CardSpec {
        name: "Sol Ring",
        type_line: "Artifact",
        mana_cost: Some("{1}"),
        pt: None,
        oracle_text: "{T}: Add {C}{C}.",
    },
    CardSpec {
        name: "Llanowar Elves",
        type_line: "Creature \u{2014} Elf Druid",
        mana_cost: Some("{G}"),
        pt: Some(("1", "1")),
        oracle_text: "{T}: Add {G}.",
    },
    CardSpec {
        name: "Soul Warden",
        type_line: "Creature \u{2014} Human Cleric",
        mana_cost: Some("{W}"),
        pt: Some(("1", "1")),
        oracle_text: "Whenever another creature enters, you gain 1 life.",
    },
    CardSpec {
        name: "Blood Artist",
        type_line: "Creature \u{2014} Vampire",
        mana_cost: Some("{1}{B}"),
        pt: Some(("0", "1")),
        oracle_text: "Whenever this creature or another creature dies, target player loses 1 life and you gain 1 life.",
    },
    CardSpec {
        name: "Lightning Bolt",
        type_line: "Instant",
        mana_cost: Some("{R}"),
        pt: None,
        oracle_text: "Lightning Bolt deals 3 damage to any target.",
    },
    CardSpec {
        name: "Swords to Plowshares",
        type_line: "Instant",
        mana_cost: Some("{W}"),
        pt: None,
        oracle_text: "Exile target creature. Its controller gains life equal to its power.",
    },
    CardSpec {
        name: "Ob Nixilis, Captive Kingpin",
        type_line: "Legendary Creature \u{2014} Demon",
        mana_cost: Some("{2}{B}{R}"),
        pt: Some(("4", "3")),
        oracle_text: "Flying, trample\nWhenever one or more opponents each lose exactly 1 life, put a +1/+1 counter on Ob Nixilis. Exile the top card of your library. Until your next end step, you may play that card.",
    },
    CardSpec {
        name: "Syr Konrad, the Grim",
        type_line: "Legendary Creature \u{2014} Human Knight",
        mana_cost: Some("{3}{B}{B}"),
        pt: Some(("5", "4")),
        oracle_text: "Whenever another creature dies, or a creature card is put into a graveyard from anywhere other than the battlefield, or a creature card leaves your graveyard, Syr Konrad deals 1 damage to each opponent.\n{1}{B}: Each player mills a card.",
    },
    CardSpec {
        name: "Archangel of Strife",
        type_line: "Creature \u{2014} Angel",
        mana_cost: Some("{5}{W}{W}"),
        pt: Some(("6", "6")),
        oracle_text: "Flying\nAs this creature enters, each player chooses war or peace.\nCreatures controlled by players who chose war get +3/+0.\nCreatures controlled by players who chose peace get +0/+3.",
    },
    CardSpec {
        name: "Wrath of God",
        type_line: "Sorcery",
        mana_cost: Some("{2}{W}{W}"),
        pt: None,
        oracle_text: "Destroy all creatures. They can't be regenerated.",
    },
];

fn assert_no_engine_fault(err: &GameError, context: &str) {
    assert!(
        !matches!(
            err,
            GameError::Effect(EffectError::InconsistentProgram)
                | GameError::Effect(EffectError::Trigger(TriggerError::InvalidWorld))
                | GameError::UnexpectedKernelPhase
                | GameError::RevisionExhausted
                | GameError::DecisionIdentityExhausted
        ),
        "Engine invariant violation ({context}): {err:?}"
    );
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

fn build_mana_payment(
    game: &GameState,
    actor: SeatId,
    program: &Program,
    extra_generic: i64,
) -> Option<ManaPayment> {
    let cost = program.printed_mana_cost()?;
    build_mana_payment_for_cost(game, actor, cost, extra_generic)
}

fn build_decision_replies(
    game: &GameState,
    frame: &RuleFrame,
    rng: &mut SplitMix64,
) -> Vec<DecisionReply> {
    let mut replies = Vec::new();
    match frame {
        RuleFrame::Opening(opening) => match opening {
            OpeningDecision::Declare { .. } => {
                replies.push(DecisionReply::Mulligan(MulliganChoice::Keep));
            }
            OpeningDecision::Bottom { hand, count, .. } => {
                let mut cards = hand.clone();
                rng.shuffle(&mut cards);
                cards.truncate(*count);
                replies.push(DecisionReply::Bottom(cards));
            }
            OpeningDecision::Companion { .. } => {
                replies.push(DecisionReply::OpeningBattlefield(vec![]))
            }
            OpeningDecision::PregameBattlefield { .. } => {
                replies.push(DecisionReply::OpeningBattlefield(vec![]));
            }
            OpeningDecision::PregameExile { .. } => {
                replies.push(DecisionReply::OpeningBattlefield(vec![]));
            }
        },
        RuleFrame::Combat(combat) => match combat {
            CombatDecision::Attackers(atk) => {
                let defenders = atk.defenders();
                let mut chosen = Vec::new();
                if !defenders.is_empty() {
                    for &attacker in atk.eligible_attackers() {
                        if rng.next_bool() {
                            let defender = defenders[rng.next_usize(defenders.len())];
                            chosen.push(AttackDeclaration {
                                attacker,
                                defender,
                                defending_planeswalker: None,
                            });
                        }
                    }
                }
                replies.push(DecisionReply::DeclareAttackers(chosen));
                replies.push(DecisionReply::DeclareAttackers(vec![]));
            }
            CombatDecision::Blockers(blk) => {
                let attackers = blk.attackers();
                let mut chosen = Vec::new();
                if !attackers.is_empty() {
                    for &blocker in blk.eligible_blockers() {
                        if rng.next_bool() {
                            let attacker = attackers[rng.next_usize(attackers.len())];
                            chosen.push(BlockDeclaration { blocker, attacker });
                        }
                    }
                }
                replies.push(DecisionReply::DeclareBlockers(chosen));
                replies.push(DecisionReply::DeclareBlockers(vec![]));
            }
            CombatDecision::DamageAssignments(frame) => {
                let mut all_assignments = Vec::new();
                for domain in frame.domains() {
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
            DamageDecision::Order(order) => {
                let apps = order.applications();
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
                replies.push(DecisionReply::ReturnCommanders(rc.domain().to_vec()));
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
                if let Some(picked) = lt.eligible_results().first().copied() {
                    replies.push(DecisionReply::LibraryTop(LibraryTopReply::Search {
                        selected: Some(picked),
                    }));
                }
                replies.push(DecisionReply::LibraryTop(LibraryTopReply::Search {
                    selected: None,
                }));
            }
        },
        RuleFrame::OptionalEffect(_) => {
            let take = rng.next_bool();
            replies.push(DecisionReply::OptionalEffect(if take {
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
                let hi = max.to_usize().unwrap_or(lo).min(lo.saturating_add(6));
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
            ResolvedPromptDomain::CardType { allowed } => {
                let list: Vec<CardType> = allowed.to_vec();
                if !list.is_empty() {
                    let pick = list[rng.next_usize(list.len())];
                    replies.push(DecisionReply::PromptChoice(PromptChoiceReply::CardType(
                        pick,
                    )));
                }
            }
            ResolvedPromptDomain::CardName { .. } => {
                let names = [
                    "Llanowar Elves",
                    "Sol Ring",
                    "Lightning Bolt",
                    "Grizzly Bears",
                ];
                let pick = names[rng.next_usize(names.len())];
                replies.push(DecisionReply::PromptChoice(PromptChoiceReply::CardName(
                    pick.to_owned(),
                )));
            }
            ResolvedPromptDomain::Text { .. } => {
                replies.push(DecisionReply::PromptChoice(PromptChoiceReply::Text(
                    "a".to_owned(),
                )));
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
            ResolvedPromptDomain::CreatureType { allowed } => {
                if let Some(&ct) = allowed.first() {
                    replies.push(DecisionReply::PromptChoice(
                        PromptChoiceReply::CreatureType(ct),
                    ));
                }
            }
            ResolvedPromptDomain::BasicLandType { allowed } => {
                if let Some(&blt) = allowed.first() {
                    replies.push(DecisionReply::PromptChoice(
                        PromptChoiceReply::BasicLandType(blt),
                    ));
                }
            }
            ResolvedPromptDomain::PlaneswalkerType { allowed } => {
                if let Some(&pw) = allowed.first() {
                    replies.push(DecisionReply::PromptChoice(
                        PromptChoiceReply::PlaneswalkerType(pw),
                    ));
                }
            }
            ResolvedPromptDomain::Artist => {
                replies.push(DecisionReply::PromptChoice(PromptChoiceReply::Artist(
                    "Chris Rahn".to_owned(),
                )));
            }
            ResolvedPromptDomain::ArtistExcluding(excluded) => {
                let pick = if excluded == "Chris Rahn" {
                    "Rebecca Guay"
                } else {
                    "Chris Rahn"
                };
                replies.push(DecisionReply::PromptChoice(PromptChoiceReply::Artist(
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
                replies.push(DecisionReply::PromptChoice(PromptChoiceReply::Partition(
                    piles,
                )));
            }
            ResolvedPromptDomain::Distribute { candidates, total } => {
                let mut dist = BTreeMap::new();
                if let Some(&first) = candidates.first() {
                    dist.insert(first, *total);
                }
                replies.push(DecisionReply::PromptChoice(
                    PromptChoiceReply::Distribution(dist),
                ));
            }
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
                    .filter(|&s| s != ec.chooser())
                    .collect();
                if !opps.is_empty() {
                    replies.push(DecisionReply::EntryChoice(EntryChoice::Opponent(
                        opps[rng.next_usize(opps.len())],
                    )));
                }
            }
            EntryTap::UnlessPayLife(_) => {
                if rng.next_bool() {
                    replies.push(DecisionReply::EntryChoice(EntryChoice::PayLife(true)));
                    replies.push(DecisionReply::EntryChoice(EntryChoice::PayLife(false)));
                } else {
                    replies.push(DecisionReply::EntryChoice(EntryChoice::PayLife(false)));
                    replies.push(DecisionReply::EntryChoice(EntryChoice::PayLife(true)));
                }
            }
            _ if !ec.card_names().is_empty() => {
                let idx = rng.next_usize(ec.card_names().len());
                replies.push(DecisionReply::EntryChoice(EntryChoice::CardName(
                    CardNameIndex(idx),
                )));
            }
            _ => {
                replies.push(DecisionReply::EntryChoice(EntryChoice::OptionIndex(0)));
                replies.push(DecisionReply::EntryChoice(EntryChoice::Reveal(None)));
            }
        },
        RuleFrame::CounterReplacement(cr) => {
            let pick = rng.next_usize(cr.doublers() + 1);
            replies.push(DecisionReply::ApplyCounterDoublersFirst(pick));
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
            ZoneReplacementRequest::Devour { choices, .. } => {
                let pick = if !choices.is_empty() && rng.next_bool() {
                    Some(choices[rng.next_usize(choices.len())])
                } else {
                    None
                };
                replies.push(DecisionReply::ZoneReplacement(
                    ZoneReplacementReply::Devour(pick),
                ));
            }
            ZoneReplacementRequest::DevourGraveyardOrder { choices } => {
                if let Some(&c) = choices.first() {
                    replies.push(DecisionReply::ZoneReplacement(
                        ZoneReplacementReply::DevourGraveyardOrder(c),
                    ));
                }
            }
            ZoneReplacementRequest::Amplify { choices, .. } => {
                let pick = if !choices.is_empty() && rng.next_bool() {
                    Some(choices[rng.next_usize(choices.len())])
                } else {
                    None
                };
                replies.push(DecisionReply::ZoneReplacement(
                    ZoneReplacementReply::Amplify(pick),
                ));
            }
            ZoneReplacementRequest::EntryController { opponents, .. } => {
                if !opponents.is_empty() {
                    let pick = opponents[rng.next_usize(opponents.len())];
                    replies.push(DecisionReply::ZoneReplacement(
                        ZoneReplacementReply::EntryController(pick),
                    ));
                }
            }
            ZoneReplacementRequest::EntryCopy {
                donors,
                battlefield_donors,
                ..
            } => {
                if !donors.is_empty() && rng.next_bool() {
                    let pick = donors[rng.next_usize(donors.len())];
                    replies.push(DecisionReply::ZoneReplacement(
                        ZoneReplacementReply::EntryCopy(Some(pick)),
                    ));
                } else if let Some(&(aura_id, _)) = battlefield_donors.first() {
                    replies.push(DecisionReply::ZoneReplacement(
                        ZoneReplacementReply::EntryCopyFromPermanent(aura_id),
                    ));
                } else {
                    replies.push(DecisionReply::ZoneReplacement(
                        ZoneReplacementReply::EntryCopy(None),
                    ));
                }
            }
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

    // 1. Lands in hand
    for obj in game.execution().window().cards().iter() {
        if obj.zone() == ObjectZone::Hand(actor)
            && eval
                .get(obj.id())
                .is_some_and(|c| c.has_type(CardType::Land))
        {
            candidates.push(GameCommand::PlayLand { land: obj.id() });
        }
    }

    let programs: BTreeMap<CardId, &Program> = game.execution().programs().collect();

    // 2. Untapped mana sources on battlefield (basic land abilities & printed mana abilities)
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
        let mut basic_types: BTreeSet<BasicLandType> = BTreeSet::new();
        for lt in &chars.current_land_subtypes {
            if let Some(blt) = lt.basic() {
                basic_types.insert(blt);
            }
        }
        for blt in basic_types {
            candidates.push(GameCommand::ActivateMana {
                source: obj.id(),
                ability: ManaAbilityRef::BasicLand(blt),
            });
        }
        for mana_ab in &chars.printed_text.mana {
            candidates.push(GameCommand::ActivateMana {
                source: obj.id(),
                ability: ManaAbilityRef::Printed(mana_ab.id),
            });
        }
    }

    // 3. Castable spells in hand (and exile impulse casts!)
    let controlled_creatures: Vec<ObjectId> = bf_objects
        .iter()
        .copied()
        .filter(|&id| {
            eval.get(id)
                .is_some_and(|c| c.controller == Some(actor) && c.has_type(CardType::Creature))
        })
        .collect();

    for obj in game.execution().window().cards().iter() {
        let in_castable_zone =
            obj.zone() == ObjectZone::Hand(actor) || obj.zone() == ObjectZone::Exile;
        if !in_castable_zone {
            continue;
        }
        let Some(prog) = obj.card_id().and_then(|cid| programs.get(&cid).copied()) else {
            continue;
        };
        if eval
            .get(obj.id())
            .is_some_and(|c| c.has_type(CardType::Land))
        {
            continue;
        }
        // Cycling / Cycling {X} in hand
        if obj.zone() == ObjectZone::Hand(actor) {
            for ab in &prog.activated {
                if matches!(
                    ab.source_cost,
                    SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling)
                ) {
                    let x_syms = prog
                        .activation_tables
                        .x_mana_symbols
                        .get(&ab.id)
                        .copied()
                        .unwrap_or(0);
                    if x_syms > 0 {
                        let x = rng.next_usize(3);
                        let extra_x = i64::try_from(x).unwrap_or(0) * i64::from(x_syms);
                        if let Some(mana) =
                            build_mana_payment_for_cost(game, actor, &ab.mana_cost, extra_x)
                        {
                            candidates.push(GameCommand::CycleWithX {
                                source: obj.id(),
                                ability: ab.id,
                                chosen_x: RulesInteger::from(i64::try_from(x).unwrap_or(0)),
                                payment: Some(mana),
                            });
                        }
                    } else if let Some(mana) =
                        build_mana_payment_for_cost(game, actor, &ab.mana_cost, 0)
                    {
                        candidates.push(GameCommand::Cycle {
                            source: obj.id(),
                            ability: ab.id,
                            payment: Some(mana),
                        });
                    }
                }
            }
        }
        // Try paying mana for cast (base cost, and +1 generic in case of tax)
        for extra_gen in [0i64, 1i64] {
            let Some(payment) = build_mana_payment(game, actor, prog, extra_gen) else {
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
                // Sample up to 4 targets so probing exercises targeting while staying fast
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

    // 4. Non-mana activated abilities on battlefield
    for &id in &bf_objects {
        let Some(chars) = eval.get(id) else {
            continue;
        };
        if chars.controller != Some(actor) {
            continue;
        }
        for ab in &chars.printed_text.activated {
            let pay = build_mana_payment_for_cost(game, actor, &ab.mana_cost, 0);
            candidates.push(GameCommand::ActivateUntargetedAbility {
                source: id,
                ability: ab.id,
                payment: pay,
            });
        }
    }

    // Always include Pass
    candidates.push(GameCommand::Pass);
    candidates
}

fn compile_deck(vocab: &CreatureTypeVocabulary, deck: &[CardSpec]) -> Vec<Program> {
    deck.iter().map(|spec| compile_spec(vocab, spec)).collect()
}

struct SoakMetrics {
    plies: usize,
    non_pass_actions: usize,
    spells_cast: usize,
    ended: bool,
}

fn run_single_soak_game(
    vocab: Arc<CreatureTypeVocabulary>,
    decks: &[&[Program]],
    starting_life: i64,
    seed_val: u64,
    max_plies: usize,
) -> SoakMetrics {
    let mut rng = SplitMix64::new(seed_val);
    let seats: Vec<SeatId> = (0..decks.len())
        .map(|i| SeatId(u32::try_from(i).unwrap_or(0)))
        .collect();
    let mut cards = Vec::new();
    let mut next_cid = 1u64;
    for (seat_idx, &deck) in decks.iter().enumerate() {
        let owner = seats[seat_idx];
        let mut deck_indices: Vec<usize> = (0..deck.len()).collect();
        // Build a 36-card deck per seat by repeating deck entries deterministically and shuffling
        while deck_indices.len() < 36 {
            deck_indices.extend(0..deck.len());
        }
        deck_indices.truncate(36);
        rng.shuffle(&mut deck_indices);
        for (pos, idx) in deck_indices.into_iter().enumerate() {
            let destination = if pos < 7 {
                ObjectDestination::Hand
            } else {
                ObjectDestination::LibraryTop
            };
            cards.push(SeedCard {
                card: CardId(next_cid),
                owner,
                destination,
                program: deck[idx].clone(),
            });
            next_cid += 1;
        }
    }

    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        format!("soak-{seed_val}"),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "phase4-soak-v1".into(),
        "phase4-soak".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let seed = GameSeed::with_uniform_life(
        seats.clone(),
        ALICE,
        cards,
        vec![],
        Vec::<FloatingMana>::new(),
        starting_life.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );

    let init_cand = GameState::initialize_scheduled(
        GameId(seed_val.into()),
        context.clone(),
        seed.clone(),
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .expect("init soak game");
    let entropy_words: Vec<u64> = (0..512).map(|_| rng.next_u64()).collect();
    let initial_state = init_cand
        .into_state()
        .with_entropy(EntropyTape::new(entropy_words.clone()));
    let mut state = initial_state.clone();
    let mut transcript: Vec<GameInput> = Vec::with_capacity(max_plies);
    let mut actions_taken = 0usize;
    let mut non_pass_actions = 0usize;
    let mut spells_cast = 0usize;

    for ply in 0..max_plies {
        if state.conclusion().is_some() {
            break;
        }
        let chosen_input = if let Some(decision) = state.pending_decision() {
            let did = decision.id();
            let chooser = decision.chooser();
            let replies = build_decision_replies(&state, decision.frame(), &mut rng);
            let mut legal_replies = Vec::new();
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
                    Ok(cand) => legal_replies.push((input, cand)),
                    Err(err) => assert_no_engine_fault(
                        &err,
                        &format!("seed={seed_val} ply={ply} decision={:?}", decision.frame()),
                    ),
                }
            }
            assert!(
                !legal_replies.is_empty(),
                "Deadlock: no legal reply constructed for seed={seed_val} ply={ply} frame={:?}",
                decision.frame()
            );
            let pick = rng.next_usize(legal_replies.len());
            legal_replies.swap_remove(pick)
        } else {
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                state.execution().window().phase()
            else {
                break;
            };
            let candidates = collect_priority_candidates(&state, holder, &mut rng);
            let mut non_pass = Vec::new();
            let mut pass_opt = None;
            for cmd in candidates {
                let is_pass = matches!(cmd, GameCommand::Pass);
                let input = GameInput {
                    basis: state.basis().clone(),
                    actor: holder,
                    command: cmd,
                };
                match state.advance(input.clone()) {
                    Ok(cand) => {
                        if is_pass {
                            pass_opt = Some((input, cand));
                        } else {
                            non_pass.push((input, cand));
                        }
                    }
                    Err(err) => assert_no_engine_fault(
                        &err,
                        &format!("seed={seed_val} ply={ply} priority probe"),
                    ),
                }
            }
            // Bias strongly toward playing lands, casting spells, cycling, and activating
            // abilities before tapping extra lands or passing so games play real Magic!
            let high_value: Vec<usize> = non_pass
                .iter()
                .enumerate()
                .filter_map(|(i, (inp, _))| {
                    (!matches!(inp.command, GameCommand::ActivateMana { .. })).then_some(i)
                })
                .collect();
            if !high_value.is_empty() && rng.next_usize(100) < 92 {
                let pick = high_value[rng.next_usize(high_value.len())];
                non_pass.swap_remove(pick)
            } else if !non_pass.is_empty() && rng.next_usize(100) < 80 {
                let pick = rng.next_usize(non_pass.len());
                non_pass.swap_remove(pick)
            } else {
                pass_opt.expect("Pass must always be legal when holding priority")
            }
        };

        let (input, probed_cand) = chosen_input;
        let prev_rev = state.basis().revision;
        let actual_cand = state.advance(input.clone()).unwrap_or_else(|e| {
            panic!("Offered legal command failed (seed={seed_val} ply={ply}): {e:?}")
        });
        assert_eq!(
            actual_cand, probed_cand,
            "Probed vs executed NativeCandidate diverged (seed={seed_val} ply={ply})"
        );
        state = actual_cand.into_state();
        assert_eq!(
            state.basis().revision,
            prev_rev + 1,
            "Revision must increment strictly by 1"
        );
        if !matches!(input.command, GameCommand::Pass) {
            non_pass_actions += 1;
        }
        if matches!(
            input.command,
            GameCommand::CastUntargeted { .. }
                | GameCommand::CastPaid { .. }
                | GameCommand::CastWithResources { .. }
        ) {
            spells_cast += 1;
        }
        transcript.push(input);
        actions_taken += 1;
    }

    // 100% Deterministic Replay Equivalence check from identical initial GameSeed!
    let mut replay = GameState::initialize_scheduled(
        GameId(seed_val.into()),
        context,
        seed,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .expect("re-init replay game")
    .into_state()
    .with_entropy(EntropyTape::new(entropy_words));
    assert_eq!(
        replay, initial_state,
        "Initial GameState must be deterministic"
    );
    for (step_idx, input) in transcript.into_iter().enumerate() {
        replay = replay
            .advance(input)
            .unwrap_or_else(|e| panic!("Replay failed at step {step_idx} (seed={seed_val}): {e:?}"))
            .into_state();
    }
    assert_eq!(
        replay, state,
        "100% deterministic replay equivalence failed for seed={seed_val}"
    );

    SoakMetrics {
        plies: actions_taken,
        non_pass_actions,
        spells_cast,
        ended: state.conclusion().is_some(),
    }
}

#[test]
fn soak_standard_decks_10_games_zero_errors_and_deterministic_replay() {
    with_large_stack(|| {
        let vocab = soak_vocab();
        let boros = compile_deck(&vocab, STANDARD_BOROS_AGGRO);
        let simic = compile_deck(&vocab, STANDARD_SIMIC_MIDRANGE);
        let mut total_plies = 0usize;
        let mut total_spells = 0usize;
        let mut total_non_pass = 0usize;
        for seed in 1u64..=10 {
            let m = run_single_soak_game(
                Arc::clone(&vocab),
                &[&boros, &simic],
                20,
                10_000 + seed,
                120,
            );
            assert!(
                m.plies >= 10 || m.ended,
                "Standard soak game {seed} stalled early ({} plies)",
                m.plies
            );
            total_plies += m.plies;
            total_non_pass += m.non_pass_actions;
            total_spells += m.spells_cast;
        }
        eprintln!(
            "[phase4 soak standard] 10 games: plies={total_plies}, non_pass={total_non_pass}, spells_cast={total_spells}"
        );
        assert!(
            total_plies >= 400,
            "Expected >= 400 Standard soak plies, got {total_plies}"
        );
        assert!(
            total_spells >= 15,
            "Expected >= 15 Standard spells cast, got {total_spells}"
        );
    });
}

#[test]
fn soak_modern_interactive_decks_10_games_zero_errors_and_deterministic_replay() {
    with_large_stack(|| {
        let vocab = soak_vocab();
        let modern = compile_deck(&vocab, MODERN_INTERACTIVE_DECK);
        let boros = compile_deck(&vocab, STANDARD_BOROS_AGGRO);
        let mut total_plies = 0usize;
        let mut total_spells = 0usize;
        let mut total_non_pass = 0usize;
        for seed in 1u64..=10 {
            let m = run_single_soak_game(
                Arc::clone(&vocab),
                &[&modern, &boros],
                20,
                20_000 + seed,
                120,
            );
            assert!(
                m.plies >= 10 || m.ended,
                "Modern soak game {seed} stalled early ({} plies)",
                m.plies
            );
            total_plies += m.plies;
            total_non_pass += m.non_pass_actions;
            total_spells += m.spells_cast;
        }
        eprintln!(
            "[phase4 soak modern] 10 games: plies={total_plies}, non_pass={total_non_pass}, spells_cast={total_spells}"
        );
        assert!(
            total_plies >= 400,
            "Expected >= 400 Modern soak plies, got {total_plies}"
        );
        assert!(
            total_spells >= 15,
            "Expected >= 15 Modern spells cast, got {total_spells}"
        );
    });
}

#[test]
fn soak_four_player_commander_6_games_zero_errors_and_deterministic_replay() {
    with_large_stack(|| {
        let vocab = soak_vocab();
        let cmdr = compile_deck(&vocab, COMMANDER_POD_DECK);
        let simic = compile_deck(&vocab, STANDARD_SIMIC_MIDRANGE);
        let boros = compile_deck(&vocab, STANDARD_BOROS_AGGRO);
        let modern = compile_deck(&vocab, MODERN_INTERACTIVE_DECK);
        let mut total_plies = 0usize;
        let mut total_spells = 0usize;
        let mut total_non_pass = 0usize;
        for seed in 1u64..=6 {
            let m = run_single_soak_game(
                Arc::clone(&vocab),
                &[&cmdr, &simic, &boros, &modern],
                40,
                30_000 + seed,
                160,
            );
            assert!(
                m.plies >= 20 || m.ended,
                "Commander 4P soak game {seed} stalled early ({} plies)",
                m.plies
            );
            total_plies += m.plies;
            total_non_pass += m.non_pass_actions;
            total_spells += m.spells_cast;
        }
        eprintln!(
            "[phase4 soak 4p-commander] 6 games: plies={total_plies}, non_pass={total_non_pass}, spells_cast={total_spells}"
        );
        assert!(
            total_plies >= 400,
            "Expected >= 400 Commander 4P soak plies, got {total_plies}"
        );
        assert!(
            total_spells >= 10,
            "Expected >= 10 Commander 4P spells cast, got {total_spells}"
        );
    });
}

#[test]
#[ignore = "deep 400-game soak stress run across Standard, Modern, and 4-player Commander"]
fn soak_deep_400_games_across_standard_modern_and_commander() {
    with_large_stack(|| {
        let vocab = soak_vocab();
        let boros = compile_deck(&vocab, STANDARD_BOROS_AGGRO);
        let simic = compile_deck(&vocab, STANDARD_SIMIC_MIDRANGE);
        let modern = compile_deck(&vocab, MODERN_INTERACTIVE_DECK);
        let cmdr = compile_deck(&vocab, COMMANDER_POD_DECK);
        let mut total_plies = 0usize;
        let mut total_spells = 0usize;
        for seed in 1u64..=150 {
            let m = run_single_soak_game(
                Arc::clone(&vocab),
                &[&boros, &simic],
                20,
                100_000 + seed,
                180,
            );
            total_plies += m.plies;
            total_spells += m.spells_cast;
        }
        for seed in 1u64..=150 {
            let m = run_single_soak_game(
                Arc::clone(&vocab),
                &[&modern, &simic],
                20,
                200_000 + seed,
                180,
            );
            total_plies += m.plies;
            total_spells += m.spells_cast;
        }
        for seed in 1u64..=100 {
            let m = run_single_soak_game(
                Arc::clone(&vocab),
                &[&cmdr, &simic, &boros, &modern],
                40,
                300_000 + seed,
                200,
            );
            total_plies += m.plies;
            total_spells += m.spells_cast;
        }
        eprintln!("[phase4 deep 400-game soak] plies={total_plies}, spells_cast={total_spells}");
        assert!(
            total_plies >= 20_000,
            "Deep 400-game soak ran {total_plies} plies"
        );
        assert!(
            total_spells >= 200,
            "Deep 400-game soak cast {total_spells} spells"
        );
    });
}

const RECENT_MECHANICS_GAUNTLET_DECK_A: &[CardSpec] = &[
    PLAINS,
    PLAINS,
    ISLAND,
    ISLAND,
    MOUNTAIN,
    MOUNTAIN,
    FOREST,
    FOREST,
    CardSpec {
        name: "City of Brass",
        type_line: "Land",
        mana_cost: None,
        pt: None,
        oracle_text: "Whenever this land becomes tapped, it deals 1 damage to you.\n{T}: Add one mana of any color.",
    },
    CardSpec {
        name: "City of Brass",
        type_line: "Land",
        mana_cost: None,
        pt: None,
        oracle_text: "Whenever this land becomes tapped, it deals 1 damage to you.\n{T}: Add one mana of any color.",
    },
    CardSpec {
        name: "City of Brass",
        type_line: "Land",
        mana_cost: None,
        pt: None,
        oracle_text: "Whenever this land becomes tapped, it deals 1 damage to you.\n{T}: Add one mana of any color.",
    },
    CardSpec {
        name: "City of Brass",
        type_line: "Land",
        mana_cost: None,
        pt: None,
        oracle_text: "Whenever this land becomes tapped, it deals 1 damage to you.\n{T}: Add one mana of any color.",
    },
    CardSpec {
        name: "Hallowed Fountain",
        type_line: "Land \u{2014} Plains Island",
        mana_cost: None,
        pt: None,
        oracle_text: "({T}: Add {W} or {U}.)\nAs this land enters, you may pay 2 life. If you don't, it enters tapped.",
    },
    CardSpec {
        name: "Windbrisk Heights",
        type_line: "Land",
        mana_cost: None,
        pt: None,
        oracle_text: "Hideaway 4 (When this land enters, look at the top four cards of your library, exile one face down, then put the rest on the bottom in a random order.)\nThis land enters tapped.\n{T}: Add {W}.\n{W}, {T}: You may play the exiled card without paying its mana cost if you attacked with three or more creatures this turn.",
    },
    CardSpec {
        name: "Boseiju, Who Endures",
        type_line: "Legendary Land",
        mana_cost: None,
        pt: None,
        oracle_text: "{T}: Add {G}.\nChannel \u{2014} {1}{G}, Discard this card: Destroy target artifact, enchantment, or nonbasic land an opponent controls. That player may search their library for a land card with a basic land type, put it onto the battlefield, then shuffle. This ability costs {1} less to activate for each legendary creature you control.",
    },
    CardSpec {
        name: "Sol Ring",
        type_line: "Artifact",
        mana_cost: Some("{1}"),
        pt: None,
        oracle_text: "{T}: Add {C}{C}.",
    },
    CardSpec {
        name: "Pentad Prism",
        type_line: "Artifact",
        mana_cost: Some("{2}"),
        pt: None,
        oracle_text: "Sunburst (This enters with a charge counter on it for each color of mana spent to cast it.)\nRemove a charge counter from this artifact: Add one mana of any color.",
    },
    CardSpec {
        name: "Llanowar Elves",
        type_line: "Creature \u{2014} Elf Druid",
        mana_cost: Some("{G}"),
        pt: Some(("1", "1")),
        oracle_text: "{T}: Add {G}.",
    },
    CardSpec {
        name: "Isamaru, Hound of Konda",
        type_line: "Legendary Creature \u{2014} Dog",
        mana_cost: Some("{W}"),
        pt: Some(("2", "2")),
        oracle_text: "",
    },
    CardSpec {
        name: "Wild Ride",
        type_line: "Sorcery",
        mana_cost: Some("{R}"),
        pt: None,
        oracle_text: "Target creature gets +3/+0 and gains haste until end of turn.\nHarmonize {4}{R} (You may cast this card from your graveyard for its harmonize cost. You may tap a creature you control to reduce that cost by {X}, where X is its power. Then exile this spell.)",
    },
    CardSpec {
        name: "Thunder Magic",
        type_line: "Instant",
        mana_cost: Some("{R}"),
        pt: None,
        oracle_text: "Tiered (Choose one additional cost.)\n\u{2022} Thunder \u{2014} {0} \u{2014} Thunder Magic deals 2 damage to target creature.\n\u{2022} Thundara \u{2014} {3} \u{2014} Thunder Magic deals 4 damage to target creature.\n\u{2022} Thundaga \u{2014} {5}{R} \u{2014} Thunder Magic deals 8 damage to target creature.",
    },
    CardSpec {
        name: "White Mage's Staff",
        type_line: "Artifact \u{2014} Equipment",
        mana_cost: Some("{1}{W}"),
        pt: None,
        oracle_text: "Job select (When this Equipment enters, create a 1/1 colorless Hero creature token, then attach this to it.)\nEquipped creature gets +1/+1, has \"Whenever this creature attacks, you gain 1 life,\" and is a Cleric in addition to its other types.\nEquip {3} ({3}: Attach to target creature you control. Equip only as a sorcery.)",
    },
    CardSpec {
        name: "Anafenza, Unyielding Lineage",
        type_line: "Legendary Creature \u{2014} Spirit Soldier",
        mana_cost: Some("{2}{W}"),
        pt: Some(("2", "2")),
        oracle_text: "Flash\nFirst strike\nWhenever another nontoken creature you control dies, Anafenza endures 2. (Put two +1/+1 counters on it or create a 2/2 white Spirit creature token.)",
    },
    CardSpec {
        name: "Scarlet Spider, Ben Reilly",
        type_line: "Legendary Creature \u{2014} Spider Human Hero",
        mana_cost: Some("{1}{R}{G}"),
        pt: Some(("4", "3")),
        oracle_text: "Web-slinging {R}{G} (You may cast this spell for {R}{G} if you also return a tapped creature you control to its owner's hand.)\nTrample\nSensational Save \u{2014} If Scarlet Spider was cast using web-slinging, he enters with X +1/+1 counters on him, where X is the mana value of the returned creature.",
    },
    CardSpec {
        name: "Repulsor Blast",
        type_line: "Sorcery",
        mana_cost: Some("{3}{R}"),
        pt: None,
        oracle_text: "Teamwork 2 (As an additional cost to cast this spell, you may tap any number of creatures you control with total power 2 or more.)\nRepulsor Blast deals 5 damage to target creature. If this spell was cast using teamwork, it also deals 2 damage to that creature's controller.",
    },
    CardSpec {
        name: "Christine Chapel, Combat Medic",
        type_line: "Legendary Creature \u{2014} Human Doctor",
        mana_cost: Some("{3}{G}"),
        pt: Some(("2", "2")),
        oracle_text: "Strange new worlds \u{2014} When Christine Chapel enters, you gain life equal to the number of differently named lands you control.\nWhenever you gain life, put two +1/+1 counters on Christine Chapel.",
    },
    CardSpec {
        name: "Protege's Awakening",
        type_line: "Sorcery",
        mana_cost: Some("{3}{U}"),
        pt: None,
        oracle_text: "Empower Jace 6. (Put six loyalty counters on a Jace token you control. If you don't control one, first create a blue Jace planeswalker token with \"[\u{2212}1]: Surveil 1\" and \"[\u{2212}3]: Draw a card.\")\nDraw a card.",
    },
    CardSpec {
        name: "Doubling Season",
        type_line: "Enchantment",
        mana_cost: Some("{4}{G}"),
        pt: None,
        oracle_text: "If an effect would create one or more tokens under your control, it creates twice that many of those tokens instead.\nIf an effect would put one or more counters on a permanent you control, it puts twice that many of those counters on that permanent instead.",
    },
    CardSpec {
        name: "Sunfall",
        type_line: "Sorcery",
        mana_cost: Some("{3}{W}{W}"),
        pt: None,
        oracle_text: "Exile all creatures. Incubate X, where X is the number of creatures exiled this way. (Create an Incubator token with X +1/+1 counters on it and \"{2}: Transform this token.\" It transforms into a 0/0 Phyrexian artifact creature.)",
    },
    CardSpec {
        name: "Chaotic Transformation",
        type_line: "Sorcery",
        mana_cost: Some("{5}{R}"),
        pt: None,
        oracle_text: "Exile up to one target artifact, up to one target creature, up to one target enchantment, up to one target planeswalker, and/or up to one target land. For each permanent exiled this way, its controller reveals cards from the top of their library until they reveal a card that shares a card type with it, puts that card onto the battlefield, then shuffles.",
    },
];

const RECENT_MECHANICS_GAUNTLET_DECK_B: &[CardSpec] = &[
    PLAINS,
    PLAINS,
    ISLAND,
    ISLAND,
    SWAMP,
    SWAMP,
    FOREST,
    FOREST,
    CardSpec {
        name: "City of Brass",
        type_line: "Land",
        mana_cost: None,
        pt: None,
        oracle_text: "Whenever this land becomes tapped, it deals 1 damage to you.\n{T}: Add one mana of any color.",
    },
    CardSpec {
        name: "City of Brass",
        type_line: "Land",
        mana_cost: None,
        pt: None,
        oracle_text: "Whenever this land becomes tapped, it deals 1 damage to you.\n{T}: Add one mana of any color.",
    },
    CardSpec {
        name: "City of Brass",
        type_line: "Land",
        mana_cost: None,
        pt: None,
        oracle_text: "Whenever this land becomes tapped, it deals 1 damage to you.\n{T}: Add one mana of any color.",
    },
    CardSpec {
        name: "City of Brass",
        type_line: "Land",
        mana_cost: None,
        pt: None,
        oracle_text: "Whenever this land becomes tapped, it deals 1 damage to you.\n{T}: Add one mana of any color.",
    },
    CardSpec {
        name: "Sol Ring",
        type_line: "Artifact",
        mana_cost: Some("{1}"),
        pt: None,
        oracle_text: "{T}: Add {C}{C}.",
    },
    CardSpec {
        name: "Pithing Needle",
        type_line: "Artifact",
        mana_cost: Some("{1}"),
        pt: None,
        oracle_text: "As this artifact enters, choose a card name.\nActivated abilities of sources with the chosen name can't be activated unless they're mana abilities.",
    },
    CardSpec {
        name: "Trinisphere",
        type_line: "Artifact",
        mana_cost: Some("{3}"),
        pt: None,
        oracle_text: "As long as this artifact is untapped, each spell that would cost less than three mana to cast costs three mana to cast.",
    },
    CardSpec {
        name: "Dress Down",
        type_line: "Enchantment",
        mana_cost: Some("{1}{U}"),
        pt: None,
        oracle_text: "Flash\nWhen this enchantment enters, draw a card.\nCreatures lose all abilities.\nAt the beginning of the end step, sacrifice this enchantment.",
    },
    CardSpec {
        name: "Rest in Peace",
        type_line: "Enchantment",
        mana_cost: Some("{1}{W}"),
        pt: None,
        oracle_text: "When this enchantment enters, exile all graveyards.\nIf a card or token would be put into a graveyard from anywhere, exile it instead.",
    },
    CardSpec {
        name: "Hushbringer",
        type_line: "Creature \u{2014} Faerie",
        mana_cost: Some("{1}{W}"),
        pt: Some(("1", "2")),
        oracle_text: "Flying, lifelink\nCreatures entering or dying don't cause abilities to trigger.",
    },
    CardSpec {
        name: "Caustic Exhale",
        type_line: "Instant",
        mana_cost: Some("{B}"),
        pt: None,
        oracle_text: "As an additional cost to cast this spell, behold a Dragon or pay {1}. (To behold a Dragon, choose a Dragon you control or reveal a Dragon card from your hand.)\nTarget creature gets -3/-3 until end of turn.",
    },
    CardSpec {
        name: "Ice Magic",
        type_line: "Instant",
        mana_cost: Some("{1}{U}"),
        pt: None,
        oracle_text: "Tiered (Choose one additional cost.)\n\u{2022} Blizzard \u{2014} {0} \u{2014} Return target creature to its owner's hand.\n\u{2022} Blizzara \u{2014} {2} \u{2014} Target creature's owner puts it on their choice of the top or bottom of their library.\n\u{2022} Blizzaga \u{2014} {5}{U} \u{2014} Target creature's owner shuffles it into their library.",
    },
    CardSpec {
        name: "Energize",
        type_line: "Sorcery",
        mana_cost: Some("{1}{U}"),
        pt: None,
        oracle_text: "Return target creature an opponent controls to its owner's hand.\nBeam me up {3}{U} (You may cast this card from your graveyard for {3}{U} if you also return a creature you control to its owner's hand. Then exile this spell.)",
    },
    CardSpec {
        name: "Donatello's Technique",
        type_line: "Sorcery",
        mana_cost: Some("{2}{U}"),
        pt: None,
        oracle_text: "Sneak {U} (You may cast this spell for {U} if you also return an unblocked attacker you control to hand during the declare blockers step.)\nDraw two cards.",
    },
    CardSpec {
        name: "Turncoat Kunoichi",
        type_line: "Creature \u{2014} Mutant Ninja Fox",
        mana_cost: Some("{2}{W}"),
        pt: Some(("3", "2")),
        oracle_text: "Sneak {2}{W}{B} (You may cast this spell for {2}{W}{B} if you also return an unblocked attacker you control to hand during the declare blockers step. It enters tapped and attacking.)\nWhen this creature enters, choose target creature an opponent controls. Exile that creature until this creature leaves the battlefield. If this creature's sneak cost was paid, instead exile the chosen creature.",
    },
    CardSpec {
        name: "Foot Mystic",
        type_line: "Creature \u{2014} Human Ninja Warlock",
        mana_cost: Some("{3}{B}"),
        pt: Some(("2", "4")),
        oracle_text: "Lifelink\nDisappear \u{2014} When this creature enters, if a permanent left the battlefield under your control this turn, create a 1/1 black Ninja creature token.",
    },
    CardSpec {
        name: "Assault Drone",
        type_line: "Artifact Creature \u{2014} Borg",
        mana_cost: Some("{3}{B}"),
        pt: Some(("2", "4")),
        oracle_text: "Artifact creatures you control get +1/+0.",
    },
    CardSpec {
        name: "Saavik, Stoic Student",
        type_line: "Legendary Creature \u{2014} Vulcan Advisor",
        mana_cost: Some("{4}{W}"),
        pt: Some(("2", "2")),
        oracle_text: "Flash\nFederation \u{2014} When Saavik enters, she deals X damage to target attacking or blocking creature an opponent controls, where X is the number of creature types among non-Borg creatures you control.",
    },
    CardSpec {
        name: "Adorned Crocodile",
        type_line: "Creature \u{2014} Crocodile",
        mana_cost: Some("{4}{B}"),
        pt: Some(("5", "3")),
        oracle_text: "When this creature dies, create a 2/2 black Zombie Druid creature token.\nRenew \u{2014} {B}, Exile this card from your graveyard: Put a +1/+1 counter on target creature. Activate only as a sorcery.",
    },
    CardSpec {
        name: "Angel of the Ruins",
        type_line: "Artifact Creature \u{2014} Angel",
        mana_cost: Some("{5}{W}{W}"),
        pt: Some(("5", "7")),
        oracle_text: "Flying\nWhen this creature enters, exile up to two target artifacts and/or enchantments.\nPlainscycling {2} ({2}, Discard this card: Search your library for a Plains card, reveal it, put it into your hand, then shuffle.)",
    },
    CardSpec {
        name: "Counterspell",
        type_line: "Instant",
        mana_cost: Some("{U}{U}"),
        pt: None,
        oracle_text: "Counter target spell.",
    },
    CardSpec {
        name: "Stifle",
        type_line: "Instant",
        mana_cost: Some("{U}"),
        pt: None,
        oracle_text: "Counter target activated or triggered ability.",
    },
];

#[test]
fn soak_recent_2025_2026_mechanics_and_staples_gauntlet_zero_errors_and_replay() {
    with_large_stack(|| {
        let vocab = soak_vocab();
        let deck_a = compile_deck(&vocab, RECENT_MECHANICS_GAUNTLET_DECK_A);
        let deck_b = compile_deck(&vocab, RECENT_MECHANICS_GAUNTLET_DECK_B);
        let modern = compile_deck(&vocab, MODERN_INTERACTIVE_DECK);
        let cmdr = compile_deck(&vocab, COMMANDER_POD_DECK);
        let mut total_plies = 0usize;
        let mut total_spells = 0usize;
        let mut total_non_pass = 0usize;
        for seed in 1u64..=10 {
            let m = run_single_soak_game(
                Arc::clone(&vocab),
                &[&deck_a, &deck_b],
                20,
                40_000 + seed,
                140,
            );
            assert!(
                m.plies >= 10 || m.ended,
                "Recent-mechanics 1v1 soak game {seed} stalled early ({} plies)",
                m.plies
            );
            total_plies += m.plies;
            total_non_pass += m.non_pass_actions;
            total_spells += m.spells_cast;
        }
        for seed in 1u64..=4 {
            let m = run_single_soak_game(
                Arc::clone(&vocab),
                &[&deck_a, &deck_b, &cmdr, &modern],
                40,
                50_000 + seed,
                160,
            );
            assert!(
                m.plies >= 20 || m.ended,
                "Recent-mechanics 4P soak game {seed} stalled early ({} plies)",
                m.plies
            );
            total_plies += m.plies;
            total_non_pass += m.non_pass_actions;
            total_spells += m.spells_cast;
        }
        eprintln!(
            "[phase4 soak 2025-2026 mechanics gauntlet] 14 games (10 1v1 + 4 4P): plies={total_plies}, non_pass={total_non_pass}, spells_cast={total_spells}"
        );
        assert!(
            total_plies >= 800,
            "Expected >= 800 gauntlet soak plies, got {total_plies}"
        );
        assert!(
            total_spells >= 10,
            "Expected >= 10 gauntlet spells cast, got {total_spells}"
        );
    });
}
