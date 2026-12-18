use super::*;

fn run_single_benchmark_case(rel_file: &str, case_id: &str) {
    let rel_file = rel_file.to_owned();
    let case_id = case_id.to_owned();
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(move || {
            let path = benchmarks_root().join(&rel_file);
            let raw = std::fs::read_to_string(&path).expect("read benchmark json");
            let doc: Value = serde_json::from_str(&raw).expect("parse benchmark json");
            let strict_mode = doc
                .get("strict_mode")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let cards_map = doc
                .get("cards")
                .and_then(Value::as_object)
                .expect("cards object");
            let case = doc
                .get("cases")
                .and_then(Value::as_array)
                .expect("cases array")
                .iter()
                .find(|c| c.get("id").and_then(Value::as_str) == Some(case_id.as_str()))
                .unwrap_or_else(|| panic!("missing case '{case_id}' in {rel_file}"));
            if let Err(err) = BenchmarkSession::run_case_with_mode(cards_map, case, strict_mode) {
                panic!("{rel_file}::{case_id} failed: {err}");
            }
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}

pub(crate) fn negative_control_mutated_assertions_fail_live_runner() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let controls = [
                (
                    "combat-and-sba/bolt-the-tarmogoyf-and-sba-timing.benchmark.json",
                    "object-zone",
                    "zone",
                    serde_json::json!("EXILE"),
                ),
                (
                    "layers-and-sagas/humility-opalescence-timestamps.benchmark.json",
                    "object-stats",
                    "power",
                    serde_json::json!(99),
                ),
                (
                    "replacement-effects/rest-in-peace-and-doubling-season.benchmark.json",
                    "object-zone",
                    "expected",
                    serde_json::json!("HAND"),
                ),
                (
                    "replacement-effects/rest-in-peace-and-doubling-season.benchmark.json",
                    "player-life",
                    "expected",
                    serde_json::json!(99),
                ),
            ];
            for (rel_file, target_kind, target_field, bogus_val) in controls {
                let path = benchmarks_root().join(rel_file);
                let raw = std::fs::read_to_string(&path).expect("read benchmark json");
                let mut doc: Value = serde_json::from_str(&raw).expect("parse benchmark json");
                let cards_map = doc
                    .get("cards")
                    .and_then(Value::as_object)
                    .expect("cards object")
                    .clone();
                let case = doc
                    .get_mut("cases")
                    .and_then(Value::as_array_mut)
                    .and_then(|arr| arr.first_mut())
                    .expect("first case");
                let mut mutated = false;
                if let Some(steps) = case.get_mut("steps").and_then(Value::as_array_mut) {
                    for step in steps {
                        if let Some(assertions) = step
                            .get_mut("checkpoint")
                            .and_then(|cp| cp.get_mut("assertions"))
                            .and_then(Value::as_array_mut)
                        {
                            for assertion in assertions {
                                if assertion.get("kind").and_then(Value::as_str)
                                    == Some(target_kind)
                                    && assertion.get(target_field).is_some()
                                {
                                    assertion[target_field] = bogus_val.clone();
                                    mutated = true;
                                    break;
                                }
                            }
                        }
                        if mutated {
                            break;
                        }
                    }
                }
                assert!(
                    mutated,
                    "negative control failed to find {target_kind}.{target_field} in {rel_file}"
                );
                let res = BenchmarkSession::run_case(&cards_map, case);
                assert!(
                    res.is_err(),
                    "NEGATIVE CONTROL FAILED: mutated assertion in {rel_file} still passed!"
                );
            }
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}

pub(crate) fn cr_616_1_kalitas_and_rest_in_peace_competing_zone_replacement_selection() {
    run_single_benchmark_case(
        "replacement-effects/rain-of-gore-kalitas-and-angraths-marauders.benchmark.json",
        "kalitas-and-rest-in-peace-affected-controller-denies-zombie",
    );
}

pub(crate) fn cr_702_62a_leyline_of_anticipation_enables_instant_speed_suspend() {
    run_single_benchmark_case(
        "zones-and-special-actions/zone-transitions-and-instant-suspend.benchmark.json",
        "leyline-of-anticipation-enables-instant-speed-suspend",
    );
}

pub(crate) fn cr_608_2m_resolving_spell_exiled_by_rest_in_peace() {
    run_single_benchmark_case(
        "zones-and-special-actions/exile-ownership-re-exile-multiplayer-leave-and-aura-protection.benchmark.json",
        "pull-from-eternity-and-rest-in-peace-re-exiles-as-new-object-triggering-war-doctor",
    );
}

pub(crate) fn cr_616_1_zone_op_destroy_with_regeneration_and_competing_zone_replacement() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            // Two creatures controlled by P2: one has an active regeneration shield (from
            // River Boa), the other has none. P1 controls Kalitas, Traitor of Ghet and
            // Rest in Peace. P1 casts Day of Judgment ("Destroy all creatures.").
            // On suspension for the CR 616.1 Select prompt between Kalitas and Rest in Peace,
            // resuming the ZoneOp must NOT re-destroy the already-regenerated River Boa.
            let cards: serde_json::Map<String, Value> = serde_json::from_value(serde_json::json!({
                "kalitas": {
                    "name": "Kalitas, Traitor of Ghet",
                    "mana_cost": "{2}{B}{B}",
                    "type_line": "Legendary Creature \u{2014} Vampire Warrior",
                    "oracle_text": "Lifelink\nIf a nontoken creature an opponent controls would die, instead exile that card and create a 2/2 black Zombie creature token.\n{2}{B}, Sacrifice another Vampire or Zombie: Put two +1/+1 counters on Kalitas, Traitor of Ghet.",
                    "power": "3",
                    "toughness": "4"
                },
                "rip": {
                    "name": "Rest in Peace",
                    "mana_cost": "{1}{W}",
                    "type_line": "Enchantment",
                    "oracle_text": "When Rest in Peace enters, exile all graveyards.\nIf a card or token would be put into a graveyard from anywhere, exile it instead."
                },
                "boa": {
                    "name": "River Boa",
                    "mana_cost": "{1}{G}",
                    "type_line": "Creature \u{2014} Snake",
                    "oracle_text": "Islandwalk\n{G}: Regenerate River Boa.",
                    "power": "2",
                    "toughness": "1"
                },
                "bears": {
                    "name": "Grizzly Bears",
                    "mana_cost": "{1}{G}",
                    "type_line": "Creature \u{2014} Bear",
                    "oracle_text": "",
                    "power": "2",
                    "toughness": "2"
                },
                "day": {
                    "name": "Day of Judgment",
                    "mana_cost": "{2}{W}{W}",
                    "type_line": "Sorcery",
                    "oracle_text": "Destroy all creatures."
                }
            }))
            .expect("cards map");
            let case = serde_json::json!({
                "id": "regen-plus-competing-zone-replacement",
                "initial_state": {
                    "players": [
                        { "id": "p1", "life": 20, "mana_pool": { "W": 2, "C": 2 } },
                        { "id": "p2", "life": 20, "mana_pool": { "G": 1 } }
                    ],
                    "active_player": "p1",
                    "phase_step": "PRECOMBAT_MAIN",
                    "objects": [
                        { "alias": "kalitas", "card": "kalitas", "owner": "p1", "controller": "p1", "zone": "BATTLEFIELD" },
                        { "alias": "rip", "card": "rip", "owner": "p1", "controller": "p1", "zone": "BATTLEFIELD" },
                        { "alias": "boa", "card": "boa", "owner": "p2", "controller": "p2", "zone": "BATTLEFIELD" },
                        { "alias": "bears", "card": "bears", "owner": "p2", "controller": "p2", "zone": "BATTLEFIELD" },
                        { "alias": "day", "card": "day", "owner": "p1", "controller": "p1", "zone": "HAND" }
                    ]
                },
                "steps": [
                    {
                        "step": 1,
                        "action": {
                            "kind": "activate-ability",
                            "actor": "p2",
                            "source": "boa",
                            "description": "P2 activates River Boa's regeneration ability."
                        }
                    },
                    {
                        "step": 2,
                        "action": {
                            "kind": "resolve-all",
                            "actor": "game",
                            "description": "Resolve regeneration shield on River Boa."
                        }
                    },
                    {
                        "step": 3,
                        "action": {
                            "kind": "cast-spell",
                            "actor": "p1",
                            "source": "day",
                            "description": "P1 casts Day of Judgment."
                        }
                    },
                    {
                        "step": 4,
                        "action": {
                            "kind": "choose-replacement-order",
                            "actor": "p2",
                            "order": ["rip", "kalitas"],
                            "description": "P2 chooses Rest in Peace over Kalitas for Grizzly Bears."
                        }
                    },
                    {
                        "step": 5,
                        "action": {
                            "kind": "resolve-all",
                            "actor": "game",
                            "description": "Day of Judgment resolves; River Boa regenerates once and survives tapped, Bears and Kalitas are exiled."
                        },
                        "checkpoint": {
                            "id": "boa-survived-and-bears-exiled",
                            "assertions": [
                                { "kind": "object-zone", "object": "boa", "zone": "BATTLEFIELD" },
                                { "kind": "object-tapped", "object": "boa", "tapped": true },
                                { "kind": "object-zone", "object": "bears", "zone": "EXILE" },
                                { "kind": "object-zone", "object": "kalitas", "zone": "EXILE" },
                                { "kind": "object-zone", "object": "day", "zone": "EXILE" },
                                { "kind": "token-count", "controller": "p1", "count": 0 }
                            ]
                        }
                    }
                ]
            });
            if let Err(err) = BenchmarkSession::run_case(&cards, &case) {
                panic!("regen + competing ZoneReplacement failed: {err}");
            }
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}

pub(crate) fn cr_616_1_resolving_spell_with_competing_graveyard_replacements_prompts_selection() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            // CR 608.2m + CR 616.1: P1 casts an instant while BOTH Rest in Peace and
            // Wheel of Sun and Moon (enchanting P1) are on the battlefield.
            // P1 (affected spell owner) must be offered a CR 616.1 ZoneReplacement::Select
            // prompt and either choice must move the resolving spell to the chosen zone.
            let cards: serde_json::Map<String, Value> = serde_json::from_value(serde_json::json!({
                "rip": {
                    "name": "Rest in Peace",
                    "mana_cost": "{1}{W}",
                    "type_line": "Enchantment",
                    "oracle_text": "When Rest in Peace enters, exile all graveyards.\nIf a card or token would be put into a graveyard from anywhere, exile it instead."
                },
                "wheel": {
                    "name": "Wheel of Sun and Moon",
                    "mana_cost": "{G/W}{G/W}",
                    "type_line": "Enchantment \u{2014} Aura",
                    "oracle_text": "Enchant player\nIf a card would be put into enchanted player's graveyard from anywhere, instead that card is revealed and put on the bottom of that player's library."
                },
                "bolt": {
                    "name": "Lightning Bolt",
                    "mana_cost": "{R}",
                    "type_line": "Instant",
                    "oracle_text": "Lightning Bolt deals 3 damage to any target."
                }
            }))
            .expect("cards map");
            for (first_choice, expected_zone) in [("wheel", "LIBRARY"), ("rip", "EXILE")] {
                let case = serde_json::json!({
                    "id": format!("resolution-exit-choose-{first_choice}"),
                    "initial_state": {
                        "players": [
                            { "id": "p1", "life": 20, "mana_pool": { "R": 1 } },
                            { "id": "p2", "life": 20 }
                        ],
                        "active_player": "p1",
                        "phase_step": "PRECOMBAT_MAIN",
                        "objects": [
                            { "alias": "rip", "card": "rip", "owner": "p2", "controller": "p2", "zone": "BATTLEFIELD" },
                            { "alias": "wheel", "card": "wheel", "owner": "p2", "controller": "p2", "zone": "BATTLEFIELD", "attached_to": "p1" },
                            { "alias": "bolt", "card": "bolt", "owner": "p1", "controller": "p1", "zone": "HAND" }
                        ]
                    },
                    "steps": [
                        {
                            "step": 1,
                            "action": {
                                "kind": "cast-spell",
                                "actor": "p1",
                                "source": "bolt",
                                "target": "p2",
                                "description": "P1 casts Lightning Bolt targeting P2."
                            }
                        },
                        {
                            "step": 2,
                            "action": {
                                "kind": "choose-replacement-order",
                                "actor": "p1",
                                "order": [first_choice],
                                "description": format!("P1 selects {first_choice} for Lightning Bolt's resolution exit.")
                            }
                        },
                        {
                            "step": 3,
                            "action": {
                                "kind": "resolve-all",
                                "actor": "game",
                                "description": "Lightning Bolt resolves and triggers CR 616.1 selection between Wheel and Rest in Peace."
                            },
                            "checkpoint": {
                                "id": "bolt-exited-to-chosen-zone",
                                "assertions": [
                                    { "kind": "player-life", "player": "p2", "life": 17 },
                                    { "kind": "choice-accepted", "actor": "p1" },
                                    { "kind": "object-zone", "object": "bolt", "zone": expected_zone }
                                ]
                            }
                        }
                    ]
                });
                if let Err(err) = BenchmarkSession::run_case(&cards, &case) {
                    panic!("resolution exit CR 616.1 ({first_choice} -> {expected_zone}) failed: {err}");
                }
            }
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}

pub(crate) fn negative_control_seven_new_assertions_and_game_result_reject_mutations() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            let cards: serde_json::Map<String, Value> = serde_json::from_value(serde_json::json!({
                "bear": {
                    "name": "Grizzly Bears",
                    "mana_cost": "{1}{G}",
                    "type_line": "Creature \u{2014} Bear",
                    "oracle_text": "",
                    "power": "2",
                    "toughness": "2"
                },
                "bolt": {
                    "name": "Lightning Bolt",
                    "mana_cost": "{R}",
                    "type_line": "Instant",
                    "oracle_text": "Lightning Bolt deals 3 damage to any target."
                }
            }))
            .expect("cards");
            let case = serde_json::json!({
                "id": "mutation-base",
                "initial_state": {
                    "players": [
                        { "id": "a", "life": 20, "mana_pool": { "R": 1 } },
                        { "id": "b", "life": 20 }
                    ],
                    "active_player": "a",
                    "phase_step": "PRECOMBAT_MAIN",
                    "objects": [
                        { "alias": "bear", "card": "bear", "owner": "b", "controller": "b", "zone": "BATTLEFIELD" },
                        { "alias": "bolt", "card": "bolt", "owner": "a", "controller": "a", "zone": "HAND" }
                    ]
                },
                "steps": []
            });
            let mut session =
                BenchmarkSession::from_case_with_mode(&cards, &case, true).expect("init session");

            // 1. player-poison: passes on 0, fails on 99 with "player-poison("
            session
                .check_assertion(&serde_json::json!({"kind": "player-poison", "player": "a", "counters": 0}))
                .expect("player-poison 0 passes");
            let err = session
                .check_assertion(&serde_json::json!({"kind": "player-poison", "player": "a", "counters": 99}))
                .expect_err("mutated player-poison must fail");
            assert!(err.starts_with("player-poison("), "unexpected err: {err}");

            // 2. player-monarch: passes on null, fails on "a" with "player-monarch:"
            session
                .check_assertion(&serde_json::json!({"kind": "player-monarch", "player": null}))
                .expect("player-monarch null passes");
            let err = session
                .check_assertion(&serde_json::json!({"kind": "player-monarch", "player": "a"}))
                .expect_err("mutated player-monarch must fail");
            assert!(err.starts_with("player-monarch:"), "unexpected err: {err}");

            // 3. day-night: passes on NEITHER, fails on NIGHT with "day-night:"
            session
                .check_assertion(&serde_json::json!({"kind": "day-night", "state": "NEITHER"}))
                .expect("day-night NEITHER passes");
            let err = session
                .check_assertion(&serde_json::json!({"kind": "day-night", "state": "NIGHT"}))
                .expect_err("mutated day-night must fail");
            assert!(err.starts_with("day-night:"), "unexpected err: {err}");

            // 4. emblem-count: passes on 0, fails on 99 with "emblem-count("
            session
                .check_assertion(&serde_json::json!({"kind": "emblem-count", "player": "a", "count": 0}))
                .expect("emblem-count 0 passes");
            let err = session
                .check_assertion(&serde_json::json!({"kind": "emblem-count", "player": "a", "count": 99}))
                .expect_err("mutated emblem-count must fail");
            assert!(err.starts_with("emblem-count("), "unexpected err: {err}");

            // 5. face-down-revealed: passes on false before reveal, fails on true with "face-down-revealed("
            session
                .check_assertion(&serde_json::json!({"kind": "face-down-revealed", "object": "bear", "revealed": false}))
                .expect("face-down-revealed false passes");
            let err = session
                .check_assertion(&serde_json::json!({"kind": "face-down-revealed", "object": "bear", "revealed": true}))
                .expect_err("mutated face-down-revealed must fail");
            assert!(err.starts_with("face-down-revealed("), "unexpected err: {err}");

            // 6. face-down-exile-viewer: passes on null, fails on "a" with "face-down-exile-viewer("
            session
                .check_assertion(&serde_json::json!({"kind": "face-down-exile-viewer", "object": "bear", "viewer": null}))
                .expect("face-down-exile-viewer null passes");
            let err = session
                .check_assertion(&serde_json::json!({"kind": "face-down-exile-viewer", "object": "bear", "viewer": "a"}))
                .expect_err("mutated face-down-exile-viewer must fail");
            assert!(err.starts_with("face-down-exile-viewer("), "unexpected err: {err}");

            // 7. state-unchanged: fails after real state-mutating step with "state-unchanged:"
            let game_before = session.game.clone();
            session
                .execute_action(&serde_json::json!({
                    "kind": "cast-spell",
                    "actor": "a",
                    "source": "bolt",
                    "target": "b",
                    "description": "step"
                }))
                .expect("cast bolt");
            session.last_step_state_unchanged = Some(session.game == game_before);
            let err = session
                .check_assertion(&serde_json::json!({"kind": "state-unchanged"}))
                .expect_err("state-unchanged after cast must fail");
            assert!(err.starts_with("state-unchanged:"), "unexpected err: {err}");

            // Bonus: game-result with missing/invalid operand must fail loudly (no silent pass)
            let err = session
                .check_assertion(&serde_json::json!({"kind": "game-result", "draw": true}))
                .expect_err("game-result without winner/result must fail");
            assert!(err.contains("game-result"), "unexpected err: {err}");
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}

pub(crate) fn strict_mode_prose_stripping_produces_identical_game_state_and_inline_cache_isolates_payloads()
 {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            // 1. Verify P0 #4 inline card cache payload hashing prevents collisions on shared unknown oracle_id.
            let fake_oid = "00000000-0000-4000-8000-000000000099";
            let c1 = serde_json::json!({
                "name": "Test Bear",
                "oracle_id": fake_oid,
                "mana_cost": "{1}{G}",
                "type_line": "Creature \u{2014} Bear",
                "oracle_text": "",
                "power": "2",
                "toughness": "2"
            });
            let c2 = serde_json::json!({
                "name": "Test Bear",
                "oracle_id": fake_oid,
                "mana_cost": "{1}{G}",
                "type_line": "Creature \u{2014} Bear",
                "oracle_text": "Flying",
                "power": "3",
                "toughness": "4"
            });
            let p1 = compile_benchmark_card(&c1).expect("compile c1");
            let p2 = compile_benchmark_card(&c2).expect("compile c2");
            assert_ne!(
                p1, p2,
                "inline card cache must not collide across different payloads"
            );

            // 2. Verify strict_mode produces identical command traces, event traces, and GameState
            //    when ALL prose (name, summary, descriptions, checkpoint ids) is stripped on a real
            //    multi-decision Wave 1 scenario (Fact or Fiction pile split + choice under RoI).
            let pack_path = benchmarks_root()
                .join("multiplayer-and-formats")
                .join("range-of-influence-and-win-loss-scoping.benchmark.json");
            let pack_val: Value = serde_json::from_str(
                &std::fs::read_to_string(&pack_path).expect("read RoI FoF pack"),
            )
            .expect("parse RoI FoF pack");
            let cards = pack_val["cards"].as_object().expect("cards").clone();
            let rich_case = pack_val["cases"]
                .as_array()
                .expect("cases")
                .iter()
                .find(|c| {
                    c["id"]
                        .as_str()
                        .is_some_and(|id| id.contains("fact-or-fiction"))
                })
                .expect("fact-or-fiction case")
                .clone();
            let mut stripped_case = rich_case.clone();
            stripped_case["name"] = Value::String("x".to_owned());
            stripped_case["summary"] = Value::String("x".to_owned());
            if let Some(steps) = stripped_case["steps"].as_array_mut() {
                for st in steps {
                    if let Some(act) = st.get_mut("action").and_then(Value::as_object_mut) {
                        act.insert("description".to_owned(), Value::String("x".to_owned()));
                    }
                    if let Some(cp) = st.get_mut("checkpoint").and_then(Value::as_object_mut) {
                        cp.insert("id".to_owned(), Value::String("x".to_owned()));
                    }
                }
            }

            let sess_rich = BenchmarkSession::run_case_returning_session(&cards, &rich_case, true)
                .expect("rich strict pass");
            let sess_stripped =
                BenchmarkSession::run_case_returning_session(&cards, &stripped_case, true)
                    .expect("stripped strict pass");
            assert!(
                sess_rich.command_trace.len() >= 4 && !sess_rich.event_trace.is_empty(),
                "trace-equivalence test must exercise multi-command/decision resolution"
            );
            assert_eq!(
                sess_rich.command_trace, sess_stripped.command_trace,
                "strict_mode command trace must be invariant under prose stripping"
            );
            assert_eq!(
                sess_rich.event_trace, sess_stripped.event_trace,
                "strict_mode event trace must be invariant under prose stripping"
            );
            assert_eq!(
                sess_rich.game, sess_stripped.game,
                "strict_mode final GameState must be invariant under prose stripping"
            );
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}

pub(crate) fn cr_608_2h_trigger_lki_uses_departure_characteristics_for_etb_copy_and_color_change() {
    let handle = std::thread::Builder::new()
        .name("cr-608-2h-trigger-lki".to_owned())
        .stack_size(128 * 1024 * 1024)
        .spawn(|| {
            // Subtest A: Blue `Clone` enters as a copy of Red `Raging Goblin`, then dies to
            // `Murder` before the color-matching ETB trigger resolves. CR 608.2h must consult its
            // battlefield departure LKI (Red), NOT its stack/before appearance (Blue).
            let cards_a = serde_json::json!({
                "watcher": {
                    "name": "Color Resonance Test",
                    "oracle_id": null,
                    "mana_cost": "{2}",
                    "type_line": "Enchantment",
                    "oracle_text": "Whenever a creature enters, destroy each creature that shares a color with it."
                },
                "clone": {
                    "name": "Clone",
                    "oracle_id": "42226b87-0746-4ebf-9fd0-108d508462af",
                    "mana_cost": "{3}{U}",
                    "type_line": "Creature — Shapeshifter",
                    "oracle_text": "You may have this creature enter as a copy of any creature on the battlefield.",
                    "power": "0",
                    "toughness": "0"
                },
                "goblin": {
                    "name": "Raging Goblin",
                    "oracle_id": null,
                    "mana_cost": "{R}",
                    "type_line": "Creature — Goblin Berserker",
                    "oracle_text": "Haste",
                    "power": "1",
                    "toughness": "1"
                },
                "wizard": {
                    "name": "Fugitive Wizard",
                    "oracle_id": "381fa2a9-69fc-4558-a0ac-fb99c6f8d77f",
                    "mana_cost": "{U}",
                    "type_line": "Creature — Human Wizard",
                    "oracle_text": "",
                    "power": "1",
                    "toughness": "1"
                },
                "murder": {
                    "name": "Murder",
                    "oracle_id": "2c85772a-7b30-4271-8c8f-56436270e923",
                    "mana_cost": "{1}{B}{B}",
                    "type_line": "Instant",
                    "oracle_text": "Destroy target creature."
                }
            });
            let case_a = serde_json::json!({
                "id": "cr608-2h-etb-clone-departure-lki",
                "initial_state": {
                    "active_player": "A",
                    "turn_number": 4,
                    "phase": "PRECOMBAT_MAIN",
                    "players": [
                        {"id": "A", "life": 20, "mana_pool": {"U": 4}},
                        {"id": "B", "life": 20, "mana_pool": {"B": 3}}
                    ],
                    "objects": [
                        {"alias": "watcher", "card": "watcher", "owner": "A", "controller": "A", "zone": "BATTLEFIELD", "entered_turn": 1},
                        {"alias": "goblin", "card": "goblin", "owner": "A", "controller": "A", "zone": "BATTLEFIELD", "entered_turn": 1},
                        {"alias": "wizard", "card": "wizard", "owner": "B", "controller": "B", "zone": "BATTLEFIELD", "entered_turn": 1},
                        {"alias": "clone", "card": "clone", "owner": "A", "controller": "A", "zone": "HAND"},
                        {"alias": "murder", "card": "murder", "owner": "B", "controller": "B", "zone": "HAND"}
                    ]
                },
                "steps": [
                    {"step": 1, "action": {"kind": "cast-spell", "actor": "A", "source": "clone", "description": "Cast Clone."}},
                    {"step": 2, "action": {"kind": "resolve-top", "actor": "A", "choices": {"copy_donor": "goblin"}, "description": "Clone enters copying Red Raging Goblin; watcher triggers."}},
                    {"step": 3, "action": {"kind": "pass-priority", "actor": "A", "description": "Pass priority to B with watcher trigger on stack."}},
                    {"step": 4, "action": {"kind": "cast-spell", "actor": "B", "source": "murder", "target": "clone", "description": "B Murders Red Clone before watcher trigger resolves."}},
                    {"step": 5, "action": {"kind": "resolve-all", "actor": "B", "description": "Resolve Murder and watcher trigger using Clone's Red departure LKI."},
                     "checkpoint": {"id": "red-destroyed-blue-spared", "assertions": [
                         {"kind": "object-zone", "object": "clone", "zone": "GRAVEYARD"},
                         {"kind": "object-zone", "object": "goblin", "zone": "GRAVEYARD"},
                         {"kind": "object-zone", "object": "wizard", "zone": "BATTLEFIELD"}
                     ]}}
                ]
            });
            BenchmarkSession::run_case_with_mode(
                cards_a.as_object().expect("cards object"),
                &case_a,
                true,
            )
            .expect("Subtest A (ETB copy departure LKI) must pass");

            // Subtest B: Green `Grizzly Bears` enters, then `Thoughtlace` turns it Blue, then
            // `Murder` kills it before the ETB trigger resolves. CR 608.2h must consult its
            // post-Thoughtlace departure LKI (Blue), destroying Blue `Fugitive Wizard` and sparing
            // Green `Runeclaw Bear`.
            let cards_b = serde_json::json!({
                "watcher": {
                    "name": "Color Resonance Test",
                    "oracle_id": null,
                    "mana_cost": "{2}",
                    "type_line": "Enchantment",
                    "oracle_text": "Whenever a creature enters, destroy each creature that shares a color with it."
                },
                "bears": {
                    "name": "Grizzly Bears",
                    "oracle_id": null,
                    "mana_cost": "{1}{G}",
                    "type_line": "Creature — Bear",
                    "oracle_text": "",
                    "power": "2",
                    "toughness": "2"
                },
                "runeclaw": {
                    "name": "Runeclaw Bear",
                    "oracle_id": null,
                    "mana_cost": "{1}{G}",
                    "type_line": "Creature — Bear",
                    "oracle_text": "",
                    "power": "2",
                    "toughness": "2"
                },
                "wizard": {
                    "name": "Fugitive Wizard",
                    "oracle_id": "381fa2a9-69fc-4558-a0ac-fb99c6f8d77f",
                    "mana_cost": "{U}",
                    "type_line": "Creature — Human Wizard",
                    "oracle_text": "",
                    "power": "1",
                    "toughness": "1"
                },
                "thoughtlace": {
                    "name": "Thoughtlace",
                    "oracle_id": "6452b6a6-6235-46a3-a712-a26592450438",
                    "mana_cost": "{U}",
                    "type_line": "Instant",
                    "oracle_text": "Target spell or permanent becomes blue."
                },
                "murder": {
                    "name": "Murder",
                    "oracle_id": "2c85772a-7b30-4271-8c8f-56436270e923",
                    "mana_cost": "{1}{B}{B}",
                    "type_line": "Instant",
                    "oracle_text": "Destroy target creature."
                }
            });
            let case_b = serde_json::json!({
                "id": "cr608-2h-color-change-before-departure-lki",
                "initial_state": {
                    "active_player": "A",
                    "turn_number": 4,
                    "phase": "PRECOMBAT_MAIN",
                    "players": [
                        {"id": "A", "life": 20, "mana_pool": {"G": 2, "U": 1}},
                        {"id": "B", "life": 20, "mana_pool": {"B": 3}}
                    ],
                    "objects": [
                        {"alias": "watcher", "card": "watcher", "owner": "A", "controller": "A", "zone": "BATTLEFIELD", "entered_turn": 1},
                        {"alias": "runeclaw", "card": "runeclaw", "owner": "A", "controller": "A", "zone": "BATTLEFIELD", "entered_turn": 1},
                        {"alias": "wizard", "card": "wizard", "owner": "B", "controller": "B", "zone": "BATTLEFIELD", "entered_turn": 1},
                        {"alias": "bears", "card": "bears", "owner": "A", "controller": "A", "zone": "HAND"},
                        {"alias": "thoughtlace", "card": "thoughtlace", "owner": "A", "controller": "A", "zone": "HAND"},
                        {"alias": "murder", "card": "murder", "owner": "B", "controller": "B", "zone": "HAND"}
                    ]
                },
                "steps": [
                    {"step": 1, "action": {"kind": "cast-spell", "actor": "A", "source": "bears", "description": "Cast Grizzly Bears."}},
                    {"step": 2, "action": {"kind": "resolve-top", "actor": "A", "description": "Grizzly Bears enters as Green; watcher trigger goes on stack."}},
                    {"step": 3, "action": {"kind": "cast-spell", "actor": "A", "source": "thoughtlace", "target": "bears", "description": "Turn Grizzly Bears Blue in response."}},
                    {"step": 4, "action": {"kind": "resolve-top", "actor": "A", "description": "Thoughtlace resolves turning Bears Blue."}},
                    {"step": 5, "action": {"kind": "pass-priority", "actor": "A", "description": "Pass priority to B."}},
                    {"step": 6, "action": {"kind": "cast-spell", "actor": "B", "source": "murder", "target": "bears", "description": "B Murders now-Blue Bears."}},
                    {"step": 7, "action": {"kind": "resolve-all", "actor": "B", "description": "Watcher resolves using Blue departure LKI."},
                     "checkpoint": {"id": "blue-destroyed-green-spared", "assertions": [
                         {"kind": "object-zone", "object": "bears", "zone": "GRAVEYARD"},
                         {"kind": "object-zone", "object": "wizard", "zone": "GRAVEYARD"},
                         {"kind": "object-zone", "object": "runeclaw", "zone": "BATTLEFIELD"}
                     ]}}
                ]
            });
            BenchmarkSession::run_case_with_mode(
                cards_b.as_object().expect("cards object"),
                &case_b,
                true,
            )
            .expect("Subtest B (characteristic change before departure LKI) must pass");
        })
        .expect("spawn thread");
    handle.join().expect("thread join");
}

pub(crate) fn pack_lpt_sharding_is_deterministic_disjoint_complete_and_balanced() {
    use super::sharding::{
        PackMeta, assign_packs_lpt, discover_passing_pack_headers, fnv1a64_strings,
        parse_benchmark_shard_str,
    };

    // 1. Shard spec parser validation
    assert_eq!(parse_benchmark_shard_str("").unwrap(), None);
    assert_eq!(parse_benchmark_shard_str("   ").unwrap(), None);
    assert_eq!(parse_benchmark_shard_str("1/1").unwrap(), Some((1, 1)));
    assert_eq!(parse_benchmark_shard_str("3/8").unwrap(), Some((3, 8)));
    for bad in ["0/8", "9/8", "1/0", "abc", "1/2/3", "1/", "/8", "-1/8"] {
        assert!(
            parse_benchmark_shard_str(bad).is_err(),
            "expected invalid shard spec to fail: {bad}"
        );
    }

    // 2. Synthetic unbalanced pack set: verify determinism, disjointness, completeness, and balance
    let synthetic: Vec<PackMeta> = (0..25usize)
        .map(|i| PackMeta {
            path: PathBuf::from(format!("pack-{i:02}.benchmark.json")),
            bench_id: format!("cat/pack-{i:02}"),
            strict_mode: true,
            case_count: ((i * 7) % 19) + 1,
        })
        .collect();
    let max_pack_cases = synthetic.iter().map(|p| p.case_count).max().unwrap();
    for total_shards in [1usize, 4, 8] {
        let mut seen = BTreeSet::new();
        let mut shard_hashes = BTreeSet::new();
        let mut loads = Vec::new();
        for s in 1..=total_shards {
            let assigned = assign_packs_lpt(&synthetic, s, total_shards);
            let assigned_again = assign_packs_lpt(&synthetic, s, total_shards);
            assert_eq!(
                assigned, assigned_again,
                "LPT assignment must be deterministic"
            );
            assert!(
                !assigned.is_empty(),
                "shard {s}/{total_shards} must be non-empty"
            );
            let mut keys = Vec::new();
            let mut load = 0usize;
            for idx in assigned {
                assert!(seen.insert(idx), "pack {idx} assigned to multiple shards");
                let p = &synthetic[idx];
                load += p.case_count;
                keys.push(format!("{}#{}", p.bench_id, p.case_count));
            }
            keys.sort();
            let hash = format!("{:016x}", fnv1a64_strings(&keys));
            assert!(shard_hashes.insert(hash), "shard hashes must be distinct");
            loads.push(load);
        }
        assert_eq!(seen.len(), synthetic.len(), "every pack must be assigned");
        let min_load = *loads.iter().min().unwrap();
        let max_load = *loads.iter().max().unwrap();
        assert!(
            max_load - min_load <= max_pack_cases,
            "LPT imbalance too wide for {total_shards} shards: {loads:?}"
        );
    }

    // 3. Live repository passing corpus across 8 shards: exact disjoint union & sum
    let live_packs = discover_passing_pack_headers();
    assert!(!live_packs.is_empty(), "expected live passing packs");
    let total_cases: usize = live_packs.iter().map(|p| p.case_count).sum();
    let mut seen_live = BTreeSet::new();
    let mut live_hashes = BTreeSet::new();
    let mut sum_cases = 0usize;
    for s in 1..=8 {
        let assigned = assign_packs_lpt(&live_packs, s, 8);
        assert!(!assigned.is_empty(), "live shard {s}/8 must receive packs");
        let mut keys = Vec::new();
        for idx in assigned {
            assert!(
                seen_live.insert(idx),
                "live pack {idx} duplicated across shards"
            );
            let p = &live_packs[idx];
            sum_cases += p.case_count;
            keys.push(format!("{}#{}", p.bench_id, p.case_count));
        }
        keys.sort();
        assert!(
            live_hashes.insert(format!("{:016x}", fnv1a64_strings(&keys))),
            "live shard {s}/8 hash collision"
        );
    }
    assert_eq!(seen_live.len(), live_packs.len());
    assert_eq!(sum_cases, total_cases);
}

pub(crate) fn strict_mode_rejects_malformed_operands_and_funded_taxed_illegal_attack() {
    let handle = std::thread::Builder::new()
        .stack_size(64 * 1024 * 1024)
        .spawn(|| {
            // 1. Funded Ghostly Prison attack tax with `attempt-illegal-attack` must fail as unexpected success.
            let cards_tax = serde_json::json!({
                "grizzly_bears": {
                    "name": "Grizzly Bears",
                    "oracle_id": "2c5f9b4c-0000-0000-0000-000000000001",
                    "mana_cost": "{1}{G}",
                    "type_line": "Creature — Bear",
                    "oracle_text": "",
                    "power": "2",
                    "toughness": "2"
                },
                "ghostly_prison": {
                    "name": "Ghostly Prison",
                    "oracle_id": "2c5f9b4c-0000-0000-0000-000000000002",
                    "mana_cost": "{2}{W}",
                    "type_line": "Enchantment",
                    "oracle_text": "Creatures can't attack you unless their controller pays {2} for each creature they control that's attacking you."
                }
            });
            let case_tax = serde_json::json!({
                "id": "reg-funded-tax-attack",
                "name": "Funded attack tax must fail attempt-illegal-attack",
                "summary": "Regression guard for P1 #3",
                "rules": ["508.1d"],
                "initial_state": {
                    "players": [
                        { "id": "A", "life": 20, "mana_pool": { "C": 2 } },
                        { "id": "B", "life": 20 }
                    ],
                    "active_player": "A",
                    "turn_number": 3,
                    "phase": "DECLARE_ATTACKERS",
                    "objects": [
                        { "alias": "bears", "card": "grizzly_bears", "owner": "A", "controller": "A", "zone": "BATTLEFIELD", "entered_turn": 1 },
                        { "alias": "prison", "card": "ghostly_prison", "owner": "B", "controller": "B", "zone": "BATTLEFIELD", "entered_turn": 1 }
                    ]
                },
                "steps": [
                    {
                        "step": 1,
                        "action": {
                            "kind": "attempt-illegal-attack",
                            "actor": "A",
                            "attackers": [{ "attacker": "bears", "target": "B" }],
                            "description": "A attempts to attack through funded Ghostly Prison."
                        }
                    }
                ],
                "invariants": [{ "id": "inv-tax", "rules": ["508.1d"], "description": "Funded tax succeeds." }]
            });
            let err_tax = BenchmarkSession::run_case_with_mode(
                cards_tax.as_object().unwrap(),
                &case_tax,
                true,
            )
            .expect_err("funded Ghostly Prison attack must fail attempt-illegal-attack");
            assert!(
                err_tax.contains("attempt-illegal-attack unexpectedly succeeded"),
                "unexpected error for funded attack tax: {err_tax}"
            );

            // 2. Strict mode must fail on unknown target or unknown improvise alias in attempt-illegal-cast.
            let pack3_path = benchmarks_root()
                .join("casting-and-costs/cr-702-casting-and-cost-keywords-wave3.benchmark.json");
            let pack3: Value =
                serde_json::from_str(&std::fs::read_to_string(&pack3_path).unwrap()).unwrap();
            let p3_cards = pack3["cards"].as_object().unwrap();

            let mut bad_target_case = pack3["cases"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["id"] == "cr702-137a-spectacle-rejected-without-life-loss")
                .unwrap()
                .clone();
            bad_target_case["steps"][0]["action"]["target"] = serde_json::json!("nonexistent_alias");
            let err_tgt = BenchmarkSession::run_case_with_mode(p3_cards, &bad_target_case, true)
                .expect_err("unknown target alias must fail strict attempt-illegal-cast");
            assert!(
                err_tgt.contains("nonexistent_alias") || err_tgt.contains("unknown"),
                "unexpected error for unknown target: {err_tgt}"
            );

            let mut bad_imp_case = pack3["cases"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["id"] == "cr702-126a-improvise-cannot-pay-colored-mana")
                .unwrap()
                .clone();
            bad_imp_case["steps"][0]["action"]["improvise"] =
                serde_json::json!(["r1", "missing_artifact"]);
            let err_imp = BenchmarkSession::run_case_with_mode(p3_cards, &bad_imp_case, true)
                .expect_err("unknown improvise alias must fail strict attempt-illegal-cast");
            assert!(
                err_imp.contains("missing_artifact"),
                "unexpected error for unknown improvise alias: {err_imp}"
            );

            // 3. Invalid Devour object selection must fail strict mode.
            let pack4_path = benchmarks_root().join(
                "triggers-and-timing/cr-702-etb-counter-and-graveyard-keywords-wave3.benchmark.json",
            );
            let pack4: Value =
                serde_json::from_str(&std::fs::read_to_string(&pack4_path).unwrap()).unwrap();
            let p4_cards = pack4["cards"].as_object().unwrap();
            let mut bad_devour_case = pack4["cases"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["id"] == "cr702-82a-devour-sacrifices-creatures-for-counters")
                .unwrap()
                .clone();
            bad_devour_case["steps"][1]["action"]["choices"]["objects"] =
                serde_json::json!(["b1", "slime"]);
            let err_dev = BenchmarkSession::run_case_with_mode(p4_cards, &bad_devour_case, true)
                .expect_err("ineligible Devour selection must fail strict mode");
            assert!(
                err_dev.contains("slime"),
                "unexpected error for invalid Devour selection: {err_dev}"
            );

            // 4. Unknown Retrace discard, unknown Emerge sacrifice, and invalid attack targets must fail strict mode.
            let mut bad_retrace = pack3["cases"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["id"] == "cr702-81a-retrace-rejects-nonland-discard")
                .unwrap()
                .clone();
            bad_retrace["steps"][0]["action"]["discard"] = serde_json::json!("missing");
            let err_ret = BenchmarkSession::run_case_with_mode(p3_cards, &bad_retrace, true)
                .expect_err("unknown Retrace discard must fail strict mode");
            assert!(
                err_ret.contains("missing"),
                "unexpected error for unknown Retrace discard: {err_ret}"
            );

            let mut bad_emerge = pack3["cases"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["id"] == "cr702-119a-emerge-rejects-noncreature-sacrifice")
                .unwrap()
                .clone();
            bad_emerge["steps"][0]["action"]["sacrifice"] = serde_json::json!("missing");
            let err_emg = BenchmarkSession::run_case_with_mode(p3_cards, &bad_emerge, true)
                .expect_err("unknown Emerge sacrifice must fail strict mode");
            assert!(
                err_emg.contains("missing"),
                "unexpected error for unknown Emerge sacrifice: {err_emg}"
            );

            let mut bad_atk_str = case_tax.clone();
            bad_atk_str["steps"][0]["action"]["attackers"][0]["target"] =
                serde_json::json!("missing");
            let err_atk_str = BenchmarkSession::run_case_with_mode(
                cards_tax.as_object().unwrap(),
                &bad_atk_str,
                true,
            )
            .expect_err("unknown string attack target must fail strict mode");
            assert!(
                err_atk_str.contains("missing"),
                "unexpected error for unknown string attack target: {err_atk_str}"
            );

            let mut bad_atk_num = case_tax.clone();
            bad_atk_num["steps"][0]["action"]["attackers"][0]["target"] = serde_json::json!(32);
            let err_atk_num = BenchmarkSession::run_case_with_mode(
                cards_tax.as_object().unwrap(),
                &bad_atk_num,
                true,
            )
            .expect_err("non-string attack target must fail strict mode");
            assert!(
                err_atk_num.contains("must be a string"),
                "unexpected error for non-string attack target: {err_atk_num}"
            );
        })
        .expect("spawn regression thread");
    handle.join().expect("join regression thread");
}
