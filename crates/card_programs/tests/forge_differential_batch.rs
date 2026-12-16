//! Step 5 Differential Verification Batch (GPL-clean JSON I/O only):
//! Executes live Spellwake `GameState` across all 10 pinned Forge + XMage reference scenarios
//! (4 instant-interaction scenarios / 14 checkpoints + 6 spell-copy scenarios / 38 checkpoints
//! = 52 total checkpoints), compares every normalized observation against retained pinned Forge
//! and XMage JSON evidence traces, and optionally exports fresh schema-v2/v3 native JSON traces
//! to `SPELLWAKE_DIFFERENTIAL_OUT_DIR` for `scripts/run_forge_differential_batch.py`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use spellwake_card_programs::catalog_support::vocabulary_with_extra_subtypes;
use spellwake_card_programs::custom_card::{
    CustomCardCompileInput, CustomCardFaceRules, compile_custom_card,
};
use spellwake_contracts::RulesInteger;
use spellwake_contracts::creature_types::CreatureTypeVocabulary;
use spellwake_contracts::names::NameRules;
use spellwake_engine::{
    combat::CombatRules,
    effects::{CopyTargetChoice, DecisionReply, EffectWindow, SeedCard},
    game::{GameCommand, GameContext, GameId, GameInput, GameState, RuleFrame},
    mana::{FloatingMana, ManaType},
    object_identity::{CardId, ObjectDestination, ObjectId, ObjectZone},
    priority::{PriorityPhase, SeatId},
    program::Program,
    setup::GameSeed,
    stack_window::{StackEntryId, StackKind, WindowPhase},
    targets::TargetRef,
    turn::{Step, TurnStart},
};

#[path = "../../../crates/engine/test_support/creature_vocabulary.rs"]
mod test_vocabulary;

const A: SeatId = SeatId(0);
const B: SeatId = SeatId(1);

fn with_large_stack(f: impl FnOnce() + Send + 'static) {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(f)
        .expect("spawn thread");
    handle.join().expect("thread join");
}

fn full_vocab() -> Arc<CreatureTypeVocabulary> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/domains/rules-engine/benchmarks/reported-cards/creature-vocabulary-20261106.json");
    let base = test_vocabulary::load_vocabulary(&path).expect("pinned benchmark vocabulary");
    Arc::new(vocabulary_with_extra_subtypes(&base))
}

fn compile_card(
    vocab: &CreatureTypeVocabulary,
    name: &str,
    mana_cost: Option<&str>,
    type_line: &str,
    oracle_text: &str,
    pt: Option<(&str, &str)>,
) -> Program {
    let input = CustomCardCompileInput {
        layout: "normal".to_owned(),
        rarity: "common".to_owned(),
        faces: vec![CustomCardFaceRules {
            name: name.to_owned(),
            mana_cost: mana_cost.map(str::to_owned),
            type_line: type_line.to_owned(),
            oracle_text: oracle_text.to_owned(),
            power: pt.map(|(p, _)| p.to_owned()),
            toughness: pt.map(|(_, t)| t.to_owned()),
            loyalty: None,
            defense: None,
            color_indicator: None,
        }],
        set_plugin: None,
    };
    let compiled = compile_custom_card(&input, vocab);
    let prog = compiled
        .program
        .unwrap_or_else(|| panic!("compile {name} failed: {:?}", compiled.report));
    prog.validate(vocab)
        .unwrap_or_else(|e| panic!("validate {name} failed: {e:?}"));
    *prog
}

struct FiveCards {
    bolt: Program,
    unsummon: Program,
    lion: Program,
    counterspell: Program,
    twincast: Program,
    source_sha256: String,
}

fn compile_five_cards(vocab: &CreatureTypeVocabulary) -> FiveCards {
    let defs = [
        (
            "Lightning Bolt",
            Some("{R}"),
            "Instant",
            "Lightning Bolt deals 3 damage to any target.",
            None,
        ),
        (
            "Unsummon",
            Some("{U}"),
            "Instant",
            "Return target creature to its owner's hand.",
            None,
        ),
        (
            "Silvercoat Lion",
            Some("{1}{W}"),
            "Creature — Cat",
            "",
            Some(("2", "2")),
        ),
        (
            "Counterspell",
            Some("{U}{U}"),
            "Instant",
            "Counter target spell.",
            None,
        ),
        (
            "Twincast",
            Some("{U}{U}"),
            "Instant",
            "Copy target instant or sorcery spell. You may choose new targets for the copy.",
            None,
        ),
    ];
    let mut hasher = Sha256::new();
    for (n, mc, tl, ot, pt) in defs {
        hasher.update(format!("{n}|{mc:?}|{tl}|{ot}|{pt:?}\n").as_bytes());
    }
    let source_sha256 = format!("{:x}", hasher.finalize());
    FiveCards {
        bolt: compile_card(vocab, defs[0].0, defs[0].1, defs[0].2, defs[0].3, defs[0].4),
        unsummon: compile_card(vocab, defs[1].0, defs[1].1, defs[1].2, defs[1].3, defs[1].4),
        lion: compile_card(vocab, defs[2].0, defs[2].1, defs[2].2, defs[2].3, defs[2].4),
        counterspell: compile_card(vocab, defs[3].0, defs[3].1, defs[3].2, defs[3].3, defs[3].4),
        twincast: compile_card(vocab, defs[4].0, defs[4].1, defs[4].2, defs[4].3, defs[4].4),
        source_sha256,
    }
}

fn init_diff_game(
    vocab: &Arc<CreatureTypeVocabulary>,
    id: GameId,
    cards: Vec<SeedCard>,
    mana: Vec<FloatingMana>,
) -> GameState {
    let battlefield_order = cards
        .iter()
        .filter(|c| matches!(c.destination, ObjectDestination::Battlefield { .. }))
        .map(|c| c.card)
        .collect();
    let names = Arc::new(NameRules::literal_names());
    let ctx = GameContext::new(
        "step5-diff".into(),
        vocab.rules_revision().into(),
        "0000000000000000000000000000000000000000000000000000000000000000".into(),
        "step5-diff-v1".into(),
        "step5-diff".into(),
        vocab.id(),
        names.id(),
    )
    .expect("context");
    let seed = GameSeed::with_uniform_life(
        vec![A, B],
        A,
        cards,
        battlefield_order,
        mana,
        RulesInteger::from(20),
        CombatRules::UnrestrictedFreeForAll,
        Arc::clone(vocab),
        names,
    );
    GameState::initialize_scheduled(
        id,
        ctx,
        seed,
        TurnStart {
            number: 3,
            step: Step::PrecombatMain,
        },
    )
    .expect("initialize_scheduled")
    .into_state()
}

fn current_id(game: &GameState, card: u64) -> ObjectId {
    game.execution()
        .window()
        .cards()
        .current_identity(CardId(card))
        .unwrap_or_else(|| panic!("missing CardId({card})"))
}

fn stack_entry_of_card(game: &GameState, card: u64) -> StackEntryId {
    game.execution()
        .window()
        .entries()
        .iter()
        .find(|e| {
            matches!(e.kind(), StackKind::CardSpell(obj) if game
                .execution()
                .window()
                .cards()
                .get(*obj)
                .and_then(|o| o.card_id())
                == Some(CardId(card)))
        })
        .unwrap_or_else(|| panic!("missing stack entry for CardId({card})"))
        .id()
}

fn pass_until_holder(mut game: GameState, want: SeatId) -> GameState {
    for _ in 0..8 {
        if let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            game.execution().window().phase()
        {
            if holder == want {
                return game;
            }
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: holder,
                    command: GameCommand::Pass,
                })
                .expect("pass to holder")
                .into_state();
        } else {
            break;
        }
    }
    game
}

fn cast_targeted(mut game: GameState, actor: SeatId, card: u64, target: TargetRef) -> GameState {
    game = pass_until_holder(game, actor);
    let spell = current_id(&game, card);
    game.advance(GameInput {
        basis: game.basis().clone(),
        actor,
        command: GameCommand::Cast { spell, target },
    })
    .unwrap_or_else(|e| panic!("cast CardId({card}) by {actor:?} failed: {e:?}"))
    .into_state()
}

fn resolve_top_entry(mut game: GameState, copy_choice: Option<CopyTargetChoice>) -> GameState {
    let top_id = game
        .execution()
        .window()
        .entries()
        .last()
        .expect("non-empty stack")
        .id();
    let mut choice = copy_choice;
    for _ in 0..16 {
        if let Some(dec) = game.pending_decision().cloned() {
            let reply = match dec.frame() {
                RuleFrame::CopyTargets(_) => {
                    DecisionReply::CopyTargets(choice.take().unwrap_or(CopyTargetChoice::Retain))
                }
                other => panic!("unexpected pending frame during resolve_top: {other:?}"),
            };
            game = game
                .advance(GameInput {
                    basis: game.basis().clone(),
                    actor: dec.chooser(),
                    command: GameCommand::Reply {
                        decision: dec.id(),
                        choice: reply,
                    },
                })
                .expect("reply copy target")
                .into_state();
            continue;
        }
        if !game
            .execution()
            .window()
            .entries()
            .iter()
            .any(|e| e.id() == top_id)
        {
            return game;
        }
        let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
            game.execution().window().phase()
        else {
            panic!("unexpected phase: {:?}", game.execution().window().phase());
        };
        game = game
            .advance(GameInput {
                basis: game.basis().clone(),
                actor: holder,
                command: GameCommand::Pass,
            })
            .expect("pass")
            .into_state();
    }
    panic!("resolve_top_entry did not resolve {top_id:?}");
}

fn seat_label(seat: SeatId) -> &'static str {
    if seat == A { "A" } else { "B" }
}

fn zone_label(zone: ObjectZone) -> &'static str {
    match zone {
        ObjectZone::Hand(_) => "HAND",
        ObjectZone::Stack => "STACK",
        ObjectZone::Battlefield => "BATTLEFIELD",
        ObjectZone::Graveyard(_) => "GRAVEYARD",
        ObjectZone::Exile => "EXILE",
        ObjectZone::Library(_) => "LIBRARY",
        ObjectZone::Command => "COMMAND",
        ObjectZone::Ante => "ANTE",
        ObjectZone::OutsideTheGame(_) => "OUTSIDE_GAME",
        _ => "OTHER",
    }
}

#[derive(Serialize)]
struct CardView {
    alias: &'static str,
    owner: &'static str,
    zone: &'static str,
    damage: Option<i64>,
    power: Option<i64>,
    toughness: Option<i64>,
}

#[derive(Serialize)]
struct InstantStackEntry {
    card: &'static str,
    targets: Vec<&'static str>,
}

#[derive(Serialize)]
struct InstantObservation {
    checkpoint: &'static str,
    stack_bottom_first: Vec<InstantStackEntry>,
    cards: Vec<CardView>,
}

#[derive(Serialize)]
struct CopyStackEntry {
    alias: &'static str,
    kind: &'static str,
    owner: &'static str,
    controller: &'static str,
    targets: Vec<&'static str>,
}

#[derive(Serialize)]
struct CopyObservation {
    checkpoint: &'static str,
    stack_bottom_first: Vec<CopyStackEntry>,
    cards: Vec<CardView>,
}

fn observe_cards(
    exec: &EffectWindow,
    alias_fn: fn(CardId) -> &'static str,
    obj_aliases: &mut BTreeMap<ObjectId, &'static str>,
) -> Vec<CardView> {
    let eval = exec.evaluated_characteristics().expect("eval");
    let mut views = Vec::new();
    for obj in exec.window().cards().iter() {
        let Some(cid) = obj.card_id() else {
            continue;
        };
        let al = alias_fn(cid);
        obj_aliases.insert(obj.id(), al);
        let (damage, power, toughness) = if obj.zone() == ObjectZone::Battlefield {
            let dmg = exec
                .battlefield_marked_damage(obj.id())
                .and_then(|v| v.to_usize())
                .map(|n| n as i64)
                .unwrap_or(0);
            let pt = eval
                .objects
                .get(&obj.id())
                .and_then(|o| o.power_toughness.as_ref());
            (
                Some(dmg),
                pt.and_then(|x| x.derived.power.to_usize())
                    .map(|n| n as i64),
                pt.and_then(|x| x.derived.toughness.to_usize())
                    .map(|n| n as i64),
            )
        } else {
            (None, None, None)
        };
        views.push(CardView {
            alias: al,
            owner: seat_label(obj.owner()),
            zone: zone_label(obj.zone()),
            damage,
            power,
            toughness,
        });
    }
    views.sort_by_key(|c| c.alias);
    views
}

fn observe_instant(
    exec: &EffectWindow,
    checkpoint: &'static str,
    obj_aliases: &mut BTreeMap<ObjectId, &'static str>,
    stack_aliases: &mut BTreeMap<StackEntryId, &'static str>,
) -> InstantObservation {
    let alias_fn = |cid: CardId| match cid.0 {
        1 => "bolt",
        2 => "bounce",
        3 => "lion",
        4 => "counter",
        5 => "rescue",
        _ => panic!("unknown instant CardId({cid:?})"),
    };
    let cards = observe_cards(exec, alias_fn, obj_aliases);
    let mut stack = Vec::new();
    for entry in exec.window().entries() {
        let al = match entry.kind() {
            StackKind::CardSpell(obj) => *obj_aliases.get(obj).expect("card alias"),
            other => panic!("unexpected stack kind: {other:?}"),
        };
        stack_aliases.insert(entry.id(), al);
        let targets = entry
            .targets()
            .targets()
            .iter()
            .map(|t| match t.choice().target {
                TargetRef::Object(oid) => *obj_aliases.get(&oid).expect("obj target alias"),
                TargetRef::Stack(sid) => *stack_aliases.get(&sid).expect("stack target alias"),
                TargetRef::Player(s) => seat_label(s),
            })
            .collect();
        stack.push(InstantStackEntry { card: al, targets });
    }
    InstantObservation {
        checkpoint,
        stack_bottom_first: stack,
        cards,
    }
}

fn observe_copy(
    exec: &EffectWindow,
    checkpoint: &'static str,
    obj_aliases: &mut BTreeMap<ObjectId, &'static str>,
    stack_aliases: &mut BTreeMap<StackEntryId, &'static str>,
) -> CopyObservation {
    let alias_fn = |cid: CardId| match cid.0 {
        1 => "bolt",
        2 => "twincast",
        3 => "counter",
        4 => "bounce",
        5 => "lion1",
        6 => "lion2",
        _ => panic!("unknown copy CardId({cid:?})"),
    };
    let cards = observe_cards(exec, alias_fn, obj_aliases);
    let mut stack = Vec::new();
    for entry in exec.window().entries() {
        let (al, kind, owner) = match entry.kind() {
            StackKind::CardSpell(obj) => {
                let al = *obj_aliases.get(obj).expect("card alias");
                let owner = exec.window().cards().get(*obj).unwrap().owner();
                (al, "card-spell", seat_label(owner))
            }
            StackKind::SpellCopy { .. } => {
                ("bolt-copy", "spell-copy", seat_label(entry.controller()))
            }
            other => panic!("unexpected copy stack kind: {other:?}"),
        };
        stack_aliases.insert(entry.id(), al);
        let targets = entry
            .targets()
            .targets()
            .iter()
            .map(|t| match t.choice().target {
                TargetRef::Object(oid) => *obj_aliases.get(&oid).expect("obj target alias"),
                TargetRef::Stack(sid) => *stack_aliases.get(&sid).expect("stack target alias"),
                TargetRef::Player(s) => seat_label(s),
            })
            .collect();
        stack.push(CopyStackEntry {
            alias: al,
            kind,
            owner,
            controller: seat_label(entry.controller()),
            targets,
        });
    }
    CopyObservation {
        checkpoint,
        stack_bottom_first: stack,
        cards,
    }
}

fn normalize_ref_observation(obs: &Value) -> Value {
    let checkpoint = obs
        .get("checkpoint")
        .and_then(Value::as_str)
        .expect("reference observation missing string 'checkpoint'");
    let stack = obs
        .get("stack_bottom_first")
        .filter(|v| v.is_array())
        .expect("reference observation missing array 'stack_bottom_first'")
        .clone();
    let mut cards: Vec<Value> = obs
        .get("cards")
        .and_then(Value::as_array)
        .expect("reference observation missing array 'cards'")
        .iter()
        .map(|c| {
            let alias = c
                .get("alias")
                .and_then(Value::as_str)
                .expect("reference card missing string 'alias'");
            let owner = c
                .get("owner")
                .and_then(Value::as_str)
                .expect("reference card missing string 'owner'");
            let zone = c
                .get("zone")
                .and_then(Value::as_str)
                .expect("reference card missing string 'zone'");
            serde_json::json!({
                "alias": alias,
                "owner": owner,
                "zone": zone,
                "damage": c.get("damage").expect("reference card missing 'damage'"),
                "power": c.get("power").expect("reference card missing 'power'"),
                "toughness": c.get("toughness").expect("reference card missing 'toughness'"),
            })
        })
        .collect();
    cards.sort_by(|a, b| a["alias"].as_str().cmp(&b["alias"].as_str()));
    serde_json::json!({
        "checkpoint": checkpoint,
        "stack_bottom_first": stack,
        "cards": cards,
    })
}

#[test]
fn step5_live_spellwake_matches_all_10_pinned_forge_and_xmage_reference_scenarios() {
    with_large_stack(|| {
        let vocab = full_vocab();
        let five = compile_five_cards(&vocab);
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");

        // ---- Profile 1: 4 instant-interaction scenarios (14 checkpoints) ----
        let mut instant_scenarios: Vec<Value> = Vec::new();
        for (name, bounce, has_counter, has_rescue) in [
            ("bolt-control", false, false, false),
            ("target-bounce", true, false, false),
            ("counter-bolt", false, true, false),
            ("counter-counter", false, true, true),
        ] {
            let mut seeds = vec![
                SeedCard {
                    card: CardId(1),
                    owner: A,
                    destination: ObjectDestination::Hand,
                    program: five.bolt.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: B,
                    destination: ObjectDestination::Battlefield { controller: B },
                    program: five.lion.clone(),
                },
            ];
            if bounce {
                seeds.push(SeedCard {
                    card: CardId(2),
                    owner: B,
                    destination: ObjectDestination::Hand,
                    program: five.unsummon.clone(),
                });
            }
            if has_counter {
                seeds.push(SeedCard {
                    card: CardId(4),
                    owner: B,
                    destination: ObjectDestination::Hand,
                    program: five.counterspell.clone(),
                });
            }
            if has_rescue {
                seeds.push(SeedCard {
                    card: CardId(5),
                    owner: A,
                    destination: ObjectDestination::Hand,
                    program: five.counterspell.clone(),
                });
            }
            let mut game = init_diff_game(
                &vocab,
                GameId(5001),
                seeds,
                vec![
                    FloatingMana {
                        player: A,
                        mana_type: ManaType::Red,
                        amount: 1.into(),
                    },
                    FloatingMana {
                        player: A,
                        mana_type: ManaType::Blue,
                        amount: 2.into(),
                    },
                    FloatingMana {
                        player: B,
                        mana_type: ManaType::Blue,
                        amount: 2.into(),
                    },
                ],
            );
            let mut obj_aliases = BTreeMap::new();
            let mut stack_aliases = BTreeMap::new();
            let lion = TargetRef::Object(current_id(&game, 3));
            game = cast_targeted(game, A, 1, lion);
            let mut obs = vec![observe_instant(
                game.execution(),
                "bolt-on-stack",
                &mut obj_aliases,
                &mut stack_aliases,
            )];
            if bounce {
                game = cast_targeted(game, B, 2, lion);
                obs.push(observe_instant(
                    game.execution(),
                    "response-on-stack",
                    &mut obj_aliases,
                    &mut stack_aliases,
                ));
                game = resolve_top_entry(game, None);
                obs.push(observe_instant(
                    game.execution(),
                    "after-response",
                    &mut obj_aliases,
                    &mut stack_aliases,
                ));
                game = resolve_top_entry(game, None);
                obs.push(observe_instant(
                    game.execution(),
                    "after-bolt",
                    &mut obj_aliases,
                    &mut stack_aliases,
                ));
            } else if has_counter {
                let bolt_sid = stack_entry_of_card(&game, 1);
                game = cast_targeted(game, B, 4, TargetRef::Stack(bolt_sid));
                obs.push(observe_instant(
                    game.execution(),
                    "counter-on-stack",
                    &mut obj_aliases,
                    &mut stack_aliases,
                ));
                if has_rescue {
                    let counter_sid = stack_entry_of_card(&game, 4);
                    game = cast_targeted(game, A, 5, TargetRef::Stack(counter_sid));
                    obs.push(observe_instant(
                        game.execution(),
                        "rescue-on-stack",
                        &mut obj_aliases,
                        &mut stack_aliases,
                    ));
                    game = resolve_top_entry(game, None);
                    obs.push(observe_instant(
                        game.execution(),
                        "after-rescue",
                        &mut obj_aliases,
                        &mut stack_aliases,
                    ));
                    game = resolve_top_entry(game, None);
                    obs.push(observe_instant(
                        game.execution(),
                        "after-bolt",
                        &mut obj_aliases,
                        &mut stack_aliases,
                    ));
                } else {
                    game = resolve_top_entry(game, None);
                    obs.push(observe_instant(
                        game.execution(),
                        "after-counter",
                        &mut obj_aliases,
                        &mut stack_aliases,
                    ));
                }
            } else {
                game = resolve_top_entry(game, None);
                obs.push(observe_instant(
                    game.execution(),
                    "after-bolt",
                    &mut obj_aliases,
                    &mut stack_aliases,
                ));
            }

            let native_obs_val: Vec<Value> = obs
                .iter()
                .map(|o| serde_json::to_value(o).unwrap())
                .collect();
            for engine in ["forge", "xmage"] {
                let ref_path = root.join(format!("tests/reference/{engine}/evidence/{name}.json"));
                let ref_json: Value =
                    serde_json::from_str(&std::fs::read_to_string(&ref_path).unwrap()).unwrap();
                let ref_obs: Vec<Value> = ref_json["observations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(normalize_ref_observation)
                    .collect();
                assert_eq!(
                    native_obs_val, ref_obs,
                    "Live Spellwake disagreed with pinned {engine} evidence on '{name}'"
                );
            }
            instant_scenarios.push(serde_json::json!({
                "scenario": name,
                "observations": native_obs_val,
            }));
        }

        // ---- Profile 2: 6 spell-copy scenarios (38 checkpoints) ----
        let mut copy_scenarios: Vec<Value> = Vec::new();
        for name in [
            "copy-redirect",
            "counter-original",
            "counter-copy",
            "copy-retain-missing-target",
            "copy-retarget-missing-target",
            "copy-target-departs",
        ] {
            let seeds = vec![
                SeedCard {
                    card: CardId(1),
                    owner: A,
                    destination: ObjectDestination::Hand,
                    program: five.bolt.clone(),
                },
                SeedCard {
                    card: CardId(2),
                    owner: B,
                    destination: ObjectDestination::Hand,
                    program: five.twincast.clone(),
                },
                SeedCard {
                    card: CardId(3),
                    owner: A,
                    destination: ObjectDestination::Hand,
                    program: five.counterspell.clone(),
                },
                SeedCard {
                    card: CardId(4),
                    owner: A,
                    destination: ObjectDestination::Hand,
                    program: five.unsummon.clone(),
                },
                SeedCard {
                    card: CardId(5),
                    owner: B,
                    destination: ObjectDestination::Battlefield { controller: B },
                    program: five.lion.clone(),
                },
                SeedCard {
                    card: CardId(6),
                    owner: A,
                    destination: ObjectDestination::Battlefield { controller: A },
                    program: five.lion.clone(),
                },
            ];
            let mut game = init_diff_game(
                &vocab,
                GameId(5101),
                seeds,
                vec![
                    FloatingMana {
                        player: A,
                        mana_type: ManaType::Red,
                        amount: 1.into(),
                    },
                    FloatingMana {
                        player: A,
                        mana_type: ManaType::Blue,
                        amount: 3.into(),
                    },
                    FloatingMana {
                        player: B,
                        mana_type: ManaType::Blue,
                        amount: 2.into(),
                    },
                ],
            );
            let mut obj_aliases = BTreeMap::new();
            let mut stack_aliases = BTreeMap::new();
            let lion1 = current_id(&game, 5);
            let lion2 = current_id(&game, 6);
            game = cast_targeted(game, A, 1, TargetRef::Object(lion1));
            let bolt_sid = stack_entry_of_card(&game, 1);
            let mut obs = vec![observe_copy(
                game.execution(),
                "bolt-on-stack",
                &mut obj_aliases,
                &mut stack_aliases,
            )];
            game = cast_targeted(game, B, 2, TargetRef::Stack(bolt_sid));
            obs.push(observe_copy(
                game.execution(),
                "twincast-on-stack",
                &mut obj_aliases,
                &mut stack_aliases,
            ));
            if name.contains("missing-target") {
                game = cast_targeted(game, A, 4, TargetRef::Object(lion1));
                obs.push(observe_copy(
                    game.execution(),
                    "bounce-on-stack",
                    &mut obj_aliases,
                    &mut stack_aliases,
                ));
                game = resolve_top_entry(game, None);
                obs.push(observe_copy(
                    game.execution(),
                    "after-bounce",
                    &mut obj_aliases,
                    &mut stack_aliases,
                ));
            }
            let choice = if matches!(name, "copy-retain-missing-target" | "copy-target-departs") {
                CopyTargetChoice::Retain
            } else {
                CopyTargetChoice::Change(TargetRef::Object(lion2))
            };
            game = resolve_top_entry(game, Some(choice));
            obs.push(observe_copy(
                game.execution(),
                "after-copy",
                &mut obj_aliases,
                &mut stack_aliases,
            ));
            if name.starts_with("counter-") {
                let target = if name == "counter-original" {
                    bolt_sid
                } else {
                    game.execution().window().entries().last().unwrap().id()
                };
                game = cast_targeted(game, A, 3, TargetRef::Stack(target));
                obs.push(observe_copy(
                    game.execution(),
                    "counter-on-stack",
                    &mut obj_aliases,
                    &mut stack_aliases,
                ));
                game = resolve_top_entry(game, None);
                obs.push(observe_copy(
                    game.execution(),
                    "after-counter",
                    &mut obj_aliases,
                    &mut stack_aliases,
                ));
            } else {
                if name == "copy-target-departs" {
                    game = cast_targeted(game, A, 4, TargetRef::Object(lion1));
                    obs.push(observe_copy(
                        game.execution(),
                        "bounce-on-stack",
                        &mut obj_aliases,
                        &mut stack_aliases,
                    ));
                    game = resolve_top_entry(game, None);
                    obs.push(observe_copy(
                        game.execution(),
                        "after-bounce",
                        &mut obj_aliases,
                        &mut stack_aliases,
                    ));
                }
                game = resolve_top_entry(game, None);
                obs.push(observe_copy(
                    game.execution(),
                    "after-copy-resolution",
                    &mut obj_aliases,
                    &mut stack_aliases,
                ));
            }
            game = resolve_top_entry(game, None);
            obs.push(observe_copy(
                game.execution(),
                "finished",
                &mut obj_aliases,
                &mut stack_aliases,
            ));

            let native_obs_val: Vec<Value> = obs
                .iter()
                .map(|o| serde_json::to_value(o).unwrap())
                .collect();
            for engine in ["forge", "xmage"] {
                let ref_path = root.join(format!("tests/reference/{engine}/evidence/{name}.json"));
                let ref_json: Value =
                    serde_json::from_str(&std::fs::read_to_string(&ref_path).unwrap()).unwrap();
                let ref_obs: Vec<Value> = ref_json["observations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(normalize_ref_observation)
                    .collect();
                assert_eq!(
                    native_obs_val, ref_obs,
                    "Live Spellwake disagreed with pinned {engine} evidence on '{name}'"
                );
            }
            copy_scenarios.push(serde_json::json!({
                "scenario": name,
                "observations": native_obs_val,
            }));
        }

        // Optional trace export for `scripts/run_forge_differential_batch.py retained-check`.
        if let Some(out_dir) = std::env::var_os("SPELLWAKE_DIFFERENTIAL_OUT_DIR") {
            let raw_out = PathBuf::from(out_dir);
            let out = if raw_out.is_absolute() {
                raw_out
            } else {
                root.join(raw_out)
            };
            std::fs::create_dir_all(&out).expect("create out dir");
            let instant_payload = serde_json::json!({
                "status": "success",
                "data": {
                    "schema_version": 2,
                    "kind": "restricted-instant-interactions",
                    "registry_input": "embedded-four-card-test-subset",
                    "registry_source_sha256": five.source_sha256,
                    "scenarios": instant_scenarios,
                }
            });
            let copy_payload = serde_json::json!({
                "status": "success",
                "data": {
                    "schema_version": 3,
                    "kind": "restricted-spell-copies",
                    "registry_input": "embedded-five-card-test-subset",
                    "registry_source_sha256": five.source_sha256,
                    "scenarios": copy_scenarios,
                }
            });
            std::fs::write(
                out.join("native-instant-interactions.json"),
                serde_json::to_string_pretty(&instant_payload).unwrap(),
            )
            .expect("write native-instant-interactions.json");
            std::fs::write(
                out.join("native-spell-copies.json"),
                serde_json::to_string_pretty(&copy_payload).unwrap(),
            )
            .expect("write native-spell-copies.json");
        }
    });
}
