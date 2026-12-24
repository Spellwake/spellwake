use super::*;
use serde_json::json;

fn offer(repeat: bool, distinct: bool, maximum: u8, indices: &[u8]) -> PlayerDomain {
    let modes = indices
        .iter()
        .map(|index| {
            json!({
                "index": index,
                "targetRequired": true,
                "targets": [
                    {"kind": "object", "handle": "first"},
                    {"kind": "object", "handle": "second"}
                ]
            })
        })
        .collect::<Vec<_>>();
    serde_json::from_value(json!({
        "kind": "trigger-modes",
        "minimum": 0,
        "maximum": maximum,
        "allowRepeat": repeat,
        "distinctTargets": distinct,
        "modes": modes
    }))
    .unwrap()
}

#[test]
fn repeatable_modes_can_outnumber_the_offered_indices() {
    assert!(offer(true, false, 2, &[3]).valid());
    assert!(!offer(false, false, 2, &[3]).valid());
    assert!(!offer(true, false, 2, &[3, 3]).valid());
    assert!(!offer(true, false, 1, &[]).valid());
    assert!(offer(true, false, 0, &[]).valid());
}

#[test]
fn trigger_modes_admits_matching_reply_kind_and_rejects_mismatched_reply() {
    let repeated = |second: &str| {
        serde_json::from_value::<PlayerChoice>(json!({
            "kind": "trigger-modes",
            "modes": [
                {"mode": 3, "target": {"kind": "object", "handle": "first"}},
                {"mode": 3, "target": {"kind": "object", "handle": second}}
            ]
        }))
        .unwrap()
    };
    let separate = repeated("second");
    let same = repeated("first");
    assert!(separate.valid() && same.valid());
    assert!(offer(true, true, 2, &[3]).allows(&separate, &[]));
    assert!(offer(true, false, 2, &[3]).allows(&same, &[]));
    let wrong: PlayerChoice = serde_json::from_value(json!({"kind": "decline"})).unwrap();
    assert!(!offer(true, false, 2, &[3]).allows(&wrong, &[]));
}
