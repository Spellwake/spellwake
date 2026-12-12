//! Live `GameState` E2E regression suite for Wave 2 systemic semantic fixes across
//! `oracle_compiler`, `card_programs`, and `engine`:
//!
//! - Cluster A (`ability_source` context in activated-ability & `FixedTargetClause` target validation):
//!   - `Sisters of Stone Death` (`BlockingOrBlockedBySource` accepts active blocker, rejects non-blocker)
//!   - `Plasma Caster` (`BlockingAttachedHost` accepts blocker of equipped creature, rejects non-blocker)
//!   - `Kindred Boon` (`MATCHES_SOURCE_ENTRY_TYPE` accepts creature of chosen type, rejects other types)
//!   - `Stiltzkin, Moogle Merchant` (`FixedTargetClause` `OtherThanAbilitySource` rejects self, donates other permanent)
//! - Cluster B (Alternative-cost `PaidAlternative` check & `own_turn_only` static alt costs):
//!   - `Baleful Mastery` (normal `{3}{B}` cast does not draw opponent a card; `{1}{B}` alt cost does)
//!   - `Demon of Fate's Design` (pay-life alt cost rejected on opponent's turn, allowed on controller's turn)
//! - Cluster C (Resolving `CardSpell` copy interactive target change):
//!   - `Chain Lightning` (paying `{R}{R}` and copying yields `RuleFrame::CopyTargets` and retargets copy)
//! - Cluster D (`CreateCopy` post-copy follow-ups & conditional absorption):
//!   - `Flameshadow Conjuring` (paying `{R}` grants haste & end-step exile ONLY to token copy; declining `{R}` leaves original untouched)
//!   - `Sun-Blessed Guardian // Furnace-Blessed Conqueror` (attack trigger puts +1/+1 counters on and sacrifices token copy, not original)
//! - Cluster E (Battlefield `CantBeCountered` static rules for spells & abilities):
//!   - `Spider-Punk` (counterable on stack; on battlefield prevents countering both spells and abilities)
//!   - `Thryx, the Sudden Storm` (counterable on stack; on battlefield protects MV >= 5 spells and not MV 2 spells)

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    characteristics::KeywordAbility,
    combat::{AttackDeclaration, BlockDeclaration, CombatRules},
    effects::{
        CopyTargetChoice, CounterKind, DecisionReply, OptionalEffectChoice, ResolutionPaymentReply,
        SeedCard,
    },
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    land::{BasicLandType, EntryChoice},
    mana::{
        CastingPayment, FloatingMana, ManaAbilityRef, ManaCost, ManaPayment, ManaSpend, ManaType,
    },
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);

fn with_large_stack(f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn thread");
    handle.join().expect("thread join");
}

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Bear",
        "Cleric",
        "Demon",
        "Elemental",
        "Elf",
        "Giant",
        "Gorgon",
        "Hero",
        "Human",
        "Moogle",
        "Phyrexian",
        "Spider",
        "Warrior",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("systemic-semantic-wave2".into(), [42u8; 32], members)
            .expect("vocab"),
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
        oracle_id: Some("00000000-0000-0000-0000-000000000042".to_string()),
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
        program_evidence: "systemic-semantic-wave2",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
}

type FaceSpec<'a> = (
    &'a str,
    &'a str,
    Option<&'a str>,
    Option<(&'a str, &'a str)>,
    &'a str,
);

fn compile_two_face(
    vocab: &CreatureTypeVocabulary,
    full_name: &str,
    layout: &str,
    f0: FaceSpec<'_>,
    f1: FaceSpec<'_>,
) -> Program {
    let card = InventoryCard {
        scryfall_id: "00000000-0000-0000-0000-000000000000".to_string(),
        oracle_id: Some("00000000-0000-0000-0000-000000000043".to_string()),
        name: full_name.to_string(),
        layout: layout.to_string(),
        faces: vec![
            CatalogFace {
                name: f0.0.to_string(),
                type_line: Some(f0.1.to_string()),
                mana_cost: f0.2.map(str::to_string),
                power: f0.3.map(|(p, _)| p.to_string()),
                toughness: f0.3.map(|(_, t)| t.to_string()),
                oracle_text: Some(f0.4.to_string()),
                color_indicator: None,
            },
            CatalogFace {
                name: f1.0.to_string(),
                type_line: Some(f1.1.to_string()),
                mana_cost: f1.2.map(str::to_string),
                power: f1.3.map(|(p, _)| p.to_string()),
                toughness: f1.3.map(|(_, t)| t.to_string()),
                oracle_text: Some(f1.4.to_string()),
                color_indicator: None,
            },
        ],
        legalities: BTreeMap::new(),
        eligible_formats: Vec::new(),
        required_by_base_formats: true,
        program_evidence: "systemic-semantic-wave2",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {full_name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {full_name}: {e:?}"));
    program
}

// Test fixture helper keeps game-seed parameters explicit at each call site.
#[allow(clippy::too_many_arguments)]
fn start_game_with_setup(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    step: Step,
    life: i64,
    mut cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
    setup: impl FnOnce(&mut GameState) -> Result<(), spellwake_engine::game::GameError>,
) -> GameState {
    for (idx, &seat) in seats.iter().enumerate() {
        for i in 0..25 {
            cards.push(SeedCard {
                card: CardId(10_000 * (idx as u64 + 1) + i as u64),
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
        "systemic-semantic-wave2".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "systemic-semantic-wave2-v1".into(),
        "systemic-semantic-wave2".into(),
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
        life.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled_with_setup(
        GameId(9500),
        context,
        seed,
        TurnStart { number: 1, step },
        |game| {
            for &seat in &seats {
                game.seed_turn_start_control(seat)?;
            }
            setup(game)
        },
    )
    .expect("initialize game")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 32]))
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    step: Step,
    life: i64,
    cards: Vec<SeedCard>,
    mana: &[(SeatId, ManaType, i64)],
) -> GameState {
    start_game_with_setup(vocab, seats, active, step, life, cards, mana, |_| Ok(()))
}

#[track_caller]
fn advance(game: GameState, actor: SeatId, command: GameCommand) -> GameState {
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

fn oid(game: &GameState, card: CardId) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(card)
        .unwrap_or_else(|| panic!("missing current identity for {card:?}"))
}

fn obj(game: &GameState, card: CardId) -> &GameObject {
    let id = oid(game, card);
    game.execution()
        .window()
        .cards()
        .get(id)
        .unwrap_or_else(|| panic!("missing object for {card:?}"))
}

fn hand_count(game: &GameState, seat: SeatId) -> usize {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|c| c.zone() == ObjectZone::Hand(seat))
        .count()
}

fn life_of(game: &GameState, seat: SeatId) -> RulesInteger {
    game.execution()
        .life_total(seat)
        .cloned()
        .expect("seat life")
}

fn holder(game: &GameState) -> SeatId {
    match game.execution().window().phase() {
        WindowPhase::Priority(PriorityPhase::Ready { holder }) => holder,
        other => panic!("expected priority ready, got {other:?}"),
    }
}

fn resolve_stack(mut game: GameState) -> GameState {
    for _ in 0..80 {
        if let Some(d) = game.pending_decision() {
            if let RuleFrame::TimestampOrder(order) = d.frame() {
                let did = d.id();
                let chooser = order.chooser();
                let members = order.members().iter().map(|m| m.member).collect();
                game = advance(
                    game,
                    chooser,
                    GameCommand::Reply {
                        decision: did,
                        choice: DecisionReply::TimestampOrder(members),
                    },
                );
                continue;
            }
            break;
        }
        if game.execution().window().entries().is_empty()
            && game.execution().window().resolving().is_none()
        {
            break;
        }
        let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            game.execution().window().phase()
        else {
            break;
        };
        game = advance(game, holder, GameCommand::Pass);
    }
    game
}

fn pass_until_decision_or_step(mut game: GameState, target_step: Step) -> GameState {
    for _ in 0..120 {
        if game.pending_decision().is_some() {
            return game;
        }
        if game.turn().expect("turn").position().step == target_step
            && game.execution().window().entries().is_empty()
        {
            return game;
        }
        let p = holder(&game);
        game = advance(game, p, GameCommand::Pass);
    }
    panic!(
        "failed to reach {target_step:?}; stuck at {:?}",
        game.turn().expect("turn").position().step
    );
}

fn grizzly_bears(vocab: &CreatureTypeVocabulary) -> Program {
    compile_card(
        vocab,
        "Grizzly Bears",
        "Creature \u{2014} Bear",
        Some("{1}{G}"),
        Some(("2", "2")),
        "",
    )
}

fn elvish_warrior(vocab: &CreatureTypeVocabulary) -> Program {
    compile_card(
        vocab,
        "Elvish Warrior",
        "Creature \u{2014} Elf Warrior",
        Some("{G}{G}"),
        Some(("2", "3")),
        "",
    )
}

fn counterspell(vocab: &CreatureTypeVocabulary) -> Program {
    compile_card(
        vocab,
        "Counterspell",
        "Instant",
        Some("{U}{U}"),
        None,
        "Counter target spell.",
    )
}

fn stifle(vocab: &CreatureTypeVocabulary) -> Program {
    compile_card(
        vocab,
        "Stifle",
        "Instant",
        Some("{U}"),
        None,
        "Counter target activated or triggered ability. (Mana abilities can't be targeted.)",
    )
}

// =========================================================================
// Cluster A: ability_source context in activated-ability & FixedTargetClause
// =========================================================================

#[test]
fn cluster_a_sisters_of_stone_death_exiles_blocking_creature() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let sisters = compile_card(
            &vocab,
            "Sisters of Stone Death",
            "Legendary Creature \u{2014} Gorgon",
            Some("{4}{B}{B}{G}{G}"),
            Some(("7", "5")),
            "{G}: Target creature blocks Sisters of Stone Death this turn if able.\n{B}{G}: Exile target creature blocking or blocked by Sisters of Stone Death.\n{2}{B}: Put a creature card exiled with Sisters of Stone Death onto the battlefield under your control.",
        );
        let exile_ab_id = sisters
            .activated
            .get(1)
            .expect("second activated ability")
            .id;

        let c_sisters = CardId(1);
        let c_blocker = CardId(2);
        let c_bystander = CardId(3);
        let c_swamp = CardId(4);
        let c_forest = CardId(5);

        let mut game = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::DeclareAttackers,
            20,
            vec![
                SeedCard {
                    card: c_sisters,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: sisters,
                },
                SeedCard {
                    card: c_blocker,
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: grizzly_bears(&vocab),
                },
                SeedCard {
                    card: c_bystander,
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: grizzly_bears(&vocab),
                },
                SeedCard {
                    card: c_swamp,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: compile_card(
                        &vocab,
                        "Swamp",
                        "Basic Land \u{2014} Swamp",
                        None,
                        None,
                        "({T}: Add {B}.)",
                    ),
                },
                SeedCard {
                    card: c_forest,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: compile_card(
                        &vocab,
                        "Forest",
                        "Basic Land \u{2014} Forest",
                        None,
                        None,
                        "({T}: Add {G}.)",
                    ),
                },
            ],
            &[],
        );

        let sisters_oid = oid(&game, c_sisters);
        let blocker_oid = oid(&game, c_blocker);
        let bystander_oid = oid(&game, c_bystander);
        let swamp_oid = oid(&game, c_swamp);
        let forest_oid = oid(&game, c_forest);

        // Declare Sisters attacking Bob.
        let d = game.pending_decision().expect("attackers decision");
        let did = d.id();
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: sisters_oid,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );
        // Pass through DeclareAttackers into DeclareBlockers.
        game = pass_until_decision_or_step(game, Step::DeclareBlockers);
        let d = game.pending_decision().expect("blockers decision");
        let did = d.id();
        game = advance(
            game,
            BOB,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                    blocker: blocker_oid,
                    attacker: sisters_oid,
                }]),
            },
        );

        // Tap Swamp and Forest in DeclareBlockers for {B}{G}.
        game = advance(
            game,
            ALICE,
            GameCommand::ActivateMana {
                source: swamp_oid,
                ability: ManaAbilityRef::BasicLand(BasicLandType::Swamp),
            },
        );
        game = advance(
            game,
            ALICE,
            GameCommand::ActivateMana {
                source: forest_oid,
                ability: ManaAbilityRef::BasicLand(BasicLandType::Forest),
            },
        );

        // Non-blocking bystander must be rejected as an illegal target.
        let bad = try_advance(
            &game,
            ALICE,
            GameCommand::ActivateAbility {
                source: sisters_oid,
                ability: exile_ab_id,
                target: TargetRef::Object(bystander_oid),
                payment: Some(mana_payment(&[(ManaType::Black, 1), (ManaType::Green, 1)])),
            },
        );
        assert!(
            bad.is_err(),
            "Sisters of Stone Death must reject non-blocking creature"
        );

        // Active blocker MUST be accepted and exiled!
        game = advance(
            game,
            ALICE,
            GameCommand::ActivateAbility {
                source: sisters_oid,
                ability: exile_ab_id,
                target: TargetRef::Object(blocker_oid),
                payment: Some(mana_payment(&[(ManaType::Black, 1), (ManaType::Green, 1)])),
            },
        );
        game = resolve_stack(game);
        assert_eq!(
            obj(&game, c_blocker).zone(),
            ObjectZone::Exile,
            "blocking creature must be exiled by Sisters of Stone Death"
        );
        assert_eq!(obj(&game, c_bystander).zone(), ObjectZone::Battlefield);
    });
}

#[test]
fn cluster_a_plasma_caster_targets_blocker_of_equipped_creature() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let plasma_caster = compile_card(
            &vocab,
            "Plasma Caster",
            "Artifact \u{2014} Equipment",
            Some("{1}{R}"),
            None,
            "Equipped creature gets +1/+1.\nWhenever equipped creature attacks, you get {E}{E} (two energy counters).\nPay {E}{E}: Choose target creature that's blocking equipped creature. Flip a coin. If you win the flip, exile the chosen creature. Otherwise, this Equipment deals 1 damage to it.\nEquip {2}",
        );
        // Find the Pay {E}{E} ability (zero mana cost) and the Equip {2} ability (2 generic mana).
        assert!(
            plasma_caster.activated.len() >= 2,
            "expected Pay {{E}}{{E}} and Equip abilities on Plasma Caster, got {}",
            plasma_caster.activated.len()
        );
        let energy_ab_id = plasma_caster
            .activated
            .iter()
            .find(|a| a.mana_cost == ManaCost::free())
            .expect("Pay {E}{E} ability")
            .id;
        let equip_ab_id = plasma_caster
            .activated
            .iter()
            .find(|a| a.mana_cost != ManaCost::free())
            .expect("Equip {2} ability")
            .id;

        let c_caster = CardId(10);
        let c_attacker = CardId(11);
        let c_blocker = CardId(12);
        let c_bystander = CardId(13);

        let mut game = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: c_caster,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: plasma_caster,
                },
                SeedCard {
                    card: c_attacker,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: grizzly_bears(&vocab),
                },
                SeedCard {
                    card: c_blocker,
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: elvish_warrior(&vocab),
                },
                SeedCard {
                    card: c_bystander,
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: elvish_warrior(&vocab),
                },
            ],
            &[(ALICE, ManaType::Red, 2)],
        );

        let caster_oid = oid(&game, c_caster);
        let attacker_oid = oid(&game, c_attacker);
        let blocker_oid = oid(&game, c_blocker);
        let bystander_oid = oid(&game, c_bystander);

        // Equip Plasma Caster onto Alice's Bear in PrecombatMain.
        game = advance(
            game,
            ALICE,
            GameCommand::ActivateAbility {
                source: caster_oid,
                ability: equip_ab_id,
                target: TargetRef::Object(attacker_oid),
                payment: Some(mana_payment(&[(ManaType::Red, 2)])),
            },
        );
        game = resolve_stack(game);

        // Proceed to DeclareAttackers and attack with the equipped Bear -> triggers {E}{E}!
        game = pass_until_decision_or_step(game, Step::DeclareAttackers);
        let d = game.pending_decision().expect("attackers decision");
        let did = d.id();
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: attacker_oid,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );
        // Resolve the {E}{E} attack trigger and proceed to DeclareBlockers.
        game = resolve_stack(game);
        game = pass_until_decision_or_step(game, Step::DeclareBlockers);
        let d = game.pending_decision().expect("blockers decision");
        let did = d.id();
        game = advance(
            game,
            BOB,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::DeclareBlockers(vec![BlockDeclaration {
                    blocker: blocker_oid,
                    attacker: attacker_oid,
                }]),
            },
        );

        // Targeting non-blocking bystander must fail.
        let bad = try_advance(
            &game,
            ALICE,
            GameCommand::ActivateAbility {
                source: caster_oid,
                ability: energy_ab_id,
                target: TargetRef::Object(bystander_oid),
                payment: None,
            },
        );
        assert!(
            bad.is_err(),
            "Plasma Caster must reject creature not blocking equipped creature"
        );

        // Targeting the blocker of equipped creature MUST succeed!
        game = advance(
            game,
            ALICE,
            GameCommand::ActivateAbility {
                source: caster_oid,
                ability: energy_ab_id,
                target: TargetRef::Object(blocker_oid),
                payment: None,
            },
        );
        game = resolve_stack(game);
        let blocker_exiled = obj(&game, c_blocker).zone() == ObjectZone::Exile;
        let blocker_damaged = game
            .execution()
            .battlefield_marked_damage(blocker_oid)
            .is_some_and(|dmg| dmg > RulesInteger::from(0));
        assert!(
            blocker_exiled || blocker_damaged,
            "Plasma Caster must either exile or damage the blocking creature"
        );
    });
}

#[test]
fn cluster_a_kindred_boon_targets_chosen_creature_type() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let kindred_boon = compile_card(
            &vocab,
            "Kindred Boon",
            "Enchantment",
            Some("{2}{W}{W}"),
            None,
            "As this enchantment enters, choose a creature type.\n{1}{W}: Put a divinity counter on target creature you control of the chosen type.\nEach creature you control with a divinity counter on it has indestructible.",
        );
        let boon_ab_id = kindred_boon
            .activated
            .first()
            .expect("Kindred Boon activated ability")
            .id;
        let bear_type = vocab.resolve_label("Bear").expect("Bear creature type");

        let c_boon = CardId(20);
        let c_bear = CardId(21);
        let c_elf = CardId(22);

        let mut game = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: c_boon,
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: kindred_boon,
                },
                SeedCard {
                    card: c_bear,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: grizzly_bears(&vocab),
                },
                SeedCard {
                    card: c_elf,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: elvish_warrior(&vocab),
                },
            ],
            &[(ALICE, ManaType::White, 8)],
        );

        let boon_hand = oid(&game, c_boon);
        let bear_oid = oid(&game, c_bear);
        let elf_oid = oid(&game, c_elf);

        game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: boon_hand,
                payment: Some(mana_payment(&[(ManaType::White, 4)])),
            },
        );
        game = resolve_stack(game);
        let d = game
            .pending_decision()
            .expect("as-enters creature type choice");
        let did = d.id();
        let reply = match d.frame() {
            RuleFrame::EntryChoice(_) => {
                DecisionReply::EntryChoice(EntryChoice::CreatureType(bear_type))
            }
            RuleFrame::CreatureType(_) => DecisionReply::CreatureType(bear_type),
            other => panic!("unexpected as-enters decision for Kindred Boon: {other:?}"),
        };
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: reply,
            },
        );
        game = resolve_stack(game);
        let boon_bf = oid(&game, c_boon);

        // Non-Bear Elf must be rejected.
        let bad = try_advance(
            &game,
            ALICE,
            GameCommand::ActivateAbility {
                source: boon_bf,
                ability: boon_ab_id,
                target: TargetRef::Object(elf_oid),
                payment: Some(mana_payment(&[(ManaType::White, 2)])),
            },
        );
        assert!(
            bad.is_err(),
            "Kindred Boon must reject creature that is not of the chosen type"
        );

        // Bear MUST be accepted, gain a divinity counter, and have Indestructible!
        game = advance(
            game,
            ALICE,
            GameCommand::ActivateAbility {
                source: boon_bf,
                ability: boon_ab_id,
                target: TargetRef::Object(bear_oid),
                payment: Some(mana_payment(&[(ManaType::White, 2)])),
            },
        );
        game = resolve_stack(game);
        let div_kind = CounterKind::from_oracle_label("divinity").expect("divinity counter");
        let div_count = game.execution().counters_of_kind(bear_oid, div_kind);
        assert_eq!(
            div_count,
            RulesInteger::from(1),
            "Bear must receive 1 divinity counter"
        );
        let eval = game.execution().evaluated_characteristics().expect("eval");
        let bear_state = eval.get(bear_oid).expect("bear characteristics");
        assert!(
            bear_state
                .keywords
                .contains(&KeywordAbility::Indestructible),
            "Bear with divinity counter must gain Indestructible"
        );
    });
}

#[test]
fn cluster_a_stiltzkin_rejects_self_and_donates_other_permanent() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let stiltzkin = compile_card(
            &vocab,
            "Stiltzkin, Moogle Merchant",
            "Legendary Creature \u{2014} Moogle",
            Some("{W}"),
            Some(("1", "2")),
            "Lifelink\n{2}, {T}: Target opponent gains control of another target permanent you control. If they do, you draw a card.",
        );
        let stiltzkin_ab_id = stiltzkin
            .activated
            .first()
            .expect("Stiltzkin activated ability")
            .id;

        let c_stiltzkin = CardId(30);
        let c_bear = CardId(31);

        let mut game = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: c_stiltzkin,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: stiltzkin,
                },
                SeedCard {
                    card: c_bear,
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: grizzly_bears(&vocab),
                },
            ],
            &[(ALICE, ManaType::White, 4)],
        );

        let stiltzkin_oid = oid(&game, c_stiltzkin);
        let bear_oid = oid(&game, c_bear);
        let initial_hand = hand_count(&game, ALICE);

        // Trying to donate Stiltzkin itself MUST be rejected (`another target permanent you control`).
        let bad = try_advance(
            &game,
            ALICE,
            GameCommand::ActivatePermanentTargets {
                source: stiltzkin_oid,
                ability: stiltzkin_ab_id,
                targets: vec![TargetRef::Player(BOB), TargetRef::Object(stiltzkin_oid)],
                payment: Some(mana_payment(&[(ManaType::White, 2)])),
            },
        );
        assert!(
            bad.is_err(),
            "Stiltzkin must reject targeting itself for 'another target permanent you control'"
        );

        // Donating Grizzly Bears to Bob MUST succeed and draw Alice 1 card.
        game = advance(
            game,
            ALICE,
            GameCommand::ActivatePermanentTargets {
                source: stiltzkin_oid,
                ability: stiltzkin_ab_id,
                targets: vec![TargetRef::Player(BOB), TargetRef::Object(bear_oid)],
                payment: Some(mana_payment(&[(ManaType::White, 2)])),
            },
        );
        game = resolve_stack(game);
        let eval = game.execution().evaluated_characteristics().expect("eval");
        let bear_controller = eval.get(bear_oid).and_then(|c| c.controller);
        assert_eq!(
            bear_controller,
            Some(BOB),
            "Bob must gain control of Grizzly Bears"
        );
        assert_eq!(
            hand_count(&game, ALICE),
            initial_hand + 1,
            "Alice must draw a card after Bob gains control"
        );
    });
}

// =========================================================================
// Cluster B: PaidAlternative vs normal cast & own_turn_only static alt cost
// =========================================================================

#[test]
fn cluster_b_baleful_mastery_normal_vs_alternative_cost() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let mastery_prog = || {
            compile_card(
                &vocab,
                "Baleful Mastery",
                "Instant",
                Some("{3}{B}"),
                None,
                "You may pay {1}{B} rather than pay this spell's mana cost.\nIf the {1}{B} cost was paid, an opponent draws a card.\nExile target creature or planeswalker.",
            )
        };

        // Case 1: Normal {3}{B} cast -> Bob must NOT draw a card.
        {
            let c_mastery = CardId(40);
            let c_bear = CardId(41);
            let mut game = start_game(
                vocab.clone(),
                vec![ALICE, BOB],
                ALICE,
                Step::PrecombatMain,
                20,
                vec![
                    SeedCard {
                        card: c_mastery,
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: mastery_prog(),
                    },
                    SeedCard {
                        card: c_bear,
                        owner: BOB,
                        destination: ObjectDestination::Battlefield { controller: BOB },
                        program: grizzly_bears(&vocab),
                    },
                ],
                &[(ALICE, ManaType::Black, 4)],
            );
            let mastery_oid = oid(&game, c_mastery);
            let bear_oid = oid(&game, c_bear);
            let bob_hand_before = hand_count(&game, BOB);

            game = advance(
                game,
                ALICE,
                GameCommand::CastWithResources {
                    spell: mastery_oid,
                    target: Some(TargetRef::Object(bear_oid)),
                    payment: CastingPayment {
                        mana: Some(mana_payment(&[(ManaType::Black, 4)])),
                        use_alternative: false,
                        ..CastingPayment::default()
                    },
                },
            );
            game = resolve_stack(game);
            assert_eq!(obj(&game, c_bear).zone(), ObjectZone::Exile);
            assert_eq!(
                hand_count(&game, BOB),
                bob_hand_before,
                "normal {{3}}{{B}} Baleful Mastery must NOT let an opponent draw a card"
            );
        }

        // Case 2: Alternative {1}{B} cast -> Bob MUST draw 1 card.
        {
            let c_mastery = CardId(42);
            let c_bear = CardId(43);
            let mut game = start_game(
                vocab.clone(),
                vec![ALICE, BOB],
                ALICE,
                Step::PrecombatMain,
                20,
                vec![
                    SeedCard {
                        card: c_mastery,
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: mastery_prog(),
                    },
                    SeedCard {
                        card: c_bear,
                        owner: BOB,
                        destination: ObjectDestination::Battlefield { controller: BOB },
                        program: grizzly_bears(&vocab),
                    },
                ],
                &[(ALICE, ManaType::Black, 2)],
            );
            let mastery_oid = oid(&game, c_mastery);
            let bear_oid = oid(&game, c_bear);
            let bob_hand_before = hand_count(&game, BOB);

            game = advance(
                game,
                ALICE,
                GameCommand::CastWithResources {
                    spell: mastery_oid,
                    target: Some(TargetRef::Object(bear_oid)),
                    payment: CastingPayment {
                        mana: Some(mana_payment(&[(ManaType::Black, 2)])),
                        use_alternative: true,
                        ..CastingPayment::default()
                    },
                },
            );
            game = resolve_stack(game);
            assert_eq!(obj(&game, c_bear).zone(), ObjectZone::Exile);
            assert_eq!(
                hand_count(&game, BOB),
                bob_hand_before + 1,
                "alternative {{1}}{{B}} Baleful Mastery MUST let an opponent draw 1 card"
            );
        }
    });
}

#[test]
fn cluster_b_demon_of_fates_design_own_turn_only() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let demon_prog = || {
            compile_card(
                &vocab,
                "Demon of Fate's Design",
                "Enchantment Creature \u{2014} Demon",
                Some("{4}{B}{B}"),
                Some(("6", "6")),
                "Flying, trample\nOnce during each of your turns, you may cast an enchantment spell by paying life equal to its mana value rather than paying its mana cost.\n{2}{B}, Sacrifice another enchantment: This creature gets +X/+0 until end of turn, where X is the sacrificed enchantment's mana value.",
            )
        };
        let omen_prog = || {
            compile_card(
                &vocab,
                "Omen of the Sea",
                "Enchantment",
                Some("{1}{U}"),
                None,
                "Flash (You may cast this spell any time you could cast an instant.)\nWhen this enchantment enters, scry 2, then draw a card.\n{2}{U}, Sacrifice this enchantment: Scry 2. (Look at the top two cards of your library, then put any number of them on the bottom and the rest on top in any order.)",
            )
        };

        // Case 1: On Bob's turn, Alice has priority -> trying Demon's pay-life alt cost MUST fail!
        {
            let c_demon = CardId(50);
            let c_omen = CardId(51);
            let mut game = start_game(
                vocab.clone(),
                vec![ALICE, BOB],
                BOB,
                Step::PrecombatMain,
                20,
                vec![
                    SeedCard {
                        card: c_demon,
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: demon_prog(),
                    },
                    SeedCard {
                        card: c_omen,
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: omen_prog(),
                    },
                ],
                &[],
            );
            // Bob passes priority so Alice receives priority on Bob's turn.
            game = advance(game, BOB, GameCommand::Pass);
            assert_eq!(holder(&game), ALICE);

            let demon_oid = oid(&game, c_demon);
            let omen_oid = oid(&game, c_omen);
            let bad = try_advance(
                &game,
                ALICE,
                GameCommand::CastWithResources {
                    spell: omen_oid,
                    target: None,
                    payment: CastingPayment {
                        alternative_cost_source: Some(demon_oid),
                        ..CastingPayment::default()
                    },
                },
            );
            assert!(
                bad.is_err(),
                "Demon of Fate's Design must NOT allow casting for life on an opponent's turn"
            );
        }

        // Case 2: On Alice's turn -> Demon's pay-life alt cost MUST succeed and cost 2 life!
        {
            let c_demon = CardId(52);
            let c_omen = CardId(53);
            let mut game = start_game(
                vocab.clone(),
                vec![ALICE, BOB],
                ALICE,
                Step::PrecombatMain,
                20,
                vec![
                    SeedCard {
                        card: c_demon,
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: demon_prog(),
                    },
                    SeedCard {
                        card: c_omen,
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: omen_prog(),
                    },
                ],
                &[],
            );
            let demon_oid = oid(&game, c_demon);
            let omen_oid = oid(&game, c_omen);
            game = advance(
                game,
                ALICE,
                GameCommand::CastWithResources {
                    spell: omen_oid,
                    target: None,
                    payment: CastingPayment {
                        alternative_cost_source: Some(demon_oid),
                        ..CastingPayment::default()
                    },
                },
            );
            assert_eq!(
                life_of(&game, ALICE),
                RulesInteger::from(18),
                "Alice must pay 2 life (Omen of the Sea MV) on her own turn"
            );
        }
    });
}

// =========================================================================
// Cluster C: CopyTarget(ResolvingSpell) interactive retargeting
// =========================================================================

#[test]
fn cluster_c_chain_lightning_copy_prompts_new_target_and_retargets() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let chain_lightning = compile_card(
            &vocab,
            "Chain Lightning",
            "Sorcery",
            Some("{R}"),
            None,
            "Chain Lightning deals 3 damage to any target. Then that player or that permanent's controller may pay {R}{R}. If the player does, they may copy this spell and may choose a new target for that copy.",
        );

        let c_chain = CardId(60);
        let mut game = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![SeedCard {
                card: c_chain,
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: chain_lightning,
            }],
            &[(ALICE, ManaType::Red, 1), (BOB, ManaType::Red, 2)],
        );

        let chain_oid = oid(&game, c_chain);
        game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: chain_oid,
                target: TargetRef::Player(BOB),
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        );
        game = resolve_stack(game);

        // Bob took 3 damage and now gets optional payment / copy / CopyTargets prompts.
        assert_eq!(life_of(&game, BOB), RulesInteger::from(17));

        let mut saw_copy_targets = false;
        for _ in 0..20 {
            let Some(d) = game.pending_decision() else {
                if game.execution().window().entries().is_empty()
                    && game.execution().window().resolving().is_none()
                {
                    break;
                }
                let h = holder(&game);
                game = advance(game, h, GameCommand::Pass);
                continue;
            };
            let did = d.id();
            match d.frame() {
                RuleFrame::OptionalEffect(opt) => {
                    let chooser = opt.chooser();
                    let accept = chooser == BOB;
                    game = advance(
                        game,
                        chooser,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::OptionalEffect(if accept {
                                OptionalEffectChoice::Take
                            } else {
                                OptionalEffectChoice::Decline
                            }),
                        },
                    );
                }
                RuleFrame::ResolutionPayment(pm) => {
                    let chooser = pm.chooser();
                    game = advance(
                        game,
                        chooser,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::ResolutionPayment(if chooser == BOB {
                                ResolutionPaymentReply::Pay(mana_payment(&[(ManaType::Red, 2)]))
                            } else {
                                ResolutionPaymentReply::Decline
                            }),
                        },
                    );
                }
                RuleFrame::CopyTargets(ct) => {
                    saw_copy_targets = true;
                    assert_eq!(ct.chooser(), BOB, "Bob must choose the copy's new target");
                    game = advance(
                        game,
                        BOB,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::CopyTargets(CopyTargetChoice::Change(
                                TargetRef::Player(ALICE),
                            )),
                        },
                    );
                }
                other => panic!("unexpected decision during Chain Lightning: {other:?}"),
            }
        }

        assert!(
            saw_copy_targets,
            "copying resolving Chain Lightning MUST yield RuleFrame::CopyTargets"
        );
        assert_eq!(
            life_of(&game, ALICE),
            RulesInteger::from(17),
            "retargeted Chain Lightning copy must deal 3 damage to Alice"
        );
        assert_eq!(
            life_of(&game, BOB),
            RulesInteger::from(17),
            "Bob must not take damage from his own retargeted copy"
        );
    });
}

// =========================================================================
// Cluster D: CreateCopy follow-ups target CreatedTokens & respect opt-in
// =========================================================================

#[test]
fn cluster_d_flameshadow_conjuring_pay_and_decline() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let conjuring_prog = || {
            compile_card(
                &vocab,
                "Flameshadow Conjuring",
                "Enchantment",
                Some("{3}{R}"),
                None,
                "Whenever a nontoken creature you control enters, you may pay {R}. If you do, create a token that's a copy of that creature. That token gains haste. Exile it at the beginning of the next end step.",
            )
        };

        // Case 1: Pay {R} -> token copy gets Haste & is exiled at end step; original stays without Haste.
        {
            let c_conj = CardId(70);
            let c_bear = CardId(71);
            let mut game = start_game(
                vocab.clone(),
                vec![ALICE, BOB],
                ALICE,
                Step::PrecombatMain,
                20,
                vec![
                    SeedCard {
                        card: c_conj,
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: conjuring_prog(),
                    },
                    SeedCard {
                        card: c_bear,
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: grizzly_bears(&vocab),
                    },
                ],
                &[(ALICE, ManaType::Green, 2), (ALICE, ManaType::Red, 1)],
            );

            let bear_hand = oid(&game, c_bear);
            game = advance(
                game,
                ALICE,
                GameCommand::CastUntargeted {
                    spell: bear_hand,
                    payment: Some(mana_payment(&[(ManaType::Green, 2)])),
                },
            );
            game = resolve_stack(game);

            for _ in 0..10 {
                let Some(d) = game.pending_decision() else {
                    break;
                };
                let did = d.id();
                match d.frame() {
                    RuleFrame::OptionalEffect(opt) => {
                        let chooser = opt.chooser();
                        game = advance(
                            game,
                            chooser,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                            },
                        );
                    }
                    RuleFrame::ResolutionPayment(pm) => {
                        let chooser = pm.chooser();
                        game = advance(
                            game,
                            chooser,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::ResolutionPayment(
                                    ResolutionPaymentReply::Pay(mana_payment(&[(
                                        ManaType::Red,
                                        1,
                                    )])),
                                ),
                            },
                        );
                    }
                    other => panic!("unexpected decision on Flameshadow Conjuring pay: {other:?}"),
                }
                game = resolve_stack(game);
            }

            let bear_bf = oid(&game, c_bear);
            let bf_tokens: Vec<ObjectId> = game
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
                .map(|o| o.id())
                .collect();
            assert_eq!(bf_tokens.len(), 1, "paying {{R}} must create 1 token copy");
            let tok_id = bf_tokens[0];

            let eval = game.execution().evaluated_characteristics().expect("eval");
            let orig_state = eval.get(bear_bf).expect("original bear");
            let tok_state = eval.get(tok_id).expect("token bear");
            assert!(
                !orig_state.keywords.contains(&KeywordAbility::Haste),
                "original Grizzly Bears must NOT gain haste"
            );
            assert!(
                tok_state.keywords.contains(&KeywordAbility::Haste),
                "token copy MUST gain haste"
            );

            // Advance to End Step (skipping combat via empty DeclareAttackers) and resolve delayed exile.
            for _ in 0..120 {
                if let Some(d) = game.pending_decision() {
                    let did = d.id();
                    if let RuleFrame::Combat(_) = d.frame() {
                        game = advance(
                            game,
                            ALICE,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::DeclareAttackers(vec![]),
                            },
                        );
                        continue;
                    }
                    break;
                }
                if game.turn().expect("turn").position().step == Step::End
                    && game.execution().window().entries().is_empty()
                {
                    break;
                }
                let h = holder(&game);
                game = advance(game, h, GameCommand::Pass);
            }
            game = resolve_stack(game);
            assert_eq!(
                obj(&game, c_bear).zone(),
                ObjectZone::Battlefield,
                "original Grizzly Bears must remain on battlefield after end step"
            );
            let remaining_tokens = game
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
                .count();
            assert_eq!(
                remaining_tokens, 0,
                "token copy must be exiled at the beginning of the next end step"
            );
        }

        // Case 2: Decline {R} -> NO token, NO haste on original, and original is NOT exiled at end step!
        {
            let c_conj = CardId(72);
            let c_bear = CardId(73);
            let mut game = start_game(
                vocab.clone(),
                vec![ALICE, BOB],
                ALICE,
                Step::PrecombatMain,
                20,
                vec![
                    SeedCard {
                        card: c_conj,
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: conjuring_prog(),
                    },
                    SeedCard {
                        card: c_bear,
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: grizzly_bears(&vocab),
                    },
                ],
                &[(ALICE, ManaType::Green, 2), (ALICE, ManaType::Red, 1)],
            );

            let bear_hand = oid(&game, c_bear);
            game = advance(
                game,
                ALICE,
                GameCommand::CastUntargeted {
                    spell: bear_hand,
                    payment: Some(mana_payment(&[(ManaType::Green, 2)])),
                },
            );
            game = resolve_stack(game);

            for _ in 0..10 {
                let Some(d) = game.pending_decision() else {
                    break;
                };
                let did = d.id();
                match d.frame() {
                    RuleFrame::OptionalEffect(opt) => {
                        let chooser = opt.chooser();
                        game = advance(
                            game,
                            chooser,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::OptionalEffect(
                                    OptionalEffectChoice::Decline,
                                ),
                            },
                        );
                    }
                    RuleFrame::ResolutionPayment(pm) => {
                        let chooser = pm.chooser();
                        game = advance(
                            game,
                            chooser,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::ResolutionPayment(
                                    ResolutionPaymentReply::Decline,
                                ),
                            },
                        );
                    }
                    other => {
                        panic!("unexpected decision on Flameshadow Conjuring decline: {other:?}")
                    }
                }
                game = resolve_stack(game);
            }

            let bear_bf = oid(&game, c_bear);
            let eval = game.execution().evaluated_characteristics().expect("eval");
            let orig_state = eval.get(bear_bf).expect("original bear");
            assert!(
                !orig_state.keywords.contains(&KeywordAbility::Haste),
                "declining {{R}} must NOT grant haste to original creature"
            );

            for _ in 0..120 {
                if let Some(d) = game.pending_decision() {
                    let did = d.id();
                    if let RuleFrame::Combat(_) = d.frame() {
                        game = advance(
                            game,
                            ALICE,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::DeclareAttackers(vec![]),
                            },
                        );
                        continue;
                    }
                    break;
                }
                if game.turn().expect("turn").position().step == Step::End
                    && game.execution().window().entries().is_empty()
                {
                    break;
                }
                let h = holder(&game);
                game = advance(game, h, GameCommand::Pass);
            }
            game = resolve_stack(game);
            assert_eq!(
                obj(&game, c_bear).zone(),
                ObjectZone::Battlefield,
                "declining {{R}} must NOT exile original creature at end step"
            );
        }
    });
}

#[test]
fn cluster_d_furnace_blessed_conqueror_counters_and_sacrifice_on_token() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let guardian = compile_two_face(
            &vocab,
            "Sun-Blessed Guardian // Furnace-Blessed Conqueror",
            "transform",
            (
                "Sun-Blessed Guardian",
                "Creature \u{2014} Human Cleric",
                Some("{1}{W}"),
                Some(("2", "2")),
                "{5}{R/P}: Transform this creature. Activate only as a sorcery. ({R/P} can be paid with either {R} or 2 life.)",
            ),
            (
                "Furnace-Blessed Conqueror",
                "Creature \u{2014} Phyrexian Cleric",
                None,
                Some(("3", "3")),
                "Whenever this creature attacks, create a tapped and attacking token that's a copy of it. Put a +1/+1 counter on that token for each +1/+1 counter on this creature. Sacrifice that token at the beginning of the next end step.",
            ),
        );
        let transform_ab_id = guardian
            .activated
            .first()
            .expect("Sun-Blessed Guardian transform ability")
            .id;

        let c_conq = CardId(80);
        let mut game = start_game_with_setup(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![SeedCard {
                card: c_conq,
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: guardian,
            }],
            &[(ALICE, ManaType::Red, 6)],
            |g| {
                let id = oid(g, c_conq);
                g.seed_permanent_counter(id, CounterKind::PlusOne, 2.into())
            },
        );

        let conq_oid = oid(&game, c_conq);
        // Transform Sun-Blessed Guardian into Furnace-Blessed Conqueror using live activated ability.
        game = advance(
            game,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: conq_oid,
                ability: transform_ab_id,
                payment: Some(mana_payment(&[(ManaType::Red, 6)])),
            },
        );
        game = resolve_stack(game);

        // Proceed to DeclareAttackers and attack with Furnace-Blessed Conqueror!
        game = pass_until_decision_or_step(game, Step::DeclareAttackers);
        let d = game.pending_decision().expect("attackers decision");
        let did = d.id();
        game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: conq_oid,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );
        game = resolve_stack(game);

        let bf_tokens: Vec<ObjectId> = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
            .map(|o| o.id())
            .collect();
        assert_eq!(
            bf_tokens.len(),
            1,
            "attack trigger must create 1 token copy"
        );
        let tok_id = bf_tokens[0];

        assert_eq!(
            game.execution()
                .counters_of_kind(conq_oid, CounterKind::PlusOne),
            RulesInteger::from(2),
            "original Conqueror must keep its 2 +1/+1 counters (not gain 2 more)"
        );
        assert_eq!(
            game.execution()
                .counters_of_kind(tok_id, CounterKind::PlusOne),
            RulesInteger::from(2),
            "token copy must receive 2 +1/+1 counters matching original"
        );

        // Advance past combat to End Step -> token is sacrificed, original stays!
        for _ in 0..120 {
            if let Some(d) = game.pending_decision() {
                let did = d.id();
                if let RuleFrame::Combat(cf) = d.frame() {
                    let chooser = cf.chooser();
                    game = advance(
                        game,
                        chooser,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::DeclareBlockers(vec![]),
                        },
                    );
                    continue;
                }
                break;
            }
            if game.turn().expect("turn").position().step == Step::End
                && game.execution().window().entries().is_empty()
            {
                break;
            }
            let h = holder(&game);
            game = advance(game, h, GameCommand::Pass);
        }
        game = resolve_stack(game);

        assert_eq!(
            obj(&game, c_conq).zone(),
            ObjectZone::Battlefield,
            "original Furnace-Blessed Conqueror must NOT be sacrificed at end step"
        );
        let remaining_tokens = game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| o.zone() == ObjectZone::Battlefield && o.is_token())
            .count();
        assert_eq!(
            remaining_tokens, 0,
            "token copy must be sacrificed at the beginning of the next end step"
        );
    });
}

// =========================================================================
// Cluster E: Battlefield CantBeCountered static rules for spells & abilities
// =========================================================================

#[test]
fn cluster_e_spider_punk_counterable_on_stack_uncounterable_on_battlefield() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let spider_punk_prog = || {
            compile_card(
                &vocab,
                "Spider-Punk",
                "Legendary Creature \u{2014} Spider Human Hero",
                Some("{1}{R}"),
                Some(("2", "1")),
                "Riot (This creature enters with your choice of a +1/+1 counter or haste.)\nOther Spiders you control have riot.\nSpells and abilities can't be countered.\nDamage can't be prevented.",
            )
        };

        // Part 1: Spider-Punk itself on the stack CAN be countered by Counterspell!
        {
            let c_punk = CardId(90);
            let c_cs = CardId(91);
            let mut game = start_game(
                vocab.clone(),
                vec![ALICE, BOB],
                ALICE,
                Step::PrecombatMain,
                20,
                vec![
                    SeedCard {
                        card: c_punk,
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: spider_punk_prog(),
                    },
                    SeedCard {
                        card: c_cs,
                        owner: BOB,
                        destination: ObjectDestination::Hand,
                        program: counterspell(&vocab),
                    },
                ],
                &[(ALICE, ManaType::Red, 2), (BOB, ManaType::Blue, 2)],
            );
            let punk_hand = oid(&game, c_punk);
            let cs_hand = oid(&game, c_cs);
            game = advance(
                game,
                ALICE,
                GameCommand::CastUntargeted {
                    spell: punk_hand,
                    payment: Some(mana_payment(&[(ManaType::Red, 2)])),
                },
            );
            let punk_stack = game
                .execution()
                .window()
                .entries()
                .last()
                .expect("Spider-Punk on stack")
                .id();
            game = advance(game, ALICE, GameCommand::Pass);
            game = advance(
                game,
                BOB,
                GameCommand::CastPaid {
                    spell: cs_hand,
                    target: TargetRef::Stack(punk_stack),
                    payment: mana_payment(&[(ManaType::Blue, 2)]),
                },
            );
            game = resolve_stack(game);
            assert_eq!(
                obj(&game, c_punk).zone(),
                ObjectZone::Graveyard(ALICE),
                "Spider-Punk on the stack MUST be counterable by Counterspell"
            );
        }

        // Part 2: With Spider-Punk on battlefield, neither a spell (vs Counterspell)
        // nor an activated ability (vs Stifle) can be countered!
        {
            let c_punk = CardId(92);
            let c_bear = CardId(93);
            let c_cs = CardId(94);
            let c_omen = CardId(95);
            let c_stifle = CardId(96);

            let omen = compile_card(
                &vocab,
                "Omen of the Sea",
                "Enchantment",
                Some("{1}{U}"),
                None,
                "Flash (You may cast this spell any time you could cast an instant.)\nWhen this enchantment enters, scry 2, then draw a card.\n{2}{U}, Sacrifice this enchantment: Scry 2. (Look at the top two cards of your library, then put any number of them on the bottom and the rest on top in any order.)",
            );
            let omen_ab_id = omen.activated.first().expect("Omen scry ability").id;

            let mut game = start_game(
                vocab.clone(),
                vec![ALICE, BOB],
                ALICE,
                Step::PrecombatMain,
                20,
                vec![
                    SeedCard {
                        card: c_punk,
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: spider_punk_prog(),
                    },
                    SeedCard {
                        card: c_bear,
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: grizzly_bears(&vocab),
                    },
                    SeedCard {
                        card: c_cs,
                        owner: BOB,
                        destination: ObjectDestination::Hand,
                        program: counterspell(&vocab),
                    },
                    SeedCard {
                        card: c_omen,
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: omen,
                    },
                    SeedCard {
                        card: c_stifle,
                        owner: BOB,
                        destination: ObjectDestination::Hand,
                        program: stifle(&vocab),
                    },
                ],
                &[
                    (ALICE, ManaType::Green, 2),
                    (ALICE, ManaType::Blue, 3),
                    (BOB, ManaType::Blue, 3),
                ],
            );

            // 2a. Spell cannot be countered while Spider-Punk is on the battlefield.
            let bear_hand = oid(&game, c_bear);
            let cs_hand = oid(&game, c_cs);
            game = advance(
                game,
                ALICE,
                GameCommand::CastUntargeted {
                    spell: bear_hand,
                    payment: Some(mana_payment(&[(ManaType::Green, 2)])),
                },
            );
            let bear_stack = game
                .execution()
                .window()
                .entries()
                .last()
                .expect("Bear on stack")
                .id();
            game = advance(game, ALICE, GameCommand::Pass);
            game = advance(
                game,
                BOB,
                GameCommand::CastPaid {
                    spell: cs_hand,
                    target: TargetRef::Stack(bear_stack),
                    payment: mana_payment(&[(ManaType::Blue, 2)]),
                },
            );
            game = resolve_stack(game);
            assert_eq!(
                obj(&game, c_bear).zone(),
                ObjectZone::Battlefield,
                "Grizzly Bears must NOT be countered while Spider-Punk is on the battlefield"
            );

            // 2b. Activated ability cannot be countered by Stifle while Spider-Punk is on battlefield.
            let omen_bf = oid(&game, c_omen);
            let stifle_hand = oid(&game, c_stifle);
            game = advance(
                game,
                ALICE,
                GameCommand::ActivateUntargetedAbility {
                    source: omen_bf,
                    ability: omen_ab_id,
                    payment: Some(mana_payment(&[(ManaType::Blue, 3)])),
                },
            );
            let ab_stack = game
                .execution()
                .window()
                .entries()
                .last()
                .expect("Omen ability on stack")
                .id();
            game = advance(game, ALICE, GameCommand::Pass);
            game = advance(
                game,
                BOB,
                GameCommand::CastPaid {
                    spell: stifle_hand,
                    target: TargetRef::Stack(ab_stack),
                    payment: mana_payment(&[(ManaType::Blue, 1)]),
                },
            );
            // Resolve Stifle -> Omen's activated ability MUST still resolve and prompt Scry (LibraryTop)!
            game = resolve_stack(game);
            assert!(
                matches!(
                    game.pending_decision().map(|d| d.frame()),
                    Some(RuleFrame::LibraryTop(_))
                ),
                "Omen's activated ability must NOT be countered by Stifle while Spider-Punk is on battlefield; got {:?}",
                game.pending_decision().map(|d| d.frame())
            );
        }
    });
}

#[test]
fn cluster_e_thryx_counterable_on_stack_protects_mv5_not_mv2() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let thryx_prog = || {
            compile_card(
                &vocab,
                "Thryx, the Sudden Storm",
                "Legendary Creature \u{2014} Elemental Giant",
                Some("{3}{U}{U}"),
                Some(("4", "5")),
                "Flash (You may cast this spell any time you could cast an instant.)\nFlying\nSpells you cast with mana value 5 or greater cost {1} less to cast and can't be countered.",
            )
        };
        let air_elemental = || {
            compile_card(
                &vocab,
                "Air Elemental",
                "Creature \u{2014} Elemental",
                Some("{3}{U}{U}"),
                Some(("4", "4")),
                "Flying",
            )
        };

        // Part 1: Thryx on the stack CAN be countered!
        {
            let c_thryx = CardId(100);
            let c_cs = CardId(101);
            let mut game = start_game(
                vocab.clone(),
                vec![ALICE, BOB],
                ALICE,
                Step::PrecombatMain,
                20,
                vec![
                    SeedCard {
                        card: c_thryx,
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: thryx_prog(),
                    },
                    SeedCard {
                        card: c_cs,
                        owner: BOB,
                        destination: ObjectDestination::Hand,
                        program: counterspell(&vocab),
                    },
                ],
                &[(ALICE, ManaType::Blue, 5), (BOB, ManaType::Blue, 2)],
            );
            let thryx_hand = oid(&game, c_thryx);
            let cs_hand = oid(&game, c_cs);
            game = advance(
                game,
                ALICE,
                GameCommand::CastUntargeted {
                    spell: thryx_hand,
                    payment: Some(mana_payment(&[(ManaType::Blue, 5)])),
                },
            );
            let thryx_stack = game
                .execution()
                .window()
                .entries()
                .last()
                .expect("Thryx on stack")
                .id();
            game = advance(game, ALICE, GameCommand::Pass);
            game = advance(
                game,
                BOB,
                GameCommand::CastPaid {
                    spell: cs_hand,
                    target: TargetRef::Stack(thryx_stack),
                    payment: mana_payment(&[(ManaType::Blue, 2)]),
                },
            );
            game = resolve_stack(game);
            assert_eq!(
                obj(&game, c_thryx).zone(),
                ObjectZone::Graveyard(ALICE),
                "Thryx on the stack MUST be counterable by Counterspell"
            );
        }

        // Part 2: With Thryx on battlefield, Air Elemental (MV 5) costs {1} less and can't be countered,
        // while Grizzly Bears (MV 2) CAN still be countered!
        {
            let c_thryx = CardId(102);
            let c_air = CardId(103);
            let c_bear = CardId(104);
            let c_cs1 = CardId(105);
            let c_cs2 = CardId(106);

            let mut game = start_game(
                vocab.clone(),
                vec![ALICE, BOB],
                ALICE,
                Step::PrecombatMain,
                20,
                vec![
                    SeedCard {
                        card: c_thryx,
                        owner: ALICE,
                        destination: ObjectDestination::Battlefield { controller: ALICE },
                        program: thryx_prog(),
                    },
                    SeedCard {
                        card: c_air,
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: air_elemental(),
                    },
                    SeedCard {
                        card: c_bear,
                        owner: ALICE,
                        destination: ObjectDestination::Hand,
                        program: grizzly_bears(&vocab),
                    },
                    SeedCard {
                        card: c_cs1,
                        owner: BOB,
                        destination: ObjectDestination::Hand,
                        program: counterspell(&vocab),
                    },
                    SeedCard {
                        card: c_cs2,
                        owner: BOB,
                        destination: ObjectDestination::Hand,
                        program: counterspell(&vocab),
                    },
                ],
                &[
                    (ALICE, ManaType::Blue, 4),
                    (ALICE, ManaType::Green, 2),
                    (BOB, ManaType::Blue, 4),
                ],
            );

            // Air Elemental (MV 5) costs {1} less ({2}{U}{U} = 4 blue) and cannot be countered!
            let air_hand = oid(&game, c_air);
            let cs1_hand = oid(&game, c_cs1);
            game = advance(
                game,
                ALICE,
                GameCommand::CastUntargeted {
                    spell: air_hand,
                    payment: Some(mana_payment(&[(ManaType::Blue, 4)])),
                },
            );
            let air_stack = game
                .execution()
                .window()
                .entries()
                .last()
                .expect("Air Elemental on stack")
                .id();
            game = advance(game, ALICE, GameCommand::Pass);
            game = advance(
                game,
                BOB,
                GameCommand::CastPaid {
                    spell: cs1_hand,
                    target: TargetRef::Stack(air_stack),
                    payment: mana_payment(&[(ManaType::Blue, 2)]),
                },
            );
            game = resolve_stack(game);
            assert_eq!(
                obj(&game, c_air).zone(),
                ObjectZone::Battlefield,
                "Air Elemental (MV 5) must NOT be countered while Thryx is on battlefield"
            );

            // Grizzly Bears (MV 2) CAN still be countered!
            let bear_hand = oid(&game, c_bear);
            let cs2_hand = oid(&game, c_cs2);
            game = advance(
                game,
                ALICE,
                GameCommand::CastUntargeted {
                    spell: bear_hand,
                    payment: Some(mana_payment(&[(ManaType::Green, 2)])),
                },
            );
            let bear_stack = game
                .execution()
                .window()
                .entries()
                .last()
                .expect("Grizzly Bears on stack")
                .id();
            game = advance(game, ALICE, GameCommand::Pass);
            game = advance(
                game,
                BOB,
                GameCommand::CastPaid {
                    spell: cs2_hand,
                    target: TargetRef::Stack(bear_stack),
                    payment: mana_payment(&[(ManaType::Blue, 2)]),
                },
            );
            game = resolve_stack(game);
            assert_eq!(
                obj(&game, c_bear).zone(),
                ObjectZone::Graveyard(ALICE),
                "Grizzly Bears (MV 2) MUST still be counterable while Thryx is on battlefield"
            );
        }
    });
}
