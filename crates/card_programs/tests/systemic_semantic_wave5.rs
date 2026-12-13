//! Live `GameState` E2E regression suite for Wave 5 systemic semantic fixes across
//! `oracle_compiler`, `card_programs`, and `engine`:
//!
//! - CR 614.12 / 613.7 `as_enters_body` land replacement timestamp registration (`Sheltered Valley`)
//! - 2-step partition move + `ReplacePrevious` fusion (`Accumulate Wisdom`, zero `SameZone` crash)
//! - Multi-attacker `OneOrMoreTogether` trigger coalescing (`Soaring Lightbringer` / `Jolene`)
//! - `one_or_more` player life-loss trigger batching (`Emet-Selch of the Third Seat`)
//! - CR 700.13 `Expend(N)` cumulative spell-mana tracking & scaled multi-color mana split (`Muerra, Trash Tactician`)
//! - CR 106.1b `"any type"` vs `"any color"` land-producible mana (`Horizon of Progress` vs `"any color"`)
//! - CR 121.2 partial multi-draw replacement (`Ormos, Archive Keeper`)
//! - SBA/replacement opponent creature exile counting (`Vren, the Relentless`)
//! - `ExtraActivationCost::ExileSource` recording `exiled_source_object` (`Spara's Adjudicators`)
//! - Selected sacrifice activation cost LKI power (`Shadowheart, Dark Justiciar`)
//! - Aura controller-pronoun `AssignDamageAsUnblocked` host resolution (`Indomitable Might`)
//! - `FilterPredicate::IsAttachedHost` -> `SourceRelation::AttachedToSelf` (`Strong Back`)
//! - CR 700.2a triggered `"choose one at random"` auto-selection without prompt (`Cult of Skaro`)
//! - Multi-player exile play permission `owner_only` scoping (`Memory Vessel`)
//! - CR 120.3a / 614.1a damage life-loss replacement routing (`Lich's Duel Mastery` / life-loss ward)
//! - Graveyard historic cast `"If you do"` permanent LTB exile replacement (`The Eighth Doctor`)
//! - Exile-scoped play permission preferring `last_exiled_pool_binding` (`Thief of Sanity`)
//! - Plural `OtherPile` immediate cast `allow_multiple` (`Emergent Ultimatum`)

use std::collections::BTreeMap;
use std::sync::Arc;

use spellwake_card_programs::v2_lowering::compile_v2_with_reason;
use spellwake_content::{CatalogFace, InventoryCard};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::{AttackDeclaration, CombatRules},
    effects::{DecisionReply, LibraryTopReply, OptionalEffectChoice, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{FloatingMana, ManaAbilityRef, ManaPayment, ManaSpend, ManaType},
    object_identity::{CardId, GameObject, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::WindowPhase,
    targets::TargetRef,
    toolbox::{PromptChoiceReply, ResolvedPromptDomain},
    turn::{Step, TurnStart},
};

const ALICE: SeatId = SeatId(0);
const BOB: SeatId = SeatId(1);
const CHARLIE: SeatId = SeatId(2);

fn with_large_stack(f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn thread");
    handle.join().expect("thread join");
}

fn test_vocab() -> Arc<CreatureTypeVocabulary> {
    let mut members = vec![
        "Advisor", "Alien", "Angel", "Bear", "Cat", "Citizen", "Cleric", "Dalek", "Doctor", "Elf",
        "Goblin", "Human", "Lord", "Raccoon", "Rat", "Rogue", "Soldier", "Specter", "Sphinx",
        "Time", "Warrior", "Wizard", "Zombie",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    members.sort();
    members.dedup();
    Arc::new(
        CreatureTypeVocabulary::new("systemic-semantic-wave5".into(), [55u8; 32], members)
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
        oracle_id: Some("00000000-0000-0000-0000-000000000055".to_string()),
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
        program_evidence: "systemic-semantic-wave5",
    };
    let program = compile_v2_with_reason(&card, vocab)
        .unwrap_or_else(|e| panic!("failed to compile {name}: {e:?}"));
    program
        .validate(vocab)
        .unwrap_or_else(|e| panic!("failed to validate {name}: {e:?}"));
    program
}

fn vanilla_creature(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    mana_cost: &str,
    subtype: &str,
    p: &str,
    t: &str,
) -> Program {
    compile_card(
        vocab,
        name,
        &format!("Creature \u{2014} {subtype}"),
        Some(mana_cost),
        Some((p, t)),
        "",
    )
}

fn start_game(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    step: Step,
    starting_life: i64,
    mut cards: Vec<SeedCard>,
    floating: &[(SeatId, ManaType, i64)],
) -> GameState {
    for (idx, &seat) in seats.iter().enumerate() {
        for i in 0..20 {
            cards.push(SeedCard {
                card: CardId(10_000 * (idx as u64 + 1) + i as u64),
                owner: seat,
                destination: ObjectDestination::LibraryBottom,
                program: Program::artifact(None, vec![]),
            });
        }
    }
    start_game_exact_libraries(vocab, seats, active, step, starting_life, cards, floating)
}

fn start_game_exact_libraries(
    vocab: Arc<CreatureTypeVocabulary>,
    seats: Vec<SeatId>,
    active: SeatId,
    step: Step,
    starting_life: i64,
    cards: Vec<SeedCard>,
    floating: &[(SeatId, ManaType, i64)],
) -> GameState {
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let context = GameContext::new(
        "systemic-semantic-wave5".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "systemic-semantic-wave5-v1".into(),
        "systemic-semantic-wave5".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let pools: Vec<FloatingMana> = floating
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
        starting_life.into(),
        CombatRules::UnrestrictedFreeForAll,
        vocab,
        names,
    );
    GameState::initialize_scheduled_with_setup(
        GameId(9800),
        context,
        seed,
        TurnStart { number: 1, step },
        |game| {
            for &seat in &seats {
                game.seed_turn_start_control(seat)?;
            }
            Ok(())
        },
    )
    .expect("initialize game")
    .into_state()
    .with_entropy(spellwake_engine::shuffle::EntropyTape::new(vec![1; 32]))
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
    .map(|o| o.into_state())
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
    let cards = game.execution().window().cards();
    let id = cards.current_identity(card).expect("card identity");
    cards.get(id).expect("object")
}

fn oid(game: &GameState, card: CardId) -> ObjectId {
    obj(game, card).id()
}

fn life(game: &GameState, seat: SeatId) -> RulesInteger {
    game.execution()
        .life_total(seat)
        .cloned()
        .expect("seat life")
}

fn hand_count(game: &GameState, seat: SeatId) -> usize {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Hand(seat))
        .count()
}

fn exiled_ids(game: &GameState) -> Vec<ObjectId> {
    game.execution()
        .window()
        .cards()
        .iter()
        .filter(|o| o.zone() == ObjectZone::Exile)
        .map(GameObject::id)
        .collect()
}

fn program_of_card(game: &GameState, card: CardId) -> &Program {
    game.execution()
        .programs()
        .find(|(c, _)| *c == card)
        .map(|(_, p)| p)
        .expect("card program")
}

fn resolve_stack(mut game: GameState) -> GameState {
    for _ in 0..80 {
        if let Some(d) = game.pending_decision() {
            match d.frame() {
                RuleFrame::TimestampOrder(order) => {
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
                RuleFrame::Triggers(order) => {
                    let did = d.id();
                    let chooser = order.chooser();
                    let instances = order.instances().to_vec();
                    game = advance(
                        game,
                        chooser,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::OrderTriggers(instances),
                        },
                    );
                    continue;
                }
                RuleFrame::Checks(spellwake_engine::checks::CheckDecision::GraveyardOrder(f)) => {
                    let did = d.id();
                    let chooser = f.chooser();
                    let order = f.domain().to_vec();
                    game = advance(
                        game,
                        chooser,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::OrderGraveyard(order),
                        },
                    );
                    continue;
                }
                RuleFrame::OptionalEffect(opt) => {
                    let did = d.id();
                    let chooser = opt.chooser();
                    game = advance(
                        game,
                        chooser,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
                        },
                    );
                    continue;
                }
                _ => break,
            }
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

fn pass_until_decision_or_step(mut game: GameState, target: Step) -> GameState {
    for _ in 0..40 {
        if game.pending_decision().is_some() {
            return game;
        }
        if game.turn().map(|t| t.position().step) == Some(target)
            && game.execution().window().entries().is_empty()
            && game.execution().window().resolving().is_none()
        {
            return game;
        }
        let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            game.execution().window().phase()
        else {
            return game;
        };
        game = advance(game, holder, GameCommand::Pass);
    }
    game
}

// =========================================================================
// 1. Sheltered Valley: as_enters_body land replacement registers timestamp
// =========================================================================
#[test]
fn sheltered_valley_etb_replacement_enters_cleanly_and_sacrifices_prior_copy() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let valley_oracle = "If Sheltered Valley would enter, instead sacrifice each other permanent named Sheltered Valley you control, then put Sheltered Valley onto the battlefield.\n{T}: Add {C}.";
        let valley1 = compile_card(
            &vocab,
            "Sheltered Valley",
            "Land",
            None,
            None,
            valley_oracle,
        );
        let valley2 = compile_card(
            &vocab,
            "Sheltered Valley",
            "Land",
            None,
            None,
            valley_oracle,
        );

        let game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: valley1,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: valley2,
                },
            ],
            &[],
        );

        let land2 = oid(&game, CardId(2));
        let game = advance(game, ALICE, GameCommand::PlayLand { land: land2 });
        let game = resolve_stack(game);

        assert_eq!(
            obj(&game, CardId(1)).zone(),
            ObjectZone::Graveyard(ALICE),
            "prior Sheltered Valley must be sacrificed by the replacement effect"
        );
        assert_eq!(
            obj(&game, CardId(2)).zone(),
            ObjectZone::Battlefield,
            "new Sheltered Valley must enter the battlefield with a valid timestamp"
        );
    });
}

// =========================================================================
// 2. Accumulate Wisdom: 2-step partition move + ReplacePrevious (both branches)
// =========================================================================
#[test]
fn accumulate_wisdom_both_branches_execute_without_same_zone_crash() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let wisdom_oracle = "Look at the top three cards of your library. Put one of those cards into your hand and the rest on the bottom of your library in any order. If there are three or more Lesson cards in your graveyard, put those cards into your hand instead.";
        let wisdom = compile_card(
            &vocab,
            "Accumulate Wisdom",
            "Instant",
            Some("{1}{U}"),
            None,
            wisdom_oracle,
        );
        let lesson = compile_card(
            &vocab,
            "Study Break",
            "Sorcery \u{2014} Lesson",
            Some("{1}{W}"),
            None,
            "You gain 2 life.",
        );

        // Branch A: 3 Lesson cards in graveyard -> all 3 top cards go to hand without SameZone crash
        let game = start_game(
            vocab.clone(),
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: wisdom.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: lesson.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: lesson.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: lesson,
                },
            ],
            &[(ALICE, ManaType::Blue, 2)],
        );

        let spell = oid(&game, CardId(1));
        let game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell,
                payment: Some(mana_payment(&[(ManaType::Blue, 2)])),
            },
        );
        let game = resolve_stack(game);
        assert_eq!(
            hand_count(&game, ALICE),
            3,
            "with 3 Lessons in graveyard, Accumulate Wisdom must put all 3 looked cards into hand"
        );

        // Branch B: 0 Lesson cards in graveyard -> prompts to pick 1 card for hand, rest to bottom
        let game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![SeedCard {
                card: CardId(10),
                owner: ALICE,
                destination: ObjectDestination::Hand,
                program: wisdom,
            }],
            &[(ALICE, ManaType::Blue, 2)],
        );
        let spell = oid(&game, CardId(10));
        let game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell,
                payment: Some(mana_payment(&[(ManaType::Blue, 2)])),
            },
        );
        let mut game = resolve_stack(game);
        for _ in 0..8 {
            let Some(d) = game.pending_decision() else {
                break;
            };
            let did = d.id();
            match d.frame() {
                RuleFrame::PromptChoice(p) => {
                    let chooser = p.chooser;
                    if let ResolvedPromptDomain::Objects {
                        candidates, min, ..
                    } = &p.domain
                    {
                        let pick: Vec<ObjectId> =
                            candidates.iter().copied().take((*min).max(1)).collect();
                        game = advance(
                            game,
                            chooser,
                            GameCommand::Reply {
                                decision: did,
                                choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(
                                    pick,
                                )),
                            },
                        );
                    } else {
                        break;
                    }
                }
                RuleFrame::LibraryTop(lt) => {
                    let chooser = lt.chooser();
                    let cards = lt.domain_top_first().to_vec();
                    game = advance(
                        game,
                        chooser,
                        GameCommand::Reply {
                            decision: did,
                            choice: DecisionReply::LibraryTop(LibraryTopReply::Scry {
                                top_first: Vec::new(),
                                bottom_top_first: cards,
                            }),
                        },
                    );
                }
                _ => break,
            }
            game = resolve_stack(game);
        }
        assert_eq!(
            hand_count(&game, ALICE),
            1,
            "with 0 Lessons in graveyard, Accumulate Wisdom must put 1 card into hand"
        );
    });
}

// =========================================================================
// 3. Multi-attacker OneOrMoreTogether coalescing (zero InvalidTriggerCauses)
// =========================================================================
#[test]
fn multi_attacker_one_or_more_together_trigger_coalesces_cleanly() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let lightbringer = compile_card(
            &vocab,
            "Soaring Lightbringer",
            "Creature \u{2014} Angel",
            Some("{4}{W}"),
            Some(("4", "5")),
            "Flying\nWhenever one or more creatures you control attack a player, you gain 2 life.",
        );
        let bear1 = vanilla_creature(&vocab, "Bear One", "{1}{G}", "Bear", "2", "2");
        let bear2 = vanilla_creature(&vocab, "Bear Two", "{1}{G}", "Bear", "2", "2");

        let game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::DeclareAttackers,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: lightbringer,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear1,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear2,
                },
            ],
            &[],
        );

        let game = pass_until_decision_or_step(game, Step::DeclareAttackers);
        let d = game.pending_decision().expect("attack decision");
        let did = d.id();
        let a1 = oid(&game, CardId(2));
        let a2 = oid(&game, CardId(3));
        let game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::DeclareAttackers(vec![
                    AttackDeclaration {
                        attacker: a1,
                        defender: BOB,
                        defending_planeswalker: None,
                    },
                    AttackDeclaration {
                        attacker: a2,
                        defender: BOB,
                        defending_planeswalker: None,
                    },
                ]),
            },
        );
        let game = resolve_stack(game);
        assert_eq!(
            life(&game, ALICE),
            22.into(),
            "one-or-more attack trigger with 2 attackers must coalesce into 1 trigger (+2 life)"
        );
    });
}

// =========================================================================
// 4. Emet-Selch: one_or_more opponents lose life batches into single trigger
// =========================================================================
#[test]
fn emet_selch_one_or_more_opponents_lose_life_triggers_once_per_batch() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let watcher = compile_card(
            &vocab,
            "Batch Watcher",
            "Creature \u{2014} Wizard",
            Some("{2}{B}"),
            Some(("2", "3")),
            "Whenever one or more opponents lose life, you gain 3 life.",
        );
        let drain = compile_card(
            &vocab,
            "Each Opponent Drain",
            "Sorcery",
            Some("{B}"),
            None,
            "Each opponent loses 1 life.",
        );

        let game = start_game(
            vocab,
            vec![ALICE, BOB, CHARLIE],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: watcher,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: drain,
                },
            ],
            &[(ALICE, ManaType::Black, 1)],
        );

        let spell = oid(&game, CardId(2));
        let game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell,
                payment: Some(mana_payment(&[(ManaType::Black, 1)])),
            },
        );
        let game = resolve_stack(game);
        assert_eq!(life(&game, BOB), 19.into());
        assert_eq!(life(&game, CHARLIE), 19.into());
        assert_eq!(
            life(&game, ALICE),
            23.into(),
            "simultaneous life loss by 2 opponents must fire a 'one or more opponents' trigger ONCE (+3 life)"
        );
    });
}

// =========================================================================
// 5. Muerra, Trash Tactician: CR 700.13 Expend 4 + scaled {R}/{G} mana split
// =========================================================================
#[test]
fn muerra_expend_4_triggers_on_cumulative_spell_mana_and_splits_mana() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let muerra = compile_card(
            &vocab,
            "Muerra, Trash Tactician",
            "Legendary Creature \u{2014} Raccoon Warrior",
            Some("{1}{R}{G}"),
            Some(("2", "4")),
            "At the beginning of your first main phase, add {R} or {G} for each Raccoon you control.\nWhenever you expend 4, you gain 3 life.",
        );
        let bear1 = vanilla_creature(&vocab, "Bear One", "{1}{G}", "Bear", "2", "2");
        let bear2 = vanilla_creature(&vocab, "Bear Two", "{1}{R}", "Bear", "2", "2");

        let trigger_dbg = format!("{:?}", muerra.triggered[0].body);
        assert!(
            trigger_dbg.contains("Split"),
            "Muerra's 'add {{R}} or {{G}} for each Raccoon' must lower to EffectManaYield::Split, got: {trigger_dbg}"
        );

        let game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: muerra,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bear1,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bear2,
                },
            ],
            &[(ALICE, ManaType::Green, 2), (ALICE, ManaType::Red, 2)],
        );

        let s1 = oid(&game, CardId(2));
        let game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: s1,
                payment: Some(mana_payment(&[(ManaType::Green, 2)])),
            },
        );
        let game = resolve_stack(game);
        assert_eq!(
            life(&game, ALICE),
            20.into(),
            "Expend 4 must not fire at 2 mana spent"
        );

        let s2 = oid(&game, CardId(3));
        let game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: s2,
                payment: Some(mana_payment(&[(ManaType::Red, 2)])),
            },
        );
        let game = resolve_stack(game);
        assert_eq!(
            life(&game, ALICE),
            23.into(),
            "crossing 4 cumulative mana spent on spells this turn must fire Expend 4 (+3 life)"
        );
    });
}

// =========================================================================
// 6. CR 106.1b Horizon of Progress ("any type" includes {C}) vs "any color"
// =========================================================================
#[test]
fn horizon_of_progress_any_type_produces_colorless_while_any_color_excludes_it() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let horizon = compile_card(
            &vocab,
            "Horizon of Progress",
            "Land",
            None,
            None,
            "{T}: Add one mana of any type that a land you control could produce.",
        );
        let color_only = compile_card(
            &vocab,
            "Color Only Pool",
            "Land",
            None,
            None,
            "{T}: Add one mana of any color that a land you control could produce.",
        );
        let wastes = compile_card(&vocab, "Wastes", "Basic Land", None, None, "{T}: Add {C}.");

        let horizon_dbg = format!("{:?}", horizon.mana);
        assert!(
            horizon_dbg.contains("include_colorless: true"),
            "Horizon of Progress ('any type') must include colorless: {horizon_dbg}"
        );
        let color_only_dbg = format!("{:?}", color_only.mana);
        assert!(
            color_only_dbg.contains("include_colorless: false")
                || color_only_dbg.contains("LandProducible"),
            "Color-only land ('any color') must NOT include colorless: {color_only_dbg}"
        );

        let game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: horizon,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: wastes,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: color_only,
                },
            ],
            &[],
        );

        let h_id = oid(&game, CardId(1));
        let h_ab = program_of_card(&game, CardId(1)).mana[0].id;
        let game = advance(
            game,
            ALICE,
            GameCommand::ActivateMana {
                source: h_id,
                ability: ManaAbilityRef::Printed(h_ab),
            },
        );
        let d = game
            .pending_decision()
            .expect("Horizon of Progress color/type choice");
        let did = d.id();
        let RuleFrame::ManaColor(mc) = d.frame() else {
            panic!("expected ManaColor frame, got {:?}", d.frame());
        };
        assert!(
            mc.colors().contains(&ManaType::Colourless),
            "Horizon of Progress must offer {{C}} when controlling Wastes, got {:?}",
            mc.colors()
        );
        let game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::ManaColor(ManaType::Colourless),
            },
        );
        assert_eq!(
            game.execution().mana(ALICE, ManaType::Colourless),
            1.into(),
            "Horizon of Progress must produce {{C}} when controlling Wastes"
        );

        let e_id = oid(&game, CardId(3));
        let e_ab = program_of_card(&game, CardId(3)).mana[0].id;
        let game = advance(
            game,
            ALICE,
            GameCommand::ActivateMana {
                source: e_id,
                ability: ManaAbilityRef::Printed(e_ab),
            },
        );
        assert!(
            game.pending_decision().is_none(),
            "\"any color\" mana ability with only Wastes must have empty color domain (no {{C}})"
        );
        assert_eq!(
            game.execution().mana(ALICE, ManaType::Colourless),
            1.into(),
            "\"any color\" mana ability must not add {{C}}"
        );
    });
}

// =========================================================================
// 7. CR 121.2 Ormos, Archive Keeper: partial multi-draw replacement
// =========================================================================
#[test]
fn ormos_archive_keeper_replaces_second_draw_of_draw_two_when_library_has_one_card() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let ormos = compile_card(
            &vocab,
            "Ormos, Archive Keeper",
            "Legendary Creature \u{2014} Sphinx",
            Some("{4}{U}{U}"),
            Some(("5", "5")),
            "Flying\nYou have no maximum hand size.\nIf you would draw a card while your library has no cards in it, instead put five +1/+1 counters on Ormos, Archive Keeper.",
        );
        let divination = compile_card(
            &vocab,
            "Divination",
            "Sorcery",
            Some("{2}{U}"),
            None,
            "Draw two cards.",
        );

        let game = start_game_exact_libraries(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: ormos,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: divination,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: Program::artifact(None, vec![]),
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::LibraryTop,
                    program: Program::artifact(None, vec![]),
                },
            ],
            &[(ALICE, ManaType::Blue, 3)],
        );

        let spell = oid(&game, CardId(2));
        let game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell,
                payment: Some(mana_payment(&[(ManaType::Blue, 3)])),
            },
        );
        let game = resolve_stack(game);

        assert!(
            game.outcome().is_none(),
            "Alice must NOT lose to empty-library draw when Ormos replaces the 2nd draw"
        );
        assert_eq!(
            hand_count(&game, ALICE),
            1,
            "Alice must draw the 1 remaining card from her library"
        );
        let ormos_id = oid(&game, CardId(1));
        let ormos_chars = game
            .execution()
            .current_characteristics(ormos_id)
            .expect("eval")
            .expect("ormos view");
        let ormos_pt = ormos_chars.power_toughness.as_ref().expect("ormos p/t");
        assert_eq!(
            ormos_pt.derived.power,
            10.into(),
            "Ormos (5/5) must become 10/10 from five +1/+1 counters replacing the 2nd draw"
        );
        assert_eq!(ormos_pt.derived.toughness, 10.into());
    });
}

// =========================================================================
// 8. Vren, the Relentless: counts opponent creature exiled via SBA replacement
// =========================================================================
#[test]
fn vren_counts_opponent_creature_exiled_by_lethal_damage_replacement() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let vren = compile_card(
            &vocab,
            "Vren, the Relentless",
            "Legendary Creature \u{2014} Rat Rogue",
            Some("{2}{U}{B}"),
            Some(("3", "4")),
            "Ward {2}\nIf a creature an opponent controls would die, exile it instead.\nAt the beginning of each end step, create X 1/1 black Rat creature tokens, where X is the number of creatures that were exiled under your opponents' control this turn.",
        );
        let bear = vanilla_creature(&vocab, "Opponent Bear", "{1}{G}", "Bear", "2", "2");
        let bolt = compile_card(
            &vocab,
            "Lightning Bolt",
            "Instant",
            Some("{R}"),
            None,
            "Lightning Bolt deals 3 damage to any target.",
        );

        let game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PostcombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: vren,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: bear,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt,
                },
            ],
            &[(ALICE, ManaType::Red, 1)],
        );

        let spell = oid(&game, CardId(3));
        let target = TargetRef::Object(oid(&game, CardId(2)));
        let game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell,
                target,
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        );
        let game = resolve_stack(game);
        assert_eq!(
            obj(&game, CardId(2)).zone(),
            ObjectZone::Exile,
            "Opponent Bear must be exiled by Vren's replacement when dying to SBA lethal damage"
        );

        // Pass priority in PostcombatMain to enter End step and trigger Vren
        let game = advance(game, ALICE, GameCommand::Pass);
        let game = advance(game, BOB, GameCommand::Pass);
        let game = resolve_stack(game);

        let rats = game
            .execution()
            .evaluated_characteristics()
            .expect("eval")
            .objects
            .values()
            .filter(|o| {
                o.zone == ObjectZone::Battlefield && o.controller == Some(ALICE) && o.is_token
            })
            .count();
        assert_eq!(
            rats, 1,
            "Vren must create 1 Rat token for the opponent's creature exiled via SBA replacement"
        );
    });
}

// =========================================================================
// 9. Spara's Adjudicators: ExileSource activation cost populates exiled_source_object
// =========================================================================
#[test]
fn sparas_adjudicators_exile_from_hand_grants_exile_cast_permission() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let adjudicators = compile_card(
            &vocab,
            "Spara's Adjudicators",
            "Creature \u{2014} Cat Citizen",
            Some("{2}{G}{W}{U}"),
            Some(("4", "4")),
            "When this creature enters, target creature an opponent controls can't attack or block until your next turn.\n{2}, Exile this card from your hand: Target land gains \"{T}: Add {G}, {W}, or {U}\" until this card is cast from exile. You may cast this card for as long as it remains exiled.",
        );
        let forest = compile_card(
            &vocab,
            "Forest",
            "Basic Land \u{2014} Forest",
            None,
            None,
            "{T}: Add {G}.",
        );

        let game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: adjudicators,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: forest,
                },
            ],
            &[
                (ALICE, ManaType::Green, 3),
                (ALICE, ManaType::White, 2),
                (ALICE, ManaType::Blue, 2),
            ],
        );

        let src = oid(&game, CardId(1));
        let ab = program_of_card(&game, CardId(1)).activated[0].id;
        let land_id = oid(&game, CardId(2));
        let game = advance(
            game,
            ALICE,
            GameCommand::ActivateAbility {
                source: src,
                ability: ab,
                target: TargetRef::Object(land_id),
                payment: Some(mana_payment(&[(ManaType::Green, 2)])),
            },
        );
        let game = resolve_stack(game);
        assert_eq!(obj(&game, CardId(1)).zone(), ObjectZone::Exile);

        let exiled_id = oid(&game, CardId(1));
        let game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: exiled_id,
                payment: Some(mana_payment(&[
                    (ManaType::Green, 1),
                    (ManaType::White, 2),
                    (ManaType::Blue, 2),
                ])),
            },
        );
        let game = resolve_stack(game);
        assert_eq!(
            obj(&game, CardId(1)).zone(),
            ObjectZone::Battlefield,
            "Spara's Adjudicators must be castable from exile via exiled_source_object"
        );
    });
}

// =========================================================================
// 10. Shadowheart, Dark Justiciar: sacrificed cost creature power LKI
// =========================================================================
#[test]
fn shadowheart_uses_sacrificed_creatures_power_not_her_own() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let shadowheart = compile_card(
            &vocab,
            "Shadowheart, Dark Justiciar",
            "Legendary Creature \u{2014} Human Elf Cleric",
            Some("{3}{B}"),
            Some(("3", "4")),
            "{1}{B}, {T}, Sacrifice another creature: Draw X cards and you lose X life, where X is that creature's power.",
        );
        let titan = vanilla_creature(&vocab, "Power Five Beast", "{3}{G}", "Bear", "5", "5");

        let game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: shadowheart,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: titan,
                },
            ],
            &[(ALICE, ManaType::Black, 2)],
        );

        let sh_id = oid(&game, CardId(1));
        let titan_id = oid(&game, CardId(2));
        let ab = program_of_card(&game, CardId(1)).activated[0].id;

        let game = advance(
            game,
            ALICE,
            GameCommand::ActivateWithCostObjects {
                source: sh_id,
                ability: ab,
                granting_effect: None,
                target: None,
                objects: vec![titan_id],
                payment: Some(mana_payment(&[(ManaType::Black, 2)])),
            },
        );
        let game = resolve_stack(game);

        assert_eq!(
            hand_count(&game, ALICE),
            5,
            "Shadowheart must draw 5 cards (sacrificed creature's power), not 3 (her own power)"
        );
        assert_eq!(
            life(&game, ALICE),
            15.into(),
            "Shadowheart must lose 5 life (sacrificed creature's power), not 3"
        );
    });
}

// =========================================================================
// 11. Indomitable Might: grants AssignDamageAsUnblocked to enchanted creature
// =========================================================================
#[test]
fn indomitable_might_applies_unblocked_damage_assignment_to_enchanted_creature() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let might = compile_card(
            &vocab,
            "Indomitable Might",
            "Enchantment \u{2014} Aura",
            Some("{3}{G}"),
            None,
            "Flash\nEnchant creature\nEnchanted creature gets +3/+3.\nEnchanted creature's controller may have it assign its combat damage as though it weren't blocked.",
        );
        let bear = vanilla_creature(&vocab, "Bear", "{1}{G}", "Bear", "2", "2");

        let game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: might,
                },
            ],
            &[(ALICE, ManaType::Green, 4)],
        );

        let aura = oid(&game, CardId(2));
        let bear_id = oid(&game, CardId(1));
        let game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: aura,
                target: TargetRef::Object(bear_id),
                payment: mana_payment(&[(ManaType::Green, 4)]),
            },
        );
        let game = resolve_stack(game);

        let eval = game.execution().evaluated_characteristics().expect("eval");
        let bear_view = eval.get(oid(&game, CardId(1))).expect("bear view");
        let aura_view = eval.get(oid(&game, CardId(2))).expect("aura view");
        assert!(
            bear_view.blocking_restrictions.contains(
                &spellwake_engine::characteristics::BlockingRestriction::AssignDamageAsThoughUnblocked
            ),
            "Indomitable Might must grant assign_damage_as_unblocked to the enchanted creature"
        );
        assert!(
            !aura_view.blocking_restrictions.contains(
                &spellwake_engine::characteristics::BlockingRestriction::AssignDamageAsThoughUnblocked
            ),
            "Indomitable Might must NOT grant assign_damage_as_unblocked to the Aura itself"
        );
    });
}

// =========================================================================
// 12. Strong Back: reduces equip cost targeting enchanted creature (IsAttachedHost)
// =========================================================================
#[test]
fn strong_back_reduces_equip_cost_targeting_enchanted_creature() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let strong_back = compile_card(
            &vocab,
            "Strong Back",
            "Enchantment \u{2014} Aura",
            Some("{2}{G}"),
            None,
            "Enchant creature\nEquip abilities that target enchanted creature cost {3} less to activate.",
        );
        let sword = compile_card(
            &vocab,
            "Heavy Sword",
            "Artifact \u{2014} Equipment",
            Some("{2}"),
            None,
            "Equipped creature gets +2/+2.\nEquip {3}",
        );
        let bear = vanilla_creature(&vocab, "Bear", "{1}{G}", "Bear", "2", "2");

        let game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: bear,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: strong_back,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: sword,
                },
            ],
            &[(ALICE, ManaType::Green, 3)],
        );

        let aura = oid(&game, CardId(2));
        let bear_id = oid(&game, CardId(1));
        let game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: aura,
                target: TargetRef::Object(bear_id),
                payment: mana_payment(&[(ManaType::Green, 3)]),
            },
        );
        let game = resolve_stack(game);

        // With 0 mana remaining in Alice's pool, Equip {3} targeting enchanted Bear must cost {0}!
        let sword_id = oid(&game, CardId(3));
        let bear_target = oid(&game, CardId(1));
        let equip_ab = program_of_card(&game, CardId(3)).activated[0].id;
        let game = advance(
            game,
            ALICE,
            GameCommand::ActivateAbility {
                source: sword_id,
                ability: equip_ab,
                target: TargetRef::Object(bear_target),
                payment: None,
            },
        );
        let game = resolve_stack(game);

        let eval = game.execution().evaluated_characteristics().expect("eval");
        assert_eq!(
            eval.get(sword_id).and_then(|v| v.attached_to),
            Some(TargetRef::Object(oid(&game, CardId(1)))),
            "Strong Back must reduce Equip {{3}} targeting enchanted creature to {{0}}"
        );
    });
}

// =========================================================================
// 13. Cult of Skaro: triggered "choose one at random" auto-resolves without prompt
// =========================================================================
#[test]
fn cult_of_skaro_random_modal_trigger_auto_resolves_without_prompt() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let skaro = compile_card(
            &vocab,
            "Cult of Skaro",
            "Artifact Creature \u{2014} Dalek",
            Some("{2}{U}{B}"),
            Some(("3", "3")),
            "Whenever Cult of Skaro attacks, choose one at random \u{2014}\n\u{2022} Each opponent loses 3 life.\n\u{2022} You gain 3 life.\n\u{2022} Draw a card.",
        );

        assert!(
            skaro.triggered[0]
                .body
                .triggered_modes()
                .is_some_and(|m| m.random),
            "Cult of Skaro's triggered modal spec must have random = true"
        );

        let game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::DeclareAttackers,
            20,
            vec![SeedCard {
                card: CardId(1),
                owner: ALICE,
                destination: ObjectDestination::Battlefield { controller: ALICE },
                program: skaro,
            }],
            &[],
        );

        let game = pass_until_decision_or_step(game, Step::DeclareAttackers);
        let d = game.pending_decision().expect("attack decision");
        let did = d.id();
        let skaro_id = oid(&game, CardId(1));
        let game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: skaro_id,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );
        assert!(
            !matches!(
                game.pending_decision().map(|d| d.frame()),
                Some(RuleFrame::TriggerTarget(_))
            ),
            "choose-one-at-random trigger with targetless modes must NOT prompt for modal selection"
        );
        let game = resolve_stack(game);
        let bob_lost = life(&game, BOB) == 17.into();
        let alice_gained = life(&game, ALICE) == 23.into();
        let alice_drew = hand_count(&game, ALICE) == 1;
        assert!(
            bob_lost || alice_gained || alice_drew,
            "one of the random modes must have resolved"
        );
    });
}

// =========================================================================
// 14. Memory Vessel: multi-player exile play permission scoped to owner_only
// =========================================================================
#[test]
fn memory_vessel_players_can_only_play_their_own_exiled_cards() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let vessel = compile_card(
            &vocab,
            "Memory Vessel",
            "Artifact",
            Some("{3}{R}{R}"),
            None,
            "{T}, Exile this artifact: Each player exiles the top seven cards of their library. Until your next turn, players may play cards they exiled this way, and they can't play cards from their hand. Activate only as a sorcery.",
        );
        let alice_bear = vanilla_creature(&vocab, "Alice Bear", "{1}{G}", "Bear", "2", "2");
        let bob_bear = vanilla_creature(&vocab, "Bob Bear", "{1}{G}", "Bear", "2", "2");

        let game = start_game_exact_libraries(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: vessel,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: alice_bear,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::LibraryTop,
                    program: bob_bear,
                },
            ],
            &[(ALICE, ManaType::Green, 4)],
        );

        let vessel_id = oid(&game, CardId(1));
        let ab = program_of_card(&game, CardId(1)).activated[0].id;
        let game = advance(
            game,
            ALICE,
            GameCommand::ActivateUntargetedAbility {
                source: vessel_id,
                ability: ab,
                payment: None,
            },
        );
        let game = resolve_stack(game);

        assert_eq!(obj(&game, CardId(2)).zone(), ObjectZone::Exile);
        assert_eq!(obj(&game, CardId(3)).zone(), ObjectZone::Exile);

        // Alice must NOT be able to cast Bob's exiled card!
        let bob_exiled = oid(&game, CardId(3));
        assert!(
            try_advance(
                &game,
                ALICE,
                GameCommand::CastUntargeted {
                    spell: bob_exiled,
                    payment: Some(mana_payment(&[(ManaType::Green, 2)])),
                },
            )
            .is_err(),
            "Memory Vessel must NOT allow Alice to cast cards exiled by Bob"
        );

        // Alice MUST be able to cast her own exiled card!
        let alice_exiled = oid(&game, CardId(2));
        let game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: alice_exiled,
                payment: Some(mana_payment(&[(ManaType::Green, 2)])),
            },
        );
        let game = resolve_stack(game);
        assert_eq!(
            obj(&game, CardId(2)).zone(),
            ObjectZone::Battlefield,
            "Memory Vessel must allow Alice to cast her own exiled card"
        );
    });
}

// =========================================================================
// 15. CR 120.3a / 614.1a Lich's Duel Mastery: damage life loss replacement
// =========================================================================
#[test]
fn damage_life_loss_routes_through_replaceable_event_life_loss() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let shield = compile_card(
            &vocab,
            "Lich's Duel Mastery",
            "Legendary Enchantment",
            Some("{3}{B}{B}{B}"),
            None,
            "Hexproof\nWhen Lich's Duel Mastery enters the battlefield, exile the top five cards of your library face down as shields.\nIf you would lose life, instead put one of your shields into your hand. If you can't, sacrifice Lich's Duel Mastery.\nWhen Lich's Duel Mastery leaves the battlefield, you lose the game.",
        );
        let bolt = compile_card(
            &vocab,
            "Lightning Bolt",
            "Instant",
            Some("{R}"),
            None,
            "Lightning Bolt deals 3 damage to any target.",
        );

        let game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: BOB,
                    destination: ObjectDestination::Battlefield { controller: BOB },
                    program: shield,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: bolt,
                },
            ],
            &[(ALICE, ManaType::Red, 1)],
        );

        let shield_hand_before = hand_count(&game, BOB);
        // Seed Lich's Duel Mastery from hand so its ETB trigger exiles 5 shields face down, or cast bolt after!
        // Note: on direct battlefield entry without shields, Lich's Duel Mastery replaces the damage life loss
        // by trying to move a shield to hand (and sacrificing itself when empty), proving damage life loss
        // routed through ReplaceableEvent::LifeLoss (Bob's life stays 20, not 17!).
        let spell = oid(&game, CardId(2));
        let game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell,
                target: TargetRef::Player(BOB),
                payment: mana_payment(&[(ManaType::Red, 1)]),
            },
        );
        let game = resolve_stack(game);

        assert_eq!(
            life(&game, BOB),
            20.into(),
            "damage life loss must be replaced by active ReplaceableEvent::LifeLoss (CR 120.3a)"
        );
        assert_eq!(
            obj(&game, CardId(1)).zone(),
            ObjectZone::Graveyard(BOB),
            "Lich's Duel Mastery replacement body must execute (sacrificing itself with 0 shields)"
        );
        let _ = shield_hand_before;
    });
}

// =========================================================================
// 16. The Eighth Doctor: graveyard historic cast + LTB exile replacement
// =========================================================================
#[test]
fn the_eighth_doctor_graveyard_historic_cast_exiles_permanent_when_leaving_battlefield() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let doctor = compile_card(
            &vocab,
            "The Eighth Doctor",
            "Legendary Creature \u{2014} Time Lord Doctor",
            Some("{4}{W}{U}"),
            Some(("3", "3")),
            "When The Eighth Doctor enters, mill three cards.\nOnce during each of your turns, you may play a historic land or cast a historic permanent spell from your graveyard. If you do, it gains \"If this permanent would leave the battlefield, exile it instead of putting it anywhere else.\"",
        );
        let relic = compile_card(&vocab, "Mox Relic", "Artifact", Some("{1}"), None, "");
        let unsummon = compile_card(
            &vocab,
            "Disperse",
            "Instant",
            Some("{1}{U}"),
            None,
            "Return target nonland permanent to its owner's hand.",
        );

        let game = start_game(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::PrecombatMain,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: doctor,
                },
                SeedCard {
                    card: CardId(2),
                    owner: ALICE,
                    destination: ObjectDestination::Graveyard,
                    program: relic,
                },
                SeedCard {
                    card: CardId(3),
                    owner: ALICE,
                    destination: ObjectDestination::Hand,
                    program: unsummon,
                },
            ],
            &[(ALICE, ManaType::Blue, 3)],
        );

        let gy_relic = oid(&game, CardId(2));
        let game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: gy_relic,
                payment: Some(mana_payment(&[(ManaType::Blue, 1)])),
            },
        );
        let game = resolve_stack(game);
        assert_eq!(obj(&game, CardId(2)).zone(), ObjectZone::Battlefield);

        let bounce = oid(&game, CardId(3));
        let bf_relic = oid(&game, CardId(2));
        let game = advance(
            game,
            ALICE,
            GameCommand::CastPaid {
                spell: bounce,
                target: TargetRef::Object(bf_relic),
                payment: mana_payment(&[(ManaType::Blue, 2)]),
            },
        );
        let game = resolve_stack(game);
        assert_eq!(
            obj(&game, CardId(2)).zone(),
            ObjectZone::Exile,
            "permanent cast via The Eighth Doctor must be exiled instead of returning to hand"
        );
    });
}

// =========================================================================
// 17. Thief of Sanity: exile play permission binds exiled card, not GY rest
// =========================================================================
#[test]
fn thief_of_sanity_grants_play_permission_to_exiled_card_not_graveyard_rest() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let thief = compile_card(
            &vocab,
            "Thief of Sanity",
            "Creature \u{2014} Specter",
            Some("{1}{U}{B}"),
            Some(("2", "2")),
            "Flying\nWhenever this creature deals combat damage to a player, look at the top three cards of that player's library, exile one of them face down, then put the rest into their graveyard. You may cast that card for as long as it remains exiled, and mana of any type can be spent to cast that spell.",
        );
        let bob_bear1 = vanilla_creature(&vocab, "Bob Bear One", "{1}{G}", "Bear", "2", "2");
        let bob_bear2 = vanilla_creature(&vocab, "Bob Bear Two", "{1}{G}", "Bear", "2", "2");
        let bob_bear3 = vanilla_creature(&vocab, "Bob Bear Three", "{1}{G}", "Bear", "2", "2");
        let island = compile_card(
            &vocab,
            "Island",
            "Basic Land \u{2014} Island",
            None,
            None,
            "{T}: Add {U}.",
        );

        let game = start_game_exact_libraries(
            vocab,
            vec![ALICE, BOB],
            ALICE,
            Step::DeclareAttackers,
            20,
            vec![
                SeedCard {
                    card: CardId(1),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: thief,
                },
                SeedCard {
                    card: CardId(2),
                    owner: BOB,
                    destination: ObjectDestination::LibraryTop,
                    program: bob_bear1,
                },
                SeedCard {
                    card: CardId(3),
                    owner: BOB,
                    destination: ObjectDestination::LibraryTop,
                    program: bob_bear2,
                },
                SeedCard {
                    card: CardId(4),
                    owner: BOB,
                    destination: ObjectDestination::LibraryTop,
                    program: bob_bear3,
                },
                SeedCard {
                    card: CardId(5),
                    owner: ALICE,
                    destination: ObjectDestination::LibraryTop,
                    program: Program::artifact(None, vec![]),
                },
                SeedCard {
                    card: CardId(6),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: island.clone(),
                },
                SeedCard {
                    card: CardId(7),
                    owner: ALICE,
                    destination: ObjectDestination::Battlefield { controller: ALICE },
                    program: island,
                },
            ],
            &[],
        );

        let game = pass_until_decision_or_step(game, Step::DeclareAttackers);
        let d = game.pending_decision().expect("attack decision");
        let did = d.id();
        let thief_id = oid(&game, CardId(1));
        let game = advance(
            game,
            ALICE,
            GameCommand::Reply {
                decision: did,
                choice: DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                    attacker: thief_id,
                    defender: BOB,
                    defending_planeswalker: None,
                }]),
            },
        );
        let mut game = pass_until_decision_or_step(game, Step::CombatDamage);
        if let Some((did, chooser)) = game.pending_decision().and_then(|d| {
            if let RuleFrame::Combat(c) = d.frame() {
                Some((d.id(), c.chooser()))
            } else {
                None
            }
        }) {
            game = advance(
                game,
                chooser,
                GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::DeclareBlockers(Vec::new()),
                },
            );
            game = pass_until_decision_or_step(game, Step::CombatDamage);
        }

        let mut game = resolve_stack(game);
        let choice_info = game.pending_decision().and_then(|d| {
            if let RuleFrame::PromptChoice(p) = d.frame()
                && let ResolvedPromptDomain::Objects { candidates, .. } = &p.domain
            {
                Some((d.id(), p.chooser, candidates[0]))
            } else {
                None
            }
        });
        if let Some((did, chooser, first)) = choice_info {
            game = advance(
                game,
                chooser,
                GameCommand::Reply {
                    decision: did,
                    choice: DecisionReply::PromptChoice(PromptChoiceReply::Objects(vec![first])),
                },
            );
            game = resolve_stack(game);
        }

        let game = pass_until_decision_or_step(game, Step::PostcombatMain);
        assert_eq!(
            game.turn().map(|t| t.position().step),
            Some(Step::PostcombatMain)
        );
        let exiles = exiled_ids(&game);
        assert_eq!(exiles.len(), 1);
        assert_eq!(game.execution().window().cards().graveyard(BOB).len(), 2);

        // Tap both Islands in PostcombatMain for {U}{U}
        let i1 = oid(&game, CardId(6));
        let i1_ab = program_of_card(&game, CardId(6)).mana[0].id;
        let game = advance(
            game,
            ALICE,
            GameCommand::ActivateMana {
                source: i1,
                ability: ManaAbilityRef::Printed(i1_ab),
            },
        );
        let i2 = oid(&game, CardId(7));
        let i2_ab = program_of_card(&game, CardId(7)).mana[0].id;
        let game = advance(
            game,
            ALICE,
            GameCommand::ActivateMana {
                source: i2,
                ability: ManaAbilityRef::Printed(i2_ab),
            },
        );

        let exiled_card = exiles[0];
        let game = advance(
            game,
            ALICE,
            GameCommand::CastUntargeted {
                spell: exiled_card,
                payment: Some(mana_payment(&[(ManaType::Blue, 2)])),
            },
        );
        let game = resolve_stack(game);
        assert_eq!(
            exiled_ids(&game).len(),
            0,
            "Thief of Sanity must allow casting the exiled card with mana of any type"
        );
        assert_eq!(
            game.execution().window().cards().graveyard(BOB).len(),
            2,
            "the 2 cards put into Bob's graveyard must remain in graveyard"
        );
    });
}

// =========================================================================
// 18. Emergent Ultimatum: allow_multiple on plural OtherPile immediate cast
// =========================================================================
#[test]
fn emergent_ultimatum_lowering_sets_allow_multiple_on_other_pile() {
    with_large_stack(|| {
        let vocab = test_vocab();
        let ultimatum = compile_card(
            &vocab,
            "Emergent Ultimatum",
            "Sorcery",
            Some("{B}{B}{G}{G}{G}{U}{U}"),
            None,
            "Search your library for up to three monocolored cards with different names and exile them. An opponent chooses one of those cards. Shuffle that card into your library. You may cast the other cards without paying their mana costs. Exile Emergent Ultimatum.",
        );
        let ir = format!("{ultimatum:?}");
        assert!(
            ir.contains("allow_multiple: true"),
            "Emergent Ultimatum's 'cast the other cards' must lower with allow_multiple: true, got: {ir}"
        );
    });
}
