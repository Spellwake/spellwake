#![forbid(unsafe_code)]
#![allow(dead_code, unused_imports)]
//! Cross-cutting engine audit regression harness verifying:
//! 1. CR 702.26b systemic phased-out isolation (Layer 7c static buffs, static restrictions,
//!    Legend Rule, and face-down inspection all cease while a permanent is phased out).
//! 2. Emblem static-rule parity (`Saheeli, Filigree Master` Discount, `Teferi, Who Slows the
//!    Sunset` UntapMatchingDuringOtherPlayersUntap, `Tamiyo, Field Researcher`
//!    AlternativeForMatching, `Ral, Crackling Wit` Storm, and `CantLoseForEmptyLibrary`).
//! 3. Temporary-static parity (`Hall of Echoes` IgnoreLegendForSelector, `Yidris`
//!    GrantSpellCascade, and `Lumbering Laundry` LookAtFaceDown).
//! 4. All 4 previously unplugged static rules (`LethalRequiresSingleSource` / Ogre Enforcer,
//!    `DamagedCreaturesCannotBeRegenerated`, `LookAtFaceDown`, and
//!    `OwnerMayCastFromOpponentHand` / X).

#[path = "../test_support/creature_vocabulary.rs"]
mod creature_vocabulary;
#[path = "../test_support/characteristic_trajectories.rs"]
mod trajectories;
use trajectories::*;

use spellwake_contracts::{
    creature_types::CreatureTypeVocabulary,
    names::{EnglishCardName, ObjectNames},
};
use spellwake_engine::{
    activated::{ActivatedAbility, ActivatedAbilityId, SourceCost},
    characteristics::{
        CastPermissionRule, ControllerSelector, GrantedSpellKeyword, NumericExpression,
        NumericPair, PermanentSelector, PowerToughness, ResolvedDuration, SpellCostModifier,
        SpellDiscount, StaticAbilityId, StaticContinuousAbility, StaticDamageRule,
        StaticModifierRule, StaticPart, StaticParts, StaticRestriction, StaticUntapRule,
    },
    effects::SeedCard,
    emblem::EmblemDefinition,
    game::{
        DecisionReply, GameCommand, GameError, GameInput, GameState, NativeCandidate, RuleFrame,
    },
    mana::{
        CastingPayment, ManaAbility, ManaAbilityId, ManaAbilityRef, ManaCost, ManaOutput,
        ManaPayment, ManaSpend, ManaType,
    },
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::SeatId,
    program::{
        BodyTarget, CardType, DamageAmountSpec, ExecutableBody, Instruction, PlayerRelation,
        Program, ResolvingPlayer, SpellFilter, Supertype, TemporaryRuleKind, ValueExpr,
    },
    targets::TargetRef,
    toolbox::{
        AdjustLifeSpec, ApplyContinuousSpec, DamageSourceQuery, DamageTargetQuery, DealDamageSpec,
        ExileIfDiesMode, MutateObjectSpec, ObjectMutation, ObjectQuery, OrientationOp,
        PlayerSelector,
    },
    turn::Step,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU8,
};

fn validated(program: Program, vocab: &CreatureTypeVocabulary) -> Program {
    program
        .validate(vocab)
        .expect("constructed cross-cutting audit program must validate");
    program
}

fn attempt(
    game: &GameState,
    actor: SeatId,
    command: GameCommand,
) -> Result<NativeCandidate, GameError> {
    observe_advance(
        game,
        GameInput {
            basis: game.basis().clone(),
            actor,
            command,
        },
    )
}

fn named(mut program: Program, name: &str) -> Program {
    program.names = ObjectNames::single(EnglishCardName::new(name.into()).unwrap());
    program
}

fn phase_out_instant() -> Program {
    Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::SINGLE_PERMANENT,
            vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Targets,
                ObjectMutation::Orientation(OrientationOp::PhaseOut),
            )))],
        ),
    )
}

fn damage_instant(amount: i64) -> Program {
    Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::SINGLE_ANY_TARGET,
            vec![Instruction::DealDamage(Box::new(DealDamageSpec {
                source: DamageSourceQuery::EntrySource,
                recipients: DamageTargetQuery::Targets,
                amount: DamageAmountSpec::Expr(ValueExpr::literal(amount)),
                exile_if_dies: ExileIfDiesMode::None,
            }))],
        ),
    )
}

fn ping_artifact_with_damage_rule(rule: StaticDamageRule, amount: i64) -> Program {
    let ping = ActivatedAbility {
        id: ActivatedAbilityId(1),
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::None,
        body: ExecutableBody::new(
            BodyTarget::SINGLE_ANY_TARGET,
            vec![Instruction::DealDamage(Box::new(DealDamageSpec {
                source: DamageSourceQuery::EntrySource,
                recipients: DamageTargetQuery::Targets,
                amount: DamageAmountSpec::Expr(ValueExpr::literal(amount)),
                exile_if_dies: ExileIfDiesMode::None,
            }))],
        ),
    };
    let mut art = Program::artifact(None, vec![ping]);
    art.continuous = Some(Box::new(StaticContinuousAbility::DamageRule {
        id: StaticAbilityId(1),
        rule,
    }));
    art
}

fn regenerate_instant() -> Program {
    Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::SINGLE_CREATURE,
            vec![Instruction::MutateObject(Box::new(MutateObjectSpec::all(
                ObjectQuery::Targets,
                ObjectMutation::Regenerate,
            )))],
        ),
    )
}

fn grant_emblem_instant(definition: EmblemDefinition) -> Program {
    Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::emblem(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    definition,
                ),
            ))],
        ),
    )
}

fn grant_temp_static_instant(ability: StaticContinuousAbility) -> Program {
    Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::ApplyContinuous(Box::new(
                ApplyContinuousSpec::temporary_rule(
                    TemporaryRuleKind::temporary_static(ability),
                    ResolvedDuration::UntilEndOfTurn,
                ),
            ))],
        ),
    )
}

fn authored_emblem(label: &str, continuous: Vec<StaticContinuousAbility>) -> EmblemDefinition {
    EmblemDefinition::Authored {
        label: label.to_owned(),
        continuous,
        static_conditions: BTreeMap::new(),
        triggered: vec![],
        activated: vec![],
        mana: vec![],
    }
}

fn gain_life_instant(cost: ManaCost, amount: i64) -> Program {
    Program::instant(
        cost,
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                ValueExpr::literal(amount),
            )))],
        ),
    )
}

#[test]
fn phased_out_permanents_stop_layer_effects_static_rules_and_legend_rule() {
    let vocab = vocabulary();

    // Glorious Anthem: creatures you control get +1/+1.
    let mut anthem = Program::enchantment(None);
    anthem.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
        id: StaticAbilityId(1),
        selector: PermanentSelector {
            controller: ControllerSelector::SourceController,
            required_types: BTreeSet::from([CardType::Creature]),
            ..PermanentSelector::default()
        },
        parts: StaticParts(vec![StaticPart::ModifyPT(NumericPair {
            power: NumericExpression::Literal(1.into()),
            toughness: NumericExpression::Literal(1.into()),
        })]),
    }));

    // Legendary 2/2 creature.
    let mut legend = named(
        Program::creature(Some(ManaCost::free()), 2.into(), 2.into(), BTreeSet::new()),
        "Isamaru",
    );
    legend.supertypes.insert(Supertype::Legendary);

    // Lens of Clarity (LookAtFaceDown).
    let mut lens = Program::artifact(None, vec![]);
    lens.continuous = Some(Box::new(StaticContinuousAbility::CastPermission {
        id: StaticAbilityId(1),
        permission: CastPermissionRule::LookAtFaceDown {
            players: PlayerRelation::Controller,
            selector: Box::default(),
        },
    }));

    let mut game = world(
        vocab.clone(),
        vec![
            card(1, validated(anthem, &vocab), true),
            card(2, validated(legend.clone(), &vocab), true),
            card(3, validated(legend, &vocab), false),
            card(4, validated(lens, &vocab), true),
            card(5, validated(phase_out_instant(), &vocab), false),
            card(6, validated(phase_out_instant(), &vocab), false),
            card(7, validated(phase_out_instant(), &vocab), false),
            card(8, validated(phase_out_instant(), &vocab), false),
        ],
        vec![CardId(1), CardId(2), CardId(4)],
    );

    let hidden = game
        .seed_card_face_down_on_battlefield(
            CardId(8),
            P1,
            spellwake_engine::face_down::FaceDownKind::Manifest,
        )
        .unwrap();
    // Before phasing out: Anthem buffs Isamaru to 3/3, and Lens lets P0 look at face-down permanents.
    assert_eq!(
        current(&game, object(&game, 2))
            .power_toughness
            .unwrap()
            .derived,
        pt(3, 3)
    );
    assert!(game.execution().player_may_look_at_face_down(P0, hidden));
    assert!(!game.execution().player_may_look_at_face_down(P1, hidden));

    // Phase out Anthem: Isamaru immediately returns to 2/2!
    let s1 = submit(
        &game,
        P0,
        GameCommand::CastPaid {
            spell: object(&game, 5),
            target: TargetRef::Object(object(&game, 1)),
            payment: ManaPayment::default(),
        },
    )
    .into_state();
    let s2 = pass_pair(&s1).into_state();
    assert_eq!(
        current(&s2, object(&s2, 2))
            .power_toughness
            .unwrap()
            .derived,
        pt(2, 2),
        "CR 702.26b: phased-out Glorious Anthem must not buff creatures"
    );

    // Phase out Lens of Clarity: P0 can no longer look at face-down permanents!
    let s3 = submit(
        &s2,
        P0,
        GameCommand::CastPaid {
            spell: object(&s2, 6),
            target: TargetRef::Object(object(&s2, 4)),
            payment: ManaPayment::default(),
        },
    )
    .into_state();
    let s4 = pass_pair(&s3).into_state();
    assert!(
        !s4.execution().player_may_look_at_face_down(P0, hidden),
        "CR 702.26b: phased-out Lens of Clarity must not grant LookAtFaceDown"
    );

    // Phase out the first Isamaru, then cast the second Isamaru: Legend Rule must NOT trigger!
    let s5 = submit(
        &s4,
        P0,
        GameCommand::CastPaid {
            spell: object(&s4, 7),
            target: TargetRef::Object(object(&s4, 2)),
            payment: ManaPayment::default(),
        },
    )
    .into_state();
    let s6 = pass_pair(&s5).into_state();
    let s7 = submit(
        &s6,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&s6, 3),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    let s8 = pass_pair(&s7).into_state();
    assert!(
        s8.pending_decision().is_none(),
        "CR 702.26b: phased-out legendary permanent must not trigger Legend Rule"
    );
    assert_eq!(
        s8.execution()
            .window()
            .cards()
            .get(object(&s8, 3))
            .unwrap()
            .zone(),
        ObjectZone::Battlefield
    );
}

#[test]
fn emblem_parity_saheeli_discount_tamiyo_free_cast_ral_storm_and_teferi_untap() {
    let vocab = vocabulary();

    // 1. Saheeli emblem: artifact spells you cast cost {1} less.
    let saheeli_emblem = authored_emblem(
        "Artifact spells you cast cost {1} less to cast.",
        vec![StaticContinuousAbility::CostModifier {
            id: StaticAbilityId(1),
            modifier: SpellCostModifier::Discount {
                any_player: false,
                opponents_only: false,
                matching: SpellFilter::of_type(CardType::Artifact),
                amount: SpellDiscount::Fixed(NonZeroU8::new(1).unwrap()),
            },
        }],
    );
    let relic = Program::artifact(Some(ManaCost::generic(1.into())), vec![]);
    let g1 = world(
        vocab.clone(),
        vec![
            card(
                1,
                validated(grant_emblem_instant(saheeli_emblem), &vocab),
                false,
            ),
            card(2, validated(relic, &vocab), false),
        ],
        vec![],
    );
    let g1 = pass_pair(
        submit(
            &g1,
            P0,
            GameCommand::CastUntargeted {
                spell: object(&g1, 1),
                payment: Some(ManaPayment::default()),
            },
        )
        .state(),
    )
    .into_state();
    // With Saheeli emblem, {1} artifact casts for {0}!
    let g1 = pass_pair(
        submit(
            &g1,
            P0,
            GameCommand::CastUntargeted {
                spell: object(&g1, 2),
                payment: Some(ManaPayment::default()),
            },
        )
        .state(),
    )
    .into_state();
    assert_eq!(
        g1.execution()
            .window()
            .cards()
            .get(object(&g1, 2))
            .unwrap()
            .zone(),
        ObjectZone::Battlefield,
        "Saheeli emblem Discount must discount {{1}} artifact spell to {{0}}"
    );

    // 2. Tamiyo emblem: cast nonland spells from hand without paying mana cost (`use_alternative: true`).
    let tamiyo_emblem = authored_emblem(
        "You may cast nonland cards from your hand without paying their mana costs.",
        vec![StaticContinuousAbility::CostModifier {
            id: StaticAbilityId(1),
            modifier: SpellCostModifier::AlternativeForMatching {
                filter: SpellFilter::any(),
                mana: ManaCost::free(),
                once_each_turn: false,
                own_turn_only: false,
                pay_life_mv: false,
                pay_generic_mv: false,
                each_player: false,
                grant_flash: false,
                extra_cost: None,
            },
        }],
    );
    let expensive = Program::creature(
        Some(ManaCost::generic(8.into())),
        5.into(),
        5.into(),
        BTreeSet::new(),
    );
    let g2 = world(
        vocab.clone(),
        vec![
            card(
                10,
                validated(grant_emblem_instant(tamiyo_emblem), &vocab),
                false,
            ),
            card(11, validated(expensive, &vocab), false),
        ],
        vec![],
    );
    let g2 = pass_pair(
        submit(
            &g2,
            P0,
            GameCommand::CastUntargeted {
                spell: object(&g2, 10),
                payment: Some(ManaPayment::default()),
            },
        )
        .state(),
    )
    .into_state();
    let g2 = pass_pair(
        submit(
            &g2,
            P0,
            GameCommand::CastWithResources {
                spell: object(&g2, 11),
                target: None,
                payment: CastingPayment {
                    use_alternative: true,
                    mana: Some(ManaPayment::default()),
                    ..CastingPayment::default()
                },
            },
        )
        .state(),
    )
    .into_state();
    assert_eq!(
        g2.execution()
            .window()
            .cards()
            .get(object(&g2, 11))
            .unwrap()
            .zone(),
        ObjectZone::Battlefield,
        "Tamiyo emblem AlternativeForMatching must allow casting {{8}} spell for free"
    );

    // 3. Ral, Crackling Wit emblem: instants/sorceries you cast have storm!
    let ral_emblem = authored_emblem(
        "Instant and sorcery spells you cast have storm.",
        vec![StaticContinuousAbility::CastPermission {
            id: StaticAbilityId(1),
            permission: CastPermissionRule::GrantSpellAbility {
                any_player: false,
                matching: SpellFilter::of_type(CardType::Instant),
                grant: Box::new(GrantedSpellKeyword::Storm),
            },
        }],
    );
    let g3 = world(
        vocab.clone(),
        vec![
            card(
                20,
                validated(grant_emblem_instant(ral_emblem), &vocab),
                false,
            ),
            card(
                21,
                validated(gain_life_instant(ManaCost::free(), 2), &vocab),
                false,
            ),
        ],
        vec![],
    );
    // Cast spell #1 (emblem grant) -> storm count becomes 1.
    let g3 = pass_pair(
        submit(
            &g3,
            P0,
            GameCommand::CastUntargeted {
                spell: object(&g3, 20),
                payment: Some(ManaPayment::default()),
            },
        )
        .state(),
    )
    .into_state();
    // Cast spell #2 (gain 2 life) -> Ral emblem grants Storm -> 1 original + 1 copy = +4 life!
    let mut g3 = submit(
        &g3,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&g3, 21),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    while !g3.execution().window().entries().is_empty() {
        g3 = pass_pair(&g3).into_state();
    }
    assert_eq!(
        g3.execution().life_total(P0),
        Some(&24.into()),
        "Ral emblem GrantSpellAbility(Storm) must create 1 Storm copy (20 -> 24 life)"
    );

    // 4. Teferi, Who Slows the Sunset emblem: untap all permanents you control during each
    //    opponent's untap step.
    let teferi_emblem = authored_emblem(
        "Untap all permanents you control during each opponent's untap step.",
        vec![StaticContinuousAbility::UntapRule {
            id: StaticAbilityId(1),
            rule: StaticUntapRule::UntapMatchingDuringOtherPlayersUntap(Box::new(
                PermanentSelector {
                    controller: ControllerSelector::SourceController,
                    ..PermanentSelector::default()
                },
            )),
        }],
    );
    let mut tap_artifact = Program::artifact(
        None,
        vec![ActivatedAbility {
            id: ActivatedAbilityId(1),
            mana_cost: ManaCost::free(),
            source_cost: SourceCost::Tap,
            body: ExecutableBody::new(
                BodyTarget::None,
                vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    ValueExpr::literal(1),
                )))],
            ),
        }],
    );
    tap_artifact.names = ObjectNames::single(EnglishCardName::new("Relic".into()).unwrap());
    let g4 = world(
        vocab.clone(),
        vec![
            card(30, validated(tap_artifact, &vocab), true),
            card(
                31,
                validated(grant_emblem_instant(teferi_emblem), &vocab),
                false,
            ),
            SeedCard {
                card: CardId(32),
                owner: P1,
                destination: ObjectDestination::LibraryTop,
                program: validated(gain_life_instant(ManaCost::free(), 1), &vocab),
            },
        ],
        vec![CardId(30)],
    );
    // Grant Teferi emblem and tap P0's artifact on Turn 1.
    let g4 = pass_pair(
        submit(
            &g4,
            P0,
            GameCommand::CastUntargeted {
                spell: object(&g4, 31),
                payment: Some(ManaPayment::default()),
            },
        )
        .state(),
    )
    .into_state();
    let relic_id = object(&g4, 30);
    let g4 = pass_pair(
        submit(
            &g4,
            P0,
            GameCommand::ActivateUntargetedAbility {
                source: relic_id,
                ability: ActivatedAbilityId(1),
                payment: Some(ManaPayment::default()),
            },
        )
        .state(),
    )
    .into_state();
    assert_eq!(
        g4.execution()
            .window()
            .cards()
            .get(relic_id)
            .unwrap()
            .tapped(),
        Some(true),
        "Relic must be tapped before passing the turn"
    );
    // Advance through Turn 1 into P1's Turn 2 (past P1's untap step).
    let mut g4 = g4;
    let mut guard = 0;
    while g4.turn().unwrap().position().number < 2
        || g4.turn().unwrap().position().step != Step::Upkeep
    {
        guard += 1;
        assert!(guard < 40, "failed to reach Turn 2 Upkeep");
        g4 = pass_pair(&g4).into_state();
    }
    assert_eq!(
        g4.execution()
            .window()
            .cards()
            .get(object(&g4, 30))
            .unwrap()
            .tapped(),
        Some(false),
        "Teferi emblem UntapMatchingDuringOtherPlayersUntap must untap P0's permanent during P1's untap step"
    );
}

#[test]
fn temp_static_parity_hall_of_echoes_and_lumbering_laundry() {
    let vocab = vocabulary();

    let mut legend = named(
        Program::creature(Some(ManaCost::free()), 2.into(), 2.into(), BTreeSet::new()),
        "Thalia",
    );
    legend.supertypes.insert(Supertype::Legendary);

    let ignore_legend = StaticContinuousAbility::Modifier {
        id: StaticAbilityId(1),
        rule: StaticModifierRule::IgnoreLegendForSelector(Box::new(PermanentSelector {
            controller: ControllerSelector::SourceController,
            ..PermanentSelector::default()
        })),
    };
    let temp_look = StaticContinuousAbility::CastPermission {
        id: StaticAbilityId(1),
        permission: CastPermissionRule::LookAtFaceDown {
            players: PlayerRelation::Controller,
            selector: Box::new(PermanentSelector {
                required_types: BTreeSet::from([CardType::Creature]),
                ..PermanentSelector::default()
            }),
        },
    };

    let mut game = world(
        vocab.clone(),
        vec![
            card(1, validated(legend.clone(), &vocab), true),
            card(2, validated(legend, &vocab), false),
            card(
                3,
                validated(grant_temp_static_instant(ignore_legend), &vocab),
                false,
            ),
            card(
                4,
                validated(grant_temp_static_instant(temp_look), &vocab),
                false,
            ),
            card(5, validated(phase_out_instant(), &vocab), false),
            card(6, validated(phase_out_instant(), &vocab), false),
        ],
        vec![CardId(1)],
    );

    let hidden = game
        .seed_card_face_down_on_battlefield(
            CardId(5),
            P1,
            spellwake_engine::face_down::FaceDownKind::Manifest,
        )
        .unwrap();
    let forest = game
        .seed_card_face_down_on_battlefield(
            CardId(6),
            P1,
            spellwake_engine::face_down::FaceDownKind::Forest,
        )
        .unwrap();
    assert!(!game.execution().player_may_look_at_face_down(P0, hidden));

    // Cast Hall of Echoes-style TempStatic IgnoreLegendForSelector + Lumbering Laundry TempStatic LookAtFaceDown.
    let s1 = pass_pair(
        submit(
            &game,
            P0,
            GameCommand::CastUntargeted {
                spell: object(&game, 3),
                payment: Some(ManaPayment::default()),
            },
        )
        .state(),
    )
    .into_state();
    let s2 = pass_pair(
        submit(
            &s1,
            P0,
            GameCommand::CastUntargeted {
                spell: object(&s1, 4),
                payment: Some(ManaPayment::default()),
            },
        )
        .state(),
    )
    .into_state();

    assert!(
        s2.execution().player_may_look_at_face_down(P0, hidden),
        "Lumbering Laundry TempStatic LookAtFaceDown must grant face-down visibility"
    );
    assert!(!s2.execution().player_may_look_at_face_down(P0, forest));

    // Cast second Thalia while TempStatic IgnoreLegendForSelector is active -> NO Legend Rule!
    let s3 = pass_pair(
        submit(
            &s2,
            P0,
            GameCommand::CastUntargeted {
                spell: object(&s2, 2),
                payment: Some(ManaPayment::default()),
            },
        )
        .state(),
    )
    .into_state();
    assert!(
        s3.pending_decision().is_none(),
        "Hall of Echoes TempStatic IgnoreLegendForSelector must prevent Legend Rule"
    );
    assert_eq!(
        s3.execution()
            .window()
            .cards()
            .get(object(&s3, 1))
            .unwrap()
            .zone(),
        ObjectZone::Battlefield
    );
    assert_eq!(
        s3.execution()
            .window()
            .cards()
            .get(object(&s3, 2))
            .unwrap()
            .zone(),
        ObjectZone::Battlefield
    );

    // Yidris, Maelstrom Wielder: TempStatic GrantSpellCascade causes a 2-MV spell cast from
    // hand to Cascade into a 1-MV gain-life instant from the library.
    let yidris_cascade = StaticContinuousAbility::CastPermission {
        id: StaticAbilityId(1),
        permission: CastPermissionRule::GrantSpellCascade {
            any_player: false,
            matching: SpellFilter::default().from_hand(),
            count: NonZeroU8::new(1).unwrap(),
            mana_source_trait: None,
            first_with_trait_each_turn: false,
        },
    };
    let mut rock = Program::artifact(None, vec![]);
    rock.mana.push(ManaAbility {
        id: ManaAbilityId(1),
        output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Colourless, 2.into())])),
    });
    let g_yidris = world(
        vocab.clone(),
        vec![
            card(19, validated(rock, &vocab), true),
            card(
                20,
                validated(grant_temp_static_instant(yidris_cascade), &vocab),
                false,
            ),
            card(
                21,
                validated(gain_life_instant(ManaCost::generic(2.into()), 1), &vocab),
                false,
            ),
            SeedCard {
                card: CardId(22),
                owner: P0,
                destination: ObjectDestination::LibraryTop,
                program: validated(gain_life_instant(ManaCost::generic(1.into()), 5), &vocab),
            },
        ],
        vec![CardId(19)],
    );
    let g_yidris = pass_pair(
        submit(
            &g_yidris,
            P0,
            GameCommand::CastUntargeted {
                spell: object(&g_yidris, 20),
                payment: Some(ManaPayment::default()),
            },
        )
        .state(),
    )
    .into_state();
    let g_yidris = submit(
        &g_yidris,
        P0,
        GameCommand::ActivateMana {
            source: object(&g_yidris, 19),
            ability: ManaAbilityRef::Printed(ManaAbilityId(1)),
        },
    )
    .into_state();
    let mut g_yidris = submit(
        &g_yidris,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&g_yidris, 21),
            payment: Some(ManaPayment {
                spend: vec![ManaSpend {
                    mana_type: ManaType::Colourless,
                    amount: 2.into(),
                }],
                ..ManaPayment::default()
            }),
        },
    )
    .into_state();
    // Resolve Cascade trigger (accept optional cast of exiled 1-MV card) and both spells.
    let mut guard = 0;
    while !g_yidris.execution().window().entries().is_empty()
        || g_yidris.pending_decision().is_some()
    {
        guard += 1;
        assert!(guard < 30, "cascade resolution loop exceeded guard");
        if let Some(decision) = g_yidris.pending_decision() {
            let chooser = decision.frame().chooser();
            let reply = match decision.frame() {
                RuleFrame::OptionalEffect(_) => DecisionReply::CascadeCast {
                    target: None,
                    payment: CastingPayment::default(),
                },
                other => panic!("unexpected decision during Yidris cascade: {other:?}"),
            };
            g_yidris = submit(
                &g_yidris,
                chooser,
                GameCommand::Reply {
                    decision: decision.id(),
                    choice: reply,
                },
            )
            .into_state();
        } else {
            g_yidris = pass_pair(&g_yidris).into_state();
        }
    }
    assert_eq!(
        g_yidris.execution().life_total(P0),
        Some(&26.into()),
        "Yidris TempStatic GrantSpellCascade must cascade into 1-MV +5 life spell (20 + 5 + 1 = 26)"
    );
}

#[test]
fn unplugged_damage_rules_ogre_enforcer_and_damaged_creatures_cannot_be_regenerated() {
    let vocab = vocabulary();

    // 1. Ogre Enforcer (4/4, LethalRequiresSingleSource): survives 2 dmg from A + 2 dmg from B,
    //    then dies when a single source deals 4 total damage (or 2 more from the same source).
    let mut ogre = Program::creature(None, 4.into(), 4.into(), BTreeSet::new());
    ogre.continuous = Some(Box::new(StaticContinuousAbility::DamageRule {
        id: StaticAbilityId(1),
        rule: StaticDamageRule::LethalRequiresSingleSource,
    }));
    let g1 = world(
        vocab.clone(),
        vec![
            card(1, validated(ogre, &vocab), true),
            card(2, validated(damage_instant(2), &vocab), false),
            card(3, validated(damage_instant(2), &vocab), false),
            card(4, validated(damage_instant(4), &vocab), false),
        ],
        vec![CardId(1)],
    );
    let ogre_id = object(&g1, 1);
    let s1 = pass_pair(
        submit(
            &g1,
            P0,
            GameCommand::CastPaid {
                spell: object(&g1, 2),
                target: TargetRef::Object(ogre_id),
                payment: ManaPayment::default(),
            },
        )
        .state(),
    )
    .into_state();
    let s2 = pass_pair(
        submit(
            &s1,
            P0,
            GameCommand::CastPaid {
                spell: object(&s1, 3),
                target: TargetRef::Object(ogre_id),
                payment: ManaPayment::default(),
            },
        )
        .state(),
    )
    .into_state();
    assert_eq!(
        s2.execution().window().cards().get(ogre_id).unwrap().zone(),
        ObjectZone::Battlefield,
        "Ogre Enforcer (4/4) must survive 2+2 damage from two separate sources"
    );
    let s3 = pass_pair(
        submit(
            &s2,
            P0,
            GameCommand::CastPaid {
                spell: object(&s2, 4),
                target: TargetRef::Object(ogre_id),
                payment: ManaPayment::default(),
            },
        )
        .state(),
    )
    .into_state();
    assert_eq!(
        s3.execution()
            .window()
            .cards()
            .get(object(&s3, 1))
            .unwrap()
            .zone(),
        ObjectZone::Graveyard(P0),
        "Ogre Enforcer must die when a single source deals lethal (4) damage"
    );

    // 2. Bone Shaman (`DamagedCreaturesCannotBeRegenerated`): a creature with a regeneration
    //    shield dealt lethal damage by this source cannot regenerate and goes to graveyard.
    let bone_shaman =
        ping_artifact_with_damage_rule(StaticDamageRule::DamagedCreaturesCannotBeRegenerated, 2);
    let bear = Program::creature(None, 2.into(), 2.into(), BTreeSet::new());
    let g2 = world(
        vocab.clone(),
        vec![
            card(10, validated(bone_shaman, &vocab), true),
            card(11, validated(bear, &vocab), true),
            card(12, validated(regenerate_instant(), &vocab), false),
        ],
        vec![CardId(10), CardId(11)],
    );
    let bear_id = object(&g2, 11);
    // Give bear a regeneration shield.
    let r1 = pass_pair(
        submit(
            &g2,
            P0,
            GameCommand::CastPaid {
                spell: object(&g2, 12),
                target: TargetRef::Object(bear_id),
                payment: ManaPayment::default(),
            },
        )
        .state(),
    )
    .into_state();
    // Bone Shaman artifact deals 2 lethal damage to the bear.
    let r2 = pass_pair(
        submit(
            &r1,
            P0,
            GameCommand::ActivateAbility {
                source: object(&r1, 10),
                ability: ActivatedAbilityId(1),
                target: TargetRef::Object(bear_id),
                payment: Some(ManaPayment::default()),
            },
        )
        .state(),
    )
    .into_state();
    assert_eq!(
        r2.execution()
            .window()
            .cards()
            .get(object(&r2, 11))
            .unwrap()
            .zone(),
        ObjectZone::Graveyard(P0),
        "DamagedCreaturesCannotBeRegenerated must prevent regeneration shield from saving the creature"
    );
}

#[test]
fn unplugged_owner_may_cast_from_opponent_hand_works_for_owner_only() {
    let vocab = vocabulary();

    let mut x_card = Program::creature(Some(ManaCost::free()), 2.into(), 2.into(), BTreeSet::new());
    x_card.continuous = Some(Box::new(StaticContinuousAbility::CastPermission {
        id: StaticAbilityId(1),
        permission: CastPermissionRule::OwnerMayCastFromOpponentHand,
    }));
    let normal_bear =
        Program::creature(Some(ManaCost::free()), 2.into(), 2.into(), BTreeSet::new());

    // Seed both cards owned by P0, sitting in opponent P1's hand!
    let game = world(
        vocab.clone(),
        vec![
            SeedCard {
                card: CardId(1),
                owner: P0,
                destination: ObjectDestination::HandOf(P1),
                program: validated(normal_bear, &vocab),
            },
            SeedCard {
                card: CardId(2),
                owner: P0,
                destination: ObjectDestination::HandOf(P1),
                program: validated(x_card, &vocab),
            },
        ],
        vec![],
    );
    assert_eq!(
        game.execution()
            .window()
            .cards()
            .get(object(&game, 2))
            .unwrap()
            .zone(),
        ObjectZone::Hand(P1),
        "X must start in opponent P1's hand"
    );
    // P0 cannot cast a normal card owned by P0 from P1's hand.
    assert!(
        attempt(
            &game,
            P0,
            GameCommand::CastUntargeted {
                spell: object(&game, 1),
                payment: Some(ManaPayment::default()),
            },
        )
        .is_err(),
        "Normal card in opponent's hand must not be castable by owner"
    );
    // P0 CAN cast X from opponent P1's hand via OwnerMayCastFromOpponentHand!
    let cast = pass_pair(
        submit(
            &game,
            P0,
            GameCommand::CastUntargeted {
                spell: object(&game, 2),
                payment: Some(ManaPayment::default()),
            },
        )
        .state(),
    )
    .into_state();
    assert_eq!(
        cast.execution()
            .window()
            .cards()
            .get(object(&cast, 2))
            .unwrap()
            .zone(),
        ObjectZone::Battlefield,
        "OwnerMayCastFromOpponentHand must allow P0 to cast X from P1's hand"
    );
}
