//! Live `GameState` regression tests for Phase B2 systemic CR fixes (remaining non-tier3_complex
//! bugs from Phase A):
//! 1. Circles / Runes of Protection one-shot "next time" damage prevention (CR 615.4).
//! 2. Chain spells interactive retargeting when `copy_controller.is_some()` (CR 707.10c).
//! 3. Dredge draw replacement (CR 702.52a) including multi-draw decline/accept & library threshold.
//! 4. Amplify interactive hand-reveal (CR 702.38a) including 0-reveal, subset reveal, Kindred
//!    cards sharing creature types, and `RulesOccurrence::HandCardRevealed`.
//! 5. Awaken alternative cost (CR 702.113a) on both untargeted (*Planar Outburst*) and targeted
//!    (*Ruinous Path*) spells.
//! 6. Madness on v2 discard (*Kitchen Imp*, verifying Blackwell commit `fb9d4c901` holds).

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    characteristics::KeywordAbility,
    combat::CombatRules,
    damage::DamageSourceId,
    effects::{
        CopyTargetChoice, CounterKind, DecisionReply, DrawReplacementChoice, DrawReplacementDomain,
        OptionalEffectChoice, SeedCard, ZoneReplacementReply, ZoneReplacementRequest,
    },
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate, RuleFrame},
    mana::{CastingPayment, FloatingMana, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    occurrence::{RulesOccurrence, RulesRecord},
    priority::{PriorityPhase, SeatId},
    program::{CardType, Program},
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::PromptChoiceReply,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Bear",
        "Beast",
        "Dog",
        "Elemental",
        "Human",
        "Imp",
        "Plant",
        "Shaman",
        "Shapeshifter",
        "Skeleton",
        "Troll",
        "Vampire",
        "Wizard",
        "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("stage3-phase-b2-fixes".into(), [12u8; 32], members)
            .expect("vocab"),
    )
}

fn compile_card(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    type_line: &str,
    mana_cost: Option<&str>,
    pt: Option<(&str, &str)>,
    oracle_text: &str,
) -> Program {
    let card = InventoryCard {
        scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
        oracle_id: Some("00000000-0000-0000-0000-000000000003".to_string()),
        name: name.to_string(),
        layout: "normal".to_string(),
        faces: vec![CatalogFace {
            name: name.to_string(),
            type_line: Some(type_line.to_string()),
            oracle_text: Some(oracle_text.to_string()),
            mana_cost: mana_cost.map(str::to_string),
            power: pt.map(|(p, _)| p.to_string()),
            toughness: pt.map(|(_, t)| t.to_string()),
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "stage3-phase-b2-fixes",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
}

fn start_game_with_library(
    vocab: Arc<CreatureTypeVocabulary>,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    alice_lib: usize,
    bob_lib: usize,
) -> GameState {
    for i in 0..alice_lib {
        cards.push(SeedCard {
            card: CardId(1000 + i as u64),
            owner: ALICE,
            destination: ObjectDestination::LibraryBottom,
            program: Program::artifact(None, vec![]),
        });
    }
    for i in 0..bob_lib {
        cards.push(SeedCard {
            card: CardId(2000 + i as u64),
            owner: BOB,
            destination: ObjectDestination::LibraryBottom,
            program: Program::artifact(None, vec![]),
        });
    }
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "stage3-phase-b2-fixes".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "stage3-phase-b2-fixes-v1".into(),
        "stage3-phase-b2-fixes".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let seed = GameSeed::with_uniform_life(
        vec![ALICE, BOB],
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
    );
    GameState::initialize_scheduled(
        GameId(1),
        context,
        seed,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .expect("init game")
    .into_state()
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    start_game_with_library(vocab, cards, mana, 6, 6)
}

fn object(game: &GameState, card: u64) -> &GameObject {
    let cards = game.execution().window().cards();
    cards
        .get(cards.current_identity(CardId(card)).expect("card id"))
        .expect("object")
}

fn first_battlefield_activated_id(
    game: &GameState,
    obj: ObjectId,
) -> spellwake_engine::activated::ActivatedAbilityId {
    game.execution()
        .copiable_program(obj)
        .expect("program")
        .activated
        .iter()
        .find(|ab| {
            matches!(
                ab.source_cost,
                spellwake_engine::activated::SourceCost::None
                    | spellwake_engine::activated::SourceCost::Tap
            )
        })
        .expect("battlefield activated ability")
        .id
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> NativeCandidate {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: command.clone(),
    })
    .unwrap_or_else(|e| panic!("command {command:?} failed: {e:?}"))
}

fn pass(game: &GameState) -> GameState {
    let WindowPhase::Priority(PriorityPhase::Ready { holder }) = game.execution().window().phase()
    else {
        panic!(
            "expected priority, got {:?}, pending={:?}",
            game.execution().window().phase(),
            game.pending_decision()
        );
    };
    advance(game, holder, GameCommand::Pass).into_state()
}

fn resolve_top(game: &GameState) -> GameState {
    let mut g = game.clone();
    for _ in 0..2 {
        g = pass(&g);
    }
    g
}

fn reply_candidate(game: &GameState, choice: DecisionReply) -> NativeCandidate {
    let pending = game.pending_decision().expect("expected pending decision");
    advance(
        game,
        pending.chooser(),
        GameCommand::Reply {
            decision: pending.id(),
            choice,
        },
    )
}

fn reply(game: &GameState, choice: DecisionReply) -> GameState {
    reply_candidate(game, choice).into_state()
}

fn pay_mana(items: &[(ManaType, i64)]) -> Option<ManaPayment> {
    Some(ManaPayment {
        from_lots: Default::default(),
        spend: items
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
    })
}

fn life(game: &GameState, seat: SeatId) -> RulesInteger {
    game.execution().life_total(seat).expect("life").clone()
}

fn hand_len(game: &GameState, seat: SeatId) -> usize {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(seat))
        .count()
}

// ---------------------------------------------------------------------------
// 1. Circles & Runes of Protection: one-shot "next time" prevention (CR 615.4)
// ---------------------------------------------------------------------------

#[test]
fn circle_of_protection_red_and_rune_of_protection_blue_are_one_shot() {
    let vocab = test_vocab();

    let cop_red = compile_card(
        &vocab,
        "Circle of Protection: Red",
        "Enchantment",
        Some("{1}{W}"),
        None,
        "{1}: The next time a red source of your choice would deal damage to you this turn, prevent that damage.",
    );
    let rune_blue = compile_card(
        &vocab,
        "Rune of Protection: Blue",
        "Enchantment",
        Some("{1}{W}"),
        None,
        "{W}: The next time a blue source of your choice would deal damage to you this turn, prevent that damage.\nCycling {2} ({2}, Discard this card: Draw a card.)",
    );
    let red_pinger = compile_card(
        &vocab,
        "Cinder Pyromancer",
        "Creature — Elemental Shaman",
        Some("{2}{R}"),
        Some(("1", "1")),
        "Haste\n{T}: This creature deals 1 damage to target player or planeswalker.",
    );
    let blue_pinger = compile_card(
        &vocab,
        "Tim the Enchanter",
        "Creature — Human Wizard",
        Some("{2}{U}"),
        Some(("1", "1")),
        "Haste\n{T}: This creature deals 1 damage to any target.",
    );
    let untap_spell = compile_card(
        &vocab,
        "Refocus",
        "Instant",
        Some("{1}{U}"),
        None,
        "Untap target creature.\nDraw a card.",
    );

    let mut game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: cop_red,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: rune_blue,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: red_pinger,
            },
            SeedCard {
                card: CardId(4),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: blue_pinger,
            },
            SeedCard {
                card: CardId(5),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: untap_spell.clone(),
            },
            SeedCard {
                card: CardId(6),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: untap_spell,
            },
        ],
        &[
            (ALICE, ManaType::White, 2),
            (ALICE, ManaType::Colourless, 2),
            (BOB, ManaType::Blue, 4),
            (BOB, ManaType::Colourless, 4),
        ],
    );

    let cop_id = object(&game, 1).id();
    let rune_id = object(&game, 2).id();
    let red_id = object(&game, 3).id();
    let blue_id = object(&game, 4).id();
    let cop_ab = first_battlefield_activated_id(&game, cop_id);
    let rune_ab = first_battlefield_activated_id(&game, rune_id);
    let red_ab = first_battlefield_activated_id(&game, red_id);
    let blue_ab = first_battlefield_activated_id(&game, blue_id);

    // 1. Alice activates Circle of Protection: Red once and chooses the red pinger.
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: cop_id,
            ability: cop_ab,
            payment: pay_mana(&[(ManaType::Colourless, 1)]),
        },
    )
    .into_state();
    game = resolve_top(&game);
    let chosen_red = match game.pending_decision().map(|d| d.frame()) {
        Some(RuleFrame::DamageSourceChoice(frame)) => {
            assert_eq!(frame.chooser(), ALICE);
            frame
                .sources()
                .iter()
                .copied()
                .find(|src| matches!(src, DamageSourceId::Object(id) if *id == red_id))
                .expect("red pinger must be a legal red damage source")
        }
        other => panic!("expected DamageSourceChoice for CoP: Red, got {other:?}"),
    };
    game = reply(&game, DecisionReply::ChooseDamageSource(chosen_red));
    assert_eq!(life(&game, ALICE), 20.into());

    // Pass priority to Bob; Bob pings Alice ONCE -> must be PREVENTED (Alice stays at 20).
    game = pass(&game);
    game = advance(
        &game,
        BOB,
        GameCommand::ActivateAbility {
            source: red_id,
            ability: red_ab,
            target: TargetRef::Player(ALICE),
            payment: None,
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        life(&game, ALICE),
        20.into(),
        "first damage event from chosen red source must be prevented by CoP: Red"
    );

    // Bob untaps red pinger with Refocus and pings Alice a SECOND time in the same turn ->
    // CoP: Red is one-shot, so this second damage event MUST NOT be prevented (Alice drops to 19)!
    game = pass(&game);
    let refocus1 = object(&game, 5).id();
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: refocus1,
            target: Some(TargetRef::Object(red_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    game = pass(&game);
    game = advance(
        &game,
        BOB,
        GameCommand::ActivateAbility {
            source: red_id,
            ability: red_ab,
            target: TargetRef::Player(ALICE),
            payment: None,
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        life(&game, ALICE),
        19.into(),
        "second damage event from same red source in same turn must NOT be prevented by one-shot CoP: Red"
    );

    // 2. Now Alice activates Rune of Protection: Blue once, chooses the blue pinger.
    game = advance(
        &game,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: rune_id,
            ability: rune_ab,
            payment: pay_mana(&[(ManaType::White, 1)]),
        },
    )
    .into_state();
    game = resolve_top(&game);
    let chosen_blue = match game.pending_decision().map(|d| d.frame()) {
        Some(RuleFrame::DamageSourceChoice(frame)) => {
            assert_eq!(frame.chooser(), ALICE);
            frame
                .sources()
                .iter()
                .copied()
                .find(|src| matches!(src, DamageSourceId::Object(id) if *id == blue_id))
                .expect("blue pinger must be a legal blue damage source")
        }
        other => panic!("expected DamageSourceChoice for Rune: Blue, got {other:?}"),
    };
    game = reply(&game, DecisionReply::ChooseDamageSource(chosen_blue));

    // Bob pings Alice ONCE with blue pinger -> prevented (Alice stays at 19).
    game = pass(&game);
    game = advance(
        &game,
        BOB,
        GameCommand::ActivateAbility {
            source: blue_id,
            ability: blue_ab,
            target: TargetRef::Player(ALICE),
            payment: None,
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        life(&game, ALICE),
        19.into(),
        "first damage event from chosen blue source must be prevented by Rune of Protection: Blue"
    );

    // Bob untaps blue pinger and pings Alice a SECOND time -> NOT prevented (Alice drops to 18).
    game = pass(&game);
    let refocus2 = object(&game, 6).id();
    game = advance(
        &game,
        BOB,
        GameCommand::CastWithResources {
            spell: refocus2,
            target: Some(TargetRef::Object(blue_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    game = pass(&game);
    game = advance(
        &game,
        BOB,
        GameCommand::ActivateAbility {
            source: blue_id,
            ability: blue_ab,
            target: TargetRef::Player(ALICE),
            payment: None,
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        life(&game, ALICE),
        18.into(),
        "second damage event from same blue source in same turn must NOT be prevented by one-shot Rune of Protection: Blue"
    );
}

// ---------------------------------------------------------------------------
// 2. Chain spells: copy controller interactively retargets copy (CR 707.10c)
// ---------------------------------------------------------------------------

#[test]
fn chain_of_plasma_and_chain_of_acid_prompt_copy_controller_to_retarget() {
    let vocab = test_vocab();

    let chain_of_plasma = compile_card(
        &vocab,
        "Chain of Plasma",
        "Instant",
        Some("{1}{R}"),
        None,
        "Chain of Plasma deals 3 damage to any target. Then that player or that permanent's controller may discard a card. If the player does, they may copy this spell and may choose a new target for that copy.",
    );
    let chain_of_acid = compile_card(
        &vocab,
        "Chain of Acid",
        "Sorcery",
        Some("{3}{G}"),
        None,
        "Destroy target noncreature permanent. Then that permanent's controller may copy this spell and may choose a new target for that copy.",
    );
    let dummy_hand_card = Program::artifact(None, vec![]);
    let plains = compile_card(
        &vocab,
        "Plains",
        "Basic Land — Plains",
        None,
        None,
        "{T}: Add {W}.",
    );

    // --- Part A: Chain of Plasma ---
    let mut game = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: chain_of_plasma,
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Hand,
                program: dummy_hand_card.clone(),
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: dummy_hand_card,
            },
        ],
        &[(ALICE, ManaType::Red, 1), (ALICE, ManaType::Colourless, 1)],
    );

    let plasma_id = object(&game, 1).id();
    let bob_hand_card = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: plasma_id,
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert_eq!(
        life(&game, BOB),
        17.into(),
        "Chain of Plasma must deal 3 damage to Bob"
    );

    // Bob is offered the optional discard -> Bob accepts and discards card 2, then accepts copy,
    // then MUST receive RuleFrame::CopyTargets with chooser == BOB!
    let mut saw_bob_copy_retarget = false;
    for _ in 0..10 {
        let Some(decision) = game.pending_decision() else {
            break;
        };
        let chooser = decision.chooser();
        match decision.frame() {
            RuleFrame::OptionalEffect(_) => {
                assert_eq!(chooser, BOB);
                game = reply(
                    &game,
                    DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                );
            }
            RuleFrame::ResolutionSelect(_) => {
                assert_eq!(chooser, BOB);
                game = reply(&game, DecisionReply::SelectResolution(vec![bob_hand_card]));
            }
            RuleFrame::CopyTargets(_) => {
                assert_eq!(
                    chooser, BOB,
                    "copy controller (Bob) must be prompted to choose new targets for Chain of Plasma copy"
                );
                saw_bob_copy_retarget = true;
                game = reply(
                    &game,
                    DecisionReply::CopyTargets(CopyTargetChoice::Change(TargetRef::Player(ALICE))),
                );
                break;
            }
            other => panic!("unexpected decision during Chain of Plasma resolution: {other:?}"),
        }
    }
    assert!(
        saw_bob_copy_retarget,
        "Chain of Plasma MUST prompt Bob with CopyTargets to retarget the copy"
    );

    // Resolve Bob's copy targeting Alice -> deals 3 damage to Alice, Alice declines discard.
    game = resolve_top(&game);
    assert_eq!(
        life(&game, ALICE),
        17.into(),
        "redirected Chain of Plasma copy must deal 3 damage to Alice"
    );
    if let Some(decision) = game.pending_decision() {
        assert!(matches!(decision.frame(), RuleFrame::OptionalEffect(_)));
        assert_eq!(decision.chooser(), ALICE);
        game = reply(
            &game,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
        );
    }
    assert!(game.pending_decision().is_none());

    // --- Part B: Chain of Acid ---
    let mut acid_game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: chain_of_acid,
            },
            SeedCard {
                card: CardId(11),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: plains.clone(),
            },
            SeedCard {
                card: CardId(12),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plains,
            },
        ],
        &[
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Colourless, 3),
        ],
    );

    let acid_id = object(&acid_game, 10).id();
    let bob_plains = object(&acid_game, 11).id();
    let alice_plains = object(&acid_game, 12).id();
    acid_game = advance(
        &acid_game,
        ALICE,
        GameCommand::CastWithResources {
            spell: acid_id,
            target: Some(TargetRef::Object(bob_plains)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1), (ManaType::Colourless, 3)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    acid_game = resolve_top(&acid_game);
    assert_eq!(
        object(&acid_game, 11).zone(),
        ObjectZone::Graveyard(BOB),
        "Chain of Acid must destroy Bob's Plains"
    );

    let mut saw_acid_retarget = false;
    for _ in 0..6 {
        let Some(decision) = acid_game.pending_decision() else {
            break;
        };
        let chooser = decision.chooser();
        match decision.frame() {
            RuleFrame::OptionalEffect(_) => {
                assert_eq!(chooser, BOB);
                acid_game = reply(
                    &acid_game,
                    DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                );
            }
            RuleFrame::CopyTargets(_) => {
                assert_eq!(
                    chooser, BOB,
                    "Bob must be prompted to retarget Chain of Acid copy"
                );
                saw_acid_retarget = true;
                acid_game = reply(
                    &acid_game,
                    DecisionReply::CopyTargets(CopyTargetChoice::Change(TargetRef::Object(
                        alice_plains,
                    ))),
                );
                break;
            }
            other => panic!("unexpected decision during Chain of Acid resolution: {other:?}"),
        }
    }
    assert!(
        saw_acid_retarget,
        "Chain of Acid MUST prompt Bob with CopyTargets"
    );

    acid_game = resolve_top(&acid_game);
    assert_eq!(
        object(&acid_game, 12).zone(),
        ObjectZone::Graveyard(ALICE),
        "redirected Chain of Acid copy must destroy Alice's Plains"
    );
    if let Some(decision) = acid_game.pending_decision() {
        assert!(matches!(decision.frame(), RuleFrame::OptionalEffect(_)));
        assert_eq!(decision.chooser(), ALICE);
        acid_game = reply(
            &acid_game,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
        );
    }
    assert!(acid_game.pending_decision().is_none());
}

// ---------------------------------------------------------------------------
// 3. Dredge draw replacement (CR 702.52a)
// ---------------------------------------------------------------------------

#[test]
fn dredge_replaces_draw_mills_n_and_returns_card_to_hand() {
    let vocab = test_vocab();

    let mossdog = compile_card(
        &vocab,
        "Greater Mossdog",
        "Creature — Plant Dog",
        Some("{3}{G}"),
        Some(("3", "3")),
        "Dredge 3 (If you would draw a card, you may mill three cards instead. If you do, return this card from your graveyard to your hand.)",
    );
    let divination = compile_card(
        &vocab,
        "Divination",
        "Sorcery",
        Some("{2}{U}"),
        None,
        "Draw two cards.",
    );

    // Branch A & B base: Alice has 4 cards in library and Greater Mossdog (Dredge 3) in graveyard.
    let base_game = start_game_with_library(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: mossdog.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: divination.clone(),
            },
        ],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 2)],
        4,
        4,
    );

    let div_id = object(&base_game, 2).id();
    let mossdog_id = object(&base_game, 1).id();
    let cast_game = advance(
        &base_game,
        ALICE,
        GameCommand::CastWithResources {
            spell: div_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 2)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    let resolving = resolve_top(&cast_game);

    // First draw of Divination MUST offer DrawReplacementDomain::Dredge containing Greater Mossdog.
    match resolving
        .pending_decision()
        .map(|d| (d.chooser(), d.frame()))
    {
        Some((chooser, RuleFrame::DrawReplacement(frame))) => {
            assert_eq!(chooser, ALICE);
            assert_eq!(
                frame.domain,
                DrawReplacementDomain::Dredge(vec![mossdog_id])
            );
        }
        other => panic!("expected Dredge prompt on first draw, got {other:?}"),
    }

    // Branch A: Accept Dredge on 1st draw -> mill 3, return Mossdog to hand, then 2nd draw draws
    // the 1 remaining library card normally.
    let branch_a = reply(
        &resolving,
        DecisionReply::DrawReplacement(DrawReplacementChoice::Dredge(Some(mossdog_id))),
    );
    assert!(
        branch_a.pending_decision().is_none(),
        "second draw should resolve normally without Dredge after Mossdog moved to hand"
    );
    assert_eq!(
        object(&branch_a, 1).zone(),
        ObjectZone::Hand(ALICE),
        "Greater Mossdog must return from graveyard to Alice's hand"
    );
    assert_eq!(
        branch_a.execution().window().cards().library(ALICE).len(),
        0,
        "4 library cards - 3 milled - 1 drawn = 0 remaining"
    );
    assert_eq!(
        hand_len(&branch_a, ALICE),
        2,
        "Alice should hold Greater Mossdog + 1 card drawn from 2nd draw"
    );
    // 3 milled + Divination = 4 cards in Alice's graveyard.
    assert_eq!(
        branch_a.execution().window().cards().graveyard(ALICE).len(),
        4
    );

    // Branch B: Decline Dredge on 1st draw -> draws 1 card (3 left in library), then 2nd draw
    // MUST STILL offer Dredge 3! Accepting it mills the remaining 3 cards and returns Mossdog.
    let after_decline = reply(
        &resolving,
        DecisionReply::DrawReplacement(DrawReplacementChoice::Dredge(None)),
    );
    match after_decline
        .pending_decision()
        .map(|d| (d.chooser(), d.frame()))
    {
        Some((chooser, RuleFrame::DrawReplacement(frame))) => {
            assert_eq!(chooser, ALICE);
            assert_eq!(
                frame.domain,
                DrawReplacementDomain::Dredge(vec![mossdog_id])
            );
        }
        other => {
            panic!("expected Dredge prompt again on 2nd draw after declining 1st, got {other:?}")
        }
    }
    let branch_b = reply(
        &after_decline,
        DecisionReply::DrawReplacement(DrawReplacementChoice::Dredge(Some(mossdog_id))),
    );
    assert_eq!(object(&branch_b, 1).zone(), ObjectZone::Hand(ALICE));
    assert_eq!(
        branch_b.execution().window().cards().library(ALICE).len(),
        0
    );
    assert_eq!(hand_len(&branch_b, ALICE), 2);

    // Branch C (CR 702.52a): With only 2 cards in library, Dredge 3 CANNOT be chosen and must NOT
    // be offered.
    let small_lib = start_game_with_library(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: mossdog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: divination,
            },
        ],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 2)],
        2,
        4,
    );
    let div_small = object(&small_lib, 2).id();
    let small_cast = advance(
        &small_lib,
        ALICE,
        GameCommand::CastWithResources {
            spell: div_small,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 2)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    let small_done = resolve_top(&small_cast);
    assert!(
        small_done.pending_decision().is_none(),
        "Dredge 3 must not be offered when library has only 2 cards"
    );
    assert_eq!(
        object(&small_done, 1).zone(),
        ObjectZone::Graveyard(ALICE),
        "Greater Mossdog stays in graveyard when library < 3"
    );
    assert_eq!(hand_len(&small_done, ALICE), 2);
}

// ---------------------------------------------------------------------------
// 4. Amplify interactive hand-reveal including Kindred cards (CR 702.38a)
// ---------------------------------------------------------------------------

#[test]
fn amplify_prompts_optional_reveal_and_includes_kindred_cards() {
    let vocab = test_vocab();

    let glowering_rogon = compile_card(
        &vocab,
        "Glowering Rogon",
        "Creature — Beast",
        Some("{5}{G}"),
        Some(("4", "4")),
        "Amplify 1 (As this creature enters, put a +1/+1 counter on it for each Beast card you reveal in your hand.)",
    );
    let beast_card = compile_card(
        &vocab,
        "Leatherback Baloth",
        "Creature — Beast",
        Some("{G}{G}{G}"),
        Some(("4", "5")),
        "",
    );
    let kindred_changeling = compile_card(
        &vocab,
        "Crib Swap",
        "Kindred Instant — Shapeshifter",
        Some("{2}{W}"),
        None,
        "Changeling (This card is every creature type.)\nExile target creature. Its controller creates a 1/1 colorless Shapeshifter creature token with changeling.",
    );
    let grizzly_bears = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );

    let base_game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: glowering_rogon,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: beast_card,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: kindred_changeling,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: grizzly_bears,
            },
        ],
        &[
            (ALICE, ManaType::Green, 1),
            (ALICE, ManaType::Colourless, 5),
        ],
    );

    let rogon_id = object(&base_game, 1).id();
    let beast_id = object(&base_game, 2).id();
    let crib_id = object(&base_game, 3).id();
    let bear_id = object(&base_game, 4).id();

    let cast_game = advance(
        &base_game,
        ALICE,
        GameCommand::CastWithResources {
            spell: rogon_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Green, 1), (ManaType::Colourless, 5)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    let resolving = resolve_top(&cast_game);

    // Must offer ZoneReplacementRequest::Amplify with Beast + Kindred Changeling, NOT Bear!
    match resolving
        .pending_decision()
        .map(|d| (d.chooser(), d.frame()))
    {
        Some((chooser, RuleFrame::ZoneReplacement(frame))) => {
            assert_eq!(chooser, ALICE);
            match frame.request() {
                ZoneReplacementRequest::Amplify { choices, .. } => {
                    assert!(
                        choices.contains(&beast_id),
                        "Beast creature must be revealable"
                    );
                    assert!(
                        choices.contains(&crib_id),
                        "Kindred Instant with Changeling shares Beast and must be revealable (CR 702.38a)"
                    );
                    assert!(
                        !choices.contains(&bear_id),
                        "Bear does not share a creature type with Beast and must NOT be offered"
                    );
                    assert_eq!(choices.len(), 2);
                }
                other => panic!("expected Amplify request, got {other:?}"),
            }
        }
        other => panic!("expected ZoneReplacement(Amplify) decision, got {other:?}"),
    }

    // Branch A: Reveal 0 cards -> enters with 0 +1/+1 counters (4/4).
    let reveal_zero = reply(
        &resolving,
        DecisionReply::ZoneReplacement(ZoneReplacementReply::Amplify(None)),
    );
    assert!(reveal_zero.pending_decision().is_none());
    assert_eq!(object(&reveal_zero, 1).zone(), ObjectZone::Battlefield);
    assert_eq!(
        reveal_zero
            .execution()
            .counters_of_kind(object(&reveal_zero, 1).id(), CounterKind::PlusOne),
        0.into(),
        "revealing 0 cards must put 0 +1/+1 counters on Glowering Rogon"
    );

    // Branch B: Reveal BOTH the Beast creature AND the Kindred Changeling card ->
    // enters with 2 +1/+1 counters (6/6) and emits RulesOccurrence::HandCardRevealed!
    let step1 = reply_candidate(
        &resolving,
        DecisionReply::ZoneReplacement(ZoneReplacementReply::Amplify(Some(beast_id))),
    );
    let mut revealed_cards = Vec::new();
    for rec in &step1.rules_journal().records {
        if let RulesRecord::Event(ev) = rec {
            for occ in &ev.occurrences {
                if let RulesOccurrence::HandCardRevealed { object } = &occ.value {
                    revealed_cards.push(object.id());
                }
            }
        }
    }
    let after_first = step1.into_state();
    match after_first.pending_decision().map(|d| d.frame()) {
        Some(RuleFrame::ZoneReplacement(frame)) => match frame.request() {
            ZoneReplacementRequest::Amplify { choices, .. } => {
                assert_eq!(
                    choices,
                    &[crib_id],
                    "only unrevealed Crib Swap should remain"
                );
            }
            other => panic!("expected second Amplify prompt, got {other:?}"),
        },
        other => panic!("expected second Amplify prompt for remaining choice, got {other:?}"),
    }
    let step2 = reply_candidate(
        &after_first,
        DecisionReply::ZoneReplacement(ZoneReplacementReply::Amplify(Some(crib_id))),
    );
    for rec in &step2.rules_journal().records {
        if let RulesRecord::Event(ev) = rec {
            for occ in &ev.occurrences {
                if let RulesOccurrence::HandCardRevealed { object } = &occ.value {
                    revealed_cards.push(object.id());
                }
            }
        }
    }
    let reveal_both = step2.into_state();
    assert!(reveal_both.pending_decision().is_none());
    assert_eq!(object(&reveal_both, 1).zone(), ObjectZone::Battlefield);
    assert_eq!(
        reveal_both
            .execution()
            .counters_of_kind(object(&reveal_both, 1).id(), CounterKind::PlusOne),
        2.into(),
        "revealing Beast + Kindred Changeling for Amplify 1 must put 2 +1/+1 counters on Glowering Rogon"
    );
    assert!(
        revealed_cards.contains(&beast_id) && revealed_cards.contains(&crib_id),
        "Amplify must emit HandCardRevealed for every revealed card, got {revealed_cards:?}"
    );
}

// ---------------------------------------------------------------------------
// 5. Awaken alternative cost (CR 702.113a) - untargeted & targeted spells
// ---------------------------------------------------------------------------

#[test]
fn awaken_animates_target_land_with_counters_and_haste() {
    let vocab = test_vocab();

    let planar_outburst = compile_card(
        &vocab,
        "Planar Outburst",
        "Sorcery",
        Some("{3}{W}{W}"),
        None,
        "Destroy all nonland creatures.\nAwaken 4—{5}{W}{W}{W} (If you cast this spell for {5}{W}{W}{W}, also put four +1/+1 counters on target land you control and it becomes a 0/0 Elemental creature with haste. It's still a land.)",
    );
    let ruinous_path = compile_card(
        &vocab,
        "Ruinous Path",
        "Sorcery",
        Some("{1}{B}{B}"),
        None,
        "Destroy target creature or planeswalker.\nAwaken 4—{5}{B}{B} (If you cast this spell for {5}{B}{B}, also put four +1/+1 counters on target land you control and it becomes a 0/0 Elemental creature with haste. It's still a land.)",
    );
    let plains = compile_card(
        &vocab,
        "Plains",
        "Basic Land — Plains",
        None,
        None,
        "{T}: Add {W}.",
    );
    let swamp = compile_card(
        &vocab,
        "Swamp",
        "Basic Land — Swamp",
        None,
        None,
        "{T}: Add {B}.",
    );
    let bears = compile_card(
        &vocab,
        "Grizzly Bears",
        "Creature — Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    );
    let elemental_id = vocab.resolve_label("Elemental").expect("Elemental subtype");

    // --- Part A: Planar Outburst (untargeted base + Awaken 4—{5}{W}{W}{W}) ---
    let mut game = start_game(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: planar_outburst,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: plains,
            },
            SeedCard {
                card: CardId(3),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bears.clone(),
            },
        ],
        &[
            (ALICE, ManaType::White, 3),
            (ALICE, ManaType::Colourless, 5),
        ],
    );

    let outburst_id = object(&game, 1).id();
    let plains_id = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: outburst_id,
            target: Some(TargetRef::Object(plains_id)),
            payment: CastingPayment {
                use_alternative: true,
                mana: pay_mana(&[(ManaType::White, 3), (ManaType::Colourless, 5)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    assert_eq!(
        object(&game, 3).zone(),
        ObjectZone::Graveyard(BOB),
        "Planar Outburst must destroy Bob's nonland creature"
    );
    assert_eq!(object(&game, 2).zone(), ObjectZone::Battlefield);
    assert_eq!(
        game.execution()
            .counters_of_kind(plains_id, CounterKind::PlusOne),
        4.into(),
        "Awaken 4 must put 4 +1/+1 counters on the targeted Plains"
    );
    let eval = game
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let plains_view = eval.get(plains_id).expect("plains view");
    assert!(plains_view.current_types.contains(&CardType::Land));
    assert!(plains_view.current_types.contains(&CardType::Creature));
    assert!(
        plains_view
            .current_creature_subtypes
            .contains(&elemental_id)
    );
    assert!(plains_view.keywords.contains(&KeywordAbility::Haste));
    let pt = plains_view
        .power_toughness
        .as_ref()
        .expect("animated land P/T");
    assert_eq!(
        pt.derived.power,
        4.into(),
        "0/0 + four +1/+1 counters = 4 power"
    );
    assert_eq!(
        pt.derived.toughness,
        4.into(),
        "0/0 + four +1/+1 counters = 4 toughness"
    );

    // --- Part B: Ruinous Path (targeted base + Awaken 4—{5}{B}{B}) ---
    let mut game2 = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: ruinous_path,
            },
            SeedCard {
                card: CardId(11),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: swamp,
            },
            SeedCard {
                card: CardId(12),
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: bears,
            },
        ],
        &[
            (ALICE, ManaType::Black, 2),
            (ALICE, ManaType::Colourless, 5),
        ],
    );

    let path_id = object(&game2, 10).id();
    let swamp_id = object(&game2, 11).id();
    let bear_id = object(&game2, 12).id();
    game2 = advance(
        &game2,
        ALICE,
        GameCommand::CastWithResources {
            spell: path_id,
            target: None,
            payment: CastingPayment {
                use_alternative: true,
                fixed_targets: vec![TargetRef::Object(bear_id), TargetRef::Object(swamp_id)],
                mana: pay_mana(&[(ManaType::Black, 2), (ManaType::Colourless, 5)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game2 = resolve_top(&game2);

    assert_eq!(
        object(&game2, 12).zone(),
        ObjectZone::Graveyard(BOB),
        "Ruinous Path must destroy Bob's Grizzly Bears"
    );
    assert_eq!(
        game2
            .execution()
            .counters_of_kind(swamp_id, CounterKind::PlusOne),
        4.into(),
        "Awaken 4 on Ruinous Path must put 4 +1/+1 counters on Alice's Swamp"
    );
    let eval2 = game2
        .execution()
        .evaluated_characteristics()
        .expect("evaluated characteristics");
    let swamp_view = eval2.get(swamp_id).expect("swamp view");
    assert!(swamp_view.current_types.contains(&CardType::Land));
    assert!(swamp_view.current_types.contains(&CardType::Creature));
    assert!(swamp_view.current_creature_subtypes.contains(&elemental_id));
    assert!(swamp_view.keywords.contains(&KeywordAbility::Haste));
    let pt2 = swamp_view
        .power_toughness
        .as_ref()
        .expect("animated swamp P/T");
    assert_eq!(pt2.derived.power, 4.into());
    assert_eq!(pt2.derived.toughness, 4.into());
}

// ---------------------------------------------------------------------------
// 6. Madness on v2 discard (verifying Blackwell fb9d4c901 end-to-end)
// ---------------------------------------------------------------------------

#[test]
fn madness_v2_discard_exiles_triggers_and_casts_from_exile() {
    let vocab = test_vocab();

    let kitchen_imp = compile_card(
        &vocab,
        "Kitchen Imp",
        "Creature — Imp",
        Some("{3}{B}"),
        Some(("2", "2")),
        "Flying, haste\nMadness {B} (If you discard this card, discard it into exile. When you do, cast it for its madness cost or put it into your graveyard.)",
    );
    let catalog = compile_card(
        &vocab,
        "Catalog",
        "Instant",
        Some("{2}{U}"),
        None,
        "Draw two cards, then discard a card.",
    );

    let mut game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: catalog,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: kitchen_imp,
            },
        ],
        &[
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Colourless, 2),
            (ALICE, ManaType::Black, 1),
        ],
    );

    let catalog_id = object(&game, 1).id();
    let kitchen_id = object(&game, 2).id();
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: catalog_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 2)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert!(
        matches!(
            game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::PromptChoice(_))
        ),
        "Catalog must prompt Alice to choose a card to discard, got {:?}",
        game.pending_decision()
    );
    game = reply(
        &game,
        DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![kitchen_id])),
    );

    // Kitchen Imp must have been discarded into Exile via Madness replacement (CR 702.35a)
    // and the Madness trigger must be on the stack!
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Exile,
        "discarding Kitchen Imp to a v2 spell effect must move it to Exile via Madness"
    );
    // Resolve the Madness trigger.
    game = resolve_top(&game);
    assert!(
        matches!(
            game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::OptionalEffect(_))
        ),
        "Madness trigger must prompt Alice to cast Kitchen Imp for its madness cost, got {:?}",
        game.pending_decision()
    );
    game = reply(
        &game,
        DecisionReply::MadnessCast {
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Black, 1)]),
                ..CastingPayment::default()
            },
            mana_abilities: Vec::new(),
        },
    );
    // Resolve Kitchen Imp spell onto the battlefield!
    game = resolve_top(&game);
    assert_eq!(
        object(&game, 2).zone(),
        ObjectZone::Battlefield,
        "Kitchen Imp cast via Madness must resolve onto the battlefield"
    );
}

// ---------------------------------------------------------------------------
// 7. Multi-player Dredge: declining on Player A's 1-card chunk still offers
//    Dredge to Player B's chunk (CR 702.52a)
// ---------------------------------------------------------------------------

#[test]
fn dredge_decline_on_one_player_still_offers_dredge_to_next_player() {
    let vocab = test_vocab();

    let mossdog = compile_card(
        &vocab,
        "Greater Mossdog",
        "Creature — Plant Dog",
        Some("{3}{G}"),
        Some(("3", "3")),
        "Dredge 3 (If you would draw a card, you may mill three cards instead. If you do, return this card from your graveyard to your hand.)",
    );
    let each_draws = compile_card(
        &vocab,
        "Skyscribing",
        "Sorcery",
        Some("{1}{U}"),
        None,
        "Each player draws a card.",
    );

    let mut game = start_game_with_library(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Graveyard,
                program: mossdog.clone(),
            },
            SeedCard {
                card: CardId(2),
                owner: BOB,
                destination: ObjectDestination::Graveyard,
                program: mossdog,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: each_draws,
            },
        ],
        &[(ALICE, ManaType::Blue, 1), (ALICE, ManaType::Colourless, 1)],
        4,
        4,
    );

    let alice_dog = object(&game, 1).id();
    let bob_dog = object(&game, 2).id();
    let spell_id = object(&game, 3).id();

    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: spell_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);

    // Alice is offered Dredge on her 1-card chunk and DECLINES.
    match game.pending_decision().map(|d| (d.chooser(), d.frame())) {
        Some((chooser, RuleFrame::DrawReplacement(frame))) => {
            assert_eq!(chooser, ALICE);
            assert_eq!(frame.domain, DrawReplacementDomain::Dredge(vec![alice_dog]));
        }
        other => panic!("expected Alice Dredge prompt, got {other:?}"),
    }
    game = reply(
        &game,
        DecisionReply::DrawReplacement(DrawReplacementChoice::Dredge(None)),
    );

    // Bob MUST STILL be offered Dredge on his chunk (dredge_declined must have been reset)!
    match game.pending_decision().map(|d| (d.chooser(), d.frame())) {
        Some((chooser, RuleFrame::DrawReplacement(frame))) => {
            assert_eq!(chooser, BOB);
            assert_eq!(frame.domain, DrawReplacementDomain::Dredge(vec![bob_dog]));
        }
        other => panic!("expected Bob Dredge prompt after Alice declined, got {other:?}"),
    }
    game = reply(
        &game,
        DecisionReply::DrawReplacement(DrawReplacementChoice::Dredge(Some(bob_dog))),
    );
    assert!(game.pending_decision().is_none());
    assert_eq!(object(&game, 1).zone(), ObjectZone::Graveyard(ALICE));
    assert_eq!(object(&game, 2).zone(), ObjectZone::Hand(BOB));
    assert_eq!(game.execution().window().cards().library(BOB).len(), 1);
}

// ---------------------------------------------------------------------------
// 8. Amplify works for Clone (EntryCopy) and token copies (CR 702.38a)
// ---------------------------------------------------------------------------

#[test]
fn amplify_works_for_clone_and_token_copy() {
    let vocab = test_vocab();

    let glowering_rogon = compile_card(
        &vocab,
        "Glowering Rogon",
        "Creature — Beast",
        Some("{5}{G}"),
        Some(("4", "4")),
        "Amplify 1 (As this creature enters, put a +1/+1 counter on it for each Beast card you reveal in your hand.)",
    );
    let beast_card = compile_card(
        &vocab,
        "Leatherback Baloth",
        "Creature — Beast",
        Some("{G}{G}{G}"),
        Some(("4", "5")),
        "",
    );
    let clone = compile_card(
        &vocab,
        "Clone",
        "Creature — Shapeshifter",
        Some("{3}{U}"),
        Some(("0", "0")),
        "You may have this creature enter as a copy of any creature on the battlefield.",
    );
    let cackling = compile_card(
        &vocab,
        "Cackling Counterpart",
        "Instant",
        Some("{1}{U}{U}"),
        None,
        "Create a token that's a copy of target creature you control.",
    );

    let mut game = start_game(
        vocab,
        vec![
            SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: glowering_rogon,
            },
            SeedCard {
                card: CardId(2),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: beast_card,
            },
            SeedCard {
                card: CardId(3),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: clone,
            },
            SeedCard {
                card: CardId(4),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: cackling,
            },
        ],
        &[(ALICE, ManaType::Blue, 3), (ALICE, ManaType::Colourless, 4)],
    );

    let rogon_id = object(&game, 1).id();
    let beast_id = object(&game, 2).id();
    let clone_id = object(&game, 3).id();
    let cackling_id = object(&game, 4).id();

    // Part A: Clone enters as a copy of Glowering Rogon -> must prompt Amplify and get +1/+1!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: clone_id,
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 1), (ManaType::Colourless, 3)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    assert!(
        matches!(
            game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::ZoneReplacement(f))
                if matches!(f.request(), ZoneReplacementRequest::EntryCopy { .. })
        ),
        "Clone must prompt EntryCopy, got {:?}",
        game.pending_decision()
    );
    game = reply(
        &game,
        DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(Some(rogon_id))),
    );
    match game.pending_decision().map(|d| d.frame()) {
        Some(RuleFrame::ZoneReplacement(frame)) => match frame.request() {
            ZoneReplacementRequest::Amplify { choices, .. } => {
                assert_eq!(choices, &[beast_id]);
            }
            other => {
                panic!("expected Amplify prompt for Clone copying Glowering Rogon, got {other:?}")
            }
        },
        other => panic!("expected ZoneReplacement(Amplify) for Clone, got {other:?}"),
    }
    game = reply(
        &game,
        DecisionReply::ZoneReplacement(ZoneReplacementReply::Amplify(Some(beast_id))),
    );
    assert!(game.pending_decision().is_none());
    assert_eq!(object(&game, 3).zone(), ObjectZone::Battlefield);
    assert_eq!(
        game.execution()
            .counters_of_kind(object(&game, 3).id(), CounterKind::PlusOne),
        1.into(),
        "Clone copying Glowering Rogon with 1 revealed Beast must enter with 1 +1/+1 counter"
    );

    // Part B: Cackling Counterpart creates a token copy of Glowering Rogon -> must prompt Amplify!
    game = advance(
        &game,
        ALICE,
        GameCommand::CastWithResources {
            spell: cackling_id,
            target: Some(TargetRef::Object(rogon_id)),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Blue, 2), (ManaType::Colourless, 1)]),
                ..CastingPayment::default()
            },
        },
    )
    .into_state();
    game = resolve_top(&game);
    match game.pending_decision().map(|d| d.frame()) {
        Some(RuleFrame::ZoneReplacement(frame)) => match frame.request() {
            ZoneReplacementRequest::Amplify { choices, .. } => {
                assert_eq!(choices, &[beast_id]);
            }
            other => {
                panic!("expected Amplify prompt for token copy of Glowering Rogon, got {other:?}")
            }
        },
        other => panic!("expected ZoneReplacement(Amplify) for token copy, got {other:?}"),
    }
    game = reply(
        &game,
        DecisionReply::ZoneReplacement(ZoneReplacementReply::Amplify(Some(beast_id))),
    );
    assert!(game.pending_decision().is_none());
    let token_id = game
        .execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.zone() == ObjectZone::Battlefield && o.card_id().is_none())
        .expect("created token copy on battlefield")
        .id();
    assert_eq!(
        game.execution()
            .counters_of_kind(token_id, CounterKind::PlusOne),
        1.into(),
        "token copy of Glowering Rogon with 1 revealed Beast must enter with 1 +1/+1 counter"
    );
}
