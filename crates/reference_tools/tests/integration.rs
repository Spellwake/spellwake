#![forbid(unsafe_code)]
#![allow(clippy::duplicate_mod)]
//! Consolidated integration test harness.
//!
//! Grouping top-level `tests/*.rs` suites into a single test binary avoids
//! compiling and linking dozens of redundant standalone executables while
//! preserving every test module and path-relative fixture.

#[path = "cli.rs"]
mod cli;
#[path = "current10_applicability_bytes.rs"]
mod current10_applicability_bytes;
#[path = "current_epoch.rs"]
mod current_epoch;
#[path = "interaction_games.rs"]
mod interaction_games;
#[path = "legacy_finite_normalization.rs"]
mod legacy_finite_normalization;
#[path = "library_top_opening.rs"]
mod library_top_opening;
#[path = "library_top_prepared_eight.rs"]
mod library_top_prepared_eight;
#[path = "mandatory_games.rs"]
mod mandatory_games;
#[path = "native_registry.rs"]
mod native_registry;
#[path = "optional_source_programs.rs"]
mod optional_source_programs;
#[path = "ordinary_games.rs"]
mod ordinary_games;
#[path = "predecessor_api.rs"]
mod predecessor_api;
#[path = "resolution_selection_cases.rs"]
mod resolution_selection_cases;
#[path = "resolution_selection_natural_prefixes.rs"]
mod resolution_selection_natural_prefixes;
#[path = "resolution_selection_natural_source_programs.rs"]
mod resolution_selection_natural_source_programs;
#[path = "resolution_selection_source_programs.rs"]
mod resolution_selection_source_programs;
#[path = "teaching_decks.rs"]
mod teaching_decks;
#[path = "trigger_frame_view.rs"]
mod trigger_frame_view;
#[path = "vocabulary_input.rs"]
mod vocabulary_input;

#[test]
fn all_integration_test_files_are_registered() {
    let tests_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let registered: std::collections::BTreeSet<&str> = [
        "cli.rs",
        "current10_applicability_bytes.rs",
        "current_epoch.rs",
        "integration.rs",
        "interaction_games.rs",
        "legacy_finite_normalization.rs",
        "library_top_opening.rs",
        "library_top_prepared_eight.rs",
        "mandatory_games.rs",
        "native_registry.rs",
        "optional_source_programs.rs",
        "ordinary_games.rs",
        "predecessor_api.rs",
        "resolution_selection_cases.rs",
        "resolution_selection_natural_prefixes.rs",
        "resolution_selection_natural_source_programs.rs",
        "resolution_selection_source_programs.rs",
        "teaching_decks.rs",
        "trigger_frame_view.rs",
        "vocabulary_input.rs",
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
