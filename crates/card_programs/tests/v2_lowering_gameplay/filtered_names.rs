//! Name-dependent effects resolve against the public card catalogue, even outside both decks.
use super::*;
use spellwake_engine::toolbox::{ResolvedPromptDomain, choice::CardNameVocabulary};

#[test]
fn attached_copy_filters_identical_cost_and_reverts_on_reequip() {
    let vocab = test_vocab();
    let item = compile_card(
        &vocab,
        "Killer Cosplay",
        "Artifact \u{2014} Equipment",
        Some("{G}"),
        None,
        "Whenever this Equipment becomes attached to a creature, choose a creature card name with an identical mana cost. That creature becomes a copy of the card with the chosen name until this Equipment becomes unattached from it.\nEquip {3}",
    );
    let creature = |name, cost, size| {
        compile_card(
            &vocab,
            name,
            "Creature \u{2014} Bear",
            Some(cost),
            Some((size, size)),
            "",
        )
    };
    let host = creature("Host", "{1}{G}", "2");
    let donor = creature("Outsider", "{1}{G}", "5");
    let other = creature("Wrong Color", "{1}{R}", "3");
    let seed = |id, program| SeedCard {
        card: CardId(id),
        owner: ALICE,
        destination: ObjectDestination::Battlefield { controller: ALICE },
        program,
    };
    let mut game = start_game(
        vocab.clone(),
        vec![seed(1, item), seed(2, host.clone()), seed(3, other.clone())],
        &[(ALICE, ManaType::Colourless, 6)],
    );
    game.set_card_name_vocabulary(Arc::new(CardNameVocabulary::from_faces([
        ("Host", "Creature"),
        ("Outsider", "Creature"),
        ("Wrong Color", "Creature"),
    ])));
    let mut public = BTreeMap::new();
    for program in [host, donor, other] {
        Program::register_shared_card_names(&Arc::new(program), &mut public);
    }
    game.set_conjure_catalog(Arc::new(public));
    // Even a private overlay with the same name must not change the offered costs.
    game.register_conjure_program(creature("Outsider", "{1}{R}", "7"))
        .unwrap();
    game.register_conjure_program(creature("Wrong Color", "{1}{G}", "7"))
        .unwrap();
    let equip = |game: &GameState, card| {
        let activated = advance(
            game,
            ALICE,
            GameCommand::ActivateAbility {
                source: object(game, 1).id(),
                ability: first_activated_id(game, 1),
                target: TargetRef::Object(object(game, card).id()),
                payment: pay_mana(&[(ManaType::Colourless, 3)]),
            },
        );
        resolve_top(activated.state())
    };
    let attached = equip(&game, 2);
    let pending = resolve_top(&attached);
    let decision = pending.pending_decision().expect("name the copy");
    let RuleFrame::PromptChoice(frame) = decision.frame() else {
        panic!("expected name prompt")
    };
    let ResolvedPromptDomain::CardName {
        vocabulary: Some(names),
        ..
    } = &frame.domain
    else {
        panic!("expected public domain")
    };
    assert_eq!(
        names
            .prompt_names(false)
            .iter()
            .map(|n| n.as_str())
            .collect::<Vec<_>>(),
        ["Host", "Outsider"]
    );
    let answer = |name: &str| DecisionReply::PromptChoice(PromptChoiceReply::CardName(name.into()));
    let rejected = pending.advance(GameInput {
        basis: pending.basis().clone(),
        actor: ALICE,
        command: GameCommand::Reply {
            decision: decision.id(),
            choice: answer("Wrong Color"),
        },
    });
    assert!(rejected.is_err());
    let copied = reply(&pending, answer("Outsider"));
    let verify = |game: &GameState, name: &str, power: i64| {
        let view = game
            .execution()
            .current_characteristics(object(game, 2).id())
            .unwrap()
            .unwrap();
        assert!(
            view.current_names.iter().any(|n| n.as_str() == name),
            "{:?}",
            view.current_names
        );
        assert_eq!(view.power_toughness.unwrap().derived.power, power.into());
    };
    verify(&copied, "Outsider", 5);
    let moved = equip(&copied, 3);
    verify(&moved, "Host", 2);
    // A later resolution with no eligible name must not reuse the earlier choice.
    let mut empty = moved.clone();
    empty.set_card_name_vocabulary(Arc::new(CardNameVocabulary::from_faces([(
        "Outsider", "Creature",
    )])));
    let skipped = resolve_top(&empty);
    assert!(skipped.pending_decision().is_none());
    let unchanged = skipped
        .execution()
        .current_characteristics(object(&skipped, 3).id())
        .unwrap()
        .unwrap();
    assert!(
        unchanged
            .current_names
            .iter()
            .any(|n| n.as_str() == "Wrong Color")
    );
    let next = resolve_top(&moved);
    let result = reply(&next, answer("Wrong Color"));
    verify(&result, "Host", 2);
}

#[test]
fn visit_copies_public_legend_of_exiled_value_then_exiles_token() {
    let vocab = test_vocab();
    let gallery = compile_card(
        &vocab,
        "Gallery of Legends",
        "Artifact \u{2014} Attraction",
        None,
        None,
        "Visit \u{2014} Exile cards from the top of your library until you exile a nonland card, then choose a legendary creature card name with the same mana value as that card. Create a token that's a copy of the card with the chosen name. That token gains haste. Exile it at the beginning of the next end step.",
    );
    let visit = compile_card(
        &vocab,
        "Visit",
        "Sorcery",
        Some("{R}"),
        None,
        "Roll to visit your Attractions.",
    );
    let land = compile_card(
        &vocab,
        "Forest",
        "Basic Land \u{2014} Forest",
        None,
        None,
        "",
    );
    let find = compile_card(&vocab, "Found", "Artifact", Some("{2}"), None, "");
    let donor = compile_card(
        &vocab,
        "Outsider",
        "Legendary Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("5", "5")),
        "",
    );
    // Only the reverse side qualifies. Its printed front is a more expensive legend.
    let mut front = compile_card(
        &vocab,
        "Too Expensive",
        "Legendary Creature \u{2014} Bear",
        Some("{2}{G}"),
        Some(("1", "1")),
        "",
    );
    front.modal_back = Some(Box::new(donor));
    let seed = |id, destination, program| SeedCard {
        card: CardId(id),
        owner: ALICE,
        destination,
        program,
    };
    let mut game = start_game(
        vocab,
        vec![
            seed(
                1,
                ObjectDestination::Battlefield { controller: ALICE },
                gallery,
            ),
            seed(2, ObjectDestination::Hand, visit),
            seed(3, ObjectDestination::LibraryBottom, land),
            seed(4, ObjectDestination::LibraryBottom, find),
        ],
        &[(ALICE, ManaType::Red, 1)],
    )
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![2]));
    let mut public = BTreeMap::new();
    Program::register_shared_card_names(&Arc::new(front), &mut public);
    game.set_conjure_catalog(Arc::new(public));
    game.set_card_name_vocabulary(Arc::new(CardNameVocabulary::from_priced_faces([
        ("Outsider", "Legendary Creature", 2),
        ("Too Expensive", "Legendary Creature", 3),
        ("Ordinary", "Creature", 2),
        ("Relic", "Legendary Artifact", 2),
    ])));
    let cast = advance(
        &game,
        ALICE,
        GameCommand::CastUntargeted {
            spell: object(&game, 2).id(),
            payment: pay_mana(&[(ManaType::Red, 1)]),
        },
    );
    let visit = resolve_top(cast.state());
    let pending = resolve_top(&visit);
    assert_eq!(object(&pending, 3).zone(), ObjectZone::Exile);
    assert_eq!(object(&pending, 4).zone(), ObjectZone::Exile);
    let decision = pending.pending_decision().expect("name the legend");
    let RuleFrame::PromptChoice(frame) = decision.frame() else {
        panic!("expected name prompt")
    };
    let ResolvedPromptDomain::CardName {
        vocabulary: Some(names),
        ..
    } = &frame.domain
    else {
        panic!("expected public domain")
    };
    assert_eq!(
        names
            .prompt_names(false)
            .iter()
            .map(|n| n.as_str())
            .collect::<Vec<_>>(),
        ["Outsider"]
    );
    let game = reply(
        &pending,
        DecisionReply::PromptChoice(PromptChoiceReply::CardName("Outsider".into())),
    );
    let tokens = game
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
        .map(|o| o.id())
        .collect::<Vec<_>>();
    assert_eq!(tokens.len(), 1);
    let view = game
        .execution()
        .current_characteristics(tokens[0])
        .unwrap()
        .unwrap();
    assert!(view.current_names.iter().any(|n| n.as_str() == "Outsider"));
    let haste = spellwake_engine::characteristics::KeywordAbility::Haste;
    assert!(view.has_keyword(haste));
    assert!(
        !game
            .execution()
            .copiable_program(tokens[0])
            .unwrap()
            .printed_keywords
            .contains(&haste)
    );
    assert_eq!(view.power_toughness.unwrap().derived.power, 5.into());
    // The new hasty creature makes declaring attackers an actual decision.
    let game = wave_a21_advance_to_step(game, ALICE, Step::End);
    assert_eq!(game.turn().unwrap().position().step, Step::End);
    assert_eq!(game.execution().window().entries().len(), 1);
    let after = resolve_top(&game);
    assert!(
        !after
            .execution()
            .window()
            .cards()
            .iter()
            .any(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
    );
    assert_eq!(object(&after, 1).zone(), ObjectZone::Battlefield);
    assert_eq!(object(&after, 3).zone(), ObjectZone::Exile);
    assert_eq!(object(&after, 4).zone(), ObjectZone::Exile);
}
