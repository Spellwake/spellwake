use super::*;
use serde_json::json;

#[test]
fn division_syntax_preserves_zero_but_the_offered_domain_rejects_it() {
    let a = json!({"kind":"object","handle":"first"});
    let b = json!({"kind":"object","handle":"second"});
    let domain: PlayerDomain = serde_json::from_value(json!({
        "kind":"target-list","targets":[a,b],"minimum":"2","maximum":"2",
        "targetSlots":[
            {"slotIndex":0,"minimum":1,"maximum":1,"targets":[a],"divisionTotal":"9007199254740993"},
            {"slotIndex":0,"minimum":1,"maximum":1,"targets":[b],"divisionTotal":"9007199254740993"}
        ]
    })).unwrap();
    let reply = |parts| {
        serde_json::from_value::<PlayerChoice>(json!({
            "kind":"target-list","targets":[],"slotTargets":[[a],[b]],"targetDivision":parts
        }))
        .unwrap()
    };
    let zero = reply(json!(["9007199254740993", 0]));
    assert!(zero.valid());
    assert!(!domain.allows(&zero, &[]));
    assert!(domain.allows(&reply(json!(["9007199254740992", 1])), &[]));
    assert!(!reply(json!(vec![1; crate::player_wire::MAX_PLAYER_ITEMS + 1])).valid());
}

#[test]
fn pile_size_follows_reveal_and_explicit_maximum() {
    let cards: Vec<_> = (0..12)
        .map(|i| json!({"label":"Forest","handle":format!("o-{i}")}))
        .collect();
    let mut domain: PlayerDomain = serde_json::from_value(json!({
        "kind":"library-search","mode":"divide-pile","eligible":cards,
        "inspected":vec!["Forest";12]
    }))
    .unwrap();
    assert!(domain.valid());
    let accepts = |d: &PlayerDomain, ids: Vec<usize>| {
        let choice = serde_json::from_value(json!({"kind":"objects","objects":ids.into_iter().map(|i|format!("o-{i}")).collect::<Vec<_>>()})).unwrap();
        d.allows(&choice, &[])
    };
    for mask in 0u16..4096 {
        assert!(accepts(
            &domain,
            (0..12).filter(|i| mask & (1 << i) != 0).collect()
        ));
    }
    assert!(!accepts(&domain, vec![0, 0]));
    assert!(!accepts(&domain, vec![12]));
    if let PlayerDomain::LibrarySearch { maximum, .. } = &mut domain {
        *maximum = Some(1);
    }
    assert!(!accepts(&domain, vec![1, 2]));
}

#[test]
fn battlefield_search_bounds_use_the_projected_batch_limit() {
    let cards: Vec<_> = (0..4)
        .map(|i| json!({"label":"Forest","handle":format!("o-{i}")}))
        .collect();
    let mut domain: PlayerDomain = serde_json::from_value(json!({
        "kind":"library-search","mode":"battlefield-timestamp-order",
        "eligible":cards,"inspected":vec!["Forest";4]
    }))
    .unwrap();
    let accepts = |d: &PlayerDomain, count: usize| {
        let objects: Vec<_> = (0..count).rev().map(|i| format!("o-{i}")).collect();
        let choice = serde_json::from_value(json!({"kind":"objects","objects":objects})).unwrap();
        d.allows(&choice, &[])
    };
    assert!(accepts(&domain, 2));
    assert!(!accepts(&domain, 3));
    for (limit, exact, allowed) in [
        (3, false, 0..=3),
        (3, true, 3..=3),
        (8, true, 4..=4),
        (0, true, 0..=0),
    ] {
        if let PlayerDomain::LibrarySearch {
            maximum, required, ..
        } = &mut domain
        {
            *maximum = Some(limit);
            *required = exact;
        }
        assert!(domain.valid());
        for count in 0..=4 {
            assert_eq!(accepts(&domain, count), allowed.contains(&count));
        }
    }
}

#[test]
fn competing_blockers_cannot_skip_a_satisfiable_requirement() {
    let domain:PlayerDomain = serde_json::from_value(json!({
        "kind":"blockers","atMostOneBlocker":["first"],"required":[],"requiresBlock":true,
        "choices":(["one","two"].map(|b|json!({"blocker":b,"attackers":["first"],"minimum":"0","maximum":"1"})))
    })).unwrap();
    assert!(domain.valid());
    for mask in 0..4 {
        let assignments = ["one", "two"]
            .into_iter()
            .enumerate()
            .filter(|(i, _)| mask & (1 << i) != 0)
            .map(|(_, blocker)| json!({"blocker":blocker,"attackers":["first"]}))
            .collect::<Vec<_>>();
        let choice =
            serde_json::from_value(json!({"kind":"blockers","assignments":assignments})).unwrap();
        assert_eq!(domain.allows(&choice, &[]), mask == 1 || mask == 2);
    }
}

#[test]
fn blocker_cap_is_local_to_the_attacker() {
    let domain:PlayerDomain = serde_json::from_value(json!({
        "kind":"blockers","atMostOneBlocker":["first"],"required":[],
        "choices":(["one","two"].map(|b|json!({"blocker":b,"attackers":["first","other"],"minimum":"0","maximum":"1"})))
    })).unwrap();
    assert!(domain.valid());
    for (a, b, allowed) in [
        ("first", "first", false),
        ("first", "other", true),
        ("other", "other", true),
    ] {
        let choice = serde_json::from_value(json!({"kind":"blockers","assignments":[
            {"blocker":"one","attackers":[a]},{"blocker":"two","attackers":[b]}
        ]}))
        .unwrap();
        assert_eq!(domain.allows(&choice, &[]), allowed);
    }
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
