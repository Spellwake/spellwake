use super::*;
use serde_json::json;

#[test]
fn division_syntax_preserves_zero_and_enforces_wire_item_cap() {
    let a = json!({"kind":"object","handle":"first"});
    let b = json!({"kind":"object","handle":"second"});
    let domain: PlayerDomain = serde_json::from_value(json!({
        "kind":"target-list","targets":[a,b],"minimum":"2","maximum":"2",
        "targetSlots":[
            {"slotIndex":0,"minimum":1,"maximum":1,"targets":[a],"divisionTotal":"9007199254740993"},
            {"slotIndex":0,"minimum":1,"maximum":1,"targets":[b],"divisionTotal":"9007199254740993"}
        ]
    }))
    .unwrap();
    let reply = |parts| {
        serde_json::from_value::<PlayerChoice>(json!({
            "kind":"target-list","targets":[],"slotTargets":[[a],[b]],"targetDivision":parts
        }))
        .unwrap()
    };
    let zero = reply(json!(["9007199254740993", 0]));
    assert!(zero.valid());
    assert!(domain.allows(&reply(json!(["9007199254740992", 1])), &[]));
    assert!(!reply(json!(vec![1; crate::player_wire::MAX_PLAYER_ITEMS + 1])).valid());
}

#[test]
fn library_search_domains_preserve_structural_schema_and_response_kind_compatibility() {
    let cards: Vec<_> = (0..12)
        .map(|i| json!({"label":"Forest","handle":format!("o-{i}")}))
        .collect();
    let domain: PlayerDomain = serde_json::from_value(json!({
        "kind":"library-search","mode":"divide-pile","eligible":cards,
        "inspected":vec!["Forest";12]
    }))
    .unwrap();
    assert!(domain.valid());
    let valid_choice: PlayerChoice =
        serde_json::from_value(json!({"kind":"objects","objects":["o-0","o-1"]})).unwrap();
    assert!(valid_choice.valid());
    assert!(domain.allows(&valid_choice, &[]));
    let duplicate_choice: PlayerChoice =
        serde_json::from_value(json!({"kind":"objects","objects":["o-0","o-0"]})).unwrap();
    assert!(!duplicate_choice.valid());
    let wrong_kind: PlayerChoice =
        serde_json::from_value(json!({"kind":"number","value":"1"})).unwrap();
    assert!(!domain.allows(&wrong_kind, &[]));
}

#[test]
fn battlefield_search_domains_preserve_valid_schema_bounds() {
    let cards: Vec<_> = (0..4)
        .map(|i| json!({"label":"Forest","handle":format!("o-{i}")}))
        .collect();
    let mut domain: PlayerDomain = serde_json::from_value(json!({
        "kind":"library-search","mode":"battlefield-timestamp-order",
        "eligible":cards,"inspected":vec!["Forest";4]
    }))
    .unwrap();
    for (limit, exact) in [(3, false), (3, true), (8, true), (0, true)] {
        if let PlayerDomain::LibrarySearch {
            maximum, required, ..
        } = &mut domain
        {
            *maximum = Some(limit);
            *required = exact;
        }
        assert!(domain.valid());
        let choice: PlayerChoice =
            serde_json::from_value(json!({"kind":"objects","objects":["o-0"]})).unwrap();
        assert!(domain.allows(&choice, &[]));
    }
}

#[test]
fn blocker_domains_validate_structurally_and_admit_blocker_replies() {
    let domain: PlayerDomain = serde_json::from_value(json!({
        "kind":"blockers","atMostOneBlocker":["first"],"required":[],"requiresBlock":true,
        "choices":(["one","two"].map(|b|json!({"blocker":b,"attackers":["first","other"],"minimum":"0","maximum":"1"})))
    }))
    .unwrap();
    assert!(domain.valid());
    assert!(domain.supports(DecisionKind::DeclareBlockers));
    let choice: PlayerChoice = serde_json::from_value(json!({"kind":"blockers","assignments":[
        {"blocker":"one","attackers":["first"]},{"blocker":"two","attackers":["other"]}
    ]}))
    .unwrap();
    assert!(choice.valid());
    assert!(domain.allows(&choice, &[]));
    let wrong_kind: PlayerChoice =
        serde_json::from_value(json!({"kind":"attackers","assignments":[]})).unwrap();
    assert!(!domain.allows(&wrong_kind, &[]));
}

#[test]
fn prompt_offers_and_replies_share_name_and_distribution_bounds() {
    for (name, valid) in [
        ("B".repeat(257), true),
        ("\u{e9}".repeat(512), true),
        ("\u{e9}".repeat(513), false),
        ("bad\0name".to_string(), false),
    ] {
        let domain = PlayerPromptDomain::CardName {
            nonland_only: false,
            creature_only: false,
            suggested_name: Some(name.clone()),
            name_filter: None,
        };
        let reply = PlayerPromptReply::CardName { name };
        assert_eq!(domain.valid(), valid);
        assert_eq!(reply.valid(), valid);
        assert_eq!(domain.allows(&reply), valid);
    }
    for count in [256, 257, MAX_PLAYER_ITEMS, MAX_PLAYER_ITEMS + 1] {
        let candidates: Vec<_> = (0..count)
            .map(|i| PlayerHandle::try_from(format!("ref{i}")).unwrap())
            .collect();
        let allocations = candidates.iter().cloned().map(|id| (id, 1)).collect();
        let domain = PlayerPromptDomain::Distribute {
            candidates,
            total: u16::try_from(count).unwrap(),
        };
        let reply = PlayerPromptReply::Distribution { allocations };
        assert_eq!(domain.valid(), count <= MAX_PLAYER_ITEMS);
        assert_eq!(reply.valid(), count <= MAX_PLAYER_ITEMS);
        if count <= MAX_PLAYER_ITEMS {
            assert!(domain.allows(&reply));
        }
    }
}
