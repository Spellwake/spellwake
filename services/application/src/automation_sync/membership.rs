//! Snapshots use Oracle IDs or set codes as identities. Labels are presentation only.
use super::{BackendClient, fetch_json, rpc_with_retry, visit_scryfall_search};
use chrono::{DateTime, NaiveDate, NaiveDateTime, Utc};
use reqwest::blocking::Client;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use uuid::Uuid;

type Members = BTreeMap<String, String>;

pub(super) fn publish(
    backend: &BackendClient,
    format: &str,
    members: &Members,
    exited: &[String],
    observed_at: DateTime<Utc>,
) -> Result<(), String> {
    let _: bool = rpc_with_retry(
        backend,
        "publish_format_membership",
        &json!({
            "p_format": format,
            "p_members": members,
            "p_exited": exited,
            "p_observed_at": observed_at,
        }),
        "rpc_format_membership_failed",
    )?;
    Ok(())
}

fn add_game_changer(cards: &mut Members, card: &Value) -> Result<(), String> {
    let id = card["oracle_id"]
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
        .filter(|id| !id.is_nil())
        .ok_or("game_changer_invalid_oracle_id")?;
    let name = card["name"]
        .as_str()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .ok_or("game_changer_missing_name")?;
    let key = id.to_string();
    if card["game_changer"] != true || cards.contains_key(&key) {
        return Err("game_changer_inconsistent_search".to_owned());
    }
    cards.insert(key, name.to_owned());
    Ok(())
}

pub(super) fn sync_game_changers(
    client: &Client,
    backend: &BackendClient,
) -> Result<Members, String> {
    let observed_at = Utc::now();
    let mut cards = Members::new();
    visit_scryfall_search(client, "is:gamechanger", |card| {
        add_game_changer(&mut cards, card)
    })?;
    publish(backend, "commander", &cards, &[], observed_at)?;
    Ok(cards)
}

// What's in Standard v6 supplies calendar dates as local midnight without an
// offset. Treat them as UTC calendar days. Never turn a rough quarter into a date.
fn exact(value: &Value) -> Result<Option<NaiveDate>, String> {
    match value.get("exact") {
        Some(Value::Null) => Ok(None),
        Some(Value::String(raw)) => raw
            .parse::<NaiveDateTime>()
            .map(|dt| Some(dt.date()))
            .map_err(|_| "standard_invalid_date".to_owned()),
        _ => Err("standard_missing_date".to_owned()),
    }
}

fn standard_membership(source: &Value, today: NaiveDate) -> Result<(Members, Vec<String>), String> {
    if source["deprecated"] != false {
        return Err("standard_calendar_version".to_owned());
    }
    let mut active = Members::new();
    let mut exited = Vec::new();
    for set in source["sets"].as_array().ok_or("standard_missing_sets")? {
        let Some(start) = exact(&set["enterDate"])? else {
            continue;
        };
        if start > today {
            continue;
        }
        let code = set["code"]
            .as_str()
            .ok_or("standard_missing_code")?
            .to_ascii_uppercase();
        if !(2..=8).contains(&code.len())
            || !code.bytes().all(|b| b.is_ascii_alphanumeric())
            || active.contains_key(&code)
            || exited.contains(&code)
        {
            return Err("standard_invalid_code".to_owned());
        }
        match exact(&set["exitDate"])? {
            Some(end) if end <= start => return Err("standard_invalid_window".to_owned()),
            Some(end) if end <= today => exited.push(code),
            _ => {
                let name = set["name"]
                    .as_str()
                    .filter(|n| !n.trim().is_empty())
                    .ok_or("standard_missing_name")?;
                active.insert(code, name.to_owned());
            }
        }
    }
    if active.is_empty() {
        return Err("standard_empty_calendar".to_owned());
    }
    Ok((active, exited))
}

pub(super) fn sync_standard(client: &Client, backend: &BackendClient) -> Result<(), String> {
    let observed_at = Utc::now();
    let source = fetch_json(client, "https://whatsinstandard.com/api/v6/standard.json")?;
    let (active, exited) = standard_membership(&source, observed_at.date_naive())?;
    publish(backend, "standard", &active, &exited, observed_at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_uses_exact_boundaries_and_ignores_future_placeholders() {
        let calendar = json!({"deprecated":false, "sets":[
            {"code":"abc","name":"First","enterDate":{"exact":"2024-01-01T00:00:00"},
             "exitDate":{"exact":"2027-02-05T00:00:00"}},
            {"code":"def","name":"Second","enterDate":{"exact":"2025-01-01T00:00:00"},
             "exitDate":{"exact":null,"rough":"Q1 2027"}},
            {"code":"ghi","name":"Third","enterDate":{"exact":"2027-02-05T00:00:00"},
             "exitDate":{"exact":null}},
            {"code":null,"enterDate":{"exact":null}}
        ]});
        let before = standard_membership(&calendar, "2027-02-04".parse().unwrap()).unwrap();
        let after = standard_membership(&calendar, "2027-02-05".parse().unwrap()).unwrap();
        assert!(before.1.is_empty());
        assert_eq!(before.0["ABC"], "First");
        assert!(!before.0.contains_key("GHI"));
        assert_eq!(after.1, ["ABC"]);
        assert_eq!(after.0["DEF"], "Second");
        assert_eq!(after.0["GHI"], "Third");
        assert_eq!(before.0.len(), after.0.len());
        let mut broken = calendar;
        broken["sets"][0]["exitDate"]["exact"] = json!("Q1 2027");
        assert!(standard_membership(&broken, "2027-02-05".parse().unwrap()).is_err());
    }

    #[test]
    fn oracle_membership_is_stable_across_renames_and_rejects_duplicate_printings() {
        let mut cards = Members::new();
        let mut card = json!({"oracle_id":Uuid::new_v4(),"name":"First","game_changer":true});
        add_game_changer(&mut cards, &card).unwrap();
        card["name"] = json!("Renamed");
        assert!(add_game_changer(&mut cards, &card).is_err());
        card["oracle_id"] = json!(null);
        assert!(add_game_changer(&mut cards, &card).is_err());
    }
}
