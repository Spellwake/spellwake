#![forbid(unsafe_code)]
#![allow(dead_code, unused_imports)]
//! Regression tests for `StaticModifierRule::ConvertUnspentMana` (Kruphix, God of Horizons /
//! Horizon Stone / Omnath, Locus of All) and unspent mana loss edge cases:
//! 1. `PlayerMutation::EmptyManaPool` (Mana Short / Drain Power) converts unspent mana instead of
//!    emptying it when the affected player has `ConvertUnspentMana` (0 mana lost -> Drain Power
//!    adds 0 mana, Yurlok deals 0 burn), while still emptying step-retained (`RetainMana`) mana,
//!    applying Yurlok burn when mana IS lost, and clearing stale `source_traits`.
//! 2. CR 616.1: Multiple distinct `ConvertUnspentMana` replacement effects (e.g. Kruphix +
//!    Omnath, Locus of All) prompt the affected player at both step end and `EmptyManaPool`, while
//!    identical duplicates (Kruphix + Horizon Stone) or fully retained pools do not prompt.
//! 3. Restricted mana combined with lot-scoped retention (`RetainUntilCleanup`) preserves its
//!    restriction both with and without `ConvertUnspentMana` and never violates
//!    `restricted_mana[color] <= mana[color]`.
//! 4. Phased-out permanents with `ConvertUnspentMana`, `RetainMana`, or
//!    `UnspentManaLossCausesLifeLoss` are ignored (CR 702.26b), while emblems with those rules are
//!    honored.

#[path = "../test_support/creature_vocabulary.rs"]
mod creature_vocabulary;
#[path = "../test_support/characteristic_trajectories.rs"]
mod trajectories;
use trajectories::*;

use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_engine::{
    activated::{ActivatedAbility, ActivatedAbilityId, ExtraActivationCost, SourceCost},
    characteristics::{StaticAbilityId, StaticContinuousAbility, StaticModifierRule},
    effects::SeedCard,
    emblem::EmblemDefinition,
    game::{
        DecisionReply, GameCommand, GameError, GameInput, GameState, NativeCandidate, RuleFrame,
    },
    mana::{
        ManaAbility, ManaAbilityId, ManaAbilityRef, ManaCost, ManaOutput, ManaPayment,
        ManaRestriction, ManaSpend, ManaType,
    },
    object_identity::{CardId, ObjectDestination},
    priority::SeatId,
    program::{
        BodyTarget, ColorMask, EffectManaYield, ExecutableBody, Instruction, PlayerRelation,
        Program, ResolvingPlayer, Supertype, ValueExpr,
    },
    targets::TargetRef,
    toolbox::{
        AdjustLifeSpec, ApplyContinuousSpec, MutateObjectSpec, MutatePlayerSpec, ObjectMutation,
        ObjectQuery, OrientationOp, PlayerKeywordAction, PlayerMutation, PlayerSelector,
        PromptChoiceReply, ResolvedPromptDomain,
    },
    turn::Step,
};
use std::{collections::BTreeMap, num::NonZeroU8};

fn validated(program: Program, vocab: &CreatureTypeVocabulary) -> Program {
    program
        .validate(vocab)
        .expect("constructed unspent mana test program must validate");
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

fn convert_enchantment(target: ManaType) -> Program {
    let mut p = Program::enchantment(None);
    p.continuous = Some(Box::new(StaticContinuousAbility::Modifier {
        id: StaticAbilityId(1),
        rule: StaticModifierRule::ConvertUnspentMana(target),
    }));
    p
}

fn retain_enchantment(colors: ColorMask, include_colorless: bool) -> Program {
    let mut p = Program::enchantment(None);
    p.continuous = Some(Box::new(StaticContinuousAbility::Modifier {
        id: StaticAbilityId(1),
        rule: StaticModifierRule::RetainMana {
            colors,
            include_colorless,
            players: PlayerRelation::Controller,
        },
    }));
    p
}

fn yurlok_enchantment() -> Program {
    let mut p = Program::enchantment(None);
    p.continuous = Some(Box::new(StaticContinuousAbility::Modifier {
        id: StaticAbilityId(1),
        rule: StaticModifierRule::UnspentManaLossCausesLifeLoss,
    }));
    p
}

fn colored_rock(mana_type: ManaType, amount: i64) -> Program {
    let mut rock = Program::artifact(None, vec![]);
    rock.mana.push(ManaAbility {
        id: ManaAbilityId(1),
        output: ManaOutput::Fixed(BTreeMap::from([(mana_type, amount.into())])),
    });
    rock
}

fn snow_rock(mana_type: ManaType, amount: i64) -> Program {
    let mut rock = colored_rock(mana_type, amount);
    rock.supertypes.insert(Supertype::Snow);
    rock
}

fn snow_sink_artifact() -> Program {
    let ability = ActivatedAbility {
        id: ActivatedAbilityId(1),
        mana_cost: ManaCost::free(),
        source_cost: SourceCost::None,
        body: ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                ValueExpr::literal(1),
            )))],
        ),
    };
    let mut artifact = Program::artifact(None, vec![ability]);
    artifact.activation_tables.extra_costs.insert(
        ActivatedAbilityId(1),
        vec![ExtraActivationCost::PaySnowMana(NonZeroU8::new(1).unwrap())],
    );
    artifact
}

fn drain_power_instant() -> Program {
    Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::SINGLE_PLAYER,
            vec![
                Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    PlayerSelector::Resolving(ResolvingPlayer::TargetPlayer),
                    PlayerMutation::EmptyManaPool,
                ))),
                Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                    PlayerSelector::Resolving(ResolvingPlayer::Controller),
                    PlayerMutation::KeywordAction(PlayerKeywordAction::AddManaLostThisWay),
                ))),
            ],
        ),
    )
}

fn add_mana_instant(yield_kind: EffectManaYield) -> Program {
    Program::instant(
        ManaCost::free(),
        ExecutableBody::new(
            BodyTarget::None,
            vec![Instruction::MutatePlayer(Box::new(MutatePlayerSpec::new(
                PlayerSelector::Resolving(ResolvingPlayer::Controller),
                PlayerMutation::AddMana(yield_kind),
            )))],
        ),
    )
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

fn choose_conversion_option(
    game: &GameState,
    expected_chooser: SeatId,
    expected_substring: &str,
) -> NativeCandidate {
    let dec = game
        .pending_decision()
        .expect("expected CR 616.1 mana conversion choice prompt");
    assert_eq!(dec.chooser(), expected_chooser);
    let RuleFrame::PromptChoice(frame) = dec.frame() else {
        panic!("expected PromptChoice frame, got {:?}", dec.frame());
    };
    let ResolvedPromptDomain::Options {
        labels, min, max, ..
    } = &frame.domain
    else {
        panic!("expected Options domain, got {:?}", frame.domain);
    };
    assert_eq!((*min, *max), (1, 1));
    let idx = labels
        .iter()
        .position(|label| label.to_ascii_lowercase().contains(expected_substring))
        .unwrap_or_else(|| {
            panic!(
                "expected option containing `{expected_substring}`, got {:?}",
                labels
            )
        });
    reply(
        game,
        expected_chooser,
        DecisionReply::PromptChoice(PromptChoiceReply::Options(vec![idx as u8])),
    )
}

#[test]
fn empty_mana_pool_converts_with_kruphix_and_drain_power_adds_zero_and_yurlok_burns_zero() {
    let vocab = vocabulary();
    let game = world(
        vocab.clone(),
        vec![
            // P0 controls Kruphix (ConvertUnspentMana::Colourless), Yurlok, and a green snow rock.
            card(
                1,
                validated(convert_enchantment(ManaType::Colourless), &vocab),
                true,
            ),
            card(2, validated(yurlok_enchantment(), &vocab), true),
            card(3, validated(snow_rock(ManaType::Green, 3), &vocab), true),
            // P0 also has an instant adding restricted + RetainUntilCleanup red mana.
            card(
                4,
                validated(
                    add_mana_instant(EffectManaYield::RetainedUntilCleanup(Box::new(
                        EffectManaYield::RestrictedFixed {
                            bundle: BTreeMap::from([(ManaType::Red, 1.into())]),
                            restriction: ManaRestriction::CreatureSpell,
                        },
                    ))),
                    &vocab,
                ),
                false,
            ),
            // P0 controls a snow-sink artifact to verify snow source traits survive conversion.
            card(6, validated(snow_sink_artifact(), &vocab), true),
            // P1 holds Drain Power targeting P0.
            SeedCard {
                card: CardId(5),
                owner: P1,
                destination: ObjectDestination::Hand,
                program: validated(drain_power_instant(), &vocab),
            },
        ],
        vec![CardId(1), CardId(2), CardId(3), CardId(6)],
    );

    // P0 floats 3 snow Green mana and casts the restricted RetainUntilCleanup 1R instant.
    let s1 = submit(
        &game,
        P0,
        GameCommand::ActivateMana {
            source: object(&game, 3),
            ability: ManaAbilityRef::Printed(ManaAbilityId(1)),
        },
    )
    .into_state();
    let s2 = submit(
        &s1,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&s1, 4),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    let s3 = pass_pair(&s2).into_state();
    assert_eq!(s3.execution().mana(P0, ManaType::Green), 3.into());
    assert_eq!(s3.execution().mana(P0, ManaType::Red), 1.into());

    // P0 passes priority to P1; P1 casts Drain Power targeting P0.
    let s4 = submit(&s3, P0, GameCommand::Pass).into_state();
    let s5 = submit(
        &s4,
        P1,
        GameCommand::CastPaid {
            spell: object(&s4, 5),
            target: TargetRef::Player(P0),
            payment: ManaPayment::default(),
        },
    )
    .into_state();
    let after = pass_in_order(&s5, [P1, P0]).into_state();

    // Kruphix converts all 4 mana (3G + 1R) into 4C instead of P0 losing it.
    assert_eq!(after.execution().mana(P0, ManaType::Green), 0.into());
    assert_eq!(after.execution().mana(P0, ManaType::Red), 0.into());
    assert_eq!(
        after.execution().mana(P0, ManaType::Colourless),
        4.into(),
        "Mana Short / Drain Power against Kruphix must convert unspent mana to colorless instead of emptying it"
    );
    // Restricted mana migrated to colorless alongside the converted mana.
    let restricted_c: Vec<_> = after
        .execution()
        .restricted_mana()
        .iter()
        .filter(|((seat, mt, _), _)| *seat == P0 && *mt == ManaType::Colourless)
        .collect();
    assert_eq!(
        restricted_c.len(),
        1,
        "restricted red mana converted by Drain Power + Kruphix must remain restricted as colorless"
    );
    assert_eq!(*restricted_c[0].1, 1.into());
    // Drain Power added 0 mana to P1 because P0 lost 0 mana.
    for mt in ManaType::ALL {
        assert_eq!(
            after.execution().mana(P1, mt),
            0.into(),
            "Drain Power must add 0 {mt:?} when Kruphix replaces mana loss"
        );
    }
    // Yurlok caused 0 life loss because P0 lost 0 mana.
    assert_eq!(after.execution().life_total(P0), Some(&20.into()));
    // Snow mana converted to colorless by Kruphix still pays {S}!
    let paid_snow = submit(
        &after,
        P0,
        GameCommand::ActivateUntargetedAbility {
            source: object(&after, 6),
            ability: ActivatedAbilityId(1),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    let after_snow = pass_pair(&paid_snow).into_state();
    assert_eq!(
        after_snow.execution().life_total(P0),
        Some(&21.into()),
        "Snow mana converted to colorless must retain its Snow source trait"
    );
}

#[test]
fn empty_mana_pool_empties_step_retained_mana_triggers_yurlok_and_clears_source_traits() {
    let vocab = vocabulary();
    let game = world(
        vocab.clone(),
        vec![
            // P0 controls Omnath-style RetainMana(Green) ("as steps and phases end"), Yurlok,
            // a Snow rock, a non-snow rock, and a {S} snow-sink artifact.
            card(
                1,
                validated(retain_enchantment(ColorMask::GREEN, false), &vocab),
                true,
            ),
            card(2, validated(yurlok_enchantment(), &vocab), true),
            card(3, validated(snow_rock(ManaType::Green, 3), &vocab), true),
            card(4, validated(colored_rock(ManaType::Green, 1), &vocab), true),
            card(6, validated(snow_sink_artifact(), &vocab), true),
            // P1 holds Drain Power targeting P0.
            SeedCard {
                card: CardId(5),
                owner: P1,
                destination: ObjectDestination::Hand,
                program: validated(drain_power_instant(), &vocab),
            },
        ],
        vec![CardId(1), CardId(2), CardId(3), CardId(4), CardId(6)],
    );

    // P0 floats 3 snow Green mana.
    let s1 = submit(
        &game,
        P0,
        GameCommand::ActivateMana {
            source: object(&game, 3),
            ability: ManaAbilityRef::Printed(ManaAbilityId(1)),
        },
    )
    .into_state();
    assert_eq!(s1.execution().mana(P0, ManaType::Green), 3.into());

    // P1 casts Drain Power targeting P0.
    let s2 = submit(&s1, P0, GameCommand::Pass).into_state();
    let s3 = submit(
        &s2,
        P1,
        GameCommand::CastPaid {
            spell: object(&s2, 5),
            target: TargetRef::Player(P0),
            payment: ManaPayment::default(),
        },
    )
    .into_state();
    let after = pass_in_order(&s3, [P1, P0]).into_state();

    // Step-only RetainMana does NOT protect against explicit mana-loss effects (Mana Short / Drain Power).
    assert_eq!(after.execution().mana(P0, ManaType::Green), 0.into());
    // Drain Power added the 3 lost green mana to P1.
    assert_eq!(after.execution().mana(P1, ManaType::Green), 3.into());
    // Yurlok caused P0 to lose 3 life for the 3 unspent mana lost to Drain Power.
    assert_eq!(
        after.execution().life_total(P0),
        Some(&17.into()),
        "Yurlok must cause life loss when an effect causes a player to lose unspent mana"
    );

    // Tapping a non-snow rock afterward must NOT inherit stale Snow source traits from before EmptyManaPool.
    let s4 = submit(
        &after,
        P0,
        GameCommand::ActivateMana {
            source: object(&after, 4),
            ability: ManaAbilityRef::Printed(ManaAbilityId(1)),
        },
    )
    .into_state();
    assert_eq!(s4.execution().mana(P0, ManaType::Green), 1.into());
    let snow_err = attempt(
        &s4,
        P0,
        GameCommand::ActivateUntargetedAbility {
            source: object(&s4, 6),
            ability: ActivatedAbilityId(1),
            payment: Some(ManaPayment::default()),
        },
    );
    assert_eq!(
        snow_err.err(),
        Some(GameError::Effect(
            spellwake_engine::effects::EffectError::InsufficientMana
        )),
        "EmptyManaPool must clear floating_mana.source_traits so subsequent non-snow mana cannot pay {{S}}"
    );
}

#[test]
fn multiple_conversion_effects_prompt_player_under_cr_616_1_at_step_end_and_empty_mana_pool() {
    let vocab = vocabulary();
    // 1. Kruphix (Colourless) + Omnath, Locus of All (Black) -> prompts at step end AND at EmptyManaPool.
    let game = world(
        vocab.clone(),
        vec![
            card(
                1,
                validated(convert_enchantment(ManaType::Colourless), &vocab),
                true,
            ),
            card(
                2,
                validated(convert_enchantment(ManaType::Black), &vocab),
                true,
            ),
            card(3, validated(colored_rock(ManaType::Green, 2), &vocab), true),
            SeedCard {
                card: CardId(4),
                owner: P1,
                destination: ObjectDestination::Hand,
                program: validated(drain_power_instant(), &vocab),
            },
        ],
        vec![CardId(1), CardId(2), CardId(3)],
    );

    // P0 floats 2G and passes step (PrecombatMain -> BeginningCombat).
    let s1 = submit(
        &game,
        P0,
        GameCommand::ActivateMana {
            source: object(&game, 3),
            ability: ManaAbilityRef::Printed(ManaAbilityId(1)),
        },
    )
    .into_state();
    let pending_step = pass_pair(&s1).into_state();
    assert!(
        pending_step.pending_decision().is_some(),
        "Kruphix + Omnath, Locus of All must prompt P0 under CR 616.1 at step end"
    );
    // P0 chooses Black.
    let beg_combat = choose_conversion_option(&pending_step, P0, "black").into_state();
    assert_eq!(
        beg_combat.turn().unwrap().position().step,
        Step::BeginningCombat
    );
    assert_eq!(beg_combat.execution().mana(P0, ManaType::Green), 0.into());
    assert_eq!(beg_combat.execution().mana(P0, ManaType::Black), 2.into());
    assert_eq!(
        beg_combat.execution().mana(P0, ManaType::Colourless),
        0.into()
    );

    // Now P1 casts Drain Power targeting P0 in BeginningCombat -> must also prompt P0!
    let s2 = submit(&beg_combat, P0, GameCommand::Pass).into_state();
    let s3 = submit(
        &s2,
        P1,
        GameCommand::CastPaid {
            spell: object(&s2, 4),
            target: TargetRef::Player(P0),
            payment: ManaPayment::default(),
        },
    )
    .into_state();
    let pending_drain = pass_in_order(&s3, [P1, P0]).into_state();
    assert!(
        pending_drain.pending_decision().is_some(),
        "Drain Power against Kruphix + Omnath, Locus of All must prompt P0 under CR 616.1"
    );
    // P0 chooses Colorless this time -> 2B becomes 2C, P1 gets 0 mana.
    let after_drain = choose_conversion_option(&pending_drain, P0, "colorless").into_state();
    assert_eq!(after_drain.execution().mana(P0, ManaType::Black), 0.into());
    assert_eq!(
        after_drain.execution().mana(P0, ManaType::Colourless),
        2.into()
    );
    assert_eq!(after_drain.execution().mana(P1, ManaType::Black), 0.into());
    assert_eq!(
        after_drain.execution().mana(P1, ManaType::Colourless),
        0.into()
    );

    // 2. Duplicate identical conversion effects (Kruphix + Horizon Stone, both Colourless) must NOT prompt.
    let dup_game = world(
        vocab.clone(),
        vec![
            card(
                10,
                validated(convert_enchantment(ManaType::Colourless), &vocab),
                true,
            ),
            card(
                11,
                validated(convert_enchantment(ManaType::Colourless), &vocab),
                true,
            ),
            card(
                12,
                validated(colored_rock(ManaType::Green, 2), &vocab),
                true,
            ),
        ],
        vec![CardId(10), CardId(11), CardId(12)],
    );
    let d1 = submit(
        &dup_game,
        P0,
        GameCommand::ActivateMana {
            source: object(&dup_game, 12),
            ability: ManaAbilityRef::Printed(ManaAbilityId(1)),
        },
    )
    .into_state();
    let d2 = pass_pair(&d1).into_state();
    assert!(
        d2.pending_decision().is_none(),
        "two identical ConvertUnspentMana(Colourless) effects must not prompt"
    );
    assert_eq!(d2.turn().unwrap().position().step, Step::BeginningCombat);
    assert_eq!(d2.execution().mana(P0, ManaType::Colourless), 2.into());

    // 3. Kruphix + Omnath, Locus of All + Omnath, Locus of Mana (RetainMana(Green)) with ONLY Green mana
    //    must NOT prompt because no unspent mana would be lost at step end.
    let retained_game = world(
        vocab.clone(),
        vec![
            card(
                20,
                validated(convert_enchantment(ManaType::Colourless), &vocab),
                true,
            ),
            card(
                21,
                validated(convert_enchantment(ManaType::Black), &vocab),
                true,
            ),
            card(
                22,
                validated(retain_enchantment(ColorMask::GREEN, false), &vocab),
                true,
            ),
            card(
                23,
                validated(colored_rock(ManaType::Green, 2), &vocab),
                true,
            ),
        ],
        vec![CardId(20), CardId(21), CardId(22), CardId(23)],
    );
    let r1 = submit(
        &retained_game,
        P0,
        GameCommand::ActivateMana {
            source: object(&retained_game, 23),
            ability: ManaAbilityRef::Printed(ManaAbilityId(1)),
        },
    )
    .into_state();
    let r2 = pass_pair(&r1).into_state();
    assert!(
        r2.pending_decision().is_none(),
        "fully retained mana must not trigger a ConvertUnspentMana choice prompt"
    );
    assert_eq!(r2.execution().mana(P0, ManaType::Green), 2.into());
    assert_eq!(r2.execution().mana(P0, ManaType::Black), 0.into());
    assert_eq!(r2.execution().mana(P0, ManaType::Colourless), 0.into());
}

#[test]
fn lot_retained_restricted_mana_preserves_restrictions_and_invariants_with_and_without_kruphix() {
    let vocab = vocabulary();

    // Case A: WITH Kruphix and ONLY 1G (RetainUntilCleanup + CreatureSpell restriction, 0 excess).
    // At step end: 1G stays Green AND restricted; 0C in pool and 0C restricted (never violates restricted <= pool).
    let with_kruphix = world(
        vocab.clone(),
        vec![
            card(
                1,
                validated(convert_enchantment(ManaType::Colourless), &vocab),
                true,
            ),
            card(
                2,
                validated(
                    add_mana_instant(EffectManaYield::RetainedUntilCleanup(Box::new(
                        EffectManaYield::RestrictedFixed {
                            bundle: BTreeMap::from([(ManaType::Green, 1.into())]),
                            restriction: ManaRestriction::CreatureSpell,
                        },
                    ))),
                    &vocab,
                ),
                false,
            ),
        ],
        vec![CardId(1)],
    );
    let s1 = submit(
        &with_kruphix,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&with_kruphix, 2),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    let s2 = pass_pair(&s1).into_state();
    let s3 = pass_pair(&s2).into_state();
    assert_eq!(s3.turn().unwrap().position().step, Step::BeginningCombat);
    assert_eq!(s3.execution().mana(P0, ManaType::Green), 1.into());
    assert_eq!(s3.execution().mana(P0, ManaType::Colourless), 0.into());
    let g_restricted: Vec<_> = s3
        .execution()
        .restricted_mana()
        .iter()
        .filter(|((seat, mt, _), _)| *seat == P0 && *mt == ManaType::Green)
        .collect();
    let c_restricted: Vec<_> = s3
        .execution()
        .restricted_mana()
        .iter()
        .filter(|((seat, mt, _), _)| *seat == P0 && *mt == ManaType::Colourless)
        .collect();
    assert_eq!(g_restricted.len(), 1);
    assert_eq!(*g_restricted[0].1, 1.into());
    assert!(
        c_restricted.is_empty(),
        "0C in pool must have 0 restricted colorless mana"
    );

    // Case B: WITHOUT Kruphix, 1G (RetainUntilCleanup + CreatureSpell restriction).
    // At step end: 1G stays Green AND must NOT lose its spending restriction!
    let without_kruphix = world(
        vocab.clone(),
        vec![card(
            10,
            validated(
                add_mana_instant(EffectManaYield::RetainedUntilCleanup(Box::new(
                    EffectManaYield::RestrictedFixed {
                        bundle: BTreeMap::from([(ManaType::Green, 1.into())]),
                        restriction: ManaRestriction::CreatureSpell,
                    },
                ))),
                &vocab,
            ),
            false,
        )],
        vec![],
    );
    let w1 = submit(
        &without_kruphix,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&without_kruphix, 10),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    let w2 = pass_pair(&w1).into_state();
    let w3 = pass_pair(&w2).into_state();
    assert_eq!(w3.turn().unwrap().position().step, Step::BeginningCombat);
    assert_eq!(w3.execution().mana(P0, ManaType::Green), 1.into());
    let w_restricted: Vec<_> = w3
        .execution()
        .restricted_mana()
        .iter()
        .filter(|((seat, mt, _), _)| *seat == P0 && *mt == ManaType::Green)
        .collect();
    assert_eq!(
        w_restricted.len(),
        1,
        "RetainUntilCleanup restricted mana must keep its spending restriction across step end"
    );
    assert_eq!(*w_restricted[0].1, 1.into());
}

#[test]
fn phased_out_kruphix_and_yurlok_are_ignored_and_emblem_conversion_works() {
    let vocab = vocabulary();
    let game = world(
        vocab.clone(),
        vec![
            card(
                1,
                validated(convert_enchantment(ManaType::Colourless), &vocab),
                true,
            ),
            card(2, validated(yurlok_enchantment(), &vocab), true),
            card(3, validated(colored_rock(ManaType::Green, 2), &vocab), true),
            card(4, validated(phase_out_instant(), &vocab), false),
            card(5, validated(phase_out_instant(), &vocab), false),
        ],
        vec![CardId(1), CardId(2), CardId(3)],
    );

    // Phase out both Kruphix and Yurlok.
    let s1 = submit(
        &game,
        P0,
        GameCommand::CastPaid {
            spell: object(&game, 4),
            target: TargetRef::Object(object(&game, 1)),
            payment: ManaPayment::default(),
        },
    )
    .into_state();
    let s2 = pass_pair(&s1).into_state();
    let s3 = submit(
        &s2,
        P0,
        GameCommand::CastPaid {
            spell: object(&s2, 5),
            target: TargetRef::Object(object(&s2, 2)),
            payment: ManaPayment::default(),
        },
    )
    .into_state();
    let s4 = pass_pair(&s3).into_state();

    // Float 2G and end the step: phased-out Kruphix must NOT convert, phased-out Yurlok must NOT burn!
    let s5 = submit(
        &s4,
        P0,
        GameCommand::ActivateMana {
            source: object(&s4, 3),
            ability: ManaAbilityRef::Printed(ManaAbilityId(1)),
        },
    )
    .into_state();
    let beg_combat = pass_pair(&s5).into_state();
    assert_eq!(
        beg_combat.turn().unwrap().position().step,
        Step::BeginningCombat
    );
    assert_eq!(
        beg_combat.execution().mana(P0, ManaType::Green),
        0.into(),
        "phased-out Kruphix must not retain or convert mana"
    );
    assert_eq!(
        beg_combat.execution().mana(P0, ManaType::Colourless),
        0.into(),
        "phased-out Kruphix must not convert mana to colorless"
    );
    assert_eq!(
        beg_combat.execution().life_total(P0),
        Some(&20.into()),
        "phased-out Yurlok must not cause mana-burn life loss"
    );

    // Emblem with ConvertUnspentMana(Colourless) must convert unspent mana across step changes.
    let emblem_game = world(
        vocab.clone(),
        vec![
            card(10, validated(colored_rock(ManaType::Blue, 2), &vocab), true),
            card(
                11,
                validated(
                    grant_emblem_instant(EmblemDefinition::Authored {
                        label: "Emblem ConvertUnspentMana".to_owned(),
                        continuous: vec![StaticContinuousAbility::Modifier {
                            id: StaticAbilityId(1),
                            rule: StaticModifierRule::ConvertUnspentMana(ManaType::Colourless),
                        }],
                        static_conditions: BTreeMap::new(),
                        triggered: vec![],
                        activated: vec![],
                        mana: vec![],
                    }),
                    &vocab,
                ),
                false,
            ),
        ],
        vec![CardId(10)],
    );
    let e1 = submit(
        &emblem_game,
        P0,
        GameCommand::CastUntargeted {
            spell: object(&emblem_game, 11),
            payment: Some(ManaPayment::default()),
        },
    )
    .into_state();
    let e2 = pass_pair(&e1).into_state();
    let e3 = submit(
        &e2,
        P0,
        GameCommand::ActivateMana {
            source: object(&e2, 10),
            ability: ManaAbilityRef::Printed(ManaAbilityId(1)),
        },
    )
    .into_state();
    let e4 = pass_pair(&e3).into_state();
    assert_eq!(e4.execution().mana(P0, ManaType::Blue), 0.into());
    assert_eq!(
        e4.execution().mana(P0, ManaType::Colourless),
        2.into(),
        "emblem with ConvertUnspentMana(Colourless) must convert unspent mana on step end"
    );
}
