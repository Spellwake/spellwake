//! Stage 2 Parallel Lane 3: Black-Border & Variants Closure behavioral & fail-closed tests.
//!
//! Covers:
//! 1. Compilation + `Program::validate` for all 41 owned black-border cards across
//!    `black_border_base_formats`, `black_border_other_or_banned`, and `collector_memorabilia`.
//! 2. Conspiracy draft-note primitives (`DraftNoteStore`, `DraftOrAgendaFilter`,
//!    `EffectManaYield::DraftColorsForCardsNamed`/`SourceCircledColors`,
//!    `MustAttackPlayerTarget::DraftNotedPlayer`, `PlayerStatExpr` draft queries).
//! 3. Conspiracy pre-game rules & Double Agenda (`Summoner's Bond`, `Worldknit`,
//!    `Power Play`, `Advantageous Proclamation`, `Backup Plan`, `Emissary's Ploy`, `Sovereign's Realm`).
//! 4. `Call Damage Control` (modal `TargetOnly` fusion), `Camouflage` (random blocker-pile
//!    assignment + legality filtering), and `Imprison` (`ActivatedAbilityKindFilter::WithTapCost`).
//! 5. CR 407 Ante zone, opt-in isolation, permanent ownership change/exchange (`Demonic Attorney`, `Darkpact`, etc.).
//! 6. CR 725 Subgame (`Shahrazad`) and honor-system physical dexterity flip (`Chaos Orb`, `Falling Star`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    activated::ActivatedAbilityId,
    characteristics::{Color, KeywordAbility},
    combat::{AttackDeclaration, CombatRules},
    draft_notes::RemovedDraftCard,
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    priority::SeatId,
    program::{ColorMask, Program},
    setup::GameSeed,
    targets::TargetRef,
    toolbox::PromptChoiceReply,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let raw = include_str!("../../content/tests/fixtures/creature-vocabulary.input.json");
    let parsed: serde_json::Value = serde_json::from_str(raw).expect("valid vocab json");
    let mut members: Vec<String> = parsed["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .map(|e| e["canonical_label"].as_str().unwrap().to_owned())
        .collect();
    members.extend(
        spellwake_oracle_compiler::vocab::EXTRA_CREATURE_SUBTYPES
            .iter()
            .map(|s| (*s).to_owned()),
    );
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("lane3-test-vocab".to_owned(), [0u8; 32], members)
            .expect("vocab"),
    )
}

fn compile_normal(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    mana_cost: &str,
    type_line: &str,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> Program {
    let card = InventoryCard {
        scryfall_id: format!("lane3-{name}"),
        oracle_id: Some(format!("oracle-lane3-{name}")),
        name: name.to_owned(),
        layout: "normal".to_owned(),
        faces: vec![CatalogFace {
            name: name.to_owned(),
            type_line: Some(type_line.to_owned()),
            oracle_text: Some(oracle_text.to_owned()),
            mana_cost: if mana_cost.is_empty() {
                None
            } else {
                Some(mana_cost.to_owned())
            },
            power: pt.map(|(p, _)| p.to_owned()),
            toughness: pt.map(|(_, t)| t.to_owned()),
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "lane3-test",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    step: Step,
) -> GameState {
    let seats = vec![ALICE, BOB];
    for (seat_idx, &seat) in seats.iter().enumerate() {
        let base = 1000 * (seat_idx as u64 + 1);
        for i in 0..8 {
            cards.push(SeedCard {
                card: CardId(base + i),
                owner: seat,
                destination: ObjectDestination::LibraryBottom,
                program: Program::artifact(None, vec![]),
            });
        }
    }
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "lane3-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "lane3-v1".into(),
        "lane3-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(1),
        context,
        GameSeed::with_uniform_life(
            seats,
            ALICE,
            cards,
            battlefield_order,
            mana.iter()
                .map(|&(player, mana_type, amount)| FloatingMana {
                    player,
                    mana_type,
                    amount: amount.into(),
                })
                .collect(),
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            vocab,
            names,
        ),
        TurnStart { number: 1, step },
    )
    .expect("init game")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![0u64; 64]))
}

fn object(game: &GameState, card: u64) -> &GameObject {
    let cards = game.execution().window().cards();
    cards
        .get(cards.current_identity(CardId(card)).expect("card id"))
        .expect("object")
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> NativeCandidate {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: command.clone(),
    })
    .unwrap_or_else(|e| panic!("command {command:?} failed: {e:?}"))
}

fn pass_both(mut game: GameState) -> GameState {
    game = advance(&game, ALICE, GameCommand::Pass).into_state();
    game = advance(&game, BOB, GameCommand::Pass).into_state();
    game
}

fn reply(game: &GameState, choice: DecisionReply) -> GameState {
    let pending = game.pending_decision().expect("expected pending decision");
    advance(
        game,
        pending.chooser(),
        GameCommand::Reply {
            decision: pending.id(),
            choice,
        },
    )
    .into_state()
}

fn pay_mana(spend: &[(ManaType, i64)]) -> Option<ManaPayment> {
    Some(ManaPayment {
        from_lots: BTreeMap::new(),
        spend: spend
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
    })
}

fn cast_payment(spend: &[(ManaType, i64)]) -> CastingPayment {
    CastingPayment {
        mana: pay_mana(spend),
        ..CastingPayment::default()
    }
}

fn vanilla_creature(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    p: &str,
    t: &str,
    subtype: &str,
) -> Program {
    compile_normal(
        vocab,
        name,
        "{1}",
        &format!("Creature — {subtype}"),
        Some((p, t)),
        "",
    )
}

#[test]
fn all_41_lane3_blackborder_cards_compile_and_validate() {
    let vocab = test_vocab();
    let cards = [
        // 19 Conspiracy draft-only cards in black_border_base_formats
        (
            "Archdemon of Paliano",
            "{2}{B}{B}",
            "Creature — Demon",
            Some(("5", "4")),
            "Draft this card face up.\nAs long as this card is face up during the draft, you can't look at booster packs and must draft cards at random. After you draft three cards this way, turn this card face down. (You may look at cards as you draft them.)\nFlying",
        ),
        (
            "Custodi Peacekeeper",
            "{2}{W}",
            "Creature — Human Cleric",
            Some(("2", "3")),
            "Reveal this card as you draft it and note how many cards you've drafted this draft round, including this card.\n{W}, {T}: Tap target creature with power less than or equal to the highest number you noted for cards named Custodi Peacekeeper.",
        ),
        (
            "Paliano Vanguard",
            "{1}{W}",
            "Creature — Human Soldier",
            Some(("2", "2")),
            "Draft this card face up.\nAs you draft a creature card, you may reveal it, note its creature types, then turn this card face down.\nOther creatures you control of a type you noted for cards named Paliano Vanguard get +1/+1.",
        ),
        (
            "Animus of Predation",
            "{4}{G}",
            "Creature — Avatar",
            Some(("4", "4")),
            "Draft this card face up.\nAs you draft a card, you may remove it from the draft face up. (It isn't in your card pool.)\nIf you removed a creature card with flying from the draft with cards named Animus of Predation, this creature has flying. The same is true for first strike, double strike, deathtouch, haste, hexproof, indestructible, lifelink, menace, reach, and vigilance.",
        ),
        (
            "Spire Phantasm",
            "{2}{U}{U}",
            "Creature — Gargoyle Illusion",
            Some(("3", "2")),
            "Reveal this card as you draft it. The next time a player drafts a card from this booster pack, guess that card's name. Then that player reveals the drafted card.\nFlying\nWhen this creature enters, if you guessed correctly for a card named Spire Phantasm, draw a card.",
        ),
        (
            "Aether Searcher",
            "{7}",
            "Artifact Creature — Construct",
            Some(("6", "4")),
            "Reveal this card as you draft it. Reveal the next card you draft and note its name.\nWhen this creature enters, you may search your hand and/or library for a card with a name noted as you drafted cards named Aether Searcher. You may cast it without paying its mana cost. If you search your library this way, shuffle.",
        ),
        (
            "Arcane Savant",
            "{3}{U}{U}",
            "Creature — Human Wizard",
            Some(("3", "3")),
            "Before you shuffle your deck to start the game, you may reveal this card from your deck and exile an instant or sorcery card you drafted that isn't in your deck.\nWhen this creature enters, copy a card you exiled with cards named Arcane Savant. You may cast the copy without paying its mana cost.",
        ),
        (
            "Caller of the Untamed",
            "{3}{G}",
            "Creature — Elf Shaman",
            Some(("2", "4")),
            "Before you shuffle your deck to start the game, you may reveal this card from your deck and exile a creature card you drafted that isn't in your deck.\n{X}, {T}: Create a token that's a copy of a card you exiled with cards named Caller of the Untamed. X is the mana value of that card.",
        ),
        (
            "Noble Banneret",
            "{4}{W}",
            "Creature — Human Knight",
            Some(("3", "3")),
            "Draft this card face up.\nAs you draft a creature card, you may reveal it, note its name, then turn this card face down.\nAs long as you control one or more creatures with a name you noted for cards named Noble Banneret, this creature and those creatures get +1/+1 and have lifelink.",
        ),
        (
            "Paliano, the High City",
            "",
            "Legendary Land",
            None,
            "Reveal this card as you draft it. The player to your right chooses a color, you choose another color, then the player to your left chooses a third color.\n{T}: Add one mana of any color chosen as you drafted cards named Paliano, the High City.",
        ),
        (
            "Regicide",
            "{B}",
            "Instant",
            None,
            "Reveal this card as you draft it. The player to your right chooses a color, you choose another color, then the player to your left chooses a third color.\nDestroy target creature that's one or more of the colors chosen as you drafted cards named Regicide.",
        ),
        (
            "Smuggler Captain",
            "{3}{B}",
            "Creature — Human Pirate",
            Some(("3", "3")),
            "Draft this card face up.\nAs you draft a card, you may reveal it, note its name, then turn this card face down.\nWhen this creature enters, you may search your library for a card with a name you noted for cards named Smuggler Captain, reveal it, put it into your hand, then shuffle.",
        ),
        (
            "Volatile Chimera",
            "{2}{R}",
            "Creature — Elemental Chimera",
            Some(("3", "2")),
            "Before you shuffle your deck to start the game, you may reveal this card from your deck and exile three or more creature cards you drafted that aren't in your deck.\n{1}{R}: Choose a card at random you exiled with cards named Volatile Chimera. This creature becomes a copy of that card, except it has this ability.",
        ),
        (
            "Cryptic Spires",
            "",
            "Land",
            None,
            "As you create your deck, circle two of the colors below.\nThis land enters tapped.\n{T}: Add one mana of either of the circled colors.",
        ),
        (
            "Cogwork Grinder",
            "{6}",
            "Artifact Creature — Construct",
            Some(("0", "0")),
            "Draft this card face up.\nAs you draft a card, you may remove it from the draft face down. (Those cards aren't in your card pool.)\nThis creature enters with X +1/+1 counters on it, where X is the number of cards you removed from the draft with cards named Cogwork Grinder.",
        ),
        (
            "Garbage Fire",
            "{2}{R}",
            "Instant",
            None,
            "Reveal this card as you draft it and note how many cards you've drafted this draft round, including this card.\nGarbage Fire deals damage to target creature equal to the highest number you noted for cards named Garbage Fire.",
        ),
        (
            "Lurking Automaton",
            "{5}",
            "Artifact Creature — Construct",
            Some(("0", "0")),
            "Reveal this card as you draft it and note how many cards you've drafted this draft round, including this card.\nThis creature enters with X +1/+1 counters on it, where X is the highest number you noted for cards named Lurking Automaton.",
        ),
        (
            "Pyretic Hunter",
            "{4}{R}",
            "Creature — Elemental Cat",
            Some(("0", "0")),
            "Reveal this card as you draft it and note how many cards you've drafted this draft round, including this card.\nMenace\nThis creature enters with X +1/+1 counters on it, where X is the highest number you noted for cards named Pyretic Hunter.",
        ),
        (
            "Cogwork Tracker",
            "{4}",
            "Artifact Creature — Dog Construct",
            Some(("4", "4")),
            "Reveal this card as you draft it and note the player who passed it to you.\nThis creature attacks each combat if able.\nThis creature attacks a player you noted for cards named Cogwork Tracker each combat if able.",
        ),
        // 2 non-layout base-format cards
        (
            "Call Damage Control",
            "{2}{G}",
            "Sorcery",
            None,
            "Choose up to two. Return those cards from your graveyard to your hand.\n• Target artifact card.\n• Target creature card.\n• Target enchantment card.\n• Target land card.",
        ),
        (
            "Camouflage",
            "{G}",
            "Instant",
            None,
            "Cast this spell only during your declare attackers step.\nThis turn, instead of declaring blockers, each defending player chooses any number of creatures they control and divides them into a number of piles equal to the number of attacking creatures for whom that player is the defending player. Creatures those players control that can block additional creatures may likewise be put into additional piles. Assign each pile to a different one of those attacking creatures at random. Each creature in a pile that can block the creature that pile is assigned to does so. (Piles can be empty.)",
        ),
        // 7 Conspiracies
        (
            "Summoner's Bond",
            "",
            "Conspiracy",
            None,
            "Double agenda (Start the game with this conspiracy face down in the command zone and secretly choose two different card names. You may turn this conspiracy face up any time and reveal those names.)\nWhenever you cast a creature spell with one of the chosen names, you may search your library for a creature card with the other chosen name, reveal it, put it into your hand, then shuffle.",
        ),
        (
            "Worldknit",
            "",
            "Conspiracy",
            None,
            "(Start the game with this conspiracy face up in the command zone.)\nAs long as every card in your card pool started the game in your library or in the command zone, lands you control have \"{T}: Add one mana of any color.\"",
        ),
        (
            "Power Play",
            "",
            "Conspiracy",
            None,
            "(Start the game with this conspiracy face up in the command zone.)\nYou are the starting player. If multiple players would be the starting player, one of those players is chosen at random.",
        ),
        (
            "Advantageous Proclamation",
            "",
            "Conspiracy",
            None,
            "(Start the game with this conspiracy face up in the command zone.)\nYour minimum deck size is reduced by five.",
        ),
        (
            "Backup Plan",
            "",
            "Conspiracy",
            None,
            "(Start the game with this conspiracy face up in the command zone.)\nDraw an additional hand of seven cards as the game begins. Before taking mulligans, shuffle all but one of your hands into your library.",
        ),
        (
            "Emissary's Ploy",
            "",
            "Conspiracy",
            None,
            "(Start the game with this conspiracy face up in the command zone.)\nBefore drawing your opening hand, choose 1, 2, or 3.\nYou may spend mana as though it were mana of any color to cast creature spells with mana value equal to the chosen number.",
        ),
        (
            "Sovereign's Realm",
            "",
            "Conspiracy",
            None,
            "(Start the game with this conspiracy face up in the command zone.)\nYour starting deck can't have basic land cards and your starting hand size is five.\nExile a card from your hand: This turn, you may play basic lands from outside the game.\nBasic lands you control have \"{T}: Add one mana of any color.\"",
        ),
        // 9 Ante cards (8 black_border_other_or_banned + Demonic Attorney in collector_memorabilia)
        (
            "Contract from Below",
            "{B}",
            "Sorcery",
            None,
            "Remove this card from your deck before playing if you're not playing for ante.\nDiscard your hand, ante the top card of your library, then draw seven cards.",
        ),
        (
            "Darkpact",
            "{B}{B}{B}",
            "Sorcery",
            None,
            "Remove this card from your deck before playing if you're not playing for ante.\nYou own target card in the ante. Exchange that card with the top card of your library.",
        ),
        (
            "Rebirth",
            "{3}{G}{G}{G}",
            "Sorcery",
            None,
            "Remove this card from your deck before playing if you're not playing for ante.\nEach player may ante the top card of their library. If a player does, that player's life total becomes 20.",
        ),
        (
            "Demonic Attorney",
            "{1}{B}{B}",
            "Sorcery",
            None,
            "Remove this card from your deck before playing if you're not playing for ante.\nEach player antes the top card of their library.",
        ),
        (
            "Amulet of Quoz",
            "{6}",
            "Artifact",
            None,
            "Remove this card from your deck before playing if you're not playing for ante.\n{T}, Sacrifice this artifact: Target opponent may ante the top card of their library. If they don't, you flip a coin. If you win the flip, that player loses the game. If you lose the flip, you lose the game. Activate only during your upkeep.",
        ),
        (
            "Bronze Tablet",
            "{6}",
            "Artifact",
            None,
            "Remove this card from your deck before playing if you're not playing for ante.\nThis artifact enters tapped.\n{4}, {T}: Exile this artifact and target nontoken permanent an opponent owns. That player may pay 10 life. If they do, put this card into its owner's graveyard. Otherwise, that player owns this card and you own the other exiled card.",
        ),
        (
            "Jeweled Bird",
            "{1}",
            "Artifact",
            None,
            "Remove this card from your deck before playing if you're not playing for ante.\n{T}: Ante this artifact. If you do, put all other cards you own from the ante into your graveyard, then draw a card.",
        ),
        (
            "Tempest Efreet",
            "{1}{R}{R}{R}",
            "Creature — Efreet",
            Some(("3", "3")),
            "Remove this card from your deck before playing if you're not playing for ante.\n{T}, Sacrifice this creature: Target opponent may pay 10 life. If that player doesn't, they reveal a card at random from their hand. Exchange ownership of the revealed card and Tempest Efreet. Put the revealed card into your hand and Tempest Efreet from anywhere into that player's graveyard. This change in ownership is permanent.",
        ),
        (
            "Timmerian Fiends",
            "{1}{B}{B}",
            "Creature — Horror",
            Some(("1", "1")),
            "Remove this card from your deck before playing if you're not playing for ante.\n{B}{B}{B}, Sacrifice this creature: The owner of target artifact may ante the top card of their library. If that player doesn't, exchange ownership of that artifact and Timmerian Fiends. Put the artifact card into your graveyard and Timmerian Fiends from anywhere into that player's graveyard. This change in ownership is permanent.",
        ),
        // 4 Subgame / Dexterity / Banned black-border (including Chaos Orb in collector_memorabilia)
        (
            "Shahrazad",
            "{W}{W}",
            "Sorcery",
            None,
            "Players play a Magic subgame, using their libraries as their decks. Each player who doesn't win the subgame loses half their life, rounded up.",
        ),
        (
            "Chaos Orb",
            "{2}",
            "Artifact",
            None,
            "{1}, {T}: If this artifact is on the battlefield, flip it onto the battlefield from a height of at least one foot. If this artifact turns over completely at least once during the flip, destroy all nontoken permanents it touches. Then destroy this artifact.",
        ),
        (
            "Falling Star",
            "{2}{R}",
            "Sorcery",
            None,
            "Flip Falling Star onto the playing area from a height of at least one foot. Falling Star deals 3 damage to each creature it lands on. Tap all creatures dealt damage by Falling Star. If Falling Star doesn't turn completely over at least once during the flip, it has no effect.",
        ),
        (
            "Imprison",
            "{B}",
            "Enchantment — Aura",
            None,
            "Enchant creature\nWhenever a player activates an ability of enchanted creature with {T} in its activation cost that isn't a mana ability, you may pay {1}. If you do, counter that ability. If you don't, destroy this Aura.\nWhenever enchanted creature attacks or blocks, you may pay {1}. If you do, tap the creature, remove it from combat, and creatures it was blocking that had become blocked by only that creature this combat become unblocked. If you don't, destroy this Aura.",
        ),
    ];
    assert_eq!(cards.len(), 41);
    let mut ante_count = 0usize;
    for (name, mc, tl, pt, ot) in cards {
        let prog = compile_normal(&vocab, name, mc, tl, pt, ot);
        if prog.requires_ante {
            ante_count += 1;
        }
    }
    assert_eq!(
        ante_count, 9,
        "all 9 ante cards must set requires_ante = true"
    );
}

#[test]
fn draft_notes_power_animus_and_paliano_vanguard_and_garbage_fire() {
    let vocab = test_vocab();
    let soldier_id = vocab.resolve_label("Soldier").expect("Soldier type");

    let animus = compile_normal(
        &vocab,
        "Animus of Predation",
        "{4}{G}",
        "Creature — Avatar",
        Some(("4", "4")),
        "Draft this card face up.\nAs you draft a card, you may remove it from the draft face up.\nIf you removed a creature card with flying from the draft with cards named Animus of Predation, this creature has flying. The same is true for first strike, double strike, deathtouch, haste, hexproof, indestructible, lifelink, menace, reach, and vigilance.",
    );
    let vanguard = compile_normal(
        &vocab,
        "Paliano Vanguard",
        "{1}{W}",
        "Creature — Human Soldier",
        Some(("2", "2")),
        "Draft this card face up.\nAs you draft a creature card, you may reveal it, note its creature types, then turn this card face down.\nOther creatures you control of a type you noted for cards named Paliano Vanguard get +1/+1.",
    );
    let soldier = vanilla_creature(&vocab, "Grizzly Soldier", "2", "2", "Soldier");
    let goblin = vanilla_creature(&vocab, "Raging Goblin", "1", "1", "Goblin");
    let garbage_fire = compile_normal(
        &vocab,
        "Garbage Fire",
        "{2}{R}",
        "Instant",
        None,
        "Reveal this card as you draft it and note how many cards you've drafted this draft round, including this card.\nGarbage Fire deals damage to target creature equal to the highest number you noted for cards named Garbage Fire.",
    );

    let mut game = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: animus,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: vanguard,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: soldier,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: goblin,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: garbage_fire,
            },
        ],
        &[(ALICE, ManaType::Red, 3)],
        Step::PrecombatMain,
    );

    // Without draft notes: Animus has no keywords, Soldier is 2/2.
    let eval_empty = game.execution().evaluated_characteristics().expect("eval");
    let animus_id = object(&game, 1).id();
    let soldier_obj_id = object(&game, 3).id();
    let goblin_obj_id = object(&game, 4).id();
    assert!(
        !eval_empty
            .get(animus_id)
            .unwrap()
            .has_keyword(KeywordAbility::Flying)
    );
    assert_eq!(
        eval_empty
            .get(soldier_obj_id)
            .unwrap()
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        2.into()
    );

    // Populate draft notes:
    game.draft_notes_mut().record_removed_from_draft(
        ALICE,
        "Animus of Predation",
        RemovedDraftCard {
            is_creature: true,
            keywords: BTreeSet::from([KeywordAbility::Flying, KeywordAbility::Deathtouch]),
        },
    );
    game.draft_notes_mut()
        .note_creature_type(ALICE, "Paliano Vanguard", soldier_id);
    game.draft_notes_mut().note_number(ALICE, "Garbage Fire", 4);

    let eval_noted = game.execution().evaluated_characteristics().expect("eval");
    let animus_chars = eval_noted.get(animus_id).unwrap();
    assert!(animus_chars.has_keyword(KeywordAbility::Flying));
    assert!(animus_chars.has_keyword(KeywordAbility::Deathtouch));
    assert!(!animus_chars.has_keyword(KeywordAbility::Haste));

    // Paliano Vanguard buffs other Soldier (+1/+1 -> 3/3) but not Goblin (1/1) or itself (2/2).
    assert_eq!(
        eval_noted
            .get(soldier_obj_id)
            .unwrap()
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        3.into()
    );
    assert_eq!(
        eval_noted
            .get(goblin_obj_id)
            .unwrap()
            .power_toughness
            .as_ref()
            .unwrap()
            .derived
            .power,
        1.into()
    );

    // Cast Garbage Fire targeting Soldier (3/3): highest noted number is 4 -> kills Soldier!
    let gf_id = object(&game, 5).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: gf_id,
            target: Some(TargetRef::Object(soldier_obj_id)),
            payment: cast_payment(&[(ManaType::Red, 3)]),
        },
    )
    .into_state();
    game = pass_both(game);
    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Graveyard(ALICE),
        "Garbage Fire with noted number 4 must deal 4 damage and destroy the 3/3 Soldier"
    );
}

#[test]
fn conspiracy_pregame_rules_and_double_agenda_fail_closed() {
    let vocab = test_vocab();
    let bond = compile_normal(
        &vocab,
        "Summoner's Bond",
        "",
        "Conspiracy",
        None,
        "Double agenda\nWhenever you cast a creature spell with one of the chosen names, you may search your library for a creature card with the other chosen name, reveal it, put it into your hand, then shuffle.",
    );
    let proc_card = compile_normal(
        &vocab,
        "Advantageous Proclamation",
        "",
        "Conspiracy",
        None,
        "Your minimum deck size is reduced by five.",
    );
    let backup = compile_normal(
        &vocab,
        "Backup Plan",
        "",
        "Conspiracy",
        None,
        "Draw an additional hand of seven cards as the game begins. Before taking mulligans, shuffle all but one of your hands into your library.",
    );
    let power_play = compile_normal(
        &vocab,
        "Power Play",
        "",
        "Conspiracy",
        None,
        "You are the starting player. If multiple players would be the starting player, one of those players is chosen at random.",
    );
    let realm = compile_normal(
        &vocab,
        "Sovereign's Realm",
        "",
        "Conspiracy",
        None,
        "Your starting deck can't have basic land cards and your starting hand size is five.\nExile a card from your hand: This turn, you may play basic lands from outside the game.\nBasic lands you control have \"{T}: Add one mana of any color.\"",
    );
    let ploy = compile_normal(
        &vocab,
        "Emissary's Ploy",
        "",
        "Conspiracy",
        None,
        "Before drawing your opening hand, choose 1, 2, or 3.\nYou may spend mana as though it were mana of any color to cast creature spells with mana value equal to the chosen number.",
    );

    let mut game = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Command,
                program: bond,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Command,
                program: proc_card,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Command,
                program: backup,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Command,
                program: power_play,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Command,
                program: realm,
            },
            SeedCard {
                card: CardId(6),
                owner: ALICE,
                destination: ObjectDestination::Command,
                program: ploy,
            },
        ],
        &[],
        Step::PrecombatMain,
    );

    // Pregame query hooks
    assert_eq!(game.minimum_deck_size_delta(ALICE), -5);
    assert_eq!(game.minimum_deck_size_delta(BOB), 0);
    assert_eq!(game.additional_opening_hands(ALICE), vec![7]);
    assert_eq!(game.starting_player_conspiracy_seats(), vec![ALICE]);
    assert_eq!(game.starting_hand_size_override(ALICE), Some(5));
    assert_eq!(game.starting_hand_size_override(BOB), None);

    // Emissary's Ploy pregame number choice: accepts 2, rejects 4 fail-closed.
    let ploy_id = object(&game, 6).id();
    assert!(game.choose_pregame_number(ploy_id, 4).is_err());
    assert!(game.choose_pregame_number(ploy_id, 2).is_ok());

    // Double Agenda: rejects identical or empty names fail-closed; accepts two distinct names.
    let bond_id = object(&game, 1).id();
    assert!(
        game.clone()
            .with_double_agenda(bond_id, "Grizzly Bears", "grizzly bears")
            .is_err()
    );
    assert!(
        game.clone()
            .with_double_agenda(bond_id, "", "Runeclaw Bear")
            .is_err()
    );
    let game = game
        .with_double_agenda(bond_id, "Grizzly Bears", "Runeclaw Bear")
        .expect("valid double agenda");
    assert!(object(&game, 1).face_down().is_some());
}

#[test]
fn camouflage_random_blocker_piles_and_fail_closed_validation() {
    let vocab = test_vocab();
    let camouflage = compile_normal(
        &vocab,
        "Camouflage",
        "{G}",
        "Instant",
        None,
        "Cast this spell only during your declare attackers step.\nThis turn, instead of declaring blockers, each defending player chooses any number of creatures they control and divides them into a number of piles equal to the number of attacking creatures for whom that player is the defending player. Creatures those players control that can block additional creatures may likewise be put into additional piles. Assign each pile to a different one of those attacking creatures at random. Each creature in a pile that can block the creature that pile is assigned to does so. (Piles can be empty.)",
    );
    let flyer = compile_normal(
        &vocab,
        "Wind Drake",
        "{2}{U}",
        "Creature — Drake",
        Some(("2", "2")),
        "Flying, haste",
    );
    let ground_att = compile_normal(
        &vocab,
        "Grizzly Bears",
        "{1}{G}",
        "Creature — Bear",
        Some(("2", "2")),
        "Haste",
    );
    let ground_blk = vanilla_creature(&vocab, "Hill Giant", "3", "3", "Giant");
    let forest = compile_normal(
        &vocab,
        "Forest",
        "",
        "Basic Land — Forest",
        None,
        "{T}: Add {G}.",
    );

    let mut game = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: camouflage,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: flyer,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: ground_att,
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: ground_blk,
            },
            SeedCard {
                card: CardId(5),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: forest,
            },
        ],
        &[],
        Step::PrecombatMain,
    );

    let flyer_id = object(&game, 2).id();
    let bear_id = object(&game, 3).id();
    let giant_id = object(&game, 4).id();
    let forest_id = object(&game, 5).id();

    // Fail-closed: Camouflage not active yet.
    assert!(!game.camouflage_blockers_active());
    assert!(
        game.resolve_camouflage_blocker_piles(BOB, &[vec![giant_id], vec![]], 42)
            .is_err()
    );

    // Advance from PrecombatMain into DeclareAttackers, which opens the attacker declaration prompt.
    while game.pending_decision().is_none() {
        game = pass_both(game);
    }

    // Declare both attackers against Bob.
    game = reply(
        &game,
        DecisionReply::DeclareAttackers(vec![
            AttackDeclaration {
                attacker: flyer_id,
                defender: BOB,
                defending_planeswalker: None,
            },
            AttackDeclaration {
                attacker: bear_id,
                defender: BOB,
                defending_planeswalker: None,
            },
        ]),
    );

    // Tap Forest for {G} and cast Camouflage during Declare Attackers.
    let mana_ab = game
        .execution()
        .evaluated_characteristics()
        .unwrap()
        .get(forest_id)
        .unwrap()
        .abilities
        .mana[0];
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: forest_id,
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(mana_ab),
        },
    )
    .into_state();
    let camo_id = object(&game, 1).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: camo_id,
            target: None,
            payment: cast_payment(&[(ManaType::Green, 1)]),
        },
    )
    .into_state();
    game = pass_both(game);
    assert!(game.camouflage_blockers_active());

    // Fail-closed: wrong pile count (1 instead of 2) rejected.
    assert!(
        game.resolve_camouflage_blocker_piles(BOB, &[vec![giant_id]], 1)
            .is_err()
    );
    // Fail-closed: normal creature placed in 2 piles rejected.
    assert!(
        game.resolve_camouflage_blocker_piles(BOB, &[vec![giant_id], vec![giant_id]], 1)
            .is_err()
    );

    // Valid 2-pile partition `[giant], []`: if assigned to Bear -> blocks Bear; if assigned to Flyer -> cannot legally block Flyer so 0 blocks!
    let mut saw_blocked_bear = false;
    let mut saw_unblocked_flyer = false;
    for seed in 0..32 {
        let pairs = game
            .resolve_camouflage_blocker_piles(BOB, &[vec![giant_id], vec![]], seed)
            .expect("valid piles");
        if pairs == vec![(giant_id, bear_id)] {
            saw_blocked_bear = true;
        } else if pairs.is_empty() {
            saw_unblocked_flyer = true;
        } else {
            panic!("unexpected illegal assignment: {pairs:?}");
        }
    }
    assert!(
        saw_blocked_bear && saw_unblocked_flyer,
        "random pile assignment must cover both legal and evasion-filtered outcomes"
    );
}

#[test]
fn ante_isolation_and_opt_in_demonic_attorney_and_darkpact() {
    let vocab = test_vocab();
    let attorney = compile_normal(
        &vocab,
        "Demonic Attorney",
        "{1}{B}{B}",
        "Sorcery",
        None,
        "Remove this card from your deck before playing if you're not playing for ante.\nEach player antes the top card of their library.",
    );
    let darkpact = compile_normal(
        &vocab,
        "Darkpact",
        "{B}{B}{B}",
        "Sorcery",
        None,
        "Remove this card from your deck before playing if you're not playing for ante.\nYou own target card in the ante. Exchange that card with the top card of your library.",
    );
    assert!(attorney.requires_ante);
    assert!(darkpact.requires_ante);

    // 1. Default non-ante game: Demonic Attorney leaves all libraries untouched (Ante isolated).
    let mut non_ante = start_game(
        vocab.clone(),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: attorney.clone(),
        }],
        &[(ALICE, ManaType::Black, 3)],
        Step::PrecombatMain,
    );
    assert!(!non_ante.is_playing_for_ante());
    let att_id = object(&non_ante, 1).id();
    non_ante = advance(
        &non_ante,
        ALICE,
        GameCommand::CastWithResources {
            spell: att_id,
            target: None,
            payment: cast_payment(&[(ManaType::Black, 3)]),
        },
    )
    .into_state();
    non_ante = pass_both(non_ante);
    let ante_count_off = non_ante
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Ante)
        .count();
    assert_eq!(
        ante_count_off, 0,
        "non-ante game must not move cards to Ante"
    );

    // Fail-closed: Darkpact cannot target an Ante card when playing_for_ante is false.
    let non_ante_dp = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: darkpact.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Ante,
                program: Program::artifact(None, vec![]),
            },
        ],
        &[(ALICE, ManaType::Black, 3)],
        Step::PrecombatMain,
    );
    assert!(
        non_ante_dp
            .advance(GameInput {
                basis: non_ante_dp.basis().clone(),
                actor: ALICE,
                command: GameCommand::CastWithResources {
                    spell: object(&non_ante_dp, 1).id(),
                    target: Some(TargetRef::Object(object(&non_ante_dp, 2).id())),
                    payment: cast_payment(&[(ManaType::Black, 3)]),
                },
            })
            .is_err(),
        "Darkpact must fail closed when targeting Ante in a non-ante game"
    );

    // 2. Opt-in ante game: Demonic Attorney antes top card of each player's library, then Darkpact exchanges!
    let mut ante_game = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: attorney,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: darkpact,
            },
        ],
        &[(ALICE, ManaType::Black, 6)],
        Step::PrecombatMain,
    );
    ante_game.enable_ante();
    assert!(ante_game.is_playing_for_ante());

    let att_id = object(&ante_game, 1).id();
    ante_game = advance(
        &ante_game,
        ALICE,
        GameCommand::CastWithResources {
            spell: att_id,
            target: None,
            payment: cast_payment(&[(ManaType::Black, 3)]),
        },
    )
    .into_state();
    ante_game = pass_both(ante_game);

    let ante_cards: Vec<(ObjectId, SeatId)> = ante_game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Ante)
        .map(|o| (o.id(), o.owner()))
        .collect();
    assert_eq!(ante_cards.len(), 2, "each player must have anted 1 card");

    // Cast Darkpact targeting Bob's anted card.
    let bobs_ante_id = ante_cards
        .iter()
        .find(|(_, owner)| *owner == BOB)
        .expect("Bob's anted card")
        .0;
    let bobs_ante_card_id = ante_game
        .execution()
        .window()
        .cards()
        .get(bobs_ante_id)
        .unwrap()
        .card_id()
        .unwrap();
    let alice_orig_top = *ante_game
        .execution()
        .window()
        .cards()
        .library(ALICE)
        .first()
        .expect("Alice top library card");
    let alice_orig_top_card_id = ante_game
        .execution()
        .window()
        .cards()
        .get(alice_orig_top)
        .unwrap()
        .card_id()
        .unwrap();

    let dp_id = object(&ante_game, 2).id();
    ante_game = advance(
        &ante_game,
        ALICE,
        GameCommand::CastWithResources {
            spell: dp_id,
            target: Some(TargetRef::Object(bobs_ante_id)),
            payment: cast_payment(&[(ManaType::Black, 3)]),
        },
    )
    .into_state();
    ante_game = pass_both(ante_game);

    // Bob's anted card is now owned by Alice and on top of Alice's library; Alice's original top card is now in Ante!
    let cards = ante_game.execution().window().cards();
    let moved_bob_card = cards
        .get(cards.current_identity(bobs_ante_card_id).unwrap())
        .unwrap();
    assert_eq!(
        moved_bob_card.owner(),
        ALICE,
        "Darkpact must transfer ownership to Alice"
    );
    assert_eq!(
        moved_bob_card.zone(),
        ObjectZone::Library(ALICE),
        "Darkpact must put targeted ante card on top of Alice's library"
    );
    let moved_alice_top = cards
        .get(cards.current_identity(alice_orig_top_card_id).unwrap())
        .unwrap();
    assert_eq!(
        moved_alice_top.zone(),
        ObjectZone::Ante,
        "Darkpact must move Alice's original top library card into Ante"
    );
}

#[test]
fn shahrazad_subgame_winner_and_nonwinner_life_loss() {
    let vocab = test_vocab();
    let shahrazad = compile_normal(
        &vocab,
        "Shahrazad",
        "{W}{W}",
        "Sorcery",
        None,
        "Players play a Magic subgame, using their libraries as their decks. Each player who doesn't win the subgame loses half their life, rounded up.",
    );

    let mut game = start_game(
        vocab.clone(),
        vec![SeedCard {
            card: CardId(1),
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: shahrazad,
        }],
        &[(ALICE, ManaType::White, 2)],
        Step::PrecombatMain,
    );

    let sh_id = object(&game, 1).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: sh_id,
            target: None,
            payment: cast_payment(&[(ManaType::White, 2)]),
        },
    )
    .into_state();
    game = pass_both(game);

    // Engine suspends with a ChoiceCategory::Subgame prompt asking for subgame winner(s).
    // Draw case (0 winners): both players didn't win -> both lose half their life rounded up!
    let draw_game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Players(vec![])),
    );
    assert_eq!(draw_game.execution().life_total(ALICE), Some(&10.into()));
    assert_eq!(draw_game.execution().life_total(BOB), Some(&10.into()));

    // Alice wins the subgame -> Bob loses half of 20 (10 -> 10), Alice stays at 20!
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Players(vec![ALICE])),
    );
    assert_eq!(game.execution().life_total(ALICE), Some(&20.into()));
    assert_eq!(game.execution().life_total(BOB), Some(&10.into()));
}

#[test]
fn chaos_orb_physical_flip_honor_system_nontoken_destroy() {
    let vocab = test_vocab();
    let orb = compile_normal(
        &vocab,
        "Chaos Orb",
        "{2}",
        "Artifact",
        None,
        "{1}, {T}: If this artifact is on the battlefield, flip it onto the battlefield from a height of at least one foot. If this artifact turns over completely at least once during the flip, destroy all nontoken permanents it touches. Then destroy this artifact.",
    );
    let bear = vanilla_creature(&vocab, "Grizzly Bears", "2", "2", "Bear");

    let mut game = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: orb,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bear,
            },
        ],
        &[(ALICE, ManaType::Colourless, 1)],
        Step::PrecombatMain,
    );

    let orb_id = object(&game, 1).id();
    let bear_id = object(&game, 2).id();
    let ab_id = game
        .execution()
        .evaluated_characteristics()
        .unwrap()
        .get(orb_id)
        .unwrap()
        .abilities
        .activated[0]
        .0;

    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: orb_id,
            ability: ActivatedAbilityId(ab_id),
            payment: pay_mana(&[(ManaType::Colourless, 1)]),
        },
    )
    .into_state();
    game = pass_both(game);

    // Step 1: Honor-system prompt — "Turned over completely" (option 0).
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
    );

    // Step 2: Honor-system prompt — touched permanents: Bear.
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![bear_id])),
    );

    // Both Bear (touched nontoken) and Chaos Orb (self-destroy) are in graveyards!
    assert_eq!(object(&game, 2).zone(), ObjectZone::Graveyard(BOB));
    assert_eq!(object(&game, 1).zone(), ObjectZone::Graveyard(ALICE));
}

#[test]
fn draft_colors_paliano_and_circled_colors_cryptic_spires() {
    let vocab = test_vocab();
    let paliano = compile_normal(
        &vocab,
        "Paliano, the High City",
        "",
        "Legendary Land",
        None,
        "Reveal this card as you draft it. The player to your right chooses a color, you choose another color, then the player to your left chooses a third color.\n{T}: Add one mana of any color chosen as you drafted cards named Paliano, the High City.",
    );
    let spires = compile_normal(
        &vocab,
        "Cryptic Spires",
        "",
        "Land",
        None,
        "As you create your deck, circle two of the colors below.\nThis land enters tapped.\n{T}: Add one mana of either of the circled colors.",
    );

    let mut game = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: paliano,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: spires,
            },
        ],
        &[],
        Step::PrecombatMain,
    );

    game.draft_notes_mut().note_colors(
        ALICE,
        "Paliano, the High City",
        ColorMask::from_color(Color::White).union(ColorMask::from_color(Color::Blue)),
    );
    game.draft_notes_mut().set_circled_colors(
        CardId(2),
        ColorMask::from_color(Color::Red).union(ColorMask::from_color(Color::Green)),
    );

    assert!(
        game.draft_notes()
            .noted_colors(ALICE, "Paliano, the High City")
            .contains(Color::White)
    );
    assert!(
        game.draft_notes()
            .noted_colors(ALICE, "Paliano, the High City")
            .contains(Color::Blue)
    );
    assert!(
        !game
            .draft_notes()
            .noted_colors(ALICE, "Paliano, the High City")
            .contains(Color::Black)
    );
    assert!(
        game.draft_notes()
            .circled_colors(CardId(2))
            .contains(Color::Red)
    );
    assert!(
        game.draft_notes()
            .circled_colors(CardId(2))
            .contains(Color::Green)
    );

    // Activate Paliano, the High City at runtime -> mana ability prompts for White or Blue;
    // un-noted color (Black) fails closed, and choosing Blue adds +1 U!
    let paliano_id = object(&game, 1).id();
    let paliano_ab = game
        .execution()
        .evaluated_characteristics()
        .unwrap()
        .get(paliano_id)
        .unwrap()
        .abilities
        .mana[0];
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: paliano_id,
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(paliano_ab),
        },
    )
    .into_state();
    // Un-noted color must be rejected fail-closed
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::Reply {
                decision: game.pending_decision().expect("mana color prompt").id(),
                choice: DecisionReply::ManaColor(ManaType::Black),
            },
        })
        .is_err(),
        "Paliano must reject un-noted color Black"
    );
    game = reply(&game, DecisionReply::ManaColor(ManaType::Blue));
    assert_eq!(game.execution().mana(ALICE, ManaType::Blue), 1.into());

    // Activate Cryptic Spires at runtime -> mana ability prompts for Red or Green;
    // un-circled color (White) fails closed, and choosing Red adds +1 R!
    let spires_id = object(&game, 2).id();
    let spires_ab = game
        .execution()
        .evaluated_characteristics()
        .unwrap()
        .get(spires_id)
        .unwrap()
        .abilities
        .mana[0];
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateMana {
            source: spires_id,
            ability: spellwake_engine::mana::ManaAbilityRef::Printed(spires_ab),
        },
    )
    .into_state();
    assert!(
        game.advance(GameInput {
            basis: game.basis().clone(),
            actor: ALICE,
            command: GameCommand::Reply {
                decision: game.pending_decision().expect("mana color prompt").id(),
                choice: DecisionReply::ManaColor(ManaType::White),
            },
        })
        .is_err(),
        "Cryptic Spires must reject un-circled color White"
    );
    game = reply(&game, DecisionReply::ManaColor(ManaType::Red));
    assert_eq!(game.execution().mana(ALICE, ManaType::Red), 1.into());
}
