//! Engine-level unit tests for `DecisionSession` / `LegalActionQuery` covering all
//! four interactive decision domains plus pre-stack restricted-mana compatibility.
use super::*;
use crate::{
    characteristics::{
        BlockingRestriction, CombatDeclarationTax, CombatTaxDefenderScope, ControllerSelector,
        KeywordAbility, PermanentSelector, StaticAbilityId, StaticContinuousAbility, StaticPart,
        StaticParts,
    },
    combat::{AttackDeclaration, BlockDeclaration, CombatDamageAssignment, CombatRules},
    damage::DamageRecipient,
    effects::SeedCard,
    face_down::{FaceDownKind, FaceUpAbility},
    game::{DecisionReply, GameCommand, GameContext, GameId, GameInput, GameState},
    land::{BasicLandType, LandType},
    mana::{
        ManaAbility, ManaAbilityId, ManaAbilityRef, ManaCost, ManaOutput, ManaOutputModifier,
        ManaOutputRestriction, ManaRestriction, ManaSpendPredicate, ManaType, SpellCastMode,
        SpellManaClause,
    },
    object_identity::{CardId, ObjectDestination, ObjectId},
    priority::SeatId,
    program::{
        BodyTarget, CardType, ExecutableBody, Instruction, Program, ResolvingPlayer,
        TriggeredAbility, TriggeredAbilityId, ValueExpr,
    },
    setup::GameSeed,
    toolbox::{AdjustLifeSpec, PlayerSelector},
    turn::{Step, TurnStart},
};
use spellwake_contracts::{
    creature_types::CreatureTypeVocabulary,
    names::{EnglishCardName, NameRules, ObjectNames},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

const SEAT_A: SeatId = SeatId(1);
const SEAT_B: SeatId = SeatId(2);

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    Arc::new(
        CreatureTypeVocabulary::new(
            "ds-test".into(),
            [11u8; 32],
            vec!["Elf".into(), "Goblin".into()],
        )
        .expect("valid test vocabulary"),
    )
}

fn named(mut prog: Program, label: &str) -> Program {
    prog.names = ObjectNames::single(EnglishCardName::new(label.to_owned()).unwrap());
    prog
}

fn creature_with_keywords(
    cost: Option<ManaCost>,
    power: i64,
    toughness: i64,
    keywords: &[KeywordAbility],
    label: &str,
) -> Program {
    let mut prog = Program::creature(cost, power.into(), toughness.into(), BTreeSet::new());
    for &kw in keywords {
        prog.printed_keywords.insert(kw);
    }
    named(prog, label)
}

fn scheduled(cards: Vec<SeedCard>, step: Step) -> GameState {
    let vocab = test_vocab();
    let order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let seed = GameSeed::with_uniform_life(
        vec![SEAT_A, SEAT_B],
        SEAT_A,
        cards,
        order,
        vec![],
        20.into(),
        CombatRules::UnrestrictedFreeForAll,
        Arc::clone(&vocab),
        Arc::new(NameRules::literal_names()),
    );
    let ctx = GameContext::new(
        "decision-session-test".into(),
        vocab.rules_revision().to_owned(),
        "test-catalogue".into(),
        "test-programs".into(),
        "test-profile".into(),
        vocab.id(),
        NameRules::literal_names().id(),
    )
    .expect("valid game context");
    GameState::initialize_scheduled(GameId(7), ctx, seed, TurnStart { number: 2, step })
        .expect("init scheduled game")
        .into_state()
}

fn seed(id: u64, owner: SeatId, destination: ObjectDestination, program: Program) -> SeedCard {
    SeedCard {
        card: CardId(id),
        owner,
        destination,
        program,
    }
}

fn obj_id(state: &GameState, card: u64) -> ObjectId {
    state
        .execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .expect("card identity")
}

fn gain_life_body(n: i64) -> ExecutableBody {
    ExecutableBody::new(
        BodyTarget::None,
        vec![Instruction::AdjustLife(Box::new(AdjustLifeSpec::gain(
            PlayerSelector::Resolving(ResolvingPlayer::Controller),
            ValueExpr::Literal(n.into()),
        )))],
    )
}

fn restricted_mana_source(
    mana: BTreeMap<ManaType, spellwake_contracts::RulesInteger>,
    restriction: ManaRestriction,
) -> Program {
    let mut rock = named(Program::artifact(None, vec![]), "Restricted Rock");
    rock.mana.push(ManaAbility {
        id: ManaAbilityId(1),
        output: ManaOutput::Modified {
            output: Box::new(ManaOutput::Fixed(mana)),
            modifier: ManaOutputModifier::Restrict(ManaOutputRestriction::Fixed(restriction)),
        },
    });
    rock
}

fn activate_mana_ability(
    state: &GameState,
    actor: SeatId,
    source: ObjectId,
    ability: ManaAbilityRef,
) -> GameState {
    state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor,
            command: GameCommand::ActivateMana { source, ability },
        })
        .expect("activate mana ability")
        .into_state()
}

fn pass_to_decision(mut state: GameState) -> GameState {
    for _ in 0..16 {
        if state.pending_decision().is_some() {
            return state;
        }
        let crate::stack_window::WindowPhase::Priority(crate::priority::PriorityPhase::Ready {
            holder,
        }) = state.execution().window().phase()
        else {
            panic!("expected priority while advancing to decision");
        };
        state = state
            .advance(GameInput {
                basis: state.basis().clone(),
                actor: holder,
                command: GameCommand::Pass,
            })
            .expect("pass")
            .into_state();
    }
    panic!("did not reach pending decision within 16 passes");
}

#[test]
fn pre_stack_restricted_mana_min_mana_value_and_x_compatibility() {
    // Restricted {G} spendable only on spells with mana value >= 5 (or containing X).
    let rock = restricted_mana_source(
        BTreeMap::from([(ManaType::Green, 1.into())]),
        ManaRestriction::SpellWithMinManaValueOrX(5),
    );
    let big_spell = named(
        Program::sorcery(
            ManaCost {
                generic: 4.into(),
                required: BTreeMap::from([(ManaType::Green, 1.into())]),
            },
            gain_life_body(5),
        ),
        "Big Five MV",
    );
    let small_spell = named(
        Program::sorcery(
            ManaCost {
                generic: 2.into(),
                required: BTreeMap::from([(ManaType::Green, 1.into())]),
            },
            gain_life_body(2),
        ),
        "Small Three MV",
    );
    let mut x_spell = named(
        Program::sorcery(
            ManaCost {
                generic: 0.into(),
                required: BTreeMap::from([(ManaType::Green, 1.into())]),
            },
            gain_life_body(1),
        ),
        "Variable X Spell",
    );
    x_spell.x_mana_symbols = 1;

    // Seed: restricted rock + 4 generic colorless lands (Wastes) so the ONLY green mana
    // available is the restricted {G} lot in pool!
    let wastes = || {
        let mut land = named(Program::land(BTreeSet::new(), vec![]), "Wastes");
        land.mana.push(ManaAbility {
            id: ManaAbilityId(1),
            output: ManaOutput::Fixed(BTreeMap::from([(ManaType::Colourless, 1.into())])),
        });
        land
    };
    let board_a = ObjectDestination::Battlefield { controller: SEAT_A };
    let initial = scheduled(
        vec![
            seed(1, SEAT_A, board_a, rock),
            seed(2, SEAT_A, board_a, wastes()),
            seed(3, SEAT_A, board_a, wastes()),
            seed(4, SEAT_A, board_a, wastes()),
            seed(5, SEAT_A, board_a, wastes()),
            seed(6, SEAT_A, ObjectDestination::Hand, big_spell),
            seed(7, SEAT_A, ObjectDestination::Hand, small_spell),
            seed(8, SEAT_A, ObjectDestination::Hand, x_spell),
        ],
        Step::PrecombatMain,
    );
    let state = activate_mana_ability(
        &initial,
        SEAT_A,
        obj_id(&initial, 1),
        ManaAbilityRef::Printed(ManaAbilityId(1)),
    );

    let session = DecisionSession::new(&state, SEAT_A);
    let surface = session.query_priority().expect("query priority");
    let big_id = obj_id(&state, 6);
    let small_id = obj_id(&state, 7);
    let x_id = obj_id(&state, 8);

    assert!(
        surface.castable_hand.contains(&big_id),
        "MV 5 spell must be castable pre-stack using SpellWithMinManaValueOrX(5) restricted green mana"
    );
    assert!(
        !surface.castable_hand.contains(&small_id),
        "MV 3 spell must NOT be castable using SpellWithMinManaValueOrX(5) restricted green mana"
    );
    assert!(
        surface.castable_hand.contains(&x_id),
        "X spell must be castable pre-stack using SpellWithMinManaValueOrX(5) restricted green mana"
    );
}

#[test]
fn pre_stack_face_down_restricted_mana_compatibility() {
    // Rock A produces {C}{C}{C} restricted strictly to FaceDown casts (`SpellCastMode::FaceDown`).
    let face_down_pred = ManaSpendPredicate {
        spell_clauses: vec![SpellManaClause {
            cast_mode: Some(SpellCastMode::FaceDown),
            ..Default::default()
        }],
        ..Default::default()
    };
    let face_down_rock = restricted_mana_source(
        BTreeMap::from([(ManaType::Colourless, 3.into())]),
        ManaRestriction::Predicate(face_down_pred),
    );
    // Rock B produces {C}{C}{C} restricted to `CostContainingX` (incompatible with FaceDown).
    let x_only_rock = restricted_mana_source(
        BTreeMap::from([(ManaType::Colourless, 3.into())]),
        ManaRestriction::CostContainingX,
    );
    let mut morph_creature = creature_with_keywords(
        Some(ManaCost {
            generic: 0.into(),
            required: BTreeMap::from([(ManaType::Blue, 1.into())]),
        }),
        2,
        2,
        &[],
        "Morph Scout",
    );
    morph_creature
        .face_up_abilities
        .push(FaceUpAbility::Morph(ManaCost {
            generic: 1.into(),
            required: BTreeMap::new(),
        }));
    morph_creature.x_mana_symbols = 1; // Face-up has X, but face-down CR 708.2a has NO X!

    let board_a = ObjectDestination::Battlefield { controller: SEAT_A };
    // Case 1: FaceDown-restricted {C}{C}{C} in pool -> CastFaceDown MUST be offered!
    let s1 = scheduled(
        vec![
            seed(1, SEAT_A, board_a, face_down_rock),
            seed(2, SEAT_A, ObjectDestination::Hand, morph_creature.clone()),
        ],
        Step::PrecombatMain,
    );
    let s1 = activate_mana_ability(
        &s1,
        SEAT_A,
        obj_id(&s1, 1),
        ManaAbilityRef::Printed(ManaAbilityId(1)),
    );
    let surf1 = DecisionSession::new(&s1, SEAT_A)
        .query_priority()
        .expect("query priority with face-down restricted mana");
    assert!(
        surf1.action_offers.iter().any(|o| matches!(
            o.command,
            GameCommand::CastFaceDown {
                kind: FaceDownKind::Morph,
                ..
            }
        )),
        "CastFaceDown must accept SpellCastMode::FaceDown restricted mana pre-stack"
    );

    // Case 2: CostContainingX {C}{C}{C} in pool -> CastFaceDown MUST NOT be offered!
    let s2 = scheduled(
        vec![
            seed(1, SEAT_A, board_a, x_only_rock),
            seed(2, SEAT_A, ObjectDestination::Hand, morph_creature),
        ],
        Step::PrecombatMain,
    );
    let s2 = activate_mana_ability(
        &s2,
        SEAT_A,
        obj_id(&s2, 1),
        ManaAbilityRef::Printed(ManaAbilityId(1)),
    );
    let surf2 = DecisionSession::new(&s2, SEAT_A)
        .query_priority()
        .expect("query priority with CostContainingX restricted mana");
    assert!(
        !surf2
            .action_offers
            .iter()
            .any(|o| matches!(o.command, GameCommand::CastFaceDown { .. })),
        "Face-down spell has no X in cost (CR 708.2a) and must reject CostContainingX restricted mana"
    );
}

#[test]
fn domain_2_resolution_cast_query() {
    // Cascade spell (MV 2) cascades into a 1-MV sorcery from library, opening a mid-resolution
    // `ExileCastOffer` queried via `DecisionSession::query()` -> `LegalActionQuery::ResolutionCast`.
    let mut cascade_spell = named(
        Program::sorcery(
            ManaCost {
                generic: 1.into(),
                required: BTreeMap::from([(ManaType::Green, 1.into())]),
            },
            gain_life_body(1),
        ),
        "Cascade Surge",
    );
    cascade_spell
        .triggered
        .push(TriggeredAbility::cascade(TriggeredAbilityId(1)));
    let hit_spell = named(
        Program::sorcery(
            ManaCost {
                generic: 0.into(),
                required: BTreeMap::from([(ManaType::Green, 1.into())]),
            },
            gain_life_body(3),
        ),
        "Cheap Cascade Hit",
    );
    let forest = || Program::land(BTreeSet::from([LandType::Forest]), vec![]);
    let board_a = ObjectDestination::Battlefield { controller: SEAT_A };
    let mut state = scheduled(
        vec![
            seed(1, SEAT_A, board_a, forest()),
            seed(2, SEAT_A, board_a, forest()),
            seed(3, SEAT_A, board_a, forest()),
            seed(4, SEAT_A, ObjectDestination::Hand, cascade_spell),
            seed(5, SEAT_A, ObjectDestination::LibraryTop, hit_spell),
        ],
        Step::PrecombatMain,
    );
    // Tap two Forests and cast the Cascade spell.
    state = activate_mana_ability(
        &state,
        SEAT_A,
        obj_id(&state, 1),
        ManaAbilityRef::BasicLand(BasicLandType::Forest),
    );
    state = activate_mana_ability(
        &state,
        SEAT_A,
        obj_id(&state, 2),
        ManaAbilityRef::BasicLand(BasicLandType::Forest),
    );
    state = state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::CastUntargeted {
                spell: obj_id(&state, 4),
                payment: Some(crate::mana::ManaPayment {
                    from_lots: BTreeMap::new(),
                    spend: vec![crate::mana::ManaSpend {
                        mana_type: ManaType::Green,
                        amount: 2.into(),
                    }],
                }),
            },
        })
        .expect("cast cascade spell")
        .into_state();
    // Pass priority twice to resolve the Cascade trigger -> pending ExileCastOffer!
    for actor in [SEAT_A, SEAT_B] {
        state = state
            .advance(GameInput {
                basis: state.basis().clone(),
                actor,
                command: GameCommand::Pass,
            })
            .expect("pass to resolve cascade trigger")
            .into_state();
    }

    let session = DecisionSession::new(&state, SEAT_A);
    let LegalActionQuery::ResolutionCast(rc) = session.query().expect("query resolution cast")
    else {
        panic!(
            "expected LegalActionQuery::ResolutionCast during cascade, got pending {:?}",
            state.pending_decision()
        );
    };
    assert_eq!(rc.chooser, SEAT_A);
    assert_eq!(rc.offer.spell, obj_id(&state, 5));
    // The third untouched Forest must appear as an authoritative pre-cast mana option!
    let third_forest = obj_id(&state, 3);
    assert!(
        rc.mana_options.iter().any(|opt| opt.source == third_forest),
        "ResolutionCastQuery must expose untapped Forest as a pre-cast mana option"
    );
}

#[test]
fn domain_3_combat_declaration_and_damage_structured_queries() {
    // 1a. Mandatory attacker (no tax -> CR 508.1d requires attacking): empty declaration
    // must report `requires_declaration == true` and `AttackRequirementUnsatisfied`.
    let mut must_attacker =
        creature_with_keywords(None, 3, 3, &[KeywordAbility::Haste], "Reckless Scout");
    must_attacker.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
        id: StaticAbilityId(1),
        selector: PermanentSelector {
            controller: ControllerSelector::SourceItself,
            ..Default::default()
        },
        parts: StaticParts(vec![StaticPart::BlockingRestriction(
            BlockingRestriction::MustAttackEachCombatIfAble,
        )]),
    }));
    let normal_attacker = creature_with_keywords(
        None,
        5,
        5,
        &[KeywordAbility::Haste, KeywordAbility::Trample],
        "Trampling Beast",
    );
    let menace_attacker = creature_with_keywords(
        None,
        3,
        2,
        &[KeywordAbility::Haste, KeywordAbility::Menace],
        "Menace Raider",
    );
    let mut tax_enchant = named(Program::enchantment(None), "Attack Tax Pillar");
    tax_enchant.continuous = Some(Box::new(StaticContinuousAbility::Battlefield {
        id: StaticAbilityId(2),
        selector: PermanentSelector {
            required_types: BTreeSet::from([CardType::Creature]),
            ..Default::default()
        },
        parts: StaticParts(vec![StaticPart::CombatDeclarationTax(Box::new(
            CombatDeclarationTax {
                applies_to_attack: true,
                applies_to_block: false,
                opposing_filter: None,
                taxes_blockers_of_self: false,
                defender_scope: CombatTaxDefenderScope::TaxControllerOnly,
                generic_mana: Some(ValueExpr::Literal(2.into())),
                life: None,
                extra_cost: None,
                tax_controller: None,
                tax_source: None,
            },
        ))]),
    }));
    let defender_a = creature_with_keywords(None, 2, 2, &[], "Bear A");
    let defender_b = creature_with_keywords(None, 2, 2, &[], "Bear B");
    let board_a = ObjectDestination::Battlefield { controller: SEAT_A };
    let board_b = ObjectDestination::Battlefield { controller: SEAT_B };

    let untaxed_must_state = pass_to_decision(scheduled(
        vec![seed(1, SEAT_A, board_a, must_attacker.clone())],
        Step::BeginningCombat,
    ));
    let must_id = obj_id(&untaxed_must_state, 1);
    let must_session = DecisionSession::new(&untaxed_must_state, SEAT_A);
    let LegalActionQuery::CombatDeclaration(empty_eval) =
        must_session.query().expect("query mandatory combat")
    else {
        panic!("expected CombatDeclaration query");
    };
    assert_eq!(empty_eval.kind, CombatDeclarationKind::Attackers);
    assert!(empty_eval.requires_declaration);
    assert!(!empty_eval.can_submit);
    assert!(
        empty_eval
            .legal_attackers
            .iter()
            .any(|a| a.attacker == must_id && a.required)
    );
    assert!(
        empty_eval
            .reasons
            .contains(&CombatDeclarationReason::AttackRequirementUnsatisfied)
    );

    // 1b. Propaganda-style {2} attack tax + invalid banding.
    let atk_state = pass_to_decision(scheduled(
        vec![
            seed(1, SEAT_A, board_a, must_attacker),
            seed(2, SEAT_A, board_a, normal_attacker),
            seed(3, SEAT_A, board_a, menace_attacker),
            seed(4, SEAT_B, board_b, tax_enchant),
            seed(5, SEAT_B, board_b, defender_a),
            seed(6, SEAT_B, board_b, defender_b),
            seed(
                7,
                SEAT_A,
                board_a,
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            ),
            seed(
                8,
                SEAT_A,
                board_a,
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            ),
            seed(
                9,
                SEAT_A,
                board_a,
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            ),
            seed(
                10,
                SEAT_A,
                board_a,
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            ),
            seed(
                11,
                SEAT_A,
                board_a,
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            ),
            seed(
                12,
                SEAT_A,
                board_a,
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            ),
        ],
        Step::BeginningCombat,
    ));
    let c1 = obj_id(&atk_state, 1);
    let c2 = obj_id(&atk_state, 2);
    let c3 = obj_id(&atk_state, 3);
    let session = DecisionSession::new(&atk_state, SEAT_A);
    // Per CR 508.1d, a player is never forced to pay an attack tax to satisfy an attack requirement.
    let taxed_empty = session
        .query_combat_declaration(None)
        .expect("query taxed empty combat")
        .expect("combat eval");
    assert!(!taxed_empty.requires_declaration);
    assert!(taxed_empty.can_submit);

    // Illegal band (two non-banding creatures) must report BandInvalid.
    let bad_band = session
        .query_combat_declaration(Some(CombatDeclarationDraft::Attackers {
            assignments: &[
                AttackDeclaration {
                    attacker: c1,
                    defender: SEAT_B,
                    defending_planeswalker: None,
                },
                AttackDeclaration {
                    attacker: c2,
                    defender: SEAT_B,
                    defending_planeswalker: None,
                },
            ],
            bands: &[vec![c1, c2]],
        }))
        .expect("query bad band")
        .expect("combat eval");
    assert!(!bad_band.can_submit);
    assert!(
        bad_band
            .banding
            .as_ref()
            .is_some_and(|b| !b.valid && b.invalid_bands == vec![0])
    );
    assert!(
        bad_band
            .reasons
            .contains(&CombatDeclarationReason::BandInvalid { band_index: 0 })
    );
    assert_eq!(bad_band.taxes.generic, 4.into());

    // Valid attack declaration (c1, c2, c3 -> SEAT_B) with no bands -> taxes = 6, can_submit = true.
    let all_attacks = vec![
        AttackDeclaration {
            attacker: c1,
            defender: SEAT_B,
            defending_planeswalker: None,
        },
        AttackDeclaration {
            attacker: c2,
            defender: SEAT_B,
            defending_planeswalker: None,
        },
        AttackDeclaration {
            attacker: c3,
            defender: SEAT_B,
            defending_planeswalker: None,
        },
    ];
    let ok_atk = session
        .query_combat_declaration(Some(CombatDeclarationDraft::Attackers {
            assignments: &all_attacks,
            bands: &[],
        }))
        .expect("query valid attack")
        .expect("combat eval");
    assert!(ok_atk.can_submit);
    assert_eq!(ok_atk.taxes.generic, 6.into());

    // 2. Blockers: Menace deficit with 1 blocker vs satisfied with 2 blockers + Trample damage!
    let mut state = pass_to_decision(scheduled(
        vec![
            seed(
                1,
                SEAT_A,
                board_a,
                creature_with_keywords(
                    None,
                    5,
                    5,
                    &[KeywordAbility::Haste, KeywordAbility::Trample],
                    "Trampler",
                ),
            ),
            seed(
                2,
                SEAT_A,
                board_a,
                creature_with_keywords(
                    None,
                    3,
                    2,
                    &[KeywordAbility::Haste, KeywordAbility::Menace],
                    "Menacer",
                ),
            ),
            seed(
                3,
                SEAT_B,
                board_b,
                creature_with_keywords(None, 2, 2, &[], "Blocker 1"),
            ),
            seed(
                4,
                SEAT_B,
                board_b,
                creature_with_keywords(None, 2, 2, &[], "Blocker 2"),
            ),
            seed(
                5,
                SEAT_B,
                board_b,
                creature_with_keywords(None, 2, 2, &[], "Blocker 3"),
            ),
        ],
        Step::BeginningCombat,
    ));
    let trample_id = obj_id(&state, 1);
    let menace_id = obj_id(&state, 2);
    let b1 = obj_id(&state, 3);
    let b2 = obj_id(&state, 4);
    let b3 = obj_id(&state, 5);
    let dec = state.pending_decision().expect("attackers decision").id();
    state = state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor: SEAT_A,
            command: GameCommand::Reply {
                decision: dec,
                choice: DecisionReply::DeclareAttackers(vec![
                    AttackDeclaration {
                        attacker: trample_id,
                        defender: SEAT_B,
                        defending_planeswalker: None,
                    },
                    AttackDeclaration {
                        attacker: menace_id,
                        defender: SEAT_B,
                        defending_planeswalker: None,
                    },
                ]),
            },
        })
        .expect("declare attackers")
        .into_state();
    // Pass priority twice to reach DeclareBlockers.
    for actor in [SEAT_A, SEAT_B] {
        state = state
            .advance(GameInput {
                basis: state.basis().clone(),
                actor,
                command: GameCommand::Pass,
            })
            .expect("pass")
            .into_state();
    }
    let blk_session = DecisionSession::new(&state, SEAT_B);
    let bad_menace = blk_session
        .query_combat_declaration(Some(CombatDeclarationDraft::Blockers {
            assignments: &[BlockDeclaration {
                blocker: b1,
                attacker: menace_id,
            }],
        }))
        .expect("query menace deficit")
        .expect("blockers eval");
    assert!(!bad_menace.can_submit);
    assert_eq!(bad_menace.menace_deficits.len(), 1);
    assert_eq!(bad_menace.menace_deficits[0].attacker, menace_id);
    assert_eq!(bad_menace.menace_deficits[0].missing, 1);
    assert!(bad_menace.reasons.iter().any(|r| matches!(
        r,
        CombatDeclarationReason::MenaceDeficit { attacker, required: 2, assigned: 1 } if *attacker == menace_id
    )));

    // Block Menacer with b1+b2 AND block Trampler with b3 to test combat damage & trample allocation.
    let blk_dec = state.pending_decision().expect("blockers decision").id();
    state = state
        .advance(GameInput {
            basis: state.basis().clone(),
            actor: SEAT_B,
            command: GameCommand::Reply {
                decision: blk_dec,
                choice: DecisionReply::DeclareBlockers(vec![
                    BlockDeclaration {
                        blocker: b1,
                        attacker: menace_id,
                    },
                    BlockDeclaration {
                        blocker: b2,
                        attacker: menace_id,
                    },
                    BlockDeclaration {
                        blocker: b3,
                        attacker: trample_id,
                    },
                ]),
            },
        })
        .expect("declare blockers")
        .into_state();
    for actor in [SEAT_A, SEAT_B] {
        state = state
            .advance(GameInput {
                basis: state.basis().clone(),
                actor,
                command: GameCommand::Pass,
            })
            .expect("pass to combat damage")
            .into_state();
    }
    let dmg_session = DecisionSession::new(&state, SEAT_A);
    let under_lethal = dmg_session
        .query_combat_damage(Some(&[
            CombatDamageAssignment {
                source: trample_id,
                target: DamageRecipient::Creature(b3),
                amount: 1.into(),
            },
            CombatDamageAssignment {
                source: trample_id,
                target: DamageRecipient::Player(SEAT_B),
                amount: 4.into(),
            },
            CombatDamageAssignment {
                source: menace_id,
                target: DamageRecipient::Creature(b1),
                amount: 3.into(),
            },
        ]))
        .expect("combat damage query")
        .expect("active combat damage");
    let under_check = under_lethal.draft.as_ref().expect("draft validation");
    assert!(!under_check.can_submit);
    assert!(
        under_check
            .trample_deficits
            .iter()
            .any(|d| d.source == trample_id && d.blocker == b3)
    );

    let legal_trample = dmg_session
        .query_combat_damage(Some(&[
            CombatDamageAssignment {
                source: trample_id,
                target: DamageRecipient::Creature(b3),
                amount: 2.into(),
            },
            CombatDamageAssignment {
                source: trample_id,
                target: DamageRecipient::Player(SEAT_B),
                amount: 3.into(),
            },
            CombatDamageAssignment {
                source: menace_id,
                target: DamageRecipient::Creature(b1),
                amount: 3.into(),
            },
        ]))
        .expect("combat damage query")
        .expect("active combat damage");
    assert!(legal_trample.draft.as_ref().is_some_and(|d| d.can_submit));
}

#[test]
fn domain_4_object_payment_step_and_mana_input_step_queries() {
    // 1. Multi-step object payment (`object_payment`): bipartite-completion-preserving next candidates.
    let mut filter_land = named(Program::land(BTreeSet::new(), vec![]), "Filter Land");
    filter_land.mana.push(ManaAbility {
        id: ManaAbilityId(1),
        output: ManaOutput::Modified {
            output: Box::new(ManaOutput::ChooseColor {
                amount: 2.into(),
                colors: BTreeSet::from([ManaType::White, ManaType::Blue]),
            }),
            modifier: ManaOutputModifier::PayMana(ManaCost {
                generic: 1.into(),
                required: BTreeMap::new(),
            }),
        },
    });
    let board_a = ObjectDestination::Battlefield { controller: SEAT_A };
    let initial = scheduled(
        vec![
            seed(1, SEAT_A, board_a, filter_land),
            seed(
                2,
                SEAT_A,
                board_a,
                Program::land(BTreeSet::from([LandType::Forest]), vec![]),
            ),
            seed(
                3,
                SEAT_A,
                board_a,
                creature_with_keywords(None, 1, 1, &[], "Token A"),
            ),
            seed(
                4,
                SEAT_A,
                board_a,
                creature_with_keywords(None, 1, 1, &[], "Token B"),
            ),
        ],
        Step::PrecombatMain,
    );
    let obj_a = obj_id(&initial, 3);
    let obj_b = obj_id(&initial, 4);
    let session = DecisionSession::new(&initial, SEAT_A);

    // Step 0: Sacrifice 1 from [A, B], Step 1: Sacrifice 1 from [A] -> MUST only allow B first!
    let sac_steps = vec![
        ObjectCostStep {
            kind: ObjectCostKind::Sacrifice,
            count: 1,
            candidates: vec![obj_a, obj_b],
        },
        ObjectCostStep {
            kind: ObjectCostKind::Sacrifice,
            count: 1,
            candidates: vec![obj_a],
        },
    ];
    let q0 = session.query_object_payment_step(&sac_steps, &[]);
    assert!(!q0.complete);
    assert!(!q0.can_submit);
    assert_eq!(q0.current_step_index, Some(0));
    assert_eq!(q0.total_remaining, 2);
    assert_eq!(q0.legal_next_candidates, vec![obj_b]);

    let q1 = session.query_object_payment_step(&sac_steps, &[obj_b]);
    assert!(!q1.complete);
    assert_eq!(q1.current_step_index, Some(1));
    assert_eq!(q1.legal_next_candidates, vec![obj_a]);

    let q2 = session.query_object_payment_step(&sac_steps, &[obj_b, obj_a]);
    assert!(q2.complete);
    assert!(q2.can_submit);
    assert_eq!(q2.total_remaining, 0);

    // Step 0: Reveal 1 from [A, B], Step 1: Sacrifice 1 from [A] -> Reveal does NOT consume A!
    let reveal_steps = vec![
        ObjectCostStep {
            kind: ObjectCostKind::Reveal,
            count: 1,
            candidates: vec![obj_a, obj_b],
        },
        ObjectCostStep {
            kind: ObjectCostKind::Sacrifice,
            count: 1,
            candidates: vec![obj_a],
        },
    ];
    let qr0 = session.query_object_payment_step(&reveal_steps, &[]);
    assert_eq!(qr0.legal_next_candidates, vec![obj_a, obj_b]);

    // 2. Mana-input step query on Filter Land ({1} -> {W}/{U} x2) with {G} floated in pool.
    let funded = activate_mana_ability(
        &initial,
        SEAT_A,
        obj_id(&initial, 2),
        ManaAbilityRef::BasicLand(BasicLandType::Forest),
    );
    let fl_id = obj_id(&funded, 1);
    let fl_ab = ManaAbilityRef::Printed(ManaAbilityId(1));
    let funded_session = DecisionSession::new(&funded, SEAT_A);
    let empty_step = funded_session
        .query_mana_input_step(fl_id, fl_ab, &BTreeMap::new(), &[], None)
        .expect("mana input step query")
        .expect("filter land has mana input cost");
    assert!(!empty_step.can_submit);
    assert_eq!(empty_step.remaining_total, 1.into());

    let paid_step = funded_session
        .query_mana_input_step(
            fl_id,
            fl_ab,
            &BTreeMap::from([(ManaType::Green, 1.into())]),
            &[],
            None,
        )
        .expect("mana input step query")
        .expect("filter land paid");
    assert!(paid_step.can_submit);
    assert_eq!(paid_step.remaining_total, 0.into());
}
