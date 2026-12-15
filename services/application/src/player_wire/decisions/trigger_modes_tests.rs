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
fn the_domain_checks_mode_and_target_repetition_independently() {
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
    assert!(!offer(true, true, 2, &[3]).allows(&same, &[]));
    assert!(offer(true, false, 2, &[3]).allows(&same, &[]));
    assert!(!offer(false, false, 2, &[3, 4]).allows(&separate, &[]));
    assert!(!offer(true, false, 1, &[3]).allows(&separate, &[]));
    assert!(!offer(true, false, 2, &[3]).allows(&repeated("other"), &[]));
}
