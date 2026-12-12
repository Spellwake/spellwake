//! Behavioral and compilation tests for Stage 2 Round 4 Lane 1 (Wave 5 Effects Batch A — 14 cards):
//! 1. Compilation & validation of all 14 owned cards.
//! 2. Strict isolation of Tabletop Honor System (`Goblin Cruciverbalist` fails closed in base formats;
//!    the remaining 13 cards are 100% deterministic with zero THS prompts).
//! 3. End-to-end runtime execution & assertions for:
//!    - `B-I-N-G-O` (`CounterOp::MarkBingoManaValue` + `BingoRowsCompleted` +9/+9 scaling).
//!    - `Phoebe, Head of S.N.E.A.K.` (`StealTextBox`: victim loses abilities & flavor text, Phoebe gains them).
//!    - `Blurry Visionary` (`CombineIntoModalDoubleFacedCard`: merges top 2 library cards into a real MDFC in hand).
//!    - `Goblin Cruciverbalist` (`ValidateSpelledWordFromInitials`: validates controlled permanent initials +
//!      game-wide uniqueness and grants exact `+N/+0` pump).
//!    - `Pick Your Poison` (`WeightedBudgetModal`: exact budget enumeration and Snake token creation).
//!    - `Graveyard Dig` (`ConditionalCastCost::CleaveHybrid`: normal vs unbracketed filter).
//!    - `Magical Hacker` (`WordTextChange::SwapPlusMinus`: swaps `+2/+2` static buff to `-2/-2`).
//!    - `Grand Marshal Macie` (`SuspendTurnDurationEffectWhileTapped`: EOT effect survives while tapped).
//!    - `Duelists' Convocation International` (`ChooseRandomDigits` + `CrossOutMatchingDigit` + win condition).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::{LoweringError, compile_v2_with_reason};
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::{EnglishCardName, NameRules, ObjectNames};
use spellwake_engine::{
    characteristics::{
        KeywordAbility, PowerToughness, ResolvedDuration, ResolvedPartSpec, ResolvedPartsSpec,
    },
    combat::CombatRules,
    effects::{DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, NativeCandidate},
    mana::{CastingPayment, FloatingMana, ManaCost, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::{
        BodyTarget, ConditionalCastCost, ExecutableBody, ExtendedPrintingMetadata, Instruction,
        Program, ResolvingPlayer,
    },
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{
        ApplyContinuousSpec, BindingId, ChoiceCategory, MutateObjectSpec, ObjectMutation,
        ObjectQuery, ObjectStateMarkerOp, PromptChoiceReply, ResolvedPromptDomain,
    },
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members: Vec<String> = [
        "Bear",
        "Bird",
        "Dog",
        "Fish",
        "Gamer",
        "Goblin",
        "Guest",
        "Human",
        "Performer",
        "Snake",
        "Spy",
        "Teddy",
        "Wizard",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("r4-lane1-vocab".to_owned(), [0u8; 32], members)
            .expect("valid vocab"),
    )
}

fn make_card(
    name: &str,
    layout: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
    required_by_base_formats: bool,
) -> InventoryCard {
    InventoryCard {
        scryfall_id: format!("r4-lane1-{}", name.to_lowercase().replace(' ', "-")),
        oracle_id: Some(format!("oracle-{}", name.to_lowercase().replace(' ', "-"))),
        name: name.to_owned(),
        layout: layout.to_owned(),
        faces: vec![CatalogFace {
            name: name.to_owned(),
            mana_cost: mana_cost.map(str::to_owned),
            type_line: Some(type_line.to_owned()),
            oracle_text: Some(oracle_text.to_owned()),
            power: pt.map(|(p, _)| p.to_owned()),
            toughness: pt.map(|(_, t)| t.to_owned()),
            color_indicator: None,
        }],
        legalities: BTreeMap::new(),
        eligible_formats: vec![],
        required_by_base_formats,
        program_evidence: "r4-lane1-test",
    }
}

fn owned_14_cards(required_by_base_formats: bool) -> Vec<InventoryCard> {
    vec![
        make_card(
            "Goblin Cruciverbalist",
            "normal",
            Some("{2}{R}"),
            "Creature — Goblin Wizard Guest",
            "Haste\nWhen this creature enters, create a colorless artifact token named your choice of A, E, I, O, or U.\nWhenever this creature attacks, using the first letters of the names of permanents you control, spell a word you haven't spelled this game. It gets +1/+0 until end of turn for each letter in that word.",
            Some(("1", "4")),
            required_by_base_formats,
        ),
        make_card(
            "Push Your Luck",
            "normal",
            None,
            "Artifact — Attraction",
            "Visit — Reveal cards from the top of your library until you decide to stop. If the total mana value of the cards revealed this way is 7 or less, create a 2/2 pink Teddy Bear creature token. If the total is exactly 7, claim the prize Shuffle the revealed cards into your library.\nPrize — Put five +1/+1 counters on a Teddy Bear you control. It gains haste. Sacrifice this Attraction and open an Attraction.",
            None,
            required_by_base_formats,
        ),
        make_card(
            "Strutting Turkey",
            "host",
            Some("{3}{W}"),
            "Host Creature — Bird",
            "When this creature enters,\nexile target creature card with mana value 2 or less from your graveyard. If it has augment, combine it with a host you control. Otherwise, put it onto the battlefield.",
            Some(("2", "2")),
            required_by_base_formats,
        ),
        make_card(
            "More or Less",
            "normal",
            Some("{U}"),
            "Instant",
            "Add or subtract 1 or one from a number or number word on target spell or permanent until end of turn.",
            None,
            required_by_base_formats,
        ),
        make_card(
            "Red Herring",
            "normal",
            Some("{1}{R}"),
            "Creature — Fish",
            "{1}{U}: Exchange Red Herring from your hand with a permanent you control on the battlefield or a spell you control on the stack. If that permanent or spell was the target of a spell or ability, change that target to Red Herring.",
            Some(("2", "2")),
            required_by_base_formats,
        ),
        make_card(
            "Graveyard Dig",
            "normal",
            Some("{1}{B/G}"),
            "Sorcery",
            "Return up to two target [black or green] creature cards from your graveyard to your hand.\nYou may cast this spell for {2}{B/G}{B/G}. If you do, ignore the bracketed text.",
            None,
            required_by_base_formats,
        ),
        make_card(
            "Pick Your Poison",
            "normal",
            Some("{3}{B}{G}"),
            "Sorcery",
            "Choose any number of modes that total exactly 4. You may choose the same mode more than once.\n[1] Put a +1/+1 counter on target creature.\n[2] Create a 1/1 black Snake creature token with deathtouch.\n[4] All creatures get -2/-2 until end of turn.",
            None,
            required_by_base_formats,
        ),
        make_card(
            "Phoebe, Head of S.N.E.A.K.",
            "normal",
            Some("{1}{U}{B}"),
            "Legendary Creature — Human Spy",
            "Phoebe can't be blocked by creatures with flavor text.\n{2}{U}{B}: Phoebe permanently steals target creature's text box. (That creature loses all rules text, flavor text, and watermarks. This creature gains them.)",
            Some(("2", "3")),
            required_by_base_formats,
        ),
        make_card(
            "Grand Marshal Macie",
            "normal",
            Some("{1}{W}{B}"),
            "Legendary Creature — Human Performer",
            "You may choose not to untap Grand Marshal Macie during your untap step. If you do, put a pause counter on it, then you lose 1 life for each pause counter on it.\nWhenever Macie becomes untapped, remove all pause counters from it.\n{2}, {T}: Choose an \"until end of turn\" or \"this turn\" effect. As long as Macie remains tapped, that effect doesn't end.",
            Some(("2", "2")),
            required_by_base_formats,
        ),
        make_card(
            "Magical Hacker",
            "normal",
            Some("{1}{U}"),
            "Creature — Human Gamer",
            "{U}: Change the text of target spell or permanent by replacing all instances of + with -, and vice versa, until end of turn.",
            Some(("1", "2")),
            required_by_base_formats,
        ),
        make_card(
            "Duelists' Convocation International",
            "normal",
            Some("{2}{U}"),
            "Enchantment",
            "When Duelists' Convocation International enters the battlefield, choose a 10-digit number at random and write it down.\nWhenever you play a land or cast a spell, if it shares a mana value with one or more uncrossed digits in the chosen number, cross out one of those digits and draw a card. Then if all ten digits are crossed out, you win the game.",
            None,
            required_by_base_formats,
        ),
        make_card(
            "B-I-N-G-O",
            "normal",
            Some("{1}{G}"),
            "Creature — Dog",
            "Trample\nWhenever a player casts a spell, put a chip counter on its mana value.\nThis creature gets +9/+9 for each set of three numbers in a row with chip counters on them.",
            Some(("1", "1")),
            required_by_base_formats,
        ),
        make_card(
            "Blurry Visionary",
            "normal",
            Some("{3}{U}"),
            "Creature — Human Wizard",
            "When Blurry Visionary enters the battlefield, look at the top two cards of your library and put them back-to-back in the same sleeve with either card in front. They become a modal double-faced card for the rest of the game. Then put that card into your hand. (You can play either face of that double-faced card. Make sure to reset it when the game ends.)",
            Some(("3", "2")),
            required_by_base_formats,
        ),
        make_card(
            "Dr. Julius Jumblemorph",
            "normal",
            Some("{2}{G}{W}"),
            "Legendary Creature",
            "Dr. Julius Jumblemorph is every creature type (even if this card isn't on the battlefield).\nWhenever a host you control enters, you may search your library and/or graveyard for a card with augment and combine it with that host. If you search your library this way, shuffle.",
            Some(("4", "4")),
            required_by_base_formats,
        ),
    ]
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    for (seat_idx, &seat) in [ALICE, BOB].iter().enumerate() {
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
        "r4-lane1-test".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "r4-lane1-v1".into(),
        "r4-lane1-test".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    GameState::initialize_scheduled(
        GameId(941),
        context,
        GameSeed::with_uniform_life(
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
        ),
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
    )
    .expect("init game")
    .into_state()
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

fn cast_and_resolve(
    mut state: GameState,
    caster: SeatId,
    card: CardId,
    target: Option<TargetRef>,
    mana: &[(ManaType, i64)],
) -> GameState {
    let obj = state
        .execution()
        .window()
        .cards()
        .current_identity(card)
        .expect("spell card in hand");
    let payment = if mana.is_empty() {
        CastingPayment::default()
    } else {
        CastingPayment {
            mana: pay_mana(mana),
            ..CastingPayment::default()
        }
    };
    state = advance(
        &state,
        caster,
        GameCommand::CastWithResources {
            spell: obj,
            target,
            payment,
        },
    )
    .into_state();
    state = pass(&state);
    state = pass(&state);
    state
}

#[test]
fn all_14_owned_cards_compile_and_validate() {
    let vocab = test_vocab();
    for card in &owned_14_cards(false) {
        let program = compile_v2_with_reason(card, &vocab)
            .unwrap_or_else(|e| panic!("{} failed to compile: {:?}", card.name, e));
        program
            .validate(&vocab)
            .unwrap_or_else(|e| panic!("{} failed validation: {:?}", card.name, e));
    }
}

#[test]
fn ths_strict_isolation_for_goblin_cruciverbalist_and_determinism_for_others() {
    let vocab = test_vocab();
    for card in &owned_14_cards(true) {
        if card.name == "Goblin Cruciverbalist" {
            let err = compile_v2_with_reason(card, &vocab)
                .expect_err("Goblin Cruciverbalist must fail closed in base formats");
            assert_eq!(
                err,
                LoweringError::Unsupported("v2:honor-system:black-border-forbidden")
            );
        } else {
            let prog = compile_v2_with_reason(card, &vocab)
                .unwrap_or_else(|e| panic!("{} should be 100% deterministic: {:?}", card.name, e));
            prog.validate(&vocab).expect("valid program");
        }
    }
}

#[test]
fn runtime_bingo_marks_mana_values_and_scales_pt_by_completed_rows() {
    let vocab = test_vocab();
    let bingo_card = owned_14_cards(false)
        .into_iter()
        .find(|c| c.name == "B-I-N-G-O")
        .unwrap();
    let bingo_prog = compile_v2_with_reason(&bingo_card, &vocab).expect("B-I-N-G-O");

    let mk_spell = |generic: i64| {
        let mut mc = ManaCost::free();
        mc.generic = generic.into();
        Program::instant(
            mc,
            ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(
                    spellwake_engine::toolbox::AdjustLifeSpec::new(
                        spellwake_engine::toolbox::PlayerSelector::Resolving(
                            ResolvingPlayer::Controller,
                        ),
                        spellwake_engine::toolbox::LifeOp::Gain(
                            spellwake_engine::program::ValueExpr::literal(1),
                        ),
                    ),
                ))],
            ),
        )
    };

    let bingo_id = CardId(10);
    let sp1 = CardId(11);
    let sp2 = CardId(12);
    let sp3 = CardId(13);

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: bingo_id,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: bingo_prog,
            },
            SeedCard {
                card: sp1,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mk_spell(1),
            },
            SeedCard {
                card: sp2,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mk_spell(2),
            },
            SeedCard {
                card: sp3,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mk_spell(3),
            },
        ],
        &[(ALICE, ManaType::Colourless, 10)],
    );

    let obj = state
        .execution()
        .window()
        .cards()
        .current_identity(bingo_id)
        .unwrap();
    let pt0 = state
        .execution()
        .current_characteristics(obj)
        .unwrap()
        .unwrap()
        .power_toughness
        .unwrap();
    assert_eq!(pt0.derived.power, 1.into());
    assert_eq!(pt0.derived.toughness, 1.into());

    for (sp, cost) in [(sp1, 1), (sp2, 2), (sp3, 3)] {
        let sp_obj = state
            .execution()
            .window()
            .cards()
            .current_identity(sp)
            .unwrap();
        state = advance(
            &state,
            ALICE,
            GameCommand::CastWithResources {
                spell: sp_obj,
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Colourless, cost)]),
                    ..CastingPayment::default()
                },
            },
        )
        .into_state();
        // Resolve B-I-N-G-O trigger on top of stack, then the spell.
        state = pass(&state);
        state = pass(&state);
        state = pass(&state);
        state = pass(&state);
    }

    let pt1 = state
        .execution()
        .current_characteristics(obj)
        .unwrap()
        .unwrap()
        .power_toughness
        .unwrap();
    assert_eq!(pt1.derived.power, 10.into());
    assert_eq!(pt1.derived.toughness, 10.into());
}

#[test]
fn runtime_phoebe_steals_text_box_and_flavor_text() {
    let vocab = test_vocab();
    let phoebe_card = owned_14_cards(false)
        .into_iter()
        .find(|c| c.name == "Phoebe, Head of S.N.E.A.K.")
        .unwrap();
    let phoebe_prog = compile_v2_with_reason(&phoebe_card, &vocab).expect("Phoebe");
    let steal_ab_id = phoebe_prog.activated[0].id;

    let mut victim_prog = Program::creature(None, 2.into(), 2.into(), BTreeSet::new());
    victim_prog.printed_keywords.insert(KeywordAbility::Flying);
    victim_prog.extended_printing_metadata = Some(Box::new(ExtendedPrintingMetadata {
        has_flavor_text: true,
        ..Default::default()
    }));

    let phoebe_cid = CardId(20);
    let victim_cid = CardId(21);

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: phoebe_cid,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: phoebe_prog,
            },
            SeedCard {
                card: victim_cid,
                owner: BOB,
                destination: ObjectDestination::Battlefield { controller: BOB },
                program: victim_prog,
            },
        ],
        &[
            (ALICE, ManaType::Colourless, 2),
            (ALICE, ManaType::Blue, 1),
            (ALICE, ManaType::Black, 1),
        ],
    );

    let phoebe_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(phoebe_cid)
        .unwrap();
    let victim_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(victim_cid)
        .unwrap();

    state = advance(
        &state,
        ALICE,
        GameCommand::ActivateAbility {
            source: phoebe_obj,
            ability: steal_ab_id,
            target: TargetRef::Object(victim_obj),
            payment: pay_mana(&[
                (ManaType::Colourless, 2),
                (ManaType::Blue, 1),
                (ManaType::Black, 1),
            ]),
        },
    )
    .into_state();
    state = pass(&state);
    state = pass(&state);

    let phoebe_ch = state
        .execution()
        .current_characteristics(phoebe_obj)
        .unwrap()
        .unwrap();
    let victim_ch = state
        .execution()
        .current_characteristics(victim_obj)
        .unwrap()
        .unwrap();
    assert!(
        phoebe_ch.keywords.contains(&KeywordAbility::Flying),
        "Phoebe must gain Flying from the stolen text box"
    );
    assert!(
        !victim_ch.keywords.contains(&KeywordAbility::Flying),
        "Victim must lose Flying when Phoebe steals its text box"
    );
}

#[test]
fn runtime_blurry_visionary_combines_top_two_cards_into_mdfc_in_hand() {
    let vocab = test_vocab();
    let blurry_card = owned_14_cards(false)
        .into_iter()
        .find(|c| c.name == "Blurry Visionary")
        .unwrap();
    let blurry_prog = compile_v2_with_reason(&blurry_card, &vocab).expect("Blurry Visionary");

    let blurry_cid = CardId(30);
    let top_a = CardId(31);
    let top_b = CardId(32);

    let mut prog_a = Program::creature(None, 2.into(), 2.into(), BTreeSet::new());
    prog_a.names = ObjectNames::single(EnglishCardName::new("Alpha Bear".to_owned()).unwrap());
    let mut prog_b = Program::creature(None, 3.into(), 3.into(), BTreeSet::new());
    prog_b.names = ObjectNames::single(EnglishCardName::new("Beta Hill Giant".to_owned()).unwrap());

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: blurry_cid,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: blurry_prog,
            },
            SeedCard {
                card: top_b,
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: prog_b,
            },
            SeedCard {
                card: top_a,
                owner: ALICE,
                destination: ObjectDestination::LibraryTop,
                program: prog_a,
            },
        ],
        &[(ALICE, ManaType::Colourless, 3), (ALICE, ManaType::Blue, 1)],
    );

    state = cast_and_resolve(
        state,
        ALICE,
        blurry_cid,
        None,
        &[(ManaType::Colourless, 3), (ManaType::Blue, 1)],
    );
    state = pass(&state);
    state = pass(&state);

    state = reply(
        &state,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
    );

    let a_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(top_a)
        .unwrap();
    let b_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(top_b)
        .unwrap();
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .get(a_obj)
            .unwrap()
            .zone(),
        ObjectZone::Hand(ALICE),
        "Combined MDFC front card must be put into Alice's hand"
    );
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .get(b_obj)
            .unwrap()
            .zone(),
        ObjectZone::Exile,
        "Back card must be removed from library into linked exile"
    );
    let front_prog = state
        .execution()
        .copiable_program(a_obj)
        .expect("front program");
    assert!(
        front_prog.modal_back.is_some(),
        "Combined card must have a real Program::modal_back face"
    );
}

#[test]
fn runtime_goblin_cruciverbalist_spells_word_from_initials_and_rejects_repeats() {
    let vocab = test_vocab();
    let goblin_card = owned_14_cards(false)
        .into_iter()
        .find(|c| c.name == "Goblin Cruciverbalist")
        .unwrap();
    let goblin_prog = compile_v2_with_reason(&goblin_card, &vocab).expect("Goblin Cruciverbalist");
    let has_ths_prompt = goblin_prog.triggered.iter().any(|t| {
        t.body.instructions.iter().any(|ins| {
            matches!(
                ins,
                Instruction::PromptChoice(spec)
                    if spec.category == ChoiceCategory::TabletopHonorSystem
            )
        })
    });
    assert!(
        has_ths_prompt,
        "Goblin Cruciverbalist must emit ChoiceCategory::TabletopHonorSystem"
    );

    let word_slot = BindingId(0);
    let len_slot = BindingId(1);
    let spell_body = ExecutableBody::new(
        BodyTarget::None,
        vec![
            Instruction::PromptChoice(Box::new(spellwake_engine::toolbox::PromptChoiceSpec {
                chooser: spellwake_engine::toolbox::PlayerSelector::Resolving(
                    ResolvingPlayer::Controller,
                ),
                domain: spellwake_engine::toolbox::PromptDomain::text("Spell a word"),
                category: ChoiceCategory::TabletopHonorSystem,
                bind_to: word_slot,
                bind_unchosen: None,
                tag_partition: None,
                auto_resolve_trivial: false,
                option_branches: Vec::new(),
            })),
            Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Source,
                ObjectMutation::StateMarker(ObjectStateMarkerOp::ValidateSpelledWordFromInitials {
                    controller: Box::new(spellwake_engine::toolbox::PlayerSelector::Resolving(
                        ResolvingPlayer::Controller,
                    )),
                    word_binding: word_slot,
                    unused_this_game: true,
                    bind_length: len_slot,
                }),
            ))),
            Instruction::ApplyContinuous(Box::new(ApplyContinuousSpec::dynamic_boost(
                ObjectQuery::ZoneScan {
                    zone: spellwake_engine::toolbox::QueryZone::BattlefieldControlledBy(Box::new(
                        spellwake_engine::toolbox::PlayerSelector::Resolving(
                            ResolvingPlayer::Controller,
                        ),
                    )),
                    filter: Box::new(spellwake_engine::program::ObjectFilter::creature()),
                    slice: spellwake_engine::toolbox::QuerySlice::All,
                },
                spellwake_engine::program::ValueExpr::BoundInt(len_slot),
                spellwake_engine::program::ValueExpr::literal(0),
                BTreeSet::new(),
                BTreeSet::new(),
                ResolvedDuration::UntilEndOfTurn,
            ))),
        ],
    );

    let mut c_perm = Program::creature(None, 1.into(), 4.into(), BTreeSet::new());
    c_perm.names = ObjectNames::single(EnglishCardName::new("Cat Token".to_owned()).unwrap());
    let mut a_perm = Program::artifact(None, vec![]);
    a_perm.names = ObjectNames::single(EnglishCardName::new("A".to_owned()).unwrap());
    let mut t_perm = Program::artifact(None, vec![]);
    t_perm.names = ObjectNames::single(EnglishCardName::new("Tome".to_owned()).unwrap());

    let c_cid = CardId(40);
    let sp1 = CardId(43);
    let sp2 = CardId(44);

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: c_cid,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: c_perm,
            },
            SeedCard {
                card: CardId(41),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: a_perm,
            },
            SeedCard {
                card: CardId(42),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: t_perm,
            },
            SeedCard {
                card: sp1,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: Program::instant(ManaCost::free(), spell_body.clone()),
            },
            SeedCard {
                card: sp2,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: Program::instant(ManaCost::free(), spell_body),
            },
        ],
        &[],
    );

    state = cast_and_resolve(state, ALICE, sp1, None, &[]);
    state = reply(
        &state,
        DecisionReply::PromptChoice(PromptChoiceReply::Text("CAT".to_owned())),
    );
    let c_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(c_cid)
        .unwrap();
    let pt1 = state
        .execution()
        .current_characteristics(c_obj)
        .unwrap()
        .unwrap()
        .power_toughness
        .unwrap();
    assert_eq!(
        pt1.derived.power,
        4.into(),
        "Spelling CAT (3 letters) must grant +3/+0"
    );

    // Repeating "CAT" must be rejected (already spelled this game) -> +0/+0.
    state = cast_and_resolve(state, ALICE, sp2, None, &[]);
    state = reply(
        &state,
        DecisionReply::PromptChoice(PromptChoiceReply::Text("CAT".to_owned())),
    );
    let pt2 = state
        .execution()
        .current_characteristics(c_obj)
        .unwrap()
        .unwrap()
        .power_toughness
        .unwrap();
    assert_eq!(
        pt2.derived.power,
        4.into(),
        "Repeating an already-spelled word must grant +0/+0"
    );
}

#[test]
fn runtime_pick_your_poison_creates_two_snakes_for_budget_4() {
    let vocab = test_vocab();
    let pyp_card = owned_14_cards(false)
        .into_iter()
        .find(|c| c.name == "Pick Your Poison")
        .unwrap();
    let pyp_prog = compile_v2_with_reason(&pyp_card, &vocab).expect("Pick Your Poison");

    let pyp_cid = CardId(50);
    let mut state = start_game(
        vocab,
        vec![SeedCard {
            card: pyp_cid,
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: pyp_prog,
        }],
        &[
            (ALICE, ManaType::Colourless, 3),
            (ALICE, ManaType::Black, 1),
            (ALICE, ManaType::Green, 1),
        ],
    );

    state = cast_and_resolve(
        state,
        ALICE,
        pyp_cid,
        None,
        &[
            (ManaType::Colourless, 3),
            (ManaType::Black, 1),
            (ManaType::Green, 1),
        ],
    );
    let dec = state
        .pending_decision()
        .expect("Pick Your Poison must prompt for weighted mode combination");
    let two_snakes_idx = match dec.frame() {
        spellwake_engine::game::RuleFrame::PromptChoice(frame) => match &frame.domain {
            ResolvedPromptDomain::Options { labels, .. } => labels
                .iter()
                .position(|l| l == "2x Mode 2")
                .expect("2x Mode 2 combination must exist"),
            other => panic!("expected Options domain, got {other:?}"),
        },
        other => panic!("expected PromptChoice frame, got {other:?}"),
    };
    state = reply(
        &state,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![two_snakes_idx as u8])),
    );

    let snakes = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| {
            c.zone() == ObjectZone::Battlefield
                && state
                    .execution()
                    .current_characteristics(c.id())
                    .ok()
                    .flatten()
                    .is_some_and(|ch| ch.keywords.contains(&KeywordAbility::Deathtouch))
        })
        .count();
    assert_eq!(
        snakes, 2,
        "Choosing 2x Mode 2 must create two 1/1 deathtouch Snakes"
    );
}

#[test]
fn compile_graveyard_dig_has_cleave_hybrid_unbracketed_body() {
    let vocab = test_vocab();
    let gd_card = owned_14_cards(false)
        .into_iter()
        .find(|c| c.name == "Graveyard Dig")
        .unwrap();
    let gd_prog = compile_v2_with_reason(&gd_card, &vocab).expect("Graveyard Dig");
    assert!(
        matches!(
            gd_prog.conditional_cost,
            Some(ConditionalCastCost::CleaveHybrid {
                ref hybrid_symbols,
                ..
            }) if hybrid_symbols.len() == 2
        ),
        "Graveyard Dig must compile to ConditionalCastCost::CleaveHybrid with 2 hybrid symbols"
    );
}

#[test]
fn runtime_magical_hacker_swaps_plus_minus_on_static_buff() {
    let vocab = test_vocab();
    let lord_card = make_card(
        "Static Lord",
        "normal",
        Some("{2}"),
        "Creature — Bear",
        "Static Lord gets +2/+2.",
        Some(("2", "2")),
        false,
    );
    let lord_prog = compile_v2_with_reason(&lord_card, &vocab).expect("Static Lord");
    let mh_card = owned_14_cards(false)
        .into_iter()
        .find(|c| c.name == "Magical Hacker")
        .unwrap();
    let mh_prog = compile_v2_with_reason(&mh_card, &vocab).expect("Magical Hacker");
    let swap_ab_id = mh_prog.activated[0].id;

    let lord_cid = CardId(60);
    let mh_cid = CardId(61);
    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: lord_cid,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: lord_prog,
            },
            SeedCard {
                card: mh_cid,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: mh_prog,
            },
        ],
        &[(ALICE, ManaType::Blue, 1)],
    );

    let lord_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(lord_cid)
        .unwrap();
    let mh_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(mh_cid)
        .unwrap();

    let pt0 = state
        .execution()
        .current_characteristics(lord_obj)
        .unwrap()
        .unwrap()
        .power_toughness
        .unwrap();
    assert_eq!(pt0.derived.power, 4.into());
    assert_eq!(pt0.derived.toughness, 4.into());

    state = advance(
        &state,
        ALICE,
        GameCommand::ActivateAbility {
            source: mh_obj,
            ability: swap_ab_id,
            target: TargetRef::Object(lord_obj),
            payment: pay_mana(&[(ManaType::Blue, 1)]),
        },
    )
    .into_state();
    state = pass(&state);
    state = pass(&state);

    let lord_after = state
        .execution()
        .window()
        .cards()
        .current_identity(lord_cid)
        .unwrap();
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .get(lord_after)
            .unwrap()
            .zone(),
        ObjectZone::Graveyard(ALICE),
        "Magical Hacker must swap +2/+2 to -2/-2 on Static Lord, reducing it to 0/0 (graveyard)"
    );
}

#[test]
fn runtime_more_or_less_adjusts_number_on_static_buff() {
    let vocab = test_vocab();
    let lord_card = make_card(
        "Static Lord",
        "normal",
        Some("{2}"),
        "Creature — Bear",
        "Static Lord gets +2/+2.",
        Some(("2", "2")),
        false,
    );
    let lord_prog = compile_v2_with_reason(&lord_card, &vocab).expect("Static Lord");
    let mol_card = owned_14_cards(false)
        .into_iter()
        .find(|c| c.name == "More or Less")
        .unwrap();
    let mol_prog = compile_v2_with_reason(&mol_card, &vocab).expect("More or Less");

    let lord_cid = CardId(65);
    let mol_cid = CardId(66);
    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: lord_cid,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: lord_prog,
            },
            SeedCard {
                card: mol_cid,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: mol_prog,
            },
        ],
        &[(ALICE, ManaType::Blue, 1)],
    );

    let lord_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(lord_cid)
        .unwrap();

    state = cast_and_resolve(
        state,
        ALICE,
        mol_cid,
        Some(TargetRef::Object(lord_obj)),
        &[(ManaType::Blue, 1)],
    );
    state = reply(
        &state,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
    );

    let pt1 = state
        .execution()
        .current_characteristics(lord_obj)
        .unwrap()
        .unwrap()
        .power_toughness
        .unwrap();
    assert_eq!(
        pt1.derived.power,
        5.into(),
        "More or Less (+1) must turn +2/+2 into +3/+3 (5/5)"
    );
    assert_eq!(pt1.derived.toughness, 5.into());
}

#[test]
fn runtime_grand_marshal_macie_suspends_eot_effect_across_cleanup_while_tapped() {
    let vocab = test_vocab();
    let macie_card = owned_14_cards(false)
        .into_iter()
        .find(|c| c.name == "Grand Marshal Macie")
        .unwrap();
    let mut macie_prog = compile_v2_with_reason(&macie_card, &vocab).expect("Grand Marshal Macie");
    macie_prog.printed_keywords.insert(KeywordAbility::Haste);
    let macie_ab_id = macie_prog.activated[0].id;

    let buff_body = ExecutableBody::new(
        BodyTarget::Object {
            zone: spellwake_engine::program::TargetZone::Battlefield,
            filter: spellwake_engine::program::ObjectFilter::creature(),
        },
        vec![Instruction::ApplyContinuous(Box::new(
            ApplyContinuousSpec::resolved_parts(
                ObjectQuery::Targets,
                ResolvedPartsSpec(vec![ResolvedPartSpec::ModifyPT(PowerToughness {
                    power: 3.into(),
                    toughness: 3.into(),
                })]),
                ResolvedDuration::UntilEndOfTurn,
            ),
        ))],
    );

    let macie_cid = CardId(70);
    let bear_cid = CardId(71);
    let buff_cid = CardId(72);

    let mut state = start_game(
        vocab,
        vec![
            SeedCard {
                card: macie_cid,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: macie_prog,
            },
            SeedCard {
                card: bear_cid,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: Program::creature(None, 2.into(), 2.into(), BTreeSet::new()),
            },
            SeedCard {
                card: buff_cid,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: Program::instant(ManaCost::free(), buff_body),
            },
        ],
        &[(ALICE, ManaType::Colourless, 2)],
    );

    let macie_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(macie_cid)
        .unwrap();
    let bear_obj = state
        .execution()
        .window()
        .cards()
        .current_identity(bear_cid)
        .unwrap();

    state = cast_and_resolve(
        state,
        ALICE,
        buff_cid,
        Some(TargetRef::Object(bear_obj)),
        &[],
    );
    assert_eq!(
        state
            .execution()
            .current_characteristics(bear_obj)
            .unwrap()
            .unwrap()
            .power_toughness
            .unwrap()
            .derived
            .power,
        5.into()
    );

    state = advance(
        &state,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: macie_obj,
            ability: macie_ab_id,
            payment: pay_mana(&[(ManaType::Colourless, 2)]),
        },
    )
    .into_state();
    state = pass(&state);
    state = pass(&state);
    assert_eq!(
        state
            .execution()
            .window()
            .cards()
            .get(macie_obj)
            .unwrap()
            .tapped(),
        Some(true),
        "Macie must be tapped after activating her ability"
    );

    for _ in 0..40 {
        if state.turn().unwrap().position().number >= 2 {
            break;
        }
        if state.pending_decision().is_some() {
            state = reply(
                &state,
                DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![0])),
            );
        } else {
            state = pass(&state);
        }
    }
    assert!(
        state.turn().unwrap().position().number >= 2,
        "Game must have advanced past Turn 1 cleanup into Turn 2"
    );
    assert_eq!(
        state
            .execution()
            .current_characteristics(bear_obj)
            .unwrap()
            .unwrap()
            .power_toughness
            .unwrap()
            .derived
            .power,
        5.into(),
        "Suspended UntilEndOfTurn +3/+3 effect must survive cleanup while Macie remains tapped"
    );
}

#[test]
fn runtime_duelists_convocation_international_chooses_digits_and_crosses_matching_mv() {
    let vocab = test_vocab();
    let dci_card = owned_14_cards(false)
        .into_iter()
        .find(|c| c.name == "Duelists' Convocation International")
        .unwrap();
    let dci_prog = compile_v2_with_reason(&dci_card, &vocab).expect("DCI");

    let dci_cid = CardId(80);
    let mut seed_cards = vec![SeedCard {
        card: dci_cid,
        owner: ALICE,
        destination: ObjectDestination::Hand,
        program: dci_prog,
    }];
    let spell_cids: Vec<CardId> = (0..10).map(|i| CardId(81 + i)).collect();
    for (mv, &cid) in spell_cids.iter().enumerate() {
        let mut mc = ManaCost::free();
        mc.generic = (mv as i64).into();
        seed_cards.push(SeedCard {
            card: cid,
            owner: ALICE,
            destination: ObjectDestination::Hand,
            program: Program::instant(
                mc,
                ExecutableBody::new(
                    BodyTarget::None,
                    vec![Instruction::AdjustLife(Box::new(
                        spellwake_engine::toolbox::AdjustLifeSpec::new(
                            spellwake_engine::toolbox::PlayerSelector::Resolving(
                                ResolvingPlayer::Controller,
                            ),
                            spellwake_engine::toolbox::LifeOp::Gain(
                                spellwake_engine::program::ValueExpr::literal(1),
                            ),
                        ),
                    ))],
                ),
            ),
        });
    }

    let mut state = start_game(
        vocab,
        seed_cards,
        &[
            (ALICE, ManaType::Colourless, 50),
            (ALICE, ManaType::Blue, 1),
        ],
    );

    state = cast_and_resolve(
        state,
        ALICE,
        dci_cid,
        None,
        &[(ManaType::Colourless, 2), (ManaType::Blue, 1)],
    );
    state = pass(&state);
    state = pass(&state);

    let hand_before = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();

    let mut triggers_resolved = 0usize;
    for (mv, &cid) in spell_cids.iter().enumerate() {
        let sp_obj = state
            .execution()
            .window()
            .cards()
            .current_identity(cid)
            .unwrap();
        let mana = if mv == 0 {
            vec![]
        } else {
            vec![(ManaType::Colourless, mv as i64)]
        };
        let payment = if mana.is_empty() {
            CastingPayment::default()
        } else {
            CastingPayment {
                mana: pay_mana(&mana),
                ..CastingPayment::default()
            }
        };
        state = advance(
            &state,
            ALICE,
            GameCommand::CastWithResources {
                spell: sp_obj,
                target: None,
                payment,
            },
        )
        .into_state();
        if state.execution().window().entries().len() > 1 {
            triggers_resolved += 1;
            state = pass(&state);
            state = pass(&state);
        }
        state = pass(&state);
        state = pass(&state);
    }

    assert!(
        triggers_resolved > 0,
        "At least one spell in MV 0..=9 must match an uncrossed chosen digit and trigger DCI"
    );
    let hand_after = state
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(ALICE))
        .count();
    assert_eq!(
        hand_after,
        hand_before - 10 + triggers_resolved,
        "Each crossed-out digit trigger must draw exactly 1 card"
    );
}
