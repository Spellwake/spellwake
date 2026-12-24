#![forbid(unsafe_code)]
#![allow(clippy::duplicate_mod)]
//! Consolidated integration test harness.
//!
//! Grouping top-level `tests/*.rs` suites into a single test binary avoids
//! compiling and linking dozens of redundant standalone executables while
//! preserving every test module and path-relative fixture.

#[path = "api_wire_contracts.rs"]
mod api_wire_contracts;
#[path = "catalogue_source.rs"]
mod catalogue_source;
#[path = "cube_import.rs"]
mod cube_import;
#[path = "member_history_replay.rs"]
mod member_history_replay;
#[path = "player_wire_contracts.rs"]
mod player_wire_contracts;
#[path = "policy.rs"]
mod policy;
#[path = "price_source.rs"]
mod price_source;
#[path = "qualified_intent_contracts.rs"]
mod qualified_intent_contracts;
#[path = "stripe_webhooks.rs"]
mod stripe_webhooks;
#[path = "username_moderation.rs"]
mod username_moderation;

#[test]
fn all_integration_test_files_are_registered() {
    let tests_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let registered: std::collections::BTreeSet<&str> = [
        "api_wire_contracts.rs",
        "catalogue_source.rs",
        "cube_import.rs",
        "database.rs",
        "formats.rs",
        "integration.rs",
        "member_history_replay.rs",
        "player_wire_contracts.rs",
        "policy.rs",
        "price_source.rs",
        "qualified_intent_contracts.rs",
        "stripe_webhooks.rs",
        "username_moderation.rs",
    ]
    .into_iter()
    .collect();
    let mut unregistered = Vec::new();
    for entry in std::fs::read_dir(&tests_dir).expect("read tests directory") {
        let path = entry.expect("read tests dir entry").path();
        if path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("rs") {
            let name = path
                .file_name()
                .expect("file name")
                .to_string_lossy()
                .into_owned();
            if !registered.contains(name.as_str()) {
                unregistered.push(name);
            }
        }
    }
    unregistered.sort();
    assert!(
        unregistered.is_empty(),
        "Unregistered top-level integration test files in {} (add to tests/integration.rs or Cargo.toml [[test]]): {:?}",
        tests_dir.display(),
        unregistered,
    );
}
