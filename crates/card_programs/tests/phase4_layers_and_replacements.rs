//! Phase 4 CR Layer (613), Multi-Replacement (616), and 4-Player APNAP / Stack-Copy Stress Suite.
//!
//! Exercises the hardest multi-card interactions in Magic's Comprehensive Rules against live
//! `GameState`:
//! 1. CR 613.7 timestamp ordering: `Humility` + `Opalescence` in both timestamp orders.
//! 2. CR 613.8 dependency: `Blood Moon` + `Urborg, Tomb of Yawgmoth` in both timestamp orders.
//! 3. CR 613 Layer 4 + additional land play: `Dryad of the Ilysian Grove`.
//! 4. CR 613.8 + CDA evaluation: `Eluge, the Shoreless Sea` flood counter land type and CDA P/T.
//! 5. CR 616.1 multi-replacement ordering: `Doubling Season` + `Hardened Scales` (both orders:
//!    3 vs 4 counters) + `Solemnity` counter prevention.
//! 6. 4-player APNAP trigger stacking order and nested stack-copy chains (`Lightning Bolt` ->
//!    `Reverberate` -> `Twincast`).

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::{RulesInteger, creature_types::CreatureTypeVocabulary, names::NameRules};
use spellwake_engine::{
    characteristics::{CardType, ObjectCharacteristics},
    combat::CombatRules,
    effects::{CopyTargetChoice, CounterKind, DecisionReply, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    land::BasicLandType,
    mana::{FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);
const CAROL: SeatId = SeatId(2);
const DAVE: SeatId = SeatId(3);

fn with_large_stack<F: FnOnce() + Send + 'static>(f: F) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn 64 MiB stack thread");
    handle.join().expect("thread join");
}

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Bear",
        "Cleric",
        "Elemental",
        "Fish",
        "Human",
        "Nymph",
        "Dryad",
        "Vampire",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("phase4-layers".into(), [41u8; 32], members).expect("vocab"),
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
        oracle_id: Some("00000000-0000-0000-0000-000000000041".to_string()),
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
        program_evidence: "phase4-layers",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
}

fn has_basic_land(chars: &ObjectCharacteristics, blt: BasicLandType) -> bool {
    chars
        .current_land_subtypes
        .iter()
        .any(|lt| lt.basic() == Some(blt))
}

fn filler_card(vocab: &CreatureTypeVocabulary, idx: u64) -> Program {
    compile_card(
        vocab,
        &format!("Filler Plains {idx}"),
        "Basic Land \u{2014} Plains",
        None,
        None,
        "({T}: Add {W}.)",
    )
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    let mut next_cid = 5000u64;
    for &seat in &seats {
        for _ in 0..8 {
            cards.push(SeedCard {
                card: CardId(next_cid),
                owner: seat,
                destination: ObjectDestination::LibraryTop,
                program: filler_card(&vocab, next_cid),
            });
            next_cid += 1;
        }
    }
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "phase4-layers".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "phase4-layers-v1".into(),
        "phase4-layers".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let pools: Vec<FloatingMana> = mana
        .iter()
        .map(|&(player, mana_type, amount)| FloatingMana {
            player,
            mana_type,
            amount: amount.into(),
        })
        .collect();
    let seed = GameSeed::with_uniform_life(
        seats.clone(),
        active,
        cards,
        battlefield_order,
        pools,
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled_with_setup(
        GameId(9400),
        context,
        seed,
        TurnStart {
            number: 1,
            step: Step::PrecombatMain,
        },
        |game| {
            for &seat in &seats {
                game.seed_turn_start_control(seat)?;
            }
            Ok(())
        },
    )
    .expect("init game")
    .into_state()
}

fn advance(game: &GameState, actor: SeatId, command: GameCommand) -> GameState {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .unwrap_or_else(|e| panic!("advance failed for {actor:?}: {e:?}"))
    .into_state()
}

fn try_advance(
    game: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<GameState, spellwake_engine::game::GameError> {
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command,
    })
    .map(|cand| cand.into_state())
}

fn mana_payment(entries: &[(ManaType, i64)]) -> ManaPayment {
    ManaPayment {
        spend: entries
            .iter()
            .map(|&(mana_type, amount)| ManaSpend {
                mana_type,
                amount: amount.into(),
            })
            .collect(),
        from_lots: BTreeMap::new(),
    }
}

fn obj(game: &GameState, card: CardId) -> &GameObject {
    game.execution()
        .window()
        .cards()
        .iter()
        .find(|o| o.card_id() == Some(card))
        .unwrap_or_else(|| panic!("card {card:?} not found"))
}

fn oid(game: &GameState, card: CardId) -> ObjectId {
    obj(game, card).id()
}

fn pass_until_empty_stack(mut game: GameState) -> GameState {
    for _ in 0..64 {
        if game.pending_decision().is_some() || game.execution().window().entries().is_empty() {
            break;
        }
        let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            game.execution().window().phase()
        else {
            break;
        };
        game = advance(&game, holder, GameCommand::Pass);
    }
    game
}

#[test]
fn cr_613_7_humility_and_opalescence_timestamp_order() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let humility = compile_card(
            &vocab,
            "Humility",
            "Enchantment",
            Some("{2}{W}{W}"),
            None,
            "All creatures lose all abilities and have base power and toughness 1/1.",
        );
        let opalescence = compile_card(
            &vocab,
            "Opalescence",
            "Enchantment",
            Some("{2}{W}{W}"),
            None,
            "Each other non-Aura enchantment is a creature in addition to its other types and has base power and toughness each equal to its mana value.",
        );
        let anthem = compile_card(
            &vocab,
            "Test Enchantment MV3",
            "Enchantment",
            Some("{2}{W}"),
            None,
            "Creatures you control have vigilance.",
        );

        // Order A: Humility enters FIRST (older timestamp), then Opalescence enters SECOND (newer).
        // CR 613.7: Layer 4 animates Humility (MV 4) and Test Enchantment MV3 (MV 3);
        // Layer 6 removes all abilities; Layer 7b applies Humility (1/1) THEN Opalescence (MV/MV),
        // so Humility is 4/4 and Test Enchantment MV3 is 3/3!
        let mut g_a = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: humility.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: opalescence.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: anthem.clone(),
                },
            ],
            &[(ALICE, ManaType::White, 8)],
        );
        g_a = advance(
            &g_a,
            ALICE,
            GameCommand::CastUntargeted {
                spell: oid(&g_a, CardId(1)),
                payment: Some(mana_payment(&[(ManaType::White, 4)])),
            },
        );
        g_a = pass_until_empty_stack(g_a);
        g_a = advance(
            &g_a,
            ALICE,
            GameCommand::CastUntargeted {
                spell: oid(&g_a, CardId(2)),
                payment: Some(mana_payment(&[(ManaType::White, 4)])),
            },
        );
        g_a = pass_until_empty_stack(g_a);

        let eval_a = g_a.execution().evaluated_characteristics().expect("eval A");
        let hum_a = eval_a.get(oid(&g_a, CardId(1))).expect("humility A");
        let ant_a = eval_a.get(oid(&g_a, CardId(3))).expect("anthem A");
        assert!(hum_a.has_type(CardType::Creature));
        assert!(ant_a.has_type(CardType::Creature));
        let hum_pt_a = &hum_a.power_toughness.as_ref().expect("hum pt A").derived;
        let ant_pt_a = &ant_a.power_toughness.as_ref().expect("ant pt A").derived;
        assert_eq!(
            (hum_pt_a.power.clone(), hum_pt_a.toughness.clone()),
            (4.into(), 4.into()),
            "When Opalescence has newer timestamp than Humility, Humility must be 4/4"
        );
        assert_eq!(
            (ant_pt_a.power.clone(), ant_pt_a.toughness.clone()),
            (3.into(), 3.into()),
            "When Opalescence has newer timestamp than Humility, MV-3 enchantment must be 3/3"
        );

        // Order B: Opalescence enters FIRST (older timestamp), then Humility enters SECOND (newer).
        // Layer 7b applies Opalescence (MV/MV) THEN Humility (1/1), so BOTH Humility and the
        // MV-3 enchantment must be 1/1!
        let mut g_b = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: humility,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: opalescence,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: anthem,
                },
            ],
            &[(ALICE, ManaType::White, 8)],
        );
        g_b = advance(
            &g_b,
            ALICE,
            GameCommand::CastUntargeted {
                spell: oid(&g_b, CardId(2)),
                payment: Some(mana_payment(&[(ManaType::White, 4)])),
            },
        );
        g_b = pass_until_empty_stack(g_b);
        g_b = advance(
            &g_b,
            ALICE,
            GameCommand::CastUntargeted {
                spell: oid(&g_b, CardId(1)),
                payment: Some(mana_payment(&[(ManaType::White, 4)])),
            },
        );
        g_b = pass_until_empty_stack(g_b);

        let eval_b = g_b.execution().evaluated_characteristics().expect("eval B");
        let hum_b = eval_b.get(oid(&g_b, CardId(1))).expect("humility B");
        let ant_b = eval_b.get(oid(&g_b, CardId(3))).expect("anthem B");
        let hum_pt_b = &hum_b.power_toughness.as_ref().expect("hum pt B").derived;
        let ant_pt_b = &ant_b.power_toughness.as_ref().expect("ant pt B").derived;
        assert_eq!(
            (hum_pt_b.power.clone(), hum_pt_b.toughness.clone()),
            (1.into(), 1.into()),
            "When Humility has newer timestamp than Opalescence, Humility must be 1/1"
        );
        assert_eq!(
            (ant_pt_b.power.clone(), ant_pt_b.toughness.clone()),
            (1.into(), 1.into()),
            "When Humility has newer timestamp than Opalescence, MV-3 enchantment must be 1/1"
        );
    });
}

#[test]
fn cr_613_8_blood_moon_and_urborg_dependency_both_timestamps() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let blood_moon = compile_card(
            &vocab,
            "Blood Moon",
            "Enchantment",
            Some("{2}{R}"),
            None,
            "Nonbasic lands are Mountains.",
        );
        let urborg = compile_card(
            &vocab,
            "Urborg, Tomb of Yawgmoth",
            "Legendary Land",
            None,
            None,
            "Each land is a Swamp in addition to its other land types.",
        );
        let plains = compile_card(
            &vocab,
            "Plains",
            "Basic Land \u{2014} Plains",
            None,
            None,
            "({T}: Add {W}.)",
        );

        // Order A: Blood Moon already on battlefield, then Alice plays Urborg (Urborg has NEWER timestamp).
        // Under CR 613.8, Urborg depends on Blood Moon, so Blood Moon STILL applies first:
        // Urborg is a Mountain (NOT a Swamp), and Plains does NOT gain Swamp!
        let mut g_a = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: blood_moon.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: urborg.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: plains.clone(),
                },
            ],
            &[],
        );
        g_a = advance(
            &g_a,
            ALICE,
            GameCommand::PlayLand {
                land: oid(&g_a, CardId(2)),
            },
        );
        let eval_a = g_a.execution().evaluated_characteristics().expect("eval A");
        let urborg_a = eval_a.get(oid(&g_a, CardId(2))).expect("urborg A");
        let plains_a = eval_a.get(oid(&g_a, CardId(3))).expect("plains A");
        assert!(
            has_basic_land(urborg_a, BasicLandType::Mountain),
            "CR 613.8: Urborg must be a Mountain under Blood Moon"
        );
        assert!(
            !has_basic_land(urborg_a, BasicLandType::Swamp),
            "CR 613.8: Urborg must NOT be a Swamp under Blood Moon even with newer timestamp"
        );
        assert!(
            !has_basic_land(plains_a, BasicLandType::Swamp),
            "CR 613.8: Plains must NOT gain Swamp when Blood Moon removes Urborg's ability"
        );

        // Order B: Urborg already on battlefield, then Alice casts Blood Moon (Blood Moon has NEWER timestamp).
        let mut g_b = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: blood_moon,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: urborg,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: plains,
                },
            ],
            &[(ALICE, ManaType::Red, 3)],
        );
        // Before Blood Moon resolves, Plains IS a Swamp!
        assert!(has_basic_land(
            g_b.execution()
                .evaluated_characteristics()
                .expect("pre")
                .get(oid(&g_b, CardId(3)))
                .expect("plains pre"),
            BasicLandType::Swamp,
        ));
        g_b = advance(
            &g_b,
            ALICE,
            GameCommand::CastUntargeted {
                spell: oid(&g_b, CardId(1)),
                payment: Some(mana_payment(&[(ManaType::Red, 3)])),
            },
        );
        g_b = pass_until_empty_stack(g_b);
        let eval_b = g_b.execution().evaluated_characteristics().expect("eval B");
        let urborg_b = eval_b.get(oid(&g_b, CardId(2))).expect("urborg B");
        let plains_b = eval_b.get(oid(&g_b, CardId(3))).expect("plains B");
        assert!(has_basic_land(urborg_b, BasicLandType::Mountain));
        assert!(!has_basic_land(urborg_b, BasicLandType::Swamp));
        assert!(!has_basic_land(plains_b, BasicLandType::Swamp));
    });
}

#[test]
fn cr_613_dryad_of_the_ilysian_grove_and_eluge_flood_counters() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let dryad = compile_card(
            &vocab,
            "Dryad of the Ilysian Grove",
            "Enchantment Creature \u{2014} Nymph Dryad",
            Some("{2}{G}"),
            Some(("2", "4")),
            "You may play an additional land on each of your turns.\nLands you control are every basic land type in addition to their other types.",
        );
        let plains = compile_card(
            &vocab,
            "Plains",
            "Basic Land \u{2014} Plains",
            None,
            None,
            "({T}: Add {W}.)",
        );
        let mut g = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: dryad,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: plains.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: plains.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: plains,
                },
            ],
            &[],
        );

        // Play TWO lands in one turn via Dryad; third land play must fail!
        g = advance(
            &g,
            ALICE,
            GameCommand::PlayLand {
                land: oid(&g, CardId(2)),
            },
        );
        g = advance(
            &g,
            ALICE,
            GameCommand::PlayLand {
                land: oid(&g, CardId(3)),
            },
        );
        assert!(
            try_advance(
                &g,
                ALICE,
                GameCommand::PlayLand {
                    land: oid(&g, CardId(4)),
                },
            )
            .is_err(),
            "Dryad grants exactly one additional land play (2 total, not 3)"
        );

        let eval = g
            .execution()
            .evaluated_characteristics()
            .expect("eval dryad");
        let p2 = eval.get(oid(&g, CardId(2))).expect("plains 2");
        for blt in [
            BasicLandType::Plains,
            BasicLandType::Island,
            BasicLandType::Swamp,
            BasicLandType::Mountain,
            BasicLandType::Forest,
        ] {
            assert!(
                has_basic_land(p2, blt),
                "Dryad must grant {blt:?} to controlled lands"
            );
        }
        // Tap Plains for {B} using Dryad-granted Swamp mana ability!
        g = advance(
            &g,
            ALICE,
            GameCommand::ActivateMana {
                source: oid(&g, CardId(2)),
                ability: ManaAbilityRef::BasicLand(BasicLandType::Swamp),
            },
        );
        assert_eq!(g.execution().mana(ALICE, ManaType::Black), 1.into());

        // Eluge, the Shoreless Sea: ETB flood counter makes Mountain an Island and sets Eluge to 1/1.
        let eluge = compile_card(
            &vocab,
            "Eluge, the Shoreless Sea",
            "Legendary Creature \u{2014} Elemental Fish",
            Some("{1}{U}{U}{U}"),
            Some(("*", "*")),
            "Eluge's power and toughness are each equal to the number of Islands you control.\nWhenever Eluge enters or attacks, put a flood counter on target land. It's an Island in addition to its other types for as long as it has a flood counter on it.\nThe first instant or sorcery spell you cast each turn costs {U} (or {1}) less to cast for each land you control with a flood counter on it.",
        );
        let mtn = compile_card(
            &vocab,
            "Mountain",
            "Basic Land \u{2014} Mountain",
            None,
            None,
            "({T}: Add {R}.)",
        );
        let mut g_eluge = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(10),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: eluge,
                },
                SeedCard {
                    card: CardId(11),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: mtn.clone(),
                },
                SeedCard {
                    card: CardId(12),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: mtn,
                },
            ],
            &[(ALICE, ManaType::Blue, 4)],
        );
        g_eluge = advance(
            &g_eluge,
            ALICE,
            GameCommand::CastUntargeted {
                spell: oid(&g_eluge, CardId(10)),
                payment: Some(mana_payment(&[(ManaType::Blue, 4)])),
            },
        );
        g_eluge = pass_until_empty_stack(g_eluge);
        let d = g_eluge
            .pending_decision()
            .expect("Eluge ETB trigger target");
        g_eluge = advance(
            &g_eluge,
            ALICE,
            GameCommand::Reply {
                decision: d.id(),
                choice: DecisionReply::TriggerTarget(TargetRef::Object(oid(&g_eluge, CardId(11)))),
            },
        );
        g_eluge = pass_until_empty_stack(g_eluge);
        let eval_e = g_eluge
            .execution()
            .evaluated_characteristics()
            .expect("eluge eval");
        let eluge_pt = &eval_e
            .get(oid(&g_eluge, CardId(10)))
            .expect("eluge")
            .power_toughness
            .as_ref()
            .expect("pt")
            .derived;
        assert_eq!(
            (eluge_pt.power.clone(), eluge_pt.toughness.clone()),
            (1.into(), 1.into())
        );
        assert!(has_basic_land(
            eval_e.get(oid(&g_eluge, CardId(11))).expect("mtn 1"),
            BasicLandType::Island,
        ));
    });
}

#[test]
fn cr_616_1_doubling_season_hardened_scales_and_solemnity() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let doubling_season = compile_card(
            &vocab,
            "Doubling Season",
            "Enchantment",
            Some("{4}{G}"),
            None,
            "If an effect would create one or more tokens under your control, it creates twice that many of those tokens instead.\nIf an effect would put one or more counters on a permanent you control, it puts twice that many of those counters on that permanent instead.",
        );
        let hardened_scales = compile_card(
            &vocab,
            "Hardened Scales",
            "Enchantment",
            Some("{G}"),
            None,
            "If one or more +1/+1 counters would be put on a creature you control, that many plus one +1/+1 counters are put on it instead.",
        );
        let solemnity = compile_card(
            &vocab,
            "Solemnity",
            "Enchantment",
            Some("{2}{W}"),
            None,
            "Players can't get counters.\nCounters can't be put on artifacts, creatures, enchantments, or lands.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let pump = compile_card(
            &vocab,
            "Single Counter Spell",
            "Sorcery",
            Some("{G}"),
            None,
            "Put a +1/+1 counter on target creature.",
        );

        // Case A: Doubling Season + Hardened Scales -> affected player chooses order!
        // Order 1 (Scales first, then Doubling): doublers_first = 0 -> (1 + 1) * 2 = 4 counters.
        // Order 2 (Doubling first, then Scales): doublers_first = 1 -> (1 * 2) + 1 = 3 counters.
        for (doublers_first, expected) in [(0usize, 4i64), (1usize, 3i64)] {
            let mut g = start_game(
                vocab.clone(),
                vec![ALICE, BOB],
                ALICE,
                vec![
                    SeedCard {
                        card: CardId(1),
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: doubling_season.clone(),
                    },
                    SeedCard {
                        card: CardId(2),
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: hardened_scales.clone(),
                    },
                    SeedCard {
                        card: CardId(3),
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: bear.clone(),
                    },
                    SeedCard {
                        card: CardId(4),
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: pump.clone(),
                    },
                ],
                &[(ALICE, ManaType::Green, 1)],
            );
            g = advance(
                &g,
                ALICE,
                GameCommand::CastPaid {
                    spell: oid(&g, CardId(4)),
                    target: TargetRef::Object(oid(&g, CardId(3))),
                    payment: mana_payment(&[(ManaType::Green, 1)]),
                },
            );
            g = pass_until_empty_stack(g);
            let d = g
                .pending_decision()
                .expect("CR 616.1 must prompt for Doubling Season vs Hardened Scales ordering");
            assert!(
                matches!(d.frame(), RuleFrame::CounterReplacement(_)),
                "expected CounterReplacement decision, got {:?}",
                d.frame()
            );
            g = advance(
                &g,
                d.chooser(),
                GameCommand::Reply {
                    decision: d.id(),
                    choice: DecisionReply::ApplyCounterDoublersFirst(doublers_first),
                },
            );
            assert_eq!(
                g.execution()
                    .permanent_counter_count(oid(&g, CardId(3)), CounterKind::PlusOne),
                RulesInteger::from(expected),
                "doublers_first={doublers_first} must yield {expected} +1/+1 counters"
            );
        }

        // Case B: Solemnity + Doubling Season + Hardened Scales -> 0 counters put on creature!
        let mut g_sol = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: doubling_season,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: hardened_scales,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: solemnity,
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear,
                },
                SeedCard {
                    card: CardId(5),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: pump,
                },
            ],
            &[(ALICE, ManaType::Green, 1)],
        );
        g_sol = advance(
            &g_sol,
            ALICE,
            GameCommand::CastPaid {
                spell: oid(&g_sol, CardId(5)),
                target: TargetRef::Object(oid(&g_sol, CardId(4))),
                payment: mana_payment(&[(ManaType::Green, 1)]),
            },
        );
        g_sol = pass_until_empty_stack(g_sol);
        assert_eq!(
            g_sol
                .execution()
                .permanent_counter_count(oid(&g_sol, CardId(4)), CounterKind::PlusOne),
            RulesInteger::from(0),
            "Solemnity must prevent all counters on creatures even with Doubling Season and Hardened Scales"
        );
    });
}

#[test]
fn four_player_apnap_triggers_and_nested_stack_copy_chain() {
    with_large_stack(|| {
        let vocab = test_vocab();

        // 1. 4-player APNAP ordering: Alice (active), Bob, Carol, Dave each control a trigger
        //    that fires when a creature enters. Each player's trigger gains 1 life; stack order
        //    MUST be Alice (bottom) -> Bob -> Carol -> Dave (top), so Dave resolves FIRST and
        //    Alice resolves LAST!
        let watcher = compile_card(
            &vocab,
            "APNAP Watcher",
            "Creature \u{2014} Human Cleric",
            Some("{1}{W}"),
            Some(("1", "1")),
            "Whenever another creature enters, you gain 1 life.",
        );
        let bear = compile_card(
            &vocab,
            "Grizzly Bears",
            "Creature \u{2014} Bear",
            Some("{1}{G}"),
            Some(("2", "2")),
            "",
        );
        let mut g_apnap = start_game(
            vocab.clone(),
            vec![ALICE, BOB, CAROL, DAVE],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: watcher.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: watcher.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: CAROL,
                    destination: ObjectDestination::Battlefield { controller: CAROL },
                    program: watcher.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: DAVE,
                    destination: ObjectDestination::Battlefield { controller: DAVE },
                    program: watcher,
                },
                SeedCard {
                    card: CardId(5),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bear,
                },
            ],
            &[(ALICE, ManaType::Green, 2)],
        );
        g_apnap = advance(
            &g_apnap,
            ALICE,
            GameCommand::CastUntargeted {
                spell: oid(&g_apnap, CardId(5)),
                payment: Some(mana_payment(&[(ManaType::Green, 2)])),
            },
        );
        // Resolve Grizzly Bears (4 passes in 4-player game).
        for seat in [ALICE, BOB, CAROL, DAVE] {
            g_apnap = advance(&g_apnap, seat, GameCommand::Pass);
        }
        let controllers: Vec<SeatId> = g_apnap
            .execution()
            .window()
            .entries()
            .iter()
            .map(|e| e.controller())
            .collect();
        assert_eq!(
            controllers,
            vec![ALICE, BOB, CAROL, DAVE],
            "CR 603.3b: 4-player triggers must stack in APNAP order [Alice (bottom), Bob, Carol, Dave (top)]"
        );
        // Resolve top trigger -> Dave gains 1 life FIRST while Alice/Bob/Carol are still at 20!
        for seat in [ALICE, BOB, CAROL, DAVE] {
            g_apnap = advance(&g_apnap, seat, GameCommand::Pass);
        }
        assert_eq!(g_apnap.execution().life_total(DAVE), Some(&21.into()));
        assert_eq!(g_apnap.execution().life_total(CAROL), Some(&20.into()));
        assert_eq!(g_apnap.execution().life_total(BOB), Some(&20.into()));
        assert_eq!(g_apnap.execution().life_total(ALICE), Some(&20.into()));
        g_apnap = pass_until_empty_stack(g_apnap);
        for seat in [ALICE, BOB, CAROL, DAVE] {
            assert_eq!(g_apnap.execution().life_total(seat), Some(&21.into()));
        }

        // 2. Nested 3-player stack-copy chain:
        //    Alice casts Lightning Bolt targeting Bob.
        //    Bob casts Reverberate targeting Alice's Lightning Bolt.
        //    Carol casts Twincast targeting Bob's Reverberate!
        //    Twincast resolves -> copies Reverberate (targets Bolt) -> copy resolves -> copies
        //    Bolt (targets Dave!). Then Bob's Reverberate resolves -> copies Bolt (targets Carol!).
        //    Then Alice's Bolt resolves -> hits Bob! Result: Bob=17, Carol=17, Dave=17, Alice=20.
        let bolt = compile_card(
            &vocab,
            "Lightning Bolt",
            "Instant",
            Some("{R}"),
            None,
            "Lightning Bolt deals 3 damage to any target.",
        );
        let reverb = compile_card(
            &vocab,
            "Reverberate",
            "Instant",
            Some("{R}{R}"),
            None,
            "Copy target instant or sorcery spell. You may choose new targets for the copy.",
        );
        let twincast = compile_card(
            &vocab,
            "Twincast",
            "Instant",
            Some("{U}{U}"),
            None,
            "Copy target instant or sorcery spell. You may choose new targets for the copy.",
        );
        let mut g_stack = start_game(
            vocab,
            vec![ALICE, BOB, CAROL, DAVE],
            ALICE,
            vec![
                SeedCard {
                    card: CardId(10),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt,
                },
                SeedCard {
                    card: CardId(11),
                    owner: BOB,
                    destination: ObjectDestination::Hand,
                    program: reverb,
                },
                SeedCard {
                    card: CardId(12),
                    owner: CAROL,
                    destination: ObjectDestination::Hand,
                    program: twincast,
                },
            ],
            &[
                (ALICE, ManaType::Red, 1),
                (BOB, ManaType::Red, 2),
                (CAROL, ManaType::Blue, 2),
            ],
        );
        // Alice casts Lightning Bolt -> Bob
        g_stack = advance(
            &g_stack,
            ALICE,
            GameCommand::CastPaid {
                spell: oid(&g_stack, CardId(10)),
                target: TargetRef::Player(BOB),
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        );
        let bolt_entry = g_stack.execution().window().entries()[0].id();
        g_stack = advance(&g_stack, ALICE, GameCommand::Pass);
        // Bob responds with Reverberate -> Bolt
        g_stack = advance(
            &g_stack,
            BOB,
            GameCommand::CastPaid {
                spell: oid(&g_stack, CardId(11)),
                target: TargetRef::Stack(bolt_entry),
                payment: mana_payment(&[(ManaType::Red, 2)]),
            },
        );
        let reverb_entry = g_stack.execution().window().entries()[1].id();
        g_stack = advance(&g_stack, BOB, GameCommand::Pass);
        // Carol responds with Twincast -> Reverberate
        g_stack = advance(
            &g_stack,
            CAROL,
            GameCommand::CastPaid {
                spell: oid(&g_stack, CardId(12)),
                target: TargetRef::Stack(reverb_entry),
                payment: mana_payment(&[(ManaType::Blue, 2)]),
            },
        );

        let mut copy_retargets = 0usize;
        for _ in 0..80 {
            if let Some(d) = g_stack.pending_decision() {
                let did = d.id();
                let chooser = d.chooser();
                match d.frame() {
                    RuleFrame::CopyTargets(_) => {
                        copy_retargets += 1;
                        // Carol's copy of Reverberate keeps targeting Bolt;
                        // Carol's copy of Bolt retargets Dave;
                        // Bob's copy of Bolt retargets Carol!
                        let choice = if copy_retargets == 1 {
                            CopyTargetChoice::Retain
                        } else if chooser == CAROL {
                            CopyTargetChoice::Change(TargetRef::Player(DAVE))
                        } else {
                            CopyTargetChoice::Change(TargetRef::Player(CAROL))
                        };
                        g_stack = advance(
                            &g_stack,
                            chooser,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::CopyTargets(choice),
                            },
                        );
                    }
                    other => panic!("unexpected stack-copy decision: {other:?}"),
                }
                continue;
            }
            if g_stack.execution().window().entries().is_empty() {
                break;
            }
            let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                g_stack.execution().window().phase()
            else {
                break;
            };
            g_stack = advance(&g_stack, holder, GameCommand::Pass);
        }
        assert_eq!(
            copy_retargets, 3,
            "must resolve all 3 copy retarget prompts"
        );
        assert_eq!(g_stack.execution().life_total(ALICE), Some(&20.into()));
        assert_eq!(g_stack.execution().life_total(BOB), Some(&17.into()));
        assert_eq!(g_stack.execution().life_total(CAROL), Some(&17.into()));
        assert_eq!(g_stack.execution().life_total(DAVE), Some(&17.into()));
    });
}
