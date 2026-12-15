//! Developer & AI-agent CLI to inspect currently unsupported (`stage2_playable = false`)
//! cards, re-evaluate cards/sets locally against the current Oracle parser + rules engine,
//! and optionally apply newly fixed cards back to Postgres immediately.
//!
//! Usage:
//!   cargo run --locked --manifest-path services/application/Cargo.toml --bin recheck_card_support -- --card "Lightning Bolt"
//!   cargo run --locked --manifest-path services/application/Cargo.toml --bin recheck_card_support -- --set ecl
//!   cargo run --locked --manifest-path services/application/Cargo.toml --bin recheck_card_support -- --list
//!   cargo run --locked --manifest-path services/application/Cargo.toml --bin recheck_card_support -- --all-unsupported [--apply]

use serde_json::{Value, json};
use spellwake_application::{
    automation_sync::{
        evaluate_scryfall_cards_on_compiler_thread, stream_scryfall_default_cards,
        sync_scryfall_catalog_with_lease,
    },
    backend::{BackendClient, BackendConfig},
};
use std::collections::BTreeSet;
use std::env;
use std::time::Duration;

fn usage() {
    eprintln!(
        "Usage: recheck_card_support [OPTIONS]\n\
         \n\
         Modes:\n\
           --list                  List cards currently gated off (stage2_playable = false) in Postgres\n\
           --card <NAME>           Fetch & test a specific card by exact name from Scryfall (repeatable)\n\
           --set <CODE>            Fetch & test all collectible cards in a Scryfall set code (repeatable)\n\
           --all-unsupported       Re-evaluate every stage2_playable = false card in Postgres\n\
           --sync-catalog          Run the full streaming Scryfall catalog sync against Postgres\n\
         \n\
         Options:\n\
           --apply                 Write updated stage1/stage2 status back to Postgres immediately\n\
           --limit <N>             Max unsupported cards to list/recheck (default 500, max 5000)\n\
           -h, --help              Show this help\n\
         \n\
         Postgres env vars (required for --list, --all-unsupported, or --apply):\n\
           SPELLWAKE_SUPABASE_URL, SPELLWAKE_SUPABASE_SECRET_KEY"
    );
}

fn diagnose_backend_config(url: &str, key: &str) -> String {
    let mut reasons = Vec::new();
    match reqwest::Url::parse(url) {
        Err(_) => reasons.push("SPELLWAKE_SUPABASE_URL is not a valid URL"),
        Ok(parsed) => {
            let loopback = matches!(
                parsed.host_str(),
                Some("127.0.0.1" | "[::1]" | "::1" | "localhost")
            );
            if !(parsed.scheme() == "https" || (parsed.scheme() == "http" && loopback)) {
                reasons.push("SPELLWAKE_SUPABASE_URL must use https (or http for loopback)");
            }
            if parsed.host_str().is_none()
                || !parsed.username().is_empty()
                || parsed.password().is_some()
                || parsed.query().is_some()
                || parsed.fragment().is_some()
                || parsed.path() != "/"
            {
                reasons.push("SPELLWAKE_SUPABASE_URL must be a bare origin with no path, credentials, query, or fragment");
            }
        }
    }
    if !key.starts_with("sb_secret_") {
        reasons.push("SPELLWAKE_SUPABASE_SECRET_KEY must start with 'sb_secret_'");
    } else if !(16..=512).contains(&key.len()) {
        reasons.push("SPELLWAKE_SUPABASE_SECRET_KEY length must be 16..=512 bytes");
    } else if reqwest::header::HeaderValue::from_str(key).is_err() {
        reasons.push("SPELLWAKE_SUPABASE_SECRET_KEY contains invalid HTTP header bytes");
    }
    if reasons.is_empty() {
        "private backend configuration is invalid".to_owned()
    } else {
        reasons.join("; ")
    }
}

fn backend_from_env() -> Result<BackendClient, String> {
    let raw_url = env::var("SPELLWAKE_SUPABASE_URL")
        .map_err(|_| "SPELLWAKE_SUPABASE_URL is required for Postgres operations".to_owned())?;
    let raw_key = env::var("SPELLWAKE_SUPABASE_SECRET_KEY").map_err(|_| {
        "SPELLWAKE_SUPABASE_SECRET_KEY is required for Postgres operations".to_owned()
    })?;
    let url = raw_url.trim();
    let key = raw_key.trim();
    let cfg = BackendConfig::new(url, key).map_err(|e| {
        format!(
            "invalid backend config: {e} ({})",
            diagnose_backend_config(url, key)
        )
    })?;
    BackendClient::new(
        cfg,
        "spellwake-recheck-card-support",
        Duration::from_secs(60),
    )
    .map_err(|e| format!("backend client init failed: {e}"))
}

fn http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(60))
        .user_agent("SpellwakeRecheckSupport/1.0 (+https://spellwake.com)")
        .build()
        .map_err(|e| format!("http client init failed: {e}"))
}

fn fetch_card_by_name(client: &reqwest::blocking::Client, name: &str) -> Result<Value, String> {
    let resp = client
        .get("https://api.scryfall.com/cards/named")
        .query(&[("exact", name)])
        .header("Accept", "application/json")
        .send()
        .map_err(|e| format!("failed to fetch '{name}' from Scryfall: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!(
            "Scryfall returned HTTP {} for '{name}'",
            resp.status().as_u16()
        ));
    }
    resp.json::<Value>()
        .map_err(|e| format!("failed to decode Scryfall JSON for '{name}': {e}"))
}

fn main() {
    if let Err(err) = run() {
        eprintln!("error: {err}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let mut list_only = false;
    let mut all_unsupported = false;
    let mut sync_catalog = false;
    let mut apply = false;
    let mut limit: i64 = 500;
    let mut card_names: Vec<String> = Vec::new();
    let mut set_codes: Vec<String> = Vec::new();

    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                usage();
                return Ok(());
            }
            "--list" => list_only = true,
            "--all-unsupported" => all_unsupported = true,
            "--sync-catalog" => sync_catalog = true,
            "--apply" => apply = true,
            "--limit" => {
                let raw = args
                    .next()
                    .ok_or_else(|| "--limit requires an integer".to_owned())?;
                limit = raw
                    .parse::<i64>()
                    .map_err(|_| format!("invalid --limit: {raw}"))?;
            }
            "--card" => {
                let name = args
                    .next()
                    .ok_or_else(|| "--card requires a card name".to_owned())?;
                card_names.push(name);
            }
            "--set" => {
                let code = args
                    .next()
                    .ok_or_else(|| "--set requires a set code".to_owned())?;
                set_codes.push(code.to_ascii_lowercase());
            }
            other => {
                usage();
                return Err(format!("unknown argument: {other}"));
            }
        }
    }

    if !list_only
        && !all_unsupported
        && !sync_catalog
        && card_names.is_empty()
        && set_codes.is_empty()
    {
        usage();
        return Err(
            "specify at least one of --list, --card, --set, --all-unsupported, or --sync-catalog"
                .to_owned(),
        );
    }

    if sync_catalog {
        let backend = backend_from_env()?;
        let owner = env::var("SPELLWAKE_SYNC_OWNER")
            .unwrap_or_else(|_| "recheck-card-support-cli".to_owned());
        let revision = sync_scryfall_catalog_with_lease(&backend, &owner)?;
        println!("Scryfall catalog sync complete: {revision}");
        return Ok(());
    }

    if list_only {
        let backend = backend_from_env()?;
        let rows: Value = backend
            .rpc(
                "read_unsupported_card_definitions",
                &json!({ "p_limit": limit }),
            )
            .map_err(|e| format!("read_unsupported_card_definitions failed: {e}"))?;
        let items = rows.as_array().cloned().unwrap_or_default();
        println!(
            "Unsupported cards in Postgres (stage2_playable = false): {}",
            items.len()
        );
        for row in &items {
            let name = row.get("name").and_then(Value::as_str).unwrap_or("?");
            let s1 = row
                .get("stage1Parsed")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let rev = row
                .get("compilerRevision")
                .and_then(Value::as_str)
                .unwrap_or("-");
            println!("  - {name}  (stage1={s1}, stage2=false, revision={rev})");
        }
        return Ok(());
    }

    let client = http_client()?;
    let mut cards_to_eval: Vec<Value> = Vec::new();
    let mut previously_unsupported_oracles: BTreeSet<String> = BTreeSet::new();

    if !card_names.is_empty() {
        for name in &card_names {
            cards_to_eval.push(fetch_card_by_name(&client, name)?);
        }
    }

    if !set_codes.is_empty() || all_unsupported {
        let mut target_oracles: BTreeSet<String> = BTreeSet::new();
        if all_unsupported {
            let backend = backend_from_env()?;
            let rows: Value = backend
                .rpc(
                    "read_unsupported_card_definitions",
                    &json!({ "p_limit": limit }),
                )
                .map_err(|e| format!("read_unsupported_card_definitions failed: {e}"))?;
            for row in rows.as_array().into_iter().flatten() {
                if let Some(oracle_ref) = row.get("oracleRef").and_then(Value::as_str) {
                    let id = oracle_ref
                        .strip_prefix("scryfall:oracle:")
                        .unwrap_or(oracle_ref)
                        .to_owned();
                    target_oracles.insert(id.clone());
                    previously_unsupported_oracles.insert(id);
                }
            }
            if target_oracles.is_empty() && set_codes.is_empty() {
                println!("No unsupported cards found in Postgres.");
                return Ok(());
            }
        }

        let target_sets: BTreeSet<String> = set_codes.into_iter().collect();
        eprintln!("Streaming Scryfall default-cards bulk archive...");
        stream_scryfall_default_cards(&client, |raw| {
            let set_hit = raw
                .get("set")
                .and_then(Value::as_str)
                .is_some_and(|s| target_sets.contains(&s.to_ascii_lowercase()));
            let oracle_hit = raw
                .get("oracle_id")
                .and_then(Value::as_str)
                .is_some_and(|o| target_oracles.contains(o));
            if set_hit || oracle_hit {
                cards_to_eval.push(raw);
            }
            Ok(())
        })?;
    }

    let batch = evaluate_scryfall_cards_on_compiler_thread(cards_to_eval)?;
    println!(
        "Evaluated {} collectible card(s): {} PASS (playable), {} FAIL (gated off)",
        batch.definitions.len(),
        batch.supported_count,
        batch.unsupported_count
    );

    for def in &batch.definitions {
        let name = def.get("name").and_then(Value::as_str).unwrap_or("?");
        let oracle_ref = def.get("oracleRef").and_then(Value::as_str).unwrap_or("");
        let oracle_id = oracle_ref
            .strip_prefix("scryfall:oracle:")
            .unwrap_or(oracle_ref);
        let s1 = def
            .get("stage1Parsed")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let s2 = def
            .get("stage2Playable")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if s2 {
            let tag = if previously_unsupported_oracles.contains(oracle_id) {
                "FLIPPED TO PLAYABLE"
            } else {
                "PASS"
            };
            println!("  [{tag}] {name}  (stage1={s1}, stage2=true)");
        }
    }
    for (_, name, s1, reason) in &batch.blockers {
        println!(
            "  [FAIL] {name}  (stage1={s1}, stage2=false, reason={})",
            reason.as_deref().unwrap_or("unknown")
        );
    }

    if apply {
        let backend = backend_from_env()?;
        for chunk in batch.definitions.chunks(200) {
            let _: Value = backend
                .rpc(
                    "upsert_dynamic_catalogue_cards",
                    &json!({ "p_definitions": chunk, "p_printings": [] }),
                )
                .map_err(|e| format!("upsert_dynamic_catalogue_cards (defs) failed: {e}"))?;
        }
        for chunk in batch.printings.chunks(500) {
            let _: Value = backend
                .rpc(
                    "upsert_dynamic_catalogue_cards",
                    &json!({ "p_definitions": [], "p_printings": chunk }),
                )
                .map_err(|e| format!("upsert_dynamic_catalogue_cards (printings) failed: {e}"))?;
        }
        println!(
            "Applied {} definition(s) and {} printing(s) to Postgres.",
            batch.definitions.len(),
            batch.printings.len()
        );
    } else if batch.supported_count > 0 {
        println!(
            "Dry run complete. Re-run with --apply to write updated status to Postgres immediately."
        );
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::diagnose_backend_config;

    #[test]
    fn diagnose_backend_config_reports_structural_reason_without_leaking_values() {
        let msg = diagnose_backend_config(
            "https://project.supabase.co/rest/v1",
            "eyJ_legacy_jwt_secret_value",
        );
        assert!(msg.contains("bare origin"));
        assert!(msg.contains("sb_secret_"));
        assert!(!msg.contains("project.supabase.co"));
        assert!(!msg.contains("eyJ_legacy_jwt_secret_value"));
    }
}
