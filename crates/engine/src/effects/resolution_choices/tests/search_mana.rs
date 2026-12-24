use super::*;
use crate::{
    characteristics::{
        ReplaceableEvent, StaticAbilityId, StaticContinuousAbility, StaticReplacementAction,
    },
    mana::CastingPayment,
    program::{AffectedPlayers, LibrarySearch, SearchCardMatcher, SearchSource, ValueExpr},
    targets::TargetRef,
};

fn searching(chooser: SeatId, library: SeatId, scry: bool) -> GameState {
    let mut filter = LibrarySearch::to_hand(SearchCardMatcher::Any);
    let target = if library == A {
        BodyTarget::None
    } else {
        filter.source = SearchSource::TargetOpponentLibrary;
        BodyTarget::SINGLE_OPPONENT
    };
    let instruction = if scry {
        Instruction::MutatePlayer(Box::new(crate::toolbox::MutatePlayerSpec::scry(
            ResolvingPlayer::Controller,
            ValueExpr::Literal(1.into()),
        )))
    } else {
        Instruction::SearchLibrary {
            filter: Box::new(filter),
        }
    };
    let state = initialize_custom(target, vec![instruction], true, |seed| {
        for id in [20, 21] {
            let mut program = Program::artifact(Some(ManaCost::generic(2.into())), vec![]);
            program.cast_while_searching_library = id == 20;
            seed.cards.push(SeedCard {
                card: CardId(id),
                owner: library,
                destination: ObjectDestination::LibraryBottom,
                program,
            });
        }
        if chooser != A {
            let mut control = Program::artifact(None, vec![]);
            control.continuous = Some(Box::new(StaticContinuousAbility::EventReplacement {
                id: StaticAbilityId(0),
                event: ReplaceableEvent::SearchLibrary {
                    player: AffectedPlayers::EachOpponent,
                },
                condition: None,
                action: StaticReplacementAction::ControlSearch,
            }));
            seed.cards.push(SeedCard {
                card: CardId(22),
                owner: chooser,
                destination: ObjectDestination::Battlefield {
                    controller: chooser,
                },
                program: control,
            });
            seed.initial_battlefield_order.push(CardId(22));
        }
    })
    .into_state();
    let spell = object(&state, 1);
    let cast = if library == A {
        GameCommand::CastUntargeted {
            spell,
            payment: None,
        }
    } else {
        GameCommand::Cast {
            spell,
            target: TargetRef::Player(library),
        }
    };
    let state = candidate(&state, A, cast).into_state();
    let passed = candidate(&state, A, GameCommand::Pass).into_state();
    let state = candidate(&passed, B, GameCommand::Pass).into_state();
    let decision = state.pending_decision().unwrap();
    assert!(matches!(decision.frame(), RuleFrame::LibraryTop(_)));
    assert_eq!(decision.chooser(), chooser);
    state
}

fn begin_cast(state: &GameState) -> GameCommand {
    GameCommand::CastWithResources {
        spell: object(state, 20),
        target: None,
        payment: CastingPayment {
            open_mana_window: true,
            ..Default::default()
        },
    }
}

fn rejected(state: &GameState, actor: SeatId, command: GameCommand, error: GameError) {
    let saved = state.clone();
    assert_eq!(
        state.advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command,
        }),
        Err(error)
    );
    assert_eq!(*state, saved);
}

fn spend(color: ManaType, amount: i64) -> ManaPayment {
    ManaPayment {
        spend: vec![ManaSpend {
            mana_type: color,
            amount: amount.into(),
        }],
        from_lots: Default::default(),
    }
}

#[test]
fn library_inspection_never_authorizes_standalone_mana_or_an_opponents_spell() {
    for (library, scry) in [(A, true), (A, false), (B, false)] {
        let state = searching(A, library, scry);
        assert_eq!(
            state.mana_activation_actor(A),
            Err(GameError::DecisionRequired)
        );
        rejected(
            &state,
            A,
            GameCommand::ActivateMana {
                source: object(&state, 10),
                ability: ABILITY,
            },
            GameError::DecisionRequired,
        );
        if library == B {
            rejected(
                &state,
                A,
                begin_cast(&state),
                GameError::Effect(EffectError::InvalidCastResource),
            );
        }
    }
}

#[test]
fn controlled_search_color_choice_stays_with_chooser_and_credits_only_the_payer() {
    let search = searching(B, A, false);
    let state = candidate(&search, B, begin_cast(&search)).into_state();
    let choosing = candidate(
        &state,
        B,
        GameCommand::ActivateMana {
            source: object(&state, 12),
            ability: ABILITY,
        },
    )
    .into_state();
    let decision = choosing.pending_decision().unwrap();
    assert!(matches!(decision.frame(), RuleFrame::ManaColor(_)));
    assert_eq!(decision.chooser(), B);
    let choice = DecisionReply::ManaColor(ManaType::Blue);
    rejected(
        &choosing,
        A,
        GameCommand::Reply {
            decision: decision.id(),
            choice: choice.clone(),
        },
        GameError::WrongChooser,
    );
    let funded = reply(&choosing, choice).into_state();
    assert_eq!(funded.execution().mana(A, ManaType::Blue), 1.into());
    assert_eq!(funded.execution().mana(B, ManaType::Blue), 0.into());
    assert_eq!(funded.mana_activation_actor(B), Ok(A));
    let reverted = reply(
        &funded,
        DecisionReply::CastRecovery(CastRecoveryChoice::Abandon),
    )
    .into_state();
    assert_eq!(reverted.execution().mana(A, ManaType::Blue), 0.into());
    assert_eq!(reverted.execution().mana(B, ManaType::Blue), 0.into());
    let RuleFrame::LibraryTop(frame) = reverted.pending_decision().unwrap().frame() else {
        panic!("cancelling the child spell must restore the controlled search")
    };
    assert_eq!(frame.chooser(), B);
    assert!(frame.domain_top_first().contains(&object(&reverted, 20)));
}

#[test]
fn paid_search_cast_uses_the_payers_pool_and_resumes_the_choosers_search() {
    for chooser in [A, B] {
        let search = searching(chooser, A, false);
        let state = candidate(&search, chooser, begin_cast(&search)).into_state();
        assert!(matches!(
            state.pending_decision().unwrap().frame(),
            RuleFrame::CastRecovery(_)
        ));
        assert_eq!(state.mana_activation_actor(chooser), Ok(A));
        let other = if chooser == A { B } else { A };
        let basic = GameCommand::ActivateMana {
            source: object(&state, 10),
            ability: ABILITY,
        };
        rejected(&state, other, basic.clone(), GameError::WrongChooser);
        let funded = candidate(&state, chooser, basic).into_state();
        let source = object(&funded, 15);
        let payment = spend(ManaType::Blue, 1);
        let bundle = BTreeMap::from([(ManaType::White, 2.into())]);
        let plain = GameCommand::ActivateHybridMana {
            source,
            ability: ABILITY,
            payment: payment.clone(),
            bundle: bundle.clone(),
        };
        let explicit = GameCommand::ActivateManaWithRestrictedPayment {
            source,
            ability: ABILITY,
            payment,
            bundle: Some(bundle),
            cost_objects: vec![],
            restricted_mana: vec![],
        };
        for command in [plain, explicit] {
            rejected(&funded, other, command.clone(), GameError::WrongChooser);
            let paid = candidate(&funded, chooser, command).into_state();
            assert_eq!(paid.execution().mana(A, ManaType::Blue), 0.into());
            assert_eq!(paid.execution().mana(A, ManaType::White), 2.into());
            assert_eq!(paid.execution().mana(B, ManaType::White), 0.into());
            assert_eq!(paid.mana_activation_actor(chooser), Ok(A));
            let resumed = reply(
                &paid,
                DecisionReply::CastRecovery(CastRecoveryChoice::Retry(Some(spend(
                    ManaType::White,
                    2,
                )))),
            )
            .into_state();
            let RuleFrame::LibraryTop(frame) = resumed.pending_decision().unwrap().frame() else {
                panic!("search must resume after the child spell is paid")
            };
            assert_eq!(frame.chooser(), chooser);
            assert_eq!(frame.domain_top_first(), &[object(&resumed, 21)]);
            assert_eq!(resumed.execution().mana(A, ManaType::White), 0.into());
            assert_eq!(
                resumed.mana_activation_actor(chooser),
                Err(GameError::DecisionRequired)
            );
        }
    }
}
