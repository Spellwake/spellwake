//! Offline reproductions using pinned Oracle faces and normal game commands.
use super::*;
use Placement::{OurField, OurHand, OurLibrary, TheirField, TheirGraveyard, TheirHand};
use spellwake_card_programs::custom_card::{CustomCardCompileInput, compile_custom_card};
use spellwake_engine::{land::BasicLandType, mana::ManaAbilityRef};
use std::sync::OnceLock;

#[path = "../../../../../crates/engine/test_support/creature_vocabulary.rs"]
mod vocabulary;

#[derive(Clone, Copy)]
enum Placement {
    OurField,
    OurHand,
    OurLibrary,
    TheirField,
    TheirHand,
    TheirGraveyard,
}

fn vocabulary_input() -> Arc<CreatureTypeVocabulary> {
    static INPUT: OnceLock<Arc<CreatureTypeVocabulary>> = OnceLock::new();
    INPUT
        .get_or_init(|| {
            let path = std::env::var_os("SPELLWAKE_CREATURE_VOCABULARY_INPUT")
                .expect("pinned CI vocabulary path");
            vocabulary::load_vocabulary(std::path::Path::new(&path)).unwrap()
        })
        .clone()
}

fn program(name: &str) -> Program {
    static CARDS: OnceLock<BTreeMap<String, CustomCardCompileInput>> = OnceLock::new();
    let cards =
        CARDS.get_or_init(|| serde_json::from_str(include_str!("oracle-faces.json")).unwrap());
    let result = compile_custom_card(&cards[name], &vocabulary_input());
    *result
        .program
        .unwrap_or_else(|| panic!("{name} did not compile: {:?}", result.report.diagnostics))
}

fn real_game(cards: &[(&str, Placement)], mana: &[(SeatId, ManaType, i64)]) -> GameState {
    game_at(Step::PrecombatMain, cards, mana)
}

fn game_at(step: Step, cards: &[(&str, Placement)], mana: &[(SeatId, ManaType, i64)]) -> GameState {
    game_with_padding(step, cards, mana, 8)
}
fn game_with_padding(
    step: Step,
    cards: &[(&str, Placement)],
    mana: &[(SeatId, ManaType, i64)],
    padding: u64,
) -> GameState {
    let seeded = cards
        .iter()
        .enumerate()
        .map(|(i, &(name, place))| {
            let owner = if matches!(place, TheirField | TheirHand | TheirGraveyard) {
                BOB
            } else {
                ALICE
            };
            SeedCard {
                card: CardId(i as u64 + 1),
                owner,
                destination: match place {
                    OurField | TheirField => ObjectDestination::Battlefield { controller: owner },
                    OurHand | TheirHand => ObjectDestination::Hand,
                    OurLibrary => ObjectDestination::LibraryTop,
                    TheirGraveyard => ObjectDestination::Graveyard,
                },
                program: program(name),
            }
        })
        .collect();
    start_game_at(vocabulary_input(), seeded, mana, padding, step)
}
fn resolve_top(game: &GameState) -> GameState {
    assert!(
        !game.execution().window().entries().is_empty(),
        "expected a spell or ability on the stack"
    );
    super::resolve_top(game)
}
fn tap(g: &GameState, n: u64, ability: ManaAbilityRef) -> GameState {
    advance(
        g,
        ALICE,
        GameCommand::ActivateMana {
            source: object(g, n).id(),
            ability,
        },
    )
    .into_state()
}
fn mana_ability(g: &GameState, n: u64) -> ManaAbilityRef {
    board_view(g, n)
        .mana_abilities()
        .into_iter()
        .next()
        .expect("card must expose an activatable mana ability")
}

#[test]
#[ignore = "executed by the reported-cards benchmark"]
fn ancient_tomb() {
    let g = real_game(&[("Ancient Tomb", OurField)], &[]);
    let g = tap(&g, 1, mana_ability(&g, 1));
    assert_eq!(g.execution().mana(ALICE, ManaType::Colourless), 2.into());
    assert_eq!(life(&g, ALICE), 18.into());
}
#[test]
#[ignore = "executed by the reported-cards benchmark"]
fn urborg() {
    let g = real_game(
        &[
            ("Urborg, Tomb of Yawgmoth", OurField),
            ("Ancient Tomb", OurField),
        ],
        &[],
    );
    let g = tap(&g, 2, ManaAbilityRef::BasicLand(BasicLandType::Swamp));
    assert_eq!(g.execution().mana(ALICE, ManaType::Black), 1.into());
    assert_eq!(life(&g, ALICE), 20.into());
}
#[test]
#[ignore = "executed by the reported-cards benchmark"]
fn crypt_ghast() {
    let g = real_game(&[("Crypt Ghast", OurField), ("Swamp", OurField)], &[]);
    let g = tap(&g, 2, ManaAbilityRef::BasicLand(BasicLandType::Swamp));
    assert_eq!(g.execution().mana(ALICE, ManaType::Black), 2.into());
}
#[test]
#[ignore = "executed by the reported-cards benchmark"]
fn skullclamp() {
    let g = real_game(
        &[("Skullclamp", OurField), ("Llanowar Elves", OurField)],
        &[(ALICE, ManaType::Colourless, 1)],
    );
    let g = advance(
        &g,
        ALICE,
        GameCommand::ActivateAbility {
            source: object(&g, 1).id(),
            ability: first_activated_id(&g, 1),
            target: TargetRef::Object(object(&g, 2).id()),
            payment: pay_mana(&[(ManaType::Colourless, 1)]),
        },
    )
    .into_state();
    let g = resolve_top(&g);
    assert_eq!(object(&g, 2).zone(), ObjectZone::Graveyard(ALICE));
    let g = resolve_top(&g);
    assert_eq!(hand_count(&g, ALICE), 2);
}
#[test]
#[ignore = "executed by the reported-cards benchmark"]
fn zaxara() {
    let g = real_game(
        &[("Zaxara, the Exemplary", OurField), ("Blaze", OurHand)],
        &[(ALICE, ManaType::Red, 1), (ALICE, ManaType::Colourless, 3)],
    );
    let g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g, 2).id(),
            target: Some(TargetRef::Player(BOB)),
            payment: CastingPayment {
                chosen_x: Some(3.into()),
                mana: pay_mana(&[(ManaType::Red, 1), (ManaType::Colourless, 3)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    assert_eq!(
        g.execution().window().entries().len(),
        2,
        "expected Blaze and Zaxara trigger"
    );
    let g = resolve_top(&g);
    check_tokens(&g, ALICE, 1, "Hydra");
    let objects: Vec<_> = g
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| matches!(o.zone(), ObjectZone::Battlefield) && o.id() != object(&g, 1).id())
        .collect();
    assert_eq!(objects.len(), 1, "expected a surviving Hydra");
    assert_eq!(
        g.execution()
            .current_characteristics(objects[0].id())
            .unwrap()
            .unwrap()
            .plus_one_counters,
        3.into()
    );
}

fn equip_card(name: &str, cost: i64) {
    let mut g = real_game(
        &[
            (name, OurField),
            ("Llanowar Elves", OurField),
            ("Grizzly Bears", OurField),
        ],
        &[(ALICE, ManaType::Colourless, 2 * cost)],
    );
    for host in [2, 3] {
        g = advance(
            &g,
            ALICE,
            GameCommand::ActivateAbility {
                source: object(&g, 1).id(),
                ability: first_activated_id(&g, 1),
                target: TargetRef::Object(object(&g, host).id()),
                payment: if cost == 0 {
                    None
                } else {
                    pay_mana(&[(ManaType::Colourless, cost)])
                },
            },
        )
        .into_state();
        g = resolve_top(&g);
        assert_eq!(
            g.execution().attached_to(object(&g, 1).id()),
            Some(TargetRef::Object(object(&g, host).id()))
        );
    }
}
#[test]
#[ignore = "executed by the reported-cards benchmark"]
fn greaves() {
    equip_card("Lightning Greaves", 0)
}
#[test]
#[ignore = "executed by the reported-cards benchmark"]
fn boots() {
    equip_card("Swiftfoot Boots", 1)
}
#[test]
#[ignore = "executed by the reported-cards benchmark"]
fn ballista() {
    let g = real_game(
        &[("Walking Ballista", OurHand)],
        &[(ALICE, ManaType::Colourless, 4)],
    );
    let g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g, 1).id(),
            target: None,
            payment: CastingPayment {
                chosen_x: Some(2.into()),
                mana: pay_mana(&[(ManaType::Colourless, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let g = resolve_top(&g);
    assert_eq!(object(&g, 1).zone(), ObjectZone::Battlefield);
    assert_eq!(
        g.execution()
            .current_characteristics(object(&g, 1).id())
            .unwrap()
            .unwrap()
            .plus_one_counters,
        2.into()
    );
}

#[test]
#[ignore = "executed by the reported-cards benchmark"]
fn kenway_vehicles() {
    check_kenway("Cargo Ship");
}
#[test]
#[ignore = "executed by the reported-cards benchmark"]
fn kenway_pirates() {
    check_kenway("Oaken Siren");
}
fn check_kenway(tapper: &str) {
    let mut g = game_at(
        Step::PostcombatMain,
        &[
            ("Edward Kenway", OurField),
            (tapper, OurField),
            (tapper, OurField),
        ],
        &[],
    );
    if tapper == "Oaken Siren" {
        g = next_own_main(g);
    }
    for id in [2, 3] {
        g = tap(&g, id, mana_ability(&g, id));
        assert_eq!(object(&g, id).tapped(), Some(true));
    }
    g = until(g, |s| {
        s.turn().unwrap().position().step == Step::End
            && !s.execution().window().entries().is_empty()
    });
    assert_eq!(
        g.execution().window().entries().len(),
        1,
        "end step trigger"
    );
    g = resolve_top(&g);
    if let Some(RuleFrame::TimestampOrder(o)) = g.pending_decision().map(|p| p.frame().clone()) {
        g = reply(
            &g,
            DecisionReply::TimestampOrder(o.members().iter().map(|m| m.member).collect()),
        );
    }
    assert!(
        g.pending_decision().is_none(),
        "pending decision {:?}",
        g.pending_decision()
    );
    assert!(
        g.execution().window().entries().is_empty(),
        "unresolved stack"
    );
    let count = g
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| {
            o.zone() == ObjectZone::Battlefield
                && o.is_token()
                && o.controller() == Some(ALICE)
                && g.execution()
                    .current_characteristics(o.id())
                    .unwrap()
                    .unwrap()
                    .current_artifact_subtypes
                    .contains(&ArtifactSubtype::Treasure)
        })
        .count();
    assert_eq!(
        count, 2,
        "two tapped qualifying permanents should produce two Treasures"
    );
}
#[test]
#[ignore = "executed by the reported-cards benchmark"]
fn puresteel() {
    let g = real_game(
        &[
            ("Puresteel Paladin", OurField),
            ("Bonesplitter", OurField),
            ("Sol Ring", OurField),
            ("Lightning Greaves", OurField),
        ],
        &[],
    );
    let equip = object(&g, 2).id();
    let view = g
        .execution()
        .current_characteristics(equip)
        .unwrap()
        .unwrap();
    let ability = *view
        .granted_activated
        .keys()
        .next()
        .expect("free equip grant");
    let g = advance(
        &g,
        ALICE,
        GameCommand::ActivateGranted {
            source: equip,
            effect: ability,
            target: Some(TargetRef::Object(object(&g, 1).id())),
            payment: None,
        },
    )
    .into_state();
    let g = resolve_top(&g);
    assert_eq!(
        g.execution().attached_to(equip),
        Some(TargetRef::Object(object(&g, 1).id()))
    );
}

#[test]
#[ignore = "executed by the reported-cards benchmark"]
fn sauron() {
    let g = real_game(
        &[
            ("Sauron, the Dark Lord", TheirField),
            ("Lightning Bolt", OurHand),
        ],
        &[(ALICE, ManaType::Red, 1)],
    );
    let mut g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g, 2).id(),
            target: Some(TargetRef::Object(object(&g, 1).id())),
            payment: CastingPayment {
                mana: pay_mana(&[(ManaType::Red, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    while let Some(RuleFrame::Triggers(o)) = g.pending_decision().map(|p| p.frame().clone()) {
        g = reply(&g, DecisionReply::OrderTriggers(o.instances().to_vec()));
    }
    for _ in 0..12 {
        if let Some(RuleFrame::OptionalEffect(_)) = g.pending_decision().map(|p| p.frame().clone())
        {
            g = reply(
                &g,
                DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
            );
            continue;
        }
        if g.execution().window().entries().is_empty() || g.pending_decision().is_some() {
            break;
        }
        g = pass(&g);
    }
    assert!(
        g.pending_decision().is_none(),
        "pending decision {:?}",
        g.pending_decision()
    );
    assert!(g.execution().window().entries().is_empty());
    assert_eq!(object(&g, 2).zone(), ObjectZone::Graveyard(ALICE));
    assert_eq!(
        g.execution().battlefield_marked_damage(object(&g, 1).id()),
        Some(0.into())
    );
}

use ManaType::{Black, Blue, Colourless, Green, Red, White};
use spellwake_engine::combat::{AttackDeclaration, CombatDecision};
use spellwake_engine::effects::CounterKind;
use spellwake_engine::program::ArtifactSubtype;

fn cast(g: &GameState, id: u64, cost: &[(ManaType, i64)], target: Option<TargetRef>) -> GameState {
    advance(
        g,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(g, id).id(),
            target,
            payment: CastingPayment {
                mana: pay_mana(cost),
                ..Default::default()
            },
        },
    )
    .into_state()
}

fn play_land(g: &GameState, id: u64) -> GameState {
    advance(
        g,
        ALICE,
        GameCommand::PlayLand {
            land: object(g, id).id(),
        },
    )
    .into_state()
}

fn tokens(g: &GameState, owner: SeatId) -> Vec<&GameObject> {
    g.execution()
        .window()
        .cards()
        .iter()
        .filter(|o| {
            o.is_token() && o.zone() == ObjectZone::Battlefield && o.controller() == Some(owner)
        })
        .collect()
}

fn order_tokens(mut g: GameState) -> GameState {
    if let Some(RuleFrame::TimestampOrder(order)) = g.pending_decision().map(|p| p.frame().clone())
    {
        g = reply(
            &g,
            DecisionReply::TimestampOrder(order.members().iter().map(|m| m.member).collect()),
        );
    }
    g
}

/// Advance ordinary priority windows, explicitly declining combat when no attacks are requested.
fn until(mut g: GameState, goal: impl Fn(&GameState) -> bool) -> GameState {
    for _ in 0..160 {
        if goal(&g) {
            return g;
        }
        g = match g.pending_decision().map(|p| p.frame().clone()) {
            Some(RuleFrame::Combat(CombatDecision::Attackers(_))) => {
                reply(&g, DecisionReply::DeclareAttackers(vec![]))
            }
            Some(RuleFrame::Combat(CombatDecision::Blockers(_))) => {
                reply(&g, DecisionReply::DeclareBlockers(vec![]))
            }
            Some(RuleFrame::TimestampOrder(_)) => order_tokens(g),
            Some(RuleFrame::Triggers(order)) => {
                reply(&g, DecisionReply::OrderTriggers(order.instances().to_vec()))
            }
            None => pass(&g),
            Some(frame) => panic!("unexpected decision before requested checkpoint: {frame:?}"),
        };
    }
    panic!("requested checkpoint was never reached")
}

fn attack(g: GameState, attackers: &[u64]) -> GameState {
    let g = until(g, |s| {
        matches!(
            s.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Combat(CombatDecision::Attackers(_)))
        )
    });
    reply(
        &g,
        DecisionReply::DeclareAttackers(
            attackers
                .iter()
                .map(|&id| AttackDeclaration {
                    attacker: object(&g, id).id(),
                    defender: BOB,
                    defending_planeswalker: None,
                })
                .collect(),
        ),
    )
}

fn next_own_main(g: GameState) -> GameState {
    until(g, |s| {
        s.turn().unwrap().position().number == 3
            && s.turn().unwrap().position().step == Step::PrecombatMain
    })
}

fn first_trigger(g: GameState) -> GameState {
    until(g, |s| {
        !s.execution().window().entries().is_empty() && s.pending_decision().is_none()
    })
}

macro_rules! case {
    ($name:ident, $body:block) => {
        #[test]
        #[ignore = "executed by the reported-cards benchmark"]
        fn $name() $body
    };
}

case!(chrome_mox, {
    let g = real_game(&[("Chrome Mox", OurHand), ("Lightning Bolt", OurHand)], &[]);
    let g = resolve_top(&cast(&g, 1, &[], None));
    let g = resolve_top(&g);
    let g = if matches!(
        g.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::OptionalEffect(_))
    ) {
        reply(
            &g,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
        )
    } else {
        g
    };
    let g = if g.pending_decision().is_some() {
        reply(
            &g,
            DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![object(&g, 2).id()])),
        )
    } else {
        g
    };
    assert_eq!(object(&g, 2).zone(), ObjectZone::Exile);
    let g = tap(&g, 1, mana_ability(&g, 1));
    let g = reply(&g, DecisionReply::ManaColor(Red));
    assert_eq!(g.execution().mana(ALICE, Red), 1.into());
});

case!(mana_leak, {
    let g = real_game(
        &[("Memnite", OurHand), ("Mana Leak", OurHand)],
        &[(Blue, 1), (Colourless, 1)].map(|(t, n)| (ALICE, t, n)),
    );
    let g = cast(&g, 1, &[], None);
    let spell = g.execution().window().entries().last().unwrap().id();
    let g = cast(
        &g,
        2,
        &[(Blue, 1), (Colourless, 1)],
        Some(TargetRef::Stack(spell)),
    );
    let mut g = resolve_top(&g);
    if g.pending_decision().is_some() {
        g = reply(
            &g,
            DecisionReply::ResolutionPayment(ResolutionPaymentReply::Decline),
        );
    }
    assert_eq!(object(&g, 1).zone(), ObjectZone::Graveyard(ALICE));
});

case!(emmara, {
    let g = real_game(&[("Emmara, Soul of the Accord", OurField)], &[]);
    let g = resolve_top(&attack(g, &[1]));
    let t = tokens(&g, ALICE);
    assert_eq!(t.len(), 1);
    let view = g
        .execution()
        .current_characteristics(t[0].id())
        .unwrap()
        .unwrap();
    assert!(
        view.keywords
            .contains(&spellwake_engine::characteristics::KeywordAbility::Lifelink)
    );
});
case!(ovika, {
    let g = real_game(
        &[("Ovika, Enigma Goliath", OurField), ("Mind Stone", OurHand)],
        &[(ALICE, Colourless, 2)],
    );
    let g = order_tokens(resolve_top(&cast(&g, 2, &[(Colourless, 2)], None)));
    assert_eq!(tokens(&g, ALICE).len(), 2);
});
case!(urza, {
    let g = game_at(
        Step::PostcombatMain,
        &[("Urza, Chief Artificer", OurField)],
        &[],
    );
    let g = resolve_top(&first_trigger(g));
    assert_eq!(tokens(&g, ALICE).len(), 1);
    let view = g
        .execution()
        .current_characteristics(tokens(&g, ALICE)[0].id())
        .unwrap()
        .unwrap();
    assert!(
        view.current_creature_subtypes
            .contains(&vocabulary_input().resolve_label("Construct").unwrap())
    );
});
case!(kydele, {
    let g = real_game(
        &[
            ("Kydele, Chosen of Kruphix", OurField),
            ("Divination", OurHand),
            ("Island", OurField),
            ("Sol Ring", OurField),
        ],
        &[],
    );
    let g = next_own_main(g);
    let before = hand_count(&g, ALICE);
    let g = tap(&g, 3, ManaAbilityRef::BasicLand(BasicLandType::Island));
    let g = tap(&g, 4, mana_ability(&g, 4));
    let g = resolve_top(&cast(&g, 2, &[(Blue, 1), (Colourless, 2)], None));
    assert_eq!(hand_count(&g, ALICE), before + 1);
    let g = tap(&g, 1, mana_ability(&g, 1));
    assert_eq!(g.execution().mana(ALICE, Colourless), 3.into());
});
case!(gyre_sage, {
    let g = real_game(
        &[
            ("Gyre Sage", OurField),
            ("Grizzly Bears", OurHand),
            ("Forest", OurField),
            ("Sol Ring", OurField),
        ],
        &[],
    );
    let g = next_own_main(g);
    let g = tap(&g, 3, ManaAbilityRef::BasicLand(BasicLandType::Forest));
    let g = tap(&g, 4, mana_ability(&g, 4));
    let g = resolve_top(&cast(&g, 2, &[(Green, 1), (Colourless, 1)], None));
    let g = resolve_top(&g);
    assert_eq!(
        g.execution()
            .current_characteristics(object(&g, 1).id())
            .unwrap()
            .unwrap()
            .plus_one_counters,
        1.into()
    );
    let g = tap(&g, 1, mana_ability(&g, 1));
    assert_eq!(g.execution().mana(ALICE, Green), 1.into());
});
case!(nightscape, {
    let g = real_game(
        &[("Nightscape Familiar", OurField), ("Divination", OurHand)],
        &[(ALICE, Blue, 1), (ALICE, Colourless, 1)],
    );
    let g = resolve_top(&cast(&g, 2, &[(Blue, 1), (Colourless, 1)], None));
    assert_eq!(hand_count(&g, ALICE), 2);
});
case!(tribute, {
    let g = real_game(
        &[
            ("Tribute to the World Tree", OurField),
            ("Memnite", OurHand),
        ],
        &[],
    );
    let g = resolve_top(&resolve_top(&cast(&g, 2, &[], None)));
    assert_eq!(
        g.execution()
            .current_characteristics(object(&g, 2).id())
            .unwrap()
            .unwrap()
            .plus_one_counters,
        2.into()
    );
    assert_eq!(hand_count(&g, ALICE), 0);
});

case!(omnath_creation, {
    let g = real_game(
        &[("Omnath, Locus of Creation", OurField), ("Forest", OurHand)],
        &[],
    );
    let g = resolve_top(&play_land(&g, 2));
    assert_eq!(life(&g, ALICE), 24.into());
});
case!(ugins_labyrinth, {
    let g = real_game(
        &[("Ugin's Labyrinth", OurHand), ("Worn Powerstone", OurHand)],
        &[],
    );
    let mut g = play_land(&g, 1);
    if !g.execution().window().entries().is_empty() {
        g = resolve_top(&g);
    }
    if g.pending_decision().is_some() {
        g = reply(
            &g,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Decline),
        );
    }
    let g = tap(&g, 1, mana_ability(&g, 1));
    assert_eq!(g.execution().mana(ALICE, Colourless), 1.into());
});
case!(lonely_mountain, {
    for (equipment, expected_tapped) in [(false, true), (true, false)] {
        let mut cards = vec![("The Lonely Mountain", OurHand)];
        if equipment {
            cards.push(("Bonesplitter", OurField));
        }
        let g = play_land(&real_game(&cards, &[]), 1);
        assert_eq!(object(&g, 1).tapped(), Some(expected_tapped));
    }
});
case!(coldsteel, {
    let g = real_game(&[("Coldsteel Heart", OurHand)], &[(ALICE, Colourless, 2)]);
    let g = resolve_top(&cast(&g, 1, &[(Colourless, 2)], None));
    let g = reply(
        &g,
        DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::Color(Green)),
    );
    assert_eq!(object(&g, 1).tapped(), Some(true));
    let g = until(g, |s| {
        s.turn().unwrap().position().number == 3
            && s.turn().unwrap().position().step == Step::PrecombatMain
    });
    let g = tap(&g, 1, mana_ability(&g, 1));
    assert_eq!(g.execution().mana(ALICE, Green), 1.into());
});
fn thriving(name: &str, fixed: ManaType, chosen: ManaType) {
    let g = real_game(&[(name, OurHand)], &[]);
    let g = advance(
        &g,
        ALICE,
        GameCommand::PlayLandWithEntryColor {
            land: object(&g, 1).id(),
            color: chosen,
        },
    )
    .into_state();
    assert_eq!(object(&g, 1).tapped(), Some(true));
    let g = until(g, |s| {
        s.turn().unwrap().position().number == 3
            && s.turn().unwrap().position().step == Step::PrecombatMain
    });
    let g = tap(&g, 1, mana_ability(&g, 1));
    for color in [fixed, chosen] {
        let result = reply(&g, DecisionReply::ManaColor(color));
        assert_eq!(result.execution().mana(ALICE, color), 1.into());
    }
}
case!(thriving_bluff, { thriving("Thriving Bluff", Red, Blue) });
case!(thriving_grove, { thriving("Thriving Grove", Green, Black) });
case!(thriving_heath, { thriving("Thriving Heath", White, Red) });
case!(thriving_isle, { thriving("Thriving Isle", Blue, White) });
case!(thriving_moor, { thriving("Thriving Moor", Black, Green) });
case!(rugged_prairie, {
    let g = real_game(&[("Rugged Prairie", OurField)], &[(ALICE, Red, 1)]);
    let g = advance(
        &g,
        ALICE,
        GameCommand::ActivateHybridMana {
            source: object(&g, 1).id(),
            ability: ManaAbilityRef::Printed(spellwake_engine::mana::ManaAbilityId(1)),
            payment: pay_mana(&[(Red, 1)]).unwrap(),
            bundle: BTreeMap::from([(Red, 1.into()), (White, 1.into())]),
        },
    )
    .into_state();
    assert_eq!(g.execution().mana(ALICE, Red), 1.into());
    assert_eq!(g.execution().mana(ALICE, White), 1.into());
});

fn board_view(g: &GameState, id: u64) -> spellwake_engine::characteristics::ObjectCharacteristics {
    g.execution()
        .current_characteristics(object(g, id).id())
        .unwrap()
        .unwrap()
}
fn check_tokens(g: &GameState, owner: SeatId, expected: usize, subtype: &str) {
    let ts = tokens(g, owner);
    assert_eq!(ts.len(), expected);
    let kind = vocabulary_input().resolve_label(subtype).unwrap();
    for t in ts {
        assert!(
            g.execution()
                .current_characteristics(t.id())
                .unwrap()
                .unwrap()
                .current_creature_subtypes
                .contains(&kind)
        );
    }
}

case!(beanstalk, {
    let g = game_with_padding(
        Step::PrecombatMain,
        &[("Beanstalk Giant", OurHand), ("Forest", OurLibrary)],
        &[(ALICE, Green, 2), (ALICE, Colourless, 8)],
        0,
    );
    let g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g, 1).id(),
            target: None,
            payment: CastingPayment {
                adventure: true,
                mana: pay_mana(&[(Green, 1), (Colourless, 2)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let g = resolve_top(&g);
    let g = reply(
        &g,
        DecisionReply::LibraryTop(LibraryTopReply::Search {
            selected: Some(object(&g, 2).id()),
        }),
    );
    assert_eq!(object(&g, 2).zone(), ObjectZone::Battlefield);
    assert_eq!(object(&g, 1).zone(), ObjectZone::Exile);
    let g = resolve_top(&cast(&g, 1, &[(Colourless, 6), (Green, 1)], None));
    assert_eq!(object(&g, 1).zone(), ObjectZone::Battlefield);
});

case!(tempest_hart, {
    let g = real_game(
        &[("Tempest Hart", OurHand)],
        &[(ALICE, Blue, 1), (ALICE, Colourless, 1)],
    );
    let g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g, 1).id(),
            target: None,
            payment: CastingPayment {
                adventure: true,
                mana: pay_mana(&[(Blue, 1), (Colourless, 1)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let p = g.execution().copiable_program(object(&g, 1).id()).unwrap();
    assert!(p.has_type(spellwake_engine::program::CardType::Instant));
    assert_eq!(p.mana_value(), 2.into());
});

case!(tome, {
    let g = real_game(
        &[("Tome of Legends", OurHand), ("Grizzly Bears", OurField)],
        &[(ALICE, Colourless, 2)],
    );
    let g = resolve_top(&cast(&g, 1, &[(Colourless, 2)], None));
    let g = attack(g, &[2]);
    assert_eq!(
        g.execution()
            .counters_of_kind(object(&g, 1).id(), CounterKind::Page),
        1.into()
    );
    assert!(
        g.execution().window().entries().is_empty(),
        "ordinary attacker must not trigger Tome"
    );
});
case!(tezzeret, {
    let g = real_game(
        &[("Tezzeret, Cruel Captain", OurHand), ("Memnite", OurHand)],
        &[(ALICE, Colourless, 3)],
    );
    let g = resolve_top(&cast(&g, 1, &[(Colourless, 3)], None));
    let before = g
        .execution()
        .counters_of_kind(object(&g, 1).id(), CounterKind::Loyalty);
    let g = resolve_top(&resolve_top(&cast(&g, 2, &[], None)));
    assert_eq!(
        g.execution()
            .counters_of_kind(object(&g, 1).id(), CounterKind::Loyalty),
        before.plus(&1.into())
    );
});

case!(kambal, {
    let g = real_game(
        &[
            ("Kambal, Profiteering Mayor", TheirField),
            ("Ovika, Enigma Goliath", OurField),
            ("Sol Ring", OurHand),
        ],
        &[(ALICE, Colourless, 1)],
    );
    let g = resolve_top(&cast(&g, 3, &[(Colourless, 1)], None));
    check_tokens(&g, ALICE, 1, "Goblin");
    let g = resolve_top(&g);
    let copies = tokens(&g, BOB);
    assert_eq!(copies.len(), 1);
    assert_eq!(copies[0].tapped(), Some(true));
});
case!(black_market, {
    let g = real_game(
        &[
            ("Black Market", OurField),
            ("Llanowar Elves", OurField),
            ("Lightning Bolt", OurHand),
        ],
        &[(ALICE, Red, 1)],
    );
    let g = resolve_top(&cast(
        &g,
        3,
        &[(Red, 1)],
        Some(TargetRef::Object(object(&g, 2).id())),
    ));
    let g = resolve_top(&g);
    assert_eq!(
        g.execution()
            .counters_of_kind(object(&g, 1).id(), CounterKind::Charge),
        1.into()
    );
    let g = until(g, |s| {
        s.turn().unwrap().position().number == 3
            && s.turn().unwrap().position().step == Step::PrecombatMain
    });
    let g = resolve_top(&g);
    assert_eq!(g.execution().mana(ALICE, Black), 1.into());
});
case!(ekthi, {
    let g = real_game(
        &[
            ("Ekthi, Contaminator Priest", OurField),
            ("Bonesplitter", OurHand),
        ],
        &[(ALICE, Colourless, 1)],
    );
    let g = resolve_top(&resolve_top(&cast(&g, 2, &[(Colourless, 1)], None)));
    check_tokens(&g, ALICE, 1, "Germ");
    assert_eq!(
        g.execution().attached_to(object(&g, 2).id()),
        Some(TargetRef::Object(tokens(&g, ALICE)[0].id()))
    );
});
case!(ares, {
    let g = real_game(
        &[
            ("Ares, God of War", OurField),
            ("Grizzly Bears", OurField),
            ("Lightning Bolt", OurHand),
            ("Mountain", OurField),
        ],
        &[],
    );
    let g = attack(g, &[1, 2]);
    let g = tap(&g, 4, ManaAbilityRef::BasicLand(BasicLandType::Mountain));
    let g = bolt(&g, 3, 2);
    let g = resolve_top(&g);
    assert_eq!(object(&g, 2).zone(), ObjectZone::Hand(ALICE));
});
fn bolt(g: &GameState, spell: u64, target: u64) -> GameState {
    resolve_top(&cast(
        g,
        spell,
        &[(Red, 1)],
        Some(TargetRef::Object(object(g, target).id())),
    ))
}
case!(teysa, {
    let g = real_game(
        &[
            ("Teysa Karlov", OurField),
            ("Doomed Traveler", OurField),
            ("Lightning Bolt", OurHand),
        ],
        &[(ALICE, Red, 1)],
    );
    let mut g = bolt(&g, 3, 2);
    if let Some(RuleFrame::Triggers(order)) = g.pending_decision().map(|p| p.frame().clone()) {
        g = reply(&g, DecisionReply::OrderTriggers(order.instances().to_vec()));
    }
    assert_eq!(g.execution().window().entries().len(), 2);
    let g = resolve_top(&resolve_top(&g));
    check_tokens(&g, ALICE, 2, "Spirit");
});
case!(oloro, {
    let g = game_at(
        Step::PostcombatMain,
        &[("Oloro, Ageless Ascetic", OurField)],
        &[],
    );
    let g = until(g, |s| {
        s.turn().unwrap().position().number == 3 && !s.execution().window().entries().is_empty()
    });
    let g = resolve_top(&g);
    assert_eq!(life(&g, ALICE), 22.into());
});
case!(nissa, {
    let g = real_game(
        &[
            ("Nissa, Leyline Tamer", OurField),
            ("Forest", OurHand),
            ("Grizzly Bears", OurLibrary),
            ("Wastes", OurLibrary),
        ],
        &[],
    );
    let g = resolve_top(&play_land(&g, 2));
    assert_eq!(
        object(&g, 4).zone(),
        ObjectZone::Hand(ALICE),
        "draw the top land"
    );
    assert_eq!(hand_count(&g, ALICE), 1);
    assert_eq!(object(&g, 3).zone(), ObjectZone::Battlefield);
});
case!(uchuulon, {
    let g = real_game(&[("Uchuulon", OurField), ("Uchuulon", OurField)], &[]);
    assert_eq!(
        board_view(&g, 1).power_toughness.unwrap().derived.power,
        2.into()
    );
});
case!(grist, {
    let g = real_game(&[("Grist, the Hunger Tide", OurHand)], &[]);
    assert!(
        board_view(&g, 1).is_creature(),
        "Grist is a creature card in hand"
    );
});
case!(jolly_balloon, {
    let g = real_game(
        &[
            ("The Jolly Balloon Man", OurField),
            ("Grizzly Bears", OurField),
        ],
        &[(ALICE, Colourless, 1)],
    );
    let g = advance(
        &g,
        ALICE,
        GameCommand::ActivateAbility {
            source: object(&g, 1).id(),
            ability: first_activated_id(&g, 1),
            target: TargetRef::Object(object(&g, 2).id()),
            payment: pay_mana(&[(Colourless, 1)]),
        },
    )
    .into_state();
    let g = resolve_top(&g);
    check_tokens(&g, ALICE, 1, "Balloon");
    let pt = g
        .execution()
        .current_characteristics(tokens(&g, ALICE)[0].id())
        .unwrap()
        .unwrap()
        .power_toughness
        .unwrap()
        .derived;
    assert_eq!((pt.power, pt.toughness), (1.into(), 1.into()));
});
case!(voja, {
    let g = real_game(
        &[
            ("Voja, Jaws of the Conclave", OurField),
            ("Llanowar Elves", OurField),
        ],
        &[],
    );
    let g = attack(g, &[1]);
    let before = hand_count(&g, ALICE);
    let g = resolve_top(&g);
    for id in [1, 2] {
        assert_eq!(board_view(&g, id).plus_one_counters, 1.into());
    }
    assert_eq!(hand_count(&g, ALICE), before + 1);
});
case!(aggravated_assault, {
    let g = real_game(
        &[
            ("Aggravated Assault", OurField),
            ("Grizzly Bears", OurField),
            ("Mountain", OurField),
            ("Mountain", OurField),
            ("Sol Ring", OurField),
            ("Sol Ring", OurField),
        ],
        &[],
    );
    let g = attack(g, &[2]);
    let mut g = until(g, |s| {
        s.turn().unwrap().position().step == Step::PostcombatMain
    });
    assert_eq!(object(&g, 2).tapped(), Some(true));
    for id in [3, 4] {
        g = tap(&g, id, ManaAbilityRef::BasicLand(BasicLandType::Mountain));
    }
    for id in [5, 6] {
        g = tap(&g, id, mana_ability(&g, id));
    }
    let g = advance(
        &g,
        ALICE,
        GameCommand::ActivateUntargetedAbility {
            source: object(&g, 1).id(),
            ability: first_activated_id(&g, 1),
            payment: pay_mana(&[(Red, 2), (Colourless, 3)]),
        },
    )
    .into_state();
    let g = resolve_top(&g);
    assert_eq!(object(&g, 2).tapped(), Some(false));
    let g = until(g, |s| {
        s.turn().unwrap().position().step != Step::PostcombatMain
    });
    assert_eq!(g.turn().unwrap().position().step, Step::BeginningCombat);
});

use spellwake_engine::characteristics::KeywordAbility;
use spellwake_engine::mana::CastMode;

fn opponent_spell(
    g: &GameState,
    n: u64,
    target: Option<TargetRef>,
    cost: &[(ManaType, i64)],
) -> GameInput {
    GameInput {
        basis: g.basis().clone(),
        actor: BOB,
        command: GameCommand::CastWithResources {
            spell: object(g, n).id(),
            target,
            payment: CastingPayment {
                mana: pay_mana(cost),
                ..Default::default()
            },
        },
    }
}

// Two unblocked Bears would deal four damage. The defending seat pays after attackers are declared.
fn fog(name: &str, lands: &[(&str, BasicLandType, ManaType)]) -> GameState {
    let mut cards = vec![
        ("Grizzly Bears", OurField),
        ("Grizzly Bears", OurField),
        (name, TheirHand),
    ];
    cards.extend(lands.iter().map(|(name, _, _)| (*name, TheirField)));
    let mut g = pass(&attack(real_game(&cards, &[]), &[1, 2]));
    for (i, (_, kind, _)) in lands.iter().enumerate() {
        g = advance(
            &g,
            BOB,
            GameCommand::ActivateMana {
                source: object(&g, 4 + i as u64).id(),
                ability: ManaAbilityRef::BasicLand(*kind),
            },
        )
        .into_state();
    }
    let mut spend = BTreeMap::new();
    for (_, _, color) in lands {
        *spend.entry(*color).or_insert(0) += 1;
    }
    let input = opponent_spell(&g, 3, None, &spend.into_iter().collect::<Vec<_>>());
    let g = order_tokens(resolve_top(
        &g.advance(input)
            .expect("defender can cast the fog")
            .into_state(),
    ));
    let g = until(g, |s| s.turn().unwrap().position().step == Step::EndCombat);
    assert_eq!(life(&g, BOB), 20.into());
    g
}
case!(arachnogenesis, {
    let g = fog(
        "Arachnogenesis",
        &[("Forest", BasicLandType::Forest, Green); 3],
    );
    check_tokens(&g, BOB, 2, "Spider");
});
case!(inkshield, {
    let g = fog(
        "Inkshield",
        &[
            ("Plains", BasicLandType::Plains, White),
            ("Swamp", BasicLandType::Swamp, Black),
            ("Swamp", BasicLandType::Swamp, Black),
            ("Swamp", BasicLandType::Swamp, Black),
            ("Swamp", BasicLandType::Swamp, Black),
        ],
    );
    check_tokens(&g, BOB, 4, "Inkling");
});
case!(chatterfang, {
    let g = real_game(
        &[
            ("Chatterfang, Squirrel General", OurField),
            ("Emmara, Soul of the Accord", OurField),
        ],
        &[],
    );
    let g = order_tokens(resolve_top(&attack(g, &[2])));
    assert_eq!(tokens(&g, ALICE).len(), 2);
    for name in ["Squirrel", "Soldier"] {
        let subtype = vocabulary_input().resolve_label(name).unwrap();
        assert_eq!(
            tokens(&g, ALICE)
                .iter()
                .filter(|o| g
                    .execution()
                    .current_characteristics(o.id())
                    .unwrap()
                    .unwrap()
                    .current_creature_subtypes
                    .contains(&subtype))
                .count(),
            1
        );
    }
});
case!(clara, {
    use spellwake_engine::characteristics::Color;
    for color in [Color::Blue, Color::Red] {
        let mut clara = program("Clara Oswald");
        *clara
            .commander_color_choice_mut()
            .expect("compiled pregame choice") = Some(color);
        let mut g = start_game(
            vocabulary_input(),
            vec![SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Command,
                program: clara,
            }],
            &[],
        );
        g.designate_commanders([CardId(1)].into());
        assert_eq!(
            board_view(&g, 1).current_colors,
            [color].into_iter().collect()
        );
    }
});
case!(flame, {
    let g = real_game(
        &[
            ("Flame of Anor", OurHand),
            ("Nightscape Familiar", OurField),
            ("Sol Ring", TheirField),
        ],
        &[(ALICE, Blue, 1), (ALICE, Red, 1)],
    );
    let g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g, 1).id(),
            target: None,
            payment: CastingPayment {
                mana: pay_mana(&[(Blue, 1), (Red, 1)]),
                modes: vec![CastMode {
                    mode: 1,
                    target: Some(TargetRef::Object(object(&g, 3).id())),
                    targets: vec![],
                }],
                ..Default::default()
            },
        },
    )
    .into_state();
    let g = resolve_top(&g);
    assert_eq!(object(&g, 3).zone(), ObjectZone::Graveyard(BOB));
    assert_eq!(hand_count(&g, ALICE), 0);
});
case!(homer, {
    let g = real_game(&[("Homer, the Hermit", OurField), ("Forest", OurHand)], &[]);
    let g = play_land(&g, 2);
    let g = reply(
        &g,
        DecisionReply::TriggerPermanentTargets(vec![TargetRef::Player(BOB)]),
    );
    let g = resolve_top(&g);
    assert_eq!(
        g.execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Graveyard(BOB))
            .count(),
        2
    );
});
case!(inspirit, {
    let g = real_game(
        &[
            ("Inspirit, Flagship Vessel", OurField),
            ("Grizzly Bears", OurField),
        ],
        &[],
    );
    let g = advance(
        &g,
        ALICE,
        GameCommand::ActivateWithCreatures {
            source: object(&g, 1).id(),
            ability: first_activated_id(&g, 1),
            creatures: vec![object(&g, 2).id()],
        },
    )
    .into_state();
    let g = resolve_top(&g);
    assert_eq!(
        g.execution()
            .counters_of_kind(object(&g, 1).id(), CounterKind::Charge),
        2.into()
    );
    assert!(!board_view(&g, 1).is_creature());
});
case!(kopala, {
    let g = real_game(
        &[
            ("Kopala, Warden of Waves", OurField),
            ("Merfolk of the Pearl Trident", OurField),
            ("Lightning Bolt", TheirHand),
        ],
        &[(BOB, Red, 1), (BOB, Colourless, 2)],
    );
    let g = pass(&g);
    let target = Some(TargetRef::Object(object(&g, 2).id()));
    assert!(
        g.advance(opponent_spell(&g, 3, target, &[(Red, 1)]))
            .is_err()
    );
    let g = g
        .advance(opponent_spell(&g, 3, target, &[(Red, 1), (Colourless, 2)]))
        .expect("taxed target remains legal")
        .into_state();
    let g = resolve_top(&g);
    assert_eq!(object(&g, 2).zone(), ObjectZone::Graveyard(ALICE));
});
case!(diamond, {
    let g = real_game(
        &[("Lion's Eye Diamond", OurField), ("Grizzly Bears", OurHand)],
        &[],
    );
    let g = tap(&g, 1, mana_ability(&g, 1));
    let g = reply(&g, DecisionReply::ManaColor(Blue));
    assert_eq!(g.execution().mana(ALICE, Blue), 3.into());
    for id in [1, 2] {
        assert_eq!(object(&g, id).zone(), ObjectZone::Graveyard(ALICE));
    }
});
case!(monument, {
    let g = real_game(
        &[
            ("Monument to Endurance", OurField),
            ("Rummaging Goblin", OurField),
            ("Grizzly Bears", OurHand),
        ],
        &[],
    );
    let g = next_own_main(g);
    let g = advance(
        &g,
        ALICE,
        GameCommand::ActivateWithCostObjects {
            source: object(&g, 2).id(),
            ability: first_activated_id(&g, 2),
            granting_effect: None,
            target: None,
            objects: vec![object(&g, 3).id()],
            payment: None,
        },
    )
    .into_state();
    let g = reply(
        &g,
        DecisionReply::TriggerModes(vec![CastMode {
            mode: 2,
            target: None,
            targets: vec![],
        }]),
    );
    let g = resolve_top(&g);
    assert_eq!(life(&g, BOB), 17.into());
    assert_eq!(life(&g, ALICE), 20.into());
});
case!(omnath_all, {
    let g = real_game(
        &[("Omnath, Locus of All", OurField)],
        &[(ALICE, Green, 2), (ALICE, Red, 1)],
    );
    let g = until(g, |s| {
        s.turn().unwrap().position().step == Step::BeginningCombat
    });
    assert_eq!(g.execution().mana(ALICE, Black), 3.into());
    assert_eq!(g.execution().mana(ALICE, Green), 0.into());
    assert_eq!(g.execution().mana(ALICE, Red), 0.into());
});
case!(q, {
    let g = game_with_padding(
        Step::PrecombatMain,
        &[("Q, Stacking the Deck", OurHand)],
        &[(ALICE, Red, 2), (ALICE, Colourless, 2)],
        1,
    );
    let g = resolve_top(&resolve_top(&cast(
        &g,
        1,
        &[(Red, 2), (Colourless, 2)],
        None,
    )));
    assert_eq!(
        g.execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Exile)
            .count(),
        1
    );
});
fn equip(g: &GameState) -> GameState {
    resolve_top(
        &advance(
            g,
            ALICE,
            GameCommand::ActivateAbility {
                source: object(g, 1).id(),
                ability: first_activated_id(g, 1),
                target: TargetRef::Object(object(g, 2).id()),
                payment: pay_mana(&[(Colourless, 2)]),
            },
        )
        .into_state(),
    )
}
case!(sword, {
    let g = real_game(
        &[
            ("Sword of Fire and Ice", OurField),
            ("Grizzly Bears", OurField),
        ],
        &[(ALICE, Colourless, 2)],
    );
    let g = attack(equip(&g), &[2]);
    let before = hand_count(&g, ALICE);
    let g = until(g, |s| {
        matches!(
            s.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::TriggerTarget(_))
        )
    });
    let g = reply(&g, DecisionReply::TriggerTarget(TargetRef::Player(BOB)));
    let g = resolve_top(&g);
    assert_eq!(life(&g, BOB), 14.into());
    assert_eq!(hand_count(&g, ALICE), before + 1);
});
case!(temple, {
    let g = real_game(&[("Temple of the Dragon Queen", OurHand)], &[]);
    let g = advance(
        &g,
        ALICE,
        GameCommand::PlayLandWithEntryColor {
            land: object(&g, 1).id(),
            color: Blue,
        },
    )
    .into_state();
    assert_eq!(object(&g, 1).tapped(), Some(true));
    let g = until(g, |s| {
        s.turn().unwrap().position().number == 3
            && s.turn().unwrap().position().step == Step::PrecombatMain
    });
    let g = tap(&g, 1, mana_ability(&g, 1));
    assert_eq!(g.execution().mana(ALICE, Blue), 1.into());
});
case!(tidus, {
    let g = real_game(
        &[
            ("Tidus, Yuna's Guardian", OurField),
            ("Walking Ballista", OurHand),
        ],
        &[(ALICE, Colourless, 4)],
    );
    let g = advance(
        &g,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(&g, 2).id(),
            target: None,
            payment: CastingPayment {
                chosen_x: Some(2.into()),
                mana: pay_mana(&[(Colourless, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let g = until(resolve_top(&g), |s| {
        s.turn().unwrap().position().step == Step::BeginningCombat
    });
    let targets = vec![
        TargetRef::Object(object(&g, 2).id()),
        TargetRef::Object(object(&g, 1).id()),
    ];
    let frame = g
        .pending_decision()
        .expect("Tidus requires two distinct targets")
        .frame();
    let choice = match frame {
        RuleFrame::TriggerTarget(f) if f.target_slots().is_some() => {
            DecisionReply::TriggerSlotTargets {
                slot_targets: targets.into_iter().map(|t| vec![t]).collect(),
                target_division: vec![],
            }
        }
        RuleFrame::TriggerTarget(f)
            if f.permanent_target_bounds().is_some() || f.ordered_any_target_bounds().is_some() =>
        {
            DecisionReply::TriggerPermanentTargets(targets)
        }
        _ => panic!("expected two-target choice: {frame:?}"),
    };
    let g = reply(&g, choice);
    let mut g = resolve_top(&g);
    if g.pending_decision().is_some() {
        g = reply(
            &g,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
        );
    }
    for id in [1, 2] {
        assert_eq!(board_view(&g, id).plus_one_counters, 1.into());
    }
});
case!(cloak, {
    let g = real_game(
        &[
            ("Whispersilk Cloak", OurField),
            ("Grizzly Bears", OurField),
            ("Lightning Bolt", OurHand),
        ],
        &[(ALICE, Colourless, 2), (ALICE, Red, 1)],
    );
    let g = equip(&g);
    assert!(board_view(&g, 2).keywords.contains(&KeywordAbility::Shroud));
    assert!(
        g.advance(GameInput {
            basis: g.basis().clone(),
            actor: ALICE,
            command: GameCommand::CastWithResources {
                spell: object(&g, 3).id(),
                target: Some(TargetRef::Object(object(&g, 2).id())),
                payment: CastingPayment {
                    mana: pay_mana(&[(Red, 1)]),
                    ..Default::default()
                }
            }
        })
        .is_err()
    );
    let g = resolve_top(&cast(&g, 3, &[(Red, 1)], Some(TargetRef::Player(BOB))));
    assert_eq!(life(&g, BOB), 17.into());
});
case!(xenagos, {
    let g = real_game(
        &[
            ("Xenagos, God of Revels", OurField),
            ("Grizzly Bears", OurField),
        ],
        &[],
    );
    let g = until(g, |s| {
        s.turn().unwrap().position().step == Step::BeginningCombat
    });
    let g = if g.pending_decision().is_some() {
        reply(
            &g,
            DecisionReply::TriggerTarget(TargetRef::Object(object(&g, 2).id())),
        )
    } else {
        g
    };
    let g = resolve_top(&g);
    let view = board_view(&g, 2);
    assert!(view.keywords.contains(&KeywordAbility::Haste));
    let pt = view.power_toughness.unwrap().derived;
    assert_eq!((pt.power, pt.toughness), (4.into(), 4.into()));
});

case!(uchuulon_copy, {
    let g = game_at(
        Step::PostcombatMain,
        &[("Uchuulon", OurField), ("Grizzly Bears", TheirGraveyard)],
        &[],
    );
    let g = until(g, |s| s.turn().unwrap().position().step == Step::End);
    let target = TargetRef::Object(object(&g, 2).id());
    let frame = g
        .pending_decision()
        .expect("end step offers a graveyard target")
        .frame();
    let choice = match frame {
        RuleFrame::TriggerTarget(f)
            if f.permanent_target_bounds().is_some() || f.ordered_any_target_bounds().is_some() =>
        {
            DecisionReply::TriggerPermanentTargets(vec![target])
        }
        RuleFrame::TriggerTarget(_) => DecisionReply::TriggerTarget(target),
        _ => panic!("expected graveyard target selection, got {frame:?}"),
    };
    let g = resolve_top(&reply(&g, choice));
    assert_eq!(object(&g, 2).zone(), ObjectZone::Exile);
    check_tokens(&g, ALICE, 1, "Crab");
    assert_eq!(
        board_view(&g, 1).power_toughness.unwrap().derived.power,
        2.into()
    );
});
case!(skullclamp_survivor, {
    let g = real_game(
        &[("Skullclamp", OurField), ("Grizzly Bears", OurField)],
        &[(ALICE, Colourless, 1)],
    );
    let g = resolve_top(
        &advance(
            &g,
            ALICE,
            GameCommand::ActivateAbility {
                source: object(&g, 1).id(),
                ability: first_activated_id(&g, 1),
                target: TargetRef::Object(object(&g, 2).id()),
                payment: pay_mana(&[(Colourless, 1)]),
            },
        )
        .into_state(),
    );
    assert_eq!(object(&g, 2).zone(), ObjectZone::Battlefield);
    let pt = board_view(&g, 2).power_toughness.unwrap().derived;
    assert_eq!((pt.power, pt.toughness), (3.into(), 1.into()));
    assert_eq!(hand_count(&g, ALICE), 0);
    assert!(g.execution().window().entries().is_empty());
});
include!("oracle_scenarios.rs");
