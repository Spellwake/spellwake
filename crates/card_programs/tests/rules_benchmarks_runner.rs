//! Live `GameState` declarative Rules Engine benchmark executor.
//!
//! Loads declarative MTG interaction benchmark specs from
//! `tests/domains/rules-engine/benchmarks/**/*.benchmark.json`, compiles every referenced
//! card through the real `compile_custom_card` Stage 1 + Stage 2 pipeline using the pinned
//! Scryfall face catalog (`benchmark-oracle-faces.json`), executes each scenario's steps via
//! real `GameCommand`s against `spellwake_engine::game::GameState`, and evaluates every
//! checkpoint assertion honestly against live engine state.

#[path = "../../../crates/engine/test_support/creature_vocabulary.rs"]
mod test_vocabulary;

mod rules_benchmarks;

#[test]
fn passing_declarative_benchmarks_pass_live_engine() {
    rules_benchmarks::sharding::run_passing_declarative_benchmarks_sharded();
}

#[test]
#[ignore = "run full declarative benchmark audit in parallel"]
fn audit_all_declarative_benchmarks() {
    rules_benchmarks::sharding::run_audit_all_declarative_benchmarks();
}

#[test]
#[ignore = "Explicit draft qualification gate; invoke with SPELLWAKE_QUALIFY_BENCHMARKS=<comma_separated_prefixes_or_ALL>"]
fn qualify_selected_benchmarks_strict() {
    rules_benchmarks::sharding::run_qualify_selected_benchmarks_strict();
}

#[test]
fn negative_control_mutated_assertions_fail_live_runner() {
    rules_benchmarks::tests::negative_control_mutated_assertions_fail_live_runner();
}

#[test]
fn cr_616_1_kalitas_and_rest_in_peace_competing_zone_replacement_selection() {
    rules_benchmarks::tests::cr_616_1_kalitas_and_rest_in_peace_competing_zone_replacement_selection();
}

#[test]
fn cr_702_62a_leyline_of_anticipation_enables_instant_speed_suspend() {
    rules_benchmarks::tests::cr_702_62a_leyline_of_anticipation_enables_instant_speed_suspend();
}

#[test]
fn cr_608_2m_resolving_spell_exiled_by_rest_in_peace() {
    rules_benchmarks::tests::cr_608_2m_resolving_spell_exiled_by_rest_in_peace();
}

#[test]
fn cr_616_1_zone_op_destroy_with_regeneration_and_competing_zone_replacement() {
    rules_benchmarks::tests::cr_616_1_zone_op_destroy_with_regeneration_and_competing_zone_replacement();
}

#[test]
fn cr_616_1_resolving_spell_with_competing_graveyard_replacements_prompts_selection() {
    rules_benchmarks::tests::cr_616_1_resolving_spell_with_competing_graveyard_replacements_prompts_selection();
}

#[test]
fn negative_control_seven_new_assertions_and_game_result_reject_mutations() {
    rules_benchmarks::tests::negative_control_seven_new_assertions_and_game_result_reject_mutations(
    );
}

#[test]
fn strict_mode_prose_stripping_produces_identical_game_state_and_inline_cache_isolates_payloads() {
    rules_benchmarks::tests::strict_mode_prose_stripping_produces_identical_game_state_and_inline_cache_isolates_payloads();
}

#[test]
fn cr_608_2h_trigger_lki_uses_departure_characteristics_for_etb_copy_and_color_change() {
    rules_benchmarks::tests::cr_608_2h_trigger_lki_uses_departure_characteristics_for_etb_copy_and_color_change();
}

#[test]
fn pack_lpt_sharding_is_deterministic_disjoint_complete_and_balanced() {
    rules_benchmarks::tests::pack_lpt_sharding_is_deterministic_disjoint_complete_and_balanced();
}

#[test]
fn strict_mode_rejects_malformed_operands_and_funded_taxed_illegal_attack() {
    rules_benchmarks::tests::strict_mode_rejects_malformed_operands_and_funded_taxed_illegal_attack(
    );
}
