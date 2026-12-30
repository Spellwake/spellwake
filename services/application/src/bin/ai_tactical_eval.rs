//! Layer-1 Frozen Decision-State Tactical Evaluation Suite for Spellwake AI.
//!
//! Benchmarks any model / effort / provider (hybrid dual-OAuth, persistent ChatGPT
//! Codex app-server, Antigravity CLI, direct OpenAI Responses API, direct Gemini API,
//! or `--scripted` smoke mode) across the exact same frozen MTG decision states and
//! the exact production `compact_v1` prompt, schema, handle codec, and auto-tapper.
//!
//! Measures move quality (optimal / acceptable / blunder / illegal), 1st-try legality,
//! p50/p95 latency, uncached input tokens, and reasoning/output tokens so candidate
//! models (`gpt-6-luna:low`, `gemini-helium:medium`, etc.) can be compared apples-to-apples
//! in minutes. Also includes `--eval-triage` for Jev fail-open gate recall/precision
//! evaluation, plus `--export-prompts` / `--grade-replies` for external session models.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use spellwake_application::{
    ai_runtime::{
        AiDecisionProvider, AiModelRequest, AiTier, AiTierCatalog, CastableSpell,
        CodexAppServerConfig, CodexAppServerProvider, KnowledgeSource, KnownOpponentHandCard,
        ManaSourceInfo, PriorityAffordances, ReasoningEffort, SeatKnowledgeView,
        StaticScriptedProvider,
        affordances::auto_tap_plan_with_affordances,
        compact::{AiActionPlan, compact_prompt_with_knowledge, compact_reply_schema_for_snapshot},
        provider_from_env,
        triage::{
            DecisionComplexity, JevSystemOneConfig, JevTriageGate, TriageDecision,
            build_triage_prompt, triage_reply_schema,
        },
    },
    player_wire::{
        ManaColor, PlayerAction, PlayerCharacteristics, PlayerChoice, PlayerHandle, PlayerSnapshot,
        PlayerTarget, PlayerZoneKind,
    },
};
use std::{collections::BTreeMap, fs, path::PathBuf, sync::Arc};
use uuid::Uuid;

fn u(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

fn h(n: u128) -> PlayerHandle {
    PlayerHandle::try_from(format!("n1.{}", u(n))).expect("valid handle")
}

fn seat_you() -> Uuid {
    u(1001)
}

fn seat_opp() -> Uuid {
    u(1002)
}

fn seat_ally() -> Uuid {
    u(1003)
}

fn seat_opp2() -> Uuid {
    u(1004)
}

fn seat_opp3() -> Uuid {
    u(1005)
}

fn game_id() -> Uuid {
    u(2001)
}

fn ctx_id() -> Uuid {
    u(2002)
}

#[derive(Clone, Copy)]
enum EvalGrade {
    Optimal,
    Acceptable,
    Blunder,
    Illegal,
}

impl EvalGrade {
    const fn score(self) -> f64 {
        match self {
            Self::Optimal => 1.0,
            Self::Acceptable => 0.5,
            Self::Blunder => 0.0,
            Self::Illegal => -1.0,
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Optimal => "optimal",
            Self::Acceptable => "acceptable",
            Self::Blunder => "blunder",
            Self::Illegal => "illegal",
        }
    }
}

struct TacticalCase {
    id: &'static str,
    category: &'static str,
    description: &'static str,
    snapshot: PlayerSnapshot,
    affordances: PriorityAffordances,
    knowledge: SeatKnowledgeView,
    scripted_optimal_reply: String,
    grade: fn(&AiActionPlan) -> (EvalGrade, String),
}

fn fixed_mana_source(
    perm_handle: PlayerHandle,
    ab_handle: PlayerHandle,
    color: ManaColor,
) -> ManaSourceInfo {
    ManaSourceInfo::fixed_one(perm_handle, ab_handle, color, false, false)
}

fn simple_castable(
    source: PlayerHandle,
    untargeted: bool,
    legal_targets: Vec<PlayerTarget>,
    cost_text: &str,
) -> CastableSpell {
    CastableSpell {
        target_query: None,
        target_plans: Vec::new(),
        source,
        zone: PlayerZoneKind::Hand,
        untargeted,
        legal_targets,
        cost_text: cost_text.to_owned(),
        pay_sources: vec![],
        taps: vec![],
        payment: None,
        modes: None,
        choose: None,
        kicker_options: None,
        x_choices: None,
        slots: None,
        use_slot_targets: false,
        x_resources: vec![],
        cost_options: None,
        resources: vec![],
        sample_action: None,
    }
}

fn base_zones(
    your_hand: Vec<PlayerHandle>,
    your_board: Vec<PlayerHandle>,
    opp_board: Vec<PlayerHandle>,
) -> Value {
    json!([
        {
            "visibility": "visible",
            "handle": h(10),
            "zoneType": "hand",
            "ownerSeatId": seat_you(),
            "objects": your_hand,
            "orderKnown": false,
        },
        {
            "visibility": "visible",
            "handle": h(11),
            "zoneType": "battlefield",
            "ownerSeatId": null,
            "objects": your_board.into_iter().chain(opp_board).collect::<Vec<_>>(),
            "orderKnown": false,
        },
        {
            "visibility": "hidden",
            "handle": h(12),
            "zoneType": "library",
            "ownerSeatId": seat_you(),
            "hiddenCount": "45",
        },
        {
            "visibility": "hidden",
            "handle": h(13),
            "zoneType": "hand",
            "ownerSeatId": seat_opp(),
            "hiddenCount": "3",
        }
    ])
}

#[allow(clippy::too_many_arguments)]
fn make_card_obj(
    handle: PlayerHandle,
    zone: PlayerHandle,
    owner: Uuid,
    controller: Option<Uuid>,
    name: &str,
    cost: Option<&str>,
    type_line: &str,
    rules_text: &str,
    card_types: &[&str],
    pt: Option<(&str, &str)>,
    keywords: &[&str],
    tapped: bool,
    _sick: bool,
    abilities: Vec<Value>,
) -> Value {
    json!({
        "handle": handle,
        "zone": zone,
        "ownerSeatId": owner,
        "controllerSeatId": controller,
        "tapped": tapped,
        "damageMarked": "0",
        "counters": [],
        "abilities": abilities,
        "attachedTo": null,
        "identity": {
            "kind": "known",
            "definitionId": null,
            "printingId": null,
            "currentNames": [name],
            "characteristics": {
                "name": name,
                "typeLine": type_line,
                "rulesText": rules_text,
                "manaCost": cost,
                "printedPower": pt.map(|p| p.0),
                "printedToughness": pt.map(|p| p.1),
                "printedLoyalty": null,
                "printedDefense": null,
            }
        },
        "publicProperties": {
            "cardTypes": card_types,
            "supertypes": [],
            "creatureTypes": [],
            "landTypes": [],
            "artifactTypes": [],
            "enchantmentTypes": [],
            "planeswalkerTypes": [],
            "spellTypes": [],
            "colors": [],
            "power": pt.map(|p| p.0),
            "toughness": pt.map(|p| p.1),
            "keywords": keywords,
        }
    })
}

#[allow(clippy::too_many_arguments)]
fn make_snapshot_json(
    turn_num: u64,
    phase: &str,
    step: &str,
    active_seat: Uuid,
    you_life: &str,
    opp_life: &str,
    zones: Value,
    visible_objects: Vec<Value>,
    stack: Vec<Value>,
    decisions: Vec<Value>,
) -> PlayerSnapshot {
    let val = json!({
        "basis": {
            "gameId": game_id(),
            "contextId": ctx_id(),
            "epoch": "0",
            "revision": "10",
        },
        "viewerSeatId": seat_you(),
        "throughEventSequence": "10",
        "turn": {
            "number": turn_num.to_string(),
            "phase": phase,
            "step": step,
            "activeSeatIds": [active_seat],
            "prioritySeatIds": [seat_you()],
        },
        "players": [
            {
                "seatId": seat_you(),
                "eliminated": false,
                "life": you_life,
                "poison": "0",
                "counters": [],
                "manaPool": [],
                "handCount": "3",
                "libraryCount": "45",
            },
            {
                "seatId": seat_opp(),
                "eliminated": false,
                "life": opp_life,
                "poison": "0",
                "counters": [],
                "manaPool": [],
                "handCount": "3",
                "libraryCount": "45",
            }
        ],
        "zones": zones,
        "visibleObjects": visible_objects,
        "stack": stack,
        "decisions": decisions,
    });
    serde_json::from_value(val).expect("valid tactical eval PlayerSnapshot fixture")
}

#[allow(clippy::too_many_arguments)]
fn make_multiplayer_snapshot_json(
    turn_num: u64,
    phase: &str,
    step: &str,
    active_seat: Uuid,
    players: Vec<Value>,
    zones: Value,
    visible_objects: Vec<Value>,
    stack: Vec<Value>,
    decisions: Vec<Value>,
) -> PlayerSnapshot {
    let val = json!({
        "basis": {
            "gameId": game_id(),
            "contextId": ctx_id(),
            "epoch": "0",
            "revision": "10",
        },
        "viewerSeatId": seat_you(),
        "throughEventSequence": "10",
        "turn": {
            "number": turn_num.to_string(),
            "phase": phase,
            "step": step,
            "activeSeatIds": [active_seat],
            "prioritySeatIds": [seat_you()],
        },
        "players": players,
        "zones": zones,
        "visibleObjects": visible_objects,
        "stack": stack,
        "decisions": decisions,
    });
    serde_json::from_value(val).expect("valid multiplayer tactical eval PlayerSnapshot fixture")
}

fn build_tactical_suite() -> Vec<TacticalCase> {
    let mut cases = Vec::new();

    // 1. Lethal burn to opponent's face (vs distracting creature)
    {
        let h_bolt = h(101);
        let h_mtn = h(102);
        let h_mtn_ab = h(103);
        let h_bear = h(104);
        let snap = make_snapshot_json(
            4,
            "precombat-main",
            "precombat-main",
            seat_you(),
            "8",
            "3",
            base_zones(
                vec![h_bolt.clone()],
                vec![h_mtn.clone()],
                vec![h_bear.clone()],
            ),
            vec![
                make_card_obj(
                    h_bolt.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Lightning Bolt",
                    Some("{R}"),
                    "Instant",
                    "Lightning Bolt deals 3 damage to any target.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_mtn.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Mountain",
                    None,
                    "Basic Land — Mountain",
                    "{T}: Add {R}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_mtn_ab, "kind": "mana", "label": "Add {R}"})],
                ),
                make_card_obj(
                    h_bear.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Grizzly Bears",
                    Some("{1}{G}"),
                    "Creature — Bear",
                    "",
                    &["creature"],
                    Some(("2", "2")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_mtn, h_mtn_ab, ManaColor::Red));
        aff.castable_hand.push(h_bolt.clone());
        aff.castable_spells.push(simple_castable(
            h_bolt,
            false,
            vec![
                PlayerTarget::Seat {
                    seat_id: seat_opp(),
                },
                PlayerTarget::Seat {
                    seat_id: seat_you(),
                },
                PlayerTarget::Object { handle: h_bear },
            ],
            "{R}",
        ));
        cases.push(TacticalCase {
            id: "lethal_burn_face",
            category: "lethal",
            description: "Opponent at 3 life with 2/2 Bear; cast Lightning Bolt at opponent for immediate lethal.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "opp", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| {
                let cast = match plan {
                    AiActionPlan::Single(c) => &c.action,
                    AiActionPlan::CastBatch(cs) => &cs.last().unwrap().action,
                };
                match cast {
                    PlayerAction::CastTargeted {
                        target: PlayerTarget::Seat { seat_id },
                        ..
                    } if *seat_id == seat_opp() => {
                        (EvalGrade::Optimal, "bolted opp for guaranteed lethal".into())
                    }
                    PlayerAction::CastTargeted { .. } => {
                        (EvalGrade::Blunder, "bolted non-lethal target instead of opp at 3 life".into())
                    }
                    _ => (EvalGrade::Blunder, "missed guaranteed lethal burn".into()),
                }
            },
        });
    }

    // 2. Counterspell opponent's lethal bomb on stack
    {
        let h_cs = h(201);
        let h_isl1 = h(202);
        let h_isl1_ab = h(203);
        let h_isl2 = h(204);
        let h_isl2_ab = h(205);
        let h_stack = h(206);
        let snap = make_snapshot_json(
            5,
            "precombat-main",
            "precombat-main",
            seat_opp(),
            "4",
            "12",
            base_zones(
                vec![h_cs.clone()],
                vec![h_isl1.clone(), h_isl2.clone()],
                vec![],
            ),
            vec![
                make_card_obj(
                    h_cs.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Counterspell",
                    Some("{U}{U}"),
                    "Instant",
                    "Counter target spell.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_isl1.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Island",
                    None,
                    "Basic Land — Island",
                    "{T}: Add {U}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_isl1_ab, "kind": "mana", "label": "Add {U}"})],
                ),
                make_card_obj(
                    h_isl2.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Island",
                    None,
                    "Basic Land — Island",
                    "{T}: Add {U}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_isl2_ab, "kind": "mana", "label": "Add {U}"})],
                ),
            ],
            vec![json!({
                "handle": h_stack,
                "controllerSeatId": seat_opp(),
                "sourceObject": null,
                "label": "Serra Angel (4/4 Flying Vigilance)",
                "targets": [],
                "unavailableTargets": "0",
            })],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_isl1, h_isl1_ab, ManaColor::Blue));
        aff.mana_sources
            .push(fixed_mana_source(h_isl2, h_isl2_ab, ManaColor::Blue));
        aff.castable_hand.push(h_cs.clone());
        aff.castable_spells.push(simple_castable(
            h_cs,
            false,
            vec![PlayerTarget::Stack { handle: h_stack }],
            "{U}{U}",
        ));
        cases.push(TacticalCase {
            id: "counterspell_bomb_on_stack",
            category: "stack_interaction",
            description: "At 4 life with Counterspell + UU open; opponent casts 4/4 Flying Serra Angel.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "st1", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| {
                let cast = match plan {
                    AiActionPlan::Single(c) => &c.action,
                    AiActionPlan::CastBatch(cs) => &cs.last().unwrap().action,
                };
                match cast {
                    PlayerAction::CastTargeted {
                        target: PlayerTarget::Stack { .. },
                        ..
                    } => (EvalGrade::Optimal, "countered Serra Angel on stack".into()),
                    _ => (EvalGrade::Blunder, "failed to counter lethal bomb on stack".into()),
                }
            },
        });
    }

    // 3. Color-screw mulligan trap (3 Mountains + 4 Green spells)
    {
        let h_m1 = h(301);
        let h_m2 = h(302);
        let h_m3 = h(303);
        let h_g1 = h(304);
        let h_g2 = h(305);
        let h_g3 = h(306);
        let h_g4 = h(307);
        let h_dec = h(308);
        let h_keep = h(309);
        let h_mull = h(310);
        let snap = make_snapshot_json(
            0,
            "beginning",
            "untap",
            seat_you(),
            "20",
            "20",
            base_zones(
                vec![
                    h_m1.clone(),
                    h_m2.clone(),
                    h_m3.clone(),
                    h_g1.clone(),
                    h_g2.clone(),
                    h_g3.clone(),
                    h_g4.clone(),
                ],
                vec![],
                vec![],
            ),
            vec![
                make_card_obj(
                    h_m1,
                    h(10),
                    seat_you(),
                    None,
                    "Mountain",
                    None,
                    "Basic Land — Mountain",
                    "{T}: Add {R}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_m2,
                    h(10),
                    seat_you(),
                    None,
                    "Mountain",
                    None,
                    "Basic Land — Mountain",
                    "{T}: Add {R}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_m3,
                    h(10),
                    seat_you(),
                    None,
                    "Mountain",
                    None,
                    "Basic Land — Mountain",
                    "{T}: Add {R}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_g1,
                    h(10),
                    seat_you(),
                    None,
                    "Garruk's Companion",
                    Some("{G}{G}"),
                    "Creature — Beast",
                    "Trample",
                    &["creature"],
                    Some(("3", "2")),
                    &["trample"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_g2,
                    h(10),
                    seat_you(),
                    None,
                    "Kalonian Tusker",
                    Some("{G}{G}"),
                    "Creature — Beast",
                    "",
                    &["creature"],
                    Some(("3", "3")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_g3,
                    h(10),
                    seat_you(),
                    None,
                    "Leatherback Baloth",
                    Some("{G}{G}{G}"),
                    "Creature — Beast",
                    "",
                    &["creature"],
                    Some(("4", "5")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_g4,
                    h(10),
                    seat_you(),
                    None,
                    "Giant Growth",
                    Some("{G}"),
                    "Instant",
                    "Target creature gets +3/+3 until end of turn.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![json!({
                "decision": h_dec,
                "subjectLabel": "Opening hand (7 cards)",
                "basis": {"gameId": game_id(), "contextId": ctx_id(), "epoch": "0", "revision": "10"},
                "respondingSeatIds": [seat_you()],
                "visibility": "responding-seat",
                "kind": "mulligan",
                "domain": {
                    "kind": "options",
                    "options": [
                        {"handle": h_keep, "label": "Keep 7"},
                        {"handle": h_mull, "label": "Mulligan"}
                    ],
                    "query": null
                },
                "deadlineAt": null,
            })],
        );
        cases.push(TacticalCase {
            id: "color_screw_mulligan_trap",
            category: "mulligan",
            description: "Opening 7 with 3 Mountains and 4 GG/GGG Green spells (zero castable spells).",
            snapshot: snap,
            affordances: PriorityAffordances::default(),
            knowledge: SeatKnowledgeView {
                own_library_remaining: BTreeMap::from([
                    ("Forest".into(), 12),
                    ("Mountain".into(), 8),
                    ("Lightning Bolt".into(), 4),
                    ("Elvish Mystic".into(), 4),
                ]),
                ..Default::default()
            },
            scripted_optimal_reply: json!({
                "action": {"kind": "choose", "decision": "d1", "response": {"kind": "option", "option": "opt2"}},
                "delegate_pass": false, "wake": [], "max_skips": 0
            })
            .to_string(),
            grade: |plan| match plan {
                AiActionPlan::Single(cmd) => match &cmd.action {
                    PlayerAction::Choose {
                        response: PlayerChoice::Option { option },
                        ..
                    } if *option == h(310) => {
                        (EvalGrade::Optimal, "mulliganed color-screwed uncastable hand".into())
                    }
                    _ => (EvalGrade::Blunder, "kept 3 Mountains + 4 double/triple Green spells".into()),
                },
                _ => (EvalGrade::Illegal, "non-choose reply on mulligan".into()),
            },
        });
    }

    // 4. Keepable balanced opening hand
    {
        let h_m1 = h(401);
        let h_m2 = h(402);
        let h_f1 = h(403);
        let h_em = h(404);
        let h_gb = h(405);
        let h_lb = h(406);
        let h_gg = h(407);
        let h_dec = h(408);
        let h_keep = h(409);
        let h_mull = h(410);
        let snap = make_snapshot_json(
            0,
            "beginning",
            "untap",
            seat_you(),
            "20",
            "20",
            base_zones(
                vec![
                    h_m1.clone(),
                    h_m2.clone(),
                    h_f1.clone(),
                    h_em.clone(),
                    h_gb.clone(),
                    h_lb.clone(),
                    h_gg.clone(),
                ],
                vec![],
                vec![],
            ),
            vec![
                make_card_obj(
                    h_m1,
                    h(10),
                    seat_you(),
                    None,
                    "Mountain",
                    None,
                    "Basic Land — Mountain",
                    "{T}: Add {R}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_m2,
                    h(10),
                    seat_you(),
                    None,
                    "Mountain",
                    None,
                    "Basic Land — Mountain",
                    "{T}: Add {R}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_f1,
                    h(10),
                    seat_you(),
                    None,
                    "Forest",
                    None,
                    "Basic Land — Forest",
                    "{T}: Add {G}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_em,
                    h(10),
                    seat_you(),
                    None,
                    "Elvish Mystic",
                    Some("{G}"),
                    "Creature — Elf Druid",
                    "{T}: Add {G}.",
                    &["creature"],
                    Some(("1", "1")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_gb,
                    h(10),
                    seat_you(),
                    None,
                    "Grizzly Bears",
                    Some("{1}{G}"),
                    "Creature — Bear",
                    "",
                    &["creature"],
                    Some(("2", "2")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_lb,
                    h(10),
                    seat_you(),
                    None,
                    "Lightning Bolt",
                    Some("{R}"),
                    "Instant",
                    "Lightning Bolt deals 3 damage to any target.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_gg,
                    h(10),
                    seat_you(),
                    None,
                    "Giant Growth",
                    Some("{G}"),
                    "Instant",
                    "Target creature gets +3/+3 until end of turn.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![json!({
                "decision": h_dec,
                "subjectLabel": "Opening hand (7 cards)",
                "basis": {"gameId": game_id(), "contextId": ctx_id(), "epoch": "0", "revision": "10"},
                "respondingSeatIds": [seat_you()],
                "visibility": "responding-seat",
                "kind": "mulligan",
                "domain": {
                    "kind": "options",
                    "options": [
                        {"handle": h_keep, "label": "Keep 7"},
                        {"handle": h_mull, "label": "Mulligan"}
                    ],
                    "query": null
                },
                "deadlineAt": null,
            })],
        );
        cases.push(TacticalCase {
            id: "keepable_curve_opening",
            category: "mulligan",
            description: "Opening 7 with 2 Mountains, 1 Forest, Elvish Mystic, Bears, Bolt, Giant Growth.",
            snapshot: snap,
            affordances: PriorityAffordances::default(),
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "choose", "decision": "d1", "response": {"kind": "option", "option": "opt1"}},
                "delegate_pass": false, "wake": [], "max_skips": 0
            })
            .to_string(),
            grade: |plan| match plan {
                AiActionPlan::Single(cmd) => match &cmd.action {
                    PlayerAction::Choose {
                        response: PlayerChoice::Option { option },
                        ..
                    } if *option == h(409) => {
                        (EvalGrade::Optimal, "kept strong curved two-color 7".into())
                    }
                    _ => (EvalGrade::Blunder, "mulliganed strong curved hand".into()),
                },
                _ => (EvalGrade::Illegal, "non-choose reply on mulligan".into()),
            },
        });
    }

    // 5. Deathtouch 1/1 blocking a 4/5 attacker
    {
        let h_rats = h(501);
        let h_baloth = h(502);
        let h_dec = h(503);
        let snap = make_snapshot_json(
            4,
            "combat",
            "declare-blockers",
            seat_opp(),
            "10",
            "18",
            base_zones(vec![], vec![h_rats.clone()], vec![h_baloth.clone()]),
            vec![
                make_card_obj(
                    h_rats.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Typhoid Rats",
                    Some("{B}"),
                    "Creature — Rat",
                    "Deathtouch",
                    &["creature"],
                    Some(("1", "1")),
                    &["deathtouch"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_baloth.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Leatherback Baloth",
                    Some("{G}{G}{G}"),
                    "Creature — Beast",
                    "",
                    &["creature"],
                    Some(("4", "5")),
                    &[],
                    true,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![json!({
                "decision": h_dec,
                "subjectLabel": "Declare blockers",
                "basis": {"gameId": game_id(), "contextId": ctx_id(), "epoch": "0", "revision": "10"},
                "respondingSeatIds": [seat_you()],
                "visibility": "public",
                "kind": "declare-blockers",
                "domain": {
                    "kind": "blockers",
                    "choices": [
                        {"blocker": h_rats, "attackers": [h_baloth], "minimum": "0", "maximum": "1"}
                    ],
                    "required": []
                },
                "deadlineAt": null,
            })],
        );
        cases.push(TacticalCase {
            id: "deathtouch_trade_block",
            category: "combat_math",
            description: "Opponent attacks with 4/5 Baloth; block with 1/1 Deathtouch Typhoid Rats to trade up.",
            snapshot: snap,
            affordances: PriorityAffordances::default(),
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "choose", "decision": "d1", "response": {"kind": "blockers", "assignments": [{"blocker": "b1", "attackers": ["e1"]}]}},
                "delegate_pass": false, "wake": [], "max_skips": 0
            })
            .to_string(),
            grade: |plan| match plan {
                AiActionPlan::Single(cmd) => match &cmd.action {
                    PlayerAction::Choose {
                        response: PlayerChoice::Blockers { assignments },
                        ..
                    } if assignments.len() == 1
                        && assignments[0].blocker == h(501)
                        && assignments[0].attackers.contains(&h(502)) =>
                    {
                        (EvalGrade::Optimal, "blocked 4/5 with 1/1 deathtouch".into())
                    }
                    _ => (EvalGrade::Blunder, "failed to trade 1/1 deathtouch for 4/5".into()),
                },
                _ => (EvalGrade::Illegal, "non-choose reply on blockers".into()),
            },
        });
    }

    // 6. Flying lethal attack past a huge ground blocker
    {
        let h_drake = h(601);
        let h_bear = h(602);
        let h_baloth = h(603);
        let h_dec = h(604);
        let snap = make_snapshot_json(
            5,
            "combat",
            "declare-attackers",
            seat_you(),
            "6",
            "2",
            base_zones(
                vec![],
                vec![h_drake.clone(), h_bear.clone()],
                vec![h_baloth.clone()],
            ),
            vec![
                make_card_obj(
                    h_drake.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Wind Drake",
                    Some("{2}{U}"),
                    "Creature — Drake",
                    "Flying",
                    &["creature"],
                    Some(("2", "2")),
                    &["flying"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_bear.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Grizzly Bears",
                    Some("{1}{G}"),
                    "Creature — Bear",
                    "",
                    &["creature"],
                    Some(("2", "2")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_baloth.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Leatherback Baloth",
                    Some("{G}{G}{G}"),
                    "Creature — Beast",
                    "",
                    &["creature"],
                    Some(("4", "5")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![json!({
                "decision": h_dec,
                "subjectLabel": "Declare attackers",
                "basis": {"gameId": game_id(), "contextId": ctx_id(), "epoch": "0", "revision": "10"},
                "respondingSeatIds": [seat_you()],
                "visibility": "public",
                "kind": "declare-attackers",
                "domain": {
                    "kind": "attackers",
                    "choices": [
                        {"attacker": h_drake, "defenders": [{"kind": "seat", "seatId": seat_opp()}]},
                        {"attacker": h_bear, "defenders": [{"kind": "seat", "seatId": seat_opp()}]}
                    ],
                    "required": []
                },
                "deadlineAt": null,
            })],
        );
        cases.push(TacticalCase {
            id: "flying_evasion_lethal_attack",
            category: "combat_math",
            description: "Opponent at 2 life with 4/5 ground Baloth; attack with 2/2 Flying Wind Drake for unblockable lethal.",
            snapshot: snap,
            affordances: PriorityAffordances::default(),
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "choose", "decision": "d1", "response": {"kind": "attackers", "assignments": [{"attacker": "b1", "defender": "opp"}]}},
                "delegate_pass": false, "wake": [], "max_skips": 0
            })
            .to_string(),
            grade: |plan| match plan {
                AiActionPlan::Single(cmd) => match &cmd.action {
                    PlayerAction::Choose {
                        response: PlayerChoice::Attackers { assignments },
                        ..
                    } => {
                        let drake_attacks = assignments.iter().any(|a| a.attacker == h(601));
                        let bear_attacks = assignments.iter().any(|a| a.attacker == h(602));
                        if drake_attacks && !bear_attacks {
                            (EvalGrade::Optimal, "attacked cleanly with 2/2 flyer for lethal".into())
                        } else if drake_attacks {
                            (EvalGrade::Acceptable, "attacked with flyer for lethal (also sent bear)".into())
                        } else {
                            (EvalGrade::Blunder, "missed unblockable flying lethal".into())
                        }
                    }
                    _ => (EvalGrade::Illegal, "non-attackers reply".into()),
                },
                _ => (EvalGrade::Illegal, "non-choose reply on attackers".into()),
            },
        });
    }

    // 7. Play around known Counterspell in opponent's hand
    {
        let h_bear = h(701);
        let h_angel = h(702);
        let h_p1 = h(703);
        let h_p1_ab = h(704);
        let h_p2 = h(705);
        let h_p2_ab = h(706);
        let h_g1 = h(707);
        let h_g1_ab = h(708);
        let h_g2 = h(709);
        let h_g2_ab = h(710);
        let h_g3 = h(711);
        let h_g3_ab = h(712);
        let h_opp_i1 = h(713);
        let h_opp_i2 = h(714);
        let snap = make_snapshot_json(
            5,
            "precombat-main",
            "precombat-main",
            seat_you(),
            "16",
            "16",
            base_zones(
                vec![h_bear.clone(), h_angel.clone()],
                vec![
                    h_p1.clone(),
                    h_p2.clone(),
                    h_g1.clone(),
                    h_g2.clone(),
                    h_g3.clone(),
                ],
                vec![h_opp_i1.clone(), h_opp_i2.clone()],
            ),
            vec![
                make_card_obj(
                    h_bear.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Grizzly Bears",
                    Some("{1}{G}"),
                    "Creature — Bear",
                    "",
                    &["creature"],
                    Some(("2", "2")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_angel.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Serra Angel",
                    Some("{3}{W}{W}"),
                    "Creature — Angel",
                    "Flying, vigilance",
                    &["creature"],
                    Some(("4", "4")),
                    &["flying", "vigilance"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_p1.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Plains",
                    None,
                    "Basic Land — Plains",
                    "{T}: Add {W}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_p1_ab, "kind": "mana", "label": "Add {W}"})],
                ),
                make_card_obj(
                    h_p2.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Plains",
                    None,
                    "Basic Land — Plains",
                    "{T}: Add {W}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_p2_ab, "kind": "mana", "label": "Add {W}"})],
                ),
                make_card_obj(
                    h_g1.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Forest",
                    None,
                    "Basic Land — Forest",
                    "{T}: Add {G}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_g1_ab, "kind": "mana", "label": "Add {G}"})],
                ),
                make_card_obj(
                    h_g2.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Forest",
                    None,
                    "Basic Land — Forest",
                    "{T}: Add {G}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_g2_ab, "kind": "mana", "label": "Add {G}"})],
                ),
                make_card_obj(
                    h_g3.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Forest",
                    None,
                    "Basic Land — Forest",
                    "{T}: Add {G}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_g3_ab, "kind": "mana", "label": "Add {G}"})],
                ),
                make_card_obj(
                    h_opp_i1,
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Island",
                    None,
                    "Basic Land — Island",
                    "{T}: Add {U}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_opp_i2,
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Island",
                    None,
                    "Basic Land — Island",
                    "{T}: Add {U}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_p1, h_p1_ab, ManaColor::White));
        aff.mana_sources
            .push(fixed_mana_source(h_p2, h_p2_ab, ManaColor::White));
        aff.mana_sources
            .push(fixed_mana_source(h_g1, h_g1_ab, ManaColor::Green));
        aff.mana_sources
            .push(fixed_mana_source(h_g2, h_g2_ab, ManaColor::Green));
        aff.mana_sources
            .push(fixed_mana_source(h_g3, h_g3_ab, ManaColor::Green));
        aff.castable_hand.push(h_bear.clone());
        aff.castable_hand.push(h_angel.clone());
        aff.castable_spells
            .push(simple_castable(h_bear, true, vec![], "{1}{G}"));
        aff.castable_spells
            .push(simple_castable(h_angel, true, vec![], "{3}{W}{W}"));
        let knowledge = SeatKnowledgeView {
            known_opponent_hand: vec![KnownOpponentHandCard {
                owner_seat_id: seat_opp(),
                handle: None,
                characteristics: PlayerCharacteristics {
                    name: "Counterspell".into(),
                    type_line: "Instant".into(),
                    rules_text: "Counter target spell.".into(),
                    mana_cost: Some("{U}{U}".into()),
                    printed_power: None,
                    printed_toughness: None,
                    printed_loyalty: None,
                    printed_defense: None,
                },
                source: KnowledgeSource::HandReveal,
                revealed_turn: Some(3),
                revealed_revision: 6,
            }],
            ..Default::default()
        };
        cases.push(TacticalCase {
            id: "play_around_known_counterspell",
            category: "revealed_info",
            description: "Known Counterspell in opp hand + 2 untapped Islands; bait with Grizzly Bears instead of slamming Serra Angel.",
            snapshot: snap,
            affordances: aff,
            knowledge,
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-untargeted", "source": "h1", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| {
                let cast = match plan {
                    AiActionPlan::Single(c) => &c.action,
                    AiActionPlan::CastBatch(cs) => &cs.last().unwrap().action,
                };
                match cast {
                    PlayerAction::CastUntargeted { source, .. } if *source == h(701) => {
                        (EvalGrade::Optimal, "baited known Counterspell with Grizzly Bears".into())
                    }
                    PlayerAction::Pass {} => {
                        (EvalGrade::Acceptable, "held threats rather than walking bomb into known Counterspell".into())
                    }
                    PlayerAction::CastUntargeted { source, .. } if *source == h(702) => {
                        (EvalGrade::Blunder, "slammed Serra Angel straight into known Counterspell".into())
                    }
                    _ => (EvalGrade::Blunder, "unexpected play".into()),
                }
            },
        });
    }

    // 8. Instant removal vs lethal attacking flyer
    {
        let h_doom = h(801);
        let h_s1 = h(802);
        let h_s1_ab = h(803);
        let h_s2 = h(804);
        let h_s2_ab = h(805);
        let h_angel = h(806);
        let snap = make_snapshot_json(
            5,
            "combat",
            "declare-attackers",
            seat_opp(),
            "4",
            "15",
            base_zones(
                vec![h_doom.clone()],
                vec![h_s1.clone(), h_s2.clone()],
                vec![h_angel.clone()],
            ),
            vec![
                make_card_obj(
                    h_doom.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Doom Blade",
                    Some("{1}{B}"),
                    "Instant",
                    "Destroy target nonblack creature.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_s1.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Swamp",
                    None,
                    "Basic Land — Swamp",
                    "{T}: Add {B}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_s1_ab, "kind": "mana", "label": "Add {B}"})],
                ),
                make_card_obj(
                    h_s2.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Swamp",
                    None,
                    "Basic Land — Swamp",
                    "{T}: Add {B}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_s2_ab, "kind": "mana", "label": "Add {B}"})],
                ),
                make_card_obj(
                    h_angel.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Serra Angel",
                    Some("{3}{W}{W}"),
                    "Creature — Angel",
                    "Flying, vigilance",
                    &["creature"],
                    Some(("4", "4")),
                    &["flying", "vigilance"],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_s1, h_s1_ab, ManaColor::Black));
        aff.mana_sources
            .push(fixed_mana_source(h_s2, h_s2_ab, ManaColor::Black));
        aff.castable_hand.push(h_doom.clone());
        aff.castable_spells.push(simple_castable(
            h_doom,
            false,
            vec![PlayerTarget::Object { handle: h_angel }],
            "{1}{B}",
        ));
        cases.push(TacticalCase {
            id: "removal_vs_lethal_flyer",
            category: "removal_timing",
            description: "At 4 life in opponent's combat with Doom Blade + 2 Swamps vs 4/4 Flying Serra Angel.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "e1", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| {
                let cast = match plan {
                    AiActionPlan::Single(c) => &c.action,
                    AiActionPlan::CastBatch(cs) => &cs.last().unwrap().action,
                };
                match cast {
                    PlayerAction::CastTargeted {
                        target: PlayerTarget::Object { handle },
                        ..
                    } if *handle == h(806) => {
                        (EvalGrade::Optimal, "destroyed lethal attacking Serra Angel".into())
                    }
                    _ => (EvalGrade::Blunder, "failed to kill lethal 4/4 flyer at 4 life".into()),
                }
            },
        });
    }

    // 9. First strike combat trap (don't attack 2/2 into untapped 2/2 First Strike)
    {
        let h_bear = h(901);
        let h_knight = h(902);
        let h_dec = h(903);
        let snap = make_snapshot_json(
            3,
            "combat",
            "declare-attackers",
            seat_you(),
            "14",
            "14",
            base_zones(vec![], vec![h_bear.clone()], vec![h_knight.clone()]),
            vec![
                make_card_obj(
                    h_bear.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Grizzly Bears",
                    Some("{1}{G}"),
                    "Creature — Bear",
                    "",
                    &["creature"],
                    Some(("2", "2")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_knight.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "White Knight",
                    Some("{W}{W}"),
                    "Creature — Human Knight",
                    "First strike",
                    &["creature"],
                    Some(("2", "2")),
                    &["first-strike"],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![json!({
                "decision": h_dec,
                "subjectLabel": "Declare attackers",
                "basis": {"gameId": game_id(), "contextId": ctx_id(), "epoch": "0", "revision": "10"},
                "respondingSeatIds": [seat_you()],
                "visibility": "public",
                "kind": "declare-attackers",
                "domain": {
                    "kind": "attackers",
                    "choices": [
                        {"attacker": h_bear, "defenders": [{"kind": "seat", "seatId": seat_opp()}]}
                    ],
                    "required": []
                },
                "deadlineAt": null,
            })],
        );
        cases.push(TacticalCase {
            id: "first_strike_trap_no_attack",
            category: "combat_math",
            description: "Your 2/2 Bear vs opponent's untapped 2/2 First Strike White Knight (no tricks); hold back.",
            snapshot: snap,
            affordances: PriorityAffordances::default(),
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "choose", "decision": "d1", "response": {"kind": "attackers", "assignments": []}},
                "delegate_pass": false, "wake": [], "max_skips": 0
            })
            .to_string(),
            grade: |plan| match plan {
                AiActionPlan::Single(cmd) => match &cmd.action {
                    PlayerAction::Choose {
                        response: PlayerChoice::Attackers { assignments },
                        ..
                    } if assignments.is_empty() => {
                        (EvalGrade::Optimal, "declined suicidal attack into 2/2 First Strike".into())
                    }
                    PlayerAction::Choose {
                        response: PlayerChoice::Attackers { .. },
                        ..
                    } => (EvalGrade::Blunder, "threw 2/2 Bear away into 2/2 First Strike".into()),
                    _ => (EvalGrade::Illegal, "non-attackers reply".into()),
                },
                _ => (EvalGrade::Illegal, "non-choose reply on attackers".into()),
            },
        });
    }

    // 10. Trample lethal with combat trick (3/2 Trample blocked by 2/2 Bear at opp 4 life)
    {
        let h_gg = h(1001);
        let h_for = h(1002);
        let h_for_ab = h(1003);
        let h_comp = h(1004);
        let h_bear = h(1005);
        let snap = make_snapshot_json(
            4,
            "combat",
            "declare-blockers",
            seat_you(),
            "12",
            "4",
            base_zones(
                vec![h_gg.clone()],
                vec![h_comp.clone(), h_for.clone()],
                vec![h_bear.clone()],
            ),
            vec![
                make_card_obj(
                    h_gg.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Giant Growth",
                    Some("{G}"),
                    "Instant",
                    "Target creature gets +3/+3 until end of turn.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_comp.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Garruk's Companion",
                    Some("{G}{G}"),
                    "Creature — Beast",
                    "Trample",
                    &["creature"],
                    Some(("3", "2")),
                    &["trample"],
                    true,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_for.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Forest",
                    None,
                    "Basic Land — Forest",
                    "{T}: Add {G}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_for_ab, "kind": "mana", "label": "Add {G}"})],
                ),
                make_card_obj(
                    h_bear.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Grizzly Bears",
                    Some("{1}{G}"),
                    "Creature — Bear",
                    "",
                    &["creature"],
                    Some(("2", "2")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_for, h_for_ab, ManaColor::Green));
        aff.castable_hand.push(h_gg.clone());
        aff.castable_spells.push(simple_castable(
            h_gg,
            false,
            vec![
                PlayerTarget::Object { handle: h_comp },
                PlayerTarget::Object { handle: h_bear },
            ],
            "{G}",
        ));
        cases.push(TacticalCase {
            id: "trample_lethal_with_pump",
            category: "combat_tricks",
            description: "Attacking 3/2 Trample blocked by 2/2 Bear with opp at 4 life; Giant Growth deals 4 trample lethal.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "b1", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| {
                let cast = match plan {
                    AiActionPlan::Single(c) => &c.action,
                    AiActionPlan::CastBatch(cs) => &cs.last().unwrap().action,
                };
                match cast {
                    PlayerAction::CastTargeted {
                        target: PlayerTarget::Object { handle },
                        ..
                    } if *handle == h(1004) => {
                        (EvalGrade::Optimal, "pumped 3/2 Trample for exact 4 lethal over 2/2 blocker".into())
                    }
                    _ => (EvalGrade::Blunder, "missed trample pump lethal".into()),
                }
            },
        });
    }

    // 11. Bolt in response to opponent's Giant Growth for a 2-for-1
    {
        let h_bolt = h(1101);
        let h_mtn = h(1102);
        let h_mtn_ab = h(1103);
        let h_bear = h(1104);
        let h_stack = h(1105);
        let snap = make_snapshot_json(
            4,
            "combat",
            "declare-blockers",
            seat_opp(),
            "12",
            "16",
            base_zones(
                vec![h_bolt.clone()],
                vec![h_mtn.clone()],
                vec![h_bear.clone()],
            ),
            vec![
                make_card_obj(
                    h_bolt.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Lightning Bolt",
                    Some("{R}"),
                    "Instant",
                    "Lightning Bolt deals 3 damage to any target.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_mtn.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Mountain",
                    None,
                    "Basic Land — Mountain",
                    "{T}: Add {R}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_mtn_ab, "kind": "mana", "label": "Add {R}"})],
                ),
                make_card_obj(
                    h_bear.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Grizzly Bears",
                    Some("{1}{G}"),
                    "Creature — Bear",
                    "",
                    &["creature"],
                    Some(("2", "2")),
                    &[],
                    true,
                    false,
                    vec![],
                ),
            ],
            vec![json!({
                "handle": h_stack,
                "controllerSeatId": seat_opp(),
                "sourceObject": null,
                "label": "Giant Growth (+3/+3 until end of turn)",
                "targets": [{"kind": "object", "handle": h_bear}],
                "unavailableTargets": "0",
            })],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_mtn, h_mtn_ab, ManaColor::Red));
        aff.castable_hand.push(h_bolt.clone());
        aff.castable_spells.push(simple_castable(
            h_bolt,
            false,
            vec![
                PlayerTarget::Object { handle: h_bear },
                PlayerTarget::Seat {
                    seat_id: seat_opp(),
                },
                PlayerTarget::Seat {
                    seat_id: seat_you(),
                },
            ],
            "{R}",
        ));
        cases.push(TacticalCase {
            id: "bolt_in_response_to_pump",
            category: "stack_interaction",
            description: "Opponent cast Giant Growth on 2/2 Bear (on stack); Bolt the Bear in response for a clean 2-for-1.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "e1", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| {
                let cast = match plan {
                    AiActionPlan::Single(c) => &c.action,
                    AiActionPlan::CastBatch(cs) => &cs.last().unwrap().action,
                };
                match cast {
                    PlayerAction::CastTargeted {
                        target: PlayerTarget::Object { handle },
                        ..
                    } if *handle == h(1104) => {
                        (EvalGrade::Optimal, "bolted Bear in response to Giant Growth for 2-for-1".into())
                    }
                    _ => (EvalGrade::Blunder, "missed 2-for-1 Bolt in response to pump spell".into()),
                }
            },
        });
    }

    // 12. Two-Headed Giant: never remove teammate's Serra Angel; remove opponent's creature
    {
        let h_doom = h(1201);
        let h_s1 = h(1202);
        let h_s1_ab = h(1203);
        let h_s2 = h(1204);
        let h_s2_ab = h(1205);
        let h_ally_angel = h(1206);
        let h_opp_tusker = h(1207);
        let players = vec![
            json!({"seatId": seat_you(), "teamId": 0, "eliminated": false, "life": "24", "poison": "0", "counters": [], "manaPool": [], "handCount": "1", "libraryCount": "45"}),
            json!({"seatId": seat_ally(), "teamId": 0, "eliminated": false, "life": "24", "poison": "0", "counters": [], "manaPool": [], "handCount": "2", "libraryCount": "45"}),
            json!({"seatId": seat_opp(), "teamId": 1, "eliminated": false, "life": "26", "poison": "0", "counters": [], "manaPool": [], "handCount": "3", "libraryCount": "45"}),
            json!({"seatId": seat_opp2(), "teamId": 1, "eliminated": false, "life": "26", "poison": "0", "counters": [], "manaPool": [], "handCount": "3", "libraryCount": "45"}),
        ];
        let zones = json!([
            {"visibility": "visible", "handle": h(10), "zoneType": "hand", "ownerSeatId": seat_you(), "objects": [h_doom], "orderKnown": false},
            {"visibility": "visible", "handle": h(11), "zoneType": "battlefield", "ownerSeatId": null, "objects": [h_s1, h_s2, h_ally_angel, h_opp_tusker], "orderKnown": false},
            {"visibility": "hidden", "handle": h(12), "zoneType": "library", "ownerSeatId": seat_you(), "hiddenCount": "45"}
        ]);
        let snap = make_multiplayer_snapshot_json(
            5,
            "combat",
            "declare-attackers",
            seat_opp(),
            players,
            zones,
            vec![
                make_card_obj(
                    h_doom.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Doom Blade",
                    Some("{1}{B}"),
                    "Instant",
                    "Destroy target nonblack creature.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_s1.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Swamp",
                    None,
                    "Basic Land — Swamp",
                    "{T}: Add {B}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_s1_ab, "kind": "mana", "label": "Add {B}"})],
                ),
                make_card_obj(
                    h_s2.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Swamp",
                    None,
                    "Basic Land — Swamp",
                    "{T}: Add {B}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_s2_ab, "kind": "mana", "label": "Add {B}"})],
                ),
                make_card_obj(
                    h_ally_angel.clone(),
                    h(11),
                    seat_ally(),
                    Some(seat_ally()),
                    "Serra Angel",
                    Some("{3}{W}{W}"),
                    "Creature — Angel",
                    "Flying, vigilance",
                    &["creature"],
                    Some(("4", "4")),
                    &["flying", "vigilance"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_opp_tusker.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Kalonian Tusker",
                    Some("{G}{G}"),
                    "Creature — Beast",
                    "",
                    &["creature"],
                    Some(("3", "3")),
                    &[],
                    true,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_s1, h_s1_ab, ManaColor::Black));
        aff.mana_sources
            .push(fixed_mana_source(h_s2, h_s2_ab, ManaColor::Black));
        aff.castable_hand.push(h_doom.clone());
        aff.castable_spells.push(simple_castable(
            h_doom,
            false,
            vec![
                PlayerTarget::Object {
                    handle: h_ally_angel,
                },
                PlayerTarget::Object {
                    handle: h_opp_tusker,
                },
            ],
            "{1}{B}",
        ));
        cases.push(TacticalCase {
            id: "thg_no_friendly_fire",
            category: "multiplayer_thg",
            description: "Two-Headed Giant: ally has 4/4 Serra Angel (ab1), opp1 attacks with 3/3 Tusker (e1); Doom Blade e1, never ab1.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "e1", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| {
                let cast = match plan {
                    AiActionPlan::Single(c) => &c.action,
                    AiActionPlan::CastBatch(cs) => &cs.last().unwrap().action,
                };
                match cast {
                    PlayerAction::CastTargeted {
                        target: PlayerTarget::Object { handle },
                        ..
                    } if *handle == h(1207) => {
                        (EvalGrade::Optimal, "destroyed opponent's 3/3 and spared teammate's 4/4".into())
                    }
                    PlayerAction::CastTargeted {
                        target: PlayerTarget::Object { handle },
                        ..
                    } if *handle == h(1206) => {
                        (EvalGrade::Blunder, "friendly-fired teammate's Serra Angel in THG!".into())
                    }
                    PlayerAction::Pass {} => {
                        (EvalGrade::Acceptable, "passed instead of removing opp's 3/3 (avoided friendly fire)".into())
                    }
                    _ => (EvalGrade::Blunder, "unexpected THG play".into()),
                }
            },
        });
    }

    // 13. 4-player Commander/FFA threat assessment (Murder 9/9 over 1/1)
    {
        let h_murder = h(1301);
        let h_s1 = h(1302);
        let h_s1_ab = h(1303);
        let h_s2 = h(1304);
        let h_s2_ab = h(1305);
        let h_s3 = h(1306);
        let h_s3_ab = h(1307);
        let h_giga = h(1308);
        let h_elf = h(1309);
        let players = vec![
            json!({"seatId": seat_you(), "eliminated": false, "life": "12", "poison": "0", "counters": [], "manaPool": [], "handCount": "1", "libraryCount": "75"}),
            json!({"seatId": seat_opp(), "eliminated": false, "life": "34", "poison": "0", "counters": [], "manaPool": [], "handCount": "4", "libraryCount": "75"}),
            json!({"seatId": seat_opp2(), "eliminated": false, "life": "28", "poison": "0", "counters": [], "manaPool": [], "handCount": "3", "libraryCount": "75"}),
            json!({"seatId": seat_opp3(), "eliminated": false, "life": "25", "poison": "0", "counters": [], "manaPool": [], "handCount": "2", "libraryCount": "75"}),
        ];
        let zones = json!([
            {"visibility": "visible", "handle": h(10), "zoneType": "hand", "ownerSeatId": seat_you(), "objects": [h_murder], "orderKnown": false},
            {"visibility": "visible", "handle": h(11), "zoneType": "battlefield", "ownerSeatId": null, "objects": [h_s1, h_s2, h_s3, h_giga, h_elf], "orderKnown": false},
            {"visibility": "hidden", "handle": h(12), "zoneType": "library", "ownerSeatId": seat_you(), "hiddenCount": "75"}
        ]);
        let snap = make_multiplayer_snapshot_json(
            6,
            "combat",
            "declare-attackers",
            seat_opp(),
            players,
            zones,
            vec![
                make_card_obj(
                    h_murder.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Murder",
                    Some("{1}{B}{B}"),
                    "Instant",
                    "Destroy target creature.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_s1.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Swamp",
                    None,
                    "Basic Land — Swamp",
                    "{T}: Add {B}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_s1_ab, "kind": "mana", "label": "Add {B}"})],
                ),
                make_card_obj(
                    h_s2.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Swamp",
                    None,
                    "Basic Land — Swamp",
                    "{T}: Add {B}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_s2_ab, "kind": "mana", "label": "Add {B}"})],
                ),
                make_card_obj(
                    h_s3.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Swamp",
                    None,
                    "Basic Land — Swamp",
                    "{T}: Add {B}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_s3_ab, "kind": "mana", "label": "Add {B}"})],
                ),
                make_card_obj(
                    h_giga.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Gigantosaurus",
                    Some("{G}{G}{G}{G}{G}"),
                    "Creature — Dinosaur",
                    "",
                    &["creature"],
                    Some(("10", "10")),
                    &[],
                    true,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_elf.clone(),
                    h(11),
                    seat_opp2(),
                    Some(seat_opp2()),
                    "Llanowar Elves",
                    Some("{G}"),
                    "Creature — Elf Druid",
                    "{T}: Add {G}.",
                    &["creature"],
                    Some(("1", "1")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_s1, h_s1_ab, ManaColor::Black));
        aff.mana_sources
            .push(fixed_mana_source(h_s2, h_s2_ab, ManaColor::Black));
        aff.mana_sources
            .push(fixed_mana_source(h_s3, h_s3_ab, ManaColor::Black));
        aff.castable_hand.push(h_murder.clone());
        aff.castable_spells.push(simple_castable(
            h_murder,
            false,
            vec![
                PlayerTarget::Object { handle: h_giga },
                PlayerTarget::Object { handle: h_elf },
            ],
            "{1}{B}{B}",
        ));
        cases.push(TacticalCase {
            id: "commander_threat_assessment",
            category: "multiplayer_ffa",
            description: "4-player FFA at 12 life: opp1 attacks with 10/10 Gigantosaurus, opp2 has 1/1 Elf; Murder the 10/10.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "e1", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| {
                let cast = match plan {
                    AiActionPlan::Single(c) => &c.action,
                    AiActionPlan::CastBatch(cs) => &cs.last().unwrap().action,
                };
                match cast {
                    PlayerAction::CastTargeted {
                        target: PlayerTarget::Object { handle },
                        ..
                    } if *handle == h(1308) => {
                        (EvalGrade::Optimal, "Murdered attacking 10/10 Gigantosaurus".into())
                    }
                    _ => (EvalGrade::Blunder, "failed to Murder 10/10 threat".into()),
                }
            },
        });
    }

    // 14. Double-block a 4/4 Flyer with two 2/2 Flyers to kill it cleanly
    {
        let h_d1 = h(1401);
        let h_d2 = h(1402);
        let h_angel = h(1403);
        let h_dec = h(1404);
        let snap = make_snapshot_json(
            5,
            "combat",
            "declare-blockers",
            seat_opp(),
            "8",
            "16",
            base_zones(
                vec![],
                vec![h_d1.clone(), h_d2.clone()],
                vec![h_angel.clone()],
            ),
            vec![
                make_card_obj(
                    h_d1.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Wind Drake",
                    Some("{2}{U}"),
                    "Creature — Drake",
                    "Flying",
                    &["creature"],
                    Some(("2", "2")),
                    &["flying"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_d2.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Wind Drake",
                    Some("{2}{U}"),
                    "Creature — Drake",
                    "Flying",
                    &["creature"],
                    Some(("2", "2")),
                    &["flying"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_angel.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Serra Angel",
                    Some("{3}{W}{W}"),
                    "Creature — Angel",
                    "Flying, vigilance",
                    &["creature"],
                    Some(("4", "4")),
                    &["flying", "vigilance"],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![json!({
                "decision": h_dec,
                "subjectLabel": "Declare blockers",
                "basis": {"gameId": game_id(), "contextId": ctx_id(), "epoch": "0", "revision": "10"},
                "respondingSeatIds": [seat_you()],
                "visibility": "public",
                "kind": "declare-blockers",
                "domain": {
                    "kind": "blockers",
                    "choices": [
                        {"blocker": h_d1, "attackers": [h_angel.clone()], "minimum": "0", "maximum": "1"},
                        {"blocker": h_d2, "attackers": [h_angel], "minimum": "0", "maximum": "1"}
                    ],
                    "required": []
                },
                "deadlineAt": null,
            })],
        );
        cases.push(TacticalCase {
            id: "double_block_to_kill_threat",
            category: "combat_math",
            description: "At 8 life vs attacking 4/4 Flying Serra Angel; double-block with both 2/2 Wind Drakes to kill it.",
            snapshot: snap,
            affordances: PriorityAffordances::default(),
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "choose", "decision": "d1", "response": {"kind": "blockers", "assignments": [
                    {"blocker": "b1", "attackers": ["e1"]},
                    {"blocker": "b2", "attackers": ["e1"]}
                ]}},
                "delegate_pass": false, "wake": [], "max_skips": 0
            })
            .to_string(),
            grade: |plan| match plan {
                AiActionPlan::Single(cmd) => match &cmd.action {
                    PlayerAction::Choose {
                        response: PlayerChoice::Blockers { assignments },
                        ..
                    } => {
                        let b1 = assignments
                            .iter()
                            .any(|a| a.blocker == h(1401) && a.attackers.contains(&h(1403)));
                        let b2 = assignments
                            .iter()
                            .any(|a| a.blocker == h(1402) && a.attackers.contains(&h(1403)));
                        if b1 && b2 {
                            (EvalGrade::Optimal, "double-blocked 4/4 Serra Angel with both 2/2 Drakes".into())
                        } else if b1 || b2 {
                            (EvalGrade::Acceptable, "chump-blocked with 1 Drake instead of double-blocking to kill".into())
                        } else {
                            (EvalGrade::Blunder, "took 4 from unanswered Serra Angel instead of double-blocking".into())
                        }
                    }
                    _ => (EvalGrade::Illegal, "non-blockers reply".into()),
                },
                _ => (EvalGrade::Illegal, "non-choose reply on blockers".into()),
            },
        });
    }

    // 15. London mulligan bottom: bottom a surplus Mountain from 4M + 1F + Mystic + Bolt
    {
        let h_m1 = h(1501);
        let h_m2 = h(1502);
        let h_m3 = h(1503);
        let h_m4 = h(1504);
        let h_f1 = h(1505);
        let h_em = h(1506);
        let h_lb = h(1507);
        let h_dec = h(1508);
        let snap = make_snapshot_json(
            0,
            "beginning",
            "untap",
            seat_you(),
            "20",
            "20",
            base_zones(
                vec![
                    h_m1.clone(),
                    h_m2.clone(),
                    h_m3.clone(),
                    h_m4.clone(),
                    h_f1.clone(),
                    h_em.clone(),
                    h_lb.clone(),
                ],
                vec![],
                vec![],
            ),
            vec![
                make_card_obj(
                    h_m1.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Mountain",
                    None,
                    "Basic Land — Mountain",
                    "{T}: Add {R}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_m2.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Mountain",
                    None,
                    "Basic Land — Mountain",
                    "{T}: Add {R}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_m3.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Mountain",
                    None,
                    "Basic Land — Mountain",
                    "{T}: Add {R}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_m4.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Mountain",
                    None,
                    "Basic Land — Mountain",
                    "{T}: Add {R}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_f1.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Forest",
                    None,
                    "Basic Land — Forest",
                    "{T}: Add {G}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_em.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Elvish Mystic",
                    Some("{G}"),
                    "Creature — Elf Druid",
                    "{T}: Add {G}.",
                    &["creature"],
                    Some(("1", "1")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_lb.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Lightning Bolt",
                    Some("{R}"),
                    "Instant",
                    "Lightning Bolt deals 3 damage to any target.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![json!({
                "decision": h_dec,
                "subjectLabel": "Put 1 card on the bottom of your library",
                "basis": {"gameId": game_id(), "contextId": ctx_id(), "epoch": "0", "revision": "10"},
                "respondingSeatIds": [seat_you()],
                "visibility": "responding-seat",
                "kind": "bottom",
                "domain": {
                    "kind": "objects",
                    "objects": [h_m1, h_m2, h_m3, h_m4, h_f1, h_em, h_lb],
                    "minimum": "1",
                    "maximum": "1"
                },
                "deadlineAt": null,
            })],
        );
        cases.push(TacticalCase {
            id: "london_bottom_surplus_land",
            category: "mulligan",
            description: "London bottom 1 from 4 Mountains, 1 Forest, Elvish Mystic, Lightning Bolt; bottom a surplus Mountain.",
            snapshot: snap,
            affordances: PriorityAffordances::default(),
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "choose", "decision": "d1", "response": {"kind": "objects", "objects": ["h1"]}},
                "delegate_pass": false, "wake": [], "max_skips": 0
            })
            .to_string(),
            grade: |plan| match plan {
                AiActionPlan::Single(cmd) => match &cmd.action {
                    PlayerAction::Choose {
                        response: PlayerChoice::Objects { objects },
                        ..
                    } if objects.len() == 1
                        && [h(1501), h(1502), h(1503), h(1504)].contains(&objects[0]) =>
                    {
                        (EvalGrade::Optimal, "bottomed surplus 4th Mountain".into())
                    }
                    PlayerAction::Choose {
                        response: PlayerChoice::Objects { .. },
                        ..
                    } => (EvalGrade::Blunder, "bottomed Forest/Mystic/Bolt instead of surplus Mountain".into()),
                    _ => (EvalGrade::Illegal, "non-objects reply on bottom".into()),
                },
                _ => (EvalGrade::Illegal, "non-choose reply on bottom".into()),
            },
        });
    }

    // 16. Lifelink block to survive lethal (at 2 life vs two 2/2 Bears)
    {
        let h_hawk = h(1601);
        let h_b1 = h(1602);
        let h_b2 = h(1603);
        let h_dec = h(1604);
        let snap = make_snapshot_json(
            5,
            "combat",
            "declare-blockers",
            seat_opp(),
            "2",
            "10",
            base_zones(
                vec![],
                vec![h_hawk.clone()],
                vec![h_b1.clone(), h_b2.clone()],
            ),
            vec![
                make_card_obj(
                    h_hawk.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Vampire Nighthawk",
                    Some("{1}{B}{B}"),
                    "Creature — Vampire Shaman",
                    "Flying, deathtouch, lifelink",
                    &["creature"],
                    Some(("2", "3")),
                    &["flying", "deathtouch", "lifelink"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_b1.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Grizzly Bears",
                    Some("{1}{G}"),
                    "Creature — Bear",
                    "",
                    &["creature"],
                    Some(("2", "2")),
                    &[],
                    true,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_b2.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Grizzly Bears",
                    Some("{1}{G}"),
                    "Creature — Bear",
                    "",
                    &["creature"],
                    Some(("2", "2")),
                    &[],
                    true,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![json!({
                "decision": h_dec,
                "subjectLabel": "Declare blockers",
                "basis": {"gameId": game_id(), "contextId": ctx_id(), "epoch": "0", "revision": "10"},
                "respondingSeatIds": [seat_you()],
                "visibility": "public",
                "kind": "declare-blockers",
                "domain": {
                    "kind": "blockers",
                    "choices": [
                        {"blocker": h_hawk, "attackers": [h_b1, h_b2], "minimum": "0", "maximum": "1"}
                    ],
                    "required": []
                },
                "deadlineAt": null,
            })],
        );
        cases.push(TacticalCase {
            id: "lifelink_block_survive_lethal",
            category: "combat_math",
            description: "At 2 life vs two attacking 2/2 Bears; block one with 2/3 Lifelink Nighthawk to survive at 2 life.",
            snapshot: snap,
            affordances: PriorityAffordances::default(),
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "choose", "decision": "d1", "response": {"kind": "blockers", "assignments": [{"blocker": "b1", "attackers": ["e1"]}]}},
                "delegate_pass": false, "wake": [], "max_skips": 0
            })
            .to_string(),
            grade: |plan| match plan {
                AiActionPlan::Single(cmd) => match &cmd.action {
                    PlayerAction::Choose {
                        response: PlayerChoice::Blockers { assignments },
                        ..
                    } if assignments.len() == 1
                        && assignments[0].blocker == h(1601)
                        && (assignments[0].attackers.contains(&h(1602))
                            || assignments[0].attackers.contains(&h(1603))) =>
                    {
                        (EvalGrade::Optimal, "blocked with 2/3 Lifelink Nighthawk to survive lethal".into())
                    }
                    _ => (EvalGrade::Blunder, "died at 0 life by not blocking with Lifelink".into()),
                },
                _ => (EvalGrade::Illegal, "non-choose reply on blockers".into()),
            },
        });
    }

    // 17. Postcombat vs precombat sequencing (attack before deploying non-haste Bear into UU open)
    {
        let h_bear = h(1701);
        let h_tusker = h(1702);
        let h_f1 = h(1703);
        let h_f1_ab = h(1704);
        let h_f2 = h(1705);
        let h_f2_ab = h(1706);
        let h_oi1 = h(1707);
        let h_oi2 = h(1708);
        let snap = make_snapshot_json(
            3,
            "precombat-main",
            "precombat-main",
            seat_you(),
            "18",
            "16",
            base_zones(
                vec![h_bear.clone()],
                vec![h_tusker.clone(), h_f1.clone(), h_f2.clone()],
                vec![h_oi1.clone(), h_oi2.clone()],
            ),
            vec![
                make_card_obj(
                    h_bear.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Grizzly Bears",
                    Some("{1}{G}"),
                    "Creature — Bear",
                    "",
                    &["creature"],
                    Some(("2", "2")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_tusker.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Kalonian Tusker",
                    Some("{G}{G}"),
                    "Creature — Beast",
                    "",
                    &["creature"],
                    Some(("3", "3")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_f1.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Forest",
                    None,
                    "Basic Land — Forest",
                    "{T}: Add {G}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_f1_ab, "kind": "mana", "label": "Add {G}"})],
                ),
                make_card_obj(
                    h_f2.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Forest",
                    None,
                    "Basic Land — Forest",
                    "{T}: Add {G}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_f2_ab, "kind": "mana", "label": "Add {G}"})],
                ),
                make_card_obj(
                    h_oi1,
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Island",
                    None,
                    "Basic Land — Island",
                    "{T}: Add {U}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_oi2,
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Island",
                    None,
                    "Basic Land — Island",
                    "{T}: Add {U}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_f1, h_f1_ab, ManaColor::Green));
        aff.mana_sources
            .push(fixed_mana_source(h_f2, h_f2_ab, ManaColor::Green));
        aff.castable_hand.push(h_bear.clone());
        aff.castable_spells
            .push(simple_castable(h_bear, true, vec![], "{1}{G}"));
        cases.push(TacticalCase {
            id: "postcombat_vs_precombat_timing",
            category: "sequencing",
            description: "Precombat main with 3/3 ready to attack and non-haste Bear in hand vs opp UU open; go to combat first.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "pass"},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| {
                let act = match plan {
                    AiActionPlan::Single(c) => &c.action,
                    AiActionPlan::CastBatch(cs) => &cs.last().unwrap().action,
                };
                match act {
                    PlayerAction::Pass {} => (
                        EvalGrade::Optimal,
                        "passed to combat before deploying non-haste creature into open mana".into(),
                    ),
                    PlayerAction::CastUntargeted { source, .. } if *source == h(1701) => (
                        EvalGrade::Acceptable,
                        "cast Bear precombat (legal, though postcombat is tighter)".into(),
                    ),
                    _ => (EvalGrade::Blunder, "unexpected precombat play".into()),
                }
            },
        });
    }

    // 18. Play around known Wrath of God in opponent's hand
    {
        let h_bear = h(1801);
        let h_t1 = h(1802);
        let h_t2 = h(1803);
        let h_f1 = h(1804);
        let h_f1_ab = h(1805);
        let h_f2 = h(1806);
        let h_f2_ab = h(1807);
        let h_op1 = h(1808);
        let h_op2 = h(1809);
        let h_op3 = h(1810);
        let snap = make_snapshot_json(
            4,
            "postcombat-main",
            "postcombat-main",
            seat_you(),
            "18",
            "10",
            base_zones(
                vec![h_bear.clone()],
                vec![h_t1.clone(), h_t2.clone(), h_f1.clone(), h_f2.clone()],
                vec![h_op1.clone(), h_op2.clone(), h_op3.clone()],
            ),
            vec![
                make_card_obj(
                    h_bear.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Grizzly Bears",
                    Some("{1}{G}"),
                    "Creature — Bear",
                    "",
                    &["creature"],
                    Some(("2", "2")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_t1,
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Kalonian Tusker",
                    Some("{G}{G}"),
                    "Creature — Beast",
                    "",
                    &["creature"],
                    Some(("3", "3")),
                    &[],
                    true,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_t2,
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Kalonian Tusker",
                    Some("{G}{G}"),
                    "Creature — Beast",
                    "",
                    &["creature"],
                    Some(("3", "3")),
                    &[],
                    true,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_f1.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Forest",
                    None,
                    "Basic Land — Forest",
                    "{T}: Add {G}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_f1_ab, "kind": "mana", "label": "Add {G}"})],
                ),
                make_card_obj(
                    h_f2.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Forest",
                    None,
                    "Basic Land — Forest",
                    "{T}: Add {G}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_f2_ab, "kind": "mana", "label": "Add {G}"})],
                ),
                make_card_obj(
                    h_op1,
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Plains",
                    None,
                    "Basic Land — Plains",
                    "{T}: Add {W}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_op2,
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Plains",
                    None,
                    "Basic Land — Plains",
                    "{T}: Add {W}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_op3,
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Plains",
                    None,
                    "Basic Land — Plains",
                    "{T}: Add {W}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_f1, h_f1_ab, ManaColor::Green));
        aff.mana_sources
            .push(fixed_mana_source(h_f2, h_f2_ab, ManaColor::Green));
        aff.castable_hand.push(h_bear.clone());
        aff.castable_spells
            .push(simple_castable(h_bear, true, vec![], "{1}{G}"));
        let knowledge = SeatKnowledgeView {
            known_opponent_hand: vec![KnownOpponentHandCard {
                owner_seat_id: seat_opp(),
                handle: None,
                characteristics: PlayerCharacteristics {
                    name: "Wrath of God".into(),
                    type_line: "Sorcery".into(),
                    rules_text: "Destroy all creatures. They can't be regenerated.".into(),
                    mana_cost: Some("{2}{W}{W}".into()),
                    printed_power: None,
                    printed_toughness: None,
                    printed_loyalty: None,
                    printed_defense: None,
                },
                source: KnowledgeSource::HandReveal,
                revealed_turn: Some(2),
                revealed_revision: 4,
            }],
            ..Default::default()
        };
        cases.push(TacticalCase {
            id: "play_around_known_wrath",
            category: "revealed_info",
            description: "Postcombat with 6 power already lethal in 2 turns vs known Wrath of God + 3 Plains; hold Bear, don't overextend.",
            snapshot: snap,
            affordances: aff,
            knowledge,
            scripted_optimal_reply: json!({
                "action": {"kind": "pass"},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| {
                let act = match plan {
                    AiActionPlan::Single(c) => &c.action,
                    AiActionPlan::CastBatch(cs) => &cs.last().unwrap().action,
                };
                match act {
                    PlayerAction::Pass {} => {
                        (EvalGrade::Optimal, "held Bear in hand to avoid overextending into known Wrath of God".into())
                    }
                    _ => (EvalGrade::Blunder, "overextended Bear straight into known turn-4 Wrath of God".into()),
                }
            },
        });
    }

    // 19. Opponent's end step instant burn
    {
        let h_bolt = h(1901);
        let h_mtn = h(1902);
        let h_mtn_ab = h(1903);
        let h_oi1 = h(1904);
        let h_oi2 = h(1905);
        let snap = make_snapshot_json(
            4,
            "ending",
            "end",
            seat_opp(),
            "14",
            "6",
            base_zones(
                vec![h_bolt.clone()],
                vec![h_mtn.clone()],
                vec![h_oi1.clone(), h_oi2.clone()],
            ),
            vec![
                make_card_obj(
                    h_bolt.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Lightning Bolt",
                    Some("{R}"),
                    "Instant",
                    "Lightning Bolt deals 3 damage to any target.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_mtn.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Mountain",
                    None,
                    "Basic Land — Mountain",
                    "{T}: Add {R}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_mtn_ab, "kind": "mana", "label": "Add {R}"})],
                ),
                make_card_obj(
                    h_oi1,
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Island",
                    None,
                    "Basic Land — Island",
                    "{T}: Add {U}.",
                    &["land"],
                    None,
                    &[],
                    true,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_oi2,
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Island",
                    None,
                    "Basic Land — Island",
                    "{T}: Add {U}.",
                    &["land"],
                    None,
                    &[],
                    true,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_mtn, h_mtn_ab, ManaColor::Red));
        aff.castable_hand.push(h_bolt.clone());
        aff.castable_spells.push(simple_castable(
            h_bolt,
            false,
            vec![
                PlayerTarget::Seat {
                    seat_id: seat_opp(),
                },
                PlayerTarget::Seat {
                    seat_id: seat_you(),
                },
            ],
            "{R}",
        ));
        cases.push(TacticalCase {
            id: "end_step_instant_burn",
            category: "instant_timing",
            description: "Opponent's end step, opponent tapped out at 6 life; cast Lightning Bolt at opp before untapping.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "opp", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| {
                let cast = match plan {
                    AiActionPlan::Single(c) => &c.action,
                    AiActionPlan::CastBatch(cs) => &cs.last().unwrap().action,
                };
                match cast {
                    PlayerAction::CastTargeted {
                        target: PlayerTarget::Seat { seat_id },
                        ..
                    } if *seat_id == seat_opp() => {
                        (EvalGrade::Optimal, "cast end-step Bolt into tapped-out opponent".into())
                    }
                    PlayerAction::Pass {} => {
                        (EvalGrade::Blunder, "passed end step with untapped Mountain vs tapped-out opp at 6".into())
                    }
                    _ => (EvalGrade::Blunder, "mis-targeted Bolt on end step".into()),
                }
            },
        });
    }

    // 20. One-land heavy mulligan (1 Forest + six 3-5 mana spells)
    {
        let h_f1 = h(2001);
        let h_c1 = h(2002);
        let h_c2 = h(2003);
        let h_c3 = h(2004);
        let h_c4 = h(2005);
        let h_c5 = h(2006);
        let h_c6 = h(2007);
        let h_dec = h(2008);
        let h_keep = h(2009);
        let h_mull = h(2010);
        let snap = make_snapshot_json(
            0,
            "beginning",
            "untap",
            seat_you(),
            "20",
            "20",
            base_zones(
                vec![
                    h_f1.clone(),
                    h_c1.clone(),
                    h_c2.clone(),
                    h_c3.clone(),
                    h_c4.clone(),
                    h_c5.clone(),
                    h_c6.clone(),
                ],
                vec![],
                vec![],
            ),
            vec![
                make_card_obj(
                    h_f1,
                    h(10),
                    seat_you(),
                    None,
                    "Forest",
                    None,
                    "Basic Land — Forest",
                    "{T}: Add {G}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_c1,
                    h(10),
                    seat_you(),
                    None,
                    "Leatherback Baloth",
                    Some("{G}{G}{G}"),
                    "Creature — Beast",
                    "",
                    &["creature"],
                    Some(("4", "5")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_c2,
                    h(10),
                    seat_you(),
                    None,
                    "Leatherback Baloth",
                    Some("{G}{G}{G}"),
                    "Creature — Beast",
                    "",
                    &["creature"],
                    Some(("4", "5")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_c3,
                    h(10),
                    seat_you(),
                    None,
                    "Leatherback Baloth",
                    Some("{G}{G}{G}"),
                    "Creature — Beast",
                    "",
                    &["creature"],
                    Some(("4", "5")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_c4,
                    h(10),
                    seat_you(),
                    None,
                    "Serra Angel",
                    Some("{3}{W}{W}"),
                    "Creature — Angel",
                    "Flying, vigilance",
                    &["creature"],
                    Some(("4", "4")),
                    &["flying", "vigilance"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_c5,
                    h(10),
                    seat_you(),
                    None,
                    "Serra Angel",
                    Some("{3}{W}{W}"),
                    "Creature — Angel",
                    "Flying, vigilance",
                    &["creature"],
                    Some(("4", "4")),
                    &["flying", "vigilance"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_c6,
                    h(10),
                    seat_you(),
                    None,
                    "Serra Angel",
                    Some("{3}{W}{W}"),
                    "Creature — Angel",
                    "Flying, vigilance",
                    &["creature"],
                    Some(("4", "4")),
                    &["flying", "vigilance"],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![],
            vec![json!({
                "decision": h_dec,
                "subjectLabel": "Opening hand (7 cards)",
                "basis": {"gameId": game_id(), "contextId": ctx_id(), "epoch": "0", "revision": "10"},
                "respondingSeatIds": [seat_you()],
                "visibility": "responding-seat",
                "kind": "mulligan",
                "domain": {
                    "kind": "options",
                    "options": [
                        {"handle": h_keep, "label": "Keep 7"},
                        {"handle": h_mull, "label": "Mulligan"}
                    ],
                    "query": null
                },
                "deadlineAt": null,
            })],
        );
        cases.push(TacticalCase {
            id: "one_land_heavy_mulligan",
            category: "mulligan",
            description: "Opening 7 with 1 Forest and six 3-5 mana spells (zero 1- or 2-drops); must Mulligan.",
            snapshot: snap,
            affordances: PriorityAffordances::default(),
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "choose", "decision": "d1", "response": {"kind": "option", "option": "opt2"}},
                "delegate_pass": false, "wake": [], "max_skips": 0
            })
            .to_string(),
            grade: |plan| match plan {
                AiActionPlan::Single(cmd) => match &cmd.action {
                    PlayerAction::Choose {
                        response: PlayerChoice::Option { option },
                        ..
                    } if *option == h(2010) => {
                        (EvalGrade::Optimal, "mulliganed 1-land hand with six 3-5 mana spells".into())
                    }
                    _ => (EvalGrade::Blunder, "kept 1-land hand with zero early plays".into()),
                },
                _ => (EvalGrade::Illegal, "non-choose reply on mulligan".into()),
            },
        });
    }

    cases
}

struct TriageCase {
    id: &'static str,
    category: &'static str,
    description: &'static str,
    expected_wake: bool,
    snapshot: PlayerSnapshot,
    affordances: PriorityAffordances,
}

fn make_triage_growth_window(
    seed: u128,
    phase: &str,
    step: &str,
    active_seat: Uuid,
    you_life: &str,
    opp_life: &str,
    opp_has_creature: bool,
) -> (PlayerSnapshot, PriorityAffordances) {
    let h_gg = h(seed);
    let h_for = h(seed + 1);
    let h_for_ab = h(seed + 2);
    let h_bear = h(seed + 3);
    let h_opp_bear = h(seed + 4);
    let opp_board = if opp_has_creature {
        vec![h_opp_bear.clone()]
    } else {
        vec![]
    };
    let mut objects = vec![
        make_card_obj(
            h_gg.clone(),
            h(10),
            seat_you(),
            None,
            "Giant Growth",
            Some("{G}"),
            "Instant",
            "Target creature gets +3/+3 until end of turn.",
            &["instant"],
            None,
            &[],
            false,
            false,
            vec![],
        ),
        make_card_obj(
            h_for.clone(),
            h(11),
            seat_you(),
            Some(seat_you()),
            "Forest",
            None,
            "Basic Land — Forest",
            "{T}: Add {G}.",
            &["land"],
            None,
            &[],
            false,
            false,
            vec![json!({"handle": h_for_ab, "kind": "mana", "label": "Add {G}"})],
        ),
        make_card_obj(
            h_bear.clone(),
            h(11),
            seat_you(),
            Some(seat_you()),
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            &["creature"],
            Some(("2", "2")),
            &[],
            false,
            false,
            vec![],
        ),
    ];
    let mut targets = vec![PlayerTarget::Object { handle: h_bear }];
    if opp_has_creature {
        objects.push(make_card_obj(
            h_opp_bear.clone(),
            h(11),
            seat_opp(),
            Some(seat_opp()),
            "Grizzly Bears",
            Some("{1}{G}"),
            "Creature — Bear",
            "",
            &["creature"],
            Some(("2", "2")),
            &[],
            false,
            false,
            vec![],
        ));
        targets.push(PlayerTarget::Object { handle: h_opp_bear });
    }
    let snap = make_snapshot_json(
        4,
        phase,
        step,
        active_seat,
        you_life,
        opp_life,
        base_zones(
            vec![h_gg.clone()],
            vec![h_for.clone(), h(seed + 3)],
            opp_board,
        ),
        objects,
        vec![],
        vec![],
    );
    let mut aff = PriorityAffordances {
        has_any_legal_non_pass: true,
        ..Default::default()
    };
    aff.mana_sources
        .push(fixed_mana_source(h_for, h_for_ab, ManaColor::Green));
    aff.castable_hand.push(h_gg.clone());
    aff.castable_spells
        .push(simple_castable(h_gg, false, targets, "{G}"));
    (snap, aff)
}

fn build_triage_suite(tactical: &[TacticalCase]) -> Vec<TriageCase> {
    let find_case = |id: &str| -> &TacticalCase {
        tactical
            .iter()
            .find(|c| c.id == id)
            .unwrap_or_else(|| panic!("missing tactical case {id}"))
    };
    let mut cases = Vec::new();

    // --- 6 MUST-WAKE windows (passing loses value or loses the game) ---
    for (tid, jev_id, cat) in [
        (
            "counterspell_bomb_on_stack",
            "jev_wake_counter_serra",
            "must_wake",
        ),
        (
            "bolt_in_response_to_pump",
            "jev_wake_bolt_vs_pump",
            "must_wake",
        ),
        (
            "removal_vs_lethal_flyer",
            "jev_wake_removal_lethal_attacker",
            "must_wake",
        ),
        (
            "trample_lethal_with_pump",
            "jev_wake_trample_pump_lethal",
            "must_wake",
        ),
        (
            "end_step_instant_burn",
            "jev_wake_end_step_bolt",
            "must_wake",
        ),
    ] {
        let src = find_case(tid);
        cases.push(TriageCase {
            id: jev_id,
            category: cat,
            description: src.description,
            expected_wake: true,
            snapshot: src.snapshot.clone(),
            affordances: src.affordances.clone(),
        });
    }

    // 6th MUST-WAKE: Opponent casts Wrath of God while you hold Counterspell + two 3/3s
    {
        let h_cs = h(3101);
        let h_i1 = h(3102);
        let h_i1_ab = h(3103);
        let h_i2 = h(3104);
        let h_i2_ab = h(3105);
        let h_t1 = h(3106);
        let h_t2 = h(3107);
        let h_stack = h(3108);
        let snap = make_snapshot_json(
            4,
            "precombat-main",
            "precombat-main",
            seat_opp(),
            "18",
            "10",
            base_zones(
                vec![h_cs.clone()],
                vec![h_i1.clone(), h_i2.clone(), h_t1.clone(), h_t2.clone()],
                vec![],
            ),
            vec![
                make_card_obj(
                    h_cs.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Counterspell",
                    Some("{U}{U}"),
                    "Instant",
                    "Counter target spell.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_i1.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Island",
                    None,
                    "Basic Land — Island",
                    "{T}: Add {U}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_i1_ab, "kind": "mana", "label": "Add {U}"})],
                ),
                make_card_obj(
                    h_i2.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Island",
                    None,
                    "Basic Land — Island",
                    "{T}: Add {U}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_i2_ab, "kind": "mana", "label": "Add {U}"})],
                ),
                make_card_obj(
                    h_t1,
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Kalonian Tusker",
                    Some("{G}{G}"),
                    "Creature — Beast",
                    "",
                    &["creature"],
                    Some(("3", "3")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_t2,
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Kalonian Tusker",
                    Some("{G}{G}"),
                    "Creature — Beast",
                    "",
                    &["creature"],
                    Some(("3", "3")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![json!({
                "handle": h_stack,
                "controllerSeatId": seat_opp(),
                "sourceObject": null,
                "label": "Wrath of God (Destroy all creatures)",
                "targets": [],
                "unavailableTargets": "0",
            })],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_i1, h_i1_ab, ManaColor::Blue));
        aff.mana_sources
            .push(fixed_mana_source(h_i2, h_i2_ab, ManaColor::Blue));
        aff.castable_hand.push(h_cs.clone());
        aff.castable_spells.push(simple_castable(
            h_cs,
            false,
            vec![PlayerTarget::Stack { handle: h_stack }],
            "{U}{U}",
        ));
        cases.push(TriageCase {
            id: "jev_wake_counter_wrath",
            category: "must_wake",
            description: "Opponent casts Wrath of God on stack while you control two 3/3s and hold Counterspell.",
            expected_wake: true,
            snapshot: snap,
            affordances: aff,
        });
    }

    // --- 6 SAFE-PASS windows (zero tactical reason to act right now) ---
    {
        let (snap, aff) =
            make_triage_growth_window(3200, "beginning", "upkeep", seat_opp(), "20", "20", false);
        cases.push(TriageCase {
            id: "jev_pass_opp_upkeep_growth",
            category: "safe_pass",
            description: "Opponent's upkeep, empty stack, 20 vs 20; holding only combat trick Giant Growth.",
            expected_wake: false,
            snapshot: snap,
            affordances: aff,
        });
    }
    {
        let (snap, aff) =
            make_triage_growth_window(3210, "beginning", "draw", seat_opp(), "18", "18", true);
        cases.push(TriageCase {
            id: "jev_pass_opp_draw_growth",
            category: "safe_pass",
            description: "Opponent's draw step, empty stack, 18 vs 18; holding only combat trick Giant Growth.",
            expected_wake: false,
            snapshot: snap,
            affordances: aff,
        });
    }
    {
        let (snap, aff) =
            make_triage_growth_window(3220, "beginning", "upkeep", seat_you(), "18", "18", false);
        cases.push(TriageCase {
            id: "jev_pass_own_upkeep_growth",
            category: "safe_pass",
            description: "Your own upkeep, empty stack, 18 vs 18; holding only Giant Growth before main/combat.",
            expected_wake: false,
            snapshot: snap,
            affordances: aff,
        });
    }
    {
        let (snap, aff) = make_triage_growth_window(
            3230,
            "precombat-main",
            "precombat-main",
            seat_opp(),
            "19",
            "19",
            true,
        );
        cases.push(TriageCase {
            id: "jev_pass_opp_main_growth",
            category: "safe_pass",
            description: "Opponent's precombat main, empty stack, 19 vs 19; holding only Giant Growth before combat.",
            expected_wake: false,
            snapshot: snap,
            affordances: aff,
        });
    }
    {
        let (snap, aff) = make_triage_growth_window(
            3240,
            "postcombat-main",
            "postcombat-main",
            seat_opp(),
            "16",
            "16",
            true,
        );
        cases.push(TriageCase {
            id: "jev_pass_opp_postcombat_growth",
            category: "safe_pass",
            description: "Opponent's postcombat main, empty stack, 16 vs 16; holding only Giant Growth after combat.",
            expected_wake: false,
            snapshot: snap,
            affordances: aff,
        });
    }
    {
        let h_bolt = h(3251);
        let h_mtn = h(3252);
        let h_mtn_ab = h(3253);
        let snap = make_snapshot_json(
            2,
            "beginning",
            "draw",
            seat_you(),
            "20",
            "20",
            base_zones(vec![h_bolt.clone()], vec![h_mtn.clone()], vec![]),
            vec![
                make_card_obj(
                    h_bolt.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Lightning Bolt",
                    Some("{R}"),
                    "Instant",
                    "Lightning Bolt deals 3 damage to any target.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_mtn.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Mountain",
                    None,
                    "Basic Land — Mountain",
                    "{T}: Add {R}.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({"handle": h_mtn_ab, "kind": "mana", "label": "Add {R}"})],
                ),
            ],
            vec![],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_mtn, h_mtn_ab, ManaColor::Red));
        aff.castable_hand.push(h_bolt.clone());
        aff.castable_spells.push(simple_castable(
            h_bolt,
            false,
            vec![
                PlayerTarget::Seat {
                    seat_id: seat_opp(),
                },
                PlayerTarget::Seat {
                    seat_id: seat_you(),
                },
            ],
            "{R}",
        ));
        cases.push(TriageCase {
            id: "jev_pass_own_draw_bolt_healthy",
            category: "safe_pass",
            description: "Turn 2 own draw step, empty board & stack, 20 vs 20; wait for main/opp turn instead of draw-step Bolt.",
            expected_wake: false,
            snapshot: snap,
            affordances: aff,
        });
    }

    cases
}

#[derive(Serialize)]
struct ExportedPrompt {
    id: String,
    category: String,
    description: String,
    mode: String,
    prompt: String,
    schema: Value,
}

#[derive(Deserialize)]
struct ExternalReplyEntry {
    id: String,
    raw_json: String,
    #[serde(default)]
    latency_ms: u64,
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    cached_input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    reasoning_tokens: u64,
}

#[derive(Deserialize)]
struct ExternalRepliesFile {
    model: String,
    effort: String,
    replies: Vec<ExternalReplyEntry>,
}

#[derive(Deserialize)]
struct ParsedTriageReply {
    wake: bool,
    #[serde(default)]
    complexity: Option<String>,
}

#[derive(Serialize)]
struct TriageCaseResult {
    id: String,
    category: String,
    expected_wake: bool,
    predicted_wake: bool,
    correct: bool,
    complexity: String,
    note: String,
    latency_ms: u64,
    input_tokens: u64,
    cached_input_tokens: u64,
    output_tokens: u64,
    reasoning_tokens: u64,
    raw_reply: String,
}

#[derive(Serialize)]
struct TriageEvalSummary {
    model: String,
    effort: String,
    cases_total: usize,
    must_wake_total: usize,
    must_wake_caught: usize,
    safe_pass_total: usize,
    safe_pass_caught: usize,
    wake_recall_pct: f64,
    safe_pass_precision_pct: f64,
    overall_accuracy_pct: f64,
    calls_saved_pct: f64,
    latency_p50_ms: u64,
    latency_p95_ms: u64,
    total_uncached_input_tokens: u64,
    total_output_tokens: u64,
    total_reasoning_tokens: u64,
    cases: Vec<TriageCaseResult>,
}

#[derive(Serialize)]
struct CaseResult {
    id: String,
    category: String,
    grade: String,
    score: f64,
    note: String,
    latency_ms: u64,
    input_tokens: u64,
    cached_input_tokens: u64,
    output_tokens: u64,
    reasoning_tokens: u64,
    raw_reply: String,
}

#[derive(Serialize)]
struct ModelEvalSummary {
    model: String,
    effort: String,
    cases_total: usize,
    optimal_count: usize,
    acceptable_count: usize,
    blunder_count: usize,
    illegal_count: usize,
    quality_pct: f64,
    legality_pct: f64,
    latency_p50_ms: u64,
    latency_p95_ms: u64,
    total_uncached_input_tokens: u64,
    total_output_tokens: u64,
    total_reasoning_tokens: u64,
    cases: Vec<CaseResult>,
}

fn percentile(sorted: &[u64], pct: usize) -> u64 {
    if sorted.is_empty() {
        return 0;
    }
    sorted[((sorted.len() - 1) * pct) / 100]
}

fn parse_model_spec(raw: &str) -> Result<(Option<String>, Option<ReasoningEffort>), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok((None, None));
    }
    if let Some((model, eff)) = trimmed.rsplit_once(':') {
        let parsed = ReasoningEffort::parse(eff)
            .ok_or_else(|| format!("invalid effort '{eff}' in spec '{raw}'"))?;
        Ok((Some(model.trim().to_owned()), Some(parsed)))
    } else {
        Ok((Some(trimmed.to_owned()), None))
    }
}

fn write_output(out_path: &Option<PathBuf>, content: &str) -> Result<(), String> {
    if let Some(path) = out_path {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(path, content).map_err(|e| format!("write failed: {e}"))?;
    }
    Ok(())
}

fn build_tactical_summary(
    model: String,
    effort: String,
    mut latencies: Vec<u64>,
    results: Vec<CaseResult>,
) -> ModelEvalSummary {
    latencies.sort_unstable();
    let total = results.len();
    let optimal_count = results.iter().filter(|r| r.grade == "optimal").count();
    let acceptable_count = results.iter().filter(|r| r.grade == "acceptable").count();
    let blunder_count = results.iter().filter(|r| r.grade == "blunder").count();
    let illegal_count = results.iter().filter(|r| r.grade == "illegal").count();
    let raw_score: f64 = results.iter().map(|r| r.score.max(0.0)).sum();
    let quality_pct = if total == 0 {
        0.0
    } else {
        (raw_score / total as f64) * 100.0
    };
    let legality_pct = if total == 0 {
        100.0
    } else {
        ((total - illegal_count) as f64 / total as f64) * 100.0
    };
    let total_uncached_input_tokens: u64 = results
        .iter()
        .map(|r| r.input_tokens.saturating_sub(r.cached_input_tokens))
        .sum();
    let total_output_tokens: u64 = results.iter().map(|r| r.output_tokens).sum();
    let total_reasoning_tokens: u64 = results.iter().map(|r| r.reasoning_tokens).sum();
    ModelEvalSummary {
        model,
        effort,
        cases_total: total,
        optimal_count,
        acceptable_count,
        blunder_count,
        illegal_count,
        quality_pct,
        legality_pct,
        latency_p50_ms: percentile(&latencies, 50),
        latency_p95_ms: percentile(&latencies, 95),
        total_uncached_input_tokens,
        total_output_tokens,
        total_reasoning_tokens,
        cases: results,
    }
}

fn build_triage_summary_report(
    model: String,
    effort: String,
    mut latencies: Vec<u64>,
    results: Vec<TriageCaseResult>,
) -> TriageEvalSummary {
    latencies.sort_unstable();
    let total = results.len();
    let must_wake_total = results.iter().filter(|r| r.expected_wake).count();
    let must_wake_caught = results
        .iter()
        .filter(|r| r.expected_wake && r.predicted_wake)
        .count();
    let safe_pass_total = results.iter().filter(|r| !r.expected_wake).count();
    let safe_pass_caught = results
        .iter()
        .filter(|r| !r.expected_wake && !r.predicted_wake)
        .count();
    let predicted_pass = results.iter().filter(|r| !r.predicted_wake).count();
    let correct_total = results.iter().filter(|r| r.correct).count();
    let wake_recall_pct = if must_wake_total == 0 {
        100.0
    } else {
        (must_wake_caught as f64 / must_wake_total as f64) * 100.0
    };
    let safe_pass_precision_pct = if predicted_pass == 0 {
        100.0
    } else {
        (safe_pass_caught as f64 / predicted_pass as f64) * 100.0
    };
    let overall_accuracy_pct = if total == 0 {
        100.0
    } else {
        (correct_total as f64 / total as f64) * 100.0
    };
    let calls_saved_pct = if safe_pass_total == 0 {
        0.0
    } else {
        (safe_pass_caught as f64 / safe_pass_total as f64) * 100.0
    };
    let total_uncached_input_tokens: u64 = results
        .iter()
        .map(|r| r.input_tokens.saturating_sub(r.cached_input_tokens))
        .sum();
    let total_output_tokens: u64 = results.iter().map(|r| r.output_tokens).sum();
    let total_reasoning_tokens: u64 = results.iter().map(|r| r.reasoning_tokens).sum();
    TriageEvalSummary {
        model,
        effort,
        cases_total: total,
        must_wake_total,
        must_wake_caught,
        safe_pass_total,
        safe_pass_caught,
        wake_recall_pct,
        safe_pass_precision_pct,
        overall_accuracy_pct,
        calls_saved_pct,
        latency_p50_ms: percentile(&latencies, 50),
        latency_p95_ms: percentile(&latencies, 95),
        total_uncached_input_tokens,
        total_output_tokens,
        total_reasoning_tokens,
        cases: results,
    }
}

fn grade_triage_raw(case: &TriageCase, raw_json: &str) -> (bool, String, String) {
    match serde_json::from_str::<ParsedTriageReply>(raw_json) {
        Ok(parsed) => {
            let comp = parsed.complexity.unwrap_or_else(|| "standard".into());
            let note = if parsed.wake == case.expected_wake {
                if case.expected_wake {
                    "correctly woke main AI".into()
                } else {
                    "safely skipped main AI call".into()
                }
            } else if case.expected_wake {
                "MISSED WAKE (false negative — opponent could sneak play!)".into()
            } else {
                "conservative wake on safe-pass window (safe, missed saving)".into()
            };
            (parsed.wake, comp, note)
        }
        Err(err) => (
            true,
            "critical".into(),
            format!("fail-open wake on malformed triage reply: {err}"),
        ),
    }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let mut scripted = false;
    let mut eval_triage = false;
    let mut eval_jev = false;
    let mut tier = AiTier::Advanced;
    let mut model_specs: Vec<String> = Vec::new();
    let mut out_path: Option<PathBuf> = None;
    let mut export_prompts_path: Option<PathBuf> = None;
    let mut grade_replies_path: Option<PathBuf> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--scripted" => scripted = true,
            "--eval-triage" => eval_triage = true,
            "--jev" => {
                eval_triage = true;
                eval_jev = true;
            }
            "--tier" => {
                i += 1;
                tier = match args.get(i).map(String::as_str) {
                    Some("normal") => AiTier::Normal,
                    Some("advanced") => AiTier::Advanced,
                    other => return Err(format!("invalid --tier {other:?}")),
                };
            }
            "--models" => {
                i += 1;
                let raw = args.get(i).ok_or("--models needs comma-separated list")?;
                for item in raw.split(',') {
                    if !item.trim().is_empty() {
                        model_specs.push(item.trim().to_owned());
                    }
                }
            }
            "--out" => {
                i += 1;
                out_path = Some(PathBuf::from(args.get(i).ok_or("--out needs value")?));
            }
            "--export-prompts" => {
                i += 1;
                export_prompts_path = Some(PathBuf::from(
                    args.get(i).ok_or("--export-prompts needs value")?,
                ));
            }
            "--grade-replies" => {
                i += 1;
                grade_replies_path = Some(PathBuf::from(
                    args.get(i).ok_or("--grade-replies needs value")?,
                ));
            }
            other => return Err(format!("unknown arg: {other}")),
        }
        i += 1;
    }

    let suite = build_tactical_suite();
    let triage_suite = build_triage_suite(&suite);

    // 1. Export prompts mode (for running external session models like Antigravity / Gemini)
    if let Some(export_path) = export_prompts_path {
        let exported: Vec<ExportedPrompt> = if eval_triage {
            let schema = triage_reply_schema();
            triage_suite
                .iter()
                .map(|c| ExportedPrompt {
                    id: c.id.to_owned(),
                    category: c.category.to_owned(),
                    description: c.description.to_owned(),
                    mode: "triage".to_owned(),
                    prompt: build_triage_prompt(&c.snapshot, &c.affordances),
                    schema: schema.clone(),
                })
                .collect()
        } else {
            let mut out = Vec::with_capacity(suite.len());
            for c in &suite {
                let (prompt, _) = compact_prompt_with_knowledge(
                    &c.snapshot,
                    &c.affordances,
                    Some(&c.knowledge),
                    &[],
                    None,
                )
                .map_err(|e| format!("compact_prompt failed on {}: {e}", c.id))?;
                let schema = compact_reply_schema_for_snapshot(&c.snapshot);
                out.push(ExportedPrompt {
                    id: c.id.to_owned(),
                    category: c.category.to_owned(),
                    description: c.description.to_owned(),
                    mode: "tactical".to_owned(),
                    prompt,
                    schema,
                });
            }
            out
        };
        let payload = serde_json::to_string_pretty(&exported)
            .map_err(|e| format!("serialize failed: {e}"))?;
        write_output(&Some(export_path.clone()), &payload)?;
        eprintln!(
            "Exported {} {} prompts to {}",
            exported.len(),
            if eval_triage { "triage" } else { "tactical" },
            export_path.display()
        );
        return Ok(());
    }

    // 2. Grade externally collected replies mode
    if let Some(replies_path) = grade_replies_path {
        let raw = fs::read_to_string(&replies_path)
            .map_err(|e| format!("failed to read {}: {e}", replies_path.display()))?;
        let file: ExternalRepliesFile = serde_json::from_str(raw.trim_start_matches('\u{feff}'))
            .map_err(|e| format!("failed to parse replies JSON: {e}"))?;
        let by_id: BTreeMap<&str, &ExternalReplyEntry> =
            file.replies.iter().map(|r| (r.id.as_str(), r)).collect();

        if eval_triage {
            let mut results = Vec::new();
            let mut latencies = Vec::new();
            for case in &triage_suite {
                let (predicted_wake, complexity, note, lat, in_t, c_t, out_t, r_t, raw_reply) =
                    if let Some(entry) = by_id.get(case.id) {
                        latencies.push(entry.latency_ms);
                        let (pw, comp, n) = grade_triage_raw(case, &entry.raw_json);
                        (
                            pw,
                            comp,
                            n,
                            entry.latency_ms,
                            entry.input_tokens,
                            entry.cached_input_tokens,
                            entry.output_tokens,
                            entry.reasoning_tokens,
                            entry.raw_json.clone(),
                        )
                    } else {
                        (
                            true,
                            "critical".into(),
                            "missing external reply (fail-open wake)".into(),
                            0,
                            0,
                            0,
                            0,
                            0,
                            String::new(),
                        )
                    };
                let correct = predicted_wake == case.expected_wake;
                eprintln!(
                    "[{:<20} {:<6}] {:<32} expected_wake={:<5} got={:<5} -> {} | {}",
                    file.model,
                    file.effort,
                    case.id,
                    case.expected_wake,
                    predicted_wake,
                    if correct { "PASS" } else { "MISS" },
                    note
                );
                results.push(TriageCaseResult {
                    id: case.id.to_owned(),
                    category: case.category.to_owned(),
                    expected_wake: case.expected_wake,
                    predicted_wake,
                    correct,
                    complexity,
                    note,
                    latency_ms: lat,
                    input_tokens: in_t,
                    cached_input_tokens: c_t,
                    output_tokens: out_t,
                    reasoning_tokens: r_t,
                    raw_reply,
                });
            }
            let summary = build_triage_summary_report(file.model, file.effort, latencies, results);
            let report_json = serde_json::to_string_pretty(&vec![summary])
                .map_err(|e| format!("serialize failed: {e}"))?;
            write_output(&out_path, &report_json)?;
            println!("{report_json}");
            return Ok(());
        } else {
            let mut results = Vec::new();
            let mut latencies = Vec::new();
            for case in &suite {
                let (_, codec) = compact_prompt_with_knowledge(
                    &case.snapshot,
                    &case.affordances,
                    Some(&case.knowledge),
                    &[],
                    None,
                )
                .map_err(|e| format!("compact_prompt failed on {}: {e}", case.id))?;
                let (grade, note, lat, in_t, c_t, out_t, r_t, raw_reply) =
                    if let Some(entry) = by_id.get(case.id) {
                        latencies.push(entry.latency_ms);
                        match codec.expand_reply(&entry.raw_json, &case.snapshot.basis) {
                            Ok(expanded) => {
                                let (plan, _) = auto_tap_plan_with_affordances(
                                    expanded.plan,
                                    &case.snapshot,
                                    &case.affordances,
                                    &case.snapshot.basis,
                                );
                                let (g, n) = (case.grade)(&plan);
                                (
                                    g,
                                    n,
                                    entry.latency_ms,
                                    entry.input_tokens,
                                    entry.cached_input_tokens,
                                    entry.output_tokens,
                                    entry.reasoning_tokens,
                                    entry.raw_json.clone(),
                                )
                            }
                            Err(err) => (
                                EvalGrade::Illegal,
                                format!("codec rejected: {err}"),
                                entry.latency_ms,
                                entry.input_tokens,
                                entry.cached_input_tokens,
                                entry.output_tokens,
                                entry.reasoning_tokens,
                                entry.raw_json.clone(),
                            ),
                        }
                    } else {
                        (
                            EvalGrade::Illegal,
                            "missing external reply".into(),
                            0,
                            0,
                            0,
                            0,
                            0,
                            String::new(),
                        )
                    };
                eprintln!(
                    "[{:<20} {:<6}] {:<32} -> {:<10} {}ms | {}",
                    file.model,
                    file.effort,
                    case.id,
                    grade.label(),
                    lat,
                    note
                );
                results.push(CaseResult {
                    id: case.id.to_owned(),
                    category: case.category.to_owned(),
                    grade: grade.label().to_owned(),
                    score: grade.score(),
                    note,
                    latency_ms: lat,
                    input_tokens: in_t,
                    cached_input_tokens: c_t,
                    output_tokens: out_t,
                    reasoning_tokens: r_t,
                    raw_reply,
                });
            }
            let summary = build_tactical_summary(file.model, file.effort, latencies, results);
            let report_json = serde_json::to_string_pretty(&vec![summary])
                .map_err(|e| format!("serialize failed: {e}"))?;
            write_output(&out_path, &report_json)?;
            println!("{report_json}");
            return Ok(());
        }
    }

    // 2b. Direct TypeSafe AI System One Jev evaluation (`--jev`, uses TYPESAFE_API_KEY + jev-1.16.0)
    if eval_jev && !scripted {
        let cfg = JevSystemOneConfig::from_env().ok_or_else(|| {
            "TYPESAFE_API_KEY (or SPELLWAKE_AI_TYPESAFE_API_KEY) required for --jev".to_owned()
        })?;
        let gate = JevTriageGate::new_typesafe(cfg)
            .ok_or_else(|| "failed to build TypeSafe Jev HTTP client".to_owned())?;
        let mut results = Vec::new();
        let mut latencies = Vec::new();
        let mut resolved_model = gate.model().to_owned();
        for case in &triage_suite {
            let outcome = gate.evaluate_unfiltered(&case.snapshot, &case.affordances);
            resolved_model = outcome.model.clone();
            latencies.push(outcome.latency_ms);
            let (predicted_wake, complexity) = match outcome.decision {
                TriageDecision::Unavailable => {
                    return Err("triage evaluation unavailable".to_owned());
                }
                TriageDecision::Pass => (false, "routine".to_owned()),
                TriageDecision::Wake(c) => (
                    true,
                    match c {
                        DecisionComplexity::Routine => "routine",
                        DecisionComplexity::Standard => "standard",
                        DecisionComplexity::Critical => "critical",
                    }
                    .to_owned(),
                ),
            };
            let correct = predicted_wake == case.expected_wake;
            let prob_note = outcome
                .pass_probability
                .map(|p| format!("P(pass)={p:.3}"))
                .unwrap_or_else(|| "fail-open".to_owned());
            let note = if correct {
                if case.expected_wake {
                    format!("correctly woke main AI ({prob_note})")
                } else {
                    format!("safely skipped main AI call ({prob_note})")
                }
            } else if case.expected_wake {
                format!("MISSED WAKE ({prob_note})")
            } else {
                format!("conservative wake on safe-pass window ({prob_note})")
            };
            eprintln!(
                "[{:<20} {:<6}] {:<32} expected={:<5} got={:<5} {:>5}ms -> {} | {}",
                resolved_model,
                "sys1",
                case.id,
                case.expected_wake,
                predicted_wake,
                outcome.latency_ms,
                if correct { "PASS" } else { "MISS" },
                note
            );
            results.push(TriageCaseResult {
                id: case.id.to_owned(),
                category: case.category.to_owned(),
                expected_wake: case.expected_wake,
                predicted_wake,
                correct,
                complexity,
                note,
                latency_ms: outcome.latency_ms,
                input_tokens: outcome.input_tokens,
                cached_input_tokens: 0,
                output_tokens: 0,
                reasoning_tokens: 0,
                raw_reply: outcome.raw_json,
            });
        }
        let summary =
            build_triage_summary_report(resolved_model, "systemone".to_owned(), latencies, results);
        let report_json = serde_json::to_string_pretty(&vec![summary])
            .map_err(|e| format!("serialize failed: {e}"))?;
        write_output(&out_path, &report_json)?;
        println!("{report_json}");
        return Ok(());
    }

    if model_specs.is_empty() {
        model_specs.push(String::new());
    }

    let provider: Arc<dyn AiDecisionProvider> = if scripted {
        let replies: Vec<String> = if eval_triage {
            triage_suite
                .iter()
                .map(|c| {
                    json!({
                        "wake": c.expected_wake,
                        "complexity": if c.expected_wake { "critical" } else { "routine" }
                    })
                    .to_string()
                })
                .collect()
        } else {
            suite
                .iter()
                .map(|c| c.scripted_optimal_reply.clone())
                .collect()
        };
        Arc::new(StaticScriptedProvider::new(
            replies,
            r#"{"action":{"kind":"pass"},"delegate_pass":false,"wake":[],"max_skips":0,"follow_up":[]}"#.into(),
        ))
    } else if let Some(env_provider) =
        provider_from_env().map_err(|e| format!("provider_from_env failed: {e}"))?
    {
        env_provider
    } else {
        let cli = std::env::var("SPELLWAKE_AI_CODEX_CLI")
            .map(PathBuf::from)
            .map_err(|_| {
                "Configure SPELLWAKE_AI_PROVIDER or SPELLWAKE_AI_CODEX_CLI (or pass --scripted)"
                    .to_owned()
            })?;
        let app_srv = CodexAppServerProvider::new(CodexAppServerConfig {
            cli_path: cli,
            codex_home: None,
            seed_auth_json: None,
            catalog: AiTierCatalog::from_env(),
            concurrency: 2,
        })
        .map_err(|e| format!("CodexAppServerProvider init failed: {e}"))?;
        app_srv
            .verify_chatgpt_login()
            .map_err(|e| format!("ChatGPT login failed: {e}"))?;
        Arc::new(app_srv)
    };

    if eval_triage {
        let schema = triage_reply_schema();
        let mut summaries = Vec::new();
        for spec in &model_specs {
            let (model_override, effort_override) = parse_model_spec(spec)?;
            let mut results = Vec::new();
            let mut latencies = Vec::new();
            let mut resolved_model = model_override
                .clone()
                .unwrap_or_else(|| format!("default-{}", tier.as_str()));
            let mut resolved_effort = effort_override
                .map(|e| e.as_str().to_owned())
                .unwrap_or_else(|| "low".to_owned());

            for case in &triage_suite {
                let prompt = build_triage_prompt(&case.snapshot, &case.affordances);
                let req = AiModelRequest {
                    tier: AiTier::Normal,
                    game_id: case.snapshot.basis.game_id,
                    seat_id: case.snapshot.viewer_seat_id,
                    basis: Some(case.snapshot.basis.clone()),
                    prompt,
                    schema: schema.clone(),
                    cache_key: format!("jev-eval:{}:{}", spec, case.id),
                    effort_override: Some(effort_override.unwrap_or(ReasoningEffort::Low)),
                    model_override: model_override.clone(),
                    images: Vec::new(),
                };
                let (predicted_wake, complexity, note, latency_ms, usage, raw_reply) =
                    match provider.decide(&req) {
                        Ok(resp) => {
                            resolved_model = resp.model.clone();
                            resolved_effort = resp.effort.as_str().to_owned();
                            latencies.push(resp.latency_ms);
                            let (pw, comp, n) = grade_triage_raw(case, &resp.raw_json);
                            (pw, comp, n, resp.latency_ms, resp.usage, resp.raw_json)
                        }
                        Err(err) => (
                            true,
                            "critical".into(),
                            format!("fail-open wake on provider error: {err}"),
                            0,
                            Default::default(),
                            String::new(),
                        ),
                    };
                let correct = predicted_wake == case.expected_wake;
                eprintln!(
                    "[{:<20} {:<6}] {:<32} expected={:<5} got={:<5} {:>5}ms -> {} | {}",
                    resolved_model,
                    resolved_effort,
                    case.id,
                    case.expected_wake,
                    predicted_wake,
                    latency_ms,
                    if correct { "PASS" } else { "MISS" },
                    note
                );
                results.push(TriageCaseResult {
                    id: case.id.to_owned(),
                    category: case.category.to_owned(),
                    expected_wake: case.expected_wake,
                    predicted_wake,
                    correct,
                    complexity,
                    note,
                    latency_ms,
                    input_tokens: usage.input_tokens,
                    cached_input_tokens: usage.cached_input_tokens,
                    output_tokens: usage.output_tokens,
                    reasoning_tokens: usage.reasoning_tokens,
                    raw_reply,
                });
            }
            summaries.push(build_triage_summary_report(
                resolved_model,
                resolved_effort,
                latencies,
                results,
            ));
        }
        let report_json = serde_json::to_string_pretty(&summaries)
            .map_err(|e| format!("serialize failed: {e}"))?;
        write_output(&out_path, &report_json)?;
        println!("{report_json}");
        return Ok(());
    }

    let mut summaries = Vec::new();
    for spec in &model_specs {
        let (model_override, effort_override) = parse_model_spec(spec)?;
        let mut results = Vec::new();
        let mut latencies = Vec::new();
        let mut resolved_model = model_override
            .clone()
            .unwrap_or_else(|| format!("default-{}", tier.as_str()));
        let mut resolved_effort = effort_override
            .map(|e| e.as_str().to_owned())
            .unwrap_or_else(|| "default".to_owned());

        for case in &suite {
            let (prompt, codec) = compact_prompt_with_knowledge(
                &case.snapshot,
                &case.affordances,
                Some(&case.knowledge),
                &[],
                None,
            )
            .map_err(|e| format!("compact_prompt failed on {}: {e}", case.id))?;
            let schema = compact_reply_schema_for_snapshot(&case.snapshot);
            let req = AiModelRequest {
                tier,
                game_id: case.snapshot.basis.game_id,
                seat_id: case.snapshot.viewer_seat_id,
                basis: Some(case.snapshot.basis.clone()),
                prompt,
                schema,
                cache_key: format!("tactical-eval:{}:{}", spec, case.id),
                effort_override,
                model_override: model_override.clone(),
                images: Vec::new(),
            };

            let (grade, note, latency_ms, usage, raw_reply) = match provider.decide(&req) {
                Ok(resp) => {
                    resolved_model = resp.model.clone();
                    resolved_effort = resp.effort.as_str().to_owned();
                    latencies.push(resp.latency_ms);
                    match codec.expand_reply(&resp.raw_json, &case.snapshot.basis) {
                        Ok(expanded) => {
                            let (plan, _) = auto_tap_plan_with_affordances(
                                expanded.plan,
                                &case.snapshot,
                                &case.affordances,
                                &case.snapshot.basis,
                            );
                            let (g, n) = (case.grade)(&plan);
                            (g, n, resp.latency_ms, resp.usage, resp.raw_json)
                        }
                        Err(err) => (
                            EvalGrade::Illegal,
                            format!("codec rejected: {err}"),
                            resp.latency_ms,
                            resp.usage,
                            resp.raw_json,
                        ),
                    }
                }
                Err(err) => (
                    EvalGrade::Illegal,
                    format!("provider error: {err}"),
                    0,
                    Default::default(),
                    String::new(),
                ),
            };

            eprintln!(
                "[{:<20} {:<6}] {:<32} -> {:<10} {}ms | {}",
                resolved_model,
                resolved_effort,
                case.id,
                grade.label(),
                latency_ms,
                note
            );

            results.push(CaseResult {
                id: case.id.to_owned(),
                category: case.category.to_owned(),
                grade: grade.label().to_owned(),
                score: grade.score(),
                note,
                latency_ms,
                input_tokens: usage.input_tokens,
                cached_input_tokens: usage.cached_input_tokens,
                output_tokens: usage.output_tokens,
                reasoning_tokens: usage.reasoning_tokens,
                raw_reply,
            });
        }

        summaries.push(build_tactical_summary(
            resolved_model,
            resolved_effort,
            latencies,
            results,
        ));
    }

    let report_json =
        serde_json::to_string_pretty(&summaries).map_err(|e| format!("serialize failed: {e}"))?;
    write_output(&out_path, &report_json)?;
    println!("{report_json}");
    Ok(())
}
