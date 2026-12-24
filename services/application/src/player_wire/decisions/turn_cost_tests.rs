use super::*;
use serde_json::json;

#[test]
fn resolution_casts_keep_divided_slots_and_empty_clauses() {
    let a = json!({"kind": "object", "handle": "first"});
    let b = json!({"kind": "object", "handle": "second"});
    for kind in [
        "suspended-cast",
        "rebound-cast",
        "cascade-cast",
        "madness-cast",
        "impulse-cast",
    ] {
        let mut offer = json!({
            "kind": kind, "spell": "spell", "targetRequired": false, "targets": [],
            "targetSlots": [
                {"slotIndex": 0, "minimum": 1, "maximum": 1, "targets": [a], "divisionTotal": 3},
                {"slotIndex": 0, "minimum": 1, "maximum": 1, "targets": [b], "divisionTotal": 3},
                {"slotIndex": 1, "minimum": 0, "maximum": 1, "targets": [a]}
            ]
        });
        if matches!(kind, "madness-cast" | "impulse-cast") {
            offer["generic"] = json!("0");
            offer["required"] = json!([]);
        }
        let domain: PlayerDomain = serde_json::from_value(offer).unwrap();
        assert!(domain.valid() && domain.supports(DecisionKind::OptionalEffect));
        let reply: PlayerChoice = serde_json::from_value(json!({
            "kind": if kind == "suspended-cast" { "suspend-cast" } else { kind },
            "target": null, "payment": null, "slotTargets": [[a], [b], []], "targetDivision": [1, 2]
        }))
        .unwrap();
        assert!(reply.valid());
        assert!(domain.allows(&reply, &[]));
        let wrong: PlayerChoice =
            serde_json::from_value(json!({"kind": "number", "value": "1"})).unwrap();
        assert!(!domain.allows(&wrong, &[]));
    }
}

#[test]
fn combat_taxes_allow_both_declarations_and_preserve_non_mana_costs() {
    let pay = serde_json::from_value::<PlayerChoice>(json!({
        "kind": "pay-attack-cost", "lifeSymbols": "0", "payment": {"spend": []}
    }))
    .unwrap();
    for (life, extra, valid) in [
        ("2", json!([]), true),
        ("0", json!([{"kind": "tap", "count": 1}]), true),
        ("1", json!([{"kind": "sacrifice", "count": 2}]), true),
        ("0", json!([{"kind": "return-to-hand", "count": 0}]), false),
        ("0", json!([]), false),
    ] {
        let domain: PlayerDomain = serde_json::from_value(json!({
            "kind": "attack-cost", "generic": "0", "whitePhyrexian": "0",
            "life": life, "extraCosts": extra
        }))
        .unwrap();
        assert_eq!(domain.valid(), valid);
        if valid {
            assert!(domain.supports(DecisionKind::DeclareAttackers));
            assert!(domain.supports(DecisionKind::DeclareBlockers));
            assert!(!domain.supports(DecisionKind::ResolutionPayment));
            assert!(domain.allows(&pay, &[]));
        }
    }
}

#[test]
fn required_entry_objects_cannot_be_skipped_or_overselected() {
    let domain: PlayerDomain = serde_json::from_value(json!({
        "kind": "objects", "objects": ["first", "second"], "minimum": "1", "maximum": "1"
    }))
    .unwrap();
    assert!(domain.valid() && domain.supports(DecisionKind::EntryReveal));
    for (objects, valid) in [
        (json!([]), false),
        (json!(["first"]), true),
        (json!(["first", "second"]), false),
    ] {
        let choice =
            serde_json::from_value(json!({"kind": "objects", "objects": objects})).unwrap();
        assert_eq!(domain.allows(&choice, &[]), valid);
    }
}

#[test]
fn attackers_keep_subtype_bands_and_fixed_prices_structurally() {
    let defender = json!({"kind": "object", "handle":"battle"});
    let quality = json!({"creature-subtype":"Elf"});
    let response: PlayerChoice = serde_json::from_value(json!({
        "kind":"attackers","assignments":[
            {"attacker":"one", "defender": defender, "band":1},
            {"attacker":"two", "defender": defender, "band":1}
        ]
    }))
    .unwrap();
    let domain: PlayerDomain = serde_json::from_value(json!({
        "kind":"attackers","choices":[
            {"attacker":"one", "defenders":[defender], "bandQualities":[quality], "bandsWithOther":[quality]},
            {"attacker":"two", "defenders":[defender], "bandQualities":[{"creature-subtype":"Elf"}]}
        ],
        "prices":[{"defender":defender, "generic":"0", "whitePhyrexian":"0", "life":"2"}],
        "required":[]
    }))
    .unwrap();
    assert!(domain.valid());
    assert!(domain.allows(&response, &[]));
}

#[test]
fn combat_prices_validate_extra_cost_schema_and_admit_pay_attack_cost() {
    let cost: PlayerDomain = serde_json::from_value(json!({
        "kind":"attack-cost", "generic":"0", "whitePhyrexian":"0",
        "extraCosts":[
            {"kind":"tap","count":1,"candidates":["a","b"]},
            {"kind":"tap","count":1,"candidates":["b"]},
            {"kind":"sacrifice","count":1,"candidates":["a","b"]}
        ]
    }))
    .unwrap();
    assert!(cost.valid());
    let pay: PlayerChoice = serde_json::from_value(json!({
        "kind":"pay-attack-cost", "lifeSymbols":"0", "payment":{"spend":[]}, "selectedObjects":["a","b","a"]
    }))
    .unwrap();
    assert!(pay.valid());
    assert!(cost.allows(&pay, &[]));
}
