//! Counts can come from the triggering event or a preceding operation in the same branch.
use super::*;

fn seed(id: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(id),
        owner,
        destination,
        program,
    }
}

fn permanent(id: u64, program: Program) -> SeedCard {
    seed(
        id,
        ALICE,
        ObjectDestination::Battlefield { controller: ALICE },
        program,
    )
}

#[test]
fn die_trigger_uses_the_qualifying_result() {
    let vocab = test_vocab();
    let acrobats = compile_card(
        &vocab,
        "Atomwheel Acrobats",
        "Creature — Elf Performer",
        Some("{3}{G}"),
        Some(("3", "2")),
        "Whenever you roll a 1 or 2, put that many +1/+1 counters on this creature.\n{2}{G}: Roll a six-sided die.",
    );
    for (word, expected) in [(0, 1), (1, 2), (2, 0), (5, 0)] {
        let mut g = start_game_with_entropy(
            vocab.clone(),
            vec![permanent(1, acrobats.clone())],
            &[(ALICE, ManaType::Green, 3)],
            vec![word; 8],
        );
        let id = object(&g, 1).id();
        g = advance(
            &g,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: id,
                ability: first_activated_id(&g, 1),
                payment: pay_mana(&[(ManaType::Green, 3)]),
            },
        )
        .into_state();
        assert_eq!(g.execution().mana(ALICE, ManaType::Green), 0.into());
        g = resolve_top(&g);
        assert_eq!(
            g.execution().window().entries().len(),
            usize::from(expected != 0),
            "die result {}",
            word + 1
        );
        if expected != 0 {
            g = resolve_top(&g);
        }
        let view = g.execution().current_characteristics(id).unwrap().unwrap();
        assert_eq!(
            view.plus_one_counters,
            expected.into(),
            "die result {}",
            word + 1
        );
    }
}

#[test]
fn repeated_discovery_preserves_value_and_triggers_once() {
    let vocab = test_vocab();
    let curator = compile_card(
        &vocab,
        "Curator of Sun's Creation",
        "Creature — Human Artificer",
        Some("{3}{R}"),
        Some(("3", "3")),
        "Whenever you discover, discover again for the same value. This ability triggers only once each turn.",
    );
    let spell = compile_card(
        &vocab,
        "Expedition",
        "Sorcery",
        Some("{R}"),
        None,
        "Discover 2.",
    );
    let mut cards = vec![
        permanent(1, curator),
        seed(2, ALICE, ObjectDestination::Hand, spell.clone()),
        seed(3, ALICE, ObjectDestination::Hand, spell),
    ];
    for (i, cost) in ["{1}", "{3}", "{2}", "{1}"].into_iter().enumerate() {
        cards.push(seed(
            10 + i as u64,
            ALICE,
            ObjectDestination::LibraryBottom,
            compile_card(&vocab, "Prize", "Artifact", Some(cost), None, ""),
        ));
    }
    let mut g = start_game_with_entropy(vocab, cards, &[(ALICE, ManaType::Red, 2)], vec![0; 10]);
    for spell in [2, 3] {
        g = advance(
            &g,
            ALICE,
            GameCommand::CastWithResources {
                spell: object(&g, spell).id(),
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&[(ManaType::Red, 1)]),
                    ..Default::default()
                },
            },
        )
        .into_state();
        g = resolve_top(&g);
        g = reply(&g, DecisionReply::OptionIndex(1));
        if spell == 2 {
            assert_eq!(object(&g, 10).zone(), ObjectZone::Hand(ALICE));
            assert_eq!(g.execution().window().entries().len(), 1);
            g = resolve_top(&g);
            g = reply(&g, DecisionReply::OptionIndex(1));
            assert_eq!(object(&g, 12).zone(), ObjectZone::Hand(ALICE));
            assert_eq!(object(&g, 11).zone(), ObjectZone::Library(ALICE));
        }
        assert!(g.execution().window().entries().is_empty());
    }
    assert_eq!(object(&g, 13).zone(), ObjectZone::Hand(ALICE));
    assert_eq!(hand_count(&g, ALICE), 3);
}

#[test]
fn grouped_scry_counts_only_cards_sent_to_the_bottom() {
    let vocab = test_vocab();
    let anchor = compile_card(
        &vocab,
        "The Temporal Anchor",
        "Legendary Artifact",
        Some("{3}{U}{U}{U}"),
        None,
        "At the beginning of your upkeep, scry 2.\nWhenever you choose to put one or more cards on the bottom of your library while scrying, exile that many cards from the bottom of your library.\nDuring your turn, you may play cards exiled with The Temporal Anchor.",
    );
    for count in 0..=2 {
        let mut g = start_game_at(
            vocab.clone(),
            vec![permanent(1, anchor.clone())],
            &[],
            6,
            Step::PrecombatMain,
        );
        g = wave_a21_advance_to_step(g, ALICE, Step::Upkeep);
        let before = g.execution().window().cards().library(ALICE).to_vec();
        assert_eq!(before.len(), 6);
        g = resolve_top(&g);
        assert!(matches!(
            g.pending_decision().unwrap().frame(),
            RuleFrame::LibraryTop(_)
        ));
        let top_first = before[count..2].to_vec();
        let bottom_top_first = before[..count].iter().rev().copied().collect();
        g = reply(
            &g,
            DecisionReply::LibraryTop(LibraryTopReply::Scry {
                top_first,
                bottom_top_first,
            }),
        );
        let expected: Vec<_> = before[count..]
            .iter()
            .chain(before[..count].iter().rev())
            .copied()
            .collect();
        assert_eq!(g.execution().window().cards().library(ALICE), expected);
        assert_eq!(
            g.execution().window().entries().len(),
            usize::from(count > 0)
        );
        if count > 0 {
            g = resolve_top(&g);
        }
        assert_eq!(
            g.execution().window().cards().library(ALICE),
            &before[count..]
        );
        for i in 0..count {
            assert_eq!(object(&g, 1000 + i as u64).zone(), ObjectZone::Exile);
        }
        assert!(g.execution().window().entries().is_empty());
    }
}

const CHARLIE: SeatId = SeatId(2);
fn expanded_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = test_vocab().members().to_vec();
    members.extend(["Alien".to_string(), "Djinn".to_string()]);
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("v2-lowering-gameplay-vocab".to_string(), [1u8; 32], members)
            .unwrap(),
    )
}
fn three_seats(
    vocab: Arc<CreatureTypeVocabulary>,
    mut cards: Vec<SeedCard>,
    mana: Vec<FloatingMana>,
) -> GameState {
    let names = Arc::new(NameRules::literal_names());
    let seats = [ALICE, BOB, CHARLIE];
    for owner in seats {
        for i in 0..8 {
            cards.push(seed(
                100 + 10 * u64::from(owner.0) + i,
                owner,
                ObjectDestination::LibraryBottom,
                Program::artifact(None, vec![]),
            ));
        }
    }
    let order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let context = GameContext::new(
        "v2-lowering-gameplay".into(),
        vocab.rules_revision().into(),
        "0".repeat(64),
        "v2-lowering-gameplay-v1".into(),
        "v2-lowering-gameplay".into(),
        vocab.id(),
        names.id(),
    )
    .unwrap();
    let seed = GameSeed::with_uniform_life(
        seats.into(),
        ALICE,
        cards,
        order,
        mana,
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
    .unwrap()
    .into_state()
}
fn resolve_three(g: &GameState) -> GameState {
    pass(&pass(&pass(g)))
}
#[test]
fn villainous_choice_uses_each_opponents_discard_count() {
    let vocab = expanded_vocab();
    let commander = compile_card(
        &vocab,
        "Sycorax Commander",
        "Creature — Alien Soldier",
        Some("{2}{B}{R}"),
        Some(("4", "2")),
        "First strike, haste\nSanctified Rules of Combat — When this creature enters, each opponent faces a villainous choice — That opponent discards all the cards in their hand, then draws that many cards minus one, or this creature deals damage to that player equal to the number of cards in their hand.",
    );
    for (sizes, options) in [
        ([4, 2], [0, 0]),
        ([3, 0], [0, 0]),
        ([1, 4], [0, 1]),
        ([2, 1], [1, 0]),
    ] {
        let mut cards = vec![seed(1, ALICE, ObjectDestination::Hand, commander.clone())];
        for (owner, count) in [BOB, CHARLIE].into_iter().zip(sizes) {
            for i in 0..count {
                cards.push(seed(
                    10 * u64::from(owner.0) + i,
                    owner,
                    ObjectDestination::Hand,
                    Program::artifact(None, vec![]),
                ));
            }
        }
        let cost = [(ManaType::Black, 3), (ManaType::Red, 1)];
        let g = three_seats(
            vocab.clone(),
            cards,
            cost.iter()
                .map(|&(mana_type, amount)| FloatingMana {
                    player: ALICE,
                    mana_type,
                    amount: amount.into(),
                })
                .collect(),
        );
        let g = advance(
            &g,
            ALICE,
            GameCommand::CastWithResources {
                spell: object(&g, 1).id(),
                target: None,
                payment: CastingPayment {
                    mana: pay_mana(&cost),
                    ..Default::default()
                },
            },
        )
        .into_state();
        let g = resolve_three(&g);
        assert_eq!(object(&g, 1).zone(), ObjectZone::Battlefield);
        let mut g = resolve_three(&g);
        for (who, option) in [BOB, CHARLIE].into_iter().zip(options) {
            let pending = g.pending_decision().expect("villainous choice");
            assert_eq!(pending.chooser(), who);
            g = reply(
                &g,
                DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![option])),
            );
        }
        assert!(g.pending_decision().is_none());
        for ((who, amount), option) in [BOB, CHARLIE].into_iter().zip(sizes).zip(options) {
            assert_eq!(
                hand_count(&g, who),
                if option == 0 {
                    amount.saturating_sub(1)
                } else {
                    amount
                } as usize
            );
            assert_eq!(
                life(&g, who),
                (if option == 1 { 20 - amount as i64 } else { 20 }).into()
            );
            for i in 0..amount {
                assert_eq!(
                    object(&g, 10 * u64::from(who.0) + i).zone(),
                    if option == 0 {
                        ObjectZone::Graveyard(who)
                    } else {
                        ObjectZone::Hand(who)
                    }
                );
            }
        }
    }
}

#[test]
fn combat_damage_creates_exact_monk_count_for_each_defender() {
    check_combat_amount(BOB, false);
    check_combat_amount(CHARLIE, false);
}
#[test]
fn prevented_odd_combat_damage_draws_for_both_players_instead() {
    check_combat_amount(BOB, true);
    check_combat_amount(CHARLIE, true);
}
fn check_combat_amount(defender: SeatId, prevent: bool) {
    use spellwake_engine::combat::AttackDeclaration;
    let vocab = expanded_vocab();
    let elsha = compile_card(
        &vocab,
        "Elsha, Threefold Master",
        "Legendary Creature — Djinn Monk",
        Some("{U}{R}{W}"),
        Some(("1", "1")),
        "Trample\nProwess (Whenever you cast a noncreature spell, this creature gets +1/+1 until end of turn.)\nWhenever Elsha deals combat damage to a player, create that many 1/1 white Monk creature tokens with prowess.",
    );
    let sokrates = compile_card(
        &vocab,
        "Sokrates, Athenian Teacher",
        "Legendary Creature — Human Advisor",
        Some("{1}{W}{U}"),
        Some(("0", "4")),
        "Defender\nSokrates has hexproof as long as it's untapped.\nSokratic Dialogue — {T}: Until end of turn, target creature gains \"If this creature would deal combat damage to a player, prevent that damage. This creature's controller and that player each draw half that many cards, rounded down.\"",
    );
    let lord = compile_card(
        &vocab,
        "Captain",
        "Creature — Human",
        Some("{W}"),
        Some(("1", "1")),
        "Other creatures you control get +2/+0.",
    );
    let mut g = three_seats(
        vocab,
        vec![
            permanent(1, elsha),
            permanent(2, sokrates),
            permanent(3, lord),
        ],
        vec![],
    );
    g = wave_a21_advance_to_step(g, BOB, Step::PrecombatMain);
    g = wave_a21_advance_to_step(g, ALICE, Step::PrecombatMain);
    let attacker = object(&g, 1).id();
    let before = [ALICE, BOB, CHARLIE].map(|s| hand_count(&g, s));
    if prevent {
        g = advance(
            &g,
            ALICE,
            GameCommand::ActivateAbility {
                source: object(&g, 2).id(),
                ability: first_activated_id(&g, 2),
                target: TargetRef::Object(attacker),
                payment: None,
            },
        )
        .into_state();
        assert_eq!(object(&g, 2).tapped(), Some(true));
        g = resolve_three(&g);
    }
    for _ in 0..12 {
        if g.pending_decision().is_some() {
            break;
        }
        g = pass(&g);
    }
    g = reply(
        &g,
        DecisionReply::DeclareAttackers(vec![AttackDeclaration {
            attacker,
            defender,
            defending_planeswalker: None,
        }]),
    );
    g = wave_a21_advance_to_step(g, ALICE, Step::PostcombatMain);
    if !prevent {
        g = reply(
            &g,
            DecisionReply::TimestampOrder(
                (0..3)
                    .map(spellwake_engine::token::TokenBatchMember::new)
                    .collect(),
            ),
        );
        g = wave_a21_advance_to_step(g, ALICE, Step::PostcombatMain);
    }
    assert_eq!(g.turn().unwrap().position().step, Step::PostcombatMain);
    for (s, n) in [ALICE, BOB, CHARLIE].into_iter().zip(before) {
        assert_eq!(
            life(&g, s),
            (if s == defender && !prevent { 17 } else { 20 }).into()
        );
        assert_eq!(
            hand_count(&g, s),
            n + usize::from(prevent && (s == ALICE || s == defender)),
            "seat {s:?}, prevented={prevent}"
        );
    }
    let tokens = g
        .execution()
        .window()
        .cards()
        .iter()
        .filter(|obj| obj.is_token() && obj.zone() == ObjectZone::Battlefield)
        .collect::<Vec<_>>();
    assert_eq!(tokens.len(), if prevent { 0 } else { 3 });
    for obj in tokens {
        let view = g
            .execution()
            .current_characteristics(obj.id())
            .unwrap()
            .unwrap();
        assert_eq!(view.controller, Some(ALICE));
        let pt = view.power_toughness.unwrap().derived;
        assert_eq!(pt.power, 3.into());
        assert_eq!(pt.toughness, 1.into());
    }
}
