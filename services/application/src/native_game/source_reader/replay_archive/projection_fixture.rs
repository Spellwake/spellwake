//! Explicitly synthetic validated projections for closure/composer mechanics only.
//! No native execution, accepted SQL provenance or participant authority is qualified.
use super::*;
use serde_json::Value;

pub(in crate::native_game::source_reader) fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

/// Two validated full-disclosure snapshots with all six libraries revealed
/// and distinct opaque handles at each cut. No native authority is implied.
pub(in crate::native_game::source_reader) fn six_decks()
-> ([ArchivedProjection; 2], CreatureTypeVocabulary) {
    let (base, vocabulary) = inputs(2, None);
    let roster: Vec<_> = (3..9).map(id).collect();
    let projections = std::array::from_fn(|cut| {
        let mut snapshot = serde_json::to_value(base[cut].snapshot()).unwrap();
        let mut card = snapshot["visibleObjects"][1].clone();
        card["identity"]["characteristics"]["rulesText"] = json!("Printed card text. ".repeat(15));
        let mut players = Vec::new();
        let mut objects = Vec::new();
        let mut handles = Vec::new();
        let mut zones = Vec::new();
        for seat in &roster {
            let mut player = snapshot["players"][1].clone();
            player["seatId"] = json!(seat);
            player["handCount"] = json!("0");
            player["libraryCount"] = json!("100");
            players.push(player);
            for kind in ["library", "hand", "graveyard"] {
                let zone = format!("{kind}-{seat}");
                let mut cards = Vec::new();
                if kind == "library" {
                    for index in 0..100 {
                        let handle = format!("o{cut}-{seat}-{index:02}");
                        card["ownerSeatId"] = json!(seat);
                        card["handle"] = json!(handle);
                        card["zone"] = json!(zone);
                        objects.push(card.clone());
                        cards.push(handle.clone());
                        handles.push(handle);
                    }
                }
                zones.push(json!({"visibility":"visible","handle":zone,"zoneType":kind,
                    "ownerSeatId":seat,"objects":cards,"orderKnown":false}));
            }
        }
        for kind in ["battlefield", "stack", "exile", "command"] {
            zones.push(json!({"visibility":"visible","handle":kind,"zoneType":kind,
                "ownerSeatId":null,"objects":[],"orderKnown":false}));
        }
        snapshot["stack"] = json!([]);
        snapshot["players"] = Value::Array(players);
        snapshot["zones"] = Value::Array(zones);
        snapshot["visibleObjects"] = Value::Array(objects);
        crate::decode_wire_object(&serde_json::to_vec(&json!({
            "snapshot":snapshot,"roster":roster,"visibleObjects":handles,"knownIdentities":handles,
            "orderedZones":[],"abilityBindings":[],"fullDisclosure":true,"vocabularyId":vocabulary.id()
        })).unwrap()).unwrap()
    });
    (projections, vocabulary)
}

pub(in crate::native_game::source_reader) fn inputs(
    count: u64,
    life_digits: Option<usize>,
) -> (Vec<ArchivedCut>, CreatureTypeVocabulary) {
    let corpus: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../packages/application-contracts/fixtures/player-wire.json"
    )))
    .unwrap();
    let case = corpus["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|case| case["name"] == "view-turn-before-first-step")
        .unwrap();
    assert_eq!(case["valid"], true);
    let snapshot: Value = serde_json::from_str(case["wire"].as_str().unwrap()).unwrap();
    let context = &case["context"];
    let vocabulary = CreatureTypeVocabulary::new(
        "synthetic-loaded-cut-controls".into(),
        [0; 32],
        vec!["Human".into()],
    )
    .unwrap();
    let cuts = (0_u64..count).map(|sequence| {
        let mut snapshot = snapshot.clone();
        if let Some(digits) = life_digits {
            assert!(digits >= 2);
            snapshot["players"][0]["life"] = json!(format!("1{}{}", "0".repeat(digits - 2), sequence % 10));
        }
        // Raw sequence and accepted revision remain separate wire domains.
        snapshot["throughEventSequence"] = json!(sequence.to_string());
        snapshot["basis"]["revision"] = json!((sequence * 3).to_string());
        let encoded: ArchivedProjection = crate::decode_wire_object(&serde_json::to_vec(&json!({
            "snapshot":snapshot,"roster":context["roster"],"visibleObjects":context["visibleObjects"],
            "knownIdentities":context["knownIdentities"],"orderedZones":context["orderedZones"],
            "abilityBindings":context["abilityBindings"],"fullDisclosure":false,"vocabularyId":vocabulary.id()
        })).unwrap()).unwrap();
        let projection = encoded.restore();
        let snapshot = projection.snapshot();
        snapshot.validate(&projection.facts(&vocabulary).unwrap()).unwrap();
        let artifact = |role, label: &str| NativeArtifactRef::for_bytes(snapshot.basis.game_id, snapshot.basis.context_id, role, format!("{label}-{sequence}").as_bytes()).unwrap();
        ArchivedCut {
            view_receipt_id:id(1000 + u128::from(sequence)), event_id:id(2000 + u128::from(sequence)),
            event_ref:artifact(NativeArtifactRole::Event,"event"), state_ref:artifact(NativeArtifactRole::State,"state"),
            checkpoint_id:id(3000 + u128::from(sequence)),creator_receipt_id:id(4000 + u128::from(sequence)),terminal:None,projection,
            forward_movements: None,
        }
    }).collect();
    (cuts, vocabulary)
}
