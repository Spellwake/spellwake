use super::*;
use spellwake_engine::effects::{CounterKind, ZoneReplacementReply};

#[test]
fn devour_triggers_count_sacrifices_independently_of_counter_quantity() {
    let vocab = test_vocab();
    let food = compile_card(
        &vocab,
        "Cub",
        "Creature — Bear",
        Some("{1}"),
        Some(("1", "1")),
        "",
    );
    for (name, kinds, price, stats, text, cost, multiplier, draw, discard, gain) in [
        (
            "Skullmulcher",
            "Creature — Elemental",
            "{4}{G}",
            ("3", "3"),
            "Devour 1\nWhen this creature enters, draw a card for each creature it devoured.",
            vec![(ManaType::Green, 5)],
            1,
            1,
            0,
            0,
        ),
        (
            "Tar Fiend",
            "Creature — Elemental",
            "{5}{B}",
            ("4", "4"),
            "Devour 2\nWhen this creature enters, target player discards a card for each creature it devoured.",
            vec![(ManaType::Black, 6)],
            2,
            0,
            1,
            0,
        ),
        (
            "Marrow Chomper",
            "Creature — Zombie Lizard",
            "{3}{B}{G}",
            ("3", "3"),
            "Devour 2\nWhen this creature enters, you gain 2 life for each creature it devoured.",
            vec![(ManaType::Black, 4), (ManaType::Green, 1)],
            2,
            0,
            0,
            2,
        ),
    ] {
        let program = compile_card(&vocab, name, kinds, Some(price), Some(stats), text);
        for token in [false, true] {
            for sacrifice in [false, true] {
                let mut game =
                    begin_paid_devour_entry(&vocab, &program, token, vec![food.clone()], &cost, 2);
                let chosen = sacrifice.then(|| object(&game, 2).id());
                game = reply(
                    &game,
                    DecisionReply::ZoneReplacement(ZoneReplacementReply::Devour(chosen)),
                );
                let entrant = if token {
                    game.execution()
                        .window()
                        .cards()
                        .iter()
                        .find(|card| card.is_token() && card.zone() == ObjectZone::Battlefield)
                        .unwrap()
                } else {
                    object(&game, 1)
                };
                assert_eq!(entrant.zone(), ObjectZone::Battlefield);
                assert_eq!(
                    object(&game, 2).zone() == ObjectZone::Graveyard(ALICE),
                    sacrifice
                );
                assert_eq!(
                    game.execution()
                        .counters_of_kind(entrant.id(), CounterKind::PlusOne),
                    i64::from(multiplier * i32::from(sacrifice)).into()
                );
                if discard != 0 {
                    game = reply(&game, DecisionReply::TriggerTarget(TargetRef::Player(BOB)));
                }
                assert_eq!(game.execution().window().entries().len(), 1);
                game = resolve_top(&game);
                if discard != 0 && sacrifice {
                    assert_eq!(
                        game.pending_decision()
                            .expect("choose one of two cards")
                            .chooser(),
                        BOB
                    );
                    let card = object(&game, 20).id();
                    game = reply(
                        &game,
                        DecisionReply::PromptChoice(
                            spellwake_engine::toolbox::PromptChoiceReply::Objects(vec![card]),
                        ),
                    );
                    assert_eq!(object(&game, 20).zone(), ObjectZone::Graveyard(BOB));
                }
                assert!(
                    game.pending_decision().is_none(),
                    "{name} token={token} sacrifice={sacrifice} {:?}",
                    game.pending_decision().map(|d| d.frame())
                );
                assert_eq!(
                    hand_count(&game, ALICE),
                    draw * usize::from(sacrifice),
                    "{name}, token={token}"
                );
                assert_eq!(
                    hand_count(&game, BOB),
                    2 - discard * usize::from(sacrifice),
                    "{name}, token={token}"
                );
                assert_eq!(
                    life(&game, ALICE),
                    (20i64 + gain * i64::from(sacrifice)).into(),
                    "{name}, token={token}"
                );
            }
        }
    }
}
