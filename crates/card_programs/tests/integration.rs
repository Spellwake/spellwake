#![forbid(unsafe_code)]
#![allow(clippy::duplicate_mod)]
//! Consolidated integration test harness.
//!
//! Grouping top-level `tests/*.rs` suites into a single test binary avoids
//! compiling and linking dozens of redundant standalone executables while
//! preserving every test module and path-relative fixture.

#[path = "aura_lki_and_selectors.rs"]
mod aura_lki_and_selectors;
#[path = "batch_combat.rs"]
mod batch_combat;
#[path = "cast_copy_recover_morbid_pt.rs"]
mod cast_copy_recover_morbid_pt;
#[path = "class_max_speed_exhaust_endure.rs"]
mod class_max_speed_exhaust_endure;
#[path = "clean_slate_wave_primitives.rs"]
mod clean_slate_wave_primitives;
#[path = "cli.rs"]
mod cli;
#[path = "custom_card_audit_fixes.rs"]
mod custom_card_audit_fixes;
#[path = "custom_card_author_stress.rs"]
mod custom_card_author_stress;
#[path = "cycle_discard_and_madness.rs"]
mod cycle_discard_and_madness;
#[path = "day_night_zones_and_eminence.rs"]
mod day_night_zones_and_eminence;
#[path = "dfc_back_face_color_indicator.rs"]
mod dfc_back_face_color_indicator;
#[path = "forecast_and_defiler_discounts.rs"]
mod forecast_and_defiler_discounts;
#[path = "forge_differential_batch.rs"]
mod forge_differential_batch;
#[path = "graveyard_target_and_exile_replacement.rs"]
mod graveyard_target_and_exile_replacement;
#[path = "hardening_audit_regressions.rs"]
mod hardening_audit_regressions;
#[path = "incubator_transform_noop.rs"]
mod incubator_transform_noop;
#[path = "lki_dies_kicker_case_solve.rs"]
mod lki_dies_kicker_case_solve;
#[path = "metagame_soak_and_combos.rs"]
mod metagame_soak_and_combos;
#[path = "modal_multitarget_regression.rs"]
mod modal_multitarget_regression;
#[path = "multiplayer_commander_2hg_soak.rs"]
mod multiplayer_commander_2hg_soak;
#[path = "one_or_more_grouping.rs"]
mod one_or_more_grouping;
#[path = "phase1_stage2_closure.rs"]
mod phase1_stage2_closure;
#[path = "phase3_stage3_burndown.rs"]
mod phase3_stage3_burndown;
#[path = "phase4_layers_and_replacements.rs"]
mod phase4_layers_and_replacements;
#[path = "phase4_soak_fuzz.rs"]
mod phase4_soak_fuzz;
#[path = "phase5_reaudit_fixes.rs"]
mod phase5_reaudit_fixes;
#[path = "phase6_systemic_burndown.rs"]
mod phase6_systemic_burndown;
#[path = "registry.rs"]
mod registry;
#[path = "remove_all_counters_cost.rs"]
mod remove_all_counters_cost;
#[path = "rules_breaker_interaction_matrix.rs"]
mod rules_breaker_interaction_matrix;
#[path = "semantic_metamorphic_oracles.rs"]
mod semantic_metamorphic_oracles;
#[path = "shared_team_turns.rs"]
mod shared_team_turns;
#[path = "spell_cast_trigger_mv_and_color.rs"]
mod spell_cast_trigger_mv_and_color;
#[path = "stage2_lane1_layouts_meta.rs"]
mod stage2_lane1_layouts_meta;
#[path = "stage2_lane2_keywords_coop.rs"]
mod stage2_lane2_keywords_coop;
#[path = "stage2_lane3_blackborder_closure.rs"]
mod stage2_lane3_blackborder_closure;
#[path = "stage2_lane4_filters_values.rs"]
mod stage2_lane4_filters_values;
#[path = "stage2_lane5_statics_triggers_costs.rs"]
mod stage2_lane5_statics_triggers_costs;
#[path = "stage2_lane6_effects_honor_system.rs"]
mod stage2_lane6_effects_honor_system;
#[path = "stage2_r2_lane1_bucket_closures.rs"]
mod stage2_r2_lane1_bucket_closures;
#[path = "stage2_r2_lane2_keywords_mana_meta.rs"]
mod stage2_r2_lane2_keywords_mana_meta;
#[path = "stage2_r2_lane3_filters_preds.rs"]
mod stage2_r2_lane3_filters_preds;
#[path = "stage2_r2_lane4_conds_dierolls_words.rs"]
mod stage2_r2_lane4_conds_dierolls_words;
#[path = "stage2_r2_lane5_statics_repl_trig_cost.rs"]
mod stage2_r2_lane5_statics_repl_trig_cost;
#[path = "stage2_r2_lane6_effects_honor_tail.rs"]
mod stage2_r2_lane6_effects_honor_tail;
#[path = "stage2_r3_lane1_effects.rs"]
mod stage2_r3_lane1_effects;
#[path = "stage2_r3_lane2_filters_conditions.rs"]
mod stage2_r3_lane2_filters_conditions;
#[path = "stage2_r3_lane3_values_tokens_zones.rs"]
mod stage2_r3_lane3_values_tokens_zones;
#[path = "stage2_r3_lane4_statics_replacements_triggers.rs"]
mod stage2_r3_lane4_statics_replacements_triggers;
#[path = "stage2_r3_lane5_keywords_costs_validate.rs"]
mod stage2_r3_lane5_keywords_costs_validate;
#[path = "stage2_r3_lane6_meta_ast.rs"]
mod stage2_r3_lane6_meta_ast;
#[path = "stage2_r4_lane1_wave5_a.rs"]
mod stage2_r4_lane1_wave5_a;
#[path = "stage2_r4_lane2_wave5_b.rs"]
mod stage2_r4_lane2_wave5_b;
#[path = "stage2_r4_lane3_wave5_c.rs"]
mod stage2_r4_lane3_wave5_c;
#[path = "stage2_r4_lane4_filters_subjects.rs"]
mod stage2_r4_lane4_filters_subjects;
#[path = "stage2_r4_lane5_keywords_costs_mutations.rs"]
mod stage2_r4_lane5_keywords_costs_mutations;
#[path = "stage2_r4_lane6_statics_zones_actions.rs"]
mod stage2_r4_lane6_statics_zones_actions;
#[path = "stage3_phase_b2_non_tier3_fixes.rs"]
mod stage3_phase_b2_non_tier3_fixes;
#[path = "stage3_phase_b3_systemic_fixes.rs"]
mod stage3_phase_b3_systemic_fixes;
#[path = "stage3_phase_b4_systemic_fixes.rs"]
mod stage3_phase_b4_systemic_fixes;
#[path = "stage3_phase_b5_systemic_fixes.rs"]
mod stage3_phase_b5_systemic_fixes;
#[path = "stage3_phase_b_systemic_fixes.rs"]
mod stage3_phase_b_systemic_fixes;
#[path = "stage3_wave1_e2e_audit.rs"]
mod stage3_wave1_e2e_audit;
#[path = "static_wiring_regressions.rs"]
mod static_wiring_regressions;
#[path = "systemic_semantic_fixes.rs"]
mod systemic_semantic_fixes;
#[path = "systemic_semantic_kic.rs"]
mod systemic_semantic_kic;
#[path = "systemic_semantic_staples.rs"]
mod systemic_semantic_staples;
#[path = "systemic_semantic_wave2.rs"]
mod systemic_semantic_wave2;
#[path = "systemic_semantic_wave3.rs"]
mod systemic_semantic_wave3;
#[path = "systemic_semantic_wave4.rs"]
mod systemic_semantic_wave4;
#[path = "systemic_semantic_wave5.rs"]
mod systemic_semantic_wave5;
#[path = "systemic_semantic_wave6.rs"]
mod systemic_semantic_wave6;
#[path = "systemic_semantic_wave7.rs"]
mod systemic_semantic_wave7;
#[path = "systemic_semantic_wave8.rs"]
mod systemic_semantic_wave8;
#[path = "systemic_semantic_wave9.rs"]
mod systemic_semantic_wave9;
#[path = "variable_resolution_payment_x.rs"]
mod variable_resolution_payment_x;
#[path = "verification_campaign_regressions.rs"]
mod verification_campaign_regressions;
#[path = "wave3_batch_01.rs"]
mod wave3_batch_01;
#[path = "wave3_batch_02.rs"]
mod wave3_batch_02;
#[path = "wave3_batch_03.rs"]
mod wave3_batch_03;
#[path = "wave3_batch_04.rs"]
mod wave3_batch_04;
#[path = "wave3_batch_05.rs"]
mod wave3_batch_05;
#[path = "wave3_batch_06.rs"]
mod wave3_batch_06;
#[path = "wave3_batch_07.rs"]
mod wave3_batch_07;
#[path = "wave3_batch_08.rs"]
mod wave3_batch_08;
#[path = "wave3_batch_09.rs"]
mod wave3_batch_09;
#[path = "wave3_batch_10.rs"]
mod wave3_batch_10;
#[path = "wave3_batch_11.rs"]
mod wave3_batch_11;
#[path = "wave3_batch_12.rs"]
mod wave3_batch_12;
#[path = "wave3_batch_13.rs"]
mod wave3_batch_13;
#[path = "wave3_batch_14.rs"]
mod wave3_batch_14;
#[path = "wave3_batch_15.rs"]
mod wave3_batch_15;
#[path = "wave4_batch_01.rs"]
mod wave4_batch_01;
#[path = "wave4_batch_02.rs"]
mod wave4_batch_02;
#[path = "wave4_batch_03.rs"]
mod wave4_batch_03;
#[path = "wave4_batch_04.rs"]
mod wave4_batch_04;
#[path = "wave4_batch_05.rs"]
mod wave4_batch_05;
#[path = "wave4_batch_06.rs"]
mod wave4_batch_06;
#[path = "wave4_batch_07.rs"]
mod wave4_batch_07;
#[path = "wave4_batch_08.rs"]
mod wave4_batch_08;
#[path = "wave4_batch_09.rs"]
mod wave4_batch_09;
#[path = "wave4_batch_10.rs"]
mod wave4_batch_10;
#[path = "wave4_batch_11.rs"]
mod wave4_batch_11;
#[path = "wave4_batch_12.rs"]
mod wave4_batch_12;
#[path = "wave4_batch_13.rs"]
mod wave4_batch_13;
#[path = "wotc_cr_ground_truth_benchmarks.rs"]
mod wotc_cr_ground_truth_benchmarks;
#[path = "wotc_drift_mechanics.rs"]
mod wotc_drift_mechanics;

#[test]
fn all_integration_test_files_are_registered() {
    let tests_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let registered: std::collections::BTreeSet<&str> = [
        "aura_lki_and_selectors.rs",
        "batch_combat.rs",
        "cast_copy_recover_morbid_pt.rs",
        "catalog_behavioral_probes.rs",
        "class_max_speed_exhaust_endure.rs",
        "clean_slate_wave_primitives.rs",
        "cli.rs",
        "custom_card_audit_fixes.rs",
        "custom_card_author_stress.rs",
        "cycle_discard_and_madness.rs",
        "day_night_zones_and_eminence.rs",
        "dfc_back_face_color_indicator.rs",
        "forecast_and_defiler_discounts.rs",
        "forge_differential_batch.rs",
        "graveyard_target_and_exile_replacement.rs",
        "hardening_audit_regressions.rs",
        "incubator_transform_noop.rs",
        "integration.rs",
        "interaction_registry.rs",
        "lki_dies_kicker_case_solve.rs",
        "mandatory_registry.rs",
        "metagame_soak_and_combos.rs",
        "modal_multitarget_regression.rs",
        "multiplayer_commander_2hg_soak.rs",
        "one_or_more_grouping.rs",
        "optional_payment_registry.rs",
        "phase1_stage2_closure.rs",
        "phase3_stage3_burndown.rs",
        "phase4_layers_and_replacements.rs",
        "phase4_soak_fuzz.rs",
        "phase5_reaudit_fixes.rs",
        "phase6_systemic_burndown.rs",
        "registry.rs",
        "remove_all_counters_cost.rs",
        "rules_benchmarks_runner.rs",
        "rules_breaker_interaction_matrix.rs",
        "semantic_metamorphic_oracles.rs",
        "shared_team_turns.rs",
        "spell_cast_trigger_mv_and_color.rs",
        "stage2_lane1_layouts_meta.rs",
        "stage2_lane2_keywords_coop.rs",
        "stage2_lane3_blackborder_closure.rs",
        "stage2_lane4_filters_values.rs",
        "stage2_lane5_statics_triggers_costs.rs",
        "stage2_lane6_effects_honor_system.rs",
        "stage2_r2_lane1_bucket_closures.rs",
        "stage2_r2_lane2_keywords_mana_meta.rs",
        "stage2_r2_lane3_filters_preds.rs",
        "stage2_r2_lane4_conds_dierolls_words.rs",
        "stage2_r2_lane5_statics_repl_trig_cost.rs",
        "stage2_r2_lane6_effects_honor_tail.rs",
        "stage2_r3_lane1_effects.rs",
        "stage2_r3_lane2_filters_conditions.rs",
        "stage2_r3_lane3_values_tokens_zones.rs",
        "stage2_r3_lane4_statics_replacements_triggers.rs",
        "stage2_r3_lane5_keywords_costs_validate.rs",
        "stage2_r3_lane6_meta_ast.rs",
        "stage2_r4_lane1_wave5_a.rs",
        "stage2_r4_lane2_wave5_b.rs",
        "stage2_r4_lane3_wave5_c.rs",
        "stage2_r4_lane4_filters_subjects.rs",
        "stage2_r4_lane5_keywords_costs_mutations.rs",
        "stage2_r4_lane6_statics_zones_actions.rs",
        "stage3_phase_b2_non_tier3_fixes.rs",
        "stage3_phase_b3_systemic_fixes.rs",
        "stage3_phase_b4_systemic_fixes.rs",
        "stage3_phase_b5_systemic_fixes.rs",
        "stage3_phase_b_systemic_fixes.rs",
        "stage3_wave1_e2e_audit.rs",
        "static_wiring_regressions.rs",
        "systemic_semantic_fixes.rs",
        "systemic_semantic_kic.rs",
        "systemic_semantic_staples.rs",
        "systemic_semantic_wave2.rs",
        "systemic_semantic_wave3.rs",
        "systemic_semantic_wave4.rs",
        "systemic_semantic_wave5.rs",
        "systemic_semantic_wave6.rs",
        "systemic_semantic_wave7.rs",
        "systemic_semantic_wave8.rs",
        "systemic_semantic_wave9.rs",
        "teaching_registry.rs",
        "v2_lowering_gameplay.rs",
        "variable_resolution_payment_x.rs",
        "verification_campaign_regressions.rs",
        "wave3_batch_01.rs",
        "wave3_batch_02.rs",
        "wave3_batch_03.rs",
        "wave3_batch_04.rs",
        "wave3_batch_05.rs",
        "wave3_batch_06.rs",
        "wave3_batch_07.rs",
        "wave3_batch_08.rs",
        "wave3_batch_09.rs",
        "wave3_batch_10.rs",
        "wave3_batch_11.rs",
        "wave3_batch_12.rs",
        "wave3_batch_13.rs",
        "wave3_batch_14.rs",
        "wave3_batch_15.rs",
        "wave4_batch_01.rs",
        "wave4_batch_02.rs",
        "wave4_batch_03.rs",
        "wave4_batch_04.rs",
        "wave4_batch_05.rs",
        "wave4_batch_06.rs",
        "wave4_batch_07.rs",
        "wave4_batch_08.rs",
        "wave4_batch_09.rs",
        "wave4_batch_10.rs",
        "wave4_batch_11.rs",
        "wave4_batch_12.rs",
        "wave4_batch_13.rs",
        "wotc_cr_ground_truth_benchmarks.rs",
        "wotc_drift_mechanics.rs",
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
