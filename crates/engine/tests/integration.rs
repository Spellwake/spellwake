#![forbid(unsafe_code)]
#![allow(dead_code, unused_imports, clippy::duplicate_mod)]
//! Consolidated integration test harness.
//!
//! Grouping top-level `tests/*.rs` suites into a single test binary avoids
//! compiling and linking dozens of redundant standalone executables while
//! preserving every test module and path-relative fixture.

#[path = "ability_removal.rs"]
mod ability_removal;
#[path = "activated_abilities.rs"]
mod activated_abilities;
#[path = "card_status.rs"]
mod card_status;
#[path = "card_type_boundaries.rs"]
mod card_type_boundaries;
#[path = "card_type_families.rs"]
mod card_type_families;
#[path = "cast_triggers.rs"]
mod cast_triggers;
#[path = "characteristics_layers.rs"]
mod characteristics_layers;
#[path = "cleanup_discard.rs"]
mod cleanup_discard;
#[path = "color_definitions.rs"]
mod color_definitions;
#[path = "color_effects.rs"]
mod color_effects;
#[path = "combat_declarations.rs"]
mod combat_declarations;
#[path = "commander_2026_mechanics.rs"]
mod commander_2026_mechanics;
#[path = "control_effects.rs"]
mod control_effects;
#[path = "control_history.rs"]
mod control_history;
#[path = "counted_mana.rs"]
mod counted_mana;
#[path = "counterspells.rs"]
mod counterspells;
#[path = "cross_cutting_audit.rs"]
mod cross_cutting_audit;
#[path = "damage_prevention.rs"]
mod damage_prevention;
#[path = "damage_replacement.rs"]
mod damage_replacement;
#[path = "defining_types_pt.rs"]
mod defining_types_pt;
#[path = "effects.rs"]
mod effects;
#[path = "forecast_and_defiler_discounts.rs"]
mod forecast_and_defiler_discounts;
#[path = "impulse_next_turn_expiry.rs"]
mod impulse_next_turn_expiry;
#[path = "keyword_grants.rs"]
mod keyword_grants;
#[path = "land_subtypes.rs"]
mod land_subtypes;
#[path = "land_timing.rs"]
mod land_timing;
#[path = "legend_rule.rs"]
mod legend_rule;
#[path = "legendary_casting.rs"]
mod legendary_casting;
#[path = "library_draw.rs"]
mod library_draw;
#[path = "life_adjustments.rs"]
mod life_adjustments;
#[path = "mana_abilities.rs"]
mod mana_abilities;
#[path = "mana_ability_stack_bypass.rs"]
mod mana_ability_stack_bypass;
#[path = "mana_color_choice.rs"]
mod mana_color_choice;
#[path = "mana_payment.rs"]
mod mana_payment;
#[path = "mega_batch_2_primitives.rs"]
mod mega_batch_2_primitives;
#[path = "mega_batch_3_primitives.rs"]
mod mega_batch_3_primitives;
#[path = "mega_batch_5_primitives.rs"]
mod mega_batch_5_primitives;
#[path = "modal_multitarget.rs"]
mod modal_multitarget;
#[path = "names.rs"]
mod names;
#[path = "opening_hands.rs"]
mod opening_hands;
#[path = "ordinary_trigger_execution.rs"]
mod ordinary_trigger_execution;
#[path = "pass_f2b_wave10_zone_moves.rs"]
mod pass_f2b_wave10_zone_moves;
#[path = "pass_f2b_wave11_distinct_power.rs"]
mod pass_f2b_wave11_distinct_power;
#[path = "pass_f2b_wave12_source_prevention.rs"]
mod pass_f2b_wave12_source_prevention;
#[path = "pass_f2b_wave14_damage_source_prevention.rs"]
mod pass_f2b_wave14_damage_source_prevention;
#[path = "pass_f2b_wave2.rs"]
mod pass_f2b_wave2;
#[path = "pass_f2b_wave3.rs"]
mod pass_f2b_wave3;
#[path = "pass_f2b_wave4.rs"]
mod pass_f2b_wave4;
#[path = "pass_f2b_wave5.rs"]
mod pass_f2b_wave5;
#[path = "pass_f2b_wave6.rs"]
mod pass_f2b_wave6;
#[path = "pass_f2b_wave7.rs"]
mod pass_f2b_wave7;
#[path = "pass_f2b_wave8.rs"]
mod pass_f2b_wave8;
#[path = "pass_f2b_wave8b.rs"]
mod pass_f2b_wave8b;
#[path = "pass_f2b_wave9.rs"]
mod pass_f2b_wave9;
#[path = "permanent_casting.rs"]
mod permanent_casting;
#[path = "permanent_copy.rs"]
mod permanent_copy;
#[path = "player_targets.rs"]
mod player_targets;
#[path = "power_toughness.rs"]
mod power_toughness;
#[path = "program_definitions.rs"]
mod program_definitions;
#[path = "resolution_programs.rs"]
mod resolution_programs;
#[path = "setup_life.rs"]
mod setup_life;
#[path = "simultaneous_forge.rs"]
mod simultaneous_forge;
#[path = "simultaneous_tokens.rs"]
mod simultaneous_tokens;
#[path = "supertypes.rs"]
mod supertypes;
#[path = "target_resolution.rs"]
mod target_resolution;
#[path = "targetless_spell_copies.rs"]
mod targetless_spell_copies;
#[path = "text_effects.rs"]
mod text_effects;
#[path = "tokens.rs"]
mod tokens;
#[path = "toolbox_core.rs"]
mod toolbox_core;
#[path = "trigger_frames.rs"]
mod trigger_frames;
#[path = "turn_control.rs"]
mod turn_control;
#[path = "turn_scheduler.rs"]
mod turn_scheduler;
#[path = "unspent_mana_conversion.rs"]
mod unspent_mana_conversion;
#[path = "world_rule.rs"]
mod world_rule;

#[test]
fn all_integration_test_files_are_registered() {
    let tests_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let registered: std::collections::BTreeSet<&str> = [
        "ability_removal.rs",
        "activated_abilities.rs",
        "card_status.rs",
        "card_type_boundaries.rs",
        "card_type_families.rs",
        "cast_triggers.rs",
        "characteristics_layers.rs",
        "cleanup_discard.rs",
        "color_definitions.rs",
        "color_effects.rs",
        "combat_declarations.rs",
        "commander_2026_mechanics.rs",
        "control_effects.rs",
        "control_history.rs",
        "counted_mana.rs",
        "counterspells.rs",
        "cross_cutting_audit.rs",
        "damage_prevention.rs",
        "damage_replacement.rs",
        "defining_types_pt.rs",
        "effects.rs",
        "forecast_and_defiler_discounts.rs",
        "impulse_next_turn_expiry.rs",
        "integration.rs",
        "keyword_grants.rs",
        "land_subtypes.rs",
        "land_timing.rs",
        "legend_rule.rs",
        "legendary_casting.rs",
        "library_draw.rs",
        "life_adjustments.rs",
        "mana_abilities.rs",
        "mana_ability_stack_bypass.rs",
        "mana_color_choice.rs",
        "mana_payment.rs",
        "mega_batch_2_primitives.rs",
        "mega_batch_3_primitives.rs",
        "mega_batch_5_primitives.rs",
        "modal_multitarget.rs",
        "names.rs",
        "opening_hands.rs",
        "ordinary_trigger_execution.rs",
        "pass_f2b_wave10_zone_moves.rs",
        "pass_f2b_wave11_distinct_power.rs",
        "pass_f2b_wave12_source_prevention.rs",
        "pass_f2b_wave14_damage_source_prevention.rs",
        "pass_f2b_wave2.rs",
        "pass_f2b_wave3.rs",
        "pass_f2b_wave4.rs",
        "pass_f2b_wave5.rs",
        "pass_f2b_wave6.rs",
        "pass_f2b_wave7.rs",
        "pass_f2b_wave8.rs",
        "pass_f2b_wave8b.rs",
        "pass_f2b_wave9.rs",
        "permanent_casting.rs",
        "permanent_copy.rs",
        "player_targets.rs",
        "power_toughness.rs",
        "program_definitions.rs",
        "resolution_programs.rs",
        "setup_life.rs",
        "simultaneous_forge.rs",
        "simultaneous_tokens.rs",
        "supertypes.rs",
        "target_resolution.rs",
        "targetless_spell_copies.rs",
        "text_effects.rs",
        "tokens.rs",
        "toolbox_core.rs",
        "trigger_frames.rs",
        "turn_control.rs",
        "turn_scheduler.rs",
        "unspent_mana_conversion.rs",
        "world_rule.rs",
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
