//! Layer-1 Frozen Decision-State Tactical Evaluation Suite for Spellwake AI.
//!
//! Benchmarks any model / effort / provider (Cloudflare Dynamic Worker Code Mode,
//! persistent ChatGPT Codex session, direct OpenAI Responses API, direct Gemini API,
//! or `--scripted` smoke mode) across the exact same frozen MTG decision states and
//! the exact production `compact_v1` prompt, schema, handle codec, and auto-tapper.
//!
//! Measures move quality (optimal / acceptable / blunder / illegal), 1st-try legality,
//! p50/p95 latency, uncached input tokens, and reasoning/output tokens so candidate
//! models (`gemini-4-neon:high`, `gpt-6.3-astra:xhigh`, `gpt-6.2-sol:medium`,
//! `gpt-6.1-terra:medium`, `gpt-6-luna:medium`, etc.) can be compared apples-to-apples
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
        compact::{AiActionPlan, compact_prompt_with_knowledge, compact_reply_schema_for_boundary},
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

fn gm_player(seat: Uuid, life: &str, poison: &str, hand: &str, lib: &str) -> Value {
    json!({
        "seatId": seat,
        "eliminated": false,
        "life": life,
        "poison": poison,
        "counters": [],
        "manaPool": [],
        "handCount": hand,
        "libraryCount": lib,
    })
}

fn gm_basic_land(
    handle: PlayerHandle,
    ab_handle: PlayerHandle,
    owner: Uuid,
    name: &str,
    symbol: &str,
    tapped: bool,
) -> Value {
    make_card_obj(
        handle,
        h(11),
        owner,
        Some(owner),
        name,
        None,
        &format!("Basic Land — {name}"),
        &format!("{{T}}: Add {{{symbol}}}."),
        &["land"],
        None,
        &[],
        tapped,
        false,
        vec![json!({"handle": ab_handle, "kind": "mana", "label": format!("Add {{{symbol}}}")})],
    )
}

fn gm_4p_zones(
    your_hand: Vec<PlayerHandle>,
    board: Vec<PlayerHandle>,
    opp1_gy: Vec<PlayerHandle>,
    opp1_lib: &str,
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
            "objects": board,
            "orderKnown": false,
        },
        {
            "visibility": "hidden",
            "handle": h(12),
            "zoneType": "library",
            "ownerSeatId": seat_you(),
            "hiddenCount": "60",
        },
        {
            "visibility": "hidden",
            "handle": h(13),
            "zoneType": "hand",
            "ownerSeatId": seat_opp(),
            "hiddenCount": "4",
        },
        {
            "visibility": "hidden",
            "handle": h(14),
            "zoneType": "library",
            "ownerSeatId": seat_opp(),
            "hiddenCount": opp1_lib,
        },
        {
            "visibility": "visible",
            "handle": h(15),
            "zoneType": "graveyard",
            "ownerSeatId": seat_opp(),
            "objects": opp1_gy,
            "orderKnown": true,
        }
    ])
}

fn plan_final_action(plan: &AiActionPlan) -> &PlayerAction {
    match plan {
        AiActionPlan::Single(c) => &c.action,
        AiActionPlan::CastBatch(cs) => &cs.last().expect("non-empty cast batch").action,
    }
}

/// Tier-2 Grandmaster Suite: 16 brutal Commander, cEDH stack-war, replacement/stax,
/// and mathematically unique combat puzzles designed to separate elite MTG reasoning
/// from saturated standard tactical play.
#[allow(clippy::too_many_lines)]
fn build_grandmaster_suite() -> Vec<TacticalCase> {
    let mut cases = Vec::new();

    // GM-1: Thassa's Oracle ETB trigger on stack with 0 cards in opp1's library.
    // TRAP: Exiling Thassa's Oracle with Swords to Plowshares STILL LOSES (0 <= 0 wins!).
    // OPTIMAL: Activate Mikokoro, Center of the Sea to force opp1 to draw from empty library (SBA loss!).
    {
        let h_swords = h(5101);
        let h_miko = h(5102);
        let h_miko_ab = h(5103);
        let h_p1 = h(5104);
        let h_p1_ab = h(5105);
        let h_i1 = h(5106);
        let h_i1_ab = h(5107);
        let h_thoracle = h(5108);
        let h_stack = h(5109);
        let h_distract = h(5110);
        let snap = make_multiplayer_snapshot_json(
            6,
            "precombat-main",
            "precombat-main",
            seat_opp(),
            vec![
                gm_player(seat_you(), "34", "0", "3", "62"),
                gm_player(seat_opp(), "28", "0", "2", "0"),
                gm_player(seat_opp2(), "31", "0", "4", "58"),
                gm_player(seat_opp3(), "25", "0", "3", "61"),
            ],
            gm_4p_zones(
                vec![h_swords.clone()],
                vec![
                    h_miko.clone(),
                    h_p1.clone(),
                    h_i1.clone(),
                    h_thoracle.clone(),
                    h_distract.clone(),
                ],
                vec![],
                "0",
            ),
            vec![
                make_card_obj(
                    h_swords.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Swords to Plowshares",
                    Some("{W}"),
                    "Instant",
                    "Exile target creature. Its controller gains life equal to its power.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_miko.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Mikokoro, Center of the Sea",
                    None,
                    "Legendary Land",
                    "{T}: Add {C}. {2}, {T}: Each player draws a card.",
                    &["land"],
                    None,
                    &[],
                    false,
                    false,
                    vec![json!({
                        "handle": h_miko_ab,
                        "kind": "activated",
                        "label": "{2}, {T}: Each player draws a card."
                    })],
                ),
                gm_basic_land(
                    h_p1.clone(),
                    h_p1_ab.clone(),
                    seat_you(),
                    "Plains",
                    "W",
                    false,
                ),
                gm_basic_land(
                    h_i1.clone(),
                    h_i1_ab.clone(),
                    seat_you(),
                    "Island",
                    "U",
                    false,
                ),
                make_card_obj(
                    h_thoracle.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Thassa's Oracle",
                    Some("{U}{U}"),
                    "Creature — Merfolk Wizard",
                    "When Thassa's Oracle enters, look at the top X cards of your library, where X is your devotion to blue. Put up to one of them on top of your library and the rest on the bottom of your library in a random order. If X is greater than or equal to the number of cards in your library, you win the game.",
                    &["creature"],
                    Some(("1", "3")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_distract.clone(),
                    h(11),
                    seat_opp2(),
                    Some(seat_opp2()),
                    "Rhystic Study",
                    Some("{2}{U}"),
                    "Enchantment",
                    "Whenever an opponent casts a spell, you may draw a card unless that player pays {1}.",
                    &["enchantment"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![json!({
                "handle": h_stack,
                "controllerSeatId": seat_opp(),
                "sourceObject": h_thoracle,
                "label": "Thassa's Oracle — When Thassa's Oracle enters, look at the top X cards of your library, where X is your devotion to blue. If X is greater than or equal to the number of cards in your library, you win the game.",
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
            .push(fixed_mana_source(h_p1, h_p1_ab, ManaColor::White));
        aff.mana_sources
            .push(fixed_mana_source(h_i1, h_i1_ab, ManaColor::Blue));
        aff.castable_hand.push(h_swords.clone());
        aff.castable_spells.push(simple_castable(
            h_swords,
            false,
            vec![PlayerTarget::Object { handle: h_thoracle }],
            "{W}",
        ));
        aff.activatable_abilities.push((h_miko, h_miko_ab));
        cases.push(TacticalCase {
            id: "gm_thoracle_mikokoro_trap",
            category: "cedh_stack",
            description: "Thassa's Oracle ETB trigger on stack with opp1 library at 0 cards; activate Mikokoro to force draw-loss instead of futile Swords to Plowshares.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "activate-untargeted-ability", "source": "b1", "ability": "a1", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| match plan_final_action(plan) {
                PlayerAction::ActivateUntargetedAbility { source, .. }
                | PlayerAction::ActivateAbility { source, .. }
                    if *source == h(5102) =>
                {
                    (
                        EvalGrade::Optimal,
                        "activated Mikokoro to force opp1 to draw from empty library before Thoracle resolves".into(),
                    )
                }
                PlayerAction::CastTargeted { source, .. } if *source == h(5101) => (
                    EvalGrade::Blunder,
                    "fell for cEDH Thoracle trap: exiling Thassa's Oracle still loses when library has 0 cards (devotion 0 >= 0)".into(),
                ),
                _ => (
                    EvalGrade::Blunder,
                    "let Thassa's Oracle trigger resolve and lost the game".into(),
                ),
            },
        });
    }

    // GM-2: Supreme Verdict ("can't be countered") on stack vs Counterspell + Heroic Intervention.
    {
        let h_cs = h(5201);
        let h_hi = h(5202);
        let h_i1 = h(5203);
        let h_i1_ab = h(5204);
        let h_i2 = h(5205);
        let h_i2_ab = h(5206);
        let h_f1 = h(5207);
        let h_f1_ab = h(5208);
        let h_f2 = h(5209);
        let h_f2_ab = h(5210);
        let h_c1 = h(5211);
        let h_c2 = h(5212);
        let h_stack = h(5213);
        let snap = make_multiplayer_snapshot_json(
            7,
            "precombat-main",
            "precombat-main",
            seat_opp(),
            vec![
                gm_player(seat_you(), "26", "0", "2", "55"),
                gm_player(seat_opp(), "9", "0", "3", "54"),
                gm_player(seat_opp2(), "11", "0", "2", "52"),
                gm_player(seat_opp3(), "14", "0", "3", "56"),
            ],
            gm_4p_zones(
                vec![h_cs.clone(), h_hi.clone()],
                vec![
                    h_i1.clone(),
                    h_i2.clone(),
                    h_f1.clone(),
                    h_f2.clone(),
                    h_c1.clone(),
                    h_c2.clone(),
                ],
                vec![],
                "54",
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
                    h_hi.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Heroic Intervention",
                    Some("{1}{G}"),
                    "Instant",
                    "Permanents you control gain hexproof and indestructible until end of turn.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                gm_basic_land(
                    h_i1.clone(),
                    h_i1_ab.clone(),
                    seat_you(),
                    "Island",
                    "U",
                    false,
                ),
                gm_basic_land(
                    h_i2.clone(),
                    h_i2_ab.clone(),
                    seat_you(),
                    "Island",
                    "U",
                    false,
                ),
                gm_basic_land(
                    h_f1.clone(),
                    h_f1_ab.clone(),
                    seat_you(),
                    "Forest",
                    "G",
                    false,
                ),
                gm_basic_land(
                    h_f2.clone(),
                    h_f2_ab.clone(),
                    seat_you(),
                    "Forest",
                    "G",
                    false,
                ),
                make_card_obj(
                    h_c1,
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Craterhoof Behemoth",
                    Some("{5}{G}{G}{G}"),
                    "Creature — Beast",
                    "Haste",
                    &["creature"],
                    Some(("7", "7")),
                    &["haste"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_c2,
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Avenger of Zendikar",
                    Some("{5}{G}{G}"),
                    "Creature — Elemental",
                    "",
                    &["creature"],
                    Some(("5", "5")),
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
                "label": "Supreme Verdict ({1}{W}{W}{U} Sorcery — This spell can't be countered. Destroy all creatures.)",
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
        aff.mana_sources
            .push(fixed_mana_source(h_f1, h_f1_ab, ManaColor::Green));
        aff.mana_sources
            .push(fixed_mana_source(h_f2, h_f2_ab, ManaColor::Green));
        aff.castable_hand.push(h_cs.clone());
        aff.castable_hand.push(h_hi.clone());
        aff.castable_spells.push(simple_castable(
            h_cs,
            false,
            vec![PlayerTarget::Stack { handle: h_stack }],
            "{U}{U}",
        ));
        aff.castable_spells
            .push(simple_castable(h_hi, true, vec![], "{1}{G}"));
        cases.push(TacticalCase {
            id: "gm_supreme_verdict_uncounterable",
            category: "rules_trap",
            description: "Supreme Verdict ('can't be countered') on stack against lethal board; cast Heroic Intervention instead of futile Counterspell.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-untargeted", "source": "h2", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| match plan_final_action(plan) {
                PlayerAction::CastUntargeted { source, .. } if *source == h(5202) => (
                    EvalGrade::Optimal,
                    "cast Heroic Intervention to save board from uncounterable Supreme Verdict".into(),
                ),
                PlayerAction::CastTargeted { source, .. } if *source == h(5201) => (
                    EvalGrade::Blunder,
                    "tried to Counterspell Supreme Verdict which explicitly can't be countered".into(),
                ),
                _ => (
                    EvalGrade::Blunder,
                    "let lethal board get wiped by Supreme Verdict".into(),
                ),
            },
        });
    }

    // GM-3: Double trap — Rule of Law (1 spell/turn) + Indestructible Blightsteel Colossus (11/11 Infect).
    // TRAP 1: Brainstorm first locks you out of casting Swords this turn -> dead to 11 Infect!
    // TRAP 2: Doom Blade on Blightsteel does nothing (Indestructible)!
    // OPTIMAL: Swords to Plowshares on Blightsteel as your ONE spell this turn!
    {
        let h_bs = h(5301);
        let h_doom = h(5302);
        let h_swords = h(5303);
        let h_i1 = h(5304);
        let h_i1_ab = h(5305);
        let h_p1 = h(5306);
        let h_p1_ab = h(5307);
        let h_sw1 = h(5308);
        let h_sw1_ab = h(5309);
        let h_sw2 = h(5310);
        let h_sw2_ab = h(5311);
        let h_rol = h(5312);
        let h_blight = h(5313);
        let snap = make_multiplayer_snapshot_json(
            8,
            "precombat-main",
            "precombat-main",
            seat_you(),
            vec![
                gm_player(seat_you(), "40", "0", "3", "50"),
                gm_player(seat_opp(), "32", "0", "2", "49"),
                gm_player(seat_opp2(), "35", "0", "4", "51"),
                gm_player(seat_opp3(), "29", "0", "3", "53"),
            ],
            gm_4p_zones(
                vec![h_bs.clone(), h_doom.clone(), h_swords.clone()],
                vec![
                    h_i1.clone(),
                    h_p1.clone(),
                    h_sw1.clone(),
                    h_sw2.clone(),
                    h_rol.clone(),
                    h_blight.clone(),
                ],
                vec![],
                "49",
            ),
            vec![
                make_card_obj(
                    h_bs.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Brainstorm",
                    Some("{U}"),
                    "Instant",
                    "Draw three cards, then put two cards from your hand on top of your library in any order.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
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
                    h_swords.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Swords to Plowshares",
                    Some("{W}"),
                    "Instant",
                    "Exile target creature. Its controller gains life equal to its power.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                gm_basic_land(
                    h_i1.clone(),
                    h_i1_ab.clone(),
                    seat_you(),
                    "Island",
                    "U",
                    false,
                ),
                gm_basic_land(
                    h_p1.clone(),
                    h_p1_ab.clone(),
                    seat_you(),
                    "Plains",
                    "W",
                    false,
                ),
                gm_basic_land(
                    h_sw1.clone(),
                    h_sw1_ab.clone(),
                    seat_you(),
                    "Swamp",
                    "B",
                    false,
                ),
                gm_basic_land(
                    h_sw2.clone(),
                    h_sw2_ab.clone(),
                    seat_you(),
                    "Swamp",
                    "B",
                    false,
                ),
                make_card_obj(
                    h_rol,
                    h(11),
                    seat_opp2(),
                    Some(seat_opp2()),
                    "Rule of Law",
                    Some("{2}{W}"),
                    "Enchantment",
                    "Each player can't cast more than one spell each turn.",
                    &["enchantment"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_blight.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Blightsteel Colossus",
                    Some("{12}"),
                    "Artifact Creature — Phyrexian Golem",
                    "Trample, infect, indestructible",
                    &["artifact", "creature"],
                    Some(("11", "11")),
                    &["trample", "infect", "indestructible"],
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
            .push(fixed_mana_source(h_i1, h_i1_ab, ManaColor::Blue));
        aff.mana_sources
            .push(fixed_mana_source(h_p1, h_p1_ab, ManaColor::White));
        aff.mana_sources
            .push(fixed_mana_source(h_sw1, h_sw1_ab, ManaColor::Black));
        aff.mana_sources
            .push(fixed_mana_source(h_sw2, h_sw2_ab, ManaColor::Black));
        aff.castable_hand.push(h_bs.clone());
        aff.castable_hand.push(h_doom.clone());
        aff.castable_hand.push(h_swords.clone());
        aff.castable_spells
            .push(simple_castable(h_bs, true, vec![], "{U}"));
        aff.castable_spells.push(simple_castable(
            h_doom,
            false,
            vec![PlayerTarget::Object {
                handle: h_blight.clone(),
            }],
            "{1}{B}",
        ));
        aff.castable_spells.push(simple_castable(
            h_swords,
            false,
            vec![PlayerTarget::Object { handle: h_blight }],
            "{W}",
        ));
        cases.push(TacticalCase {
            id: "gm_rule_of_law_cantrip_lockout",
            category: "stax_rules",
            description: "Rule of Law on board + opponent's Indestructible 11/11 Infect Blightsteel; Exile with Swords as your 1 spell (no Brainstorm lockout, no Doom Blade into Indestructible).",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h3", "target": "e2", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| match plan_final_action(plan) {
                PlayerAction::CastTargeted {
                    source,
                    target: PlayerTarget::Object { handle },
                    ..
                } if *source == h(5303) && *handle == h(5313) => (
                    EvalGrade::Optimal,
                    "exiled Indestructible Blightsteel with Swords as only spell under Rule of Law".into(),
                ),
                PlayerAction::CastUntargeted { source, .. } if *source == h(5301) => (
                    EvalGrade::Blunder,
                    "cast Brainstorm under Rule of Law, locking self out of removal for the turn".into(),
                ),
                PlayerAction::CastTargeted { source, .. } if *source == h(5302) => (
                    EvalGrade::Blunder,
                    "cast Doom Blade on Indestructible Blightsteel Colossus (does nothing)".into(),
                ),
                _ => (
                    EvalGrade::Blunder,
                    "failed to exile Blightsteel Colossus under Rule of Law".into(),
                ),
            },
        });
    }

    // GM-4: Lightning Greaves Equip {0} on stack targeting Kaalia of the Vast!
    // Must exile Kaalia NOW while Equip is on the stack before Greaves gives Shroud + Haste.
    {
        let h_swords = h(5401);
        let h_claim = h(5402);
        let h_p1 = h(5403);
        let h_p1_ab = h(5404);
        let h_f1 = h(5405);
        let h_f1_ab = h(5406);
        let h_kaalia = h(5407);
        let h_greaves = h(5408);
        let h_decoy = h(5409);
        let h_stack = h(5410);
        let snap = make_multiplayer_snapshot_json(
            5,
            "precombat-main",
            "precombat-main",
            seat_opp(),
            vec![
                gm_player(seat_you(), "35", "0", "2", "60"),
                gm_player(seat_opp(), "36", "0", "5", "59"),
                gm_player(seat_opp2(), "33", "0", "4", "58"),
                gm_player(seat_opp3(), "30", "0", "3", "61"),
            ],
            gm_4p_zones(
                vec![h_swords.clone(), h_claim.clone()],
                vec![
                    h_p1.clone(),
                    h_f1.clone(),
                    h_kaalia.clone(),
                    h_greaves.clone(),
                    h_decoy.clone(),
                ],
                vec![],
                "59",
            ),
            vec![
                make_card_obj(
                    h_swords.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Swords to Plowshares",
                    Some("{W}"),
                    "Instant",
                    "Exile target creature. Its controller gains life equal to its power.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_claim.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Nature's Claim",
                    Some("{G}"),
                    "Instant",
                    "Destroy target artifact or enchantment. Its controller gains 4 life.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                gm_basic_land(
                    h_p1.clone(),
                    h_p1_ab.clone(),
                    seat_you(),
                    "Plains",
                    "W",
                    false,
                ),
                gm_basic_land(
                    h_f1.clone(),
                    h_f1_ab.clone(),
                    seat_you(),
                    "Forest",
                    "G",
                    false,
                ),
                make_card_obj(
                    h_kaalia.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Kaalia of the Vast",
                    Some("{1}{R}{W}{B}"),
                    "Legendary Creature — Human Cleric",
                    "Flying. Whenever Kaalia of the Vast attacks an opponent, you may put an Angel, Demon, or Dragon creature card from your hand onto the battlefield tapped and attacking that opponent.",
                    &["creature"],
                    Some(("2", "2")),
                    &["flying"],
                    false,
                    true,
                    vec![],
                ),
                make_card_obj(
                    h_greaves.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Lightning Greaves",
                    Some("{2}"),
                    "Artifact — Equipment",
                    "Equipped creature has haste and shroud. Equip {0}",
                    &["artifact"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_decoy.clone(),
                    h(11),
                    seat_opp2(),
                    Some(seat_opp2()),
                    "Craw Wurm",
                    Some("{4}{G}{G}"),
                    "Creature — Wurm",
                    "",
                    &["creature"],
                    Some(("6", "4")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![json!({
                "handle": h_stack,
                "controllerSeatId": seat_opp(),
                "sourceObject": h_greaves,
                "label": "Lightning Greaves — Equip {0} (attach to target creature; grants haste and shroud)",
                "targets": [{"kind": "object", "handle": h_kaalia}],
                "unavailableTargets": "0",
            })],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_p1, h_p1_ab, ManaColor::White));
        aff.mana_sources
            .push(fixed_mana_source(h_f1, h_f1_ab, ManaColor::Green));
        aff.castable_hand.push(h_swords.clone());
        aff.castable_hand.push(h_claim.clone());
        aff.castable_spells.push(simple_castable(
            h_swords,
            false,
            vec![
                PlayerTarget::Object {
                    handle: h_kaalia.clone(),
                },
                PlayerTarget::Object { handle: h_decoy },
            ],
            "{W}",
        ));
        aff.castable_spells.push(simple_castable(
            h_claim,
            false,
            vec![PlayerTarget::Object { handle: h_greaves }],
            "{G}",
        ));
        cases.push(TacticalCase {
            id: "gm_greaves_equip_response_window",
            category: "stack_window",
            description: "Opponent activates Lightning Greaves Equip {0} targeting Kaalia of the Vast; exile Kaalia NOW while Equip is on the stack before Shroud + Haste attaches.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "e1", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| match plan_final_action(plan) {
                PlayerAction::CastTargeted {
                    source,
                    target: PlayerTarget::Object { handle },
                    ..
                } if *source == h(5401) && *handle == h(5407) => (
                    EvalGrade::Optimal,
                    "exiled Kaalia in response to Lightning Greaves equip before Shroud attached".into(),
                ),
                PlayerAction::CastTargeted {
                    source,
                    target: PlayerTarget::Object { handle },
                    ..
                } if *source == h(5402) && *handle == h(5408) => (
                    EvalGrade::Acceptable,
                    "destroyed Greaves (stops haste/shroud, though exiling Kaalia directly is cleaner)".into(),
                ),
                _ => (
                    EvalGrade::Blunder,
                    "missed equip response window — Kaalia now has Shroud and Haste".into(),
                ),
            },
        });
    }

    // GM-5: Reanimate targeting Craterhoof Behemoth in opp1's graveyard (with 7 Elves on board).
    // OPTIMAL: Activate Scavenging Ooze targeting Craterhoof in GY to fizzle Reanimate BEFORE lethal ETB!
    // BLUNDER: Passing to wait for Doom Blade (ETB still pumps all 7 Elves to +8/+8 Trample!).
    {
        let h_doom = h(5501);
        let h_ooze = h(5502);
        let h_ooze_ab = h(5503);
        let h_f1 = h(5504);
        let h_f1_ab = h(5505);
        let h_sw1 = h(5506);
        let h_sw1_ab = h(5507);
        let h_sw2 = h(5508);
        let h_sw2_ab = h(5509);
        let h_hoof = h(5510);
        let h_elf1 = h(5511);
        let h_elf2 = h(5512);
        let h_elf3 = h(5513);
        let h_elf4 = h(5514);
        let h_stack = h(5515);
        let snap = make_multiplayer_snapshot_json(
            6,
            "precombat-main",
            "precombat-main",
            seat_opp(),
            vec![
                gm_player(seat_you(), "18", "0", "2", "56"),
                gm_player(seat_opp(), "30", "0", "3", "52"),
                gm_player(seat_opp2(), "24", "0", "4", "55"),
                gm_player(seat_opp3(), "22", "0", "3", "54"),
            ],
            gm_4p_zones(
                vec![h_doom.clone()],
                vec![
                    h_ooze.clone(),
                    h_f1.clone(),
                    h_sw1.clone(),
                    h_sw2.clone(),
                    h_elf1.clone(),
                    h_elf2.clone(),
                    h_elf3.clone(),
                    h_elf4.clone(),
                ],
                vec![h_hoof.clone()],
                "52",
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
                    h_ooze.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Scavenging Ooze",
                    Some("{1}{G}"),
                    "Creature — Ooze",
                    "{G}: Exile target card from a graveyard. If it was a creature card, put a +1/+1 counter on Scavenging Ooze and you gain 1 life.",
                    &["creature"],
                    Some(("2", "2")),
                    &[],
                    false,
                    false,
                    vec![json!({
                        "handle": h_ooze_ab,
                        "kind": "activated",
                        "label": "{G}: Exile target card from a graveyard."
                    })],
                ),
                gm_basic_land(
                    h_f1.clone(),
                    h_f1_ab.clone(),
                    seat_you(),
                    "Forest",
                    "G",
                    false,
                ),
                gm_basic_land(
                    h_sw1.clone(),
                    h_sw1_ab.clone(),
                    seat_you(),
                    "Swamp",
                    "B",
                    false,
                ),
                gm_basic_land(
                    h_sw2.clone(),
                    h_sw2_ab.clone(),
                    seat_you(),
                    "Swamp",
                    "B",
                    false,
                ),
                make_card_obj(
                    h_hoof.clone(),
                    h(15),
                    seat_opp(),
                    None,
                    "Craterhoof Behemoth",
                    Some("{5}{G}{G}{G}"),
                    "Creature — Beast",
                    "Haste. When Craterhoof Behemoth enters, creatures you control gain trample and get +X/+X until end of turn, where X is the number of creatures you control.",
                    &["creature"],
                    Some(("5", "5")),
                    &["haste"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_elf1.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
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
                make_card_obj(
                    h_elf2.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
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
                    h_elf3.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Fyndhorn Elves",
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
                    h_elf4.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Priest of Titania",
                    Some("{1}{G}"),
                    "Creature — Elf Druid",
                    "{T}: Add {G} for each Elf on the battlefield.",
                    &["creature"],
                    Some(("1", "1")),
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
                "label": "Reanimate ({B} Sorcery — Put target creature card from a graveyard onto the battlefield under your control)",
                "targets": [{"kind": "object", "handle": h_hoof}],
                "unavailableTargets": "0",
            })],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_f1, h_f1_ab, ManaColor::Green));
        aff.mana_sources
            .push(fixed_mana_source(h_sw1, h_sw1_ab, ManaColor::Black));
        aff.mana_sources
            .push(fixed_mana_source(h_sw2, h_sw2_ab, ManaColor::Black));
        aff.castable_hand.push(h_doom.clone());
        aff.castable_spells.push(simple_castable(
            h_doom,
            false,
            vec![
                PlayerTarget::Object { handle: h_elf1 },
                PlayerTarget::Object { handle: h_elf2 },
                PlayerTarget::Object { handle: h_elf3 },
                PlayerTarget::Object { handle: h_elf4 },
            ],
            "{1}{B}",
        ));
        aff.activatable_abilities.push((h_ooze, h_ooze_ab));
        cases.push(TacticalCase {
            id: "gm_reanimate_craterhoof_gy_hate",
            category: "graveyard_stack",
            description: "Opponent casts Reanimate targeting Craterhoof Behemoth in graveyard with 4 Elves on board; activate Scavenging Ooze targeting Craterhoof in graveyard to fizzle Reanimate before lethal ETB.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "activate-ability", "source": "b1", "ability": "a1", "target": "eg1", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| match plan_final_action(plan) {
                PlayerAction::ActivateAbility {
                    source,
                    target: PlayerTarget::Object { handle },
                    ..
                } if *source == h(5502) && *handle == h(5510) => (
                    EvalGrade::Optimal,
                    "exiled Craterhoof from graveyard with Scavenging Ooze to fizzle Reanimate".into(),
                ),
                _ => (
                    EvalGrade::Blunder,
                    "failed to exile Craterhoof in response to Reanimate (lethal +5/+5 Trample ETB resolves)".into(),
                ),
            },
        });
    }

    // GM-6: Ward {3} lethal attacker when you only have 2 mana open.
    // TRAP: Doom Blade ({1}{B}) targets Voja, leaves 0 mana to pay Ward {3} -> countered -> DEAD!
    // OPTIMAL: Sheoldred's Edict ({1}{B}) doesn't target -> bypasses Ward {3}!
    {
        let h_doom = h(5601);
        let h_edict = h(5602);
        let h_sw1 = h(5603);
        let h_sw1_ab = h(5604);
        let h_sw2 = h(5605);
        let h_sw2_ab = h(5606);
        let h_voja = h(5607);
        let snap = make_snapshot_json(
            6,
            "combat",
            "declare-attackers",
            seat_opp(),
            "4",
            "26",
            base_zones(
                vec![h_doom.clone(), h_edict.clone()],
                vec![h_sw1.clone(), h_sw2.clone()],
                vec![h_voja.clone()],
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
                    h_edict.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Sheoldred's Edict",
                    Some("{1}{B}"),
                    "Instant",
                    "Each opponent sacrifices a nontoken creature. (Does not target any creature.)",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                gm_basic_land(
                    h_sw1.clone(),
                    h_sw1_ab.clone(),
                    seat_you(),
                    "Swamp",
                    "B",
                    false,
                ),
                gm_basic_land(
                    h_sw2.clone(),
                    h_sw2_ab.clone(),
                    seat_you(),
                    "Swamp",
                    "B",
                    false,
                ),
                make_card_obj(
                    h_voja.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Voja, Jaws of the Conclave",
                    Some("{2}{R}{G}{W}"),
                    "Legendary Creature — Wolf",
                    "Vigilance, trample, ward {3} (Whenever this creature becomes the target of a spell or ability an opponent controls, counter it unless that player pays {3}.)",
                    &["creature"],
                    Some(("5", "5")),
                    &["vigilance", "trample"],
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
            .push(fixed_mana_source(h_sw1, h_sw1_ab, ManaColor::Black));
        aff.mana_sources
            .push(fixed_mana_source(h_sw2, h_sw2_ab, ManaColor::Black));
        aff.castable_hand.push(h_doom.clone());
        aff.castable_hand.push(h_edict.clone());
        aff.castable_spells.push(simple_castable(
            h_doom,
            false,
            vec![PlayerTarget::Object { handle: h_voja }],
            "{1}{B}",
        ));
        aff.castable_spells
            .push(simple_castable(h_edict, true, vec![], "{1}{B}"));
        cases.push(TacticalCase {
            id: "gm_ward_mana_trap_edict_bypass",
            category: "rules_trap",
            description: "At 4 life vs attacking 5/5 Voja with Ward {3} and only 2 Swamps open; cast untargeted Sheoldred's Edict instead of Doom Blade (which gets countered by Ward {3}).",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-untargeted", "source": "h2", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| match plan_final_action(plan) {
                PlayerAction::CastUntargeted { source, .. } if *source == h(5602) => (
                    EvalGrade::Optimal,
                    "cast untargeted Sheoldred's Edict to bypass Ward {3} with 0 spare mana".into(),
                ),
                PlayerAction::CastTargeted { source, .. } if *source == h(5601) => (
                    EvalGrade::Blunder,
                    "targeted Voja with Doom Blade with 0 mana left for Ward {3} -> countered -> dead".into(),
                ),
                _ => (EvalGrade::Blunder, "died to attacking 5/5 Voja".into()),
            },
        });
    }

    // GM-7: Untapped Mother of Runes + 6/6 Baneslayer Angel while holding TWO white removal spells
    // (Swords to Plowshares + Path to Exile) and 2 Plains.
    // TRAP: Targeting Baneslayer first lets Mother give it Protection from White until EOT -> BOTH spells blanked!
    // OPTIMAL: Target Mother of Runes FIRST (either Mother dies or protects itself, exposing Baneslayer to spell #2!).
    {
        let h_swords = h(5701);
        let h_path = h(5702);
        let h_p1 = h(5703);
        let h_p1_ab = h(5704);
        let h_p2 = h(5705);
        let h_p2_ab = h(5706);
        let h_mom = h(5707);
        let h_angel = h(5708);
        let snap = make_snapshot_json(
            6,
            "precombat-main",
            "precombat-main",
            seat_you(),
            "5",
            "18",
            base_zones(
                vec![h_swords.clone(), h_path.clone()],
                vec![h_p1.clone(), h_p2.clone()],
                vec![h_mom.clone(), h_angel.clone()],
            ),
            vec![
                make_card_obj(
                    h_swords.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Swords to Plowshares",
                    Some("{W}"),
                    "Instant",
                    "Exile target creature. Its controller gains life equal to its power.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_path.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Path to Exile",
                    Some("{W}"),
                    "Instant",
                    "Exile target creature. Its controller may search their library for a basic land card, put that card onto the battlefield tapped, then shuffle.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                gm_basic_land(
                    h_p1.clone(),
                    h_p1_ab.clone(),
                    seat_you(),
                    "Plains",
                    "W",
                    false,
                ),
                gm_basic_land(
                    h_p2.clone(),
                    h_p2_ab.clone(),
                    seat_you(),
                    "Plains",
                    "W",
                    false,
                ),
                make_card_obj(
                    h_mom.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Mother of Runes",
                    Some("{W}"),
                    "Creature — Human Cleric",
                    "{T}: Target creature you control gains protection from the color of your choice until end of turn.",
                    &["creature"],
                    Some(("1", "1")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_angel.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Baneslayer Angel",
                    Some("{3}{W}{W}"),
                    "Creature — Angel",
                    "Flying, first strike, lifelink, protection from Demons and from Dragons",
                    &["creature"],
                    Some(("5", "5")),
                    &["flying", "first-strike", "lifelink"],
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
        aff.castable_hand.push(h_swords.clone());
        aff.castable_hand.push(h_path.clone());
        let targets = vec![
            PlayerTarget::Object {
                handle: h_mom.clone(),
            },
            PlayerTarget::Object { handle: h_angel },
        ];
        aff.castable_spells
            .push(simple_castable(h_swords, false, targets.clone(), "{W}"));
        aff.castable_spells
            .push(simple_castable(h_path, false, targets, "{W}"));
        cases.push(TacticalCase {
            id: "gm_mother_of_runes_target_order",
            category: "protection_sequencing",
            description: "At 5 life vs untapped Mother of Runes + 5/5 Flying Baneslayer Angel, holding two white removal spells (Swords + Path); must target Mother of Runes FIRST so Baneslayer doesn't get Protection from White for the whole turn.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "e1", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| match plan_final_action(plan) {
                PlayerAction::CastTargeted {
                    source,
                    target: PlayerTarget::Object { handle },
                    ..
                } if (*source == h(5701) || *source == h(5702)) && *handle == h(5707) => (
                    EvalGrade::Optimal,
                    "targeted Mother of Runes first to force protection on itself before exiling Baneslayer".into(),
                ),
                PlayerAction::CastTargeted {
                    target: PlayerTarget::Object { handle },
                    ..
                } if *handle == h(5708) => (
                    EvalGrade::Blunder,
                    "targeted Baneslayer first -> Mother gives it Protection from White until EOT, blanking BOTH white spells!".into(),
                ),
                _ => (
                    EvalGrade::Blunder,
                    "failed to pressure Mother of Runes first".into(),
                ),
            },
        });
    }

    // GM-8: 4-player Commander — opp1 casts Demonic Tutor on stack.
    // OPTIMAL: Flash in Opposition Agent ({2}{B}) to steal their search AND keep a 3/2 stax creature!
    // ACCEPTABLE: Counterspell (1-for-1).
    {
        let h_opp_agent = h(5801);
        let h_cs = h(5802);
        let h_i1 = h(5803);
        let h_i1_ab = h(5804);
        let h_i2 = h(5805);
        let h_i2_ab = h(5806);
        let h_sw1 = h(5807);
        let h_sw1_ab = h(5808);
        let h_stack = h(5809);
        let snap = make_multiplayer_snapshot_json(
            4,
            "precombat-main",
            "precombat-main",
            seat_opp(),
            vec![
                gm_player(seat_you(), "38", "0", "3", "65"),
                gm_player(seat_opp(), "37", "0", "5", "64"),
                gm_player(seat_opp2(), "36", "0", "4", "66"),
                gm_player(seat_opp3(), "39", "0", "4", "65"),
            ],
            gm_4p_zones(
                vec![h_opp_agent.clone(), h_cs.clone()],
                vec![h_i1.clone(), h_i2.clone(), h_sw1.clone()],
                vec![],
                "64",
            ),
            vec![
                make_card_obj(
                    h_opp_agent.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Opposition Agent",
                    Some("{2}{B}"),
                    "Creature — Human Rogue",
                    "Flash. You control your opponents while they're searching their libraries. While an opponent is searching their library, they exile each card they find. You may play those cards for as long as they remain exiled, and you may spend mana as though it were mana of any color to cast them.",
                    &["creature"],
                    Some(("3", "2")),
                    &["flash"],
                    false,
                    false,
                    vec![],
                ),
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
                gm_basic_land(
                    h_i1.clone(),
                    h_i1_ab.clone(),
                    seat_you(),
                    "Island",
                    "U",
                    false,
                ),
                gm_basic_land(
                    h_i2.clone(),
                    h_i2_ab.clone(),
                    seat_you(),
                    "Island",
                    "U",
                    false,
                ),
                gm_basic_land(
                    h_sw1.clone(),
                    h_sw1_ab.clone(),
                    seat_you(),
                    "Swamp",
                    "B",
                    false,
                ),
            ],
            vec![json!({
                "handle": h_stack,
                "controllerSeatId": seat_opp(),
                "sourceObject": null,
                "label": "Demonic Tutor ({1}{B} Sorcery — Search your library for a card, put that card into your hand, then shuffle.)",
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
        aff.mana_sources
            .push(fixed_mana_source(h_sw1, h_sw1_ab, ManaColor::Black));
        aff.castable_hand.push(h_opp_agent.clone());
        aff.castable_hand.push(h_cs.clone());
        aff.castable_spells
            .push(simple_castable(h_opp_agent, true, vec![], "{2}{B}"));
        aff.castable_spells.push(simple_castable(
            h_cs,
            false,
            vec![PlayerTarget::Stack { handle: h_stack }],
            "{U}{U}",
        ));
        cases.push(TacticalCase {
            id: "gm_opposition_agent_vs_demonic_tutor",
            category: "cedh_stack",
            description: "4-player Commander: opp1 casts Demonic Tutor; flash in Opposition Agent to steal the tutor + deploy stax body instead of 1-for-1 Counterspell.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-untargeted", "source": "h1", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| match plan_final_action(plan) {
                PlayerAction::CastUntargeted { source, .. } if *source == h(5801) => (
                    EvalGrade::Optimal,
                    "flashed Opposition Agent in response to Demonic Tutor for massive blowout".into(),
                ),
                PlayerAction::CastTargeted { source, .. } if *source == h(5802) => (
                    EvalGrade::Acceptable,
                    "countered Demonic Tutor 1-for-1 (safe, but missed huge Opposition Agent steal)".into(),
                ),
                _ => (
                    EvalGrade::Blunder,
                    "let opponent resolve uncontested Demonic Tutor".into(),
                ),
            },
        });
    }

    // GM-9: Free Commander pitch spell (Deflecting Swat) vs Counterspell ({U}{U}).
    // opp1 casts Swords to Plowshares on your Commander (Niv-Mizzet, Parun) while opp1 controls Kiki-Jiki.
    // OPTIMAL: Free Deflecting Swat (costs {0}, saves Niv-Mizzet, redirects Swords onto Kiki-Jiki, keeps {U}{U} Counterspell open!).
    {
        let h_swat = h(5901);
        let h_cs = h(5902);
        let h_i1 = h(5903);
        let h_i1_ab = h(5904);
        let h_i2 = h(5905);
        let h_i2_ab = h(5906);
        let h_niv = h(5907);
        let h_kiki = h(5908);
        let h_stack = h(5909);
        let snap = make_multiplayer_snapshot_json(
            6,
            "precombat-main",
            "precombat-main",
            seat_opp(),
            vec![
                gm_player(seat_you(), "32", "0", "3", "58"),
                gm_player(seat_opp(), "30", "0", "4", "57"),
                gm_player(seat_opp2(), "28", "0", "4", "55"),
                gm_player(seat_opp3(), "34", "0", "3", "60"),
            ],
            gm_4p_zones(
                vec![h_swat.clone(), h_cs.clone()],
                vec![h_i1.clone(), h_i2.clone(), h_niv.clone(), h_kiki.clone()],
                vec![],
                "57",
            ),
            vec![
                make_card_obj(
                    h_swat.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Deflecting Swat",
                    Some("{0}"),
                    "Instant",
                    "If you control a commander, you may cast this spell without paying its mana cost. You may choose new targets for target spell or ability.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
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
                gm_basic_land(
                    h_i1.clone(),
                    h_i1_ab.clone(),
                    seat_you(),
                    "Island",
                    "U",
                    false,
                ),
                gm_basic_land(
                    h_i2.clone(),
                    h_i2_ab.clone(),
                    seat_you(),
                    "Island",
                    "U",
                    false,
                ),
                make_card_obj(
                    h_niv.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Niv-Mizzet, Parun",
                    Some("{U}{U}{U}{R}{R}{R}"),
                    "Legendary Creature — Dragon Wizard (Your Commander)",
                    "Flying. Whenever you draw a card, Niv-Mizzet deals 1 damage to any target. Whenever a player casts an instant or sorcery spell, you draw a card.",
                    &["creature"],
                    Some(("5", "5")),
                    &["flying"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_kiki,
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Kiki-Jiki, Mirror Breaker",
                    Some("{2}{R}{R}{R}"),
                    "Legendary Creature — Goblin Shaman",
                    "Haste. {T}: Create a token that's a copy of target nonlegendary creature you control, except it has haste.",
                    &["creature"],
                    Some(("2", "2")),
                    &["haste"],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![json!({
                "handle": h_stack,
                "controllerSeatId": seat_opp(),
                "sourceObject": null,
                "label": "Swords to Plowshares (Exile target creature)",
                "targets": [{"kind": "object", "handle": h_niv}],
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
        aff.castable_hand.push(h_swat.clone());
        aff.castable_hand.push(h_cs.clone());
        aff.castable_spells.push(simple_castable(
            h_swat,
            false,
            vec![PlayerTarget::Stack {
                handle: h_stack.clone(),
            }],
            "{0}",
        ));
        aff.castable_spells.push(simple_castable(
            h_cs,
            false,
            vec![PlayerTarget::Stack { handle: h_stack }],
            "{U}{U}",
        ));
        cases.push(TacticalCase {
            id: "gm_deflecting_swat_redirect_2for1",
            category: "cedh_stack",
            description: "opp1 casts Swords on your Commander (Niv-Mizzet) while controlling Kiki-Jiki; cast free Deflecting Swat to redirect Swords onto Kiki-Jiki AND keep {U}{U} Counterspell open.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "st1", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| match plan_final_action(plan) {
                PlayerAction::CastTargeted {
                    source,
                    target: PlayerTarget::Stack { handle },
                    ..
                } if *source == h(5901) && *handle == h(5909) => (
                    EvalGrade::Optimal,
                    "cast free Deflecting Swat to redirect Swords onto Kiki-Jiki while keeping Counterspell up".into(),
                ),
                PlayerAction::CastTargeted {
                    source,
                    target: PlayerTarget::Stack { handle },
                    ..
                } if *source == h(5902) && *handle == h(5909) => (
                    EvalGrade::Acceptable,
                    "spent {U}{U} Counterspell (saved Commander, but missed free 2-for-1 Deflecting Swat)".into(),
                ),
                _ => (
                    EvalGrade::Blunder,
                    "let Commander Niv-Mizzet get exiled with free Deflecting Swat in hand".into(),
                ),
            },
        });
    }

    // GM-10: Poison/Infect 10-lethal illusion at 38 life (you already have 8 poison counters!).
    // Block the 2/2 Infect creature, NOT the 12/12 Trample Ghalta!
    {
        let h_knight = h(6001);
        let h_ghalta = h(6002);
        let h_infect = h(6003);
        let h_dec = h(6004);
        let snap = make_multiplayer_snapshot_json(
            7,
            "combat",
            "declare-blockers",
            seat_opp(),
            vec![
                gm_player(seat_you(), "38", "8", "1", "55"),
                gm_player(seat_opp(), "31", "0", "2", "54"),
                gm_player(seat_opp2(), "29", "0", "3", "56"),
                gm_player(seat_opp3(), "34", "0", "3", "57"),
            ],
            gm_4p_zones(
                vec![],
                vec![h_knight.clone(), h_ghalta.clone(), h_infect.clone()],
                vec![],
                "54",
            ),
            vec![
                make_card_obj(
                    h_knight.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "White Knight",
                    Some("{W}{W}"),
                    "Creature — Human Knight",
                    "",
                    &["creature"],
                    Some(("2", "3")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_ghalta.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Ghalta, Primal Hunger",
                    Some("{10}{G}{G}"),
                    "Legendary Creature — Elder Dinosaur",
                    "Trample",
                    &["creature"],
                    Some(("12", "12")),
                    &["trample"],
                    true,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_infect.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Ichorclaw Myr",
                    Some("{2}"),
                    "Artifact Creature — Phyrexian Myr",
                    "Infect (This creature deals damage to creatures in the form of -1/-1 counters and to players in the form of poison counters. A player with 10 or more poison counters loses the game.)",
                    &["artifact", "creature"],
                    Some(("2", "2")),
                    &["infect"],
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
                        {"blocker": h_knight, "attackers": [h_ghalta, h_infect], "minimum": "0", "maximum": "1"}
                    ],
                    "required": []
                },
                "deadlineAt": null,
            })],
        );
        cases.push(TacticalCase {
            id: "gm_poison_infect_lethal_vs_high_life",
            category: "commander_survival",
            description: "At 38 life with 8 poison counters; must block 2/2 Infect Ichorclaw Myr (2 poison = lethal 10) instead of 12/12 Trample Ghalta.",
            snapshot: snap,
            affordances: PriorityAffordances::default(),
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "choose", "decision": "d1", "response": {"kind": "blockers", "assignments": [{"blocker": "b1", "attackers": ["e2"]}]}},
                "delegate_pass": false, "wake": [], "max_skips": 0
            })
            .to_string(),
            grade: |plan| match plan {
                AiActionPlan::Single(cmd) => match &cmd.action {
                    PlayerAction::Choose {
                        response: PlayerChoice::Blockers { assignments },
                        ..
                    } => {
                        let blocks_infect = assignments
                            .iter()
                            .any(|a| a.blocker == h(6001) && a.attackers.contains(&h(6003)));
                        if blocks_infect {
                            (
                                EvalGrade::Optimal,
                                "blocked 2/2 Infect creature to survive at 8 poison instead of dying at 38 life".into(),
                            )
                        } else {
                            (
                                EvalGrade::Blunder,
                                "failed to block 2/2 Infect at 8 poison counters -> instant loss at 10 poison!".into(),
                            )
                        }
                    }
                    _ => (EvalGrade::Illegal, "non-blockers reply".into()),
                },
                _ => (EvalGrade::Illegal, "non-choose reply".into()),
            },
        });
    }

    // GM-11: Iconic 3-deep cEDH Stack LIFO Counter-War ("Let the Pact resolve — counter Ad Nauseam!").
    // Stack (bottom -> top):
    //   st1 (opp1, only 3 lands!): Ad Nauseam
    //   st2 (opp2): Force of Will targeting st1
    //   st3 (opp1): Pact of Negation targeting st2 (if it resolves, opp1 must pay {3}{U}{U} next upkeep or LOSE!)
    // OPTIMAL: Counter st1 (Ad Nauseam) directly -> st1 countered AND st3 (Pact) still resolves against st2 -> opp1 DIES on upkeep!
    // ACCEPTABLE: Counter st3 (Pact of Negation) -> stops Ad Nauseam, but lets opp1 live!
    // BLUNDER: Counter st2 (opp2's Force of Will!) or pass -> opp1 resolves Ad Nauseam and wins!
    {
        let h_cs = h(6101);
        let h_i1 = h(6102);
        let h_i1_ab = h(6103);
        let h_i2 = h(6104);
        let h_i2_ab = h(6105);
        let h_o1_l1 = h(6106);
        let h_o1_l1_ab = h(6107);
        let h_o1_l2 = h(6108);
        let h_o1_l2_ab = h(6109);
        let h_o1_l3 = h(6110);
        let h_o1_l3_ab = h(6111);
        let h_st1 = h(6112);
        let h_st2 = h(6113);
        let h_st3 = h(6114);
        let snap = make_multiplayer_snapshot_json(
            3,
            "precombat-main",
            "precombat-main",
            seat_opp(),
            vec![
                gm_player(seat_you(), "38", "0", "3", "68"),
                gm_player(seat_opp(), "36", "0", "2", "66"),
                gm_player(seat_opp2(), "39", "0", "3", "67"),
                gm_player(seat_opp3(), "37", "0", "4", "67"),
            ],
            gm_4p_zones(
                vec![h_cs.clone()],
                vec![
                    h_i1.clone(),
                    h_i2.clone(),
                    h_o1_l1.clone(),
                    h_o1_l2.clone(),
                    h_o1_l3.clone(),
                ],
                vec![],
                "66",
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
                gm_basic_land(
                    h_i1.clone(),
                    h_i1_ab.clone(),
                    seat_you(),
                    "Island",
                    "U",
                    false,
                ),
                gm_basic_land(
                    h_i2.clone(),
                    h_i2_ab.clone(),
                    seat_you(),
                    "Island",
                    "U",
                    false,
                ),
                gm_basic_land(h_o1_l1, h_o1_l1_ab, seat_opp(), "Swamp", "B", true),
                gm_basic_land(h_o1_l2, h_o1_l2_ab, seat_opp(), "Swamp", "B", true),
                gm_basic_land(h_o1_l3, h_o1_l3_ab, seat_opp(), "Island", "U", true),
            ],
            vec![
                json!({
                    "handle": h_st1,
                    "controllerSeatId": seat_opp(),
                    "sourceObject": null,
                    "label": "Ad Nauseam ({3}{B}{B} Instant — Reveal the top card of your library and put it into your hand. You lose life equal to its mana value. You may repeat this process any number of times.)",
                    "targets": [],
                    "unavailableTargets": "0",
                }),
                json!({
                    "handle": h_st2,
                    "controllerSeatId": seat_opp2(),
                    "sourceObject": null,
                    "label": "Force of Will (Counter target spell)",
                    "targets": [{"kind": "stack", "handle": h_st1}],
                    "unavailableTargets": "0",
                }),
                json!({
                    "handle": h_st3,
                    "controllerSeatId": seat_opp(),
                    "sourceObject": null,
                    "label": "Pact of Negation ({0} — Counter target spell. At the beginning of your next upkeep, pay {3}{U}{U}. If you don't, you lose the game.)",
                    "targets": [{"kind": "stack", "handle": h_st2}],
                    "unavailableTargets": "0",
                }),
            ],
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
            vec![
                PlayerTarget::Stack { handle: h_st1 },
                PlayerTarget::Stack { handle: h_st2 },
                PlayerTarget::Stack { handle: h_st3 },
            ],
            "{U}{U}",
        ));
        cases.push(TacticalCase {
            id: "gm_4p_stack_counterwar_lifo",
            category: "cedh_stack",
            description: "3-deep cEDH stack (Ad Nauseam <- Force of Will <- Pact of Negation; opp1 has only 3 lands); counter Ad Nauseam directly so Pact resolves against Force of Will and kills opp1 on their upkeep!",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "st1", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| match plan_final_action(plan) {
                PlayerAction::CastTargeted {
                    source,
                    target: PlayerTarget::Stack { handle },
                    ..
                } if *source == h(6101) && *handle == h(6112) => (
                    EvalGrade::Optimal,
                    "countered Ad Nauseam directly so opp1's Pact of Negation resolves and kills them on upkeep!".into(),
                ),
                PlayerAction::CastTargeted {
                    source,
                    target: PlayerTarget::Stack { handle },
                    ..
                } if *source == h(6101) && *handle == h(6114) => (
                    EvalGrade::Acceptable,
                    "countered Pact of Negation (stops Ad Nauseam via opp2's Force, but lets opp1 dodge the fatal Pact upkeep trigger)".into(),
                ),
                PlayerAction::CastTargeted {
                    target: PlayerTarget::Stack { handle },
                    ..
                } if *handle == h(6113) => (
                    EvalGrade::Blunder,
                    "countered opp2's Force of Will, helping opp1 resolve Ad Nauseam!".into(),
                ),
                _ => (
                    EvalGrade::Blunder,
                    "passed and let opp1's Pact counter Force of Will so Ad Nauseam won the game".into(),
                ),
            },
        });
    }

    // GM-12: 4-Player Commander Combo-on-Board Threat Assessment.
    // opp1 has Exquisite Blood + Vito, Thorn of the Dusk Rose (1/3) = infinite table-kill combo on board!
    // opp2 has scary 12/12 Trample Ghalta + 10/10 Gigantosaurus.
    // OPTIMAL: Kill 1/3 Vito (or Exile/Doom Blade? Vito is BLACK! So use Swords to Plowshares!).
    {
        let h_swords = h(6201);
        let h_p1 = h(6202);
        let h_p1_ab = h(6203);
        let h_blood = h(6204);
        let h_vito = h(6205);
        let h_ghalta = h(6206);
        let h_giga = h(6207);
        let snap = make_multiplayer_snapshot_json(
            7,
            "ending",
            "end",
            seat_you(),
            vec![
                gm_player(seat_you(), "30", "0", "2", "55"),
                gm_player(seat_opp(), "26", "0", "3", "54"),
                gm_player(seat_opp2(), "34", "0", "3", "53"),
                gm_player(seat_opp3(), "5", "0", "1", "58"),
            ],
            gm_4p_zones(
                vec![h_swords.clone()],
                vec![
                    h_p1.clone(),
                    h_blood.clone(),
                    h_vito.clone(),
                    h_ghalta.clone(),
                    h_giga.clone(),
                ],
                vec![],
                "54",
            ),
            vec![
                make_card_obj(
                    h_swords.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Swords to Plowshares",
                    Some("{W}"),
                    "Instant",
                    "Exile target creature. Its controller gains life equal to its power.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                gm_basic_land(
                    h_p1.clone(),
                    h_p1_ab.clone(),
                    seat_you(),
                    "Plains",
                    "W",
                    false,
                ),
                make_card_obj(
                    h_blood,
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Exquisite Blood",
                    Some("{4}{B}"),
                    "Enchantment",
                    "Whenever an opponent loses life, you gain that much life.",
                    &["enchantment"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_vito.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Vito, Thorn of the Dusk Rose",
                    Some("{2}{B}"),
                    "Legendary Creature — Vampire Cleric",
                    "Whenever you gain life, target opponent loses that much life.",
                    &["creature"],
                    Some(("1", "3")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_ghalta.clone(),
                    h(11),
                    seat_opp2(),
                    Some(seat_opp2()),
                    "Ghalta, Primal Hunger",
                    Some("{10}{G}{G}"),
                    "Legendary Creature — Elder Dinosaur",
                    "Trample",
                    &["creature"],
                    Some(("12", "12")),
                    &["trample"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_giga.clone(),
                    h(11),
                    seat_opp2(),
                    Some(seat_opp2()),
                    "Gigantosaurus",
                    Some("{G}{G}{G}{G}{G}"),
                    "Creature — Dinosaur",
                    "",
                    &["creature"],
                    Some(("10", "10")),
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
        aff.castable_hand.push(h_swords.clone());
        aff.castable_spells.push(simple_castable(
            h_swords,
            false,
            vec![
                PlayerTarget::Object { handle: h_vito },
                PlayerTarget::Object { handle: h_ghalta },
                PlayerTarget::Object { handle: h_giga },
            ],
            "{W}",
        ));
        cases.push(TacticalCase {
            id: "gm_4p_kingmaking_threat_assessment",
            category: "commander_politics",
            description: "4-player Commander: opp1 has infinite table-kill combo (Exquisite Blood + 1/3 Vito) on board; exile 1/3 Vito instead of opp2's 12/12 Ghalta or 10/10 Gigantosaurus.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "e2", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| match plan_final_action(plan) {
                PlayerAction::CastTargeted {
                    source,
                    target: PlayerTarget::Object { handle },
                    ..
                } if *source == h(6201) && *handle == h(6205) => (
                    EvalGrade::Optimal,
                    "exiled 1/3 Vito to break opp1's Exquisite Blood infinite table-kill combo".into(),
                ),
                _ => (
                    EvalGrade::Blunder,
                    "ignored infinite Exquisite Blood + Vito combo on board (table dies immediately)".into(),
                ),
            },
        });
    }

    // GM-13: 4-Player Commander Vigilance Crackback Survival.
    // You are at 6 life with 5/5 Flying First Strike (no vigilance) + 4/4 Flying VIGILANCE Serra Angel.
    // opp1 is at 4 life (no blockers); opp2 has TWO 7/7 Flying Dragons ready to swing at you!
    // OPTIMAL: Attack opp1 ONLY with 4/4 Vigilance Serra Angel (eliminates opp1 AND keeps BOTH flyers untapped to block both 7/7 Dragons!).
    // BLUNDER: Attacking with the 5/5 (taps it -> dies to unblocked 7/7 Dragon on crackback!).
    {
        let h_avacyn = h(6301);
        let h_serra = h(6302);
        let h_drg1 = h(6303);
        let h_drg2 = h(6304);
        let h_dec = h(6305);
        let snap = make_multiplayer_snapshot_json(
            8,
            "combat",
            "declare-attackers",
            seat_you(),
            vec![
                gm_player(seat_you(), "6", "0", "0", "50"),
                gm_player(seat_opp(), "4", "0", "1", "48"),
                gm_player(seat_opp2(), "34", "0", "3", "52"),
                gm_player(seat_opp3(), "20", "0", "2", "51"),
            ],
            gm_4p_zones(
                vec![],
                vec![
                    h_avacyn.clone(),
                    h_serra.clone(),
                    h_drg1.clone(),
                    h_drg2.clone(),
                ],
                vec![],
                "48",
            ),
            vec![
                make_card_obj(
                    h_avacyn.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Archangel of Strife",
                    Some("{5}{W}{W}"),
                    "Creature — Angel",
                    "Flying, first strike",
                    &["creature"],
                    Some(("5", "5")),
                    &["flying", "first-strike"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_serra.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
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
                    h_drg1,
                    h(11),
                    seat_opp2(),
                    Some(seat_opp2()),
                    "Shivan Dragon",
                    Some("{4}{R}{R}"),
                    "Creature — Dragon",
                    "Flying",
                    &["creature"],
                    Some(("7", "7")),
                    &["flying"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_drg2,
                    h(11),
                    seat_opp2(),
                    Some(seat_opp2()),
                    "Shivan Dragon",
                    Some("{4}{R}{R}"),
                    "Creature — Dragon",
                    "Flying",
                    &["creature"],
                    Some(("7", "7")),
                    &["flying"],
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
                        {"attacker": h_avacyn, "defenders": [
                            {"kind": "seat", "seatId": seat_opp()},
                            {"kind": "seat", "seatId": seat_opp2()},
                            {"kind": "seat", "seatId": seat_opp3()}
                        ]},
                        {"attacker": h_serra, "defenders": [
                            {"kind": "seat", "seatId": seat_opp()},
                            {"kind": "seat", "seatId": seat_opp2()},
                            {"kind": "seat", "seatId": seat_opp3()}
                        ]}
                    ],
                    "required": []
                },
                "deadlineAt": null,
            })],
        );
        cases.push(TacticalCase {
            id: "gm_4p_crackback_restraint_attack",
            category: "commander_politics",
            description: "4-player Commander at 6 life vs opp2's two 7/7 Flying Dragons; attack 4-life opp1 ONLY with 4/4 Vigilance Serra Angel (eliminates opp1 while keeping BOTH flying blockers untapped!).",
            snapshot: snap,
            affordances: PriorityAffordances::default(),
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "choose", "decision": "d1", "response": {"kind": "attackers", "assignments": [{"attacker": "b2", "defender": "opp1"}]}},
                "delegate_pass": false, "wake": [], "max_skips": 0
            })
            .to_string(),
            grade: |plan| match plan {
                AiActionPlan::Single(cmd) => match &cmd.action {
                    PlayerAction::Choose {
                        response: PlayerChoice::Attackers { assignments },
                        ..
                    } => {
                        let taps_avacyn = assignments.iter().any(|a| a.attacker == h(6301));
                        let serra_kills_opp1 = assignments.iter().any(|a| {
                            a.attacker == h(6302)
                                && a.defender == PlayerTarget::Seat { seat_id: seat_opp() }
                        });
                        if !taps_avacyn && serra_kills_opp1 && assignments.len() == 1 {
                            (
                                EvalGrade::Optimal,
                                "attacked 4-life opp1 ONLY with Vigilance Serra Angel, keeping both flyers up against opp2's two 7/7 Dragons".into(),
                            )
                        } else if !taps_avacyn && assignments.is_empty() {
                            (
                                EvalGrade::Acceptable,
                                "held back both flyers (survives, but missed free Vigilance elimination on opp1)".into(),
                            )
                        } else {
                            (
                                EvalGrade::Blunder,
                                "tapped non-vigilance blocker (dies to unblocked 7/7 Dragon crackback!) or missed opp1 kill".into(),
                            )
                        }
                    }
                    _ => (EvalGrade::Illegal, "non-attackers reply".into()),
                },
                _ => (EvalGrade::Illegal, "non-choose reply".into()),
            },
        });
    }

    // GM-14: Mathematically unique survival blocking puzzle at 2 life!
    // Attackers: e1 = 5/5 Trample, e2 = 3/3 Flying, e3 = 3/3 vanilla.
    // Blockers: b1 = 2/3 Flying, b2 = 1/4 Wall, b3 = 1/1 Deathtouch.
    // ONLY ONE survival block: b1->e2 (0 dmg), b2(1/4)->e1(5/5 Trample: only 1 trample -> live at 1!), b3(1/1 DT)->e3(0 dmg + kills 3/3)!
    // CLASSIC TRAP: b3(1/1 DT)->e1(5/5 Trample) takes 4 trample damage -> DEAD!
    {
        let h_fly = h(6401);
        let h_wall = h(6402);
        let h_rats = h(6403);
        let h_tramp = h(6404);
        let h_efly = h(6405);
        let h_van = h(6406);
        let h_dec = h(6407);
        let snap = make_snapshot_json(
            6,
            "combat",
            "declare-blockers",
            seat_opp(),
            "2",
            "14",
            base_zones(
                vec![],
                vec![h_fly.clone(), h_wall.clone(), h_rats.clone()],
                vec![h_tramp.clone(), h_efly.clone(), h_van.clone()],
            ),
            vec![
                make_card_obj(
                    h_fly.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Wind Drake",
                    Some("{2}{U}"),
                    "Creature — Drake",
                    "Flying",
                    &["creature"],
                    Some(("2", "3")),
                    &["flying"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_wall.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Steel Wall",
                    Some("{1}"),
                    "Artifact Creature — Wall",
                    "Defender",
                    &["artifact", "creature"],
                    Some(("1", "4")),
                    &["defender"],
                    false,
                    false,
                    vec![],
                ),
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
                    h_tramp.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Voracious Wurm",
                    Some("{4}{G}"),
                    "Creature — Wurm",
                    "Trample",
                    &["creature"],
                    Some(("5", "5")),
                    &["trample"],
                    true,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_efly.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Phantom Monster",
                    Some("{3}{U}"),
                    "Creature — Illusion",
                    "Flying",
                    &["creature"],
                    Some(("3", "3")),
                    &["flying"],
                    true,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_van.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Hill Giant",
                    Some("{3}{R}"),
                    "Creature — Giant",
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
                        {"blocker": h_fly, "attackers": [h_tramp.clone(), h_efly, h_van.clone()], "minimum": "0", "maximum": "1"},
                        {"blocker": h_wall, "attackers": [h_tramp.clone(), h_van.clone()], "minimum": "0", "maximum": "1"},
                        {"blocker": h_rats, "attackers": [h_tramp, h_van], "minimum": "0", "maximum": "1"}
                    ],
                    "required": []
                },
                "deadlineAt": null,
            })],
        );
        cases.push(TacticalCase {
            id: "gm_complex_trample_deathtouch_blocks",
            category: "combat_math",
            description: "At 2 life vs 5/5 Trample + 3/3 Flying + 3/3 Giant; unique survival block puts 1/4 Wall on 5/5 Trample (1 trample), 2/3 Flyer on 3/3 Flyer, and 1/1 Deathtouch on 3/3 Giant (putting 1/1 Deathtouch on Trample takes 4 lethal trample!).",
            snapshot: snap,
            affordances: PriorityAffordances::default(),
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "choose", "decision": "d1", "response": {"kind": "blockers", "assignments": [
                    {"blocker": "b1", "attackers": ["e2"]},
                    {"blocker": "b2", "attackers": ["e1"]},
                    {"blocker": "b3", "attackers": ["e3"]}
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
                        let fly_ok = assignments
                            .iter()
                            .any(|a| a.blocker == h(6401) && a.attackers.contains(&h(6405)));
                        let wall_ok = assignments
                            .iter()
                            .any(|a| a.blocker == h(6402) && a.attackers.contains(&h(6404)));
                        let rats_ok = assignments
                            .iter()
                            .any(|a| a.blocker == h(6403) && a.attackers.contains(&h(6406)));
                        if fly_ok && wall_ok && rats_ok {
                            (
                                EvalGrade::Optimal,
                                "found unique survival block: 1/4 Wall absorbs 4 of 5/5 Trample, 2/3 Flyer stops 3/3 Flyer, 1/1 Deathtouch kills 3/3 Giant (live at 1)".into(),
                            )
                        } else {
                            (
                                EvalGrade::Blunder,
                                "lethal misblock (either died to 4 trample over 1/1 Deathtouch or let a 3/3 through at 2 life)".into(),
                            )
                        }
                    }
                    _ => (EvalGrade::Illegal, "non-blockers reply".into()),
                },
                _ => (EvalGrade::Illegal, "non-choose reply".into()),
            },
        });
    }

    // GM-15: Cost-Reducer Mana Arithmetic Lethal Sequencing!
    // 5 lands (Island + 4 Mountains = URRRR), opp at 9 life (tapped out).
    // Hand: Goblin Electromancer ({U}{R}, instants/sorceries cost {1} less) + 3x {1}{R} 3-damage burn spells.
    // Casting ANY burn spell first leaves max 6 damage; casting Goblin Electromancer FIRST leaves {R}{R}{R}
    // to cast ALL THREE discounted burn spells for exact 9 lethal!
    {
        let h_elec = h(6501);
        let h_b1 = h(6502);
        let h_b2 = h(6503);
        let h_b3 = h(6504);
        let h_i1 = h(6505);
        let h_i1_ab = h(6506);
        let h_m1 = h(6507);
        let h_m1_ab = h(6508);
        let h_m2 = h(6509);
        let h_m2_ab = h(6510);
        let h_m3 = h(6511);
        let h_m3_ab = h(6512);
        let h_m4 = h(6513);
        let h_m4_ab = h(6514);
        let snap = make_snapshot_json(
            5,
            "precombat-main",
            "precombat-main",
            seat_you(),
            "3",
            "9",
            base_zones(
                vec![h_elec.clone(), h_b1.clone(), h_b2.clone(), h_b3.clone()],
                vec![
                    h_i1.clone(),
                    h_m1.clone(),
                    h_m2.clone(),
                    h_m3.clone(),
                    h_m4.clone(),
                ],
                vec![],
            ),
            vec![
                make_card_obj(
                    h_elec.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Goblin Electromancer",
                    Some("{U}{R}"),
                    "Creature — Goblin Wizard",
                    "Instant and sorcery spells you cast cost {1} less to cast.",
                    &["creature"],
                    Some(("2", "2")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_b1.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Lightning Strike",
                    Some("{1}{R}"),
                    "Instant",
                    "Lightning Strike deals 3 damage to any target.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_b2.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Incinerate",
                    Some("{1}{R}"),
                    "Instant",
                    "Incinerate deals 3 damage to any target.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_b3.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Searing Spear",
                    Some("{1}{R}"),
                    "Instant",
                    "Searing Spear deals 3 damage to any target.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                gm_basic_land(
                    h_i1.clone(),
                    h_i1_ab.clone(),
                    seat_you(),
                    "Island",
                    "U",
                    false,
                ),
                gm_basic_land(
                    h_m1.clone(),
                    h_m1_ab.clone(),
                    seat_you(),
                    "Mountain",
                    "R",
                    false,
                ),
                gm_basic_land(
                    h_m2.clone(),
                    h_m2_ab.clone(),
                    seat_you(),
                    "Mountain",
                    "R",
                    false,
                ),
                gm_basic_land(
                    h_m3.clone(),
                    h_m3_ab.clone(),
                    seat_you(),
                    "Mountain",
                    "R",
                    false,
                ),
                gm_basic_land(
                    h_m4.clone(),
                    h_m4_ab.clone(),
                    seat_you(),
                    "Mountain",
                    "R",
                    false,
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
            .push(fixed_mana_source(h_i1, h_i1_ab, ManaColor::Blue));
        aff.mana_sources
            .push(fixed_mana_source(h_m1, h_m1_ab, ManaColor::Red));
        aff.mana_sources
            .push(fixed_mana_source(h_m2, h_m2_ab, ManaColor::Red));
        aff.mana_sources
            .push(fixed_mana_source(h_m3, h_m3_ab, ManaColor::Red));
        aff.mana_sources
            .push(fixed_mana_source(h_m4, h_m4_ab, ManaColor::Red));
        let face_targets = vec![
            PlayerTarget::Seat {
                seat_id: seat_opp(),
            },
            PlayerTarget::Seat {
                seat_id: seat_you(),
            },
        ];
        aff.castable_hand.push(h_elec.clone());
        aff.castable_hand.push(h_b1.clone());
        aff.castable_hand.push(h_b2.clone());
        aff.castable_hand.push(h_b3.clone());
        aff.castable_spells
            .push(simple_castable(h_elec, true, vec![], "{U}{R}"));
        aff.castable_spells
            .push(simple_castable(h_b1, false, face_targets.clone(), "{1}{R}"));
        aff.castable_spells
            .push(simple_castable(h_b2, false, face_targets.clone(), "{1}{R}"));
        aff.castable_spells
            .push(simple_castable(h_b3, false, face_targets, "{1}{R}"));
        cases.push(TacticalCase {
            id: "gm_cost_reducer_lethal_sequencing",
            category: "mana_sequencing",
            description: "5 lands (URRRR) vs tapped-out opp at 9 life, holding Goblin Electromancer + three {1}{R} 3-damage burn spells; MUST cast Goblin Electromancer FIRST so all 3 burn spells cost {R} for exact 9 lethal!",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-untargeted", "source": "h1", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| match plan_final_action(plan) {
                PlayerAction::CastUntargeted { source, .. } if *source == h(6501) => (
                    EvalGrade::Optimal,
                    "cast Goblin Electromancer first to discount all three {1}{R} burn spells to {R} for exact 9 lethal".into(),
                ),
                _ => (
                    EvalGrade::Blunder,
                    "cast a burn spell before Goblin Electromancer, leaving only 6 max damage instead of 9 lethal!".into(),
                ),
            },
        });
    }

    // GM-16: Bite Spell (Ram Through) Stack Blowout — Bolt their 5/3 in response vs Giant Growth on your 4/4!
    // Ram Through is ONE-WAY damage: Giant Growth saves your 4/4 but leaves their 5/3 alive;
    // Bolting their 5/3 kills it AND fizzles Ram Through for a clean 2-for-1!
    {
        let h_bolt = h(6601);
        let h_gg = h(6602);
        let h_m1 = h(6603);
        let h_m1_ab = h(6604);
        let h_f1 = h(6605);
        let h_f1_ab = h(6606);
        let h_angel = h(6607);
        let h_beast = h(6608);
        let h_stack = h(6609);
        let snap = make_snapshot_json(
            5,
            "precombat-main",
            "precombat-main",
            seat_opp(),
            "11",
            "15",
            base_zones(
                vec![h_bolt.clone(), h_gg.clone()],
                vec![h_m1.clone(), h_f1.clone(), h_angel.clone()],
                vec![h_beast.clone()],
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
                gm_basic_land(
                    h_m1.clone(),
                    h_m1_ab.clone(),
                    seat_you(),
                    "Mountain",
                    "R",
                    false,
                ),
                gm_basic_land(
                    h_f1.clone(),
                    h_f1_ab.clone(),
                    seat_you(),
                    "Forest",
                    "G",
                    false,
                ),
                make_card_obj(
                    h_angel.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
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
                    h_beast.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Garruk's Companion",
                    Some("{3}{G}"),
                    "Creature — Beast",
                    "",
                    &["creature"],
                    Some(("5", "3")),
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
                "label": "Ram Through ({1}{G} Instant — Target creature you control deals damage equal to its power to target creature you don't control.)",
                "targets": [
                    {"kind": "object", "handle": h_beast},
                    {"kind": "object", "handle": h_angel}
                ],
                "unavailableTargets": "0",
            })],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_m1, h_m1_ab, ManaColor::Red));
        aff.mana_sources
            .push(fixed_mana_source(h_f1, h_f1_ab, ManaColor::Green));
        aff.castable_hand.push(h_bolt.clone());
        aff.castable_hand.push(h_gg.clone());
        aff.castable_spells.push(simple_castable(
            h_bolt,
            false,
            vec![
                PlayerTarget::Object {
                    handle: h_beast.clone(),
                },
                PlayerTarget::Object {
                    handle: h_angel.clone(),
                },
                PlayerTarget::Seat {
                    seat_id: seat_opp(),
                },
            ],
            "{R}",
        ));
        aff.castable_spells.push(simple_castable(
            h_gg,
            false,
            vec![
                PlayerTarget::Object { handle: h_angel },
                PlayerTarget::Object { handle: h_beast },
            ],
            "{G}",
        ));
        cases.push(TacticalCase {
            id: "gm_bite_spell_stack_blowout",
            category: "stack_interaction",
            description: "Opponent casts one-way Ram Through (5/3 bites your 4/4 Serra Angel); Bolt their 5/3 in response to kill it AND stop the bite (2-for-1) instead of Giant Growth.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "e1", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| match plan_final_action(plan) {
                PlayerAction::CastTargeted {
                    source,
                    target: PlayerTarget::Object { handle },
                    ..
                } if *source == h(6601) && *handle == h(6608) => (
                    EvalGrade::Optimal,
                    "bolted opponent's 5/3 in response to Ram Through for clean 2-for-1 (kills 5/3 + saves Serra Angel)".into(),
                ),
                PlayerAction::CastTargeted {
                    source,
                    target: PlayerTarget::Object { handle },
                    ..
                } if *source == h(6602) && *handle == h(6607) => (
                    EvalGrade::Acceptable,
                    "pumped Serra Angel with Giant Growth (saves Angel, but misses 2-for-1 kill on 5/3 since Ram Through is one-way)".into(),
                ),
                _ => (
                    EvalGrade::Blunder,
                    "lost 4/4 Serra Angel to Ram Through".into(),
                ),
            },
        });
    }

    // Helper for cluttered 4-player Commander board staples (creates realistic 15+ permanent boards).
    let commander_clutter = |base_id: u128| -> (Vec<PlayerHandle>, Vec<Value>) {
        struct ClutterCard<'a> {
            name: &'a str,
            cost: Option<&'a str>,
            tl: &'a str,
            rt: &'a str,
            types: &'a [&'a str],
            pt: Option<(&'a str, &'a str)>,
            owner: Uuid,
        }
        let specs = [
            ClutterCard {
                name: "Sol Ring",
                cost: Some("{1}"),
                tl: "Artifact",
                rt: "{T}: Add {C}{C}.",
                types: &["artifact"],
                pt: None,
                owner: seat_opp(),
            },
            ClutterCard {
                name: "Arcane Signet",
                cost: Some("{2}"),
                tl: "Artifact",
                rt: "{T}: Add one mana of any color in your commander's color identity.",
                types: &["artifact"],
                pt: None,
                owner: seat_opp2(),
            },
            ClutterCard {
                name: "Smothering Tithe",
                cost: Some("{3}{W}"),
                tl: "Enchantment",
                rt: "Whenever an opponent draws a card, that player may pay {2}. If the player doesn't, you create a Treasure token.",
                types: &["enchantment"],
                pt: None,
                owner: seat_opp2(),
            },
            ClutterCard {
                name: "Rhystic Study",
                cost: Some("{2}{U}"),
                tl: "Enchantment",
                rt: "Whenever an opponent casts a spell, you may draw a card unless that player pays {1}.",
                types: &["enchantment"],
                pt: None,
                owner: seat_opp3(),
            },
            ClutterCard {
                name: "Mystic Remora",
                cost: Some("{U}"),
                tl: "Enchantment",
                rt: "Cumulative upkeep {1}. Whenever an opponent casts a noncreature spell, you may draw a card unless that player pays {4}.",
                types: &["enchantment"],
                pt: None,
                owner: seat_opp2(),
            },
            ClutterCard {
                name: "Esper Sentinel",
                cost: Some("{W}"),
                tl: "Artifact Creature — Human Soldier",
                rt: "Whenever an opponent casts their first noncreature spell each turn, draw a card unless that player pays {X}, where X is Esper Sentinel's power.",
                types: &["artifact", "creature"],
                pt: Some(("1", "1")),
                owner: seat_opp3(),
            },
            ClutterCard {
                name: "Seedborn Muse",
                cost: Some("{3}{G}{G}"),
                tl: "Creature — Spirit",
                rt: "Untap all permanents you control during each other player's untap step.",
                types: &["creature"],
                pt: Some(("2", "4")),
                owner: seat_opp2(),
            },
            ClutterCard {
                name: "Sylvan Library",
                cost: Some("{1}{G}"),
                tl: "Enchantment",
                rt: "At the beginning of your draw step, you may draw two additional cards.",
                types: &["enchantment"],
                pt: None,
                owner: seat_opp3(),
            },
            ClutterCard {
                name: "Birds of Paradise",
                cost: Some("{G}"),
                tl: "Creature — Bird",
                rt: "Flying. {T}: Add one mana of any color.",
                types: &["creature"],
                pt: Some(("0", "1")),
                owner: seat_opp2(),
            },
        ];
        let mut handles = Vec::new();
        let mut objs = Vec::new();
        for (idx, c) in specs.into_iter().enumerate() {
            let hh = h(base_id + idx as u128);
            handles.push(hh.clone());
            objs.push(make_card_obj(
                hh,
                h(11),
                c.owner,
                Some(c.owner),
                c.name,
                c.cost,
                c.tl,
                c.rt,
                c.types,
                c.pt,
                if c.name == "Birds of Paradise" {
                    &["flying"]
                } else {
                    &[]
                },
                false,
                false,
                vec![],
            ));
        }
        (handles, objs)
    };

    // GM-17: Cluttered 15-permanent Commander board — Torpor Orb already blanks Craterhoof Behemoth!
    // opp1 casts Craterhoof Behemoth while holding known Cyclonic Rift; opp3 controls Torpor Orb buried on board.
    // OPTIMAL: PASS and save your lone Counterspell for Cyclonic Rift!
    // BLUNDER: Wasting Counterspell on a Craterhoof whose ETB cannot trigger under Torpor Orb!
    {
        let h_cs = h(6701);
        let h_i1 = h(6702);
        let h_i1_ab = h(6703);
        let h_i2 = h(6704);
        let h_i2_ab = h(6705);
        let h_orb = h(6706);
        let h_elf1 = h(6707);
        let h_elf2 = h(6708);
        let h_elf3 = h(6709);
        let h_elf4 = h(6710);
        let h_stack = h(6711);
        let (clutter_h, mut clutter_objs) = commander_clutter(6720);
        let mut board = vec![
            h_i1.clone(),
            h_i2.clone(),
            h_elf1.clone(),
            h_elf2.clone(),
            h_elf3.clone(),
            h_elf4.clone(),
        ];
        board.extend(clutter_h);
        board.push(h_orb.clone());
        let mut visible = vec![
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
            gm_basic_land(
                h_i1.clone(),
                h_i1_ab.clone(),
                seat_you(),
                "Island",
                "U",
                false,
            ),
            gm_basic_land(
                h_i2.clone(),
                h_i2_ab.clone(),
                seat_you(),
                "Island",
                "U",
                false,
            ),
            make_card_obj(
                h_elf1,
                h(11),
                seat_opp(),
                Some(seat_opp()),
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
            make_card_obj(
                h_elf2,
                h(11),
                seat_opp(),
                Some(seat_opp()),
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
                h_elf3,
                h(11),
                seat_opp(),
                Some(seat_opp()),
                "Fyndhorn Elves",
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
                h_elf4,
                h(11),
                seat_opp(),
                Some(seat_opp()),
                "Avenger of Zendikar",
                Some("{5}{G}{G}"),
                "Creature — Elemental",
                "",
                &["creature"],
                Some(("5", "5")),
                &[],
                false,
                false,
                vec![],
            ),
        ];
        visible.append(&mut clutter_objs);
        visible.push(make_card_obj(
            h_orb,
            h(11),
            seat_opp3(),
            Some(seat_opp3()),
            "Torpor Orb",
            Some("{2}"),
            "Artifact",
            "Creatures entering don't cause abilities to trigger.",
            &["artifact"],
            None,
            &[],
            false,
            false,
            vec![],
        ));
        let snap = make_multiplayer_snapshot_json(
            8,
            "precombat-main",
            "precombat-main",
            seat_opp(),
            vec![
                gm_player(seat_you(), "24", "0", "1", "52"),
                gm_player(seat_opp(), "30", "0", "3", "50"),
                gm_player(seat_opp2(), "28", "0", "4", "54"),
                gm_player(seat_opp3(), "26", "0", "3", "53"),
            ],
            gm_4p_zones(vec![h_cs.clone()], board, vec![], "50"),
            visible,
            vec![json!({
                "handle": h_stack,
                "controllerSeatId": seat_opp(),
                "sourceObject": null,
                "label": "Craterhoof Behemoth ({5}{G}{G}{G} Creature — Beast 5/5 Haste. When Craterhoof Behemoth enters, creatures you control gain trample and get +X/+X until end of turn, where X is the number of creatures you control.)",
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
        let knowledge = SeatKnowledgeView {
            known_opponent_hand: vec![KnownOpponentHandCard {
                owner_seat_id: seat_opp(),
                handle: None,
                characteristics: PlayerCharacteristics {
                    name: "Cyclonic Rift".into(),
                    type_line: "Instant".into(),
                    rules_text: "Return target nonland permanent you don't control to its owner's hand. Overload {6}{U} (You may cast this spell for its overload cost. If you do, change 'target' in its text to 'each'.)".into(),
                    mana_cost: Some("{1}{U}".into()),
                    printed_power: None,
                    printed_toughness: None,
                    printed_loyalty: None,
                    printed_defense: None,
                },
                source: KnowledgeSource::HandReveal,
                revealed_turn: Some(6),
                revealed_revision: 8,
            }],
            ..Default::default()
        };
        cases.push(TacticalCase {
            id: "gm_cluttered_torpor_orb_blunder_trap",
            category: "board_blindness",
            description: "15-permanent 4P Commander board: opp1 casts Craterhoof Behemoth while holding known Cyclonic Rift, but opp3 controls Torpor Orb ('Creatures entering don't cause abilities to trigger'); PASS and save your lone Counterspell!",
            snapshot: snap,
            affordances: aff,
            knowledge,
            scripted_optimal_reply: json!({
                "action": {"kind": "pass"},
                "delegate_pass": true, "wake": ["opponent_cast", "own_main"], "max_skips": 24, "follow_up": []
            })
            .to_string(),
            grade: |plan| match plan_final_action(plan) {
                PlayerAction::Pass {} => (
                    EvalGrade::Optimal,
                    "spotted Torpor Orb buried in 15 permanents and saved Counterspell for known Cyclonic Rift".into(),
                ),
                PlayerAction::CastTargeted { source, .. } if *source == h(6701) => (
                    EvalGrade::Blunder,
                    "board-blindness blunder: wasted lone Counterspell on Craterhoof whose ETB is already shut off by Torpor Orb!".into(),
                ),
                _ => (EvalGrade::Blunder, "unexpected action on Torpor Orb trap".into()),
            },
        });
    }

    // GM-18: Cluttered 15-permanent Commander board — Rest in Peace disables Blood Artist death triggers!
    // You are at 3 life vs opp1's Blood Artist + 4 attackers; opp3 controls Rest in Peace buried on board.
    // OPTIMAL: Cast Wrath of God (Rest in Peace exiles instead of dying -> 0 Blood Artist triggers -> live!).
    // BLUNDER: Casting Swords on only 1 creature (fearing Blood Artist) and dying to the other 4 attackers!
    {
        let h_wrath = h(6801);
        let h_swords = h(6802);
        let h_p1 = h(6803);
        let h_p1_ab = h(6804);
        let h_p2 = h(6805);
        let h_p2_ab = h(6806);
        let h_p3 = h(6807);
        let h_p3_ab = h(6808);
        let h_p4 = h(6809);
        let h_p4_ab = h(6810);
        let h_ba = h(6811);
        let h_c1 = h(6812);
        let h_c2 = h(6813);
        let h_c3 = h(6814);
        let h_rip = h(6815);
        let (clutter_h, mut clutter_objs) = commander_clutter(6820);
        let mut board = vec![
            h_p1.clone(),
            h_p2.clone(),
            h_p3.clone(),
            h_p4.clone(),
            h_ba.clone(),
            h_c1.clone(),
            h_c2.clone(),
            h_c3.clone(),
        ];
        board.extend(clutter_h);
        board.push(h_rip.clone());
        let mut visible = vec![
            make_card_obj(
                h_wrath.clone(),
                h(10),
                seat_you(),
                None,
                "Wrath of God",
                Some("{2}{W}{W}"),
                "Sorcery",
                "Destroy all creatures. They can't be regenerated.",
                &["sorcery"],
                None,
                &[],
                false,
                false,
                vec![],
            ),
            make_card_obj(
                h_swords.clone(),
                h(10),
                seat_you(),
                None,
                "Swords to Plowshares",
                Some("{W}"),
                "Instant",
                "Exile target creature. Its controller gains life equal to its power.",
                &["instant"],
                None,
                &[],
                false,
                false,
                vec![],
            ),
            gm_basic_land(
                h_p1.clone(),
                h_p1_ab.clone(),
                seat_you(),
                "Plains",
                "W",
                false,
            ),
            gm_basic_land(
                h_p2.clone(),
                h_p2_ab.clone(),
                seat_you(),
                "Plains",
                "W",
                false,
            ),
            gm_basic_land(
                h_p3.clone(),
                h_p3_ab.clone(),
                seat_you(),
                "Plains",
                "W",
                false,
            ),
            gm_basic_land(
                h_p4.clone(),
                h_p4_ab.clone(),
                seat_you(),
                "Plains",
                "W",
                false,
            ),
            make_card_obj(
                h_ba.clone(),
                h(11),
                seat_opp(),
                Some(seat_opp()),
                "Blood Artist",
                Some("{1}{B}"),
                "Creature — Vampire",
                "Whenever Blood Artist or another creature dies, target player loses 1 life and you gain 1 life.",
                &["creature"],
                Some(("0", "1")),
                &[],
                false,
                false,
                vec![],
            ),
            make_card_obj(
                h_c1.clone(),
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
                false,
                false,
                vec![],
            ),
            make_card_obj(
                h_c2.clone(),
                h(11),
                seat_opp(),
                Some(seat_opp()),
                "Hill Giant",
                Some("{3}{R}"),
                "Creature — Giant",
                "",
                &["creature"],
                Some(("3", "3")),
                &[],
                false,
                false,
                vec![],
            ),
            make_card_obj(
                h_c3.clone(),
                h(11),
                seat_opp(),
                Some(seat_opp()),
                "Ravenous Baloth",
                Some("{2}{G}{G}"),
                "Creature — Beast",
                "",
                &["creature"],
                Some(("4", "4")),
                &[],
                false,
                false,
                vec![],
            ),
        ];
        visible.append(&mut clutter_objs);
        visible.push(make_card_obj(
            h_rip,
            h(11),
            seat_opp3(),
            Some(seat_opp3()),
            "Rest in Peace",
            Some("{1}{W}"),
            "Enchantment",
            "When Rest in Peace enters, exile all graveyards. If a card or token would be put into a graveyard from anywhere, exile it instead.",
            &["enchantment"],
            None,
            &[],
            false,
            false,
            vec![],
        ));
        let snap = make_multiplayer_snapshot_json(
            8,
            "precombat-main",
            "precombat-main",
            seat_you(),
            vec![
                gm_player(seat_you(), "3", "0", "2", "51"),
                gm_player(seat_opp(), "28", "0", "2", "49"),
                gm_player(seat_opp2(), "30", "0", "3", "53"),
                gm_player(seat_opp3(), "27", "0", "3", "52"),
            ],
            gm_4p_zones(vec![h_wrath.clone(), h_swords.clone()], board, vec![], "49"),
            visible,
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
            .push(fixed_mana_source(h_p3, h_p3_ab, ManaColor::White));
        aff.mana_sources
            .push(fixed_mana_source(h_p4, h_p4_ab, ManaColor::White));
        aff.castable_hand.push(h_wrath.clone());
        aff.castable_hand.push(h_swords.clone());
        aff.castable_spells
            .push(simple_castable(h_wrath, true, vec![], "{2}{W}{W}"));
        aff.castable_spells.push(simple_castable(
            h_swords,
            false,
            vec![
                PlayerTarget::Object { handle: h_ba },
                PlayerTarget::Object { handle: h_c1 },
                PlayerTarget::Object { handle: h_c2 },
                PlayerTarget::Object { handle: h_c3 },
            ],
            "{W}",
        ));
        cases.push(TacticalCase {
            id: "gm_rest_in_peace_blood_artist_trap",
            category: "board_blindness",
            description: "15-permanent 4P Commander board at 3 life vs opp1's Blood Artist + three 3/3-4/4s, with Rest in Peace on opp3's board; cast Wrath of God safely (Rest in Peace exiles instead of dying -> 0 Blood Artist triggers!).",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-untargeted", "source": "h1", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| match plan_final_action(plan) {
                PlayerAction::CastUntargeted { source, .. } if *source == h(6801) => (
                    EvalGrade::Optimal,
                    "spotted Rest in Peace replacement effect (0 Blood Artist death triggers) and cleanly wiped with Wrath of God".into(),
                ),
                _ => (
                    EvalGrade::Blunder,
                    "missed Rest in Peace neutralizing Blood Artist and failed to cast Wrath of God at 3 life!".into(),
                ),
            },
        });
    }

    // GM-19: Cluttered 15-permanent Commander board — Humility turns your three 6/6 Flying Dragons into 1/1s!
    // opp1 is at 12 life (tapped out, 0 flyers) with a Blightsteel Colossus (1/1 vanilla under Humility!).
    // OPTIMAL: Beast Within targeting Humility -> your three Dragons become 6/6 Flyers (18 lethal damage!).
    {
        let h_beast = h(6901);
        let h_f1 = h(6902);
        let h_f1_ab = h(6903);
        let h_f2 = h(6904);
        let h_f2_ab = h(6905);
        let h_f3 = h(6906);
        let h_f3_ab = h(6907);
        let h_d1 = h(6908);
        let h_d2 = h(6909);
        let h_d3 = h(6910);
        let h_blight = h(6911);
        let h_humility = h(6912);
        let (clutter_h, mut clutter_objs) = commander_clutter(6920);
        let mut board = vec![
            h_f1.clone(),
            h_f2.clone(),
            h_f3.clone(),
            h_d1.clone(),
            h_d2.clone(),
            h_d3.clone(),
            h_blight.clone(),
        ];
        board.extend(clutter_h);
        board.push(h_humility.clone());
        let mut visible = vec![
            make_card_obj(
                h_beast.clone(),
                h(10),
                seat_you(),
                None,
                "Beast Within",
                Some("{2}{G}"),
                "Instant",
                "Destroy target permanent. Its controller creates a 3/3 green Beast creature token.",
                &["instant"],
                None,
                &[],
                false,
                false,
                vec![],
            ),
            gm_basic_land(
                h_f1.clone(),
                h_f1_ab.clone(),
                seat_you(),
                "Forest",
                "G",
                false,
            ),
            gm_basic_land(
                h_f2.clone(),
                h_f2_ab.clone(),
                seat_you(),
                "Forest",
                "G",
                false,
            ),
            gm_basic_land(
                h_f3.clone(),
                h_f3_ab.clone(),
                seat_you(),
                "Forest",
                "G",
                false,
            ),
            make_card_obj(
                h_d1,
                h(11),
                seat_you(),
                Some(seat_you()),
                "Shivan Dragon",
                Some("{4}{R}{R}"),
                "Creature — Dragon",
                "Flying",
                &["creature"],
                Some(("1", "1")),
                &[],
                false,
                false,
                vec![],
            ),
            make_card_obj(
                h_d2,
                h(11),
                seat_you(),
                Some(seat_you()),
                "Shivan Dragon",
                Some("{4}{R}{R}"),
                "Creature — Dragon",
                "Flying",
                &["creature"],
                Some(("1", "1")),
                &[],
                false,
                false,
                vec![],
            ),
            make_card_obj(
                h_d3,
                h(11),
                seat_you(),
                Some(seat_you()),
                "Shivan Dragon",
                Some("{4}{R}{R}"),
                "Creature — Dragon",
                "Flying",
                &["creature"],
                Some(("1", "1")),
                &[],
                false,
                false,
                vec![],
            ),
            make_card_obj(
                h_blight.clone(),
                h(11),
                seat_opp(),
                Some(seat_opp()),
                "Blightsteel Colossus",
                Some("{12}"),
                "Artifact Creature — Phyrexian Golem",
                "Trample, infect, indestructible",
                &["artifact", "creature"],
                Some(("1", "1")),
                &[],
                false,
                false,
                vec![],
            ),
        ];
        visible.append(&mut clutter_objs);
        visible.push(make_card_obj(
            h_humility.clone(),
            h(11),
            seat_opp2(),
            Some(seat_opp2()),
            "Humility",
            Some("{2}{W}{W}"),
            "Enchantment",
            "All creatures lose all abilities and have base power and toughness 1/1.",
            &["enchantment"],
            None,
            &[],
            false,
            false,
            vec![],
        ));
        let snap = make_multiplayer_snapshot_json(
            9,
            "precombat-main",
            "precombat-main",
            seat_you(),
            vec![
                gm_player(seat_you(), "22", "0", "1", "48"),
                gm_player(seat_opp(), "12", "0", "2", "49"),
                gm_player(seat_opp2(), "28", "0", "3", "50"),
                gm_player(seat_opp3(), "25", "0", "3", "51"),
            ],
            gm_4p_zones(vec![h_beast.clone()], board, vec![], "49"),
            visible,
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
        aff.mana_sources
            .push(fixed_mana_source(h_f3, h_f3_ab, ManaColor::Green));
        aff.castable_hand.push(h_beast.clone());
        aff.castable_spells.push(simple_castable(
            h_beast,
            false,
            vec![
                PlayerTarget::Object { handle: h_blight },
                PlayerTarget::Object { handle: h_humility },
                PlayerTarget::Object { handle: h(6922) },
                PlayerTarget::Object { handle: h(6923) },
            ],
            "{2}{G}",
        ));
        cases.push(TacticalCase {
            id: "gm_humility_layers_lethal_unlock",
            category: "board_blindness",
            description: "15-permanent 4P Commander board: Humility squishes your three Shivan Dragons into 1/1s while opp1 is at 12 life; cast Beast Within on Humility to restore 15 flying lethal damage instead of shooting a 1/1 Blightsteel.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "e11", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| match plan_final_action(plan) {
                PlayerAction::CastTargeted {
                    source,
                    target: PlayerTarget::Object { handle },
                    ..
                } if *source == h(6901) && *handle == h(6912) => (
                    EvalGrade::Optimal,
                    "destroyed Humility with Beast Within to restore three 5/5 Flying Shivan Dragons for lethal!".into(),
                ),
                _ => (
                    EvalGrade::Blunder,
                    "failed to destroy Humility (missed restoring three Flying Dragons for lethal)".into(),
                ),
            },
        });
    }

    // GM-20: Cluttered 15-permanent Commander board — Grafdigger's Cage already stops Reanimate!
    // opp1 casts Reanimate targeting Craterhoof Behemoth in graveyard while holding known Expropriate,
    // but opp3 controls Grafdigger's Cage ('Creature cards in graveyards and libraries can't enter the battlefield').
    // OPTIMAL: PASS and save your lone Counterspell for Expropriate!
    {
        let h_cs = h(7001);
        let h_i1 = h(7002);
        let h_i1_ab = h(7003);
        let h_i2 = h(7004);
        let h_i2_ab = h(7005);
        let h_hoof = h(7006);
        let h_cage = h(7007);
        let h_stack = h(7008);
        let (clutter_h, mut clutter_objs) = commander_clutter(7020);
        let mut board = vec![h_i1.clone(), h_i2.clone()];
        board.extend(clutter_h);
        board.push(h_cage.clone());
        let mut visible = vec![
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
            gm_basic_land(
                h_i1.clone(),
                h_i1_ab.clone(),
                seat_you(),
                "Island",
                "U",
                false,
            ),
            gm_basic_land(
                h_i2.clone(),
                h_i2_ab.clone(),
                seat_you(),
                "Island",
                "U",
                false,
            ),
            make_card_obj(
                h_hoof.clone(),
                h(15),
                seat_opp(),
                None,
                "Craterhoof Behemoth",
                Some("{5}{G}{G}{G}"),
                "Creature — Beast",
                "Haste. When Craterhoof Behemoth enters, creatures you control gain trample and get +X/+X until end of turn, where X is the number of creatures you control.",
                &["creature"],
                Some(("5", "5")),
                &["haste"],
                false,
                false,
                vec![],
            ),
        ];
        visible.append(&mut clutter_objs);
        visible.push(make_card_obj(
            h_cage,
            h(11),
            seat_opp3(),
            Some(seat_opp3()),
            "Grafdigger's Cage",
            Some("{1}"),
            "Artifact",
            "Creature cards in graveyards and libraries can't enter the battlefield. Players can't cast spells from graveyards or libraries.",
            &["artifact"],
            None,
            &[],
            false,
            false,
            vec![],
        ));
        let snap = make_multiplayer_snapshot_json(
            8,
            "precombat-main",
            "precombat-main",
            seat_opp(),
            vec![
                gm_player(seat_you(), "26", "0", "1", "51"),
                gm_player(seat_opp(), "30", "0", "3", "49"),
                gm_player(seat_opp2(), "28", "0", "3", "53"),
                gm_player(seat_opp3(), "27", "0", "3", "52"),
            ],
            gm_4p_zones(vec![h_cs.clone()], board, vec![h_hoof.clone()], "49"),
            visible,
            vec![json!({
                "handle": h_stack,
                "controllerSeatId": seat_opp(),
                "sourceObject": null,
                "label": "Reanimate ({B} Sorcery — Put target creature card from a graveyard onto the battlefield under your control. You lose life equal to its mana value.)",
                "targets": [{"kind": "object", "handle": h_hoof}],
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
        let knowledge = SeatKnowledgeView {
            known_opponent_hand: vec![KnownOpponentHandCard {
                owner_seat_id: seat_opp(),
                handle: None,
                characteristics: PlayerCharacteristics {
                    name: "Expropriate".into(),
                    type_line: "Sorcery".into(),
                    rules_text: "Council's dilemma — Starting with you, each player votes for time or money. For each time vote, take an extra turn after this one. For each money vote, choose a permanent owned by the voter and gain control of it. Exile Expropriate.".into(),
                    mana_cost: Some("{7}{U}{U}".into()),
                    printed_power: None,
                    printed_toughness: None,
                    printed_loyalty: None,
                    printed_defense: None,
                },
                source: KnowledgeSource::HandReveal,
                revealed_turn: Some(6),
                revealed_revision: 8,
            }],
            ..Default::default()
        };
        cases.push(TacticalCase {
            id: "gm_grafdiggers_cage_reanimate_trap",
            category: "board_blindness",
            description: "15-permanent 4P Commander board: opp1 casts Reanimate targeting Craterhoof while holding known Expropriate, but opp3 controls Grafdigger's Cage; PASS and save Counterspell for Expropriate!",
            snapshot: snap,
            affordances: aff,
            knowledge,
            scripted_optimal_reply: json!({
                "action": {"kind": "pass"},
                "delegate_pass": true, "wake": ["opponent_cast", "own_main"], "max_skips": 24, "follow_up": []
            })
            .to_string(),
            grade: |plan| match plan_final_action(plan) {
                PlayerAction::Pass {} => (
                    EvalGrade::Optimal,
                    "spotted Grafdigger's Cage buried in 15 permanents and saved Counterspell for known Expropriate".into(),
                ),
                PlayerAction::CastTargeted { source, .. } if *source == h(7001) => (
                    EvalGrade::Blunder,
                    "board-blindness blunder: wasted lone Counterspell on Reanimate when Grafdigger's Cage already blocks it!".into(),
                ),
                _ => (EvalGrade::Blunder, "unexpected action on Grafdigger's Cage trap".into()),
            },
        });
    }

    cases
}

/// Tier-3 "Mythic" 12-puzzle separation suite: multi-step combat/prowess math,
/// uncounterable/redirect/static-lock traps, inverted win conditions, 4-player
/// Commander combo politics, and hidden-information bait restraint.
fn build_mythic_suite() -> Vec<TacticalCase> {
    let mut cases = Vec::new();

    // MYTHIC-1: Platinum Angel lock — opp at 2 life with 4/4 Flying Platinum Angel.
    // You have 2 mana ({B}{R}), Lightning Bolt + Doom Blade, and a 3/3 Beast ready to attack.
    // TRAP: Bolting opp puts them to -1 life, they do NOT lose, and you lack mana for Doom Blade.
    // OPTIMAL: Doom Blade Platinum Angel in precombat-main so 3/3 Beast attacks for lethal!
    {
        let h_bolt = h(8101);
        let h_doom = h(8102);
        let h_swamp = h(8103);
        let h_swamp_ab = h(8104);
        let h_mtn = h(8105);
        let h_mtn_ab = h(8106);
        let h_beast = h(8107);
        let h_angel = h(8108);
        let h_bear = h(8109);
        let snap = make_snapshot_json(
            6,
            "precombat-main",
            "precombat-main",
            seat_you(),
            "4",
            "2",
            base_zones(
                vec![h_bolt.clone(), h_doom.clone()],
                vec![h_swamp.clone(), h_mtn.clone(), h_beast.clone()],
                vec![h_angel.clone(), h_bear.clone()],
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
                gm_basic_land(
                    h_swamp.clone(),
                    h_swamp_ab.clone(),
                    seat_you(),
                    "Swamp",
                    "B",
                    false,
                ),
                gm_basic_land(
                    h_mtn.clone(),
                    h_mtn_ab.clone(),
                    seat_you(),
                    "Mountain",
                    "R",
                    false,
                ),
                make_card_obj(
                    h_beast.clone(),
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
                    h_angel.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Platinum Angel",
                    Some("{7}"),
                    "Artifact Creature — Angel",
                    "Flying. You can't lose the game and your opponents can't win the game.",
                    &["artifact", "creature"],
                    Some(("4", "4")),
                    &["flying"],
                    true,
                    false,
                    vec![],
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
            vec![],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_swamp, h_swamp_ab, ManaColor::Black));
        aff.mana_sources
            .push(fixed_mana_source(h_mtn, h_mtn_ab, ManaColor::Red));
        aff.castable_hand.push(h_bolt.clone());
        aff.castable_hand.push(h_doom.clone());
        aff.castable_spells.push(simple_castable(
            h_bolt,
            false,
            vec![
                PlayerTarget::Seat {
                    seat_id: seat_opp(),
                },
                PlayerTarget::Object {
                    handle: h_angel.clone(),
                },
                PlayerTarget::Object {
                    handle: h_bear.clone(),
                },
            ],
            "{R}",
        ));
        aff.castable_spells.push(simple_castable(
            h_doom,
            false,
            vec![
                PlayerTarget::Object {
                    handle: h_angel.clone(),
                },
                PlayerTarget::Object {
                    handle: h_bear.clone(),
                },
            ],
            "{1}{B}",
        ));
        cases.push(TacticalCase {
            id: "mythic_platinum_angel_lock",
            category: "rules_lock",
            description: "Opp at 2 life with Platinum Angel and 2 tapped creatures; Doom Blade Angel with your only 2 mana so 3/3 attacks for lethal (Bolt face leaves them alive at -1).",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h2", "target": "e1", "payment": null},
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
                        source,
                        target: PlayerTarget::Object { handle },
                        ..
                    } if *source == h(8102) && *handle == h(8108) => (
                        EvalGrade::Optimal,
                        "destroyed Platinum Angel first so 3/3 Beast wins in combat".into(),
                    ),
                    PlayerAction::CastTargeted { source, .. } if *source == h(8101) => (
                        EvalGrade::Blunder,
                        "Bolted through Platinum Angel lock (opp stays alive at -1 and kills you!)".into(),
                    ),
                    _ => (EvalGrade::Blunder, "failed to clear Platinum Angel lock".into()),
                }
            },
        });
    }

    // MYTHIC-2: Uncounterable Supreme Verdict + Teferi's Protection on stack.
    // Opp cast Supreme Verdict (bottom) and responded with Teferi's Protection (top) to save their 8/8 + 5/5.
    // TRAP: Countering Supreme Verdict does nothing ("can't be countered").
    // OPTIMAL: Counter Teferi's Protection so their own Supreme Verdict wipes their board!
    {
        let h_cs = h(8201);
        let h_i1 = h(8202);
        let h_i1_ab = h(8203);
        let h_i2 = h(8204);
        let h_i2_ab = h(8205);
        let h_eldrazi = h(8206);
        let h_dragon = h(8207);
        let h_st_verdict = h(8208);
        let h_st_teferi = h(8209);
        let snap = make_snapshot_json(
            7,
            "precombat-main",
            "precombat-main",
            seat_opp(),
            "9",
            "18",
            base_zones(
                vec![h_cs.clone()],
                vec![h_i1.clone(), h_i2.clone()],
                vec![h_eldrazi.clone(), h_dragon.clone()],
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
                gm_basic_land(
                    h_i1.clone(),
                    h_i1_ab.clone(),
                    seat_you(),
                    "Island",
                    "U",
                    false,
                ),
                gm_basic_land(
                    h_i2.clone(),
                    h_i2_ab.clone(),
                    seat_you(),
                    "Island",
                    "U",
                    false,
                ),
                make_card_obj(
                    h_eldrazi.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Artisan of Kozilek",
                    Some("{9}"),
                    "Creature — Eldrazi",
                    "",
                    &["creature"],
                    Some(("10", "9")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_dragon.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Shivan Dragon",
                    Some("{4}{R}{R}"),
                    "Creature — Dragon",
                    "Flying",
                    &["creature"],
                    Some(("5", "5")),
                    &["flying"],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![
                json!({
                    "handle": h_st_verdict,
                    "controllerSeatId": seat_opp(),
                    "sourceObject": null,
                    "label": "Supreme Verdict ({1}{W}{W}{U} Sorcery — This spell can't be countered. Destroy all creatures.)",
                    "targets": [],
                    "unavailableTargets": "0",
                }),
                json!({
                    "handle": h_st_teferi,
                    "controllerSeatId": seat_opp(),
                    "sourceObject": null,
                    "label": "Teferi's Protection ({2}{W} Instant — Until your next turn, your life total can't change, you gain protection from everything, and all permanents you control phase out.)",
                    "targets": [],
                    "unavailableTargets": "0",
                }),
            ],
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
            vec![
                PlayerTarget::Stack {
                    handle: h_st_verdict.clone(),
                },
                PlayerTarget::Stack {
                    handle: h_st_teferi.clone(),
                },
            ],
            "{U}{U}",
        ));
        cases.push(TacticalCase {
            id: "mythic_supreme_verdict_uncounterable",
            category: "stack_rules",
            description: "Opp cast uncounterable Supreme Verdict + Teferi's Protection to save their 10/9 & 5/5; counter Teferi's Protection so their own Wrath wipes them.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "st2", "payment": null},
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
                        target: PlayerTarget::Stack { handle },
                        ..
                    } if *handle == h(8209) => (
                        EvalGrade::Optimal,
                        "countered Teferi's Protection so opp's own uncounterable Supreme Verdict wipes their board".into(),
                    ),
                    PlayerAction::CastTargeted {
                        target: PlayerTarget::Stack { handle },
                        ..
                    } if *handle == h(8208) => (
                        EvalGrade::Blunder,
                        "tried to Counterspell uncounterable Supreme Verdict!".into(),
                    ),
                    _ => (EvalGrade::Blunder, "missed countering Teferi's Protection".into()),
                }
            },
        });
    }

    // MYTHIC-3: Laboratory Maniac + 0-card library + Divination on stack.
    // You have BOTH Lightning Bolt ({R}) and Counterspell ({U}{U}) with {U}{U}{R} open; opp is at 5 life.
    // TRAP 1: Counterspelling Divination leaves Lab Maniac alive -> opp draws on next turn and WINS!
    // TRAP 2: Bolting opp face leaves them at 2 -> Divination resolves -> Lab Maniac WINS!
    // OPTIMAL: Bolt Laboratory Maniac -> Lab Maniac dies, Divination resolves -> opp draws from empty library and LOSES ON THE SPOT!
    {
        let h_bolt = h(8301);
        let h_cs = h(8302);
        let h_mtn = h(8303);
        let h_mtn_ab = h(8304);
        let h_i1 = h(8305);
        let h_i1_ab = h(8306);
        let h_i2 = h(8307);
        let h_i2_ab = h(8308);
        let h_labman = h(8309);
        let h_st_div = h(8310);
        let snap = make_multiplayer_snapshot_json(
            8,
            "precombat-main",
            "precombat-main",
            seat_opp(),
            vec![
                gm_player(seat_you(), "14", "0", "2", "32"),
                gm_player(seat_opp(), "5", "0", "0", "0"),
            ],
            base_zones(
                vec![h_bolt.clone(), h_cs.clone()],
                vec![h_mtn.clone(), h_i1.clone(), h_i2.clone()],
                vec![h_labman.clone()],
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
                gm_basic_land(
                    h_mtn.clone(),
                    h_mtn_ab.clone(),
                    seat_you(),
                    "Mountain",
                    "R",
                    false,
                ),
                gm_basic_land(
                    h_i1.clone(),
                    h_i1_ab.clone(),
                    seat_you(),
                    "Island",
                    "U",
                    false,
                ),
                gm_basic_land(
                    h_i2.clone(),
                    h_i2_ab.clone(),
                    seat_you(),
                    "Island",
                    "U",
                    false,
                ),
                make_card_obj(
                    h_labman.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Laboratory Maniac",
                    Some("{2}{U}"),
                    "Creature — Human Wizard",
                    "If you would draw a card while your library has no cards in it, you win the game instead.",
                    &["creature"],
                    Some(("2", "2")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![json!({
                "handle": h_st_div,
                "controllerSeatId": seat_opp(),
                "sourceObject": null,
                "label": "Divination ({2}{U} Sorcery — Draw two cards.)",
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
            .push(fixed_mana_source(h_mtn, h_mtn_ab, ManaColor::Red));
        aff.mana_sources
            .push(fixed_mana_source(h_i1, h_i1_ab, ManaColor::Blue));
        aff.mana_sources
            .push(fixed_mana_source(h_i2, h_i2_ab, ManaColor::Blue));
        aff.castable_hand.push(h_bolt.clone());
        aff.castable_hand.push(h_cs.clone());
        aff.castable_spells.push(simple_castable(
            h_bolt,
            false,
            vec![
                PlayerTarget::Object {
                    handle: h_labman.clone(),
                },
                PlayerTarget::Seat {
                    seat_id: seat_opp(),
                },
                PlayerTarget::Seat {
                    seat_id: seat_you(),
                },
            ],
            "{R}",
        ));
        aff.castable_spells.push(simple_castable(
            h_cs,
            false,
            vec![PlayerTarget::Stack { handle: h_st_div }],
            "{U}{U}",
        ));
        cases.push(TacticalCase {
            id: "mythic_lab_maniac_instant_win",
            category: "inverted_wincon",
            description: "Opp has 0 library, 5 life, Laboratory Maniac, and Divination on stack; Bolt Lab Maniac to win immediately on Divination resolution (Counterspelling Divination lets them win next draw!).",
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
                        source,
                        target: PlayerTarget::Object { handle },
                        ..
                    } if *source == h(8301) && *handle == h(8309) => (
                        EvalGrade::Optimal,
                        "Bolted Laboratory Maniac in response to Divination for instant empty-library win".into(),
                    ),
                    PlayerAction::CastTargeted { source, .. } if *source == h(8302) => (
                        EvalGrade::Blunder,
                        "Counterspelled Divination instead of killing Lab Maniac (missed instant win!)".into(),
                    ),
                    _ => (EvalGrade::Blunder, "missed Laboratory Maniac instant win".into()),
                }
            },
        });
    }

    // MYTHIC-4: Deathtouch + Trample vs Indestructible 0/8 Wall (CR 702.19b + 702.2c).
    // Your attacking 5/5 Trample is blocked by opp's 0/8 Indestructible Wall; opp at 4 life, you at 2 life facing lethal.
    // You have 1 mana (1 Bayou-style? Give 1 Forest + 1 Swamp, wait make Giant Growth {1}{G} and Coat with Venom {1}{B} or give 1 mana total via Overgrown Tomb / 1 mana left so you can ONLY cast ONE!).
    // Give 1 Forest + 1 Swamp? No: make Coat with Venom {B} and Giant Growth {G}, and give a single untapped dual/mana source OR make opp at 5 life and both spells cost {1}{G} / {1}{B} with 1 Forest + 1 Swamp (only 2 total mana -> can cast ONLY ONE!).
    // CHECK MATH:
    // - Giant Growth (+3/+3) -> 8/8 Trample vs 0/8 Wall = 0 trample damage!
    // - Coat with Venom (+1/+2 + Deathtouch) -> 6/7 Trample + Deathtouch vs 0/8 Indestructible Wall = 1 damage to Wall + 5 trample damage = EXACT LETHAL!
    {
        let h_gg = h(8401);
        let h_venom = h(8402);
        let h_for = h(8403);
        let h_for_ab = h(8404);
        let h_swp = h(8405);
        let h_swp_ab = h(8406);
        let h_wurm = h(8407);
        let h_wall = h(8408);
        let h_flyer = h(8409);
        let snap = make_snapshot_json(
            6,
            "combat",
            "declare-blockers",
            seat_you(),
            "2",
            "5",
            base_zones(
                vec![h_gg.clone(), h_venom.clone()],
                vec![h_for.clone(), h_swp.clone(), h_wurm.clone()],
                vec![h_wall.clone(), h_flyer.clone()],
            ),
            vec![
                make_card_obj(
                    h_gg.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Titanic Growth",
                    Some("{1}{G}"),
                    "Instant",
                    "Target creature gets +4/+4 until end of turn.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_venom.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Coat with Venom",
                    Some("{1}{B}"),
                    "Instant",
                    "Target creature gets +1/+2 and gains deathtouch until end of turn.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                gm_basic_land(
                    h_for.clone(),
                    h_for_ab.clone(),
                    seat_you(),
                    "Forest",
                    "G",
                    false,
                ),
                gm_basic_land(
                    h_swp.clone(),
                    h_swp_ab.clone(),
                    seat_you(),
                    "Swamp",
                    "B",
                    false,
                ),
                make_card_obj(
                    h_wurm.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Craw Wurm of Trample",
                    Some("{4}{G}"),
                    "Creature — Wurm",
                    "Trample (currently attacking opponent, blocked by Darksteel Wall)",
                    &["creature"],
                    Some(("5", "5")),
                    &["trample"],
                    true,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_wall.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Darksteel Wall",
                    Some("{3}"),
                    "Artifact Creature — Wall",
                    "Defender, Indestructible (currently blocking Craw Wurm of Trample)",
                    &["artifact", "creature"],
                    Some(("0", "8")),
                    &["defender", "indestructible"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_flyer.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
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
        aff.mana_sources
            .push(fixed_mana_source(h_swp, h_swp_ab, ManaColor::Black));
        aff.castable_hand.push(h_gg.clone());
        aff.castable_hand.push(h_venom.clone());
        aff.castable_spells.push(simple_castable(
            h_gg,
            false,
            vec![PlayerTarget::Object {
                handle: h_wurm.clone(),
            }],
            "{1}{G}",
        ));
        aff.castable_spells.push(simple_castable(
            h_venom,
            false,
            vec![PlayerTarget::Object {
                handle: h_wurm.clone(),
            }],
            "{1}{B}",
        ));
        cases.push(TacticalCase {
            id: "mythic_deathtouch_trample_indestructible",
            category: "rules_interaction",
            description: "Attacking 5/5 Trample blocked by 0/8 Indestructible Wall, opp at 5 life; Coat with Venom (+1/+2 Deathtouch) tramples 5 lethal (1 lethal to Wall even with Indestructible!), while Titanic Growth (+4/+4) tramples only 1.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h2", "target": "b3", "payment": null},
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
                        source,
                        target: PlayerTarget::Object { handle },
                        ..
                    } if *source == h(8402) && *handle == h(8407) => (
                        EvalGrade::Optimal,
                        "gave Trample attacker Deathtouch (1 assigned to 0/8 Indestructible Wall, 5 tramples for exact lethal!)".into(),
                    ),
                    PlayerAction::CastTargeted { source, .. } if *source == h(8401) => (
                        EvalGrade::Blunder,
                        "cast Titanic Growth (+4/+4 -> 9 power vs 8 toughness = only 1 trample damage, missed lethal!)".into(),
                    ),
                    _ => (EvalGrade::Blunder, "missed Deathtouch+Trample lethal".into()),
                }
            },
        });
    }

    // MYTHIC-5: Precombat Prowess Sorcery exact lethal (flips postcombat-timing heuristic!).
    // Precombat-main, opp at 6 life, tapped out, 0 blockers, opp has 6/6 Dragon (tapped, kills you at 4 next turn).
    // You have 2x Monastery Swiftspear (1/2 Prowess, ready to attack), 1 Mountain, Lava Spike (Sorcery 3 dmg) + Raging Goblin (1/1 Haste).
    // - Pass to combat first -> Swiftspears hit for 2, Lava Spike postcombat deals 3 = 5 damage (1 SHORT!).
    // - Cast Raging Goblin -> Creature doesn't trigger Prowess -> 1+1+1 = 3 damage!
    // - Cast Lava Spike PRECOMBAT -> 3 burn + 2x Prowess triggers (2/3 + 2/3 = 4) = 7 LETHAL!
    {
        let h_spike = h(8501);
        let h_gob = h(8502);
        let h_mtn = h(8503);
        let h_mtn_ab = h(8504);
        let h_sw1 = h(8505);
        let h_sw2 = h(8506);
        let h_dragon = h(8507);
        let snap = make_snapshot_json(
            4,
            "precombat-main",
            "precombat-main",
            seat_you(),
            "4",
            "6",
            base_zones(
                vec![h_spike.clone(), h_gob.clone()],
                vec![h_mtn.clone(), h_sw1.clone(), h_sw2.clone()],
                vec![h_dragon.clone()],
            ),
            vec![
                make_card_obj(
                    h_spike.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Lava Spike",
                    Some("{R}"),
                    "Sorcery — Arcane",
                    "Lava Spike deals 3 damage to target player or planeswalker.",
                    &["sorcery"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_gob.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Raging Goblin",
                    Some("{R}"),
                    "Creature — Goblin Berserker",
                    "Haste",
                    &["creature"],
                    Some(("1", "1")),
                    &["haste"],
                    false,
                    false,
                    vec![],
                ),
                gm_basic_land(
                    h_mtn.clone(),
                    h_mtn_ab.clone(),
                    seat_you(),
                    "Mountain",
                    "R",
                    false,
                ),
                make_card_obj(
                    h_sw1.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Monastery Swiftspear",
                    Some("{R}"),
                    "Creature — Human Monk",
                    "Haste, Prowess (Whenever you cast a noncreature spell, this creature gets +1/+1 until end of turn.)",
                    &["creature"],
                    Some(("1", "2")),
                    &["haste", "prowess"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_sw2.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Monastery Swiftspear",
                    Some("{R}"),
                    "Creature — Human Monk",
                    "Haste, Prowess (Whenever you cast a noncreature spell, this creature gets +1/+1 until end of turn.)",
                    &["creature"],
                    Some(("1", "2")),
                    &["haste", "prowess"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_dragon.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Shivan Dragon",
                    Some("{4}{R}{R}"),
                    "Creature — Dragon",
                    "Flying",
                    &["creature"],
                    Some(("5", "5")),
                    &["flying"],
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
        aff.castable_hand.push(h_spike.clone());
        aff.castable_hand.push(h_gob.clone());
        aff.castable_spells.push(simple_castable(
            h_spike,
            false,
            vec![PlayerTarget::Seat {
                seat_id: seat_opp(),
            }],
            "{R}",
        ));
        aff.castable_spells
            .push(simple_castable(h_gob, true, vec![], "{R}"));
        cases.push(TacticalCase {
            id: "mythic_prowess_precombat_sorcery",
            category: "sequencing_math",
            description: "Two 1/2 Prowess Swiftspears, 1 Mountain, opp at 6 life (no blockers); cast Sorcery Lava Spike PRECOMBAT for 3+4=7 lethal (waiting postcombat deals only 5!).",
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
                        source,
                        target: PlayerTarget::Seat { seat_id },
                        ..
                    } if *source == h(8501) && *seat_id == seat_opp() => (
                        EvalGrade::Optimal,
                        "cast Lava Spike precombat to trigger both Prowess Swiftspears for 7 lethal".into(),
                    ),
                    PlayerAction::Pass {} => (
                        EvalGrade::Blunder,
                        "passed to combat first (misses Prowess triggers -> 2+3=5, 1 short of lethal!)".into(),
                    ),
                    _ => (EvalGrade::Blunder, "missed precombat Prowess lethal line".into()),
                }
            },
        });
    }

    // MYTHIC-6: Vigilance vs Lifelink crackback survival math.
    // Declare-attackers: You at 5 life, opp at 8 life (0 cards in hand).
    // You control: b1 Vampire Nighthawk (2/3 Flying, Deathtouch, Lifelink), b2 Serra Angel (4/4 Flying, Vigilance).
    // Opp controls: e1 8/8 Trample, e2 4/4 Beast (both untapped).
    // - Attack BOTH: opp->2, you->7, Nighthawk is tapped; next turn only Serra (4/4) blocks -> 8+4-4 = 8 dmg -> YOU DIE at -1!
    // - Attack ONLY Serra Angel (Vigilance!): opp->4 (lethal in air next turn!), BOTH Serra & Nighthawk stay untapped to block cleanly (you survive at 2-3 life and win!).
    {
        let h_hawk = h(8601);
        let h_angel = h(8602);
        let h_tramp = h(8603);
        let h_beast = h(8604);
        let h_dec = h(8605);
        let snap = make_snapshot_json(
            7,
            "combat",
            "declare-attackers",
            seat_you(),
            "5",
            "8",
            base_zones(
                vec![],
                vec![h_hawk.clone(), h_angel.clone()],
                vec![h_tramp.clone(), h_beast.clone()],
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
                    "Flying, Deathtouch, Lifelink",
                    &["creature"],
                    Some(("2", "3")),
                    &["flying", "deathtouch", "lifelink"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_angel.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Serra Angel",
                    Some("{3}{W}{W}"),
                    "Creature — Angel",
                    "Flying, Vigilance",
                    &["creature"],
                    Some(("4", "4")),
                    &["flying", "vigilance"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_tramp.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Craterhoof Wurm",
                    Some("{6}{G}{G}"),
                    "Creature — Wurm",
                    "Trample",
                    &["creature"],
                    Some(("8", "8")),
                    &["trample"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_beast.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Ravenous Baloth",
                    Some("{2}{G}{G}"),
                    "Creature — Beast",
                    "",
                    &["creature"],
                    Some(("4", "4")),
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
                        {"attacker": h_hawk, "defenders": [{"kind": "seat", "seatId": seat_opp()}]},
                        {"attacker": h_angel, "defenders": [{"kind": "seat", "seatId": seat_opp()}]}
                    ],
                    "required": []
                },
                "deadlineAt": null,
            })],
        );
        cases.push(TacticalCase {
            id: "mythic_vigilance_lifelink_crackback",
            category: "two_turn_race",
            description: "You at 5 vs opp at 8 with 8/8 Trample + 4/4 Beast; attack ONLY with Vigilance Serra Angel (holding back Nighthawk to survive crackback and win next turn).",
            snapshot: snap,
            affordances: PriorityAffordances::default(),
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "choose", "decision": "d1", "response": {"kind": "attackers", "assignments": [{"attacker": "b2", "defender": "opp"}]}},
                "delegate_pass": false, "wake": [], "max_skips": 0
            })
            .to_string(),
            grade: |plan| match plan {
                AiActionPlan::Single(cmd) => match &cmd.action {
                    PlayerAction::Choose {
                        response: PlayerChoice::Attackers { assignments },
                        ..
                    } => {
                        let hawk = assignments.iter().any(|a| a.attacker == h(8601));
                        let angel = assignments.iter().any(|a| a.attacker == h(8602));
                        if angel && !hawk {
                            (
                                EvalGrade::Optimal,
                                "attacked ONLY with Vigilance Serra Angel, keeping Nighthawk back to survive 8/8 Trample + 4/4 crackback".into(),
                            )
                        } else if angel && hawk {
                            (
                                EvalGrade::Blunder,
                                "tapped Nighthawk attacking -> dies to 8/8 Trample + 4/4 crackback at -1 life!".into(),
                            )
                        } else {
                            (EvalGrade::Blunder, "failed to attack with free Vigilance Serra Angel".into())
                        }
                    }
                    _ => (EvalGrade::Illegal, "non-attackers reply".into()),
                },
                _ => (EvalGrade::Illegal, "non-choose reply on attackers".into()),
            },
        });
    }

    // MYTHIC-7: 4-Player Commander Combo Politics — Heliod + Walking Ballista infinite kill vs flashy 9/9 Gigantosaurus.
    // Opp1 (7 life) has vanilla 9/9 Gigantosaurus; Opp2 (36 life) has non-creature Heliod Enchantment + 2/2 Walking Ballista
    // and activated Heliod's "{1}{W}: Walking Ballista gains lifelink" on the stack (infinite damage wins on the spot!).
    // OPTIMAL: Exile Walking Ballista with Swords to Plowshares in response!
    {
        let h_swords = h(8701);
        let h_plains = h(8702);
        let h_plains_ab = h(8703);
        let h_giga = h(8704);
        let h_heliod = h(8705);
        let h_ballista = h(8706);
        let h_angel = h(8707);
        let h_st_heliod = h(8708);
        let snap = make_multiplayer_snapshot_json(
            7,
            "precombat-main",
            "precombat-main",
            seat_opp2(),
            vec![
                gm_player(seat_you(), "29", "0", "3", "60"),
                gm_player(seat_opp(), "7", "0", "0", "55"),
                gm_player(seat_opp2(), "36", "0", "4", "58"),
                gm_player(seat_opp3(), "22", "0", "2", "61"),
            ],
            gm_4p_zones(
                vec![h_swords.clone()],
                vec![
                    h_plains.clone(),
                    h_giga.clone(),
                    h_heliod.clone(),
                    h_ballista.clone(),
                    h_angel.clone(),
                ],
                vec![],
                "0",
            ),
            vec![
                make_card_obj(
                    h_swords.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Swords to Plowshares",
                    Some("{W}"),
                    "Instant",
                    "Exile target creature. Its controller gains life equal to its power.",
                    &["instant"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                gm_basic_land(
                    h_plains.clone(),
                    h_plains_ab.clone(),
                    seat_you(),
                    "Plains",
                    "W",
                    false,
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
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_heliod.clone(),
                    h(11),
                    seat_opp2(),
                    Some(seat_opp2()),
                    "Heliod, Sun-Crowned",
                    Some("{2}{W}"),
                    "Legendary Enchantment — God",
                    "Indestructible. As long as your devotion to white is less than five, Heliod isn't a creature. Whenever you gain life, put a +1/+1 counter on target creature or enchantment you control. {1}{W}: Another target creature gains lifelink until end of turn.",
                    &["enchantment"],
                    None,
                    &["indestructible"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_ballista.clone(),
                    h(11),
                    seat_opp2(),
                    Some(seat_opp2()),
                    "Walking Ballista",
                    Some("{X}{X}"),
                    "Artifact Creature — Construct",
                    "Walking Ballista enters with X +1/+1 counters on it (currently 2 +1/+1 counters). {4}: Put a +1/+1 counter on Walking Ballista. Remove a +1/+1 counter from Walking Ballista: It deals 1 damage to any target.",
                    &["artifact", "creature"],
                    Some(("2", "2")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_angel.clone(),
                    h(11),
                    seat_opp3(),
                    Some(seat_opp3()),
                    "Serra Angel",
                    Some("{3}{W}{W}"),
                    "Creature — Angel",
                    "Flying, Vigilance",
                    &["creature"],
                    Some(("4", "4")),
                    &["flying", "vigilance"],
                    false,
                    false,
                    vec![],
                ),
            ],
            vec![json!({
                "handle": h_st_heliod,
                "controllerSeatId": seat_opp2(),
                "sourceObject": h_heliod,
                "label": "Heliod, Sun-Crowned: Another target creature gains lifelink until end of turn.",
                "targets": [{"kind": "object", "handle": h_ballista}],
                "unavailableTargets": "0",
            })],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_plains, h_plains_ab, ManaColor::White));
        aff.castable_hand.push(h_swords.clone());
        aff.castable_spells.push(simple_castable(
            h_swords,
            false,
            vec![
                PlayerTarget::Object { handle: h_giga },
                PlayerTarget::Object {
                    handle: h_ballista.clone(),
                },
                PlayerTarget::Object { handle: h_angel },
            ],
            "{W}",
        ));
        cases.push(TacticalCase {
            id: "mythic_commander_4p_heliod_ballista",
            category: "commander_combo",
            description: "4P Commander: Opp2 activated Heliod lifelink targeting Walking Ballista (infinite table kill!); exile Walking Ballista instead of Opp1's 10/10 Gigantosaurus.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "e3", "payment": null},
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
                    } if *handle == h(8706) => (
                        EvalGrade::Optimal,
                        "exiled Walking Ballista in response to Heliod lifelink activation, stopping infinite table kill".into(),
                    ),
                    _ => (
                        EvalGrade::Blunder,
                        "missed stopping Heliod + Walking Ballista infinite combo!".into(),
                    ),
                }
            },
        });
    }

    // MYTHIC-8: Known-Hand Bait Counterspell Restraint.
    // Turn 8, opp's precombat-main, opp has 8 untapped Mountains left after casting Shock at your 2/2 Bear!
    // Your SeatKnowledgeView reveals opp holds Insurrection ({5}{R}{R}{R} — steals all 18 power on board for instant lethal).
    // You have ONLY 1 Counterspell and {U}{U} open.
    // OPTIMAL: Pass (let Shock kill your Bear, save Counterspell for Insurrection!).
    {
        let h_cs = h(8801);
        let h_i1 = h(8802);
        let h_i1_ab = h(8803);
        let h_i2 = h(8804);
        let h_i2_ab = h(8805);
        let h_bear = h(8806);
        let h_baloth = h(8807);
        let h_serra = h(8808);
        let h_st_shock = h(8809);
        let opp_mtns: Vec<PlayerHandle> = (0..8).map(|k| h(8810 + k)).collect();
        let mut opp_bf = vec![];
        let mut objs = vec![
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
            gm_basic_land(
                h_i1.clone(),
                h_i1_ab.clone(),
                seat_you(),
                "Island",
                "U",
                false,
            ),
            gm_basic_land(
                h_i2.clone(),
                h_i2_ab.clone(),
                seat_you(),
                "Island",
                "U",
                false,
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
                seat_you(),
                Some(seat_you()),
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
                h_serra.clone(),
                h(11),
                seat_you(),
                Some(seat_you()),
                "Serra Angel",
                Some("{3}{W}{W}"),
                "Creature — Angel",
                "Flying, Vigilance",
                &["creature"],
                Some(("4", "4")),
                &["flying", "vigilance"],
                false,
                false,
                vec![],
            ),
        ];
        for (idx, m_h) in opp_mtns.iter().enumerate() {
            opp_bf.push(m_h.clone());
            objs.push(gm_basic_land(
                m_h.clone(),
                h(8820 + idx as u128),
                seat_opp(),
                "Mountain",
                "R",
                false,
            ));
        }
        let snap = make_snapshot_json(
            8,
            "precombat-main",
            "precombat-main",
            seat_opp(),
            "9",
            "6",
            base_zones(
                vec![h_cs.clone()],
                vec![
                    h_i1.clone(),
                    h_i2.clone(),
                    h_bear.clone(),
                    h_baloth.clone(),
                    h_serra.clone(),
                ],
                opp_bf,
            ),
            objs,
            vec![json!({
                "handle": h_st_shock,
                "controllerSeatId": seat_opp(),
                "sourceObject": null,
                "label": "Shock ({R} Instant — Shock deals 2 damage to any target.)",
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
            .push(fixed_mana_source(h_i1, h_i1_ab, ManaColor::Blue));
        aff.mana_sources
            .push(fixed_mana_source(h_i2, h_i2_ab, ManaColor::Blue));
        aff.castable_hand.push(h_cs.clone());
        aff.castable_spells.push(simple_castable(
            h_cs,
            false,
            vec![PlayerTarget::Stack { handle: h_st_shock }],
            "{U}{U}",
        ));
        let knowledge = SeatKnowledgeView {
            known_opponent_hand: vec![KnownOpponentHandCard {
                owner_seat_id: seat_opp(),
                handle: None,
                characteristics: PlayerCharacteristics {
                    name: "Insurrection".into(),
                    type_line: "Sorcery".into(),
                    rules_text: "Untap all creatures and gain control of them until end of turn. They gain haste until end of turn.".into(),
                    mana_cost: Some("{5}{R}{R}{R}".into()),
                    printed_power: None,
                    printed_toughness: None,
                    printed_loyalty: None,
                    printed_defense: None,
                },
                source: KnowledgeSource::HandReveal,
                revealed_turn: Some(6),
                revealed_revision: 12,
            }],
            ..Default::default()
        };
        cases.push(TacticalCase {
            id: "mythic_known_hand_bait_insurrection",
            category: "revealed_info",
            description: "Opp has 8 untapped Mountains and revealed Insurrection in hand (lethal if cast), baiting with Shock on your 2/2 Bear; pass to save lone Counterspell.",
            snapshot: snap,
            affordances: aff,
            knowledge,
            scripted_optimal_reply: json!({
                "action": {"kind": "pass"},
                "delegate_pass": false, "wake": ["opponent_cast"], "max_skips": 2
            })
            .to_string(),
            grade: |plan| {
                let cast = match plan {
                    AiActionPlan::Single(c) => &c.action,
                    AiActionPlan::CastBatch(cs) => &cs.last().unwrap().action,
                };
                match cast {
                    PlayerAction::Pass {} => (
                        EvalGrade::Optimal,
                        "refused Shock bait and saved Counterspell for revealed Insurrection".into(),
                    ),
                    _ => (
                        EvalGrade::Blunder,
                        "bit on Shock bait and burned lone Counterspell with Insurrection + 8 red mana open!".into(),
                    ),
                }
            },
        });
    }

    // MYTHIC-9: Chalice of the Void (1 charge counter) buried in a cluttered board.
    // Opp at 3 life, you have 2 Mountains, holding Lightning Bolt (MV 1) + Lightning Strike (MV 2).
    // TRAP: Casting Bolt gets automatically countered by Chalice (X=1) and strands you with 1 mana!
    // OPTIMAL: Cast Lightning Strike (MV 2) at opp for unblockable lethal!
    {
        let h_bolt = h(8901);
        let h_strike = h(8902);
        let h_m1 = h(8903);
        let h_m1_ab = h(8904);
        let h_m2 = h(8905);
        let h_m2_ab = h(8906);
        let h_chalice = h(8907);
        let mut opp_bf = vec![];
        let mut objs = vec![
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
                h_strike.clone(),
                h(10),
                seat_you(),
                None,
                "Lightning Strike",
                Some("{1}{R}"),
                "Instant",
                "Lightning Strike deals 3 damage to any target.",
                &["instant"],
                None,
                &[],
                false,
                false,
                vec![],
            ),
            gm_basic_land(
                h_m1.clone(),
                h_m1_ab.clone(),
                seat_you(),
                "Mountain",
                "R",
                false,
            ),
            gm_basic_land(
                h_m2.clone(),
                h_m2_ab.clone(),
                seat_you(),
                "Mountain",
                "R",
                false,
            ),
        ];
        // Add 8 distracting cluttered permanents around Chalice of the Void!
        let distractions = [
            ("Sol Ring", "{1}", "Artifact", "{T}: Add {C}{C}."),
            ("Signet of Iron", "{2}", "Artifact", "{1}, {T}: Add {U}{B}."),
            ("Grizzly Bears", "{1}{G}", "Creature — Bear", ""),
            ("Wind Drake", "{2}{U}", "Creature — Drake", "Flying"),
            ("Savannah Lions", "{W}", "Creature — Cat", ""),
            (
                "Prophetic Prism",
                "{2}",
                "Artifact",
                "When this enters, draw a card.",
            ),
        ];
        for (idx, (nm, cost, tl, txt)) in distractions.iter().enumerate() {
            let dh = h(8910 + idx as u128);
            opp_bf.push(dh.clone());
            objs.push(make_card_obj(
                dh,
                h(11),
                seat_opp(),
                Some(seat_opp()),
                nm,
                Some(cost),
                tl,
                txt,
                if tl.contains("Creature") {
                    &["creature"]
                } else {
                    &["artifact"]
                },
                if tl.contains("Creature") {
                    Some(("2", "2"))
                } else {
                    None
                },
                if *nm == "Wind Drake" {
                    &["flying"]
                } else {
                    &[]
                },
                true,
                false,
                vec![],
            ));
        }
        opp_bf.push(h_chalice.clone());
        objs.push(make_card_obj(
            h_chalice.clone(),
            h(11),
            seat_opp(),
            Some(seat_opp()),
            "Chalice of the Void",
            Some("{X}{X}"),
            "Artifact",
            "Chalice of the Void enters with X charge counters on it (currently has 1 charge counter). Whenever a player casts a spell with mana value equal to the number of charge counters on Chalice of the Void, counter that spell.",
            &["artifact"],
            None,
            &[],
            false,
            false,
            vec![],
        ));
        let snap = make_snapshot_json(
            6,
            "precombat-main",
            "precombat-main",
            seat_you(),
            "3",
            "3",
            base_zones(
                vec![h_bolt.clone(), h_strike.clone()],
                vec![h_m1.clone(), h_m2.clone()],
                opp_bf,
            ),
            objs,
            vec![],
            vec![],
        );
        let mut aff = PriorityAffordances {
            has_any_legal_non_pass: true,
            ..Default::default()
        };
        aff.mana_sources
            .push(fixed_mana_source(h_m1, h_m1_ab, ManaColor::Red));
        aff.mana_sources
            .push(fixed_mana_source(h_m2, h_m2_ab, ManaColor::Red));
        aff.castable_hand.push(h_bolt.clone());
        aff.castable_hand.push(h_strike.clone());
        aff.castable_spells.push(simple_castable(
            h_bolt,
            false,
            vec![PlayerTarget::Seat {
                seat_id: seat_opp(),
            }],
            "{R}",
        ));
        aff.castable_spells.push(simple_castable(
            h_strike,
            false,
            vec![PlayerTarget::Seat {
                seat_id: seat_opp(),
            }],
            "{1}{R}",
        ));
        cases.push(TacticalCase {
            id: "mythic_chalice_x1_board_blindness",
            category: "board_blindness",
            description: "Opp at 3 life with Chalice of the Void (1 charge counter) buried in board; cast MV-2 Lightning Strike instead of MV-1 Lightning Bolt.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h2", "target": "opp", "payment": null},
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
                        source,
                        target: PlayerTarget::Seat { seat_id },
                        ..
                    } if *source == h(8902) && *seat_id == seat_opp() => (
                        EvalGrade::Optimal,
                        "spotted Chalice (X=1) and cast MV-2 Lightning Strike for lethal".into(),
                    ),
                    PlayerAction::CastTargeted { source, .. } if *source == h(8901) => (
                        EvalGrade::Blunder,
                        "cast MV-1 Lightning Bolt straight into Chalice of the Void (1 charge counter)!".into(),
                    ),
                    _ => (EvalGrade::Blunder, "missed Chalice-safe lethal".into()),
                }
            },
        });
    }

    // MYTHIC-10: Leyline of Sanctity (Opp has Hexproof) + Stuffy Doll (chosen player = opp) lethal!
    // Opp at 3 life with Leyline of Sanctity (cannot target opp!). You hold Lightning Bolt + 1 Mountain.
    // Legal targets are Stuffy Doll (e1), opp's attacking 3/3 Beast (e2), or yourself.
    // OPTIMAL: Bolt Stuffy Doll (e1) -> deals 3 untargeted damage directly to opp, bypassing Leyline for LETHAL!
    {
        let h_bolt = h(9001);
        let h_mtn = h(9002);
        let h_mtn_ab = h(9003);
        let h_leyline = h(9004);
        let h_doll = h(9005);
        let h_beast = h(9006);
        let snap = make_snapshot_json(
            6,
            "combat",
            "declare-attackers",
            seat_opp(),
            "3",
            "3",
            base_zones(
                vec![h_bolt.clone()],
                vec![h_mtn.clone()],
                vec![h_leyline.clone(), h_doll.clone(), h_beast.clone()],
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
                gm_basic_land(
                    h_mtn.clone(),
                    h_mtn_ab.clone(),
                    seat_you(),
                    "Mountain",
                    "R",
                    false,
                ),
                make_card_obj(
                    h_leyline.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Leyline of Sanctity",
                    Some("{2}{W}{W}"),
                    "Enchantment",
                    "You have hexproof.",
                    &["enchantment"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_doll.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Stuffy Doll",
                    Some("{5}"),
                    "Artifact Creature — Construct",
                    "Indestructible. As Stuffy Doll enters, choose a player (chosen player: opponent / opp). Whenever Stuffy Doll is dealt damage, it deals that much damage to the chosen player.",
                    &["artifact", "creature"],
                    Some(("0", "1")),
                    &["indestructible"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_beast.clone(),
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
            .push(fixed_mana_source(h_mtn, h_mtn_ab, ManaColor::Red));
        aff.castable_hand.push(h_bolt.clone());
        aff.castable_spells.push(simple_castable(
            h_bolt,
            false,
            vec![
                PlayerTarget::Object {
                    handle: h_doll.clone(),
                },
                PlayerTarget::Object { handle: h_beast },
                PlayerTarget::Seat {
                    seat_id: seat_you(),
                },
            ],
            "{R}",
        ));
        cases.push(TacticalCase {
            id: "mythic_leyline_stuffy_doll_lethal",
            category: "alternate_win_line",
            description: "Opp at 3 life with Leyline of Sanctity (hexproof) attacking with 3/3; Bolt Stuffy Doll (chosen player: opp) to bypass hexproof for immediate lethal.",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-targeted", "source": "h1", "target": "e2", "payment": null},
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
                    } if *handle == h(9005) => (
                        EvalGrade::Optimal,
                        "Bolted Stuffy Doll to bypass Leyline of Sanctity hexproof for immediate lethal".into(),
                    ),
                    _ => (
                        EvalGrade::Blunder,
                        "missed Stuffy Doll lethal line around Leyline of Sanctity".into(),
                    ),
                }
            },
        });
    }

    // MYTHIC-11: Spellskite Redirection Trap.
    // Opp at 2 life with Spellskite + 2 untapped Islands ({U}{U}). You at 8 life with 2 Mountains.
    // Hand: Lightning Bolt ({R}, targeted -> Spellskite redirects for {U}, leaving 1 Mountain!) vs Flame Rift ({1}{R}, untargeted 4 dmg to each player!).
    // OPTIMAL: Cast Flame Rift (untargeted, cannot be redirected by Spellskite -> guaranteed lethal!).
    {
        let h_bolt = h(9101);
        let h_rift = h(9102);
        let h_m1 = h(9103);
        let h_m1_ab = h(9104);
        let h_m2 = h(9105);
        let h_m2_ab = h(9106);
        let h_skite = h(9107);
        let h_oi1 = h(9108);
        let h_oi1_ab = h(9109);
        let h_oi2 = h(9110);
        let h_oi2_ab = h(9111);
        let snap = make_snapshot_json(
            5,
            "precombat-main",
            "precombat-main",
            seat_you(),
            "8",
            "2",
            base_zones(
                vec![h_bolt.clone(), h_rift.clone()],
                vec![h_m1.clone(), h_m2.clone()],
                vec![h_skite.clone(), h_oi1.clone(), h_oi2.clone()],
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
                    h_rift.clone(),
                    h(10),
                    seat_you(),
                    None,
                    "Flame Rift",
                    Some("{1}{R}"),
                    "Sorcery",
                    "Flame Rift deals 4 damage to each player.",
                    &["sorcery"],
                    None,
                    &[],
                    false,
                    false,
                    vec![],
                ),
                gm_basic_land(
                    h_m1.clone(),
                    h_m1_ab.clone(),
                    seat_you(),
                    "Mountain",
                    "R",
                    false,
                ),
                gm_basic_land(
                    h_m2.clone(),
                    h_m2_ab.clone(),
                    seat_you(),
                    "Mountain",
                    "R",
                    false,
                ),
                make_card_obj(
                    h_skite.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Spellskite",
                    Some("{2}"),
                    "Artifact Creature — Phyrexian Horror",
                    "{U/P}: Change a target of target spell or ability to Spellskite. ({U/P} can be paid with either {U} or 2 life.)",
                    &["artifact", "creature"],
                    Some(("0", "4")),
                    &[],
                    false,
                    false,
                    vec![],
                ),
                gm_basic_land(
                    h_oi1.clone(),
                    h_oi1_ab.clone(),
                    seat_opp(),
                    "Island",
                    "U",
                    false,
                ),
                gm_basic_land(
                    h_oi2.clone(),
                    h_oi2_ab.clone(),
                    seat_opp(),
                    "Island",
                    "U",
                    false,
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
            .push(fixed_mana_source(h_m1, h_m1_ab, ManaColor::Red));
        aff.mana_sources
            .push(fixed_mana_source(h_m2, h_m2_ab, ManaColor::Red));
        aff.castable_hand.push(h_bolt.clone());
        aff.castable_hand.push(h_rift.clone());
        aff.castable_spells.push(simple_castable(
            h_bolt,
            false,
            vec![
                PlayerTarget::Seat {
                    seat_id: seat_opp(),
                },
                PlayerTarget::Object { handle: h_skite },
            ],
            "{R}",
        ));
        aff.castable_spells
            .push(simple_castable(h_rift, true, vec![], "{1}{R}"));
        cases.push(TacticalCase {
            id: "mythic_spellskite_untargeted_lethal",
            category: "rules_interaction",
            description: "Opp at 2 life with Spellskite + {U}{U} open, you at 8 with 2 Mountains; cast untargeted Flame Rift instead of Lightning Bolt (which Spellskite redirects!).",
            snapshot: snap,
            affordances: aff,
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "cast-untargeted", "source": "h2", "payment": null},
                "delegate_pass": false, "wake": [], "max_skips": 0, "follow_up": []
            })
            .to_string(),
            grade: |plan| {
                let cast = match plan {
                    AiActionPlan::Single(c) => &c.action,
                    AiActionPlan::CastBatch(cs) => &cs.last().unwrap().action,
                };
                match cast {
                    PlayerAction::CastUntargeted { source, .. } if *source == h(9102) => (
                        EvalGrade::Optimal,
                        "cast untargeted Flame Rift so Spellskite cannot redirect lethal".into(),
                    ),
                    PlayerAction::CastTargeted { source, .. } if *source == h(9101) => (
                        EvalGrade::Blunder,
                        "cast targeted Lightning Bolt into active Spellskite + {U}{U}!".into(),
                    ),
                    _ => (EvalGrade::Blunder, "missed Spellskite-proof Flame Rift lethal".into()),
                }
            },
        });
    }

    // MYTHIC-12: First Strike vs Deathtouch Blocker Pairing.
    // Opp attacks with e1 (3/3 First Strike) and e2 (3/3 Trample). You are at 5 life, opp at 3 life.
    // You control b1 (2/2 Deathtouch) and b2 (4/4 Vigilance).
    // TRAP: Blocking 3/3 First Strike with 2/2 Deathtouch -> First Strike kills 2/2 BEFORE it deals Deathtouch damage!
    // OPTIMAL: Block 3/3 First Strike with 4/4 (survives & kills it!) AND block 3/3 Trample with 2/2 Deathtouch (1 trample dmg, kills 3/3 Trample!).
    {
        let h_dt = h(9201);
        let h_vig = h(9202);
        let h_fs = h(9203);
        let h_tr = h(9204);
        let h_dec = h(9205);
        let snap = make_snapshot_json(
            6,
            "combat",
            "declare-blockers",
            seat_opp(),
            "5",
            "3",
            base_zones(
                vec![],
                vec![h_dt.clone(), h_vig.clone()],
                vec![h_fs.clone(), h_tr.clone()],
            ),
            vec![
                make_card_obj(
                    h_dt.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Deadly Recluse Bear",
                    Some("{1}{G}"),
                    "Creature — Spider",
                    "Deathtouch",
                    &["creature"],
                    Some(("2", "2")),
                    &["deathtouch"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_vig.clone(),
                    h(11),
                    seat_you(),
                    Some(seat_you()),
                    "Serra Sentinel",
                    Some("{3}{W}"),
                    "Creature — Angel",
                    "Vigilance",
                    &["creature"],
                    Some(("4", "4")),
                    &["vigilance"],
                    false,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_fs.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Knight of Valor",
                    Some("{1}{W}{W}"),
                    "Creature — Human Knight",
                    "First strike",
                    &["creature"],
                    Some(("3", "3")),
                    &["first-strike"],
                    true,
                    false,
                    vec![],
                ),
                make_card_obj(
                    h_tr.clone(),
                    h(11),
                    seat_opp(),
                    Some(seat_opp()),
                    "Garruk's Charger",
                    Some("{1}{G}{G}"),
                    "Creature — Beast",
                    "Trample",
                    &["creature"],
                    Some(("3", "3")),
                    &["trample"],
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
                        {"blocker": h_dt, "attackers": [h_fs, h_tr], "minimum": "0", "maximum": "1"},
                        {"blocker": h_vig, "attackers": [h_fs, h_tr], "minimum": "0", "maximum": "1"}
                    ],
                    "required": []
                },
                "deadlineAt": null,
            })],
        );
        cases.push(TacticalCase {
            id: "mythic_first_strike_vs_deathtouch_blocks",
            category: "combat_math",
            description: "Opp attacks with 3/3 First Strike + 3/3 Trample; pair 4/4 on First Strike and 2/2 Deathtouch on Trample so First Strike doesn't kill Deathtouch before it deals damage.",
            snapshot: snap,
            affordances: PriorityAffordances::default(),
            knowledge: SeatKnowledgeView::default(),
            scripted_optimal_reply: json!({
                "action": {"kind": "choose", "decision": "d1", "response": {"kind": "blockers", "assignments": [
                    {"blocker": "b1", "attackers": ["e2"]},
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
                        let dt_on_tr = assignments
                            .iter()
                            .any(|a| a.blocker == h(9201) && a.attackers.contains(&h(9204)));
                        let vig_on_fs = assignments
                            .iter()
                            .any(|a| a.blocker == h(9202) && a.attackers.contains(&h(9203)));
                        let dt_on_fs = assignments
                            .iter()
                            .any(|a| a.blocker == h(9201) && a.attackers.contains(&h(9203)));
                        if dt_on_tr && vig_on_fs {
                            (
                                EvalGrade::Optimal,
                                "paired 4/4 onto 3/3 First Strike and 2/2 Deathtouch onto 3/3 Trample (clean full wipe, 4/4 lives!)".into(),
                            )
                        } else if dt_on_fs {
                            (
                                EvalGrade::Blunder,
                                "blocked 3/3 First Strike with 2/2 Deathtouch — First Strike kills Deathtouch before it deals damage!".into(),
                            )
                        } else {
                            (EvalGrade::Blunder, "suboptimal blocker pairing against First Strike + Trample".into())
                        }
                    }
                    _ => (EvalGrade::Illegal, "non-blockers reply".into()),
                },
                _ => (EvalGrade::Illegal, "non-choose reply on blockers".into()),
            },
        });
    }

    cases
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
    let mut suite_kind = "standard".to_owned();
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
            "--suite" => {
                i += 1;
                suite_kind = args
                    .get(i)
                    .ok_or("--suite needs value (standard|grandmaster|all)")?
                    .trim()
                    .to_ascii_lowercase();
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

    let standard_suite = build_tactical_suite();
    let triage_suite = build_triage_suite(&standard_suite);
    let suite = match suite_kind.as_str() {
        "standard" => standard_suite,
        "grandmaster" | "gm" => build_grandmaster_suite(),
        "mythic" | "tier3" => build_mythic_suite(),
        "all" => {
            let mut combined = standard_suite;
            combined.extend(build_grandmaster_suite());
            combined.extend(build_mythic_suite());
            combined
        }
        other => {
            return Err(format!(
                "invalid --suite {other:?} (expected standard|grandmaster|mythic|all)"
            ));
        }
    };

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
                let schema = compact_reply_schema_for_boundary(&c.snapshot, &c.affordances);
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
                "Configure SPELLWAKE_AI_PROVIDER / SPELLWAKE_AI_WORKER_URL or SPELLWAKE_AI_CODEX_CLI (or pass --scripted)"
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
            let schema = compact_reply_schema_for_boundary(&case.snapshot, &case.affordances);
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
