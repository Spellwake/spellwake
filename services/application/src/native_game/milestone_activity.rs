//! Authoritative native milestone & win-cause activity fact emitter.
//!
//! Derives exact `native:*` facts directly from `spellwake_engine::game::GameState`,
//! `RulesJournal`, and `WinCause` across transitions in a game.
//!
//! Two-Tier Win Policy:
//! - **Tier 1 (Strict Win-Cause):** Every `zero_life`, `alt_win_effect`, `poison`,
//!   `deck_out`, and `commander_damage` step strictly requires that exact `WinCause`
//!   (concessions never count).
//! - **Tier 2 (Forgiving Win):** Board-state, engine, and combo-setup win steps credit
//!   on concession once the underlying feat is already proven (with light turn/cast
//!   guards against Turn-1 instant scoops).

use spellwake_contracts::{
    RulesInteger,
    creature_types::{CreatureTypeId, CreatureTypeVocabulary},
};
use spellwake_engine::{
    activated::PowerAbility,
    characteristics::{CardType, Color, EvaluatedCharacteristics, KeywordAbility, ResolvedPart},
    damage::{DamageKind, DamageOrigin, DamageRecipient, DamageSource, DamageSourceId},
    day_night::DayNight,
    effects::CounterKind,
    emblem::EmblemId,
    game::{GameState, WinCause},
    land::LandType,
    life::LifeChangeKind,
    mana::ManaType,
    object_identity::{CardId, ObjectId, ObjectZone},
    occurrence::{
        DrawOrigin, EntryCompletion, EventCause, RulesJournal, RulesOccurrence, RulesRecord,
        StatusReason, ZoneReason,
    },
    priority::SeatId,
    program::{ArtifactSubtype, EnchantmentSubtype, Supertype, TriggeredAbilityCause},
    stack_window::{StackEntryId, StackKind},
    targets::TargetRef,
    turn::Step,
};
use std::collections::{BTreeMap, BTreeSet};

/// One derived milestone activity fact for a native seat on a single transition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MilestoneFact {
    /// Native seat credited with this fact.
    pub seat: SeatId,
    /// Canonical `native:*` fact kind (matching `app.milestone_step_definition.fact_kind`).
    pub kind: String,
    /// Positive delta credited on this transition.
    pub value: u64,
}

/// Convert an official English Magic card name into its canonical `native:*` slug.
///
/// Apostrophes are removed (`"Thassa's Oracle"` -> `"thassas-oracle"`), and runs of
/// non-alphanumeric characters collapse into single hyphens
/// (`"Central Elevator // Promising Stairs"` -> `"central-elevator-promising-stairs"`).
pub fn card_name_to_slug(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    let mut prev_hyphen = false;
    for ch in name.chars() {
        if matches!(ch, '\'' | '\u{2019}') {
            continue;
        }
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_hyphen = false;
        } else if !prev_hyphen && !slug.is_empty() {
            slug.push('-');
            prev_hyphen = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    slug
}

#[derive(Debug, Clone)]
struct KnownObjectSnapshot {
    names: Vec<String>,
    types: BTreeSet<CardType>,
    creature_subtypes: BTreeSet<CreatureTypeId>,
    controller: Option<SeatId>,
    card_id: Option<CardId>,
}

#[derive(Debug, Clone)]
struct StackEntrySource {
    card_name: Option<String>,
    controller: SeatId,
    emblem_id: Option<EmblemId>,
}

/// Per-game and per-turn cumulative state tracked across native transitions.
#[derive(Debug, Clone, Default)]
pub struct MilestoneGameTracker {
    /// Cached object snapshots across transitions so SBA-removed objects (e.g. 0-loyalty planeswalkers) stay resolvable.
    known_objects: BTreeMap<ObjectId, KnownObjectSnapshot>,
    /// Cached stack entry source metadata so completed spell/ability resolutions preserve card name, controller, and emblem ID.
    stack_entry_sources: BTreeMap<StackEntryId, StackEntrySource>,
    starting_life: BTreeMap<SeatId, i64>,
    min_life_seen: BTreeMap<SeatId, i64>,
    dropped_to_5_or_less: BTreeSet<SeatId>,
    casts_on_own_turn: BTreeMap<SeatId, u64>,
    casts_on_opponent_turn: BTreeMap<SeatId, u64>,
    colors_cast_this_game: BTreeMap<SeatId, BTreeSet<Color>>,
    monocolors_cast_this_game: BTreeMap<SeatId, BTreeSet<Color>>,
    total_spells_cast_this_game: BTreeMap<SeatId, u64>,
    non_enchantment_spells_cast: BTreeMap<SeatId, u64>,
    wubrg_spells_cast_this_game: BTreeMap<SeatId, u64>,
    stolen_spells_cast_this_game: BTreeMap<SeatId, u64>,
    own_spells_cast_this_game: BTreeMap<SeatId, u64>,
    cast_mv_6_plus_this_game: BTreeSet<SeatId>,
    combat_damage_dealt_this_game: BTreeMap<SeatId, u64>,
    own_card_damage_dealt_this_game: BTreeMap<SeatId, u64>,
    stolen_card_damage_dealt_this_game: BTreeMap<SeatId, u64>,
    lifelink_gained_this_game: BTreeMap<SeatId, u64>,
    emblems_created_this_game: BTreeMap<SeatId, u64>,
    coin_flips_won_this_game: BTreeMap<SeatId, u64>,
    die_max_rolls_this_game: BTreeMap<SeatId, u64>,
    walker_ults_per_card: BTreeMap<(SeatId, CardId), u64>,
    hit_2_wubrg_single_turn: BTreeSet<SeatId>,
    last_damage_source_name: BTreeMap<SeatId, String>,
    last_damage_source_was_stolen: BTreeMap<SeatId, bool>,
    last_damage_source_was_equipped: BTreeMap<SeatId, bool>,
    last_damage_source_is_sorin: BTreeMap<SeatId, bool>,
    last_noncombat_loss_source_name: BTreeMap<SeatId, String>,
    consecutive_zero_cast_turns: BTreeMap<SeatId, u64>,
    last_active_seat: Option<SeatId>,
    active_seat_cast_on_turn: bool,
    emitted_once_per_game: BTreeSet<(SeatId, &'static str)>,

    // Wave 3 (Iconic Tribes) per-game state.
    merfolk_creatures_cast_this_game: BTreeMap<SeatId, u64>,
    non_merfolk_creatures_cast_this_game: BTreeMap<SeatId, u64>,
    spells_countered_this_game: BTreeMap<SeatId, u64>,
    cleric_creatures_cast_this_game: BTreeMap<SeatId, u64>,
    non_cleric_creatures_cast_this_game: BTreeMap<SeatId, u64>,
    knights_cast_from_graveyard_game: BTreeMap<SeatId, u64>,
    kicked_josu_vess_casts_game: BTreeMap<SeatId, u64>,
    seen_battlefield_lands: BTreeSet<ObjectId>,
    known_island_lands: BTreeSet<ObjectId>,

    // Wave 4 (Character Story Milestones) per-game state.
    demonic_pact_triggers_game: BTreeMap<SeatId, u64>,
    elspeth_knight_errant_boosted_combat_game: BTreeMap<SeatId, u64>,
    jace_perfected_mind_milled_game: BTreeMap<SeatId, u64>,
    jace_reawakened_plotted_objects: BTreeMap<SeatId, BTreeSet<ObjectId>>,
    chandra_torch_emblem_damage_game: BTreeMap<SeatId, u64>,
    chandra_torch_emblem_owners_game: BTreeMap<EmblemId, SeatId>,
    chandra_awakened_emblem_creators: BTreeSet<SeatId>,
    chandra_aetherspark_nissa_attached_game: BTreeSet<SeatId>,
    nissa_vital_force_emblem_draws_game: BTreeMap<SeatId, u64>,
    nissa_vital_force_emblem_owners_game: BTreeMap<EmblemId, SeatId>,
    fall_of_titans_surge_10_entries: BTreeMap<StackEntryId, SeatId>,
    tracked_permanent_counters: BTreeMap<ObjectId, u64>,
    nissa_resurgent_landfall_4_turn_hit_game: BTreeSet<SeatId>,
    nahiri_forged_cast_rw_game: BTreeSet<SeatId>,
    nahiri_forged_free_equips_game: BTreeMap<SeatId, u64>,
    nahiri_unforgiving_tokens: BTreeMap<SeatId, BTreeSet<ObjectId>>,
    helvault_exiled_cards: BTreeMap<ObjectId, SeatId>,
    last_damage_source_object: BTreeMap<SeatId, ObjectId>,
    last_damage_from_awakened_emblem: BTreeSet<SeatId>,
    last_damage_was_archangel_elspeth_luxior: BTreeSet<SeatId>,
    bolas_cast_conflux_game: BTreeSet<SeatId>,
    bolas_dragon_god_ult_won: BTreeSet<SeatId>,
    // Teferi (Master of Time) per-game state.
    teferi_isle_phased_out_game: BTreeSet<ObjectId>,
    teferi_isle_phased_back_in_game: BTreeSet<ObjectId>,
    teferi_temporal_archmage_emblem_game: BTreeSet<SeatId>,
    teferi_archmage_opp_turn_pw_activations_game: BTreeMap<SeatId, u64>,
    niambi_tutored_timebender_game: BTreeSet<SeatId>,
    niambi_cast_timebender_game: BTreeSet<SeatId>,
    teferi_hero_emblem_owners_game: BTreeMap<EmblemId, SeatId>,
    teferi_hero_emblem_exiles_game: BTreeMap<SeatId, u64>,
    teferi_time_raveler_plus1_until_next_turn: BTreeSet<SeatId>,
    teferi_master_opp_turns_game: BTreeMap<SeatId, BTreeSet<u64>>,
    teferi_untapped_celestus_game: BTreeSet<SeatId>,
    celestus_day_night_shifts_game: BTreeMap<SeatId, u64>,
    temporal_anchor_exiled_objects: BTreeMap<SeatId, BTreeSet<ObjectId>>,
    temporal_anchor_played_with_pilgrim_game: BTreeMap<SeatId, u64>,
    teferi_invasion_x4_cast_game: BTreeSet<SeatId>,
    teferi_akosa_cast_game: BTreeSet<SeatId>,
    teferi_akosa_emblem_game: BTreeSet<SeatId>,
    // Urza (The Artificer's Legacy) per-game state.
    urza_tron_7_game: BTreeSet<SeatId>,
    urza_saga_ch3_game: BTreeSet<SeatId>,
    urza_melded_objects: BTreeSet<ObjectId>,
    xantcha_combat_hit_game: BTreeSet<SeatId>,
    xantcha_activations_with_urza_game: BTreeMap<SeatId, u64>,
    urza_lha_mana_5_game: BTreeSet<SeatId>,
    urza_lha_exiled_objects: BTreeMap<SeatId, BTreeSet<ObjectId>>,
    urza_lha_free_casts_game: BTreeMap<SeatId, u64>,
    blind_seer_changes_game: BTreeMap<SeatId, u64>,
    legacy_weapon_exiles_game: BTreeMap<SeatId, u64>,
    // Sorin Markov (Lord of Innistrad) per-game state.
    sorin_markov_set_10_game: BTreeSet<SeatId>,
    avacyn_purifier_transformed_game: BTreeSet<ObjectId>,
    sorin_grim_plus1_5_game: BTreeSet<SeatId>,
    sorin_grim_killed_nahiri_game: BTreeSet<SeatId>,
    sorin_single_combat_kept_game: BTreeSet<SeatId>,
    sorin_vengeful_reanimated_game: BTreeSet<SeatId>,
    sorin_mirthless_ult_wedding_game: BTreeSet<SeatId>,
    // Karn (The Silver Golem) per-game state.
    karn_silver_golem_blocked_game: BTreeSet<SeatId>,
    karn_silver_golem_animated_game: BTreeSet<SeatId>,
    karn_mirari_copies_game: BTreeMap<SeatId, u64>,
    memnarch_artifactized_by_seat: BTreeMap<ObjectId, SeatId>,
    karn_oil_or_conscience_attachments: BTreeMap<ObjectId, ObjectId>,
    karn_oil_poison_game: BTreeMap<SeatId, u64>,
    karn_liberated_restarted_put_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    karn_living_legacy_powerstones_game: BTreeMap<SeatId, u64>,
    karn_living_legacy_emblem_owners_game: BTreeMap<EmblemId, SeatId>,
    karn_living_legacy_emblem_damage_game: BTreeMap<SeatId, u64>,
    karn_legacy_reforged_mana_8_game: BTreeSet<SeatId>,
    karn_legacy_reforged_hit_8_game: BTreeSet<SeatId>,
    // Yawgmoth (The Father of Machines) per-game state.
    phyrexian_scriptures_artifacts_game: BTreeMap<SeatId, BTreeSet<ObjectId>>,
    cruelty_of_gix_reanimated_game: BTreeMap<ObjectId, SeatId>,
    phyrexian_processor_paid_8_game: BTreeSet<SeatId>,
    sleeper_agent_giver_game: BTreeMap<ObjectId, SeatId>,
    sleeper_agent_damage_game: BTreeMap<SeatId, u64>,
    tsabo_tavoc_killed_legend_game: BTreeSet<SeatId>,
    tsabo_tavoc_combat_damage_game: BTreeMap<SeatId, u64>,
    yawgmoth_death_cloud_finale_game: BTreeSet<SeatId>,
    gix_praetor_draws_game: BTreeMap<SeatId, u64>,
    volrath_stronghold_recurs_game: BTreeMap<SeatId, u64>,
    ertai_corrupted_counters_game: BTreeMap<SeatId, u64>,
    // Eldrazi Titans (Titans of the Blind Eternities) per-game state.
    eldrazi_wastes_played_game: BTreeMap<SeatId, u64>,
    eldrazi_cast_any_game: BTreeSet<SeatId>,
    seats_with_eldrazi_monument: BTreeSet<SeatId>,
    eye_of_ugin_tutored_eldrazi_game: BTreeMap<SeatId, BTreeSet<String>>,
    roe_titans_cast_game: BTreeMap<SeatId, BTreeSet<String>>,
    bane_of_bala_ged_exiles_game: BTreeMap<SeatId, u64>,
    kalitas_zombies_with_eldrazi_game: BTreeMap<SeatId, u64>,
    kozilek_distortion_cast_game: BTreeSet<SeatId>,
    emrakul_promised_end_cast_game: BTreeSet<SeatId>,
    rise_of_the_eldrazi_resolved_turn: BTreeMap<SeatId, u64>,
    // New Phyrexia & Five Praetors (All Will Be One) per-game state.
    ichor_rats_cast_game: BTreeSet<SeatId>,
    proliferate_events_game: BTreeMap<SeatId, u64>,
    glissa_traitor_returns_game: BTreeMap<SeatId, u64>,
    ezuri_claw_counters_game: BTreeMap<SeatId, u64>,
    phyrexian_obliterator_sacs_game: BTreeMap<SeatId, u64>,
    blightsteel_skithiryx_poison_game: BTreeMap<SeatId, u64>,
    jin_core_augur_draws_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    sheoldred_whispering_reanimates_game: BTreeMap<SeatId, u64>,
    elesh_norn_gc_kills_game: BTreeMap<SeatId, u64>,
    elesh_norn_gc_boost_damage_game: BTreeMap<SeatId, u64>,
    atraxa_pv_proliferated_game: BTreeMap<SeatId, u64>,
    jin_progress_copies_game: BTreeMap<SeatId, u64>,
    reality_chip_lib_casts_game: BTreeMap<SeatId, u64>,
    urabrask_heretic_exiled_objects: BTreeMap<SeatId, BTreeSet<ObjectId>>,
    urabrask_heretic_played_game: BTreeMap<SeatId, u64>,
    ajani_sleeper_emblem_owners_game: BTreeMap<EmblemId, SeatId>,
    ajani_sleeper_emblem_poison_game: BTreeMap<SeatId, u64>,
    sheoldred_apocalypse_drain_game: BTreeMap<SeatId, u64>,
    vraska_betrayal_poison_game: BTreeMap<SeatId, u64>,
    realmbreaker_praetors_put_game: BTreeMap<SeatId, u64>,
    // Dack Fayden (The Greatest Thief in the Multiverse) per-game state.
    dack_plus1_activations_game: BTreeMap<SeatId, u64>,
    dack_plus1_artifact_discards_game: BTreeMap<SeatId, u64>,
    dack_looting_hand_game: BTreeSet<SeatId>,
    dack_looting_gy_game: BTreeSet<SeatId>,
    dack_artifacts_stolen_game: BTreeMap<SeatId, u64>,
    dack_became_monarch_game: BTreeSet<SeatId>,
    dack_monarch_draws_game: BTreeMap<SeatId, u64>,
    dack_ashiok_exiled_game: BTreeMap<SeatId, u64>,
    dack_spark_harvest_pw_game: BTreeSet<SeatId>,
    dack_emblem_owners_game: BTreeMap<EmblemId, SeatId>,
    dack_emblem_steals_game: BTreeMap<SeatId, u64>,

    current_turn: u64,
    spells_cast_this_turn: BTreeMap<SeatId, u64>,
    artifacts_cast_this_turn: BTreeMap<SeatId, u64>,
    enchantments_cast_this_turn: BTreeMap<SeatId, u64>,
    wubrg_spells_cast_this_turn: BTreeMap<SeatId, u64>,
    eldrazi_mv_10_cast_this_turn: BTreeMap<SeatId, u64>,
    stolen_spells_cast_this_turn: BTreeMap<SeatId, u64>,
    graveyard_casts_this_turn: BTreeMap<SeatId, u64>,
    colors_cast_this_turn: BTreeMap<SeatId, BTreeSet<Color>>,
    tribe_casts_this_turn: BTreeMap<(SeatId, CreatureTypeId), u64>,
    lands_entered_this_turn: BTreeMap<SeatId, u64>,
    opponent_lands_removed_this_turn: BTreeMap<SeatId, u64>,
    reanimated_this_turn: BTreeMap<SeatId, u64>,
    sacrificed_creatures_this_turn: BTreeMap<SeatId, u64>,
    opponent_sacrificed_this_turn: BTreeMap<SeatId, u64>,
    tokens_created_this_turn: BTreeMap<SeatId, u64>,
    token_combat_damage_this_turn: BTreeMap<SeatId, u64>,
    damage_dealt_this_turn: BTreeMap<SeatId, u64>,
    stolen_damage_this_turn: BTreeMap<SeatId, u64>,
    artifact_damage_this_turn: BTreeMap<SeatId, u64>,
    commander_damage_this_turn: BTreeMap<SeatId, u64>,
    noncombat_opp_life_loss_this_turn: BTreeMap<SeatId, u64>,
    life_paid_this_turn: BTreeMap<SeatId, u64>,
    life_gained_this_turn: BTreeMap<SeatId, u64>,
    cards_drawn_this_turn: BTreeMap<SeatId, u64>,
    poison_given_this_turn: BTreeMap<SeatId, u64>,
    mill_opponent_this_turn: BTreeMap<SeatId, u64>,
    artifact_mana_this_turn: BTreeMap<SeatId, u64>,
    colorless_mana_this_turn: BTreeMap<SeatId, u64>,
    loyalty_activations_this_turn: BTreeMap<SeatId, u64>,
    counters_placed_this_turn: BTreeMap<SeatId, u64>,
    blinks_this_turn: BTreeMap<SeatId, u64>,
    card_blinks_this_turn: BTreeMap<(SeatId, CardId), u64>,
    etb_triggers_this_turn: BTreeMap<SeatId, u64>,
    equips_this_turn: BTreeMap<SeatId, u64>,
    coin_flips_won_this_turn: BTreeMap<SeatId, u64>,
    coin_or_die_this_turn: BTreeMap<SeatId, u64>,
    goblin_damage_this_turn: BTreeMap<SeatId, u64>,
    merfolk_combat_damage_this_turn: BTreeMap<SeatId, u64>,
    merfolk_tap_untap_this_turn: BTreeMap<SeatId, u64>,
    shadowborn_apostles_sacrificed_this_turn: BTreeMap<SeatId, u64>,
    clerics_sacrificed_this_turn: BTreeMap<SeatId, u64>,
    elf_mana_produced_this_turn: BTreeSet<SeatId>,
    elves_noncast_entered_this_turn: BTreeMap<SeatId, u64>,
    dragons_noncast_entered_this_turn: BTreeMap<SeatId, u64>,
    cast_dragonstorm_or_approach_this_turn: BTreeSet<SeatId>,
    knight_damaged_creatures_this_turn: BTreeMap<ObjectId, Vec<(SeatId, ObjectId)>>,

    // Wave 4 (Character Story Milestones) per-turn state.
    zombie_damaged_razaketh_this_turn: BTreeSet<SeatId>,
    blackblade_damaged_belzenlok_this_turn: BTreeSet<SeatId>,
    fall_of_titans_surge_10_damaged_eldrazi_this_turn: BTreeMap<ObjectId, SeatId>,
    chandra_damaged_baral_this_turn: BTreeSet<SeatId>,
    vraska_damaged_theorist_this_turn: BTreeSet<SeatId>,
    elspeth_knight_errant_boosted_this_turn: BTreeSet<ObjectId>,
    elspeth_knight_errant_activated_this_turn: BTreeSet<SeatId>,
    gideons_sacrifice_active_this_turn: BTreeSet<SeatId>,
    nissa_revane_ult_this_turn: BTreeMap<SeatId, u64>,
    nissa_ascended_animist_ult_this_turn: BTreeSet<SeatId>,
    nissa_resurgent_landfall_this_turn: BTreeMap<SeatId, u64>,
    nahiri_harbinger_ult_this_turn: BTreeSet<SeatId>,
    nahiri_forged_exiled_this_turn: BTreeMap<SeatId, BTreeSet<ObjectId>>,
    command_dreadhorde_damage_this_turn: BTreeMap<SeatId, u64>,
    command_dreadhorde_returned_this_turn: BTreeMap<SeatId, u64>,
    bolas_damaged_ugin_this_turn: BTreeSet<SeatId>,
    bolas_hour_damaged_targets_this_turn: BTreeMap<ObjectId, SeatId>,
    bolas_torment_10_with_god_pharaoh_this_turn: BTreeSet<SeatId>,
    // Teferi (Master of Time) per-turn state.
    teferi_isle_untapped_by_teferi_this_turn: BTreeSet<(SeatId, ObjectId)>,
    teferi_isle_taps_this_turn: BTreeMap<(SeatId, ObjectId), u64>,
    teferi_protection_phased_3_creatures_this_turn: BTreeSet<SeatId>,
    creatures_wiped_this_turn: u64,
    teferi_pw_zero_loyalty_this_turn: BTreeSet<SeatId>,
    teferi_mage_of_zhalfir_cast_this_turn: BTreeSet<SeatId>,
    teferi_oath_pw_activations_this_turn: BTreeMap<(SeatId, ObjectId), u64>,
    teferi_oath_pw_ult_this_turn: BTreeSet<(SeatId, ObjectId)>,
    teferi_instant_time_wipe_this_turn: BTreeSet<SeatId>,
    time_wipe_bounced_own_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    time_wipe_destroyed_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    elderspell_pw_destroyed_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    elderspell_bolas_loyalty_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    // Urza (The Artificer's Legacy) per-turn state.
    tocasia_returned_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    kayla_put_artifacts_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    mightstone_minus5_tocasia_this_turn: BTreeMap<ObjectId, SeatId>,
    urza_tron_lands_tapped_this_turn: BTreeMap<SeatId, BTreeSet<&'static str>>,
    urza_tron_mana_this_turn: BTreeMap<SeatId, u64>,
    urza_sylex_destroyed_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    urza_sylex_wiped_6_this_turn: BTreeSet<SeatId>,
    urza_sylex_tutored_teferi_or_karn_this_turn: BTreeSet<SeatId>,
    urza_pw_activations_this_turn: BTreeMap<SeatId, u64>,
    urza_lha_mana_this_turn: BTreeMap<SeatId, u64>,
    karn_animated_mv5_this_turn: BTreeSet<(SeatId, ObjectId)>,
    time_spiral_lands_untapped_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    time_spiral_tolaria_active_this_turn: BTreeSet<SeatId>,
    spells_after_time_spiral_this_turn: BTreeMap<SeatId, u64>,
    weatherlight_crewed_by_crew_this_turn: BTreeSet<(SeatId, ObjectId)>,
    weatherlight_hit_this_turn: BTreeSet<SeatId>,
    blind_seer_recolored_this_turn: BTreeMap<SeatId, BTreeSet<ObjectId>>,
    ruinous_blast_exiled_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    yawgmoth_minus1_targets_this_turn: BTreeMap<ObjectId, SeatId>,
    gerrard_combat_targets_this_turn: BTreeMap<ObjectId, SeatId>,
    // Sorin Markov (Lord of Innistrad) per-turn state.
    sorin_lord_innistrad_returned_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    sorin_grim_damaged_nahiri_this_turn: BTreeMap<ObjectId, SeatId>,
    sorin_single_combat_sacs_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    // Karn (The Silver Golem) per-turn state.
    venser_died_this_turn: BTreeSet<SeatId>,
    karn_sylex_destroyed_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    karn_damaged_elesh_norn_this_turn: BTreeMap<ObjectId, SeatId>,
    karn_legacy_reforged_mana_this_turn: BTreeMap<SeatId, u64>,
    // Yawgmoth (The Father of Machines) per-turn state.
    yawgmoth_minus1_placed_this_turn: BTreeMap<SeatId, u64>,
    phyrexian_scriptures_destroyed_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    volrath_or_crovax_died_this_turn: bool,
    planar_overlay_cast_with_both_entries: BTreeSet<(SeatId, StackEntryId)>,
    planar_overlay_lands_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    vile_offering_hanna_by_entry: BTreeSet<(SeatId, StackEntryId)>,
    vile_offering_urza_by_entry: BTreeSet<(SeatId, StackEntryId)>,
    yawgmoth_will_active_this_turn: BTreeSet<SeatId>,
    yawgmoth_will_gy_casts_this_turn: BTreeMap<SeatId, u64>,
    toxic_deluge_x5_entries: BTreeSet<StackEntryId>,
    yawgmoth_death_cloud_affected_this_turn: BTreeMap<ObjectId, SeatId>,
    yawgmoth_death_cloud_kills_this_turn: BTreeMap<SeatId, u64>,
    fall_of_the_thran_lands_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    priest_of_gix_cast_this_turn: BTreeSet<SeatId>,
    gix_praetor_cast_this_turn: BTreeSet<SeatId>,
    volrath_fallen_pump_this_turn: BTreeMap<SeatId, u64>,
    yawgmoth_plague_tower_sacs_this_turn: BTreeMap<SeatId, u64>,
    yawgmoth_non_sac_creature_deaths_this_turn: u64,
    // Eldrazi Titans per-turn state.
    eldrazi_spawn_scion_sacs_this_turn: BTreeMap<SeatId, u64>,
    eldrazi_cast_this_turn: BTreeSet<SeatId>,
    all_is_dust_colored_sacs_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    ulamog_ceaseless_exiled_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    kozileks_return_gy_exiled_this_turn: BTreeSet<SeatId>,
    kozileks_return_damaged_this_turn: BTreeMap<ObjectId, SeatId>,
    kozileks_return_kills_this_turn: BTreeMap<SeatId, u64>,
    // New Phyrexia & Five Praetors per-turn state.
    black_sun_zenith_x3_cast_this_turn: BTreeSet<SeatId>,
    black_sun_zenith_affected_this_turn: BTreeMap<ObjectId, SeatId>,
    black_sun_zenith_kills_this_turn: BTreeMap<SeatId, u64>,
    vorinclex_voh_triggers_this_turn: BTreeMap<SeatId, u64>,
    vorinclex_mr_counters_this_turn: BTreeMap<SeatId, u64>,
    all_will_be_one_damage_this_turn: BTreeMap<SeatId, u64>,
    mondrak_tokens_this_turn: BTreeMap<SeatId, u64>,
    elesh_norn_mom_etbs_this_turn: BTreeMap<SeatId, u64>,
    atraxa_gu_hand_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    breach_multiverse_mv_by_entry: BTreeMap<(SeatId, StackEntryId), u64>,
    // Dack Fayden per-turn state.
    dack_notion_thief_draws_this_turn: BTreeMap<SeatId, u64>,
    dack_notion_thief_discards_this_turn: BTreeMap<SeatId, u64>,
    dack_breach_casts_this_turn: BTreeMap<SeatId, u64>,
    // Per-combat / per-turn accumulators (survive Double Strike two-step combat & multi-attacker overwrites).
    single_creature_combat_this_turn: BTreeMap<(SeatId, ObjectId), u64>,
    single_knight_combat_this_turn: BTreeMap<(SeatId, ObjectId), u64>,
    single_equipped_combat_this_turn: BTreeMap<(SeatId, ObjectId), u64>,
    tribe_combat_this_turn: BTreeMap<(SeatId, CreatureTypeId), u64>,
    total_combat_this_turn: BTreeMap<SeatId, u64>,
    commander_combat_this_turn: BTreeMap<SeatId, u64>,
    recent_damage_source_names_this_turn: BTreeMap<SeatId, BTreeSet<String>>,
    recent_damage_had_equipped_this_turn: BTreeSet<SeatId>,
    recent_damage_had_sorin_pw_this_turn: BTreeSet<SeatId>,

    emitted_once_this_turn: BTreeSet<(SeatId, &'static str)>,
}

/// Snapshot of a winner's end-of-game board and hand needed for win-cause evaluation.
#[derive(Debug, Clone, Default)]
pub struct WinnerTerminalContext {
    /// Current life total of the winner.
    pub winner_life: i64,
    /// Number of cards currently in the winner's hand.
    pub winner_hand_count: u64,
    /// Number of cards in the winner's graveyard.
    pub winner_graveyard_count: u64,
    /// Number of lands controlled by the winner.
    pub winner_land_count: u64,
    /// Number of planeswalkers controlled by the winner.
    pub winner_planeswalker_count: u64,
    /// Maximum number of creatures sharing a single creature type controlled by the winner.
    pub winner_max_same_tribe_count: u64,
    /// Maximum counter total on any single permanent controlled by the winner.
    pub winner_max_permanent_counters: u64,
    /// Whether the winner controls a permanent named `Blood Moon`.
    pub winner_controls_blood_moon: bool,
    /// Whether any losing opponent controls an Island.
    pub any_opponent_controls_island: bool,
    /// Number of permanents controlled by the winner that are both Lands and Elves.
    pub winner_land_elf_count: u64,
    /// Number of Vampires controlled by the winner that they do not own.
    pub winner_stolen_vampire_count: u64,
    /// Whether the winner controls `Form of the Dragon`.
    pub winner_controls_form_of_the_dragon: bool,
    /// Number of Elder Dragons controlled by the winner.
    pub winner_elder_dragon_count: u64,
    /// Whether the winner currently holds the Monarch designation.
    pub winner_is_monarch: bool,
    /// Number of Knights controlled by the winner.
    pub winner_knight_count: u64,
    /// Whether the winner controls `The Circle of Loyalty`.
    pub winner_controls_circle_of_loyalty: bool,
    /// Number of Legendary Knights controlled by the winner.
    pub winner_legendary_knight_count: u64,
    /// Wave 4 Story terminal flags.
    pub winner_controls_oath_of_liliana: bool,
    pub winner_controls_oath_of_jace: bool,
    pub winner_controls_oath_of_chandra: bool,
    pub winner_controls_oath_of_nissa: bool,
    pub winner_controls_jace_living_guildpact: bool,
    /// Minimum land count across losing opponents.
    pub min_opponent_land_count: u64,
    /// Minimum total permanent count across losing opponents.
    pub min_opponent_permanent_count: u64,
    /// Minimum hand count across losing opponents.
    pub min_opponent_hand_count: u64,
    /// Minimum total spells cast this game across losing opponents.
    pub min_opponent_total_casts: u64,
    /// Current turn number at conclusion.
    pub turn_number: u64,
}

impl MilestoneGameTracker {
    /// Create a fresh tracker seeded with each participant's starting life total.
    pub fn new(starting_life: BTreeMap<SeatId, i64>) -> Self {
        Self {
            min_life_seen: starting_life.clone(),
            starting_life,
            ..Self::default()
        }
    }

    fn reset_turn_if_needed(
        &mut self,
        turn_number: u64,
        active_seat: SeatId,
        participants: &[SeatId],
        out: &mut BTreeMap<(SeatId, String), u64>,
    ) {
        if turn_number != self.current_turn {
            // Finalize consecutive zero-cast turn streak for the player whose turn just ended.
            if self.current_turn > 0
                && let Some(prev_active) = self.last_active_seat
            {
                let streak = self
                    .consecutive_zero_cast_turns
                    .entry(prev_active)
                    .or_insert(0);
                if self.active_seat_cast_on_turn {
                    *streak = 0;
                } else {
                    *streak += 1;
                    if *streak >= 5 {
                        for &other in participants {
                            if other != prev_active {
                                self.credit_once_per_game(
                                    out,
                                    other,
                                    "native:opponent-5-turns-no-casts",
                                );
                            }
                        }
                    }
                }
            }
            self.current_turn = turn_number;
            self.last_active_seat = Some(active_seat);
            self.active_seat_cast_on_turn = false;
            self.spells_cast_this_turn.clear();
            self.artifacts_cast_this_turn.clear();
            self.enchantments_cast_this_turn.clear();
            self.wubrg_spells_cast_this_turn.clear();
            self.eldrazi_mv_10_cast_this_turn.clear();
            self.stolen_spells_cast_this_turn.clear();
            self.graveyard_casts_this_turn.clear();
            self.colors_cast_this_turn.clear();
            self.tribe_casts_this_turn.clear();
            self.lands_entered_this_turn.clear();
            self.opponent_lands_removed_this_turn.clear();
            self.reanimated_this_turn.clear();
            self.sacrificed_creatures_this_turn.clear();
            self.opponent_sacrificed_this_turn.clear();
            self.tokens_created_this_turn.clear();
            self.token_combat_damage_this_turn.clear();
            self.damage_dealt_this_turn.clear();
            self.stolen_damage_this_turn.clear();
            self.artifact_damage_this_turn.clear();
            self.commander_damage_this_turn.clear();
            self.noncombat_opp_life_loss_this_turn.clear();
            self.life_paid_this_turn.clear();
            self.life_gained_this_turn.clear();
            self.cards_drawn_this_turn.clear();
            self.poison_given_this_turn.clear();
            self.mill_opponent_this_turn.clear();
            self.artifact_mana_this_turn.clear();
            self.colorless_mana_this_turn.clear();
            self.loyalty_activations_this_turn.clear();
            self.counters_placed_this_turn.clear();
            self.blinks_this_turn.clear();
            self.card_blinks_this_turn.clear();
            self.etb_triggers_this_turn.clear();
            self.equips_this_turn.clear();
            self.coin_flips_won_this_turn.clear();
            self.coin_or_die_this_turn.clear();
            self.goblin_damage_this_turn.clear();
            self.merfolk_combat_damage_this_turn.clear();
            self.merfolk_tap_untap_this_turn.clear();
            self.shadowborn_apostles_sacrificed_this_turn.clear();
            self.clerics_sacrificed_this_turn.clear();
            self.elf_mana_produced_this_turn.clear();
            self.elves_noncast_entered_this_turn.clear();
            self.dragons_noncast_entered_this_turn.clear();
            self.cast_dragonstorm_or_approach_this_turn.clear();
            self.knight_damaged_creatures_this_turn.clear();
            self.zombie_damaged_razaketh_this_turn.clear();
            self.blackblade_damaged_belzenlok_this_turn.clear();
            self.fall_of_titans_surge_10_damaged_eldrazi_this_turn
                .clear();
            self.chandra_damaged_baral_this_turn.clear();
            self.vraska_damaged_theorist_this_turn.clear();
            self.elspeth_knight_errant_boosted_this_turn.clear();
            self.elspeth_knight_errant_activated_this_turn.clear();
            self.gideons_sacrifice_active_this_turn.clear();
            self.nissa_revane_ult_this_turn.clear();
            self.nissa_ascended_animist_ult_this_turn.clear();
            self.nissa_resurgent_landfall_this_turn.clear();
            self.nahiri_harbinger_ult_this_turn.clear();
            self.nahiri_forged_exiled_this_turn.clear();
            self.command_dreadhorde_damage_this_turn.clear();
            self.command_dreadhorde_returned_this_turn.clear();
            self.bolas_damaged_ugin_this_turn.clear();
            self.bolas_hour_damaged_targets_this_turn.clear();
            self.bolas_torment_10_with_god_pharaoh_this_turn.clear();
            self.teferi_time_raveler_plus1_until_next_turn
                .remove(&active_seat);
            self.teferi_isle_untapped_by_teferi_this_turn.clear();
            self.teferi_isle_taps_this_turn.clear();
            self.teferi_protection_phased_3_creatures_this_turn.clear();
            self.creatures_wiped_this_turn = 0;
            self.teferi_pw_zero_loyalty_this_turn.clear();
            self.teferi_mage_of_zhalfir_cast_this_turn.clear();
            self.teferi_oath_pw_activations_this_turn.clear();
            self.teferi_oath_pw_ult_this_turn.clear();
            self.teferi_instant_time_wipe_this_turn.clear();
            self.time_wipe_bounced_own_by_entry.clear();
            self.time_wipe_destroyed_by_entry.clear();
            self.elderspell_pw_destroyed_by_entry.clear();
            self.elderspell_bolas_loyalty_by_entry.clear();
            self.tocasia_returned_by_entry.clear();
            self.kayla_put_artifacts_by_entry.clear();
            self.mightstone_minus5_tocasia_this_turn.clear();
            self.urza_tron_lands_tapped_this_turn.clear();
            self.urza_tron_mana_this_turn.clear();
            self.urza_sylex_destroyed_by_entry.clear();
            self.urza_sylex_wiped_6_this_turn.clear();
            self.urza_sylex_tutored_teferi_or_karn_this_turn.clear();
            self.urza_pw_activations_this_turn.clear();
            self.urza_lha_mana_this_turn.clear();
            self.karn_animated_mv5_this_turn.clear();
            self.time_spiral_lands_untapped_by_entry.clear();
            self.time_spiral_tolaria_active_this_turn.clear();
            self.spells_after_time_spiral_this_turn.clear();
            self.weatherlight_crewed_by_crew_this_turn.clear();
            self.weatherlight_hit_this_turn.clear();
            self.blind_seer_recolored_this_turn.clear();
            self.ruinous_blast_exiled_by_entry.clear();
            self.yawgmoth_minus1_targets_this_turn.clear();
            self.gerrard_combat_targets_this_turn.clear();
            self.sorin_lord_innistrad_returned_by_entry.clear();
            self.sorin_grim_damaged_nahiri_this_turn.clear();
            self.sorin_single_combat_sacs_by_entry.clear();
            self.venser_died_this_turn.clear();
            self.karn_sylex_destroyed_by_entry.clear();
            self.karn_damaged_elesh_norn_this_turn.clear();
            self.karn_legacy_reforged_mana_this_turn.clear();
            self.yawgmoth_minus1_placed_this_turn.clear();
            self.phyrexian_scriptures_destroyed_by_entry.clear();
            self.volrath_or_crovax_died_this_turn = false;
            self.planar_overlay_cast_with_both_entries.clear();
            self.planar_overlay_lands_by_entry.clear();
            self.vile_offering_hanna_by_entry.clear();
            self.vile_offering_urza_by_entry.clear();
            self.yawgmoth_will_active_this_turn.clear();
            self.yawgmoth_will_gy_casts_this_turn.clear();
            self.toxic_deluge_x5_entries.clear();
            self.yawgmoth_death_cloud_affected_this_turn.clear();
            self.yawgmoth_death_cloud_kills_this_turn.clear();
            self.fall_of_the_thran_lands_by_entry.clear();
            self.priest_of_gix_cast_this_turn.clear();
            self.gix_praetor_cast_this_turn.clear();
            self.volrath_fallen_pump_this_turn.clear();
            self.yawgmoth_plague_tower_sacs_this_turn.clear();
            self.yawgmoth_non_sac_creature_deaths_this_turn = 0;
            self.eldrazi_spawn_scion_sacs_this_turn.clear();
            self.eldrazi_cast_this_turn.clear();
            self.all_is_dust_colored_sacs_by_entry.clear();
            self.ulamog_ceaseless_exiled_by_entry.clear();
            self.kozileks_return_gy_exiled_this_turn.clear();
            self.kozileks_return_damaged_this_turn.clear();
            self.kozileks_return_kills_this_turn.clear();
            self.black_sun_zenith_x3_cast_this_turn.clear();
            self.black_sun_zenith_affected_this_turn.clear();
            self.black_sun_zenith_kills_this_turn.clear();
            self.vorinclex_voh_triggers_this_turn.clear();
            self.vorinclex_mr_counters_this_turn.clear();
            self.all_will_be_one_damage_this_turn.clear();
            self.mondrak_tokens_this_turn.clear();
            self.elesh_norn_mom_etbs_this_turn.clear();
            self.atraxa_gu_hand_by_entry.clear();
            self.breach_multiverse_mv_by_entry.clear();
            self.dack_notion_thief_draws_this_turn.clear();
            self.dack_notion_thief_discards_this_turn.clear();
            self.dack_breach_casts_this_turn.clear();
            self.single_creature_combat_this_turn.clear();
            self.single_knight_combat_this_turn.clear();
            self.single_equipped_combat_this_turn.clear();
            self.tribe_combat_this_turn.clear();
            self.total_combat_this_turn.clear();
            self.commander_combat_this_turn.clear();
            self.recent_damage_source_names_this_turn.clear();
            self.recent_damage_had_equipped_this_turn.clear();
            self.recent_damage_had_sorin_pw_this_turn.clear();
            self.emitted_once_this_turn.clear();
        }
    }

    fn credit(
        out: &mut BTreeMap<(SeatId, String), u64>,
        seat: SeatId,
        kind: impl Into<String>,
        delta: u64,
    ) {
        if delta == 0 {
            return;
        }
        let entry = out.entry((seat, kind.into())).or_insert(0);
        *entry = entry.saturating_add(delta);
    }

    fn credit_once_this_turn(
        &mut self,
        out: &mut BTreeMap<(SeatId, String), u64>,
        seat: SeatId,
        kind: &'static str,
    ) {
        if self.emitted_once_this_turn.insert((seat, kind)) {
            Self::credit(out, seat, kind, 1);
        }
    }

    fn credit_once_per_game(
        &mut self,
        out: &mut BTreeMap<(SeatId, String), u64>,
        seat: SeatId,
        kind: &'static str,
    ) {
        if self.emitted_once_per_game.insert((seat, kind)) {
            Self::credit(out, seat, kind, 1);
        }
    }

    /// Observe one accepted native transition and emit all derived `MilestoneFact` deltas.
    pub fn evaluate_transition(
        &mut self,
        state: &GameState,
        journal: &RulesJournal,
    ) -> Vec<MilestoneFact> {
        let mut out: BTreeMap<(SeatId, String), u64> = BTreeMap::new();
        let turn_number = state.turn().map_or(0, |t| t.position().number);
        let active_seat = state.execution().window().active_player();
        let participants = state.execution().window().original_participants();
        let is_combat_step = state.turn().is_some_and(|t| {
            matches!(
                t.position().step,
                Step::BeginningCombat
                    | Step::DeclareAttackers
                    | Step::DeclareBlockers
                    | Step::CombatDamage
                    | Step::EndCombat
            )
        });
        self.reset_turn_if_needed(turn_number, active_seat, participants, &mut out);

        // Seed starting life and track minimum life total & comebacks per seat.
        for &seat in participants {
            if let Some(life) = state
                .execution()
                .life_total(seat)
                .and_then(rules_int_to_i64)
            {
                self.starting_life.entry(seat).or_insert(life);
                let min_entry = self.min_life_seen.entry(seat).or_insert(life);
                if life < *min_entry {
                    *min_entry = life;
                }
                if life <= 5 {
                    self.dropped_to_5_or_less.insert(seat);
                } else if life >= 30 && self.dropped_to_5_or_less.contains(&seat) {
                    self.credit_once_per_game(&mut out, seat, "native:lifegain-comeback-5-to-30");
                }
            }
        }

        let evaluated = state.execution().evaluated_characteristics().ok();
        let vocab = state.execution().creature_vocabulary();
        self.refresh_object_and_stack_caches(state, evaluated.as_ref(), journal);

        for record in &journal.records {
            let RulesRecord::Event(event) = record else {
                continue;
            };
            let mut creatures_removed_in_event: BTreeMap<SeatId, u64> = BTreeMap::new();
            let event_actor = self.resolve_event_actor(&event.cause, state);

            for occurrence in &event.occurrences {
                match &occurrence.value {
                    RulesOccurrence::CastCompleted(cast) => {
                        let seat = cast.controller();
                        let spell = cast.spell();
                        let mv = rules_int_to_u64(cast.mana_value()).unwrap_or(0);

                        Self::credit(&mut out, seat, "native:cast-any", 1);
                        *self.total_spells_cast_this_game.entry(seat).or_insert(0) += 1;

                        if seat == active_seat {
                            self.active_seat_cast_on_turn = true;
                            *self.casts_on_own_turn.entry(seat).or_insert(0) += 1;
                        } else {
                            *self.casts_on_opponent_turn.entry(seat).or_insert(0) += 1;
                            Self::credit(&mut out, seat, "native:cast-opponent-turn", 1);
                        }
                        if is_combat_step {
                            Self::credit(&mut out, seat, "native:cast-in-combat", 1);
                        }

                        // Owned vs stolen spell tracking (Grand Larceny).
                        if spell.object.owner() != seat {
                            Self::credit(&mut out, seat, "native:cast-opponent-card", 1);
                            *self.stolen_spells_cast_this_game.entry(seat).or_insert(0) += 1;
                            let turn_stolen = {
                                let entry =
                                    self.stolen_spells_cast_this_turn.entry(seat).or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if turn_stolen >= 5 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    seat,
                                    "native:cast-5-opponent-cards-single-turn",
                                );
                            }
                        } else {
                            *self.own_spells_cast_this_game.entry(seat).or_insert(0) += 1;
                        }

                        // Color facts & Domain / WUBRG tracking.
                        if spell.colors.is_empty() {
                            Self::credit(&mut out, seat, "native:cast-colorless", 1);
                        } else {
                            if spell.colors.len() >= 2 {
                                Self::credit(&mut out, seat, "native:cast-multicolor", 1);
                            }
                            if spell.colors.len() == 1
                                && let Some(&only_color) = spell.colors.iter().next()
                            {
                                let mono = self.monocolors_cast_this_game.entry(seat).or_default();
                                mono.insert(only_color);
                                if mono.len() >= 5 {
                                    self.credit_once_per_game(
                                        &mut out,
                                        seat,
                                        "native:cast-all-5-monocolors-game",
                                    );
                                }
                            }
                            if spell.colors.len() >= 5 {
                                Self::credit(&mut out, seat, "native:cast-5-color-spell", 1);
                                let game_wubrg = {
                                    let entry =
                                        self.wubrg_spells_cast_this_game.entry(seat).or_insert(0);
                                    *entry += 1;
                                    *entry
                                };
                                if game_wubrg >= 3 {
                                    self.credit_once_per_game(
                                        &mut out,
                                        seat,
                                        "native:cast-3-wubrg-single-game",
                                    );
                                }
                                let turn_wubrg = {
                                    let entry =
                                        self.wubrg_spells_cast_this_turn.entry(seat).or_insert(0);
                                    *entry += 1;
                                    *entry
                                };
                                if turn_wubrg >= 2 {
                                    self.hit_2_wubrg_single_turn.insert(seat);
                                }
                            }
                            for &color in &spell.colors {
                                self.colors_cast_this_game
                                    .entry(seat)
                                    .or_default()
                                    .insert(color);
                                self.colors_cast_this_turn
                                    .entry(seat)
                                    .or_default()
                                    .insert(color);
                                let kind = match color {
                                    Color::White => "native:cast-color:w",
                                    Color::Blue => "native:cast-color:u",
                                    Color::Black => "native:cast-color:b",
                                    Color::Red => "native:cast-color:r",
                                    Color::Green => "native:cast-color:g",
                                };
                                Self::credit(&mut out, seat, kind, 1);
                            }
                        }

                        // Card-type & subtype facts.
                        let is_instant = spell.types.contains(&CardType::Instant);
                        let is_sorcery = spell.types.contains(&CardType::Sorcery);
                        if is_instant {
                            Self::credit(&mut out, seat, "native:cast-type:instant", 1);
                        }
                        if is_instant || is_sorcery {
                            Self::credit(&mut out, seat, "native:cast-instant-sorcery", 1);
                        }
                        if spell.types.contains(&CardType::Creature) {
                            Self::credit(&mut out, seat, "native:cast-type:creature", 1);
                            if spell
                                .current_power_toughness
                                .as_ref()
                                .and_then(|pt| rules_int_to_i64(&pt.power))
                                .is_some_and(|p| p >= 6)
                            {
                                Self::credit(&mut out, seat, "native:cast-power-6-plus", 1);
                            }
                            for &sub in &spell.creature_subtypes {
                                let count = {
                                    let entry =
                                        self.tribe_casts_this_turn.entry((seat, sub)).or_insert(0);
                                    *entry += 1;
                                    *entry
                                };
                                if count >= 3 {
                                    self.credit_once_this_turn(
                                        &mut out,
                                        seat,
                                        "native:cast-3-same-tribe-single-turn",
                                    );
                                }
                            }
                        }
                        if spell.types.contains(&CardType::Planeswalker) {
                            Self::credit(&mut out, seat, "native:cast-type:planeswalker", 1);
                        }
                        if spell.types.contains(&CardType::Enchantment) {
                            Self::credit(&mut out, seat, "native:cast-type:enchantment", 1);
                            if spell
                                .enchantment_subtypes
                                .contains(&EnchantmentSubtype::Aura)
                                || spell
                                    .enchantment_subtypes
                                    .contains(&EnchantmentSubtype::Saga)
                            {
                                Self::credit(&mut out, seat, "native:cast-aura-or-saga", 1);
                            }
                            let turn_ench = {
                                let entry =
                                    self.enchantments_cast_this_turn.entry(seat).or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if turn_ench >= 6 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    seat,
                                    "native:cast-6-enchantments-single-turn",
                                );
                            }
                        } else {
                            *self.non_enchantment_spells_cast.entry(seat).or_insert(0) += 1;
                        }
                        if spell.types.contains(&CardType::Artifact) {
                            Self::credit(&mut out, seat, "native:cast-type:artifact", 1);
                            if spell
                                .artifact_subtypes
                                .contains(&ArtifactSubtype::Equipment)
                            {
                                Self::credit(&mut out, seat, "native:cast-subtype:equipment", 1);
                            }
                            if mv == 0 {
                                Self::credit(&mut out, seat, "native:cast-artifact-mv-0", 1);
                            }
                            if mv >= 6 {
                                Self::credit(&mut out, seat, "native:cast-artifact-6-plus", 1);
                            }
                            let turn_artifacts = {
                                let entry = self.artifacts_cast_this_turn.entry(seat).or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if turn_artifacts >= 10 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    seat,
                                    "native:cast-10-artifacts-single-turn",
                                );
                            }
                        }
                        if mv >= 6 {
                            self.cast_mv_6_plus_this_game.insert(seat);
                        }
                        if spell.commander_owner.is_some() {
                            Self::credit(&mut out, seat, "native:cast-commander", 1);
                        }

                        // Eldrazi & Wave 3 Iconic Tribes subtype tracking.
                        if is_eldrazi_appearance(vocab, spell) {
                            Self::credit(&mut out, seat, "native:cast-subtype:eldrazi", 1);
                            if mv >= 10 {
                                Self::credit(&mut out, seat, "native:cast-eldrazi-mv-10-plus", 1);
                                if turn_number <= 4 {
                                    self.credit_once_this_turn(
                                        &mut out,
                                        seat,
                                        "native:cast-eldrazi-mv-10-turn-4",
                                    );
                                }
                                let turn_titans = {
                                    let entry =
                                        self.eldrazi_mv_10_cast_this_turn.entry(seat).or_insert(0);
                                    *entry += 1;
                                    *entry
                                };
                                if turn_titans >= 2 {
                                    self.credit_once_this_turn(
                                        &mut out,
                                        seat,
                                        "native:cast-2-eldrazi-mv-10-single-turn",
                                    );
                                }
                            }
                        }

                        let is_goblin = has_subtype(vocab, &spell.creature_subtypes, "Goblin");
                        let is_merfolk = has_subtype(vocab, &spell.creature_subtypes, "Merfolk");
                        let is_cleric = has_subtype(vocab, &spell.creature_subtypes, "Cleric");
                        let is_elf = has_subtype(vocab, &spell.creature_subtypes, "Elf");
                        let is_vampire = has_subtype(vocab, &spell.creature_subtypes, "Vampire");
                        let is_dragon = has_subtype(vocab, &spell.creature_subtypes, "Dragon");
                        let is_knight = has_subtype(vocab, &spell.creature_subtypes, "Knight");

                        if is_goblin {
                            Self::credit(&mut out, seat, "native:cast-subtype:goblin", 1);
                        }
                        if is_merfolk {
                            Self::credit(&mut out, seat, "native:cast-subtype:merfolk", 1);
                        }
                        if is_cleric {
                            Self::credit(&mut out, seat, "native:cast-subtype:cleric", 1);
                        }
                        if is_elf {
                            Self::credit(&mut out, seat, "native:cast-subtype:elf", 1);
                        }
                        if is_vampire {
                            Self::credit(&mut out, seat, "native:cast-subtype:vampire", 1);
                        }
                        if is_dragon {
                            Self::credit(&mut out, seat, "native:cast-subtype:dragon", 1);
                        }
                        if is_knight {
                            Self::credit(&mut out, seat, "native:cast-subtype:knight", 1);
                        }

                        if spell.types.contains(&CardType::Creature) {
                            if is_merfolk {
                                *self
                                    .merfolk_creatures_cast_this_game
                                    .entry(seat)
                                    .or_insert(0) += 1;
                            } else {
                                *self
                                    .non_merfolk_creatures_cast_this_game
                                    .entry(seat)
                                    .or_insert(0) += 1;
                            }
                            if is_cleric {
                                *self
                                    .cleric_creatures_cast_this_game
                                    .entry(seat)
                                    .or_insert(0) += 1;
                            } else {
                                *self
                                    .non_cleric_creatures_cast_this_game
                                    .entry(seat)
                                    .or_insert(0) += 1;
                            }
                        }

                        // Elf-mana X>=10 spell (Elven Court Step 4).
                        if self.elf_mana_produced_this_turn.contains(&seat) {
                            let chosen_x = state
                                .execution()
                                .window()
                                .entries()
                                .iter()
                                .find(|e| e.id() == cast.entry())
                                .and_then(|e| e.chosen_x())
                                .and_then(rules_int_to_u64)
                                .unwrap_or(0);
                            if chosen_x >= 10 {
                                self.credit_once_per_game(
                                    &mut out,
                                    seat,
                                    "native:elf-mana-x-10-spell",
                                );
                            }
                        }

                        // Card-specific slugs, staple groups, and Wave 3 signature casts.
                        for name in spell.current_names.iter() {
                            let raw = name.as_str();
                            let slug = card_name_to_slug(raw);
                            if !slug.is_empty() {
                                Self::credit(&mut out, seat, format!("native:cast-card:{slug}"), 1);
                            }
                            emit_staple_cast_facts(&mut out, seat, raw);
                            if matches!(raw, "Dragonstorm" | "Dragon's Approach") {
                                self.cast_dragonstorm_or_approach_this_turn.insert(seat);
                            }
                            if raw == "Josu Vess, Lich Knight" {
                                let kicked = state
                                    .execution()
                                    .window()
                                    .entries()
                                    .iter()
                                    .find(|e| e.id() == cast.entry())
                                    .is_some_and(|e| !e.kicker_choices().is_empty())
                                    || evaluated
                                        .as_ref()
                                        .and_then(|e| e.objects.get(&spell.object.id()))
                                        .is_some_and(|c| c.kicked);
                                if kicked {
                                    let count = {
                                        let entry = self
                                            .kicked_josu_vess_casts_game
                                            .entry(seat)
                                            .or_insert(0);
                                        *entry += 1;
                                        *entry
                                    };
                                    if count >= 2 {
                                        self.credit_once_per_game(
                                            &mut out,
                                            seat,
                                            "native:cast-2-kicked-josu-vess-game",
                                        );
                                    }
                                }
                            }
                        }

                        // Per-turn storm & 5-color turn thresholds.
                        let turn_spells = {
                            let entry = self.spells_cast_this_turn.entry(seat).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if turn_spells >= 5 {
                            self.credit_once_this_turn(&mut out, seat, "native:storm-5-turn");
                            if self
                                .colors_cast_this_turn
                                .get(&seat)
                                .is_some_and(|c| c.len() >= 5)
                            {
                                self.credit_once_this_turn(
                                    &mut out,
                                    seat,
                                    "native:cast-5-spells-all-5-colors-turn",
                                );
                            }
                        }
                        if turn_spells >= 12 {
                            self.credit_once_this_turn(&mut out, seat, "native:storm-12-turn");
                        }
                        if turn_spells >= 25 {
                            self.credit_once_this_turn(&mut out, seat, "native:storm-25-turn");
                        }
                    }

                    RulesOccurrence::ZoneChange(zone) => {
                        match &zone.reason {
                            ZoneReason::LandPlay => {
                                if let Some(seat) = zone.after.object.controller() {
                                    Self::credit(&mut out, seat, "native:land-play", 1);
                                    if !zone.after.current_supertypes.contains(&Supertype::Basic) {
                                        Self::credit(
                                            &mut out,
                                            seat,
                                            "native:nonbasic-land-play",
                                            1,
                                        );
                                    }
                                    if matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                                    {
                                        Self::credit(
                                            &mut out,
                                            seat,
                                            "native:land-from-graveyard",
                                            1,
                                        );
                                    }
                                    for name in zone.after.current_names.iter() {
                                        if matches!(
                                            name.as_str(),
                                            "Eldrazi Temple" | "Urza's Tower"
                                        ) {
                                            Self::credit(
                                                &mut out,
                                                seat,
                                                "native:eldrazi-staple",
                                                1,
                                            );
                                        }
                                    }
                                }
                            }
                            ZoneReason::CastAnnouncement => {
                                if matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                                    && let Some(seat) = zone.after.object.controller()
                                {
                                    Self::credit(&mut out, seat, "native:cast-from-graveyard", 1);
                                    let gy_casts = {
                                        let entry =
                                            self.graveyard_casts_this_turn.entry(seat).or_insert(0);
                                        *entry += 1;
                                        *entry
                                    };
                                    if gy_casts >= 5 {
                                        self.credit_once_this_turn(
                                            &mut out,
                                            seat,
                                            "native:cast-from-graveyard-5-single-turn",
                                        );
                                    }
                                    if has_subtype(vocab, &zone.after.creature_subtypes, "Knight") {
                                        let gy_knights = {
                                            let entry = self
                                                .knights_cast_from_graveyard_game
                                                .entry(seat)
                                                .or_insert(0);
                                            *entry += 1;
                                            *entry
                                        };
                                        if gy_knights >= 5 {
                                            self.credit_once_per_game(
                                                &mut out,
                                                seat,
                                                "native:cast-5-knights-graveyard-game",
                                            );
                                        }
                                    }
                                }
                            }
                            ZoneReason::Draw { player } => {
                                Self::credit(&mut out, *player, "native:card-drawn", 1);
                                if let Some(eval) = &evaluated
                                    && count_controlled_subtype(eval, vocab, *player, "Merfolk")
                                        >= 3
                                {
                                    Self::credit(
                                        &mut out,
                                        *player,
                                        "native:draw-with-3-merfolk",
                                        1,
                                    );
                                }
                                let drawn = {
                                    let entry =
                                        self.cards_drawn_this_turn.entry(*player).or_insert(0);
                                    *entry += 1;
                                    *entry
                                };
                                if drawn >= 12
                                    && let Some(eval) = &evaluated
                                    && count_controlled_type(eval, *player, CardType::Enchantment)
                                        >= 6
                                {
                                    self.credit_once_this_turn(
                                        &mut out,
                                        *player,
                                        "native:draw-12-with-6-enchantments",
                                    );
                                }
                            }
                            ZoneReason::Mill { player } => {
                                if let Some(actor) = event_actor {
                                    if actor == *player {
                                        Self::credit(&mut out, actor, "native:self-mill", 1);
                                    } else {
                                        Self::credit(&mut out, actor, "native:mill-opponent", 1);
                                        let milled = {
                                            let entry = self
                                                .mill_opponent_this_turn
                                                .entry(actor)
                                                .or_insert(0);
                                            *entry += 1;
                                            *entry
                                        };
                                        if milled >= 20 {
                                            self.credit_once_this_turn(
                                                &mut out,
                                                actor,
                                                "native:mill-20-single-turn",
                                            );
                                        }
                                        if milled >= 50 {
                                            self.credit_once_this_turn(
                                                &mut out,
                                                actor,
                                                "native:mill-50-single-turn",
                                            );
                                        }
                                    }
                                }
                            }
                            ZoneReason::Discard { player } => {
                                if let Some(actor) = event_actor
                                    && actor != *player
                                {
                                    Self::credit(&mut out, actor, "native:discard-opponent", 1);
                                }
                            }
                            ZoneReason::Sacrifice { player } => {
                                Self::credit(&mut out, *player, "native:sacrifice", 1);
                                if zone.before.types.contains(&CardType::Creature) {
                                    self.record_creature_sacrifice(&mut out, *player);
                                }
                                self.record_wave3_sacrifice(&mut out, vocab, *player, &zone.before);
                                if let Some(actor) = event_actor
                                    && actor != *player
                                {
                                    self.record_opponent_sacrifice(&mut out, actor);
                                }
                            }
                            ZoneReason::SacrificeCost => {
                                if let Some(seat) = zone.before.object.controller() {
                                    Self::credit(&mut out, seat, "native:sacrifice", 1);
                                    if zone.before.types.contains(&CardType::Creature) {
                                        self.record_creature_sacrifice(&mut out, seat);
                                    }
                                    self.record_wave3_sacrifice(
                                        &mut out,
                                        vocab,
                                        seat,
                                        &zone.before,
                                    );
                                }
                            }
                            ZoneReason::ReturnFromGraveyardToBattlefield
                            | ZoneReason::UnearthReturn
                            | ZoneReason::PersistReturn
                            | ZoneReason::UndyingReturn => {
                                if zone.after.types.contains(&CardType::Creature)
                                    && let Some(seat) = zone.after.object.controller()
                                {
                                    Self::credit(&mut out, seat, "native:reanimate-creature", 1);
                                    if has_subtype(vocab, &zone.after.creature_subtypes, "Cleric") {
                                        Self::credit(
                                            &mut out,
                                            seat,
                                            "native:reanimate-subtype:cleric",
                                            1,
                                        );
                                    }
                                    let turn_reanim = {
                                        let entry =
                                            self.reanimated_this_turn.entry(seat).or_insert(0);
                                        *entry += 1;
                                        *entry
                                    };
                                    if turn_reanim >= 3 {
                                        self.credit_once_this_turn(
                                            &mut out,
                                            seat,
                                            "native:reanimate-3-single-turn",
                                        );
                                    }
                                }
                            }
                            ZoneReason::ExileToBattlefield | ZoneReason::ReturnFromLinkedExile => {
                                if let Some(seat) = zone.after.object.controller() {
                                    Self::credit(&mut out, seat, "native:blink-permanent", 1);
                                    if seat != active_seat {
                                        Self::credit(
                                            &mut out,
                                            seat,
                                            "native:blink-opponent-turn",
                                            1,
                                        );
                                    }
                                    let turn_blinks = {
                                        let entry = self.blinks_this_turn.entry(seat).or_insert(0);
                                        *entry += 1;
                                        *entry
                                    };
                                    if turn_blinks >= 6 {
                                        self.credit_once_this_turn(
                                            &mut out,
                                            seat,
                                            "native:blink-6-single-turn",
                                        );
                                    }
                                    if let Some(card_id) = zone.after.object.card_id() {
                                        let per_card = {
                                            let entry = self
                                                .card_blinks_this_turn
                                                .entry((seat, card_id))
                                                .or_insert(0);
                                            *entry += 1;
                                            *entry
                                        };
                                        if per_card >= 5 {
                                            self.credit_once_this_turn(
                                                &mut out,
                                                seat,
                                                "native:same-card-blinked-5-single-turn",
                                            );
                                        }
                                    }
                                }
                            }
                            ZoneReason::Countered => {
                                if let Some(actor) = event_actor
                                    && zone.before.object.controller() != Some(actor)
                                {
                                    Self::credit(&mut out, actor, "native:spell-countered", 1);
                                    *self.spells_countered_this_game.entry(actor).or_insert(0) += 1;
                                    if let Some(eval) = &evaluated
                                        && count_controlled_subtype(eval, vocab, actor, "Merfolk")
                                            >= 1
                                    {
                                        Self::credit(
                                            &mut out,
                                            actor,
                                            "native:counter-with-merfolk",
                                            1,
                                        );
                                    }
                                }
                            }
                            ZoneReason::Destroyed => {
                                if zone.before.object.zone() == ObjectZone::Battlefield
                                    && let Some(actor) = event_actor
                                {
                                    if zone.before.object.controller() != Some(actor) {
                                        Self::credit(
                                            &mut out,
                                            actor,
                                            "native:remove-opponent-permanent",
                                            1,
                                        );
                                        if zone.before.types.contains(&CardType::Creature) {
                                            Self::credit(
                                                &mut out,
                                                actor,
                                                "native:remove-opponent-creature",
                                                1,
                                            );
                                        }
                                        if zone.before.types.contains(&CardType::Land) {
                                            Self::credit(
                                                &mut out,
                                                actor,
                                                "native:destroy-opponent-land",
                                                1,
                                            );
                                            self.record_opponent_land_removed(&mut out, actor);
                                        }
                                    }
                                    if zone.before.types.contains(&CardType::Creature) {
                                        *creatures_removed_in_event.entry(actor).or_insert(0) += 1;
                                    }
                                }
                            }
                            ZoneReason::ExiledByEffect => {
                                if zone.before.object.zone() == ObjectZone::Battlefield
                                    && let Some(actor) = event_actor
                                {
                                    if zone.before.object.controller() != Some(actor) {
                                        Self::credit(&mut out, actor, "native:permanent-exiled", 1);
                                        Self::credit(
                                            &mut out,
                                            actor,
                                            "native:remove-opponent-permanent",
                                            1,
                                        );
                                        if zone.before.types.contains(&CardType::Creature) {
                                            Self::credit(
                                                &mut out,
                                                actor,
                                                "native:remove-opponent-creature",
                                                1,
                                            );
                                        }
                                        if zone.before.types.contains(&CardType::Land) {
                                            self.record_opponent_land_removed(&mut out, actor);
                                        }
                                    }
                                    if zone.before.types.contains(&CardType::Creature) {
                                        *creatures_removed_in_event.entry(actor).or_insert(0) += 1;
                                    }
                                }
                            }
                            _ => {}
                        }

                        // Own creature dying (Aristocrats) & Knight combat-kill survival tracking.
                        if zone.before.object.zone() == ObjectZone::Battlefield
                            && matches!(zone.after.object.zone(), ObjectZone::Graveyard(_))
                            && zone.before.types.contains(&CardType::Creature)
                        {
                            if let Some(seat) = zone.before.object.controller() {
                                Self::credit(&mut out, seat, "native:own-creature-died", 1);
                            }
                            if let Some(attackers) = self
                                .knight_damaged_creatures_this_turn
                                .remove(&zone.before.object.id())
                                && let Some(eval) = &evaluated
                            {
                                let mut credited_seats: BTreeSet<SeatId> = BTreeSet::new();
                                for (knight_seat, knight_obj) in attackers {
                                    if zone.before.object.controller() != Some(knight_seat)
                                        && eval.objects.get(&knight_obj).is_some_and(|c| {
                                            c.zone == ObjectZone::Battlefield
                                                && c.controller == Some(knight_seat)
                                        })
                                        && credited_seats.insert(knight_seat)
                                    {
                                        Self::credit(
                                            &mut out,
                                            knight_seat,
                                            "native:knight-combat-kill-survive",
                                            1,
                                        );
                                    }
                                }
                            }
                        }

                        // Non-cast creature entry tracking (Clerics cult summon, Elves, Vampires, Dragons).
                        if zone.after.object.zone() == ObjectZone::Battlefield
                            && zone.before.object.zone() != ObjectZone::Battlefield
                            && zone.before.object.zone() != ObjectZone::Stack
                            && let Some(seat) = zone.after.object.controller()
                        {
                            let entry_mv = evaluated
                                .as_ref()
                                .and_then(|e| e.objects.get(&zone.after.object.id()))
                                .and_then(|c| rules_int_to_u64(&c.defined.mana_value))
                                .unwrap_or(0);
                            if zone.after.types.contains(&CardType::Creature) {
                                if entry_mv >= 7
                                    && let Some(eval) = &evaluated
                                    && count_controlled_subtype(eval, vocab, seat, "Elf") >= 3
                                {
                                    self.credit_once_per_game(
                                        &mut out,
                                        seat,
                                        "native:elf-cheat-mv-7-creature",
                                    );
                                }
                                if entry_mv >= 6
                                    && has_subtype(vocab, &zone.after.creature_subtypes, "Vampire")
                                {
                                    self.credit_once_per_game(
                                        &mut out,
                                        seat,
                                        "native:vampire-noncast-mv-6",
                                    );
                                }
                                if has_subtype(vocab, &zone.after.creature_subtypes, "Demon")
                                    && self
                                        .shadowborn_apostles_sacrificed_this_turn
                                        .get(&seat)
                                        .copied()
                                        .unwrap_or(0)
                                        >= 6
                                {
                                    self.credit_once_per_game(
                                        &mut out,
                                        seat,
                                        "native:cleric-cult-summon",
                                    );
                                }
                                if zone
                                    .after
                                    .current_names
                                    .iter()
                                    .any(|n| n.as_str() == "Scion of Darkness")
                                    && self
                                        .clerics_sacrificed_this_turn
                                        .get(&seat)
                                        .copied()
                                        .unwrap_or(0)
                                        >= 3
                                {
                                    self.credit_once_per_game(
                                        &mut out,
                                        seat,
                                        "native:cleric-cult-summon",
                                    );
                                }
                                if has_subtype(vocab, &zone.after.creature_subtypes, "Elf") {
                                    self.record_elf_noncast_entry(&mut out, seat);
                                }
                                if has_subtype(vocab, &zone.after.creature_subtypes, "Dragon") {
                                    self.record_dragon_noncast_entry(&mut out, seat);
                                    if self.cast_dragonstorm_or_approach_this_turn.contains(&seat) {
                                        self.credit_once_per_game(
                                            &mut out,
                                            seat,
                                            "native:dragon-via-storm-or-approach",
                                        );
                                    }
                                }
                            }
                        }

                        // Multi-land-per-turn & Landfall tracking.
                        if zone.after.object.zone() == ObjectZone::Battlefield
                            && zone.before.object.zone() != ObjectZone::Battlefield
                            && zone.after.types.contains(&CardType::Land)
                            && let Some(seat) = zone.after.object.controller()
                        {
                            let lands = {
                                let entry = self.lands_entered_this_turn.entry(seat).or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if lands >= 2 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    seat,
                                    "native:multi-land-turn",
                                );
                            }
                            if lands >= 6 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    seat,
                                    "native:lands-6-single-turn",
                                );
                            }
                        }
                    }

                    RulesOccurrence::TokenCreated { creator, after } => {
                        Self::credit(&mut out, *creator, "native:token-created-any", 1);
                        if after.types.contains(&CardType::Creature) {
                            Self::credit(&mut out, *creator, "native:token-created", 1);
                            if has_subtype(vocab, &after.creature_subtypes, "Elf") {
                                self.record_elf_noncast_entry(&mut out, *creator);
                            }
                            if has_subtype(vocab, &after.creature_subtypes, "Dragon") {
                                self.record_dragon_noncast_entry(&mut out, *creator);
                            }
                        }
                        if after.artifact_subtypes.contains(&ArtifactSubtype::Treasure)
                            && let Some(eval) = &evaluated
                            && count_controlled_subtype(eval, vocab, *creator, "Dragon") >= 1
                        {
                            Self::credit(&mut out, *creator, "native:treasure-with-dragon", 1);
                        }
                        let turn_tokens = {
                            let entry = self.tokens_created_this_turn.entry(*creator).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if turn_tokens >= 10 {
                            self.credit_once_this_turn(
                                &mut out,
                                *creator,
                                "native:tokens-10-single-turn",
                            );
                        }
                        if turn_tokens >= 25 {
                            self.credit_once_this_turn(
                                &mut out,
                                *creator,
                                "native:tokens-25-single-turn",
                            );
                        }
                    }

                    RulesOccurrence::Transformed { before, after } => {
                        if let Some(seat) = after.object.controller()
                            && (has_subtype(vocab, &before.creature_subtypes, "Vampire")
                                || has_subtype(vocab, &after.creature_subtypes, "Vampire"))
                        {
                            Self::credit(&mut out, seat, "native:transform-vampire", 1);
                        }
                    }

                    RulesOccurrence::StatusChange { change, reason } => {
                        let was_tapped = change.before.tapped() == Some(true);
                        let is_tapped = change.after.tapped() == Some(true);
                        if was_tapped != is_tapped
                            && !matches!(
                                reason,
                                StatusReason::UntapTurn
                                    | StatusReason::AttackDeclaration
                                    | StatusReason::ManaAbilityCost
                            )
                        {
                            // Untap Elves with abilities (Elven Court Step 2).
                            if was_tapped
                                && !is_tapped
                                && let Some(eval) = &evaluated
                                && let Some(chars) = eval.objects.get(&change.after.id())
                                && let Some(seat) = chars.controller
                                && has_subtype(vocab, &chars.current_creature_subtypes, "Elf")
                            {
                                Self::credit(&mut out, seat, "native:untap-elf-by-ability", 1);
                            }

                            // Tap or untap 10+ permanents in a single turn with Merfolk (Tide of Atlantis Step 6).
                            if let Some(actor) = event_actor.or_else(|| change.after.controller())
                                && let Some(eval) = &evaluated
                                && count_controlled_subtype(eval, vocab, actor, "Merfolk") >= 1
                            {
                                let count = {
                                    let entry =
                                        self.merfolk_tap_untap_this_turn.entry(actor).or_insert(0);
                                    *entry += 1;
                                    *entry
                                };
                                if count >= 10 {
                                    self.credit_once_this_turn(
                                        &mut out,
                                        actor,
                                        "native:merfolk-tap-untap-10-single-turn",
                                    );
                                }
                            }
                        }
                    }

                    RulesOccurrence::FinalSagaChapterCompleted { controller, .. } => {
                        Self::credit(&mut out, *controller, "native:saga-final-chapter", 1);
                    }

                    RulesOccurrence::CoinFlipped { player, won } => {
                        Self::credit(&mut out, *player, "native:coin-or-die-rolled", 1);
                        let turn_rolls = {
                            let entry = self.coin_or_die_this_turn.entry(*player).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if turn_rolls >= 10 {
                            self.credit_once_this_turn(
                                &mut out,
                                *player,
                                "native:coin-or-die-10-single-turn",
                            );
                        }
                        if *won {
                            Self::credit(&mut out, *player, "native:coin-flip-won", 1);
                            *self.coin_flips_won_this_game.entry(*player).or_insert(0) += 1;
                            let turn_won = {
                                let entry =
                                    self.coin_flips_won_this_turn.entry(*player).or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if turn_won >= 5 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    *player,
                                    "native:coin-flips-won-5-single-turn",
                                );
                            }
                        }
                    }

                    RulesOccurrence::DieRolled {
                        player,
                        sides,
                        result,
                    } => {
                        Self::credit(&mut out, *player, "native:coin-or-die-rolled", 1);
                        let turn_rolls = {
                            let entry = self.coin_or_die_this_turn.entry(*player).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if turn_rolls >= 10 {
                            self.credit_once_this_turn(
                                &mut out,
                                *player,
                                "native:coin-or-die-10-single-turn",
                            );
                        }
                        if *sides >= 4 && result == sides {
                            Self::credit(&mut out, *player, "native:die-roll-max", 1);
                            *self.die_max_rolls_this_game.entry(*player).or_insert(0) += 1;
                        }
                    }

                    RulesOccurrence::TriggeredAbilityPlaced {
                        ability_controller,
                        cause,
                        ..
                    } => {
                        if *cause == TriggeredAbilityCause::Entering {
                            Self::credit(&mut out, *ability_controller, "native:etb-triggered", 1);
                            let turn_etb = {
                                let entry = self
                                    .etb_triggers_this_turn
                                    .entry(*ability_controller)
                                    .or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if turn_etb >= 20 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    *ability_controller,
                                    "native:etb-20-single-turn",
                                );
                            }
                        }
                    }

                    RulesOccurrence::ControllerChanged(change) => {
                        if let Some(new_ctrl) = change.after.controller()
                            && change.after.owner() != new_ctrl
                        {
                            Self::credit(&mut out, new_ctrl, "native:steal-permanent", 1);
                        }
                    }

                    RulesOccurrence::CopyCreated { controller, .. } => {
                        if event_actor.is_some_and(|a| a != *controller) {
                            Self::credit(&mut out, *controller, "native:copy-opponent-card", 1);
                        }
                    }

                    RulesOccurrence::AttachmentChanged { source, after, .. } => {
                        if after.is_some()
                            && let Some(chars) =
                                evaluated.as_ref().and_then(|e| e.objects.get(source))
                            && chars
                                .current_artifact_subtypes
                                .contains(&ArtifactSubtype::Equipment)
                            && let Some(seat) = chars.controller
                        {
                            Self::credit(&mut out, seat, "native:equip-attached", 1);
                            let turn_eq = {
                                let entry = self.equips_this_turn.entry(seat).or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if turn_eq >= 3 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    seat,
                                    "native:equip-3-single-turn",
                                );
                            }
                        }
                    }

                    RulesOccurrence::PermanentCounterChanged {
                        object,
                        before,
                        after,
                        ..
                    }
                    | RulesOccurrence::ChargeCountersChanged {
                        object,
                        before,
                        after,
                    }
                    | RulesOccurrence::SuspectCountersChanged {
                        object,
                        before,
                        after,
                    }
                    | RulesOccurrence::StorageCountersChanged {
                        object,
                        before,
                        after,
                    } => {
                        let b = rules_int_to_i64(before).unwrap_or(0);
                        let a = rules_int_to_i64(after).unwrap_or(0);
                        if a > b
                            && let Some(seat) = evaluated
                                .as_ref()
                                .and_then(|e| e.objects.get(object))
                                .and_then(|c| c.controller)
                        {
                            self.record_counters_placed(&mut out, seat, (a - b) as u64);
                        }
                    }

                    RulesOccurrence::CountersPlaced { object, added, .. } => {
                        let plus_one = rules_int_to_u64(&added.plus_one).unwrap_or(0);
                        let delta = plus_one + rules_int_to_u64(&added.minus_one).unwrap_or(0);
                        if delta > 0 {
                            *self.tracked_permanent_counters.entry(*object).or_insert(0) += delta;
                        }
                        if delta > 0
                            && let Some(chars) =
                                evaluated.as_ref().and_then(|e| e.objects.get(object))
                            && let Some(seat) = chars.controller
                        {
                            self.record_counters_placed(&mut out, seat, delta);
                            if plus_one > 0
                                && has_subtype(vocab, &chars.current_creature_subtypes, "Vampire")
                            {
                                Self::credit(
                                    &mut out,
                                    seat,
                                    "native:plus-one-counters-vampire",
                                    plus_one,
                                );
                            }
                        }
                    }

                    RulesOccurrence::DamageDealt {
                        damage,
                        source_subtypes,
                        kind,
                        ..
                    } => {
                        let amount = rules_int_to_u64(&damage.amount).unwrap_or(0);
                        if amount == 0 {
                            continue;
                        }
                        let seat = damage.source.controller();
                        let targets_opponent = matches!(
                            damage.target,
                            DamageRecipient::Player(target_seat) if target_seat != seat
                        );

                        if targets_opponent {
                            let turn_dmg = {
                                let entry = self.damage_dealt_this_turn.entry(seat).or_insert(0);
                                *entry = entry.saturating_add(amount);
                                *entry
                            };
                            if turn_dmg >= 15 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    seat,
                                    "native:damage-15-single-turn",
                                );
                            }
                            if turn_number <= 2 && turn_dmg >= 40 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    seat,
                                    "native:damage-40-on-turn-2",
                                );
                            }

                            let mut source_is_stolen = false;
                            let mut source_is_equipped = false;
                            let mut source_is_sorin = false;
                            if has_subtype(vocab, source_subtypes, "Goblin") {
                                *self.goblin_damage_this_turn.entry(seat).or_insert(0) += amount;
                            }
                            if let DamageSource::Object { object, .. } = &damage.source {
                                source_is_stolen = object.owner() != seat;
                                if let Some(snap) =
                                    self.resolve_object_snapshot(object.id(), evaluated.as_ref())
                                {
                                    if let Some(first_name) = snap.names.first() {
                                        self.last_damage_source_name
                                            .insert(seat, first_name.clone());
                                        self.recent_damage_source_names_this_turn
                                            .entry(seat)
                                            .or_default()
                                            .insert(first_name.clone());
                                        if snap.types.contains(&CardType::Planeswalker)
                                            && first_name.contains("Sorin")
                                        {
                                            source_is_sorin = true;
                                            self.recent_damage_had_sorin_pw_this_turn.insert(seat);
                                        }
                                    }
                                    if !has_subtype(vocab, source_subtypes, "Goblin")
                                        && (has_subtype(vocab, &snap.creature_subtypes, "Goblin")
                                            || snap.names.iter().any(|n| {
                                                n.contains("Goblin") || n.contains("Mogg")
                                            }))
                                    {
                                        *self.goblin_damage_this_turn.entry(seat).or_insert(0) +=
                                            amount;
                                    }
                                    if snap.types.contains(&CardType::Artifact) {
                                        let art_dmg =
                                            self.artifact_damage_this_turn.entry(seat).or_insert(0);
                                        *art_dmg = art_dmg.saturating_add(amount);
                                        if *art_dmg >= 50 {
                                            self.credit_once_this_turn(
                                                &mut out,
                                                seat,
                                                "native:artifact-source-damage-50-single-turn",
                                            );
                                        }
                                    }
                                }
                                if let Some(eval) = &evaluated {
                                    source_is_equipped =
                                        count_attached_equipment(eval, object.id()) > 0;
                                    if source_is_equipped {
                                        self.recent_damage_had_equipped_this_turn.insert(seat);
                                    }
                                }
                            }
                            self.last_damage_source_was_stolen
                                .insert(seat, source_is_stolen);
                            self.last_damage_source_was_equipped
                                .insert(seat, source_is_equipped);
                            self.last_damage_source_is_sorin
                                .insert(seat, source_is_sorin);

                            if source_is_stolen {
                                *self
                                    .stolen_card_damage_dealt_this_game
                                    .entry(seat)
                                    .or_insert(0) += amount;
                                let turn_stolen_dmg = {
                                    let entry =
                                        self.stolen_damage_this_turn.entry(seat).or_insert(0);
                                    *entry = entry.saturating_add(amount);
                                    *entry
                                };
                                if turn_stolen_dmg >= 20 {
                                    self.credit_once_this_turn(
                                        &mut out,
                                        seat,
                                        "native:stolen-damage-20-single-turn",
                                    );
                                }
                            } else {
                                *self
                                    .own_card_damage_dealt_this_game
                                    .entry(seat)
                                    .or_insert(0) += amount;
                            }
                        }

                        match kind {
                            DamageKind::Combat => {
                                // Track Knights dealing combat damage to opponent creatures (Knight's Oath Step 2).
                                if let DamageRecipient::Creature(victim_id) = damage.target
                                    && let DamageSource::Object { object, .. } = &damage.source
                                    && let Some(eval) = &evaluated
                                    && let Some(chars) = eval.objects.get(&object.id())
                                    && has_subtype(
                                        vocab,
                                        &chars.current_creature_subtypes,
                                        "Knight",
                                    )
                                {
                                    self.knight_damaged_creatures_this_turn
                                        .entry(victim_id)
                                        .or_default()
                                        .push((seat, object.id()));
                                }
                                if targets_opponent {
                                    Self::credit(&mut out, seat, "native:combat-damage", amount);
                                    let game_combat =
                                        self.combat_damage_dealt_this_game.entry(seat).or_insert(0);
                                    *game_combat = game_combat.saturating_add(amount);

                                    let tc = self.total_combat_this_turn.entry(seat).or_insert(0);
                                    *tc = tc.saturating_add(amount);
                                    if *tc >= 50 {
                                        self.credit_once_this_turn(
                                            &mut out,
                                            seat,
                                            "native:combat-damage-50-single-combat",
                                        );
                                    }

                                    if let DamageSource::Object { object, .. } = &damage.source {
                                        let per_creature = self
                                            .single_creature_combat_this_turn
                                            .entry((seat, object.id()))
                                            .or_insert(0);
                                        *per_creature = per_creature.saturating_add(amount);
                                        if *per_creature >= 20 {
                                            self.credit_once_this_turn(
                                                &mut out,
                                                seat,
                                                "native:single-creature-combat-20",
                                            );
                                        }

                                        let snap = self.resolve_object_snapshot(
                                            object.id(),
                                            evaluated.as_ref(),
                                        );
                                        let is_goblin =
                                            has_subtype(vocab, source_subtypes, "Goblin")
                                                || snap.as_ref().is_some_and(|s| {
                                                    has_subtype(
                                                        vocab,
                                                        &s.creature_subtypes,
                                                        "Goblin",
                                                    )
                                                });
                                        let is_merfolk =
                                            has_subtype(vocab, source_subtypes, "Merfolk")
                                                || snap.as_ref().is_some_and(|s| {
                                                    has_subtype(
                                                        vocab,
                                                        &s.creature_subtypes,
                                                        "Merfolk",
                                                    )
                                                });
                                        let is_knight =
                                            has_subtype(vocab, source_subtypes, "Knight")
                                                || snap.as_ref().is_some_and(|s| {
                                                    has_subtype(
                                                        vocab,
                                                        &s.creature_subtypes,
                                                        "Knight",
                                                    )
                                                });

                                        if is_goblin {
                                            Self::credit(
                                                &mut out,
                                                seat,
                                                "native:combat-damage-subtype:goblin",
                                                amount,
                                            );
                                        }
                                        if is_merfolk {
                                            *self
                                                .merfolk_combat_damage_this_turn
                                                .entry(seat)
                                                .or_insert(0) += amount;
                                        }
                                        if is_knight {
                                            let kd = self
                                                .single_knight_combat_this_turn
                                                .entry((seat, object.id()))
                                                .or_insert(0);
                                            *kd = kd.saturating_add(amount);
                                            if *kd >= 20 {
                                                self.credit_once_this_turn(
                                                    &mut out,
                                                    seat,
                                                    "native:single-knight-combat-20",
                                                );
                                            }
                                        }
                                        for &sub in source_subtypes {
                                            let td = self
                                                .tribe_combat_this_turn
                                                .entry((seat, sub))
                                                .or_insert(0);
                                            *td = td.saturating_add(amount);
                                            if *td >= 30 {
                                                self.credit_once_this_turn(
                                                    &mut out,
                                                    seat,
                                                    "native:combat-30-same-tribe",
                                                );
                                            }
                                        }

                                        if let Some(eval) = &evaluated
                                            && let Some(chars) = eval.objects.get(&object.id())
                                        {
                                            if chars.is_token {
                                                let tok_dmg = self
                                                    .token_combat_damage_this_turn
                                                    .entry(seat)
                                                    .or_insert(0);
                                                *tok_dmg = tok_dmg.saturating_add(amount);
                                            }
                                            if count_attached_equipment(eval, object.id()) > 0 {
                                                let eq_dmg = {
                                                    let entry = self
                                                        .single_equipped_combat_this_turn
                                                        .entry((seat, object.id()))
                                                        .or_insert(0);
                                                    *entry = entry.saturating_add(amount);
                                                    *entry
                                                };
                                                if eq_dmg >= 15 {
                                                    self.credit_once_this_turn(
                                                        &mut out,
                                                        seat,
                                                        "native:equipped-creature-combat-15",
                                                    );
                                                }
                                                if eq_dmg >= 40 {
                                                    self.credit_once_this_turn(
                                                        &mut out,
                                                        seat,
                                                        "native:equipped-creature-combat-40",
                                                    );
                                                }
                                            }
                                            if chars.commander_owner.is_some() {
                                                Self::credit(
                                                    &mut out,
                                                    seat,
                                                    "native:commander-combat-damage",
                                                    amount,
                                                );
                                                let ev_cmd = self
                                                    .commander_combat_this_turn
                                                    .entry(seat)
                                                    .or_insert(0);
                                                *ev_cmd = ev_cmd.saturating_add(amount);
                                                if *ev_cmd >= 21 {
                                                    self.credit_once_this_turn(
                                                        &mut out,
                                                        seat,
                                                        "native:commander-damage-21-single-combat",
                                                    );
                                                }
                                                let turn_cmd = self
                                                    .commander_damage_this_turn
                                                    .entry(seat)
                                                    .or_insert(0);
                                                *turn_cmd = turn_cmd.saturating_add(amount);
                                                if *turn_cmd >= 40 {
                                                    self.credit_once_this_turn(
                                                        &mut out,
                                                        seat,
                                                        "native:commander-damage-40-single-turn",
                                                    );
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            DamageKind::Noncombat => {
                                if targets_opponent {
                                    Self::credit(&mut out, seat, "native:noncombat-damage", amount);
                                    self.record_noncombat_opp_life_loss(
                                        &mut out,
                                        evaluated.as_ref(),
                                        vocab,
                                        seat,
                                        amount,
                                    );
                                    let mut goblin_source =
                                        has_subtype(vocab, source_subtypes, "Goblin");
                                    let mut dragon_source =
                                        has_subtype(vocab, source_subtypes, "Dragon");
                                    if let DamageSource::Object { object, .. } = &damage.source
                                        && let Some(snap) = self.resolve_object_snapshot(
                                            object.id(),
                                            evaluated.as_ref(),
                                        )
                                    {
                                        goblin_source = goblin_source
                                            || has_subtype(
                                                vocab,
                                                &snap.creature_subtypes,
                                                "Goblin",
                                            )
                                            || snap.names.iter().any(|n| {
                                                n.contains("Goblin") || n.contains("Mogg")
                                            });
                                        dragon_source = dragon_source
                                            || has_subtype(
                                                vocab,
                                                &snap.creature_subtypes,
                                                "Dragon",
                                            );
                                    }
                                    if goblin_source {
                                        Self::credit(
                                            &mut out,
                                            seat,
                                            "native:noncombat-damage-goblin-source",
                                            amount,
                                        );
                                    }
                                    if dragon_source {
                                        Self::credit(
                                            &mut out,
                                            seat,
                                            "native:noncombat-damage-subtype:dragon",
                                            amount,
                                        );
                                    }
                                }
                            }
                        }
                    }

                    RulesOccurrence::LifeChanged(change) => {
                        let amount = rules_int_to_u64(&change.amount).unwrap_or(0);
                        if amount == 0 {
                            continue;
                        }
                        if let Some(after) = rules_int_to_i64(&change.after) {
                            let min_entry =
                                self.min_life_seen.entry(change.player).or_insert(after);
                            if after < *min_entry {
                                *min_entry = after;
                            }
                            if after <= 5 {
                                self.dropped_to_5_or_less.insert(change.player);
                            } else if after >= 30
                                && self.dropped_to_5_or_less.contains(&change.player)
                            {
                                self.credit_once_per_game(
                                    &mut out,
                                    change.player,
                                    "native:lifegain-comeback-5-to-30",
                                );
                            }
                        }
                        match change.kind {
                            LifeChangeKind::Gain => {
                                Self::credit(&mut out, change.player, "native:lifegain-events", 1);
                                if let Some(eval) = &evaluated
                                    && count_controlled_subtype(
                                        eval,
                                        vocab,
                                        change.player,
                                        "Cleric",
                                    ) >= 3
                                {
                                    Self::credit(
                                        &mut out,
                                        change.player,
                                        "native:lifegain-with-3-clerics",
                                        amount,
                                    );
                                }
                                if change.player != active_seat {
                                    Self::credit(
                                        &mut out,
                                        change.player,
                                        "native:lifegain-opponent-turn",
                                        1,
                                    );
                                }
                                if change.lifelink.is_some() {
                                    let ll = {
                                        let entry = self
                                            .lifelink_gained_this_game
                                            .entry(change.player)
                                            .or_insert(0);
                                        *entry = entry.saturating_add(amount);
                                        *entry
                                    };
                                    if ll >= 30 {
                                        self.credit_once_per_game(
                                            &mut out,
                                            change.player,
                                            "native:lifelink-30-single-game",
                                        );
                                    }
                                }
                                let gained = {
                                    let entry = self
                                        .life_gained_this_turn
                                        .entry(change.player)
                                        .or_insert(0);
                                    *entry = entry.saturating_add(amount);
                                    *entry
                                };
                                if gained >= 80 {
                                    self.credit_once_this_turn(
                                        &mut out,
                                        change.player,
                                        "native:life-gained-80-single-turn",
                                    );
                                }
                            }
                            LifeChangeKind::Loss => {
                                if is_life_payment_cause(&event.cause, event_actor, change.player) {
                                    Self::credit(
                                        &mut out,
                                        change.player,
                                        "native:life-paid",
                                        amount,
                                    );
                                    let paid =
                                        self.life_paid_this_turn.entry(change.player).or_insert(0);
                                    *paid = paid.saturating_add(amount);
                                }
                                if let Some(actor) = event_actor
                                    && actor != change.player
                                    && !matches!(event.cause, EventCause::DamageDealt { .. })
                                {
                                    if let Some(src_name) = self
                                        .resolve_event_source(
                                            &event.cause,
                                            state,
                                            evaluated.as_ref(),
                                        )
                                        .and_then(|s| s.card_name)
                                    {
                                        self.last_noncombat_loss_source_name
                                            .insert(actor, src_name.clone());
                                        let is_sorin_pw = src_name.contains("Sorin")
                                            && !src_name.contains("Sorin's");
                                        if is_sorin_pw {
                                            self.last_damage_source_is_sorin.insert(actor, true);
                                            self.recent_damage_had_sorin_pw_this_turn.insert(actor);
                                        }
                                    }
                                    self.record_noncombat_opp_life_loss(
                                        &mut out,
                                        evaluated.as_ref(),
                                        vocab,
                                        actor,
                                        amount,
                                    );
                                }
                            }
                        }
                    }

                    RulesOccurrence::PlayerCounterChanged {
                        player,
                        kind: CounterKind::Poison,
                        before,
                        after,
                    } => {
                        let b = rules_int_to_i64(before).unwrap_or(0);
                        let a = rules_int_to_i64(after).unwrap_or(0);
                        if a > b
                            && let Some(seat) = event_actor
                            && seat != *player
                        {
                            let delta = (a - b) as u64;
                            Self::credit(&mut out, seat, "native:poison-given", delta);
                            let turn_poison = {
                                let entry = self.poison_given_this_turn.entry(seat).or_insert(0);
                                *entry = entry.saturating_add(delta);
                                *entry
                            };
                            if turn_poison >= 10 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    seat,
                                    "native:poison-10-single-turn",
                                );
                            }
                            if turn_poison >= 20 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    seat,
                                    "native:poison-20-single-turn",
                                );
                            }
                        }
                    }

                    RulesOccurrence::PlayerPoisoned {
                        player,
                        before,
                        after,
                        contributions,
                    } => {
                        let b = rules_int_to_i64(before).unwrap_or(0);
                        let a = rules_int_to_i64(after).unwrap_or(0);
                        if a > b {
                            let delta = (a - b) as u64;
                            let actor = contributions.first().map(|c| c.controller).or(event_actor);
                            if let Some(seat) = actor
                                && seat != *player
                            {
                                Self::credit(&mut out, seat, "native:poison-given", delta);
                                let turn_poison = {
                                    let entry =
                                        self.poison_given_this_turn.entry(seat).or_insert(0);
                                    *entry = entry.saturating_add(delta);
                                    *entry
                                };
                                if turn_poison >= 10 {
                                    self.credit_once_this_turn(
                                        &mut out,
                                        seat,
                                        "native:poison-10-single-turn",
                                    );
                                }
                                if turn_poison >= 20 {
                                    self.credit_once_this_turn(
                                        &mut out,
                                        seat,
                                        "native:poison-20-single-turn",
                                    );
                                }
                            }
                        }
                    }

                    RulesOccurrence::ExtraTurnCreated { player, .. } => {
                        Self::credit(&mut out, *player, "native:extra-turn-taken", 1);
                    }

                    RulesOccurrence::EmblemCreated { emblem } => {
                        let owner = emblem.controller;
                        let count = self.emblems_created_this_game.entry(owner).or_insert(0);
                        *count += 1;
                        if *count >= 2 {
                            self.credit_once_per_game(
                                &mut out,
                                owner,
                                "native:emblems-2-single-game",
                            );
                        }
                    }

                    RulesOccurrence::LoyaltyCountersChanged {
                        object,
                        before,
                        after,
                    } => {
                        let b = rules_int_to_i64(before).unwrap_or(0);
                        let a = rules_int_to_i64(after).unwrap_or(0);
                        if a >= 0 {
                            self.tracked_permanent_counters.insert(*object, a as u64);
                        }
                        if let Some(snap) =
                            self.resolve_object_snapshot(*object, evaluated.as_ref())
                            && let Some(seat) = snap.controller
                        {
                            if a > b {
                                self.record_counters_placed(&mut out, seat, (a - b) as u64);
                            }
                            if matches!(
                                event.cause,
                                EventCause::ActivatedAbilityCost { .. }
                                    | EventCause::ActivatedAbilityCompleted { .. }
                            ) {
                                Self::credit(&mut out, seat, "native:loyalty-activated", 1);
                                let turn_loyalty = {
                                    let entry =
                                        self.loyalty_activations_this_turn.entry(seat).or_insert(0);
                                    *entry += 1;
                                    *entry
                                };
                                if turn_loyalty >= 5 {
                                    self.credit_once_this_turn(
                                        &mut out,
                                        seat,
                                        "native:loyalty-5-single-turn",
                                    );
                                }
                                if b - a >= 6 {
                                    Self::credit(
                                        &mut out,
                                        seat,
                                        "native:loyalty-ultimate-6-plus",
                                        1,
                                    );
                                    if let Some(card_id) = snap.card_id {
                                        let ults = {
                                            let entry = self
                                                .walker_ults_per_card
                                                .entry((seat, card_id))
                                                .or_insert(0);
                                            *entry += 1;
                                            *entry
                                        };
                                        if ults >= 3 {
                                            self.credit_once_per_game(
                                                &mut out,
                                                seat,
                                                "native:same-walker-ult-3-single-game",
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }

                    RulesOccurrence::AttackersDeclared { membership, .. } => {
                        if membership.len() >= 10 {
                            self.credit_once_this_turn(
                                &mut out,
                                active_seat,
                                "native:attack-10-plus-creatures",
                            );
                        }
                        if let Some(eval) = &evaluated {
                            let mut token_attackers = 0u64;
                            let mut goblin_attackers = 0u64;
                            let mut keyword_knight_attackers = 0u64;
                            let mut tribe_attackers: BTreeMap<CreatureTypeId, u64> =
                                BTreeMap::new();
                            for atk in membership {
                                if let Some(chars) = eval.objects.get(&atk.combatant().object()) {
                                    if chars.is_token {
                                        token_attackers += 1;
                                    }
                                    if has_subtype(
                                        vocab,
                                        &chars.current_creature_subtypes,
                                        "Goblin",
                                    ) {
                                        goblin_attackers += 1;
                                    }
                                    if has_subtype(
                                        vocab,
                                        &chars.current_creature_subtypes,
                                        "Knight",
                                    ) && (chars.has_keyword(KeywordAbility::FirstStrike)
                                        || chars.has_keyword(KeywordAbility::DoubleStrike)
                                        || chars.has_keyword(KeywordAbility::Vigilance))
                                    {
                                        keyword_knight_attackers += 1;
                                    }
                                    for &sub in &chars.current_creature_subtypes {
                                        *tribe_attackers.entry(sub).or_insert(0) += 1;
                                    }
                                }
                            }
                            if token_attackers >= 15 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    active_seat,
                                    "native:attack-15-tokens",
                                );
                            }
                            if goblin_attackers >= 12 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    active_seat,
                                    "native:attack-12-goblins-single-combat",
                                );
                            }
                            if keyword_knight_attackers >= 8 {
                                self.credit_once_this_turn(
                                    &mut out,
                                    active_seat,
                                    "native:attack-8-keyword-knights",
                                );
                            }
                            if tribe_attackers.values().any(|&c| c >= 8) {
                                self.credit_once_this_turn(
                                    &mut out,
                                    active_seat,
                                    "native:attack-8-same-tribe",
                                );
                            }
                        }
                    }

                    RulesOccurrence::ManaProduced { production, .. } => {
                        let actor = production.recipient.unwrap_or(production.controller);
                        let total_amount: u64 = production
                            .produced
                            .values()
                            .filter_map(rules_int_to_u64)
                            .sum();
                        if total_amount > 0 {
                            if let Some(snap) =
                                self.resolve_object_snapshot(production.source, evaluated.as_ref())
                            {
                                if snap.types.contains(&CardType::Creature) {
                                    Self::credit(
                                        &mut out,
                                        actor,
                                        "native:mana-from-creature",
                                        total_amount,
                                    );
                                    if has_subtype(vocab, &snap.creature_subtypes, "Elf") {
                                        self.elf_mana_produced_this_turn.insert(actor);
                                    }
                                }
                                if snap.types.contains(&CardType::Artifact) {
                                    Self::credit(
                                        &mut out,
                                        actor,
                                        "native:mana-from-artifact",
                                        total_amount,
                                    );
                                    let t_mana = {
                                        let entry =
                                            self.artifact_mana_this_turn.entry(actor).or_insert(0);
                                        *entry = entry.saturating_add(total_amount);
                                        *entry
                                    };
                                    if turn_number <= 1 && t_mana >= 6 {
                                        self.credit_once_this_turn(
                                            &mut out,
                                            actor,
                                            "native:artifact-mana-6-on-turn-1",
                                        );
                                    }
                                }
                            }
                            let colorless_amount = production
                                .produced
                                .get(&ManaType::Colourless)
                                .and_then(rules_int_to_u64)
                                .unwrap_or(0);
                            if colorless_amount > 0 {
                                let c_mana = {
                                    let entry =
                                        self.colorless_mana_this_turn.entry(actor).or_insert(0);
                                    *entry = entry.saturating_add(colorless_amount);
                                    *entry
                                };
                                if c_mana >= 10 {
                                    self.credit_once_per_game(
                                        &mut out,
                                        actor,
                                        "native:tron-or-10-colorless-mana",
                                    );
                                }
                            }
                        }
                    }

                    _ => {}
                }
            }

            self.evaluate_wave4_event(
                state,
                evaluated.as_ref(),
                vocab,
                event,
                event_actor,
                active_seat,
                &mut out,
            );

            // Event-level aggregates (board wipes).
            for (seat, count) in creatures_removed_in_event {
                if count >= 4 {
                    Self::credit(&mut out, seat, "native:board-wipe-4-plus", 1);
                }
            }
        }

        // Board-state & graveyard threshold checks (evaluated once per game per seat).
        if let Some(eval) = &evaluated {
            self.evaluate_board_thresholds(state, eval, &mut out);
        }

        // Exact Win-Cause + Two-Tier Win Policy facts on game conclusion.
        if let Some((winner, cause)) = state.classify_win_cause(journal) {
            let ctx = build_winner_context(
                state,
                evaluated.as_ref(),
                winner,
                turn_number,
                &self.total_spells_cast_this_game,
                &self.tracked_permanent_counters,
            );
            self.emit_win_cause_facts(&mut out, winner, &cause, &ctx);
        }

        out.into_iter()
            .map(|((seat, kind), value)| MilestoneFact { seat, kind, value })
            .collect()
    }

    fn record_creature_sacrifice(
        &mut self,
        out: &mut BTreeMap<(SeatId, String), u64>,
        seat: SeatId,
    ) {
        Self::credit(out, seat, "native:sacrifice-creature", 1);
        let turn_sacs = {
            let entry = self.sacrificed_creatures_this_turn.entry(seat).or_insert(0);
            *entry += 1;
            *entry
        };
        if turn_sacs >= 6 {
            self.credit_once_this_turn(out, seat, "native:sacrifice-6-creatures-single-turn");
        }
        if turn_sacs >= 12 {
            self.credit_once_this_turn(out, seat, "native:sacrifice-12-creatures-single-turn");
        }
    }

    fn record_opponent_sacrifice(
        &mut self,
        out: &mut BTreeMap<(SeatId, String), u64>,
        actor: SeatId,
    ) {
        Self::credit(out, actor, "native:opponent-sacrificed", 1);
        let turn_sacs = {
            let entry = self.opponent_sacrificed_this_turn.entry(actor).or_insert(0);
            *entry += 1;
            *entry
        };
        if turn_sacs >= 6 {
            self.credit_once_this_turn(out, actor, "native:opponent-sac-6-single-turn");
        }
    }

    fn record_opponent_land_removed(
        &mut self,
        out: &mut BTreeMap<(SeatId, String), u64>,
        actor: SeatId,
    ) {
        Self::credit(out, actor, "native:remove-opponent-land", 1);
        let turn_lands = {
            let entry = self
                .opponent_lands_removed_this_turn
                .entry(actor)
                .or_insert(0);
            *entry += 1;
            *entry
        };
        if turn_lands >= 5 {
            self.credit_once_this_turn(out, actor, "native:remove-5-opponent-lands-single-turn");
        }
    }

    fn record_noncombat_opp_life_loss(
        &mut self,
        out: &mut BTreeMap<(SeatId, String), u64>,
        evaluated: Option<&EvaluatedCharacteristics>,
        vocab: &CreatureTypeVocabulary,
        actor: SeatId,
        amount: u64,
    ) {
        let total = {
            let entry = self
                .noncombat_opp_life_loss_this_turn
                .entry(actor)
                .or_insert(0);
            *entry = entry.saturating_add(amount);
            *entry
        };
        if total >= 10 {
            self.credit_once_this_turn(out, actor, "native:noncombat-life-loss-10-single-turn");
        }
        if total >= 25
            && let Some(eval) = evaluated
        {
            if count_controlled_subtype(eval, vocab, actor, "Cleric") >= 3 {
                self.credit_once_this_turn(out, actor, "native:cleric-drain-25-single-turn");
            }
            if count_controlled_subtype(eval, vocab, actor, "Vampire") >= 4 {
                self.credit_once_this_turn(out, actor, "native:vampire-drain-25-single-turn");
            }
        }
    }

    fn record_wave3_sacrifice(
        &mut self,
        out: &mut BTreeMap<(SeatId, String), u64>,
        vocab: &CreatureTypeVocabulary,
        seat: SeatId,
        before: &spellwake_engine::occurrence::SupportedAppearance,
    ) {
        if has_subtype(vocab, &before.creature_subtypes, "Goblin") {
            Self::credit(out, seat, "native:sacrifice-subtype:goblin", 1);
        }
        if has_subtype(vocab, &before.creature_subtypes, "Cleric") {
            *self.clerics_sacrificed_this_turn.entry(seat).or_insert(0) += 1;
        }
        if before
            .current_names
            .iter()
            .any(|n| n.as_str() == "Shadowborn Apostle")
        {
            *self
                .shadowborn_apostles_sacrificed_this_turn
                .entry(seat)
                .or_insert(0) += 1;
        }
        if before.artifact_subtypes.contains(&ArtifactSubtype::Blood) {
            Self::credit(out, seat, "native:sacrifice-blood-token", 1);
        }
    }

    fn record_elf_noncast_entry(
        &mut self,
        out: &mut BTreeMap<(SeatId, String), u64>,
        seat: SeatId,
    ) {
        let count = {
            let entry = self
                .elves_noncast_entered_this_turn
                .entry(seat)
                .or_insert(0);
            *entry += 1;
            *entry
        };
        if count >= 10 {
            self.credit_once_this_turn(out, seat, "native:elves-noncast-10-single-turn");
        }
    }

    fn record_dragon_noncast_entry(
        &mut self,
        out: &mut BTreeMap<(SeatId, String), u64>,
        seat: SeatId,
    ) {
        let count = {
            let entry = self
                .dragons_noncast_entered_this_turn
                .entry(seat)
                .or_insert(0);
            *entry += 1;
            *entry
        };
        if count >= 4 {
            self.credit_once_this_turn(out, seat, "native:dragons-noncast-4-single-turn");
        }
    }

    #[allow(clippy::too_many_arguments, clippy::cognitive_complexity)]
    fn evaluate_wave4_event(
        &mut self,
        state: &GameState,
        evaluated: Option<&EvaluatedCharacteristics>,
        vocab: &CreatureTypeVocabulary,
        event: &spellwake_engine::occurrence::RulesEvent,
        event_actor: Option<SeatId>,
        active_seat: SeatId,
        out: &mut BTreeMap<(SeatId, String), u64>,
    ) {
        let resolved_source = self.resolve_event_source(&event.cause, state, evaluated);
        let resolving_name = resolved_source.as_ref().and_then(|s| s.card_name.clone());
        let resolving_str = resolving_name.as_deref();
        let resolving_emblem = resolved_source.as_ref().and_then(|s| s.emblem_id);
        let event_entry_id = cause_stack_entry_id(&event.cause);
        let mut chandra_ignition_damage_in_event: BTreeMap<SeatId, u64> = BTreeMap::new();
        let mut elspeth_suns_champion_destroyed_in_event: BTreeMap<SeatId, u64> = BTreeMap::new();
        let mut bolas_legends_discards_in_event: BTreeMap<SeatId, u64> = BTreeMap::new();

        // Liliana Ch. 2: Demonic Pact upkeep trigger completes resolution.
        if matches!(event.cause, EventCause::ResolutionCompleted { .. })
            && resolving_str == Some("Demonic Pact")
            && let Some(actor) = event_actor
        {
            *self.demonic_pact_triggers_game.entry(actor).or_insert(0) += 1;
        }

        let controls_name_contains = |seat: SeatId, needle: &str| -> bool {
            evaluated.is_some_and(|eval| {
                eval.objects.values().any(|c| {
                    c.zone == ObjectZone::Battlefield
                        && c.controller == Some(seat)
                        && c.current_names.iter().any(|n| n.as_str().contains(needle))
                })
            })
        };
        let controls_exact_name = |seat: SeatId, exact: &str| -> bool {
            evaluated.is_some_and(|eval| {
                eval.objects.values().any(|c| {
                    c.zone == ObjectZone::Battlefield
                        && c.controller == Some(seat)
                        && c.current_names
                            .iter()
                            .any(|n| n.as_str().eq_ignore_ascii_case(exact))
                })
            })
        };

        // Eldrazi Ch. 3: Snapshot which seats currently control Eldrazi Monument on the battlefield.
        if let Some(eval) = evaluated {
            self.seats_with_eldrazi_monument = eval
                .objects
                .values()
                .filter(|c| {
                    c.zone == ObjectZone::Battlefield
                        && c.current_names
                            .iter()
                            .any(|n| n.as_str() == "Eldrazi Monument")
                })
                .filter_map(|c| c.controller)
                .collect();
        }
        // Dack Ch. 6: Track becoming the Monarch while controlling Dack Fayden.
        if let Some(monarch_seat) = state.execution().monarch()
            && controls_exact_name(monarch_seat, "Dack Fayden")
        {
            self.dack_became_monarch_game.insert(monarch_seat);
        }

        // Yawgmoth Ch. 19 (Bug #7): Yawgmoth's Will registers temporary graveyard-cast rules on resolution (no ContinuousEffectCreated).
        if matches!(
            event.cause,
            EventCause::ResolutionCompleted {
                completion: EntryCompletion::Resolved,
                ..
            }
        ) && let Some(actor) = event_actor
        {
            if resolving_str == Some("Yawgmoth's Will") {
                self.yawgmoth_will_active_this_turn.insert(actor);
            }
            if resolving_str == Some("Emrakul, the Promised End")
                && self.emrakul_promised_end_cast_game.contains(&actor)
            {
                self.credit_once_per_game(out, actor, "native:story:eldrazi-emrakul-promised-end");
            }
        }

        // Eldrazi Ch. 19 (Bug #4): Aura spell resolution attaches via characteristics.attach without emitting AttachmentChanged.
        if let Some(eval) = evaluated {
            let mut moon_credits = Vec::new();
            for c in eval.objects.values() {
                if c.zone == ObjectZone::Battlefield
                    && c.current_names
                        .iter()
                        .any(|n| n.as_str() == "Imprisoned in the Moon")
                    && let Some(seat) = c.controller
                    && controls_name_contains(seat, "Tamiyo")
                    && let Some(TargetRef::Object(target_id)) = c.attached_to
                    && self
                        .resolve_object_snapshot(target_id, Some(eval))
                        .is_some_and(|t| t.names.iter().any(|n| n == "Emrakul, the Promised End"))
                {
                    moon_credits.push(seat);
                }
            }
            for seat in moon_credits {
                self.credit_once_per_game(out, seat, "native:story:eldrazi-imprisoned-in-the-moon");
            }
        }

        for occurrence in &event.occurrences {
            match &occurrence.value {
                RulesOccurrence::CastCompleted(cast) => {
                    let seat = cast.controller();
                    let spell = cast.spell();
                    let total_spent = rules_int_to_u64(cast.total_mana_spent()).unwrap_or(0);
                    let chosen_x = state
                        .execution()
                        .window()
                        .entries()
                        .iter()
                        .find(|e| e.id() == cast.entry())
                        .and_then(|e| e.chosen_x())
                        .and_then(rules_int_to_u64)
                        .unwrap_or(0);

                    // Jace Ch. 10: Cast a Plotted spell from Jace Reawakened while controlling Loot, the Key to Everything.
                    if self
                        .jace_reawakened_plotted_objects
                        .get(&seat)
                        .is_some_and(|set| set.contains(&spell.object.id()))
                        && controls_exact_name(seat, "Loot, the Key to Everything")
                    {
                        self.credit_once_per_game(
                            out,
                            seat,
                            "native:story:jace-reawakened-plot-loot",
                        );
                    }

                    // Nahiri Ch. 9: Track casting Nahiri, Forged in Fury for just {R}{W} (2 mana spent) and free Equipment casts off her trigger.
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Nahiri, Forged in Fury")
                        && total_spent <= 2
                    {
                        self.nahiri_forged_cast_rw_game.insert(seat);
                    }
                    if spell
                        .artifact_subtypes
                        .contains(&ArtifactSubtype::Equipment)
                        && total_spent == 0
                        && self
                            .nahiri_forged_exiled_this_turn
                            .get(&seat)
                            .is_some_and(|set| set.contains(&spell.object.id()))
                    {
                        *self.nahiri_forged_free_equips_game.entry(seat).or_insert(0) += 1;
                    }

                    // Chandra Ch. 4: Fall of the Titans cast for Surge with X >= 10 (total spent < 2*X + 1 means Surge cost {X}{R} paid).
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Fall of the Titans")
                        && chosen_x >= 10
                        && total_spent <= chosen_x + 2
                    {
                        self.fall_of_titans_surge_10_entries
                            .insert(cast.entry(), seat);
                    }

                    // Liliana Ch. 9: Resolve Gideon's Sacrifice while controlling a Liliana and a Gideon.
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Gideon's Sacrifice")
                        && controls_name_contains(seat, "Liliana")
                        && controls_name_contains(seat, "Gideon")
                    {
                        self.gideons_sacrifice_active_this_turn.insert(seat);
                    }

                    // Bolas Ch. 3: Cast Conflux then cast Nicol Bolas, Planeswalker or Cruel Ultimatum in the same game.
                    if spell.current_names.iter().any(|n| n.as_str() == "Conflux") {
                        self.bolas_cast_conflux_game.insert(seat);
                    }
                    if self.bolas_cast_conflux_game.contains(&seat)
                        && spell.current_names.iter().any(|n| {
                            matches!(n.as_str(), "Nicol Bolas, Planeswalker" | "Cruel Ultimatum")
                        })
                    {
                        self.credit_once_per_game(out, seat, "native:story:bolas-conflux-cast");
                    }

                    // Bolas Ch. 7: Torment of Hailfire (X >= 10) while controlling Nicol Bolas, God-Pharaoh.
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Torment of Hailfire")
                        && chosen_x >= 10
                        && controls_exact_name(seat, "Nicol Bolas, God-Pharaoh")
                    {
                        self.bolas_torment_10_with_god_pharaoh_this_turn
                            .insert(seat);
                    }

                    // Teferi Ch. 5: Drop your own Teferi planeswalker's loyalty to 0 and cast Teferi, Mage of Zhalfir in the same turn.
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Teferi, Mage of Zhalfir")
                    {
                        self.teferi_mage_of_zhalfir_cast_this_turn.insert(seat);
                        if self.teferi_pw_zero_loyalty_this_turn.contains(&seat) {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:teferi-sacrifice-spark-mortal",
                            );
                        }
                    }

                    // Teferi Ch. 6: Cast Teferi, Timebender after tutoring him with Niambi, Faithful Healer.
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Teferi, Timebender")
                        && self.niambi_tutored_timebender_game.contains(&seat)
                    {
                        self.niambi_cast_timebender_game.insert(seat);
                    }

                    // Teferi Ch. 7: While controlling Teferi, Mage of Zhalfir and a Jhoira or Karn, cast a Teferi planeswalker.
                    if spell.types.contains(&CardType::Planeswalker)
                        && spell
                            .current_names
                            .iter()
                            .any(|n| n.as_str().contains("Teferi"))
                        && controls_exact_name(seat, "Teferi, Mage of Zhalfir")
                        && (controls_name_contains(seat, "Jhoira")
                            || controls_name_contains(seat, "Karn"))
                    {
                        self.credit_once_per_game(out, seat, "native:story:teferi-reclaim-spark");
                    }

                    // Teferi Ch. 10: Cast Time Wipe on an opponent's turn after Teferi, Time Raveler's +1.
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Time Wipe")
                        && seat != active_seat
                        && self
                            .teferi_time_raveler_plus1_until_next_turn
                            .contains(&seat)
                    {
                        self.teferi_instant_time_wipe_this_turn.insert(seat);
                    }

                    // Teferi Ch. 13: Play 3+ cards exiled with The Temporal Anchor while controlling Teferi, Temporal Pilgrim.
                    if self
                        .temporal_anchor_exiled_objects
                        .get(&seat)
                        .is_some_and(|set| set.contains(&spell.object.id()))
                        && controls_exact_name(seat, "Teferi, Temporal Pilgrim")
                    {
                        let played = {
                            let entry = self
                                .temporal_anchor_played_with_pilgrim_game
                                .entry(seat)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if played >= 3 {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:teferi-temporal-anchor-pilgrim",
                            );
                        }
                    }

                    // Teferi Ch. 14: Cast Invasion of New Phyrexia (X >= 4), then cast Teferi Akosa of Zhalfir.
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Invasion of New Phyrexia")
                        && chosen_x >= 4
                    {
                        self.teferi_invasion_x4_cast_game.insert(seat);
                    }
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Teferi Akosa of Zhalfir")
                        && self.teferi_invasion_x4_cast_game.contains(&seat)
                    {
                        self.teferi_akosa_cast_game.insert(seat);
                    }

                    // Urza Ch. 9: Cast 2+ spells exiled with Urza, Lord High Artificer's {5} ability.
                    if self
                        .urza_lha_exiled_objects
                        .get(&seat)
                        .is_some_and(|set| set.contains(&spell.object.id()))
                    {
                        let count = {
                            let entry = self.urza_lha_free_casts_game.entry(seat).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 2 && self.urza_lha_mana_5_game.contains(&seat) {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:urza-lord-high-artificer",
                            );
                        }
                    }

                    // Urza Ch. 11: Cast 3+ additional spells in the same turn after Time Spiral untaps 5+ lands with Tolaria characters out.
                    if self.time_spiral_tolaria_active_this_turn.contains(&seat) {
                        let count = {
                            let entry = self
                                .spells_after_time_spiral_this_turn
                                .entry(seat)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 3 {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:urza-tolarian-time-disaster",
                            );
                        }
                    }

                    // Karn Ch. 5: Cast Karn Liberated the turn Venser, the Sojourner died.
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Karn Liberated")
                        && self.venser_died_this_turn.contains(&seat)
                    {
                        self.credit_once_per_game(out, seat, "native:story:karn-venser-sacrifice");
                    }

                    // Yawgmoth Ch. 5: Cast Priest of Gix and Gix, Yawgmoth Praetor in the same turn.
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Priest of Gix")
                    {
                        self.priest_of_gix_cast_this_turn.insert(seat);
                        if self.gix_praetor_cast_this_turn.contains(&seat) {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:yawgmoth-gix-praetor-cult",
                            );
                        }
                    }
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Gix, Yawgmoth Praetor")
                    {
                        self.gix_praetor_cast_this_turn.insert(seat);
                        if self.priest_of_gix_cast_this_turn.contains(&seat) {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:yawgmoth-gix-praetor-cult",
                            );
                        }
                    }

                    // Yawgmoth Ch. 12: Cast Ascendant Evincar the turn Volrath the Fallen or Crovax the Cursed dies.
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Ascendant Evincar")
                        && self.volrath_or_crovax_died_this_turn
                    {
                        self.credit_once_per_game(
                            out,
                            seat,
                            "native:story:yawgmoth-usurpation-of-rath",
                        );
                    }

                    // Yawgmoth Ch. 10: Track Planar Overlay cast while controlling both Urborg, Tomb of Yawgmoth and Volrath's Stronghold.
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Planar Overlay")
                        && controls_exact_name(seat, "Urborg, Tomb of Yawgmoth")
                        && controls_exact_name(seat, "Volrath's Stronghold")
                    {
                        self.planar_overlay_cast_with_both_entries
                            .insert((seat, cast.entry()));
                    }

                    // Eldrazi Ch. 1 & Ch. 5: Track casting any Eldrazi spell (per-game + per-turn).
                    if has_subtype(vocab, &spell.creature_subtypes, "Eldrazi") {
                        self.eldrazi_cast_any_game.insert(seat);
                        if self
                            .eldrazi_wastes_played_game
                            .get(&seat)
                            .copied()
                            .unwrap_or(0)
                            >= 3
                        {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:eldrazi-wastes-pre-zendikar",
                            );
                        }
                        self.eldrazi_cast_this_turn.insert(seat);
                        if self
                            .eldrazi_spawn_scion_sacs_this_turn
                            .get(&seat)
                            .copied()
                            .unwrap_or(0)
                            >= 3
                            && controls_exact_name(seat, "Awakening Zone")
                        {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:eldrazi-awakening-zone-brood",
                            );
                        }
                    }

                    // Eldrazi Ch. 4: Cast an Eldrazi creature tutored with Eye of Ugin.
                    if self
                        .eye_of_ugin_tutored_eldrazi_game
                        .get(&seat)
                        .is_some_and(|names| {
                            spell
                                .current_names
                                .iter()
                                .any(|n| names.contains(n.as_str()))
                        })
                    {
                        self.credit_once_per_game(
                            out,
                            seat,
                            "native:story:eldrazi-eye-of-ugin-release",
                        );
                    }

                    // Eldrazi Ch. 7: Track casting original ROE Titans (Ulamog, the Infinite Gyre / Kozilek, Butcher of Truth).
                    for name in spell.current_names.iter() {
                        if matches!(
                            name.as_str(),
                            "Ulamog, the Infinite Gyre" | "Kozilek, Butcher of Truth"
                        ) {
                            self.roe_titans_cast_game
                                .entry(seat)
                                .or_default()
                                .insert(name.as_str().to_string());
                        }
                    }

                    // Eldrazi Ch. 13: Track casting Kozilek, the Great Distortion.
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Kozilek, the Great Distortion")
                    {
                        self.kozilek_distortion_cast_game.insert(seat);
                    }

                    // Eldrazi Ch. 18: Track casting Emrakul, the Promised End.
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Emrakul, the Promised End")
                    {
                        self.emrakul_promised_end_cast_game.insert(seat);
                    }

                    // Phyrexia Ch. 1: Cast Ichor Rats (+ proliferate 2+ times in same game).
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Ichor Rats")
                    {
                        self.ichor_rats_cast_game.insert(seat);
                        if self
                            .proliferate_events_game
                            .get(&seat)
                            .copied()
                            .unwrap_or(0)
                            >= 2
                        {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:phyrexia-ichor-rats-spread",
                            );
                        }
                    }

                    // Phyrexia Ch. 3: Track casting Black Sun's Zenith with X >= 3.
                    if spell
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Black Sun's Zenith")
                        && chosen_x >= 3
                    {
                        self.black_sun_zenith_x3_cast_this_turn.insert(seat);
                    }

                    // Phyrexia Ch. 12: Play 3+ cards exiled by Urabrask, Heretic Praetor in one game.
                    if self
                        .urabrask_heretic_exiled_objects
                        .get(&seat)
                        .is_some_and(|set| set.contains(&spell.object.id()))
                    {
                        let played = {
                            let entry = self.urabrask_heretic_played_game.entry(seat).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if played >= 3 {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:phyrexia-capenna-urabrask",
                            );
                        }
                    }
                }

                RulesOccurrence::TriggeredAbilityPlaced {
                    ability_controller,
                    ability_source,
                    cause,
                    ..
                } => {
                    // Phyrexia Ch. 5: Trigger Vorinclex, Voice of Hunger 3+ times in one turn.
                    if self
                        .resolve_object_snapshot(*ability_source, evaluated)
                        .is_some_and(|s| s.names.iter().any(|n| n == "Vorinclex, Voice of Hunger"))
                    {
                        let count = {
                            let entry = self
                                .vorinclex_voh_triggers_this_turn
                                .entry(*ability_controller)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 3 {
                            self.credit_once_per_game(
                                out,
                                *ability_controller,
                                "native:story:phyrexia-vorinclex-urabrask",
                            );
                        }
                    }
                    // Phyrexia Ch. 16: Trigger 6+ enters abilities in one turn while controlling Elesh Norn, Mother of Machines.
                    if *cause == TriggeredAbilityCause::Entering
                        && controls_exact_name(
                            *ability_controller,
                            "Elesh Norn, Mother of Machines",
                        )
                    {
                        let count = {
                            let entry = self
                                .elesh_norn_mom_etbs_this_turn
                                .entry(*ability_controller)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 6 {
                            self.credit_once_per_game(
                                out,
                                *ability_controller,
                                "native:story:phyrexia-mother-of-machines",
                            );
                        }
                    }
                    if resolving_str == Some("Demonic Pact") {
                        *self
                            .demonic_pact_triggers_game
                            .entry(*ability_controller)
                            .or_insert(0) += 1;
                    }
                    if resolving_str == Some("Nissa, Resurgent Animist") {
                        let count = {
                            let entry = self
                                .nissa_resurgent_landfall_this_turn
                                .entry(*ability_controller)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 4 {
                            self.nissa_resurgent_landfall_4_turn_hit_game
                                .insert(*ability_controller);
                        }
                    }
                }

                RulesOccurrence::ActivatedAbility { entry, source, .. } => {
                    let activator_override =
                        self.stack_entry_sources.get(entry).map(|s| s.controller);
                    if let Some(snap) = self.resolve_object_snapshot(source.id(), evaluated)
                        && let Some(seat) = activator_override.or(snap.controller)
                    {
                        for name in &snap.names {
                            match name.as_str() {
                                "Eye of Ugin" => {
                                    if controls_exact_name(seat, "Jace, the Mind Sculptor") {
                                        self.credit_once_per_game(
                                            out,
                                            seat,
                                            "native:story:jace-eye-of-ugin-jtms",
                                        );
                                    }
                                    if controls_name_contains(seat, "Sorin")
                                        && controls_name_contains(seat, "Nahiri")
                                        && controls_name_contains(seat, "Ugin")
                                    {
                                        self.credit_once_per_game(
                                            out,
                                            seat,
                                            "native:story:sorin-eye-of-ugin-the-three",
                                        );
                                    }
                                }
                                "Elspeth, Knight-Errant" => {
                                    self.elspeth_knight_errant_activated_this_turn.insert(seat);
                                }
                                "The Filigree Sylex"
                                    if controls_name_contains(seat, "Elspeth")
                                        && evaluated
                                            .and_then(|ev| ev.objects.get(&source.id()))
                                            .is_none_or(|c| c.zone != ObjectZone::Battlefield) =>
                                {
                                    self.credit_once_per_game(
                                        out,
                                        seat,
                                        "native:story:elspeth-filigree-sylex-10",
                                    );
                                }
                                _ => {}
                            }
                        }

                        let is_planeswalker = snap.types.contains(&CardType::Planeswalker);
                        let is_teferi_pw =
                            is_planeswalker && snap.names.iter().any(|n| n.contains("Teferi"));

                        // Teferi Ch. 3: Activate 2+ planeswalker loyalty abilities on opponents' turns with Teferi, Temporal Archmage's emblem.
                        if is_planeswalker
                            && seat != active_seat
                            && self.teferi_temporal_archmage_emblem_game.contains(&seat)
                        {
                            let count = {
                                let entry = self
                                    .teferi_archmage_opp_turn_pw_activations_game
                                    .entry(seat)
                                    .or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if count >= 2 {
                                self.credit_once_per_game(
                                    out,
                                    seat,
                                    "native:story:teferi-temporal-archmage-emblem",
                                );
                            }
                        }

                        // Teferi Ch. 9: Track Oath of Teferi double-activations on the same Teferi planeswalker.
                        if is_teferi_pw && controls_exact_name(seat, "Oath of Teferi") {
                            let acts = {
                                let entry = self
                                    .teferi_oath_pw_activations_this_turn
                                    .entry((seat, source.id()))
                                    .or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if acts >= 2
                                && self
                                    .teferi_oath_pw_ult_this_turn
                                    .contains(&(seat, source.id()))
                            {
                                self.credit_once_per_game(
                                    out,
                                    seat,
                                    "native:story:teferi-oath-double-into-ult",
                                );
                            }
                        }

                        // Teferi Ch. 11: Track distinct opponents' turns activating Teferi, Master of Time.
                        if seat != active_seat
                            && snap.names.iter().any(|n| n == "Teferi, Master of Time")
                        {
                            self.teferi_master_opp_turns_game
                                .entry(seat)
                                .or_default()
                                .insert(self.current_turn);
                        }

                        // Urza Ch. 6: Activate 2 loyalty abilities of melded Urza, Planeswalker in the same turn.
                        if self.urza_melded_objects.contains(&source.id())
                            || snap.names.iter().any(|n| n == "Urza, Planeswalker")
                        {
                            let acts = {
                                let entry =
                                    self.urza_pw_activations_this_turn.entry(seat).or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if acts >= 2 && !self.urza_melded_objects.is_empty() {
                                self.credit_once_per_game(
                                    out,
                                    seat,
                                    "native:story:urza-meld-planeswalker",
                                );
                            }
                        }

                        // Urza Ch. 7: Activate Xantcha, Sleeper Agent's {3} ability 3+ times while an opponent controls her.
                        if snap.names.iter().any(|n| n == "Xantcha, Sleeper Agent")
                            && snap.controller != Some(seat)
                        {
                            let acts = {
                                let entry = self
                                    .xantcha_activations_with_urza_game
                                    .entry(seat)
                                    .or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if acts >= 3 {
                                self.credit_once_per_game(
                                    out,
                                    seat,
                                    "native:story:urza-xantcha-sleeper-agent",
                                );
                            }
                        }
                    }
                }

                RulesOccurrence::EmblemCreated { emblem } => {
                    if resolving_str == Some("Chandra, Torch of Defiance") {
                        self.chandra_torch_emblem_owners_game
                            .insert(emblem.id, emblem.controller);
                    }
                    if resolving_str == Some("Nissa, Vital Force") {
                        self.nissa_vital_force_emblem_owners_game
                            .insert(emblem.id, emblem.controller);
                    }
                    if resolving_str == Some("Chandra, Awakened Inferno")
                        && let Some(actor) = event_actor
                    {
                        self.chandra_awakened_emblem_creators.insert(actor);
                    }
                    if resolving_str == Some("Teferi, Temporal Archmage") {
                        self.teferi_temporal_archmage_emblem_game
                            .insert(emblem.controller);
                    }
                    if resolving_str == Some("Teferi, Hero of Dominaria") {
                        self.teferi_hero_emblem_owners_game
                            .insert(emblem.id, emblem.controller);
                    }
                    if resolving_str == Some("Teferi Akosa of Zhalfir")
                        && self.teferi_akosa_cast_game.contains(&emblem.controller)
                    {
                        self.teferi_akosa_emblem_game.insert(emblem.controller);
                    }
                    // Urza Ch. 8: Create Serra the Benevolent's -6 emblem while controlling a Powerstone or an Urza.
                    if resolving_str == Some("Serra the Benevolent") {
                        let controls_powerstone = evaluated.is_some_and(|eval| {
                            eval.objects.values().any(|c| {
                                c.zone == ObjectZone::Battlefield
                                    && c.controller == Some(emblem.controller)
                                    && c.current_artifact_subtypes
                                        .contains(&ArtifactSubtype::Powerstone)
                            })
                        });
                        if controls_powerstone || controls_name_contains(emblem.controller, "Urza")
                        {
                            self.credit_once_per_game(
                                out,
                                emblem.controller,
                                "native:story:urza-serras-realm-collapse",
                            );
                        }
                    }
                    // Karn Ch. 9: Track Karn, Living Legacy's -7 emblem.
                    if resolving_str == Some("Karn, Living Legacy") {
                        self.karn_living_legacy_emblem_owners_game
                            .insert(emblem.id, emblem.controller);
                    }
                    // Phyrexia Ch. 13: Track Ajani, Sleeper Agent's -6 emblem.
                    if resolving_str == Some("Ajani, Sleeper Agent") {
                        self.ajani_sleeper_emblem_owners_game
                            .insert(emblem.id, emblem.controller);
                    }
                    // Dack Ch. 10: Track Dack Fayden's -6 emblem.
                    if resolving_str == Some("Dack Fayden") {
                        self.dack_emblem_owners_game
                            .insert(emblem.id, emblem.controller);
                    }
                }

                RulesOccurrence::CopyCreated {
                    controller,
                    copiable_card_types,
                    ..
                } => {
                    // Phyrexia Ch. 10: Copy 2+ artifact, instant, or sorcery spells in one game with Jin-Gitaxias, Progress Tyrant.
                    if resolving_str == Some("Jin-Gitaxias, Progress Tyrant")
                        && (copiable_card_types.contains(&CardType::Artifact)
                            || copiable_card_types.contains(&CardType::Instant)
                            || copiable_card_types.contains(&CardType::Sorcery))
                    {
                        let count = {
                            let entry = self
                                .jin_progress_copies_game
                                .entry(*controller)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 2 {
                            self.credit_once_per_game(
                                out,
                                *controller,
                                "native:story:phyrexia-kamigawa-jin-gitaxias",
                            );
                        }
                    }
                    // Karn Ch. 2: Copy 2+ instant or sorcery spells with Mirari in one game while controlling a Karn.
                    if resolving_str == Some("Mirari")
                        && (copiable_card_types.contains(&CardType::Instant)
                            || copiable_card_types.contains(&CardType::Sorcery))
                        && controls_name_contains(*controller, "Karn")
                    {
                        let count = {
                            let entry =
                                self.karn_mirari_copies_game.entry(*controller).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 2 {
                            self.credit_once_per_game(
                                out,
                                *controller,
                                "native:story:karn-mirari-copy-spells",
                            );
                        }
                    }
                    // Chandra Ch. 9: Copy an instant or sorcery spell with Chandra, Hope's Beacon while controlling a Nissa.
                    if resolving_str == Some("Chandra, Hope's Beacon")
                        && controls_name_contains(*controller, "Nissa")
                    {
                        self.credit_once_per_game(
                            out,
                            *controller,
                            "native:story:chandra-hopes-beacon-copy-with-nissa",
                        );
                    }
                    // Nahiri Ch. 7: Copy Nahiri's Lithoforming with Lithoform Engine.
                    if resolving_str == Some("Lithoform Engine")
                        && controls_exact_name(*controller, "Lithoform Engine")
                        && state.execution().window().entries().iter().any(|e| {
                            if let spellwake_engine::stack_window::StackKind::CardSpell(id) =
                                e.kind()
                            {
                                evaluated
                                    .and_then(|ev| ev.objects.get(id))
                                    .is_some_and(|c| {
                                        c.current_names
                                            .iter()
                                            .any(|n| n.as_str() == "Nahiri's Lithoforming")
                                    })
                            } else {
                                false
                            }
                        })
                    {
                        self.credit_once_per_game(
                            out,
                            *controller,
                            "native:story:nahiri-copy-lithoforming-engine",
                        );
                    }
                }

                RulesOccurrence::TokenCreated { creator, after } => {
                    if resolving_str == Some("Nahiri, the Unforgiving") {
                        self.nahiri_unforgiving_tokens
                            .entry(*creator)
                            .or_default()
                            .insert(after.object.id());
                    }
                    // Karn Ch. 9: Create 4+ Powerstones with Karn, Living Legacy (+ 5+ emblem damage in one game).
                    if resolving_str == Some("Karn, Living Legacy")
                        && after
                            .artifact_subtypes
                            .contains(&ArtifactSubtype::Powerstone)
                    {
                        let count = {
                            let entry = self
                                .karn_living_legacy_powerstones_game
                                .entry(*creator)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 4
                            && self
                                .karn_living_legacy_emblem_damage_game
                                .get(creator)
                                .copied()
                                .unwrap_or(0)
                                >= 5
                        {
                            self.credit_once_per_game(
                                out,
                                *creator,
                                "native:story:karn-living-legacy-powerstones",
                            );
                        }
                    }
                    // Yawgmoth Ch. 6: Create a Phyrexian Minion token from Phyrexian Processor (8+ life paid) controlling K'rrik.
                    if resolving_str == Some("Phyrexian Processor")
                        && self.phyrexian_processor_paid_8_game.contains(creator)
                        && controls_exact_name(*creator, "K'rrik, Son of Yawgmoth")
                    {
                        self.credit_once_per_game(
                            out,
                            *creator,
                            "native:story:yawgmoth-krrik-breeding-vats",
                        );
                    }
                    // Eldrazi Ch. 9: Create 2+ Zombie tokens with Kalitas, Traitor of Ghet while controlling an Eldrazi.
                    if has_subtype(vocab, &after.creature_subtypes, "Zombie")
                        && controls_exact_name(*creator, "Kalitas, Traitor of Ghet")
                        && evaluated.is_some_and(|eval| {
                            count_controlled_subtype(eval, vocab, *creator, "Eldrazi") >= 1
                        })
                    {
                        let opponent_creature_exiled_in_event =
                            event.occurrences.iter().any(|occ| {
                                matches!(
                                    &occ.value,
                                    RulesOccurrence::ZoneChange(z)
                                        if z.before.object.zone() == ObjectZone::Battlefield
                                            && z.after.object.zone() == ObjectZone::Exile
                                            && z.before.types.contains(&CardType::Creature)
                                            && z.before.object.controller() != Some(*creator)
                                )
                            });
                        if resolving_str == Some("Kalitas, Traitor of Ghet")
                            || opponent_creature_exiled_in_event
                        {
                            let count = {
                                let entry = self
                                    .kalitas_zombies_with_eldrazi_game
                                    .entry(*creator)
                                    .or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if count >= 2 {
                                self.credit_once_per_game(
                                    out,
                                    *creator,
                                    "native:story:eldrazi-kalitas-betrayal",
                                );
                            }
                        }
                    }
                    // Phyrexia Ch. 11: Copy a permanent with Tamiyo, Compleated Sage's -X.
                    if resolving_str == Some("Tamiyo, Compleated Sage") {
                        self.credit_once_per_game(
                            out,
                            *creator,
                            "native:story:phyrexia-reality-chip-tamiyo",
                        );
                    }
                    // Phyrexia Ch. 15: Create 6+ tokens in one turn while controlling Mondrak, Glory Dominus.
                    if controls_exact_name(*creator, "Mondrak, Glory Dominus") {
                        let count = {
                            let entry = self.mondrak_tokens_this_turn.entry(*creator).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 6 {
                            self.credit_once_per_game(
                                out,
                                *creator,
                                "native:story:phyrexia-all-will-be-one-mondrak",
                            );
                        }
                    }
                }

                RulesOccurrence::LoyaltyCountersChanged {
                    object,
                    before,
                    after,
                } => {
                    let b = rules_int_to_i64(before).unwrap_or(0);
                    let a = rules_int_to_i64(after).unwrap_or(0);
                    if let Some(snap) = self.resolve_object_snapshot(*object, evaluated)
                        && let Some(seat) = snap.controller
                    {
                        for name in &snap.names {
                            if name.as_str() == "Dack Fayden" && a > b {
                                let acts = {
                                    let entry =
                                        self.dack_plus1_activations_game.entry(seat).or_insert(0);
                                    *entry += 1;
                                    *entry
                                };
                                if acts >= 2
                                    && self
                                        .dack_plus1_artifact_discards_game
                                        .get(&seat)
                                        .copied()
                                        .unwrap_or(0)
                                        >= 2
                                {
                                    self.credit_once_per_game(
                                        out,
                                        seat,
                                        "native:story:dack-psychometry-loot",
                                    );
                                }
                            }
                            if name.as_str() == "Nissa Revane" && b - a >= 7 {
                                self.nissa_revane_ult_this_turn.entry(seat).or_insert(0);
                            }
                            if name.as_str() == "Nissa, Ascended Animist" && b - a >= 7 {
                                self.nissa_ascended_animist_ult_this_turn.insert(seat);
                            }
                            if name.as_str() == "Nahiri, the Harbinger" && b - a >= 8 {
                                self.nahiri_harbinger_ult_this_turn.insert(seat);
                            }
                            if name.as_str() == "Nicol Bolas, Dragon-God"
                                && a > b
                                && resolving_str == Some("The Elderspell")
                                && let Some(entry_id) = event_entry_id
                            {
                                let gained = {
                                    let entry = self
                                        .elderspell_bolas_loyalty_by_entry
                                        .entry((seat, entry_id))
                                        .or_insert(0);
                                    *entry += (a - b) as u64;
                                    *entry
                                };
                                if gained >= 6
                                    && self
                                        .elderspell_pw_destroyed_by_entry
                                        .get(&(seat, entry_id))
                                        .copied()
                                        .unwrap_or(0)
                                        >= 3
                                {
                                    self.credit_once_per_game(
                                        out,
                                        seat,
                                        "native:story:bolas-elderspell-3",
                                    );
                                }
                            }
                            if name.as_str() == "Teferi, Time Raveler" && a > b {
                                self.teferi_time_raveler_plus1_until_next_turn.insert(seat);
                            }
                            if name.as_str() == "Teferi, Master of Time"
                                && b - a >= 10
                                && self
                                    .teferi_master_opp_turns_game
                                    .get(&seat)
                                    .map_or(0, BTreeSet::len)
                                    >= 3
                            {
                                self.credit_once_per_game(
                                    out,
                                    seat,
                                    "native:story:teferi-master-of-time-ult",
                                );
                            }
                        }

                        let is_teferi_pw = snap.types.contains(&CardType::Planeswalker)
                            && snap.names.iter().any(|n| n.contains("Teferi"));

                        // Teferi Ch. 5: Own Teferi planeswalker dropped to 0 loyalty in same turn as casting Teferi, Mage of Zhalfir.
                        if is_teferi_pw && b > 0 && a == 0 {
                            self.teferi_pw_zero_loyalty_this_turn.insert(seat);
                            if self.teferi_mage_of_zhalfir_cast_this_turn.contains(&seat) {
                                self.credit_once_per_game(
                                    out,
                                    seat,
                                    "native:story:teferi-sacrifice-spark-mortal",
                                );
                            }
                        }

                        // Teferi Ch. 9: Ultimate (-7+) on a Teferi planeswalker while controlling Oath of Teferi.
                        if is_teferi_pw && b - a >= 7 && controls_exact_name(seat, "Oath of Teferi")
                        {
                            self.teferi_oath_pw_ult_this_turn.insert((seat, *object));
                            if self
                                .teferi_oath_pw_activations_this_turn
                                .get(&(seat, *object))
                                .copied()
                                .unwrap_or(0)
                                >= 2
                            {
                                self.credit_once_per_game(
                                    out,
                                    seat,
                                    "native:story:teferi-oath-double-into-ult",
                                );
                            }
                        }
                    }
                }

                RulesOccurrence::Phased {
                    objects,
                    out: phased_out,
                } => {
                    if *phased_out {
                        let mut teferi_prot_creatures: BTreeMap<SeatId, u64> = BTreeMap::new();
                        for obj_id in objects {
                            if let Some(eval) = evaluated
                                && let Some(chars) = eval.objects.get(obj_id)
                            {
                                if chars
                                    .current_names
                                    .iter()
                                    .any(|n| n.as_str() == "Teferi's Isle")
                                {
                                    self.teferi_isle_phased_out_game.insert(*obj_id);
                                }
                                if resolving_str == Some("Teferi's Protection")
                                    && chars.current_types.contains(&CardType::Creature)
                                    && let Some(seat) = chars.controller
                                {
                                    *teferi_prot_creatures.entry(seat).or_insert(0) += 1;
                                }
                            }
                        }
                        for (seat, count) in teferi_prot_creatures {
                            if count >= 3 {
                                self.teferi_protection_phased_3_creatures_this_turn
                                    .insert(seat);
                                if self.creatures_wiped_this_turn >= 4 {
                                    self.credit_once_per_game(
                                        out,
                                        seat,
                                        "native:story:teferi-protection-dodge-wipe",
                                    );
                                }
                            }
                        }
                    } else {
                        for obj_id in objects {
                            if self.teferi_isle_phased_out_game.contains(obj_id) {
                                self.teferi_isle_phased_back_in_game.insert(*obj_id);
                            }
                        }
                    }
                }

                RulesOccurrence::StatusChange { change, reason } => {
                    let was_tapped = change.before.tapped() == Some(true);
                    let is_tapped = change.after.tapped() == Some(true);
                    if was_tapped
                        && !is_tapped
                        && matches!(reason, StatusReason::Effect)
                        && let Some(eval) = evaluated
                        && let Some(chars) = eval.objects.get(&change.after.id())
                        && let Some(seat) = chars.controller
                    {
                        // Teferi Ch. 2: Untap Teferi's Isle with a Teferi planeswalker.
                        if chars
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Teferi's Isle")
                            && resolving_str.is_some_and(|s| s.contains("Teferi"))
                        {
                            self.teferi_isle_untapped_by_teferi_this_turn
                                .insert((seat, change.after.id()));
                            if self
                                .teferi_isle_phased_back_in_game
                                .contains(&change.after.id())
                                && self
                                    .teferi_isle_taps_this_turn
                                    .get(&(seat, change.after.id()))
                                    .copied()
                                    .unwrap_or(0)
                                    >= 2
                            {
                                self.credit_once_per_game(
                                    out,
                                    seat,
                                    "native:story:teferi-isle-double-tap",
                                );
                            }
                        }

                        // Teferi Ch. 12: Untap The Celestus with Teferi, Who Slows the Sunset's +1.
                        if chars
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "The Celestus")
                            && resolving_str == Some("Teferi, Who Slows the Sunset")
                        {
                            self.teferi_untapped_celestus_game.insert(seat);
                            if self
                                .celestus_day_night_shifts_game
                                .get(&seat)
                                .copied()
                                .unwrap_or(0)
                                >= 3
                            {
                                self.credit_once_per_game(
                                    out,
                                    seat,
                                    "native:story:teferi-celestus-slow-sunset",
                                );
                            }
                        }

                        // Urza Ch. 11: Time Spiral untapping 5+ lands with Tolaria characters on board.
                        if chars.current_types.contains(&CardType::Land)
                            && resolving_str == Some("Time Spiral")
                            && let Some(actor) = event_actor
                            && let Some(entry_id) = event_entry_id
                            && (controls_name_contains(actor, "Urza")
                                || controls_name_contains(actor, "Karn")
                                || controls_name_contains(actor, "Barrin")
                                || controls_name_contains(actor, "Jhoira")
                                || controls_name_contains(actor, "Teferi"))
                        {
                            let untapped = {
                                let entry = self
                                    .time_spiral_lands_untapped_by_entry
                                    .entry((actor, entry_id))
                                    .or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if untapped >= 5 {
                                self.time_spiral_tolaria_active_this_turn.insert(actor);
                            }
                        }
                    }
                }

                RulesOccurrence::ContinuousEffectCreated {
                    effect,
                    appearances,
                } => {
                    if let Some(actor) = event_actor {
                        // Urza Ch. 2: The Mightstone and Weakstone -5/-5 targeting Tocasia while controlling Caves of Koilos.
                        if resolving_str == Some("The Mightstone and Weakstone")
                            && controls_exact_name(actor, "Caves of Koilos")
                        {
                            for &obj_id in &effect.affected {
                                if self.resolve_object_snapshot(obj_id, evaluated).is_some_and(
                                    |s| s.names.iter().any(|n| n == "Tocasia, Dig Site Mentor"),
                                ) {
                                    self.mightstone_minus5_tocasia_this_turn
                                        .insert(obj_id, actor);
                                }
                            }
                        }

                        // Urza Ch. 10 & Karn Ch. 1: Karn, Silver Golem animating a noncreature artifact.
                        if resolving_str == Some("Karn, Silver Golem") {
                            for change in appearances {
                                if !change.before.types.contains(&CardType::Creature)
                                    && change.after.types.contains(&CardType::Creature)
                                {
                                    self.karn_animated_mv5_this_turn
                                        .insert((actor, change.object));
                                    self.karn_silver_golem_animated_game.insert(actor);
                                    if self.karn_silver_golem_blocked_game.contains(&actor) {
                                        self.credit_once_per_game(
                                            out,
                                            actor,
                                            "native:story:karn-silver-golem-pacifist",
                                        );
                                    }
                                }
                            }
                        }

                        // Karn Ch. 3: Track opponent nonartifact permanents turned into artifacts for Memnarch theft.
                        for change in appearances {
                            if !change.before.types.contains(&CardType::Artifact)
                                && change.after.types.contains(&CardType::Artifact)
                                && change.before.object.controller() != Some(actor)
                            {
                                self.memnarch_artifactized_by_seat
                                    .insert(change.object, actor);
                            }
                        }

                        // Yawgmoth Ch. 3: Track creature turned into an artifact by Phyrexian Scriptures Ch. I.
                        if resolving_str == Some("Phyrexian Scriptures") {
                            for change in appearances {
                                if change.after.types.contains(&CardType::Artifact) {
                                    self.phyrexian_scriptures_artifacts_game
                                        .entry(actor)
                                        .or_default()
                                        .insert(change.object);
                                }
                            }
                        }

                        // Yawgmoth Ch. 12: Mark Yawgmoth's Will active this turn when its continuous effect starts.
                        if resolving_str == Some("Yawgmoth's Will") {
                            self.yawgmoth_will_active_this_turn.insert(actor);
                        }

                        // Yawgmoth Ch. 13: Track creatures affected by Toxic Deluge (X >= 5) or Planar Despair with Yawgmoth + Urborg out.
                        if (resolving_str == Some("Planar Despair")
                            || (resolving_str == Some("Toxic Deluge")
                                && event_entry_id
                                    .is_some_and(|e| self.toxic_deluge_x5_entries.contains(&e))))
                            && controls_name_contains(actor, "Yawgmoth")
                            && controls_exact_name(actor, "Urborg, Tomb of Yawgmoth")
                        {
                            for &obj_id in &effect.affected {
                                self.yawgmoth_death_cloud_affected_this_turn
                                    .insert(obj_id, actor);
                            }
                        }

                        // Urza Ch. 13: Blind Seer changing a spell or permanent's color.
                        if resolving_str == Some("Blind Seer")
                            && effect
                                .parts
                                .0
                                .iter()
                                .any(|p| matches!(p, ResolvedPart::Color(_)))
                        {
                            *self.blind_seer_changes_game.entry(actor).or_insert(0) += 1;
                            let set = self
                                .blind_seer_recolored_this_turn
                                .entry(actor)
                                .or_default();
                            for &obj_id in &effect.affected {
                                set.insert(obj_id);
                            }
                        }
                    }
                }

                RulesOccurrence::PowerAbilityResolved {
                    source,
                    kind: PowerAbility::Crew,
                    contributors,
                    ..
                } => {
                    // Urza Ch. 12: Crew Weatherlight with Gerrard, Sisay, Hanna, or Karn.
                    if let Some(snap) = self.resolve_object_snapshot(*source, evaluated)
                        && snap.names.iter().any(|n| n == "Weatherlight")
                        && let Some(actor) = snap.controller.or(event_actor)
                    {
                        let crewed_by_story_crew = contributors.iter().any(|&cid| {
                            self.resolve_object_snapshot(cid, evaluated)
                                .is_some_and(|c| {
                                    c.names.iter().any(|n| {
                                        n.contains("Gerrard")
                                            || n.contains("Sisay")
                                            || n.contains("Hanna")
                                            || n.contains("Karn")
                                    })
                                })
                        });
                        if crewed_by_story_crew {
                            self.weatherlight_crewed_by_crew_this_turn
                                .insert((actor, *source));
                        }
                    }
                }

                RulesOccurrence::CountersPlaced { object, added, .. } => {
                    // Urza Ch. 15 & Yawgmoth Ch. 1: Yawgmoth, Thran Physician placing -1/-1 counters.
                    if resolving_str == Some("Yawgmoth, Thran Physician")
                        && let Some(minus1) = rules_int_to_u64(&added.minus_one)
                        && minus1 > 0
                        && let Some(actor) = event_actor
                    {
                        self.yawgmoth_minus1_targets_this_turn
                            .insert(*object, actor);
                        let placed = {
                            let entry = self
                                .yawgmoth_minus1_placed_this_turn
                                .entry(actor)
                                .or_insert(0);
                            *entry = entry.saturating_add(minus1);
                            *entry
                        };
                        if placed >= 3 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:yawgmoth-phthisis-halcyon",
                            );
                        }
                    }
                    // Phyrexia Ch. 2: Put 4+ +1/+1 counters with Ezuri, Claw of Progress in one game.
                    if resolving_str == Some("Ezuri, Claw of Progress")
                        && let Some(plus1) = rules_int_to_u64(&added.plus_one)
                        && plus1 > 0
                        && let Some(actor) = event_actor
                    {
                        let total = {
                            let entry = self.ezuri_claw_counters_game.entry(actor).or_insert(0);
                            *entry = entry.saturating_add(plus1);
                            *entry
                        };
                        if total >= 4 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:phyrexia-fallen-champions",
                            );
                        }
                    }
                    // Phyrexia Ch. 3: Track creatures receiving -1/-1 counters from Black Sun's Zenith (X >= 3).
                    if resolving_str == Some("Black Sun's Zenith")
                        && rules_int_to_u64(&added.minus_one).unwrap_or(0) > 0
                        && let Some(actor) = event_actor
                        && self.black_sun_zenith_x3_cast_this_turn.contains(&actor)
                    {
                        self.black_sun_zenith_affected_this_turn
                            .insert(*object, actor);
                    }
                    // Phyrexia Ch. 9: Place 6+ counters in one turn while controlling Vorinclex, Monstrous Raider.
                    if let Some(actor) = event_actor
                        && controls_exact_name(actor, "Vorinclex, Monstrous Raider")
                    {
                        let added_total = rules_int_to_u64(&added.plus_one).unwrap_or(0)
                            + rules_int_to_u64(&added.minus_one).unwrap_or(0);
                        if added_total > 0 {
                            let total = {
                                let entry = self
                                    .vorinclex_mr_counters_this_turn
                                    .entry(actor)
                                    .or_insert(0);
                                *entry = entry.saturating_add(added_total);
                                *entry
                            };
                            if total >= 6 {
                                self.credit_once_per_game(
                                    out,
                                    actor,
                                    "native:story:phyrexia-kaldheim-vorinclex",
                                );
                            }
                        }
                    }
                }

                RulesOccurrence::ManaProduced { production, .. } => {
                    // Teferi Ch. 2: Tap Teferi's Isle for {U}{U} twice in one turn after it phased out and back in.
                    let actor = production.recipient.unwrap_or(production.controller);
                    let total_mana: u64 = production
                        .produced
                        .values()
                        .filter_map(rules_int_to_u64)
                        .sum();
                    if let Some(snap) = self.resolve_object_snapshot(production.source, evaluated) {
                        if snap.names.iter().any(|n| n == "Teferi's Isle") {
                            let taps = {
                                let entry = self
                                    .teferi_isle_taps_this_turn
                                    .entry((actor, production.source))
                                    .or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if taps >= 2
                                && self
                                    .teferi_isle_phased_back_in_game
                                    .contains(&production.source)
                                && self
                                    .teferi_isle_untapped_by_teferi_this_turn
                                    .contains(&(actor, production.source))
                            {
                                self.credit_once_per_game(
                                    out,
                                    actor,
                                    "native:story:teferi-isle-double-tap",
                                );
                            }
                        }

                        // Urza Ch. 4: Tap Urza's Mine, Power Plant, and Tower for 7+ mana in one turn.
                        for name in &snap.names {
                            let tron_key = match name.as_str() {
                                "Urza's Mine" => Some("mine"),
                                "Urza's Power Plant" => Some("plant"),
                                "Urza's Tower" => Some("tower"),
                                _ => None,
                            };
                            if let Some(k) = tron_key {
                                self.urza_tron_lands_tapped_this_turn
                                    .entry(actor)
                                    .or_default()
                                    .insert(k);
                                let mana = {
                                    let entry =
                                        self.urza_tron_mana_this_turn.entry(actor).or_insert(0);
                                    *entry = entry.saturating_add(total_mana);
                                    *entry
                                };
                                if mana >= 7
                                    && self
                                        .urza_tron_lands_tapped_this_turn
                                        .get(&actor)
                                        .map_or(0, BTreeSet::len)
                                        >= 3
                                {
                                    self.urza_tron_7_game.insert(actor);
                                    if self.urza_saga_ch3_game.contains(&actor) {
                                        self.credit_once_per_game(
                                            out,
                                            actor,
                                            "native:story:urza-brothers-war-tron-saga",
                                        );
                                    }
                                }
                            }
                        }

                        // Urza Ch. 9: Tap artifacts for 5+ {U} with Urza, Lord High Artificer in one turn.
                        if snap.names.iter().any(|n| n == "Urza, Lord High Artificer") {
                            let blue = production
                                .produced
                                .get(&ManaType::Blue)
                                .and_then(rules_int_to_u64)
                                .unwrap_or(0);
                            if blue > 0 {
                                let sum = {
                                    let entry =
                                        self.urza_lha_mana_this_turn.entry(actor).or_insert(0);
                                    *entry = entry.saturating_add(blue);
                                    *entry
                                };
                                if sum >= 5 {
                                    self.urza_lha_mana_5_game.insert(actor);
                                    if self
                                        .urza_lha_free_casts_game
                                        .get(&actor)
                                        .copied()
                                        .unwrap_or(0)
                                        >= 2
                                    {
                                        self.credit_once_per_game(
                                            out,
                                            actor,
                                            "native:story:urza-lord-high-artificer",
                                        );
                                    }
                                }
                            }
                        }

                        // Karn Ch. 12: Add 8+ {C} from Karn, Legacy Reforged's upkeep trigger in one turn.
                        if snap.names.iter().any(|n| n == "Karn, Legacy Reforged") {
                            let colourless = production
                                .produced
                                .get(&ManaType::Colourless)
                                .and_then(rules_int_to_u64)
                                .unwrap_or(0);
                            if colourless > 0 {
                                let sum = {
                                    let entry = self
                                        .karn_legacy_reforged_mana_this_turn
                                        .entry(actor)
                                        .or_insert(0);
                                    *entry = entry.saturating_add(colourless);
                                    *entry
                                };
                                if sum >= 8 {
                                    self.karn_legacy_reforged_mana_8_game.insert(actor);
                                }
                            }
                        }
                    }
                }

                RulesOccurrence::DayNightChanged { before, after } => {
                    // Teferi Ch. 12: Shift Day/Night with The Celestus 3+ times in one game.
                    if *before != DayNight::Neither
                        && *after != DayNight::Neither
                        && before != after
                        && resolving_str == Some("The Celestus")
                        && let Some(actor) = event_actor
                    {
                        let shifts = {
                            let entry = self
                                .celestus_day_night_shifts_game
                                .entry(actor)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if shifts >= 3 && self.teferi_untapped_celestus_game.contains(&actor) {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:teferi-celestus-slow-sunset",
                            );
                        }
                    }
                }

                RulesOccurrence::Transformed { after, .. } => {
                    // Sorin Ch. 9: Track Archangel Avacyn transforming in-place into Avacyn, the Purifier.
                    if after
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Avacyn, the Purifier")
                    {
                        self.avacyn_purifier_transformed_game
                            .insert(after.object.id());
                    }
                    // Eldrazi Ch. 15: Transform Cryptolith Fragment into Aurora of Emrakul.
                    if after
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Aurora of Emrakul")
                        && let Some(seat) = after.object.controller()
                    {
                        self.credit_once_per_game(
                            out,
                            seat,
                            "native:story:eldrazi-cryptolith-aurora",
                        );
                    }
                }

                RulesOccurrence::LifeChanged(change) => {
                    if change.kind == LifeChangeKind::Loss {
                        let amount = rules_int_to_u64(&change.amount).unwrap_or(0);
                        let after_life_check = rules_int_to_i64(&change.after).unwrap_or(1);

                        // Phyrexia Ch. 3: Survive at 0 or less life while controlling Phyrexian Unlife.
                        if after_life_check <= 0
                            && controls_exact_name(change.player, "Phyrexian Unlife")
                        {
                            self.credit_once_per_game(
                                out,
                                change.player,
                                "native:story:phyrexia-unlife-black-sun",
                            );
                        }

                        // Phyrexia Ch. 14: Drain opponents for 12+ life with Sheoldred, the Apocalypse in one game.
                        if resolving_str == Some("Sheoldred, the Apocalypse")
                            && let Some(actor) = event_actor
                            && actor != change.player
                            && amount > 0
                        {
                            let total = {
                                let entry = self
                                    .sheoldred_apocalypse_drain_game
                                    .entry(actor)
                                    .or_insert(0);
                                *entry = entry.saturating_add(amount);
                                *entry
                            };
                            if total >= 12 {
                                self.credit_once_per_game(
                                    out,
                                    actor,
                                    "native:story:phyrexia-sheoldred-apocalypse",
                                );
                            }
                        }

                        // Yawgmoth Ch. 6: Pay 8+ life into Phyrexian Processor.
                        if resolving_str == Some("Phyrexian Processor") && amount >= 8 {
                            self.phyrexian_processor_paid_8_game.insert(change.player);
                        }

                        // Yawgmoth Ch. 13: Pay 5+ life as Toxic Deluge's additional cost (X = 5+).
                        if let EventCause::CastLifePayment { entry } = event.cause
                            && amount >= 5
                            && self
                                .stack_entry_sources
                                .get(&entry)
                                .and_then(|s| s.card_name.as_deref())
                                == Some("Toxic Deluge")
                        {
                            self.toxic_deluge_x5_entries.insert(entry);
                        }

                        if let Some(actor) = event_actor
                            && actor != change.player
                        {
                            let before_life = rules_int_to_i64(&change.before).unwrap_or(0);
                            let after_life = rules_int_to_i64(&change.after).unwrap_or(0);

                            // Sorin Ch. 6: Drop an opponent from 11+ to 10 life with Sorin Markov's -3.
                            if resolving_str == Some("Sorin Markov")
                                && before_life > 10
                                && after_life == 10
                            {
                                self.sorin_markov_set_10_game.insert(actor);
                            }

                            // Sorin Ch. 6 (Bug #5): Sorin's Vengeance causes 10 life loss (not damage); credit immediately on <= 0 life too.
                            if resolving_str == Some("Sorin's Vengeance")
                                && after_life <= 0
                                && self.sorin_markov_set_10_game.contains(&actor)
                            {
                                self.credit_once_per_game(
                                    out,
                                    actor,
                                    "native:story:sorin-markov-ten-vengeance",
                                );
                            }

                            // Sorin Ch. 10: Drain 5+ life with Sorin, Grim Nemesis's +1.
                            if resolving_str == Some("Sorin, Grim Nemesis") && amount >= 5 {
                                self.sorin_grim_plus1_5_game.insert(actor);
                                if self.sorin_grim_killed_nahiri_game.contains(&actor) {
                                    self.credit_once_per_game(
                                        out,
                                        actor,
                                        "native:story:sorin-grim-nemesis-duel",
                                    );
                                }
                            }
                        }
                    }
                }

                RulesOccurrence::PlayerLost { player, .. } => {
                    // Bolas Ch. 10: Nicol Bolas, Dragon-God -8 makes opponent lose the game.
                    if resolving_str == Some("Nicol Bolas, Dragon-God")
                        && let Some(actor) = event_actor
                        && *player != actor
                    {
                        self.bolas_dragon_god_ult_won.insert(actor);
                    }
                }

                RulesOccurrence::ZoneChange(zone) => {
                    let entered_bf = zone.after.object.zone() == ObjectZone::Battlefield
                        && zone.before.object.zone() != ObjectZone::Battlefield;
                    let left_bf = zone.before.object.zone() == ObjectZone::Battlefield
                        && zone.after.object.zone() != ObjectZone::Battlefield;
                    let died =
                        left_bf && matches!(zone.after.object.zone(), ObjectZone::Graveyard(_));
                    let exiled_from_bf = left_bf && zone.after.object.zone() == ObjectZone::Exile;

                    // Origins Flip-Walkers (CR 701.28: exile and return transformed).
                    if entered_bf
                        && zone.before.object.zone() == ObjectZone::Exile
                        && let Some(seat) = zone.after.object.controller()
                    {
                        for name in zone.after.current_names.iter() {
                            match name.as_str() {
                                "Liliana, Defiant Necromancer" => {
                                    self.credit_once_per_game(
                                        out,
                                        seat,
                                        "native:story:liliana-transform-heretical-healer",
                                    );
                                }
                                "Jace, Telepath Unbound" => {
                                    self.credit_once_per_game(
                                        out,
                                        seat,
                                        "native:story:jace-transform-vryns-prodigy",
                                    );
                                }
                                "Chandra, Roaring Flame" => {
                                    self.credit_once_per_game(
                                        out,
                                        seat,
                                        "native:story:chandra-transform-fire-of-kaladesh",
                                    );
                                }
                                "Nissa, Sage Animist" => {
                                    self.credit_once_per_game(
                                        out,
                                        seat,
                                        "native:story:nissa-transform-vastwood-seer",
                                    );
                                }
                                "Nicol Bolas, the Arisen" => {
                                    self.credit_once_per_game(
                                        out,
                                        seat,
                                        "native:story:bolas-transform-ravager",
                                    );
                                }
                                _ => {}
                            }
                        }
                        // Bolas Ch. 12: Return a Nicol Bolas from exile to battlefield while controlling a Jace (excluding Ravager->Arisen flip).
                        if zone.after.current_names.iter().any(|n| {
                            n.as_str().contains("Nicol Bolas")
                                && n.as_str() != "Nicol Bolas, the Arisen"
                        }) && controls_name_contains(seat, "Jace")
                        {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:bolas-escape-with-jace",
                            );
                        }
                    }

                    // Bolas Ch. 2: Nicol Bolas (1994) trigger forcing opponent to discard 3+ cards.
                    if let ZoneReason::Discard { player } = &zone.reason
                        && resolving_str == Some("Nicol Bolas")
                        && let Some(actor) = event_actor
                        && actor != *player
                    {
                        *bolas_legends_discards_in_event.entry(actor).or_insert(0) += 1;
                    }

                    // Bolas Ch. 4: Ugin planeswalker dies to Nicol Bolas ability or combat damage.
                    if died
                        && zone.before.types.contains(&CardType::Planeswalker)
                        && zone
                            .before
                            .current_names
                            .iter()
                            .any(|n| n.as_str().contains("Ugin"))
                    {
                        for seat in self.bolas_damaged_ugin_this_turn.clone() {
                            self.credit_once_per_game(out, seat, "native:story:bolas-kill-ugin");
                        }
                        if resolving_str.is_some_and(|s| s.contains("Nicol Bolas"))
                            && let Some(actor) = event_actor
                        {
                            self.credit_once_per_game(out, actor, "native:story:bolas-kill-ugin");
                        }
                    }

                    // Bolas Ch. 5: Put a Nicol Bolas onto the battlefield with Planar Bridge while controlling a Tezzeret.
                    if entered_bf
                        && resolving_str == Some("Planar Bridge")
                        && zone
                            .after
                            .current_names
                            .iter()
                            .any(|n| n.as_str().contains("Nicol Bolas"))
                        && let Some(seat) = zone.after.object.controller()
                        && controls_name_contains(seat, "Tezzeret")
                    {
                        self.credit_once_per_game(
                            out,
                            seat,
                            "native:story:bolas-planar-bridge-tezzeret",
                        );
                    }

                    // Bolas Ch. 6: God or Gatewatch planeswalker dies after Hour of Devastation damage.
                    if died
                        && let Some(seat) = self
                            .bolas_hour_damaged_targets_this_turn
                            .remove(&zone.before.object.id())
                    {
                        self.credit_once_per_game(
                            out,
                            seat,
                            "native:story:bolas-hour-of-devastation",
                        );
                    }

                    // Bolas Ch. 8: Cast a Nicol Bolas card from the top of your library with Bolas's Citadel.
                    if matches!(zone.reason, ZoneReason::CastAnnouncement)
                        && matches!(zone.before.object.zone(), ObjectZone::Library(_))
                        && zone
                            .after
                            .current_names
                            .iter()
                            .any(|n| n.as_str().contains("Nicol Bolas"))
                        && let Some(seat) = zone.after.object.controller()
                        && controls_exact_name(seat, "Bolas's Citadel")
                    {
                        self.credit_once_per_game(out, seat, "native:story:bolas-citadel-topdeck");
                    }

                    // Bolas Ch. 9: The Elderspell destroys planeswalkers.
                    if left_bf
                        && matches!(zone.reason, ZoneReason::Destroyed)
                        && zone.before.types.contains(&CardType::Planeswalker)
                        && resolving_str == Some("The Elderspell")
                        && let Some(actor) = event_actor
                        && let Some(entry_id) = event_entry_id
                    {
                        let destroyed = {
                            let entry = self
                                .elderspell_pw_destroyed_by_entry
                                .entry((actor, entry_id))
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if destroyed >= 3
                            && self
                                .elderspell_bolas_loyalty_by_entry
                                .get(&(actor, entry_id))
                                .copied()
                                .unwrap_or(0)
                                >= 6
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:bolas-elderspell-3",
                            );
                        }
                    }

                    // Bolas Ch. 11: Exile a Nicol Bolas with Ugin, the Spirit Dragon or Prison Realm.
                    if exiled_from_bf
                        && zone
                            .before
                            .current_names
                            .iter()
                            .any(|n| n.as_str().contains("Nicol Bolas"))
                        && matches!(
                            resolving_str,
                            Some("Ugin, the Spirit Dragon" | "Prison Realm")
                        )
                        && let Some(actor) = event_actor
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:bolas-sealed-meditation-realm",
                        );
                    }

                    // Teferi Ch. 1: Counter a spell with Disruptive Student while controlling Barrin, Urza, Jhoira, or Karn.
                    if matches!(zone.reason, ZoneReason::Countered)
                        && resolving_str == Some("Disruptive Student")
                        && let Some(actor) = event_actor
                        && (controls_name_contains(actor, "Barrin")
                            || controls_name_contains(actor, "Urza")
                            || controls_name_contains(actor, "Jhoira")
                            || controls_name_contains(actor, "Karn"))
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:teferi-disruptive-student",
                        );
                    }

                    // Teferi Ch. 4: Count creatures destroyed/exiled this turn for Teferi's Protection wipe-dodge.
                    if (died || exiled_from_bf) && zone.before.types.contains(&CardType::Creature) {
                        self.creatures_wiped_this_turn += 1;
                        if self.creatures_wiped_this_turn >= 4 {
                            for seat in self.teferi_protection_phased_3_creatures_this_turn.clone()
                            {
                                self.credit_once_per_game(
                                    out,
                                    seat,
                                    "native:story:teferi-protection-dodge-wipe",
                                );
                            }
                        }
                    }

                    // Teferi Ch. 6: Niambi, Faithful Healer tutors Teferi, Timebender into hand.
                    if resolving_str == Some("Niambi, Faithful Healer")
                        && matches!(zone.after.object.zone(), ObjectZone::Hand(_))
                        && zone
                            .after
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Teferi, Timebender")
                        && let Some(actor) = event_actor
                    {
                        self.niambi_tutored_timebender_game.insert(actor);
                    }

                    // CR 400.7: Propagate exiled ObjectId -> new Stack ObjectId when casting from exile.
                    if matches!(zone.reason, ZoneReason::CastAnnouncement)
                        && zone.before.object.zone() == ObjectZone::Exile
                    {
                        let old_id = zone.before.object.id();
                        let new_id = zone.after.object.id();
                        for set in self.temporal_anchor_exiled_objects.values_mut() {
                            if set.contains(&old_id) {
                                set.insert(new_id);
                            }
                        }
                        for set in self.jace_reawakened_plotted_objects.values_mut() {
                            if set.contains(&old_id) {
                                set.insert(new_id);
                            }
                        }
                        for set in self.nahiri_forged_exiled_this_turn.values_mut() {
                            if set.contains(&old_id) {
                                set.insert(new_id);
                            }
                        }
                        for set in self.urza_lha_exiled_objects.values_mut() {
                            if set.contains(&old_id) {
                                set.insert(new_id);
                            }
                        }
                    }

                    // Urza Ch. 1: Tocasia, Dig Site Mentor returns 3+ artifacts from graveyard while controlling an Urza or Mishra.
                    if resolving_str == Some("Tocasia, Dig Site Mentor")
                        && matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                        && entered_bf
                        && zone.after.types.contains(&CardType::Artifact)
                        && let Some(actor) = event_actor
                        && let Some(entry_id) = event_entry_id
                        && (controls_name_contains(actor, "Urza")
                            || controls_name_contains(actor, "Mishra"))
                    {
                        let count = {
                            let entry = self
                                .tocasia_returned_by_entry
                                .entry((actor, entry_id))
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 3 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:urza-tocasia-excavation",
                            );
                        }
                    }

                    // Urza Ch. 2: Tocasia, Dig Site Mentor dies after -5/-5 from The Mightstone and Weakstone with Caves of Koilos out.
                    if died
                        && let Some(actor) = self
                            .mightstone_minus5_tocasia_this_turn
                            .remove(&zone.before.object.id())
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:urza-koilos-powerstone-split",
                        );
                    }

                    // Urza Ch. 3: Queen Kayla bin-Kroog puts 2+ artifacts onto the battlefield while controlling Urza, Prince of Kroog.
                    if resolving_str == Some("Queen Kayla bin-Kroog")
                        && entered_bf
                        && zone.after.types.contains(&CardType::Artifact)
                        && let Some(actor) = event_actor
                        && let Some(entry_id) = event_entry_id
                        && controls_exact_name(actor, "Urza, Prince of Kroog")
                    {
                        let count = {
                            let entry = self
                                .kayla_put_artifacts_by_entry
                                .entry((actor, entry_id))
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 2 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:urza-kroog-kayla-artificer",
                            );
                        }
                    }

                    // Urza Ch. 4: Urza's Saga Chapter III puts an artifact from library onto the battlefield.
                    if resolving_str == Some("Urza's Saga")
                        && matches!(zone.before.object.zone(), ObjectZone::Library(_))
                        && entered_bf
                        && zone.after.types.contains(&CardType::Artifact)
                        && let Some(actor) = event_actor
                    {
                        self.urza_saga_ch3_game.insert(actor);
                        if self.urza_tron_7_game.contains(&actor) {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:urza-brothers-war-tron-saga",
                            );
                        }
                    }

                    // Urza Ch. 5: Urza's Sylex destroys 6+ permanents AND exile trigger searches for Teferi or Karn planeswalker.
                    if resolving_str == Some("Urza's Sylex")
                        && let Some(actor) = event_actor
                    {
                        if left_bf
                            && matches!(zone.reason, ZoneReason::Destroyed)
                            && let Some(entry_id) = event_entry_id
                        {
                            let count = {
                                let entry = self
                                    .urza_sylex_destroyed_by_entry
                                    .entry((actor, entry_id))
                                    .or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if count >= 6 {
                                self.urza_sylex_wiped_6_this_turn.insert(actor);
                                if self
                                    .urza_sylex_tutored_teferi_or_karn_this_turn
                                    .contains(&actor)
                                {
                                    self.credit_once_per_game(
                                        out,
                                        actor,
                                        "native:story:urza-sylex-blast",
                                    );
                                }
                            }
                        }
                        if matches!(zone.before.object.zone(), ObjectZone::Library(_))
                            && matches!(zone.after.object.zone(), ObjectZone::Hand(_))
                            && zone.after.types.contains(&CardType::Planeswalker)
                            && zone.after.current_names.iter().any(|n| {
                                n.as_str().contains("Teferi") || n.as_str().contains("Karn")
                            })
                        {
                            self.urza_sylex_tutored_teferi_or_karn_this_turn
                                .insert(actor);
                            if self.urza_sylex_wiped_6_this_turn.contains(&actor) {
                                self.credit_once_per_game(
                                    out,
                                    actor,
                                    "native:story:urza-sylex-blast",
                                );
                            }
                        }
                    }

                    // Urza Ch. 6: Track melded Urza, Planeswalker entering from exile (do not restrict ZoneReason).
                    if zone.before.object.zone() == ObjectZone::Exile
                        && entered_bf
                        && zone
                            .after
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Urza, Planeswalker")
                    {
                        self.urza_melded_objects.insert(zone.after.object.id());
                    }

                    // Urza Ch. 9: Track cards exiled by Urza, Lord High Artificer's {5} ability.
                    if resolving_str == Some("Urza, Lord High Artificer")
                        && matches!(zone.before.object.zone(), ObjectZone::Library(_))
                        && zone.after.object.zone() == ObjectZone::Exile
                        && let Some(actor) = event_actor
                    {
                        self.urza_lha_exiled_objects
                            .entry(actor)
                            .or_default()
                            .insert(zone.after.object.id());
                    }

                    // Urza Ch. 12: Weatherlight trigger puts a historic card into hand after hitting an opponent.
                    if resolving_str == Some("Weatherlight")
                        && matches!(zone.before.object.zone(), ObjectZone::Library(_))
                        && matches!(zone.after.object.zone(), ObjectZone::Hand(_))
                        && let Some(actor) = event_actor
                        && self.weatherlight_hit_this_turn.contains(&actor)
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:urza-skyship-weatherlight",
                        );
                    }

                    // Urza Ch. 13: Counter, destroy, or exile a spell/permanent recolored by Blind Seer this turn.
                    if matches!(zone.reason, ZoneReason::Countered)
                        || (left_bf
                            && (matches!(zone.reason, ZoneReason::Destroyed) || exiled_from_bf))
                    {
                        let target_id = zone.before.object.id();
                        let matched_seats: Vec<SeatId> = self
                            .blind_seer_recolored_this_turn
                            .iter()
                            .filter(|(seat, set)| {
                                set.contains(&target_id)
                                    && self.blind_seer_changes_game.get(seat).copied().unwrap_or(0)
                                        >= 3
                            })
                            .map(|(&seat, _)| seat)
                            .collect();
                        for seat in matched_seats {
                            self.credit_once_per_game(out, seat, "native:story:urza-blind-seer");
                        }
                    }

                    // Urza Ch. 14: Urza's Ruinous Blast exiles 5+ nonlegendary permanents while controlling 2+ Nine Titans.
                    if resolving_str == Some("Urza's Ruinous Blast")
                        && exiled_from_bf
                        && let Some(actor) = event_actor
                        && let Some(entry_id) = event_entry_id
                    {
                        let titans_count = evaluated.map_or(0, |eval| {
                            eval.objects
                                .values()
                                .filter(|c| {
                                    c.zone == ObjectZone::Battlefield
                                        && c.controller == Some(actor)
                                        && c.current_types.contains(&CardType::Planeswalker)
                                        && c.current_names.iter().any(|n| {
                                            let s = n.as_str();
                                            s == "Urza, Planeswalker"
                                                || s.contains("Freyalise")
                                                || s.contains("Lord Windgrace")
                                                || s.contains("Tevesh Szat")
                                                || s.contains("Commodore Guff")
                                        })
                                })
                                .count()
                        });
                        if titans_count >= 2 {
                            let count = {
                                let entry = self
                                    .ruinous_blast_exiled_by_entry
                                    .entry((actor, entry_id))
                                    .or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if count >= 5 {
                                self.credit_once_per_game(
                                    out,
                                    actor,
                                    "native:story:urza-nine-titans-blast",
                                );
                            }
                        }
                    }

                    // Urza Ch. 15: With Phyrexian Arena out, kill an Urza permanent with Vindicate, Yawgmoth -1/-1, or Gerrard combat.
                    if died
                        && zone
                            .before
                            .current_names
                            .iter()
                            .any(|n| n.as_str().contains("Urza"))
                        && evaluated.is_some_and(|eval| {
                            eval.objects.values().any(|c| {
                                c.zone == ObjectZone::Battlefield
                                    && c.current_names
                                        .iter()
                                        .any(|n| n.as_str() == "Phyrexian Arena")
                            })
                        })
                    {
                        if resolving_str == Some("Vindicate")
                            && matches!(zone.reason, ZoneReason::Destroyed)
                            && let Some(actor) = event_actor
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:urza-phyrexian-arena-duel",
                            );
                        }
                        if let Some(actor) = self
                            .yawgmoth_minus1_targets_this_turn
                            .remove(&zone.before.object.id())
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:urza-phyrexian-arena-duel",
                            );
                        }
                        if let Some(actor) = self
                            .gerrard_combat_targets_this_turn
                            .remove(&zone.before.object.id())
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:urza-phyrexian-arena-duel",
                            );
                        }
                    }

                    // Urza Ch. 16: Legacy Weapon exiles 2+ opponent permanents while controlling Karn, Weatherlight, or Gerrard.
                    if resolving_str == Some("Legacy Weapon")
                        && exiled_from_bf
                        && let Some(actor) = event_actor
                        && zone.before.object.controller() != Some(actor)
                        && (controls_name_contains(actor, "Karn")
                            || controls_name_contains(actor, "Weatherlight")
                            || controls_name_contains(actor, "Gerrard"))
                    {
                        *self.legacy_weapon_exiles_game.entry(actor).or_insert(0) += 1;
                    }

                    // Sorin Ch. 1: Transform Sorin of House Markov into Sorin, Ravenous Neonate while controlling Edgar Markov or Shilgengar.
                    if entered_bf
                        && zone.before.object.zone() == ObjectZone::Exile
                        && zone
                            .after
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Sorin, Ravenous Neonate")
                        && let Some(seat) = zone.after.object.controller()
                        && (controls_exact_name(seat, "Edgar Markov")
                            || controls_exact_name(seat, "Shilgengar, Sire of Famine"))
                    {
                        self.credit_once_per_game(
                            out,
                            seat,
                            "native:story:sorin-transform-ravenous-neonate",
                        );
                    }

                    // Sorin Ch. 2: Put a Vampire with MV 5+ from hand onto the battlefield with Sorin, Imperious Bloodlord's -3.
                    if entered_bf
                        && matches!(zone.before.object.zone(), ObjectZone::Hand(_))
                        && resolving_str == Some("Sorin, Imperious Bloodlord")
                        && has_subtype(vocab, &zone.after.creature_subtypes, "Vampire")
                        && evaluated
                            .and_then(|e| e.objects.get(&zone.after.object.id()))
                            .and_then(|c| rules_int_to_u64(&c.defined.mana_value))
                            .unwrap_or(0)
                            >= 5
                        && let Some(actor) = event_actor
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:sorin-imperious-bloodlord-cheat-5",
                        );
                    }

                    // Sorin Ch. 4: Put an Avacyn creature onto the battlefield with The Creation of Avacyn Ch. III.
                    if entered_bf
                        && zone.before.object.zone() == ObjectZone::Exile
                        && resolving_str == Some("The Creation of Avacyn")
                        && zone.after.types.contains(&CardType::Creature)
                        && zone
                            .after
                            .current_names
                            .iter()
                            .any(|n| n.as_str().contains("Avacyn"))
                        && let Some(actor) = event_actor
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:sorin-creation-of-avacyn",
                        );
                    }

                    // Sorin Ch. 5: Exile a Nahiri creature with Helvault.
                    if exiled_from_bf
                        && resolving_str == Some("Helvault")
                        && zone
                            .before
                            .current_names
                            .iter()
                            .any(|n| n.as_str().contains("Nahiri"))
                        && let Some(actor) = event_actor
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:sorin-helvault-seal-nahiri",
                        );
                    }

                    // Sorin Ch. 7: Return 2+ creatures or planeswalkers under your control with Sorin, Lord of Innistrad's -6.
                    if entered_bf
                        && matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                        && resolving_str == Some("Sorin, Lord of Innistrad")
                        && let Some(actor) = event_actor
                        && let Some(entry_id) = event_entry_id
                        && zone.after.object.controller() == Some(actor)
                        && (zone.after.types.contains(&CardType::Creature)
                            || zone.after.types.contains(&CardType::Planeswalker))
                    {
                        let count = {
                            let entry = self
                                .sorin_lord_innistrad_returned_by_entry
                                .entry((actor, entry_id))
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 2 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:sorin-lord-of-innistrad-ult",
                            );
                        }
                    }

                    // Sorin Ch. 8: Return an Ugin from graveyard with Haven of the Spirit Dragon.
                    if matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                        && matches!(zone.after.object.zone(), ObjectZone::Hand(_))
                        && resolving_str == Some("Haven of the Spirit Dragon")
                        && zone
                            .after
                            .current_names
                            .iter()
                            .any(|n| n.as_str().contains("Ugin"))
                        && let Some(actor) = event_actor
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:sorin-tarkir-haven-ugin",
                        );
                    }

                    // Sorin Ch. 9: Exile transformed Avacyn, the Purifier with Anguished Unmaking.
                    if exiled_from_bf
                        && resolving_str == Some("Anguished Unmaking")
                        && zone
                            .before
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Avacyn, the Purifier")
                        && self
                            .avacyn_purifier_transformed_game
                            .contains(&zone.before.object.id())
                        && let Some(actor) = event_actor
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:sorin-anguished-unmaking-avacyn",
                        );
                    }

                    // Sorin Ch. 10: Nahiri planeswalker dies after Sorin, Grim Nemesis's -X damage.
                    if died
                        && let Some(actor) = self
                            .sorin_grim_damaged_nahiri_this_turn
                            .remove(&zone.before.object.id())
                    {
                        self.sorin_grim_killed_nahiri_game.insert(actor);
                        if self.sorin_grim_plus1_5_game.contains(&actor) {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:sorin-grim-nemesis-duel",
                            );
                        }
                    }

                    // Sorin Ch. 11: Single Combat sacrifices 3+ keeping Sorin, Vengeful Bloodlord + reanimate with his -X.
                    if left_bf
                        && resolving_str == Some("Single Combat")
                        && matches!(
                            zone.reason,
                            ZoneReason::Sacrifice { .. } | ZoneReason::SacrificeCost
                        )
                        && let Some(actor) = event_actor
                        && let Some(entry_id) = event_entry_id
                    {
                        let count = {
                            let entry = self
                                .sorin_single_combat_sacs_by_entry
                                .entry((actor, entry_id))
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 3 && controls_exact_name(actor, "Sorin, Vengeful Bloodlord") {
                            self.sorin_single_combat_kept_game.insert(actor);
                            if self.sorin_vengeful_reanimated_game.contains(&actor) {
                                self.credit_once_per_game(
                                    out,
                                    actor,
                                    "native:story:sorin-single-combat-vengeful",
                                );
                            }
                        }
                    }
                    if entered_bf
                        && matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                        && resolving_str == Some("Sorin, Vengeful Bloodlord")
                        && zone.after.types.contains(&CardType::Creature)
                        && let Some(actor) = event_actor
                    {
                        self.sorin_vengeful_reanimated_game.insert(actor);
                        if self.sorin_single_combat_kept_game.contains(&actor) {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:sorin-single-combat-vengeful",
                            );
                        }
                    }

                    // Karn Ch. 5: Venser, the Sojourner dies while controlling Melira and a Karn (or sets up same-turn Karn Liberated).
                    if died
                        && zone
                            .before
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Venser, the Sojourner")
                        && let Some(seat) = zone.before.object.controller()
                    {
                        self.venser_died_this_turn.insert(seat);
                        if controls_name_contains(seat, "Melira")
                            && controls_name_contains(seat, "Karn")
                        {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:karn-venser-sacrifice",
                            );
                        }
                    }

                    // Karn Ch. 6: Restart the game with Karn Liberated's -14, putting 2+ exiled permanents onto the battlefield.
                    if entered_bf
                        && zone.before.object.zone() == ObjectZone::Exile
                        && resolving_str == Some("Karn Liberated")
                        && let Some(actor) = event_actor
                        && let Some(entry_id) = event_entry_id
                    {
                        let count = {
                            let entry = self
                                .karn_liberated_restarted_put_by_entry
                                .entry((actor, entry_id))
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 2 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:karn-liberated-restart",
                            );
                        }
                    }

                    // Karn Ch. 10: Destroy 7+ nonland permanents at once with Karn's Sylex.
                    if left_bf
                        && matches!(zone.reason, ZoneReason::Destroyed)
                        && !zone.before.types.contains(&CardType::Land)
                        && resolving_str == Some("Karn's Sylex")
                        && let Some(actor) = event_actor
                        && let Some(entry_id) = event_entry_id
                    {
                        let count = {
                            let entry = self
                                .karn_sylex_destroyed_by_entry
                                .entry((actor, entry_id))
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 7 {
                            self.credit_once_per_game(out, actor, "native:story:karn-sylex-wipe");
                        }
                    }

                    // Karn Ch. 11: Destroy or exile any Elesh Norn using a Karn permanent, Karn emblem, Karn's Sylex, or Mirrodin Avenged.
                    if (died
                        || (exiled_from_bf
                            && !matches!(zone.reason, ZoneReason::ExileToBattlefield)))
                        && zone
                            .before
                            .current_names
                            .iter()
                            .any(|n| n.as_str().contains("Elesh Norn"))
                    {
                        if resolving_str
                            .is_some_and(|s| s.contains("Karn") || s == "Mirrodin Avenged")
                            && let Some(actor) = event_actor
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:karn-mirrodin-avenged-norn",
                            );
                        }
                        if let Some(emblem) = resolving_emblem
                            && let Some(&emblem_owner) =
                                self.karn_living_legacy_emblem_owners_game.get(&emblem)
                        {
                            self.credit_once_per_game(
                                out,
                                emblem_owner,
                                "native:story:karn-mirrodin-avenged-norn",
                            );
                        }
                        if died
                            && let Some(actor) = self
                                .karn_damaged_elesh_norn_this_turn
                                .remove(&zone.before.object.id())
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:karn-mirrodin-avenged-norn",
                            );
                        }
                    }

                    // Yawgmoth Ch. 1: Kill a creature with Phthisis.
                    if left_bf
                        && matches!(zone.reason, ZoneReason::Destroyed)
                        && zone.before.types.contains(&CardType::Creature)
                        && resolving_str == Some("Phthisis")
                        && let Some(actor) = event_actor
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:yawgmoth-phthisis-halcyon",
                        );
                    }

                    // Yawgmoth Ch. 2: Tutor a card with Planar Portal while controlling Yawgmoth, Thran Physician.
                    if matches!(zone.before.object.zone(), ObjectZone::Library(_))
                        && matches!(zone.after.object.zone(), ObjectZone::Hand(_))
                        && resolving_str == Some("Planar Portal")
                        && let Some(actor) = event_actor
                        && controls_exact_name(actor, "Yawgmoth, Thran Physician")
                    {
                        self.credit_once_per_game(out, actor, "native:story:yawgmoth-dyfed-portal");
                    }

                    // Yawgmoth Ch. 3: Destroy 3+ nonartifact creatures with Phyrexian Scriptures Ch. II while controlling the Ch. I artifact.
                    if left_bf
                        && matches!(zone.reason, ZoneReason::Destroyed)
                        && zone.before.types.contains(&CardType::Creature)
                        && !zone.before.types.contains(&CardType::Artifact)
                        && resolving_str == Some("Phyrexian Scriptures")
                        && let Some(actor) = event_actor
                        && let Some(entry_id) = event_entry_id
                    {
                        let count = {
                            let entry = self
                                .phyrexian_scriptures_destroyed_by_entry
                                .entry((actor, entry_id))
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        let controls_ch1_artifact = count >= 3
                            && self
                                .phyrexian_scriptures_artifacts_game
                                .get(&actor)
                                .is_some_and(|ids| {
                                    evaluated.is_some_and(|eval| {
                                        ids.iter().any(|id| {
                                            eval.objects.get(id).is_some_and(|c| {
                                                c.zone == ObjectZone::Battlefield
                                                    && c.controller == Some(actor)
                                            })
                                        })
                                    })
                                });
                        if controls_ch1_artifact {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:yawgmoth-phyrexian-scriptures",
                            );
                        }
                    }

                    // Yawgmoth Ch. 4: Track creature reanimated by The Cruelty of Gix Ch. III.
                    if entered_bf
                        && matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                        && resolving_str == Some("The Cruelty of Gix")
                        && zone.after.types.contains(&CardType::Creature)
                        && let Some(actor) = event_actor
                    {
                        self.cruelty_of_gix_reanimated_game
                            .insert(zone.after.object.id(), actor);
                    }

                    // Yawgmoth Ch. 5: Meld Mishra, Claimed by Gix and Phyrexian Dragon Engine into Mishra, Lost to Phyrexia.
                    if entered_bf
                        && zone
                            .after
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Mishra, Lost to Phyrexia")
                        && let Some(seat) = zone.after.object.controller()
                    {
                        self.credit_once_per_game(
                            out,
                            seat,
                            "native:story:yawgmoth-mishra-lost-to-phyrexia",
                        );
                    }

                    // Yawgmoth Ch. 8: Track Volrath the Fallen or Crovax the Cursed dying for same-turn Ascendant Evincar.
                    if died
                        && zone.before.current_names.iter().any(|n| {
                            matches!(n.as_str(), "Volrath the Fallen" | "Crovax the Cursed")
                        })
                    {
                        self.volrath_or_crovax_died_this_turn = true;
                    }

                    // Yawgmoth Ch. 9: Destroy a legendary creature with Tsabo Tavoc's {B}{B} ability.
                    if left_bf
                        && matches!(zone.reason, ZoneReason::Destroyed)
                        && resolving_str == Some("Tsabo Tavoc")
                        && zone.before.types.contains(&CardType::Creature)
                        && zone
                            .before
                            .current_supertypes
                            .contains(&Supertype::Legendary)
                        && let Some(actor) = event_actor
                    {
                        self.tsabo_tavoc_killed_legend_game.insert(actor);
                        if self
                            .tsabo_tavoc_combat_damage_game
                            .get(&actor)
                            .copied()
                            .unwrap_or(0)
                            >= 7
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:yawgmoth-tsabo-tavoc-hunt",
                            );
                        }
                    }

                    // Yawgmoth Ch. 10: Return 3+ lands with Planar Overlay while controlling Urborg, Tomb of Yawgmoth and Volrath's Stronghold.
                    if left_bf
                        && matches!(zone.after.object.zone(), ObjectZone::Hand(_))
                        && zone.before.types.contains(&CardType::Land)
                        && resolving_str == Some("Planar Overlay")
                        && let Some(actor) = event_actor
                        && let Some(entry_id) = event_entry_id
                    {
                        let count = {
                            let entry = self
                                .planar_overlay_lands_by_entry
                                .entry((actor, entry_id))
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 3
                            && (self
                                .planar_overlay_cast_with_both_entries
                                .contains(&(actor, entry_id))
                                || (controls_exact_name(actor, "Urborg, Tomb of Yawgmoth")
                                    && controls_exact_name(actor, "Volrath's Stronghold")))
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:yawgmoth-rathi-overlay",
                            );
                        }
                    }

                    // Yawgmoth Ch. 11: Use Yawgmoth's Vile Offering to reanimate Hanna, Ship's Navigator and destroy any Urza.
                    if resolving_str == Some("Yawgmoth's Vile Offering")
                        && let Some(actor) = event_actor
                        && let Some(entry_id) = event_entry_id
                    {
                        if entered_bf
                            && matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                            && zone
                                .after
                                .current_names
                                .iter()
                                .any(|n| n.as_str() == "Hanna, Ship's Navigator")
                        {
                            self.vile_offering_hanna_by_entry.insert((actor, entry_id));
                        }
                        if left_bf
                            && matches!(zone.reason, ZoneReason::Destroyed)
                            && zone
                                .before
                                .current_names
                                .iter()
                                .any(|n| n.as_str().contains("Urza"))
                        {
                            self.vile_offering_urza_by_entry.insert((actor, entry_id));
                        }
                        if self
                            .vile_offering_hanna_by_entry
                            .contains(&(actor, entry_id))
                            && self
                                .vile_offering_urza_by_entry
                                .contains(&(actor, entry_id))
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:yawgmoth-vile-offering",
                            );
                        }
                    }

                    // Yawgmoth Ch. 12: Cast 5+ spells from your graveyard in the same turn after resolving Yawgmoth's Will.
                    if matches!(zone.reason, ZoneReason::CastAnnouncement)
                        && matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                        && let Some(seat) = zone.after.object.controller()
                        && self.yawgmoth_will_active_this_turn.contains(&seat)
                    {
                        let count = {
                            let entry = self
                                .yawgmoth_will_gy_casts_this_turn
                                .entry(seat)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 5 {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:yawgmoth-will-graveyard",
                            );
                        }
                    }

                    // Yawgmoth Ch. 13: Count creatures dying to Toxic Deluge (X = 5+) or Planar Despair with Yawgmoth + Urborg out.
                    if died
                        && zone.before.types.contains(&CardType::Creature)
                        && let Some(actor) = self
                            .yawgmoth_death_cloud_affected_this_turn
                            .remove(&zone.before.object.id())
                    {
                        let kills = {
                            let entry = self
                                .yawgmoth_death_cloud_kills_this_turn
                                .entry(actor)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if kills >= 5 {
                            self.yawgmoth_death_cloud_finale_game.insert(actor);
                        }
                    }

                    // Yawgmoth Ch. 4: Destroy 6+ lands with Fall of the Thran Ch. I while controlling an artifact or Rebbec.
                    if left_bf
                        && matches!(zone.reason, ZoneReason::Destroyed)
                        && zone.before.types.contains(&CardType::Land)
                        && resolving_str == Some("Fall of the Thran")
                        && let Some(actor) = event_actor
                        && let Some(entry_id) = event_entry_id
                    {
                        let lands = {
                            let entry = self
                                .fall_of_the_thran_lands_by_entry
                                .entry((actor, entry_id))
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        let has_rebbec_or_artifact =
                            controls_exact_name(actor, "Rebbec, Architect of Ascension")
                                || evaluated.is_some_and(|eval| {
                                    eval.objects.values().any(|c| {
                                        c.zone == ObjectZone::Battlefield
                                            && c.controller == Some(actor)
                                            && c.current_types.contains(&CardType::Artifact)
                                    })
                                });
                        if lands >= 6 && has_rebbec_or_artifact {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:yawgmoth-fall-of-the-thran",
                            );
                        }
                    }

                    // Yawgmoth Ch. 5: Draw 3+ cards in a game with Gix, Yawgmoth Praetor.
                    if let ZoneReason::Draw { player } = zone.reason
                        && resolving_str == Some("Gix, Yawgmoth Praetor")
                    {
                        let draws = {
                            let entry = self.gix_praetor_draws_game.entry(player).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if draws >= 3 {
                            self.credit_once_per_game(
                                out,
                                player,
                                "native:story:yawgmoth-gix-praetor-cult",
                            );
                        }
                    }

                    // Yawgmoth Ch. 11: Pump Volrath the Fallen for +6/+6 in one turn, or recur 2+ creatures with Volrath's Stronghold.
                    if matches!(zone.before.object.zone(), ObjectZone::Hand(_))
                        && matches!(zone.after.object.zone(), ObjectZone::Graveyard(_))
                        && zone.before.types.contains(&CardType::Creature)
                        && resolving_str == Some("Volrath the Fallen")
                        && let Some(actor) = event_actor
                    {
                        let mv = evaluated
                            .and_then(|e| e.objects.get(&zone.after.object.id()))
                            .and_then(|c| rules_int_to_u64(&c.defined.mana_value))
                            .unwrap_or(0);
                        if mv > 0 {
                            let pump = {
                                let entry =
                                    self.volrath_fallen_pump_this_turn.entry(actor).or_insert(0);
                                *entry = entry.saturating_add(mv);
                                *entry
                            };
                            if pump >= 6 {
                                self.credit_once_per_game(
                                    out,
                                    actor,
                                    "native:story:yawgmoth-volrath-stronghold",
                                );
                            }
                        }
                    }
                    if matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                        && matches!(zone.after.object.zone(), ObjectZone::Library(_))
                        && zone.before.types.contains(&CardType::Creature)
                        && resolving_str == Some("Volrath's Stronghold")
                        && let Some(actor) = event_actor
                    {
                        let recurs = {
                            let entry = self
                                .volrath_stronghold_recurs_game
                                .entry(actor)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if recurs >= 2 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:yawgmoth-volrath-stronghold",
                            );
                        }
                    }

                    // Yawgmoth Ch. 13: Counter 2+ spells in one game with Ertai, the Corrupted.
                    if matches!(zone.reason, ZoneReason::Countered)
                        && resolving_str == Some("Ertai, the Corrupted")
                        && let Some(actor) = event_actor
                    {
                        let count = {
                            let entry =
                                self.ertai_corrupted_counters_game.entry(actor).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 2 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:yawgmoth-ertai-corrupted",
                            );
                        }
                    }

                    // Yawgmoth Ch. 14: Sacrifice 3+ creatures in one turn to Phyrexian Plaguelord or Phyrexian Tower and kill 2+ creatures.
                    if left_bf
                        && matches!(
                            zone.reason,
                            ZoneReason::Sacrifice { .. } | ZoneReason::SacrificeCost
                        )
                        && zone.before.types.contains(&CardType::Creature)
                        && matches!(
                            resolving_str,
                            Some("Phyrexian Plaguelord" | "Phyrexian Tower")
                        )
                        && let Some(actor) = event_actor
                    {
                        let sacs = {
                            let entry = self
                                .yawgmoth_plague_tower_sacs_this_turn
                                .entry(actor)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if sacs >= 3 && self.yawgmoth_non_sac_creature_deaths_this_turn >= 2 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:yawgmoth-phyrexian-tower-plague",
                            );
                        }
                    }
                    if died
                        && zone.before.types.contains(&CardType::Creature)
                        && !matches!(
                            zone.reason,
                            ZoneReason::Sacrifice { .. } | ZoneReason::SacrificeCost
                        )
                    {
                        self.yawgmoth_non_sac_creature_deaths_this_turn += 1;
                        if self.yawgmoth_non_sac_creature_deaths_this_turn >= 2 {
                            let qualified: Vec<SeatId> = self
                                .yawgmoth_plague_tower_sacs_this_turn
                                .iter()
                                .filter_map(|(&seat, &sacs)| (sacs >= 3).then_some(seat))
                                .collect();
                            for seat in qualified {
                                self.credit_once_per_game(
                                    out,
                                    seat,
                                    "native:story:yawgmoth-phyrexian-tower-plague",
                                );
                            }
                        }
                    }

                    // Yawgmoth Ch. 15: Reanimate a creature with mana value 6+ using Phyrexian Delver's enter trigger.
                    if entered_bf
                        && matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                        && resolving_str == Some("Phyrexian Delver")
                        && zone.after.types.contains(&CardType::Creature)
                        && evaluated
                            .and_then(|e| e.objects.get(&zone.after.object.id()))
                            .and_then(|c| rules_int_to_u64(&c.defined.mana_value))
                            .unwrap_or(0)
                            >= 6
                        && let Some(actor) = event_actor
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:yawgmoth-phyrexian-delver",
                        );
                    }

                    // Eldrazi Ch. 1: Play 3+ Wastes and cast an Eldrazi spell in the same game.
                    if entered_bf
                        && matches!(zone.reason, ZoneReason::LandPlay)
                        && zone
                            .after
                            .current_names
                            .iter()
                            .any(|n| matches!(n.as_str(), "Wastes" | "Snow-Covered Wastes"))
                        && let Some(seat) = zone.after.object.controller()
                    {
                        let played = {
                            let entry = self.eldrazi_wastes_played_game.entry(seat).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if played >= 3 && self.eldrazi_cast_any_game.contains(&seat) {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:eldrazi-wastes-pre-zendikar",
                            );
                        }
                    }

                    // Eldrazi Ch. 2: Exile an Eldrazi creature with Aligned Hedron Network.
                    if exiled_from_bf
                        && resolving_str == Some("Aligned Hedron Network")
                        && zone.before.types.contains(&CardType::Creature)
                        && has_subtype(vocab, &zone.before.creature_subtypes, "Eldrazi")
                        && let Some(actor) = event_actor
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:eldrazi-hedron-network-trap",
                        );
                    }

                    // Eldrazi Ch. 4: Search for an Eldrazi creature with Eye of Ugin.
                    if matches!(zone.before.object.zone(), ObjectZone::Library(_))
                        && matches!(zone.after.object.zone(), ObjectZone::Hand(_))
                        && resolving_str == Some("Eye of Ugin")
                        && zone.after.types.contains(&CardType::Creature)
                        && has_subtype(vocab, &zone.after.creature_subtypes, "Eldrazi")
                        && let Some(actor) = event_actor
                    {
                        let names = self
                            .eye_of_ugin_tutored_eldrazi_game
                            .entry(actor)
                            .or_default();
                        for n in zone.after.current_names.iter() {
                            names.insert(n.as_str().to_string());
                        }
                    }

                    // Eldrazi Ch. 5: Sacrifice 3+ Eldrazi Spawn or Scions in one turn with Awakening Zone + cast an Eldrazi.
                    if left_bf
                        && matches!(
                            zone.reason,
                            ZoneReason::Sacrifice { .. } | ZoneReason::SacrificeCost
                        )
                        && has_subtype(vocab, &zone.before.creature_subtypes, "Eldrazi")
                        && (has_subtype(vocab, &zone.before.creature_subtypes, "Spawn")
                            || has_subtype(vocab, &zone.before.creature_subtypes, "Scion"))
                        && let Some(seat) = zone.before.object.controller()
                    {
                        let sacs = {
                            let entry = self
                                .eldrazi_spawn_scion_sacs_this_turn
                                .entry(seat)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if sacs >= 3
                            && self.eldrazi_cast_this_turn.contains(&seat)
                            && controls_exact_name(seat, "Awakening Zone")
                        {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:eldrazi-awakening-zone-brood",
                            );
                        }
                    }

                    // Eldrazi Ch. 6: Resolve All Is Dust forcing 4+ colored permanents to be sacrificed while controlling an Eldrazi.
                    if left_bf
                        && matches!(
                            zone.reason,
                            ZoneReason::Sacrifice { .. } | ZoneReason::SacrificeCost
                        )
                        && !zone.before.colors.is_empty()
                        && resolving_str == Some("All Is Dust")
                        && let Some(actor) = event_actor
                        && let Some(entry_id) = event_entry_id
                    {
                        let sacs = {
                            let entry = self
                                .all_is_dust_colored_sacs_by_entry
                                .entry((actor, entry_id))
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if sacs >= 4
                            && evaluated.is_some_and(|eval| {
                                count_controlled_subtype(eval, vocab, actor, "Eldrazi") >= 1
                            })
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:eldrazi-all-is-dust-sea-gate",
                            );
                        }
                    }

                    // Eldrazi Ch. 8: Exile 4+ opponent permanents with Bane of Bala Ged in a single game.
                    if exiled_from_bf
                        && resolving_str == Some("Bane of Bala Ged")
                        && let Some(actor) = event_actor
                        && zone.before.object.controller() != Some(actor)
                    {
                        let count = {
                            let entry = self.bane_of_bala_ged_exiles_game.entry(actor).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 4 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:eldrazi-bane-of-bala-ged",
                            );
                        }
                    }

                    // Eldrazi Ch. 10: Attack with Ulamog, the Ceaseless Hunger and exile 20 cards from an opponent's library.
                    if matches!(zone.before.object.zone(), ObjectZone::Library(_))
                        && zone.after.object.zone() == ObjectZone::Exile
                        && resolving_str == Some("Ulamog, the Ceaseless Hunger")
                        && let Some(actor) = event_actor
                        && let Some(entry_id) = event_entry_id
                        && zone.before.object.owner() != actor
                    {
                        let count = {
                            let entry = self
                                .ulamog_ceaseless_exiled_by_entry
                                .entry((actor, entry_id))
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 20 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:eldrazi-ulamog-ceaseless-hunger",
                            );
                        }
                    }

                    // Eldrazi Ch. 11: Destroy a creature with Ob Nixilis Reignited's -3 while controlling any Ulamog.
                    if left_bf
                        && matches!(zone.reason, ZoneReason::Destroyed)
                        && zone.before.types.contains(&CardType::Creature)
                        && resolving_str == Some("Ob Nixilis Reignited")
                        && let Some(actor) = event_actor
                        && controls_name_contains(actor, "Ulamog")
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:eldrazi-ob-nixilis-break-ring",
                        );
                    }

                    // Eldrazi Ch. 12: Exile Kozilek's Return from graveyard and kill 2+ creatures with its damage.
                    if matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                        && zone.after.object.zone() == ObjectZone::Exile
                        && zone
                            .before
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Kozilek's Return")
                        && resolving_str == Some("Kozilek's Return")
                        && let Some(actor) = event_actor
                    {
                        self.kozileks_return_gy_exiled_this_turn.insert(actor);
                    }
                    if died
                        && zone.before.types.contains(&CardType::Creature)
                        && let Some(actor) = self
                            .kozileks_return_damaged_this_turn
                            .remove(&zone.before.object.id())
                        && self.kozileks_return_gy_exiled_this_turn.contains(&actor)
                    {
                        let kills = {
                            let entry = self
                                .kozileks_return_kills_this_turn
                                .entry(actor)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if kills >= 2 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:eldrazi-kozileks-return-erupt",
                            );
                        }
                    }

                    // Eldrazi Ch. 13: Counter a spell with Kozilek, the Great Distortion's discard ability.
                    if matches!(zone.reason, ZoneReason::Countered)
                        && resolving_str == Some("Kozilek, the Great Distortion")
                        && let Some(actor) = event_actor
                        && self.kozilek_distortion_cast_game.contains(&actor)
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:eldrazi-kozilek-great-distortion",
                        );
                    }

                    // Eldrazi Ch. 16: Meld Hanweir Garrison and Hanweir Battlements into Hanweir, the Writhing Township.
                    if entered_bf
                        && zone
                            .after
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Hanweir, the Writhing Township")
                        && let Some(seat) = zone.after.object.controller()
                    {
                        self.credit_once_per_game(out, seat, "native:story:eldrazi-hanweir-meld");
                    }

                    // Eldrazi Ch. 17: Meld Bruna, the Fading Light and Gisela, the Broken Blade into Brisela, Voice of Nightmares.
                    if entered_bf
                        && zone
                            .after
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Brisela, Voice of Nightmares")
                        && let Some(seat) = zone.after.object.controller()
                    {
                        self.credit_once_per_game(out, seat, "native:story:eldrazi-brisela-meld");
                    }

                    // Phyrexia Ch. 2: Return 2+ artifacts with Glissa, the Traitor in one game.
                    if matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                        && matches!(zone.after.object.zone(), ObjectZone::Hand(_))
                        && zone.after.types.contains(&CardType::Artifact)
                        && resolving_str == Some("Glissa, the Traitor")
                        && let Some(actor) = event_actor
                    {
                        let count = {
                            let entry = self.glissa_traitor_returns_game.entry(actor).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 2 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:phyrexia-fallen-champions",
                            );
                        }
                    }

                    // Phyrexia Ch. 3: Kill 4+ creatures with Black Sun's Zenith (X = 3+).
                    if died
                        && zone.before.types.contains(&CardType::Creature)
                        && let Some(actor) = self
                            .black_sun_zenith_affected_this_turn
                            .remove(&zone.before.object.id())
                    {
                        let kills = {
                            let entry = self
                                .black_sun_zenith_kills_this_turn
                                .entry(actor)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if kills >= 4 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:phyrexia-unlife-black-sun",
                            );
                        }
                    }

                    // Phyrexia Ch. 4: Force 3+ opponent sacrifices with Phyrexian Obliterator.
                    if left_bf
                        && matches!(
                            zone.reason,
                            ZoneReason::Sacrifice { .. } | ZoneReason::SacrificeCost
                        )
                        && resolving_str == Some("Phyrexian Obliterator")
                        && let Some(actor) = event_actor
                        && zone.before.object.controller() != Some(actor)
                    {
                        let count = {
                            let entry = self
                                .phyrexian_obliterator_sacs_game
                                .entry(actor)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 3 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:phyrexia-core-horrors",
                            );
                        }
                    }

                    // Phyrexia Ch. 6: Draw 7 cards with Jin-Gitaxias, Core Augur, or reanimate 2+ creatures with Sheoldred, Whispering One.
                    if let ZoneReason::Draw { player } = zone.reason
                        && resolving_str == Some("Jin-Gitaxias, Core Augur")
                        && let Some(entry_id) = event_entry_id
                    {
                        let draws = {
                            let entry = self
                                .jin_core_augur_draws_by_entry
                                .entry((player, entry_id))
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if draws >= 7 {
                            self.credit_once_per_game(
                                out,
                                player,
                                "native:story:phyrexia-jin-sheoldred",
                            );
                        }
                    }
                    if entered_bf
                        && matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                        && zone.after.types.contains(&CardType::Creature)
                        && resolving_str == Some("Sheoldred, Whispering One")
                        && let Some(actor) = event_actor
                    {
                        let count = {
                            let entry = self
                                .sheoldred_whispering_reanimates_game
                                .entry(actor)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 2 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:phyrexia-jin-sheoldred",
                            );
                        }
                    }

                    // Phyrexia Ch. 7: Kill 2+ opponent creatures with Elesh Norn, Grand Cenobite's -2/-2.
                    if died
                        && matches!(zone.reason, ZoneReason::StateBased(_))
                        && zone.before.types.contains(&CardType::Creature)
                        && let Some(eval) = evaluated
                    {
                        let norn_controllers: BTreeSet<SeatId> = eval
                            .objects
                            .values()
                            .filter(|c| {
                                c.zone == ObjectZone::Battlefield
                                    && c.current_names
                                        .iter()
                                        .any(|n| n.as_str() == "Elesh Norn, Grand Cenobite")
                            })
                            .filter_map(|c| c.controller)
                            .collect();
                        for seat in norn_controllers {
                            if zone.before.object.controller() != Some(seat) {
                                let kills = {
                                    let entry =
                                        self.elesh_norn_gc_kills_game.entry(seat).or_insert(0);
                                    *entry += 1;
                                    *entry
                                };
                                if kills >= 2 {
                                    self.credit_once_per_game(
                                        out,
                                        seat,
                                        "native:story:phyrexia-grand-cenobite",
                                    );
                                }
                            }
                        }
                    }

                    // Phyrexia Ch. 9: Draw with Cosmos Elixir while controlling Vorinclex, Monstrous Raider.
                    if let ZoneReason::Draw { player } = zone.reason
                        && resolving_str == Some("Cosmos Elixir")
                        && controls_exact_name(player, "Vorinclex, Monstrous Raider")
                    {
                        self.credit_once_per_game(
                            out,
                            player,
                            "native:story:phyrexia-kaldheim-vorinclex",
                        );
                    }

                    // Phyrexia Ch. 11: Cast 2+ spells from your library via The Reality Chip.
                    if matches!(zone.reason, ZoneReason::CastAnnouncement)
                        && matches!(zone.before.object.zone(), ObjectZone::Library(_))
                        && let Some(seat) = zone.after.object.controller()
                        && controls_exact_name(seat, "The Reality Chip")
                    {
                        let count = {
                            let entry = self.reality_chip_lib_casts_game.entry(seat).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 2 {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:phyrexia-reality-chip-tamiyo",
                            );
                        }
                    }

                    // Phyrexia Ch. 12 (Bug #8): Track cards exiled by Urabrask, Heretic Praetor + spells/lands played from exile via before.object.id().
                    if zone.after.object.zone() == ObjectZone::Exile
                        && resolving_str == Some("Urabrask, Heretic Praetor")
                        && let Some(actor) = event_actor
                    {
                        self.urabrask_heretic_exiled_objects
                            .entry(actor)
                            .or_default()
                            .insert(zone.after.object.id());
                    }
                    if zone.before.object.zone() == ObjectZone::Exile
                        && ((entered_bf && zone.after.types.contains(&CardType::Land))
                            || matches!(zone.reason, ZoneReason::CastAnnouncement))
                        && let Some(seat) = zone.after.object.controller()
                        && self
                            .urabrask_heretic_exiled_objects
                            .get(&seat)
                            .is_some_and(|set| set.contains(&zone.before.object.id()))
                    {
                        let played = {
                            let entry = self.urabrask_heretic_played_game.entry(seat).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if played >= 3 {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:phyrexia-capenna-urabrask",
                            );
                        }
                    }

                    // Phyrexia Ch. 17: Put 4+ cards into your hand with Atraxa, Grand Unifier.
                    if matches!(zone.before.object.zone(), ObjectZone::Library(_))
                        && matches!(zone.after.object.zone(), ObjectZone::Hand(_))
                        && resolving_str == Some("Atraxa, Grand Unifier")
                        && let Some(actor) = event_actor
                        && let Some(entry_id) = event_entry_id
                    {
                        let count = {
                            let entry = self
                                .atraxa_gu_hand_by_entry
                                .entry((actor, entry_id))
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 4 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:phyrexia-grand-unifier-vraska",
                            );
                        }
                    }

                    // Phyrexia Ch. 18: Resolve Breach the Multiverse and put creatures or planeswalkers with total MV 10+ into play.
                    if entered_bf
                        && resolving_str == Some("Breach the Multiverse")
                        && (zone.after.types.contains(&CardType::Creature)
                            || zone.after.types.contains(&CardType::Planeswalker))
                        && let Some(actor) = event_actor
                        && let Some(entry_id) = event_entry_id
                        && zone.after.object.controller() == Some(actor)
                    {
                        let mv = evaluated
                            .and_then(|e| e.objects.get(&zone.after.object.id()))
                            .and_then(|c| rules_int_to_u64(&c.defined.mana_value))
                            .unwrap_or(0);
                        let total = {
                            let entry = self
                                .breach_multiverse_mv_by_entry
                                .entry((actor, entry_id))
                                .or_insert(0);
                            *entry = entry.saturating_add(mv);
                            *entry
                        };
                        if total >= 10 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:phyrexia-breach-the-multiverse",
                            );
                        }
                    }

                    // Phyrexia Ch. 20: Put 3+ Praetors onto the battlefield with Realmbreaker, the Invasion Tree.
                    if entered_bf
                        && resolving_str == Some("Realmbreaker, the Invasion Tree")
                        && has_subtype(vocab, &zone.after.creature_subtypes, "Praetor")
                        && let Some(actor) = event_actor
                    {
                        *self
                            .realmbreaker_praetors_put_game
                            .entry(actor)
                            .or_insert(0) += 1;
                    }

                    // Dack Ch. 1: Discard 2+ artifacts to Dack Fayden's +1 (+ 2 activations in one game).
                    if let ZoneReason::Discard { player } = zone.reason
                        && resolving_str == Some("Dack Fayden")
                        && zone.before.types.contains(&CardType::Artifact)
                        && event_actor == Some(player)
                    {
                        let discards = {
                            let entry = self
                                .dack_plus1_artifact_discards_game
                                .entry(player)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if discards >= 2
                            && self
                                .dack_plus1_activations_game
                                .get(&player)
                                .copied()
                                .unwrap_or(0)
                                >= 2
                        {
                            self.credit_once_per_game(
                                out,
                                player,
                                "native:story:dack-psychometry-loot",
                            );
                        }
                    }

                    // Dack Ch. 3: Cast Faithless Looting from hand and for Flashback while controlling Dack Fayden.
                    if matches!(zone.reason, ZoneReason::CastAnnouncement)
                        && zone
                            .after
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Faithless Looting")
                        && let Some(seat) = zone.after.object.controller()
                        && controls_exact_name(seat, "Dack Fayden")
                    {
                        if matches!(zone.before.object.zone(), ObjectZone::Hand(_)) {
                            self.dack_looting_hand_game.insert(seat);
                        }
                        if matches!(zone.before.object.zone(), ObjectZone::Graveyard(_)) {
                            self.dack_looting_gy_game.insert(seat);
                        }
                        if self.dack_looting_hand_game.contains(&seat)
                            && self.dack_looting_gy_game.contains(&seat)
                        {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:dack-faithless-looting-flashback",
                            );
                        }
                    }

                    // Dack Ch. 4 (Bug #2): Dack Fayden +1 + Notion Thief stealing 2+ draws (synthetic replacement entry) and forcing 2 opponent discards.
                    if let ZoneReason::Draw { player } = zone.reason
                        && controls_exact_name(player, "Notion Thief")
                        && (resolving_str == Some("Dack Fayden")
                            || controls_exact_name(player, "Dack Fayden"))
                        && matches!(
                            event.cause,
                            EventCause::Draw {
                                origin: DrawOrigin::Instruction { .. },
                                ..
                            }
                        )
                    {
                        let draws = {
                            let entry = self
                                .dack_notion_thief_draws_this_turn
                                .entry(player)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if draws >= 2
                            && self
                                .dack_notion_thief_discards_this_turn
                                .get(&player)
                                .copied()
                                .unwrap_or(0)
                                >= 2
                        {
                            self.credit_once_per_game(
                                out,
                                player,
                                "native:story:dack-notion-thief-heist",
                            );
                        }
                    }
                    if resolving_str == Some("Dack Fayden")
                        && let Some(actor) = event_actor
                        && controls_exact_name(actor, "Notion Thief")
                        && let ZoneReason::Discard { player } = zone.reason
                        && player != actor
                    {
                        let discards = {
                            let entry = self
                                .dack_notion_thief_discards_this_turn
                                .entry(actor)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if discards >= 2
                            && self
                                .dack_notion_thief_draws_this_turn
                                .get(&actor)
                                .copied()
                                .unwrap_or(0)
                                >= 2
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:dack-notion-thief-heist",
                            );
                        }
                    }

                    // Dack Ch. 6: Draw 2+ Monarch end-step cards in one game after becoming Monarch with Dack Fayden.
                    if let ZoneReason::Draw { player } = zone.reason
                        && state.turn().is_some_and(|t| t.position().step == Step::End)
                        && state.execution().monarch() == Some(player)
                        && self.dack_became_monarch_game.contains(&player)
                    {
                        let draws = {
                            let entry = self.dack_monarch_draws_game.entry(player).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if draws >= 2 {
                            self.credit_once_per_game(
                                out,
                                player,
                                "native:story:dack-take-the-crown",
                            );
                        }
                    }

                    // Dack Ch. 7: Control Dack Fayden + Ashiok, Nightmare Weaver, steal a creature or exile 9+ cards with Ashiok.
                    if resolving_str == Some("Ashiok, Nightmare Weaver")
                        && let Some(actor) = event_actor
                        && controls_exact_name(actor, "Dack Fayden")
                        && controls_exact_name(actor, "Ashiok, Nightmare Weaver")
                    {
                        if entered_bf
                            && zone.before.object.zone() == ObjectZone::Exile
                            && zone.after.types.contains(&CardType::Creature)
                            && zone.after.object.controller() == Some(actor)
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:dack-ashiok-nightmare-heist",
                            );
                        }
                        if matches!(zone.before.object.zone(), ObjectZone::Library(_))
                            && zone.after.object.zone() == ObjectZone::Exile
                        {
                            let exiled = {
                                let entry = self.dack_ashiok_exiled_game.entry(actor).or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if exiled >= 9 {
                                self.credit_once_per_game(
                                    out,
                                    actor,
                                    "native:story:dack-ashiok-nightmare-heist",
                                );
                            }
                        }
                    }

                    // Dack Ch. 8: Cast 3+ spells from graveyard with Underworld Breach in one turn while controlling Dack Fayden.
                    if matches!(zone.reason, ZoneReason::CastAnnouncement)
                        && matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                        && let Some(seat) = zone.after.object.controller()
                        && controls_exact_name(seat, "Underworld Breach")
                        && controls_exact_name(seat, "Dack Fayden")
                    {
                        let count = {
                            let entry = self.dack_breach_casts_this_turn.entry(seat).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 3 {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:dack-underworld-breach-escape",
                            );
                        }
                    }

                    // Dack Ch. 9: Resolve Spark Harvest destroying a planeswalker while controlling Dack Fayden (or Dack himself), then win.
                    if left_bf
                        && matches!(zone.reason, ZoneReason::Destroyed)
                        && zone.before.types.contains(&CardType::Planeswalker)
                        && resolving_str == Some("Spark Harvest")
                        && let Some(actor) = event_actor
                        && (controls_exact_name(actor, "Dack Fayden")
                            || (zone
                                .before
                                .current_names
                                .iter()
                                .any(|n| n.as_str() == "Dack Fayden")
                                && zone.before.object.controller() == Some(actor)))
                    {
                        self.dack_spark_harvest_pw_game.insert(actor);
                    }

                    // Teferi Ch. 8: Teferi, Hero of Dominaria's -8 emblem exiles 5+ opponent permanents.
                    if exiled_from_bf
                        && let Some(emblem) = resolving_emblem
                        && let Some(&emblem_owner) =
                            self.teferi_hero_emblem_owners_game.get(&emblem)
                        && zone.before.object.controller() != Some(emblem_owner)
                    {
                        let count = {
                            let entry = self
                                .teferi_hero_emblem_exiles_game
                                .entry(emblem_owner)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if count >= 5 {
                            self.credit_once_per_game(
                                out,
                                emblem_owner,
                                "native:story:teferi-hero-emblem-exile-5",
                            );
                        }
                    }

                    // Teferi Ch. 10: Time Wipe bounces own creature (instruction 0) and destroys 4+ creatures (instruction 1).
                    if resolving_str == Some("Time Wipe")
                        && left_bf
                        && zone.before.types.contains(&CardType::Creature)
                        && let Some(actor) = event_actor
                        && let Some(entry_id) = event_entry_id
                    {
                        if matches!(zone.after.object.zone(), ObjectZone::Hand(_))
                            && zone.before.object.controller() == Some(actor)
                        {
                            *self
                                .time_wipe_bounced_own_by_entry
                                .entry((actor, entry_id))
                                .or_insert(0) += 1;
                        }
                        if matches!(zone.reason, ZoneReason::Destroyed) {
                            *self
                                .time_wipe_destroyed_by_entry
                                .entry((actor, entry_id))
                                .or_insert(0) += 1;
                        }
                        if self.teferi_instant_time_wipe_this_turn.contains(&actor)
                            && self
                                .time_wipe_bounced_own_by_entry
                                .get(&(actor, entry_id))
                                .copied()
                                .unwrap_or(0)
                                >= 1
                            && self
                                .time_wipe_destroyed_by_entry
                                .get(&(actor, entry_id))
                                .copied()
                                .unwrap_or(0)
                                >= 4
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:teferi-time-raveler-instant-wipe",
                            );
                        }
                    }

                    // Teferi Ch. 13: Lands played from exile with The Temporal Anchor while controlling Teferi, Temporal Pilgrim.
                    if zone.before.object.zone() == ObjectZone::Exile
                        && entered_bf
                        && zone.after.types.contains(&CardType::Land)
                        && let Some(seat) = zone.after.object.controller()
                        && self
                            .temporal_anchor_exiled_objects
                            .get(&seat)
                            .is_some_and(|set| set.contains(&zone.before.object.id()))
                        && controls_exact_name(seat, "Teferi, Temporal Pilgrim")
                    {
                        let played = {
                            let entry = self
                                .temporal_anchor_played_with_pilgrim_game
                                .entry(seat)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if played >= 3 {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:teferi-temporal-anchor-pilgrim",
                            );
                        }
                    }

                    // Track cards exiled by Helvault, Jace Reawakened, Nahiri, Forged in Fury, or The Temporal Anchor.
                    if zone.after.object.zone() == ObjectZone::Exile {
                        if resolving_str == Some("The Temporal Anchor")
                            && let Some(actor) = event_actor
                        {
                            self.temporal_anchor_exiled_objects
                                .entry(actor)
                                .or_default()
                                .insert(zone.after.object.id());
                        }
                        if resolving_str == Some("Helvault")
                            && let Some(actor) = event_actor
                        {
                            self.helvault_exiled_cards
                                .insert(zone.after.object.id(), actor);
                        }
                        if resolving_str == Some("Jace Reawakened")
                            && let Some(actor) = event_actor
                        {
                            self.jace_reawakened_plotted_objects
                                .entry(actor)
                                .or_default()
                                .insert(zone.after.object.id());
                        }
                        if resolving_str == Some("Nahiri, Forged in Fury")
                            && let Some(actor) = event_actor
                        {
                            self.nahiri_forged_exiled_this_turn
                                .entry(actor)
                                .or_default()
                                .insert(zone.after.object.id());
                        }
                    }

                    // Helvault returns (Liliana Ch. 4: Griselbrand; Nahiri Ch. 3: Nahiri).
                    if entered_bf
                        && zone.before.object.zone() == ObjectZone::Exile
                        && matches!(
                            zone.reason,
                            ZoneReason::ReturnFromLinkedExile | ZoneReason::ExileToBattlefield
                        )
                        && (resolving_str == Some("Helvault")
                            || self
                                .helvault_exiled_cards
                                .contains_key(&zone.before.object.id()))
                    {
                        let credit_seat = self
                            .helvault_exiled_cards
                            .remove(&zone.before.object.id())
                            .or(event_actor)
                            .or(zone.after.object.controller());
                        if let Some(seat) = credit_seat {
                            if zone
                                .after
                                .current_names
                                .iter()
                                .any(|n| n.as_str() == "Griselbrand")
                            {
                                self.credit_once_per_game(
                                    out,
                                    seat,
                                    "native:story:liliana-griselbrand-helvault",
                                );
                            }
                            if zone
                                .after
                                .current_names
                                .iter()
                                .any(|n| n.as_str().contains("Nahiri"))
                            {
                                self.credit_once_per_game(
                                    out,
                                    seat,
                                    "native:story:nahiri-helvault-return",
                                );
                            }
                        }
                    }

                    // Liliana Ch. 3: Cause Kothophed, Soul Hoarder to be sacrificed to Liliana of the Veil.
                    if matches!(
                        zone.reason,
                        ZoneReason::Sacrifice { .. } | ZoneReason::SacrificeCost
                    ) && zone
                        .before
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Kothophed, Soul Hoarder")
                        && resolving_str == Some("Liliana of the Veil")
                        && let Some(actor) = event_actor
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:liliana-kothophed-sac-lotv",
                        );
                    }

                    // Liliana Ch. 6: Razaketh, the Foulblooded dies to Zombie combat damage or a Liliana ability.
                    if died
                        && zone
                            .before
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Razaketh, the Foulblooded")
                    {
                        for seat in self.zombie_damaged_razaketh_this_turn.clone() {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:liliana-razaketh-die",
                            );
                        }
                        if resolving_str.is_some_and(|s| s.contains("Liliana"))
                            && let Some(actor) = event_actor
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:liliana-razaketh-die",
                            );
                        }
                    }

                    // Liliana Ch. 7: Demonlord Belzenlok killed by Blackblade Reforged combat or exiled by Settle the Score.
                    if zone
                        .before
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Demonlord Belzenlok")
                    {
                        if died {
                            for seat in self.blackblade_damaged_belzenlok_this_turn.clone() {
                                self.credit_once_per_game(
                                    out,
                                    seat,
                                    "native:story:liliana-belzenlok-blackblade-or-settle",
                                );
                            }
                        }
                        if exiled_from_bf
                            && resolving_str == Some("Settle the Score")
                            && let Some(actor) = event_actor
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:liliana-belzenlok-blackblade-or-settle",
                            );
                        }
                    }

                    // Liliana Ch. 8: Command the Dreadhorde returning 4+ creatures/planeswalkers with 15+ damage taken.
                    if entered_bf
                        && resolving_str == Some("Command the Dreadhorde")
                        && (zone.after.types.contains(&CardType::Creature)
                            || zone.after.types.contains(&CardType::Planeswalker))
                        && let Some(seat) = zone.after.object.controller()
                    {
                        let ret = {
                            let entry = self
                                .command_dreadhorde_returned_this_turn
                                .entry(seat)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if ret >= 4
                            && self
                                .command_dreadhorde_damage_this_turn
                                .get(&seat)
                                .copied()
                                .unwrap_or(0)
                                >= 15
                        {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:liliana-command-dreadhorde-15",
                            );
                        }
                    }

                    // Elspeth Ch. 3: Elspeth, Sun's Champion -3 destroys 4+ creatures.
                    if left_bf
                        && matches!(zone.reason, ZoneReason::Destroyed)
                        && zone.before.types.contains(&CardType::Creature)
                        && resolving_str == Some("Elspeth, Sun's Champion")
                        && let Some(actor) = event_actor
                    {
                        *elspeth_suns_champion_destroyed_in_event
                            .entry(actor)
                            .or_insert(0) += 1;
                    }

                    // Elspeth Ch. 4: Exile Xenagos, God of Revels with Deicide or Godsend.
                    if exiled_from_bf
                        && zone
                            .before
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Xenagos, God of Revels")
                        && matches!(resolving_str, Some("Deicide" | "Godsend"))
                        && let Some(actor) = event_actor
                    {
                        self.credit_once_per_game(out, actor, "native:story:elspeth-exile-xenagos");
                    }

                    // Elspeth Ch. 5: Cast Elspeth, Sun's Nemesis for Escape while controlling Shadowspear.
                    if matches!(zone.reason, ZoneReason::CastAnnouncement)
                        && matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                        && zone
                            .after
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Elspeth, Sun's Nemesis")
                        && let Some(seat) = zone.after.object.controller()
                        && controls_exact_name(seat, "Shadowspear")
                    {
                        self.credit_once_per_game(
                            out,
                            seat,
                            "native:story:elspeth-escape-with-shadowspear",
                        );
                    }

                    // Elspeth Ch. 6: Exile opponent's Heliod or return an Elspeth card from graveyard with Elspeth Conquers Death.
                    if resolving_str == Some("Elspeth Conquers Death") {
                        if exiled_from_bf
                            && zone
                                .before
                                .current_names
                                .iter()
                                .any(|n| n.as_str().contains("Heliod"))
                            && let Some(actor) = event_actor
                            && zone.before.object.controller() != Some(actor)
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:elspeth-conquers-death",
                            );
                        }
                        if entered_bf
                            && matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                            && zone
                                .after
                                .current_names
                                .iter()
                                .any(|n| n.as_str().contains("Elspeth"))
                            && let Some(seat) = zone.after.object.controller()
                        {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:elspeth-conquers-death",
                            );
                        }
                    }

                    // Elspeth Ch. 9: Have an Elesh Norn die or be exiled by your spell/ability while controlling Archangel Elspeth (excluding self-transform).
                    if zone
                        .before
                        .current_names
                        .iter()
                        .any(|n| n.as_str().contains("Elesh Norn"))
                        && (died
                            || (exiled_from_bf
                                && !matches!(zone.reason, ZoneReason::ExileToBattlefield)
                                && event_actor
                                    .is_some_and(|a| controls_exact_name(a, "Archangel Elspeth"))))
                    {
                        for &p in state.execution().window().original_participants() {
                            if controls_exact_name(p, "Archangel Elspeth")
                                && (died || event_actor == Some(p))
                            {
                                self.credit_once_per_game(
                                    out,
                                    p,
                                    "native:story:elspeth-elesh-norn-fall",
                                );
                            }
                        }
                    }

                    // Jace Ch. 2 & Nissa Ch. 4: Draw tracking.
                    if let ZoneReason::Draw { player } = &zone.reason {
                        let turn_drawn =
                            self.cards_drawn_this_turn.get(player).copied().unwrap_or(0);
                        if turn_drawn >= 10
                            && controls_exact_name(*player, "Alhammarret's Archive")
                            && controls_name_contains(*player, "Jace")
                        {
                            self.credit_once_this_turn(
                                out,
                                *player,
                                "native:story:jace-alhammarrets-archive-10-draw",
                            );
                        }
                        if resolving_str == Some("Nissa, Vital Force")
                            || resolving_emblem.is_some_and(|e| {
                                self.nissa_vital_force_emblem_owners_game.get(&e) == Some(player)
                            })
                        {
                            let d = {
                                let entry = self
                                    .nissa_vital_force_emblem_draws_game
                                    .entry(*player)
                                    .or_insert(0);
                                *entry += 1;
                                *entry
                            };
                            if d >= 8 {
                                self.credit_once_per_game(
                                    out,
                                    *player,
                                    "native:story:nissa-vital-force-emblem-8-draw",
                                );
                            }
                        }
                    }

                    // Jace Ch. 3: Counter a Tezzeret spell while controlling a Jace.
                    if matches!(zone.reason, ZoneReason::Countered)
                        && zone
                            .before
                            .current_names
                            .iter()
                            .any(|n| n.as_str().contains("Tezzeret"))
                        && let Some(actor) = event_actor
                        && controls_name_contains(actor, "Jace")
                    {
                        self.credit_once_per_game(out, actor, "native:story:jace-counter-tezzeret");
                    }

                    // Jace Ch. 9: Mill 30+ cards in a single game with Jace, the Perfected Mind.
                    if matches!(zone.reason, ZoneReason::Mill { .. })
                        && resolving_str == Some("Jace, the Perfected Mind")
                        && let Some(actor) = event_actor
                    {
                        let milled = {
                            let entry = self
                                .jace_perfected_mind_milled_game
                                .entry(actor)
                                .or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if milled >= 30 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:jace-perfected-mind-mill-30",
                            );
                        }
                    }

                    // Jace Ch. 11: Exile Stillness in Motion with its empty-library trigger while controlling a Jace.
                    if exiled_from_bf
                        && zone
                            .before
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Stillness in Motion")
                        && resolving_str == Some("Stillness in Motion")
                        && let Some(seat) = zone.before.object.controller()
                        && controls_name_contains(seat, "Jace")
                    {
                        self.credit_once_per_game(
                            out,
                            seat,
                            "native:story:jace-stillness-in-motion-exile",
                        );
                    }

                    // Jace Ch. 12: Destroy, exile, or sacrifice The Theorist, Jace Beleren with Vraska's Final Mercy or any Vraska card.
                    if left_bf
                        && zone
                            .before
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "The Theorist, Jace Beleren")
                    {
                        if resolving_str.is_some_and(|s| s.contains("Vraska"))
                            && let Some(actor) = event_actor
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:jace-theorist-vraska-end",
                            );
                        }
                        if died {
                            for seat in self.vraska_damaged_theorist_this_turn.clone() {
                                self.credit_once_per_game(
                                    out,
                                    seat,
                                    "native:story:jace-theorist-vraska-end",
                                );
                            }
                        }
                    }

                    // Chandra Ch. 4: Eldrazi dies after Fall of the Titans Surge X>=10.
                    if died
                        && let Some(seat) = self
                            .fall_of_titans_surge_10_damaged_eldrazi_this_turn
                            .remove(&zone.before.object.id())
                    {
                        self.credit_once_per_game(
                            out,
                            seat,
                            "native:story:chandra-fall-of-titans-surge-10-eldrazi",
                        );
                    }

                    // Chandra Ch. 5: Baral, Chief of Compliance killed/destroyed by a Chandra spell or ability.
                    if died
                        && zone
                            .before
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Baral, Chief of Compliance")
                    {
                        for seat in self.chandra_damaged_baral_this_turn.clone() {
                            self.credit_once_per_game(out, seat, "native:story:chandra-kill-baral");
                        }
                        if resolving_str.is_some_and(|s| s.contains("Chandra"))
                            && let Some(actor) = event_actor
                        {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:chandra-kill-baral",
                            );
                        }
                    }

                    // Chandra Ch. 7: Destroy or exile The Immortal Sun while controlling a Chandra planeswalker.
                    if (matches!(zone.reason, ZoneReason::Destroyed) || exiled_from_bf)
                        && zone
                            .before
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "The Immortal Sun")
                        && let Some(actor) = event_actor
                        && controls_name_contains(actor, "Chandra")
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:chandra-destroy-immortal-sun",
                        );
                    }

                    // Nissa Ch. 2: Nissa Revane -7 puts 5+ Elves onto battlefield.
                    if entered_bf
                        && has_subtype(vocab, &zone.after.creature_subtypes, "Elf")
                        && resolving_str == Some("Nissa Revane")
                        && let Some(seat) = zone.after.object.controller()
                        && let Some(entry) = self.nissa_revane_ult_this_turn.get_mut(&seat)
                    {
                        *entry += 1;
                        if *entry >= 5 {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:nissa-revane-ult-5-elves",
                            );
                        }
                    }

                    // Nissa Ch. 5: Put Kefnet the Mindful onto the battlefield with Nissa, Steward of Elements's 0.
                    if entered_bf
                        && resolving_str == Some("Nissa, Steward of Elements")
                        && zone
                            .after
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Kefnet the Mindful")
                        && let Some(seat) = zone.after.object.controller()
                    {
                        self.credit_once_per_game(out, seat, "native:story:nissa-steward-kefnet");
                    }

                    // Nissa Ch. 7: Return Ashaya, Soul of the Wild from graveyard with Nissa of Shadowed Boughs.
                    if entered_bf
                        && matches!(zone.before.object.zone(), ObjectZone::Graveyard(_))
                        && resolving_str == Some("Nissa of Shadowed Boughs")
                        && zone
                            .after
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Ashaya, Soul of the Wild")
                        && let Some(seat) = zone.after.object.controller()
                    {
                        self.credit_once_per_game(
                            out,
                            seat,
                            "native:story:nissa-shadowed-boughs-ashaya",
                        );
                    }

                    // Nissa Ch. 8: Realmbreaker puts 1+ Praetor onto battlefield while controlling Nissa, Ascended Animist.
                    if entered_bf
                        && resolving_str == Some("Realmbreaker, the Invasion Tree")
                        && has_subtype(vocab, &zone.after.creature_subtypes, "Praetor")
                        && let Some(seat) = zone.after.object.controller()
                        && controls_exact_name(seat, "Nissa, Ascended Animist")
                    {
                        self.credit_once_per_game(
                            out,
                            seat,
                            "native:story:nissa-realmbreaker-praetor",
                        );
                    }

                    // Nahiri Ch. 2: Aligned Hedron Network enters while controlling Nahiri, Sorin, and Ugin.
                    if entered_bf
                        && zone
                            .after
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Aligned Hedron Network")
                        && let Some(seat) = zone.after.object.controller()
                        && controls_name_contains(seat, "Nahiri")
                        && controls_name_contains(seat, "Sorin")
                        && controls_name_contains(seat, "Ugin")
                    {
                        self.credit_once_per_game(
                            out,
                            seat,
                            "native:story:nahiri-aligned-hedron-the-three",
                        );
                    }

                    // Nahiri Ch. 4: Exile a Vampire with Declaration in Stone.
                    if exiled_from_bf
                        && resolving_str == Some("Declaration in Stone")
                        && has_subtype(vocab, &zone.before.creature_subtypes, "Vampire")
                        && let Some(actor) = event_actor
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:nahiri-declaration-in-stone-vampire",
                        );
                    }

                    // Nahiri Ch. 5: Put an Emrakul onto the battlefield with Nahiri, the Harbinger's -8.
                    if entered_bf
                        && resolving_str == Some("Nahiri, the Harbinger")
                        && zone
                            .after
                            .current_names
                            .iter()
                            .any(|n| n.as_str().contains("Emrakul"))
                        && let Some(seat) = zone.after.object.controller()
                        && self.nahiri_harbinger_ult_this_turn.contains(&seat)
                    {
                        self.credit_once_per_game(
                            out,
                            seat,
                            "native:story:nahiri-harbinger-emrakul",
                        );
                    }
                }

                RulesOccurrence::DamageDealt {
                    damage,
                    kind,
                    origin,
                    ..
                } => {
                    let amount = rules_int_to_u64(&damage.amount).unwrap_or(0);
                    if amount == 0 {
                        continue;
                    }
                    let seat = damage.source.controller();
                    let origin_entry = match origin {
                        DamageOrigin::Resolution { entry, .. } => Some(*entry),
                        DamageOrigin::PreventionFollowup { creator, .. } => Some(*creator),
                        _ => None,
                    };
                    let origin_source = origin_entry
                        .and_then(|e| self.stack_entry_sources.get(&e))
                        .cloned();
                    let dmg_resolving_str = origin_source
                        .as_ref()
                        .and_then(|s| s.card_name.as_deref())
                        .or(resolving_str);
                    let dmg_actor = origin_source.as_ref().map(|s| s.controller).or(event_actor);
                    let targets_opponent = matches!(
                        damage.target,
                        DamageRecipient::Player(target_seat) if target_seat != seat
                    );

                    // Liliana Ch. 8: Command the Dreadhorde deals damage to its controller!
                    if dmg_resolving_str == Some("Command the Dreadhorde")
                        && matches!(damage.target, DamageRecipient::Player(target_seat) if target_seat == seat)
                    {
                        let dmg = {
                            let entry = self
                                .command_dreadhorde_damage_this_turn
                                .entry(seat)
                                .or_insert(0);
                            *entry = entry.saturating_add(amount);
                            *entry
                        };
                        if dmg >= 15
                            && self
                                .command_dreadhorde_returned_this_turn
                                .get(&seat)
                                .copied()
                                .unwrap_or(0)
                                >= 4
                        {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:liliana-command-dreadhorde-15",
                            );
                        }
                    }

                    // Liliana Ch. 9: Damage actually redirected to a Gideon while Gideon's Sacrifice is active.
                    if let DamageRecipient::Creature(id) | DamageRecipient::Planeswalker(id) =
                        damage.target
                        && let Some(eval) = evaluated
                        && let Some(target_chars) = eval.objects.get(&id)
                        && let Some(target_ctrl) = target_chars.controller
                        && self
                            .gideons_sacrifice_active_this_turn
                            .contains(&target_ctrl)
                        && target_chars
                            .current_names
                            .iter()
                            .any(|n| n.as_str().contains("Gideon"))
                    {
                        self.credit_once_per_game(
                            out,
                            target_ctrl,
                            "native:story:liliana-gideons-sacrifice",
                        );
                    }

                    // Chandra Ch. 2: Sum ALL damage dealt during Chandra's Ignition resolution (source is the creature!).
                    if dmg_resolving_str == Some("Chandra's Ignition")
                        && let Some(actor) = dmg_actor
                    {
                        *chandra_ignition_damage_in_event.entry(actor).or_insert(0) += amount;
                    }

                    // Chandra Ch. 4: Fall of the Titans Surge X>=10 damaging an Eldrazi.
                    if let Some(&caster) =
                        origin_entry.and_then(|e| self.fall_of_titans_surge_10_entries.get(&e))
                        && let DamageRecipient::Creature(victim_id) = damage.target
                        && let Some(eval) = evaluated
                        && let Some(vchars) = eval.objects.get(&victim_id)
                        && has_subtype(vocab, &vchars.current_creature_subtypes, "Eldrazi")
                    {
                        self.fall_of_titans_surge_10_damaged_eldrazi_this_turn
                            .insert(victim_id, caster);
                    }

                    // Chandra Ch. 5: Baral damaged by Chandra spell/ability.
                    if let DamageRecipient::Creature(victim_id) = damage.target
                        && let Some(eval) = evaluated
                        && let Some(vchars) = eval.objects.get(&victim_id)
                        && vchars
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Baral, Chief of Compliance")
                        && dmg_resolving_str.is_some_and(|s| s.contains("Chandra"))
                    {
                        self.chandra_damaged_baral_this_turn.insert(seat);
                    }

                    // Jace Ch. 12: Vraska damaging The Theorist, Jace Beleren.
                    if let DamageRecipient::Planeswalker(victim_id) = damage.target
                        && let Some(eval) = evaluated
                        && let Some(vchars) = eval.objects.get(&victim_id)
                        && vchars
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "The Theorist, Jace Beleren")
                        && let DamageSource::Object { object, .. } = &damage.source
                        && self
                            .resolve_object_snapshot(object.id(), evaluated)
                            .is_some_and(|sc| sc.names.iter().any(|n| n.contains("Vraska")))
                    {
                        self.vraska_damaged_theorist_this_turn.insert(seat);
                    }

                    // Bolas Ch. 4: Nicol Bolas damaging an Ugin planeswalker.
                    if let DamageRecipient::Planeswalker(victim_id) = damage.target
                        && let Some(eval) = evaluated
                        && let Some(vchars) = eval.objects.get(&victim_id)
                        && vchars
                            .current_names
                            .iter()
                            .any(|n| n.as_str().contains("Ugin"))
                        && (dmg_resolving_str.is_some_and(|s| s.contains("Nicol Bolas"))
                            || matches!(&damage.source, DamageSource::Object { object, .. }
                            if self.resolve_object_snapshot(object.id(), evaluated).is_some_and(|sc| {
                                sc.names.iter().any(|n| n.contains("Nicol Bolas"))
                            })))
                    {
                        self.bolas_damaged_ugin_this_turn.insert(seat);
                    }

                    // Bolas Ch. 6: Hour of Devastation damaging a God or Gatewatch planeswalker.
                    if dmg_resolving_str == Some("Hour of Devastation")
                        && let DamageRecipient::Creature(victim_id)
                        | DamageRecipient::Planeswalker(victim_id) = damage.target
                        && let Some(eval) = evaluated
                        && let Some(vchars) = eval.objects.get(&victim_id)
                    {
                        let is_god = has_subtype(vocab, &vchars.current_creature_subtypes, "God");
                        let is_gatewatch = vchars.current_types.contains(&CardType::Planeswalker)
                            && vchars.current_names.iter().any(|n| {
                                let s = n.as_str();
                                s.contains("Gideon")
                                    || s.contains("Jace")
                                    || s.contains("Liliana")
                                    || s.contains("Chandra")
                                    || s.contains("Nissa")
                            });
                        if is_god || is_gatewatch {
                            self.bolas_hour_damaged_targets_this_turn
                                .insert(victim_id, seat);
                        }
                    }

                    // Sorin Ch. 10: Sorin, Grim Nemesis -X damaging a Nahiri planeswalker.
                    if dmg_resolving_str == Some("Sorin, Grim Nemesis")
                        && let DamageRecipient::Planeswalker(victim_id) = damage.target
                        && self
                            .resolve_object_snapshot(victim_id, evaluated)
                            .is_some_and(|s| s.names.iter().any(|n| n.contains("Nahiri")))
                    {
                        self.sorin_grim_damaged_nahiri_this_turn
                            .insert(victim_id, seat);
                    }

                    // Sorin Ch. 12: Sorin the Mirthless -7 dealing 13 damage controlling Edgar, Olivia, or Wedding Announcement.
                    if dmg_resolving_str == Some("Sorin the Mirthless")
                        && amount >= 13
                        && (controls_name_contains(seat, "Edgar")
                            || controls_name_contains(seat, "Olivia")
                            || controls_exact_name(seat, "Wedding Announcement")
                            || controls_exact_name(seat, "Wedding Festivity"))
                    {
                        self.sorin_mirthless_ult_wedding_game.insert(seat);
                    }

                    // Karn Ch. 11: Track damage from a Karn permanent or Karn emblem to any Elesh Norn creature.
                    if let DamageRecipient::Creature(victim_id) = damage.target
                        && self
                            .resolve_object_snapshot(victim_id, evaluated)
                            .is_some_and(|s| s.names.iter().any(|n| n.contains("Elesh Norn")))
                    {
                        let from_karn_object = match &damage.source {
                            DamageSource::Object { object, .. } => self
                                .resolve_object_snapshot(object.id(), evaluated)
                                .is_some_and(|s| s.names.iter().any(|n| n.contains("Karn"))),
                            DamageSource::Emblem { emblem, .. } => self
                                .karn_living_legacy_emblem_owners_game
                                .contains_key(emblem),
                            _ => false,
                        };
                        if from_karn_object || dmg_resolving_str.is_some_and(|s| s.contains("Karn"))
                        {
                            self.karn_damaged_elesh_norn_this_turn
                                .insert(victim_id, seat);
                        }
                    }

                    // Karn Ch. 12: Karn, Legacy Reforged deals 8+ combat damage to an opponent.
                    if *kind == DamageKind::Combat
                        && targets_opponent
                        && amount >= 8
                        && let DamageSource::Object { object, .. } = &damage.source
                        && self
                            .resolve_object_snapshot(object.id(), evaluated)
                            .is_some_and(|s| s.names.iter().any(|n| n == "Karn, Legacy Reforged"))
                    {
                        self.karn_legacy_reforged_hit_8_game.insert(seat);
                    }

                    // Yawgmoth Ch. 4: Creature reanimated by The Cruelty of Gix Ch. III deals combat damage to an opponent.
                    if *kind == DamageKind::Combat
                        && targets_opponent
                        && let DamageSource::Object { object, .. } = &damage.source
                        && self.cruelty_of_gix_reanimated_game.get(&object.id()) == Some(&seat)
                    {
                        self.credit_once_per_game(
                            out,
                            seat,
                            "native:story:yawgmoth-cruelty-of-gix",
                        );
                    }

                    // Yawgmoth Ch. 7: Sleeper Agent deals 4+ upkeep damage to an opponent while giver controls a Phyrexian.
                    if let DamageSource::Object { object, .. } = &damage.source
                        && let DamageRecipient::Player(damaged_seat) = damage.target
                        && self
                            .resolve_object_snapshot(object.id(), evaluated)
                            .is_some_and(|s| s.names.iter().any(|n| n == "Sleeper Agent"))
                    {
                        let giver = self
                            .sleeper_agent_giver_game
                            .get(&object.id())
                            .copied()
                            .or_else(|| (object.owner() != damaged_seat).then_some(object.owner()));
                        if let Some(giver) = giver
                            && giver != damaged_seat
                        {
                            let total = {
                                let entry =
                                    self.sleeper_agent_damage_game.entry(giver).or_insert(0);
                                *entry = entry.saturating_add(amount);
                                *entry
                            };
                            if total >= 4
                                && evaluated.is_some_and(|eval| {
                                    count_controlled_subtype(eval, vocab, giver, "Phyrexian") >= 1
                                })
                            {
                                self.credit_once_per_game(
                                    out,
                                    giver,
                                    "native:story:yawgmoth-sleeper-infiltration",
                                );
                            }
                        }
                    }

                    // Yawgmoth Ch. 9: Deal 5+ combat damage to an opponent with Phyrexian Negator or Phyrexian Dreadnought.
                    if *kind == DamageKind::Combat
                        && targets_opponent
                        && amount >= 5
                        && let DamageSource::Object { object, .. } = &damage.source
                        && self
                            .resolve_object_snapshot(object.id(), evaluated)
                            .is_some_and(|s| {
                                s.names.iter().any(|n| {
                                    matches!(
                                        n.as_str(),
                                        "Phyrexian Negator" | "Phyrexian Dreadnought"
                                    )
                                })
                            })
                    {
                        self.credit_once_per_game(
                            out,
                            seat,
                            "native:story:yawgmoth-negator-dreadnought",
                        );
                    }

                    // Yawgmoth Ch. 16: Tsabo Tavoc deals 7+ combat damage (+ legendary creature kill in one game).
                    if *kind == DamageKind::Combat
                        && let DamageSource::Object { object, .. } = &damage.source
                        && self
                            .resolve_object_snapshot(object.id(), evaluated)
                            .is_some_and(|s| s.names.iter().any(|n| n == "Tsabo Tavoc"))
                    {
                        let total = {
                            let entry =
                                self.tsabo_tavoc_combat_damage_game.entry(seat).or_insert(0);
                            *entry = entry.saturating_add(amount);
                            *entry
                        };
                        if total >= 7 && self.tsabo_tavoc_killed_legend_game.contains(&seat) {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:yawgmoth-tsabo-tavoc-hunt",
                            );
                        }
                    }

                    // Eldrazi Ch. 12: Track creatures damaged by Kozilek's Return after exiling it from graveyard.
                    if dmg_resolving_str == Some("Kozilek's Return")
                        && let DamageRecipient::Creature(victim_id) = damage.target
                        && let Some(actor) = dmg_actor
                        && self.kozileks_return_gy_exiled_this_turn.contains(&actor)
                    {
                        self.kozileks_return_damaged_this_turn
                            .insert(victim_id, actor);
                    }

                    // Phyrexia Ch. 7: Deal 12+ combat damage in one game with other creatures boosted by Elesh Norn, Grand Cenobite.
                    if *kind == DamageKind::Combat
                        && controls_exact_name(seat, "Elesh Norn, Grand Cenobite")
                        && let DamageSource::Object { object, .. } = &damage.source
                        && !self
                            .resolve_object_snapshot(object.id(), evaluated)
                            .is_some_and(|s| {
                                s.names.iter().any(|n| n == "Elesh Norn, Grand Cenobite")
                            })
                    {
                        let total = {
                            let entry = self
                                .elesh_norn_gc_boost_damage_game
                                .entry(seat)
                                .or_insert(0);
                            *entry = entry.saturating_add(amount);
                            *entry
                        };
                        if total >= 12 {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:phyrexia-grand-cenobite",
                            );
                        }
                    }

                    // Phyrexia Ch. 15: Deal 10+ damage in one turn with All Will Be One.
                    if dmg_resolving_str == Some("All Will Be One")
                        && let Some(actor) = dmg_actor
                    {
                        let total = {
                            let entry = self
                                .all_will_be_one_damage_this_turn
                                .entry(actor)
                                .or_insert(0);
                            *entry = entry.saturating_add(amount);
                            *entry
                        };
                        if total >= 10 {
                            self.credit_once_per_game(
                                out,
                                actor,
                                "native:story:phyrexia-all-will-be-one-mondrak",
                            );
                        }
                    }

                    // Liliana Ch. 6 & 7: Zombie -> Razaketh, Blackblade Reforged -> Belzenlok.
                    if *kind == DamageKind::Combat
                        && let DamageSource::Object { object, .. } = &damage.source
                    {
                        // Urza Ch. 7: Xantcha, Sleeper Agent deals combat damage to a player (credit owner!).
                        if matches!(damage.target, DamageRecipient::Player(_))
                            && self
                                .resolve_object_snapshot(object.id(), evaluated)
                                .is_some_and(|s| {
                                    s.names.iter().any(|n| n == "Xantcha, Sleeper Agent")
                                })
                        {
                            let owner = object.owner();
                            if owner != seat {
                                self.xantcha_combat_hit_game.insert(owner);
                                if self
                                    .xantcha_activations_with_urza_game
                                    .get(&owner)
                                    .copied()
                                    .unwrap_or(0)
                                    >= 3
                                {
                                    self.credit_once_per_game(
                                        out,
                                        owner,
                                        "native:story:urza-xantcha-sleeper-agent",
                                    );
                                }
                            }
                        }

                        // Urza Ch. 10: Karn, Silver Golem animated artifact deals 4+ combat damage to an opponent.
                        if targets_opponent
                            && amount >= 4
                            && self
                                .karn_animated_mv5_this_turn
                                .contains(&(seat, object.id()))
                        {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:urza-karn-silver-golem",
                            );
                        }

                        // Urza Ch. 12: Weatherlight crewed by Gerrard/Sisay/Hanna/Karn hits an opponent.
                        if targets_opponent
                            && self
                                .weatherlight_crewed_by_crew_this_turn
                                .contains(&(seat, object.id()))
                        {
                            self.weatherlight_hit_this_turn.insert(seat);
                        }

                        // Urza Ch. 15: Gerrard deals combat damage to an Urza permanent.
                        if let DamageRecipient::Creature(victim_id)
                        | DamageRecipient::Planeswalker(victim_id) = damage.target
                            && self
                                .resolve_object_snapshot(object.id(), evaluated)
                                .is_some_and(|s| s.names.iter().any(|n| n.contains("Gerrard")))
                            && self
                                .resolve_object_snapshot(victim_id, evaluated)
                                .is_some_and(|s| s.names.iter().any(|n| n.contains("Urza")))
                        {
                            self.gerrard_combat_targets_this_turn
                                .insert(victim_id, seat);
                        }
                    }

                    if *kind == DamageKind::Combat
                        && let DamageRecipient::Creature(victim_id) = damage.target
                        && let DamageSource::Object { object, .. } = &damage.source
                        && let Some(eval) = evaluated
                        && let (Some(vchars), Some(schars)) =
                            (eval.objects.get(&victim_id), eval.objects.get(&object.id()))
                    {
                        if vchars
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Razaketh, the Foulblooded")
                            && has_subtype(vocab, &schars.current_creature_subtypes, "Zombie")
                        {
                            self.zombie_damaged_razaketh_this_turn.insert(seat);
                        }
                        if vchars
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Demonlord Belzenlok")
                            && eval.objects.values().any(|eq| {
                                eq.zone == ObjectZone::Battlefield
                                    && eq
                                        .current_names
                                        .iter()
                                        .any(|n| n.as_str() == "Blackblade Reforged")
                                    && matches!(
                                        eq.attached_to,
                                        Some(spellwake_engine::targets::TargetRef::Object(h)) if h == object.id()
                                    )
                            })
                        {
                            self.blackblade_damaged_belzenlok_this_turn.insert(seat);
                        }
                    }

                    // Chandra Ch. 6 & Ch. 8: Emblem damage tracking.
                    if let DamageSource::Emblem { emblem, .. } = damage.source {
                        // Chandra, Torch of Defiance emblem deals 5 to any target (tracked by EmblemId even after Chandra dies).
                        if amount >= 5
                            && (self.chandra_torch_emblem_owners_game.get(&emblem) == Some(&seat)
                                || controls_name_contains(seat, "Chandra"))
                        {
                            let total = {
                                let entry = self
                                    .chandra_torch_emblem_damage_game
                                    .entry(seat)
                                    .or_insert(0);
                                *entry = entry.saturating_add(amount);
                                *entry
                            };
                            if total >= 15 {
                                self.credit_once_per_game(
                                    out,
                                    seat,
                                    "native:story:chandra-torch-emblem-15-damage",
                                );
                            }
                        }
                        // Chandra, Awakened Inferno emblem deals 1+ to its own controller on upkeep!
                        if let DamageRecipient::Player(damaged_seat) = damage.target
                            && damaged_seat == seat
                        {
                            for creator in self.chandra_awakened_emblem_creators.clone() {
                                if creator != damaged_seat {
                                    self.last_damage_from_awakened_emblem.insert(creator);
                                }
                            }
                        }
                        // Karn Ch. 9: Karn, Living Legacy's -7 emblem deals 5+ damage (+ 4+ Powerstones in one game).
                        if let Some(&owner) =
                            self.karn_living_legacy_emblem_owners_game.get(&emblem)
                        {
                            let total = {
                                let entry = self
                                    .karn_living_legacy_emblem_damage_game
                                    .entry(owner)
                                    .or_insert(0);
                                *entry = entry.saturating_add(amount);
                                *entry
                            };
                            if total >= 5
                                && self
                                    .karn_living_legacy_powerstones_game
                                    .get(&owner)
                                    .copied()
                                    .unwrap_or(0)
                                    >= 4
                            {
                                self.credit_once_per_game(
                                    out,
                                    owner,
                                    "native:story:karn-living-legacy-powerstones",
                                );
                            }
                        }
                    }

                    if targets_opponent {
                        self.last_damage_from_awakened_emblem.remove(&seat);
                        self.last_damage_was_archangel_elspeth_luxior.remove(&seat);
                        if let DamageSource::Object { object, .. } = &damage.source {
                            self.last_damage_source_object.insert(seat, object.id());
                            if let Some(eval) = evaluated
                                && let Some(schars) = eval.objects.get(&object.id())
                            {
                                // Elspeth Ch. 1: Combat damage by creatures boosted by Elspeth, Knight-Errant.
                                if *kind == DamageKind::Combat
                                    && (self
                                        .elspeth_knight_errant_boosted_this_turn
                                        .contains(&object.id())
                                        || (self
                                            .elspeth_knight_errant_activated_this_turn
                                            .contains(&seat)
                                            && schars.has_keyword(KeywordAbility::Flying)))
                                {
                                    let total = {
                                        let entry = self
                                            .elspeth_knight_errant_boosted_combat_game
                                            .entry(seat)
                                            .or_insert(0);
                                        *entry = entry.saturating_add(amount);
                                        *entry
                                    };
                                    if total >= 10 {
                                        self.credit_once_per_game(
                                            out,
                                            seat,
                                            "native:story:elspeth-knight-errant-10-combat",
                                        );
                                    }
                                }

                                // Elspeth Ch. 10: Archangel Elspeth equipped with Luxior, Giada's Gift lethal.
                                if schars
                                    .current_names
                                    .iter()
                                    .any(|n| n.as_str() == "Archangel Elspeth")
                                    && eval.objects.values().any(|eq| {
                                        eq.zone == ObjectZone::Battlefield
                                            && eq
                                                .current_names
                                                .iter()
                                                .any(|n| n.as_str() == "Luxior, Giada's Gift")
                                            && matches!(
                                                eq.attached_to,
                                                Some(spellwake_engine::targets::TargetRef::Object(h)) if h == object.id()
                                            )
                                    })
                                {
                                    self.last_damage_was_archangel_elspeth_luxior.insert(seat);
                                }
                            }
                        }
                    }
                }

                RulesOccurrence::AttackersDeclared { membership, .. } => {
                    // Nissa Ch. 6: Attack with Vitu-Ghazi at 12+ power while controlling Nissa, Who Shakes the World.
                    if let Some(eval) = evaluated
                        && controls_exact_name(active_seat, "Nissa, Who Shakes the World")
                    {
                        for atk in membership {
                            if let Some(chars) = eval.objects.get(&atk.combatant().object())
                                && chars
                                    .current_names
                                    .iter()
                                    .any(|n| n.as_str() == "Vitu-Ghazi")
                                && chars
                                    .power_toughness
                                    .as_ref()
                                    .and_then(|pt| rules_int_to_i64(&pt.derived.power))
                                    .is_some_and(|p| p >= 12)
                            {
                                self.credit_once_per_game(
                                    out,
                                    active_seat,
                                    "native:story:nissa-vitu-ghazi-12-attack",
                                );
                            }
                        }
                    }
                    // Eldrazi Ch. 7 & Ch. 14: Attack with cast ROE Titans or Twin Titans (Ulamog + Kozilek).
                    for atk in membership {
                        if let Some(snap) =
                            self.resolve_object_snapshot(atk.combatant().object(), evaluated)
                        {
                            if self
                                .roe_titans_cast_game
                                .get(&active_seat)
                                .is_some_and(|cast_set| {
                                    snap.names.iter().any(|n| cast_set.contains(n.as_str()))
                                })
                            {
                                self.credit_once_per_game(
                                    out,
                                    active_seat,
                                    "native:story:eldrazi-original-titans-attack",
                                );
                            }
                            if snap
                                .names
                                .iter()
                                .any(|n| n.contains("Ulamog") || n.contains("Kozilek"))
                                && controls_name_contains(active_seat, "Ulamog")
                                && controls_name_contains(active_seat, "Kozilek")
                            {
                                self.credit_once_per_game(
                                    out,
                                    active_seat,
                                    "native:story:eldrazi-twin-titans-attack",
                                );
                            }
                        }
                    }
                    // Phyrexia Ch. 5: Attack with 3+ creatures while controlling Urabrask the Hidden.
                    if membership.len() >= 3
                        && controls_exact_name(active_seat, "Urabrask the Hidden")
                    {
                        self.credit_once_per_game(
                            out,
                            active_seat,
                            "native:story:phyrexia-vorinclex-urabrask",
                        );
                    }
                }

                RulesOccurrence::BlockersDeclared { membership, .. } => {
                    // Karn Ch. 1: Block a creature with Karn, Silver Golem (+ animate an artifact with his {1}).
                    for blk in membership {
                        if let Some(snap) =
                            self.resolve_object_snapshot(blk.combatant().object(), evaluated)
                            && snap.names.iter().any(|n| n == "Karn, Silver Golem")
                            && let Some(seat) = snap.controller
                        {
                            self.karn_silver_golem_blocked_game.insert(seat);
                            if self.karn_silver_golem_animated_game.contains(&seat) {
                                self.credit_once_per_game(
                                    out,
                                    seat,
                                    "native:story:karn-silver-golem-pacifist",
                                );
                            }
                        }
                    }
                }

                RulesOccurrence::ControllerChanged(change) => {
                    // Karn Ch. 3: Steal an opponent's nonartifact permanent turned into an artifact with Memnarch.
                    if resolving_str == Some("Memnarch")
                        && let Some(new_ctrl) = change.after.controller()
                        && change.before.controller() != Some(new_ctrl)
                        && self.memnarch_artifactized_by_seat.get(&change.after.id())
                            == Some(&new_ctrl)
                    {
                        self.credit_once_per_game(
                            out,
                            new_ctrl,
                            "native:story:karn-memnarch-steal",
                        );
                    }
                    // Yawgmoth Ch. 7: Track who gave Sleeper Agent to an opponent.
                    if let Some(old_ctrl) = change.before.controller()
                        && let Some(new_ctrl) = change.after.controller()
                        && old_ctrl != new_ctrl
                        && self
                            .resolve_object_snapshot(change.after.id(), evaluated)
                            .is_some_and(|s| s.names.iter().any(|n| n == "Sleeper Agent"))
                    {
                        self.sleeper_agent_giver_game
                            .insert(change.after.id(), old_ctrl);
                    }
                    // Dack Ch. 2 & Ch. 5: Steal opponent artifact(s) with Dack Fayden's -2.
                    if resolving_str == Some("Dack Fayden")
                        && let Some(new_ctrl) = change.after.controller()
                        && change.before.controller() != Some(new_ctrl)
                        && self
                            .resolve_object_snapshot(change.after.id(), evaluated)
                            .is_some_and(|s| s.types.contains(&CardType::Artifact))
                    {
                        self.credit_once_per_game(out, new_ctrl, "native:story:dack-paliano-heist");
                        let stolen = {
                            let entry =
                                self.dack_artifacts_stolen_game.entry(new_ctrl).or_insert(0);
                            *entry += 1;
                            *entry
                        };
                        if stolen >= 2 {
                            self.credit_once_per_game(
                                out,
                                new_ctrl,
                                "native:story:dack-double-artifact-heist",
                            );
                        }
                    }
                    // Dack Ch. 10: Steal 2+ opponent permanents with Dack Fayden's -6 emblem trigger (+ win).
                    if let Some(emblem) = resolving_emblem
                        && let Some(&owner) = self.dack_emblem_owners_game.get(&emblem)
                        && change.before.controller() != Some(owner)
                        && change.after.controller() == Some(owner)
                    {
                        *self.dack_emblem_steals_game.entry(owner).or_insert(0) += 1;
                    }
                }

                RulesOccurrence::AttachmentChanged { source, after, .. } => {
                    // Karn Ch. 4: Track Glistening Oil / Corrupted Conscience attachments.
                    if let Some(snap) = self.resolve_object_snapshot(*source, evaluated) {
                        if snap
                            .names
                            .iter()
                            .any(|n| n == "Glistening Oil" || n == "Corrupted Conscience")
                        {
                            match after {
                                Some(TargetRef::Object(target_id)) => {
                                    self.karn_oil_or_conscience_attachments
                                        .insert(*source, *target_id);
                                }
                                _ => {
                                    self.karn_oil_or_conscience_attachments.remove(source);
                                }
                            }
                        }
                        // Eldrazi Ch. 19: Enchant Emrakul, the Promised End with Imprisoned in the Moon while controlling any Tamiyo.
                        if snap.names.iter().any(|n| n == "Imprisoned in the Moon")
                            && let Some(TargetRef::Object(target_id)) = after
                            && let Some(seat) = snap.controller
                            && controls_name_contains(seat, "Tamiyo")
                            && self
                                .resolve_object_snapshot(*target_id, evaluated)
                                .is_some_and(|t| {
                                    t.names.iter().any(|n| n == "Emrakul, the Promised End")
                                })
                        {
                            self.credit_once_per_game(
                                out,
                                seat,
                                "native:story:eldrazi-imprisoned-in-the-moon",
                            );
                        }
                    }
                }

                RulesOccurrence::PlayerPoisoned {
                    player,
                    contributions,
                    ..
                } => {
                    // Karn Ch. 4 (Bug #4): Check both AttachmentChanged cache AND live evaluated Aura attachments for Glistening Oil / Corrupted Conscience.
                    for c in contributions {
                        if c.controller == *player {
                            continue;
                        }
                        if let DamageSourceId::Object(src_id) = c.source {
                            let has_oil_or_conscience = self
                                .karn_oil_or_conscience_attachments
                                .values()
                                .any(|&attached_to| attached_to == src_id)
                                || evaluated.is_some_and(|eval| {
                                    eval.objects.values().any(|aura| {
                                        aura.zone == ObjectZone::Battlefield
                                            && aura.attached_to == Some(TargetRef::Object(src_id))
                                            && aura.current_names.iter().any(|n| {
                                                matches!(
                                                    n.as_str(),
                                                    "Glistening Oil" | "Corrupted Conscience"
                                                )
                                            })
                                    })
                                });
                            if has_oil_or_conscience {
                                let added = rules_int_to_u64(&c.amount).unwrap_or(0);
                                if added > 0 {
                                    let total = {
                                        let entry = self
                                            .karn_oil_poison_game
                                            .entry(c.controller)
                                            .or_insert(0);
                                        *entry = entry.saturating_add(added);
                                        *entry
                                    };
                                    if total >= 6 {
                                        self.credit_once_per_game(
                                            out,
                                            c.controller,
                                            "native:story:karn-glistening-oil-poison",
                                        );
                                    }
                                }
                            }
                        }
                        // Phyrexia Ch. 4: Deal 4+ poison with Blightsteel Colossus or Skithiryx, the Blight Dragon.
                        if let DamageSourceId::Object(src_id) = c.source
                            && self
                                .resolve_object_snapshot(src_id, evaluated)
                                .is_some_and(|s| {
                                    s.names.iter().any(|n| {
                                        matches!(
                                            n.as_str(),
                                            "Blightsteel Colossus" | "Skithiryx, the Blight Dragon"
                                        )
                                    })
                                })
                        {
                            let added = rules_int_to_u64(&c.amount).unwrap_or(0);
                            if added > 0 {
                                let total = {
                                    let entry = self
                                        .blightsteel_skithiryx_poison_game
                                        .entry(c.controller)
                                        .or_insert(0);
                                    *entry = entry.saturating_add(added);
                                    *entry
                                };
                                if total >= 4 {
                                    self.credit_once_per_game(
                                        out,
                                        c.controller,
                                        "native:story:phyrexia-core-horrors",
                                    );
                                }
                            }
                        }
                        // Phyrexia Ch. 13: Give opponents 4+ poison counters with Ajani, Sleeper Agent's -6 emblem.
                        let is_ajani_emblem = match c.source {
                            DamageSourceId::Emblem(emblem) => {
                                self.ajani_sleeper_emblem_owners_game.get(&emblem).copied()
                            }
                            _ => resolving_emblem.and_then(|e| {
                                self.ajani_sleeper_emblem_owners_game.get(&e).copied()
                            }),
                        };
                        if let Some(owner) = is_ajani_emblem
                            && owner != *player
                        {
                            let added = rules_int_to_u64(&c.amount).unwrap_or(0);
                            if added > 0 {
                                let total = {
                                    let entry = self
                                        .ajani_sleeper_emblem_poison_game
                                        .entry(owner)
                                        .or_insert(0);
                                    *entry = entry.saturating_add(added);
                                    *entry
                                };
                                if total >= 4 {
                                    self.credit_once_per_game(
                                        out,
                                        owner,
                                        "native:story:phyrexia-ajani-sleeper-agent",
                                    );
                                }
                            }
                        }
                        // Phyrexia Ch. 17: Give 9+ poison via Vraska, Betrayal's Sting's -9.
                        if resolving_str == Some("Vraska, Betrayal's Sting") {
                            let added = rules_int_to_u64(&c.amount).unwrap_or(0);
                            if added > 0 {
                                let total = {
                                    let entry = self
                                        .vraska_betrayal_poison_game
                                        .entry(c.controller)
                                        .or_insert(0);
                                    *entry = entry.saturating_add(added);
                                    *entry
                                };
                                if total >= 9 {
                                    self.credit_once_per_game(
                                        out,
                                        c.controller,
                                        "native:story:phyrexia-grand-unifier-vraska",
                                    );
                                }
                            }
                        }
                    }
                }

                RulesOccurrence::ExtraTurnCreated { player, .. } => {
                    // Karn Ch. 7: Take an extra turn with Karn's Temporal Sundering while controlling a Karn alongside Teferi or Jhoira.
                    if resolving_str == Some("Karn's Temporal Sundering")
                        && controls_name_contains(*player, "Karn")
                        && (controls_name_contains(*player, "Teferi")
                            || controls_name_contains(*player, "Jhoira"))
                    {
                        self.credit_once_per_game(
                            out,
                            *player,
                            "native:story:karn-temporal-sundering",
                        );
                    }
                    // Eldrazi Ch. 18: Emrakul, the Promised End's cast trigger resolves (controlling opponent's turn + granting extra turn).
                    if resolving_str == Some("Emrakul, the Promised End")
                        && let Some(actor) = event_actor
                        && self.emrakul_promised_end_cast_game.contains(&actor)
                    {
                        self.credit_once_per_game(
                            out,
                            actor,
                            "native:story:eldrazi-emrakul-promised-end",
                        );
                    }
                    // Eldrazi Ch. 20: Track Rise of the Eldrazi resolving so winning on its extra turn (current_turn + 1) credits.
                    if resolving_str == Some("Rise of the Eldrazi") {
                        self.rise_of_the_eldrazi_resolved_turn
                            .insert(*player, self.current_turn);
                    }
                }

                RulesOccurrence::Proliferated { player, selected } => {
                    // Phyrexia Ch. 1: Track proliferate events for Ichor Rats (+ 2+ proliferates in same game).
                    let pro_count = {
                        let entry = self.proliferate_events_game.entry(*player).or_insert(0);
                        *entry += 1;
                        *entry
                    };
                    if pro_count >= 2 && self.ichor_rats_cast_game.contains(player) {
                        self.credit_once_per_game(
                            out,
                            *player,
                            "native:story:phyrexia-ichor-rats-spread",
                        );
                    }
                    // Karn Ch. 8: Proliferate 5+ counters in one activation of Karn's Bastion while controlling a Karn planeswalker.
                    let total_counters: usize = selected.values().map(BTreeSet::len).sum();
                    if resolving_str == Some("Karn's Bastion")
                        && total_counters >= 5
                        && evaluated.is_some_and(|eval| {
                            eval.objects.values().any(|c| {
                                c.zone == ObjectZone::Battlefield
                                    && c.controller == Some(*player)
                                    && c.current_types.contains(&CardType::Planeswalker)
                                    && c.current_names.iter().any(|n| n.as_str().contains("Karn"))
                            })
                        })
                    {
                        self.credit_once_per_game(
                            out,
                            *player,
                            "native:story:karn-bastion-proliferate",
                        );
                    }
                    // Phyrexia Ch. 8: Proliferate 6+ counters total in one game with Atraxa, Praetors' Voice.
                    if resolving_str == Some("Atraxa, Praetors' Voice") && total_counters > 0 {
                        let total = {
                            let entry =
                                self.atraxa_pv_proliferated_game.entry(*player).or_insert(0);
                            *entry = entry.saturating_add(total_counters as u64);
                            *entry
                        };
                        if total >= 6 {
                            self.credit_once_per_game(
                                out,
                                *player,
                                "native:story:phyrexia-atraxa-praetors-voice",
                            );
                        }
                    }
                }

                RulesOccurrence::FinalSagaChapterCompleted {
                    saga, controller, ..
                } => {
                    // Phyrexia Ch. 19: Complete Chapter III of any March of the Machine Praetor Saga.
                    if self
                        .resolve_object_snapshot(*saga, evaluated)
                        .is_some_and(|s| {
                            s.names.iter().any(|n| {
                                matches!(
                                    n.as_str(),
                                    "The Argent Etchings"
                                        | "The Great Synthesis"
                                        | "The True Scriptures"
                                        | "The Great Work"
                                        | "The Grand Evolution"
                                )
                            })
                        })
                    {
                        self.credit_once_per_game(
                            out,
                            *controller,
                            "native:story:phyrexia-praetor-saga-ch3",
                        );
                    }
                }

                _ => {}
            }
        }

        for (seat, dmg) in chandra_ignition_damage_in_event {
            if dmg >= 15 {
                self.credit_once_per_game(out, seat, "native:story:chandra-ignition-15-damage");
            }
        }
        for (seat, count) in elspeth_suns_champion_destroyed_in_event {
            if count >= 4 {
                self.credit_once_per_game(out, seat, "native:story:elspeth-suns-champion-wipe-4");
            }
        }
        for (seat, count) in bolas_legends_discards_in_event {
            if count >= 3 {
                self.credit_once_per_game(out, seat, "native:story:bolas-legends-discard-3");
            }
        }
    }

    fn record_counters_placed(
        &mut self,
        out: &mut BTreeMap<(SeatId, String), u64>,
        seat: SeatId,
        delta: u64,
    ) {
        Self::credit(out, seat, "native:counters-placed", delta);
        let turn_total = {
            let entry = self.counters_placed_this_turn.entry(seat).or_insert(0);
            *entry = entry.saturating_add(delta);
            *entry
        };
        if turn_total >= 15 {
            self.credit_once_this_turn(out, seat, "native:counters-15-single-turn");
        }
        if turn_total >= 25 {
            self.credit_once_this_turn(out, seat, "native:counters-25-single-turn");
        }
    }

    fn evaluate_board_thresholds(
        &mut self,
        state: &GameState,
        eval: &EvaluatedCharacteristics,
        out: &mut BTreeMap<(SeatId, String), u64>,
    ) {
        let owners_by_object: BTreeMap<ObjectId, SeatId> = state
            .execution()
            .window()
            .cards()
            .iter()
            .map(|o| (o.id(), o.owner()))
            .collect();
        let mut artifact_counts: BTreeMap<SeatId, u64> = BTreeMap::new();
        let mut walker_counts: BTreeMap<SeatId, u64> = BTreeMap::new();
        let mut enchantment_counts: BTreeMap<SeatId, u64> = BTreeMap::new();
        let mut token_counts: BTreeMap<SeatId, u64> = BTreeMap::new();
        let mut stolen_counts: BTreeMap<SeatId, u64> = BTreeMap::new();
        let mut graveyard_counts: BTreeMap<SeatId, u64> = BTreeMap::new();
        let mut distinct_land_names: BTreeMap<SeatId, BTreeSet<String>> = BTreeMap::new();
        let mut basic_land_types: BTreeMap<SeatId, BTreeSet<LandType>> = BTreeMap::new();
        let mut tron_pieces: BTreeMap<SeatId, BTreeSet<&'static str>> = BTreeMap::new();
        let mut tribe_counts: BTreeMap<(SeatId, CreatureTypeId), u64> = BTreeMap::new();
        let mut total_board_counters: BTreeMap<SeatId, u64> = BTreeMap::new();
        let mut max_perm_counters: BTreeMap<SeatId, u64> = BTreeMap::new();
        let mut equipment_per_host: BTreeMap<(SeatId, ObjectId), u64> = BTreeMap::new();
        let mut goblin_counts: BTreeMap<SeatId, u64> = BTreeMap::new();
        let mut merfolk_power_5_counts: BTreeMap<SeatId, u64> = BTreeMap::new();
        let mut cleric_counts: BTreeMap<SeatId, u64> = BTreeMap::new();
        let mut elf_max_power: BTreeMap<SeatId, i64> = BTreeMap::new();
        let mut dragon_max_power: BTreeMap<SeatId, i64> = BTreeMap::new();
        let mut newly_islanded_land_owners: Vec<SeatId> = Vec::new();
        let vocab = state.execution().creature_vocabulary();
        let participants = state.execution().window().original_participants();

        for chars in eval.objects.values() {
            if let ObjectZone::Graveyard(owner) = chars.zone {
                *graveyard_counts.entry(owner).or_insert(0) += 1;
                continue;
            }
            if chars.zone != ObjectZone::Battlefield {
                continue;
            }
            let Some(ctrl) = chars.controller else {
                continue;
            };
            if owners_by_object
                .get(&chars.object)
                .is_some_and(|&owner| owner != ctrl)
            {
                *stolen_counts.entry(ctrl).or_insert(0) += 1;
            }
            if chars.is_token {
                *token_counts.entry(ctrl).or_insert(0) += 1;
            }
            if chars.current_types.contains(&CardType::Artifact) {
                *artifact_counts.entry(ctrl).or_insert(0) += 1;
                if chars
                    .current_artifact_subtypes
                    .contains(&ArtifactSubtype::Equipment)
                    && let Some(spellwake_engine::targets::TargetRef::Object(host)) =
                        chars.attached_to
                {
                    *equipment_per_host.entry((ctrl, host)).or_insert(0) += 1;
                }
            }
            if chars.current_types.contains(&CardType::Planeswalker) {
                *walker_counts.entry(ctrl).or_insert(0) += 1;
            }
            if chars.current_types.contains(&CardType::Enchantment) {
                *enchantment_counts.entry(ctrl).or_insert(0) += 1;
            }
            if chars.current_types.contains(&CardType::Land) {
                if let Some(first_name) = chars.current_names.iter().next() {
                    let s = first_name.as_str();
                    distinct_land_names
                        .entry(ctrl)
                        .or_default()
                        .insert(s.to_owned());
                    if matches!(s, "Urza's Mine" | "Urza's Power Plant" | "Urza's Tower") {
                        let key = match s {
                            "Urza's Mine" => "mine",
                            "Urza's Power Plant" => "plant",
                            _ => "tower",
                        };
                        tron_pieces.entry(ctrl).or_default().insert(key);
                    }
                }
                for &lt in &chars.current_land_subtypes {
                    if matches!(
                        lt,
                        LandType::Plains
                            | LandType::Island
                            | LandType::Swamp
                            | LandType::Mountain
                            | LandType::Forest
                    ) {
                        basic_land_types.entry(ctrl).or_default().insert(lt);
                    }
                }
                let is_island = chars.current_land_subtypes.contains(&LandType::Island);
                let already_seen = !self.seen_battlefield_lands.insert(chars.object);
                if is_island {
                    let was_island = !self.known_island_lands.insert(chars.object);
                    if already_seen && !was_island {
                        newly_islanded_land_owners.push(ctrl);
                    }
                }
            }
            if chars.current_types.contains(&CardType::Creature) {
                let power = chars
                    .power_toughness
                    .as_ref()
                    .and_then(|pt| rules_int_to_i64(&pt.derived.power))
                    .unwrap_or(0);
                for &sub in &chars.current_creature_subtypes {
                    *tribe_counts.entry((ctrl, sub)).or_insert(0) += 1;
                }
                if has_subtype(vocab, &chars.current_creature_subtypes, "Goblin") {
                    *goblin_counts.entry(ctrl).or_insert(0) += 1;
                }
                if has_subtype(vocab, &chars.current_creature_subtypes, "Merfolk") && power >= 5 {
                    *merfolk_power_5_counts.entry(ctrl).or_insert(0) += 1;
                }
                if has_subtype(vocab, &chars.current_creature_subtypes, "Cleric") {
                    *cleric_counts.entry(ctrl).or_insert(0) += 1;
                }
                if has_subtype(vocab, &chars.current_creature_subtypes, "Elf") {
                    let entry = elf_max_power.entry(ctrl).or_insert(0);
                    if power > *entry {
                        *entry = power;
                    }
                }
                if has_subtype(vocab, &chars.current_creature_subtypes, "Dragon") {
                    let entry = dragon_max_power.entry(ctrl).or_insert(0);
                    if power > *entry {
                        *entry = power;
                    }
                }
            }

            let perm_counters = permanent_counter_total(chars).max(
                self.tracked_permanent_counters
                    .get(&chars.object)
                    .copied()
                    .unwrap_or(0),
            );
            if perm_counters > 0 {
                *total_board_counters.entry(ctrl).or_insert(0) += perm_counters;
                let max_entry = max_perm_counters.entry(ctrl).or_insert(0);
                if perm_counters > *max_entry {
                    *max_entry = perm_counters;
                }
            }
        }

        for (seat, count) in artifact_counts {
            if count >= 25 {
                self.credit_once_per_game(out, seat, "native:control-25-artifacts");
            }
        }
        for (seat, count) in walker_counts {
            if count >= 3 {
                self.credit_once_per_game(out, seat, "native:control-3-planeswalkers");
            }
        }
        for (seat, count) in enchantment_counts {
            if count >= 20 {
                self.credit_once_per_game(out, seat, "native:control-20-enchantments");
            }
        }
        for (seat, count) in token_counts {
            if count >= 30 {
                self.credit_once_per_game(out, seat, "native:control-30-tokens");
            }
        }
        for (seat, count) in stolen_counts {
            if count >= 10 {
                self.credit_once_per_game(out, seat, "native:control-10-stolen-permanents");
            }
        }
        for (seat, count) in graveyard_counts {
            if count >= 25 {
                self.credit_once_per_game(out, seat, "native:graveyard-25-cards");
            }
        }
        for (seat, names) in distinct_land_names {
            if names.len() >= 15 {
                self.credit_once_per_game(out, seat, "native:control-15-distinct-lands");
            }
        }
        for (seat, types) in basic_land_types {
            if types.len() >= 5 {
                self.credit_once_per_game(out, seat, "native:domain-5");
            }
        }
        for (seat, pieces) in tron_pieces {
            if pieces.len() >= 3 {
                self.credit_once_per_game(out, seat, "native:tron-or-10-colorless-mana");
            }
        }
        for ((seat, _), count) in tribe_counts {
            if count >= 5 {
                self.credit_once_per_game(out, seat, "native:control-5-same-tribe");
            }
            if count >= 12 {
                self.credit_once_per_game(out, seat, "native:control-12-same-tribe");
            }
        }
        for (seat, total) in total_board_counters {
            if total >= 100 {
                self.credit_once_per_game(out, seat, "native:board-100-counters");
            }
        }
        for (seat, max_c) in max_perm_counters {
            if max_c >= 50 {
                self.credit_once_per_game(out, seat, "native:permanent-50-counters");
            }
        }
        for ((seat, _), eq_count) in equipment_per_host {
            if eq_count >= 5 {
                self.credit_once_per_game(out, seat, "native:creature-5-equipment");
            }
        }
        // Wave 3 (Iconic Tribes) board thresholds.
        for (seat, count) in goblin_counts {
            if count >= 25 {
                self.credit_once_per_game(out, seat, "native:control-25-goblins");
            }
        }
        for (seat, count) in merfolk_power_5_counts {
            if count >= 5 {
                self.credit_once_per_game(out, seat, "native:control-5-merfolk-power-5");
            }
        }
        for land_owner in newly_islanded_land_owners {
            for &other in participants {
                if other != land_owner {
                    Self::credit(out, other, "native:turn-opponent-land-island", 1);
                }
            }
        }
        for (seat, count) in cleric_counts {
            if count >= 6
                && state
                    .execution()
                    .life_total(seat)
                    .and_then(rules_int_to_i64)
                    .is_some_and(|life| life >= 60)
            {
                self.credit_once_per_game(out, seat, "native:control-6-clerics-at-60-life");
            }
        }
        for (seat, max_p) in elf_max_power {
            if max_p >= 20 {
                self.credit_once_per_game(out, seat, "native:control-elf-power-20");
            }
        }
        for (seat, max_p) in dragon_max_power {
            if max_p >= 20 {
                self.credit_once_per_game(out, seat, "native:control-dragon-power-20");
            }
        }

        // Wave 4 (Character Story Milestones) board-state checks.
        for &seat in participants {
            let controls_name = |needle: &str| {
                eval.objects.values().any(|c| {
                    c.zone == ObjectZone::Battlefield
                        && c.controller == Some(seat)
                        && c.current_names
                            .iter()
                            .any(|n| n.as_str().eq_ignore_ascii_case(needle))
                })
            };
            let controls_prefix = |prefix: &str| {
                eval.objects.values().any(|c| {
                    c.zone == ObjectZone::Battlefield
                        && c.controller == Some(seat)
                        && c.current_names.iter().any(|n| n.as_str().contains(prefix))
                })
            };
            let controls_pw_prefix = |prefix: &str| {
                eval.objects.values().any(|c| {
                    c.zone == ObjectZone::Battlefield
                        && c.controller == Some(seat)
                        && c.current_types.contains(&CardType::Planeswalker)
                        && c.current_names.iter().any(|n| n.as_str().contains(prefix))
                })
            };

            // Elspeth Ch. 2: Control Elspeth Tirel alongside a Karn, Koth, or Venser planeswalker.
            if controls_name("Elspeth Tirel")
                && (controls_pw_prefix("Karn")
                    || controls_pw_prefix("Koth")
                    || controls_pw_prefix("Venser"))
            {
                self.credit_once_per_game(out, seat, "native:story:elspeth-mirrodin-allies");
            }

            // Jace Ch. 7: Control Jace, Cunning Castaway alongside a Vraska planeswalker and The Immortal Sun.
            if controls_name("Jace, Cunning Castaway")
                && controls_pw_prefix("Vraska")
                && controls_name("The Immortal Sun")
            {
                self.credit_once_per_game(
                    out,
                    seat,
                    "native:story:jace-ixalan-castaway-vraska-sun",
                );
            }

            // Elspeth Ch. 7: Control Giada, Font of Hope and Luxior, Giada's Gift attached to any Elspeth (matched by name, since Luxior strips Planeswalker subtype).
            if controls_name("Giada, Font of Hope")
                && eval.objects.values().any(|eq| {
                    eq.zone == ObjectZone::Battlefield
                        && eq.controller == Some(seat)
                        && eq
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "Luxior, Giada's Gift")
                        && matches!(
                            eq.attached_to,
                            Some(spellwake_engine::targets::TargetRef::Object(host))
                                if eval.objects.get(&host).is_some_and(|h| {
                                    h.current_names.iter().any(|n| n.as_str().contains("Elspeth"))
                                })
                        )
                })
            {
                self.credit_once_per_game(out, seat, "native:story:elspeth-giada-luxior");
            }

            // Nahiri Ch. 6: Enchant a Sorin planeswalker with Nahiri's Binding.
            if eval.objects.values().any(|aura| {
                aura.zone == ObjectZone::Battlefield
                    && aura.controller == Some(seat)
                    && aura
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Nahiri's Binding")
                    && matches!(
                        aura.attached_to,
                        Some(spellwake_engine::targets::TargetRef::Object(host))
                            if eval.objects.get(&host).is_some_and(|h| {
                                h.current_types.contains(&CardType::Planeswalker)
                                    && h.current_names.iter().any(|n| n.as_str().contains("Sorin"))
                            })
                    )
            }) {
                self.credit_once_per_game(out, seat, "native:story:nahiri-binding-sorin");
            }

            // Chandra Ch. 10: Attach The Aetherspark to a legendary Nissa creature while controlling Chandra, Spark Hunter.
            if controls_name("Chandra, Spark Hunter")
                && eval.objects.values().any(|spark| {
                    spark.zone == ObjectZone::Battlefield
                        && spark.controller == Some(seat)
                        && spark
                            .current_names
                            .iter()
                            .any(|n| n.as_str() == "The Aetherspark")
                        && matches!(
                            spark.attached_to,
                            Some(spellwake_engine::targets::TargetRef::Object(host))
                                if eval.objects.get(&host).is_some_and(|h| {
                                    h.current_types.contains(&CardType::Creature)
                                        && h.current_supertypes.contains(&Supertype::Legendary)
                                        && h.current_names.iter().any(|n| n.as_str().starts_with("Nissa, "))
                                })
                        )
                })
            {
                self.chandra_aetherspark_nissa_attached_game.insert(seat);
            }

            // Nahiri Ch. 1: Equip a Kor with Stoneforged Blade.
            if eval.objects.values().any(|eq| {
                eq.zone == ObjectZone::Battlefield
                    && eq.controller == Some(seat)
                    && eq
                        .current_names
                        .iter()
                        .any(|n| n.as_str() == "Stoneforged Blade")
                    && matches!(
                        eq.attached_to,
                        Some(spellwake_engine::targets::TargetRef::Object(host))
                            if eval.objects.get(&host).is_some_and(|h| {
                                has_subtype(vocab, &h.current_creature_subtypes, "Kor")
                            })
                    )
            }) {
                self.credit_once_per_game(
                    out,
                    seat,
                    "native:story:nahiri-equip-kor-stoneforged-blade",
                );
            }

            let _ = controls_prefix;
        }
    }

    /// Emit all win-cause and terminal skill facts for a concluded game under the Two-Tier Win Policy.
    ///
    /// - **Tier 1 (Strict Win-Cause):** `ZeroLife`, `Poison`, `DeckOut`, `CommanderDamage`, and
    ///   `AltWinEffect` facts never fire on `WinCause::Concession`.
    /// - **Tier 2 (Forgiving Win):** Hard setup, engine, and board-state wins fire even on
    ///   concession once the feat is already proven (with light turn/cast guards where appropriate).
    pub fn emit_win_cause_facts(
        &self,
        out: &mut BTreeMap<(SeatId, String), u64>,
        winner: SeatId,
        cause: &WinCause,
        ctx: &WinnerTerminalContext,
    ) {
        let is_non_concession = cause.is_non_concession();

        // -------------------------------------------------------------------
        // Tier 2: Forgiving Win facts (concessions count once feat is proven)
        // -------------------------------------------------------------------
        if is_non_concession || ctx.turn_number >= 3 {
            Self::credit(out, winner, "native:win-nonconcede", 1);
        }
        if ctx.winner_hand_count >= 7 && (is_non_concession || ctx.turn_number >= 4) {
            Self::credit(out, winner, "native:win-nonconcede-full-grip", 1);
        }
        let own_casts = self.casts_on_own_turn.get(&winner).copied().unwrap_or(0);
        let opp_casts = self
            .casts_on_opponent_turn
            .get(&winner)
            .copied()
            .unwrap_or(0);
        let min_opp_casts_for_draw_go = if is_non_concession { 1 } else { 3 };
        if own_casts == 0 && opp_casts >= min_opp_casts_for_draw_go {
            Self::credit(out, winner, "native:win-nonconcede-draw-go", 1);
        }
        if ctx.winner_planeswalker_count >= 5 {
            Self::credit(out, winner, "native:win-nonconcede-5-planeswalkers", 1);
        }
        if ctx.winner_life <= 5 {
            Self::credit(out, winner, "native:win-nonconcede-at-5-or-less", 1);
        }
        if self.cast_mv_6_plus_this_game.contains(&winner) {
            Self::credit(out, winner, "native:win-nonconcede-cast-mv-6-plus", 1);
        }
        if self
            .colors_cast_this_game
            .get(&winner)
            .is_some_and(|c| c.len() >= 3)
        {
            Self::credit(out, winner, "native:win-nonconcede-3-colors", 1);
        }
        let turn_spells = self
            .spells_cast_this_turn
            .get(&winner)
            .copied()
            .unwrap_or(0);
        if turn_spells >= 15 {
            Self::credit(out, winner, "native:win-nonconcede-storm-15-same-turn", 1);
        }
        if ctx.turn_number <= 2 && turn_spells >= 10 {
            Self::credit(out, winner, "native:win-nonconcede-storm-10-turn-2", 1);
        }
        if self
            .lands_entered_this_turn
            .get(&winner)
            .copied()
            .unwrap_or(0)
            >= 8
        {
            Self::credit(out, winner, "native:win-nonconcede-lands-8-same-turn", 1);
        }
        let total_cast = self
            .total_spells_cast_this_game
            .get(&winner)
            .copied()
            .unwrap_or(0);
        let non_ench_cast = self
            .non_enchantment_spells_cast
            .get(&winner)
            .copied()
            .unwrap_or(0);
        if total_cast >= 8 && non_ench_cast == 0 {
            Self::credit(out, winner, "native:win-nonconcede-enchantments-only", 1);
        }
        let flips_won = self
            .coin_flips_won_this_game
            .get(&winner)
            .copied()
            .unwrap_or(0);
        let max_rolls = self
            .die_max_rolls_this_game
            .get(&winner)
            .copied()
            .unwrap_or(0);
        if flips_won >= 8 || max_rolls >= 3 {
            Self::credit(out, winner, "native:win-nonconcede-high-roller", 1);
        }
        if ctx.winner_max_permanent_counters >= 1000 {
            Self::credit(out, winner, "native:win-permanent-1000-counters", 1);
        }
        if self
            .etb_triggers_this_turn
            .get(&winner)
            .copied()
            .unwrap_or(0)
            >= 30
        {
            Self::credit(out, winner, "native:win-etb-30-same-turn", 1);
        }
        if ctx.winner_life >= 300 {
            Self::credit(out, winner, "native:win-at-300-plus-life", 1);
        }
        if self.hit_2_wubrg_single_turn.contains(&winner) {
            Self::credit(out, winner, "native:win-after-2-wubrg-single-turn", 1);
        }
        let stolen_casts = self
            .stolen_spells_cast_this_game
            .get(&winner)
            .copied()
            .unwrap_or(0);
        let owned_casts = self
            .own_spells_cast_this_game
            .get(&winner)
            .copied()
            .unwrap_or(0);
        if stolen_casts >= 5 && stolen_casts > owned_casts {
            Self::credit(out, winner, "native:win-more-stolen-than-own-casts", 1);
        }
        if ctx.turn_number >= 8 && ctx.min_opponent_land_count == 0 {
            Self::credit(out, winner, "native:win-turn-8-opponent-zero-lands", 1);
        }
        if ctx.turn_number >= 6 && ctx.min_opponent_total_casts <= 3 {
            Self::credit(out, winner, "native:win-turn-6-opponent-max-3-casts", 1);
        }
        if ctx.turn_number >= 6
            && ctx.min_opponent_permanent_count == 0
            && ctx.min_opponent_hand_count == 0
        {
            Self::credit(out, winner, "native:win-turn-6-opponent-nothing", 1);
        }

        // Wave 3 (Iconic Tribes) Tier 2 Forgiving Wins.
        let merfolk_casts = self
            .merfolk_creatures_cast_this_game
            .get(&winner)
            .copied()
            .unwrap_or(0);
        let non_merfolk_casts = self
            .non_merfolk_creatures_cast_this_game
            .get(&winner)
            .copied()
            .unwrap_or(0);
        let countered = self
            .spells_countered_this_game
            .get(&winner)
            .copied()
            .unwrap_or(0);
        if merfolk_casts >= 1 && non_merfolk_casts == 0 && countered >= 4 {
            Self::credit(out, winner, "native:win-merfolk-only-counter-4", 1);
        }
        if ctx.winner_land_elf_count >= 15 {
            Self::credit(out, winner, "native:win-15-land-elves", 1);
        }
        if ctx.winner_stolen_vampire_count >= 3 {
            Self::credit(out, winner, "native:win-3-stolen-vampires", 1);
        }
        if ctx.winner_controls_form_of_the_dragon {
            Self::credit(out, winner, "native:win-form-of-the-dragon", 1);
        }
        if ctx.winner_elder_dragon_count >= 5 {
            Self::credit(out, winner, "native:win-5-elder-dragons", 1);
        }
        if ctx.winner_is_monarch && ctx.winner_knight_count >= 5 {
            Self::credit(out, winner, "native:win-monarch-5-knights", 1);
        }
        if ctx.winner_controls_circle_of_loyalty && ctx.winner_legendary_knight_count >= 4 {
            Self::credit(
                out,
                winner,
                "native:win-circle-of-loyalty-4-legendary-knights",
                1,
            );
        }

        // Wave 4 (Character Story Milestones) Tier 2 Forgiving Wins.
        if self
            .demonic_pact_triggers_game
            .get(&winner)
            .copied()
            .unwrap_or(0)
            >= 3
        {
            Self::credit(out, winner, "native:story:liliana-demonic-pact-3-win", 1);
        }
        if ctx.winner_controls_oath_of_liliana {
            Self::credit(out, winner, "native:story:liliana-oath-win", 1);
        }
        if ctx.winner_controls_oath_of_jace {
            Self::credit(out, winner, "native:story:jace-oath-win", 1);
        }
        if ctx.winner_controls_oath_of_chandra {
            Self::credit(out, winner, "native:story:chandra-oath-win", 1);
        }
        if ctx.winner_controls_oath_of_nissa {
            Self::credit(out, winner, "native:story:nissa-oath-win", 1);
        }
        if self
            .chandra_aetherspark_nissa_attached_game
            .contains(&winner)
        {
            Self::credit(out, winner, "native:story:chandra-aetherspark-nissa-win", 1);
        }
        if self
            .nissa_resurgent_landfall_4_turn_hit_game
            .contains(&winner)
        {
            Self::credit(
                out,
                winner,
                "native:story:nissa-resurgent-landfall-4-win",
                1,
            );
        }
        if self.nahiri_forged_cast_rw_game.contains(&winner)
            && self
                .nahiri_forged_free_equips_game
                .get(&winner)
                .copied()
                .unwrap_or(0)
                >= 2
        {
            Self::credit(out, winner, "native:story:nahiri-forged-in-fury-win", 1);
        }
        if self.niambi_cast_timebender_game.contains(&winner) {
            Self::credit(out, winner, "native:story:teferi-niambi-timebender-win", 1);
        }
        if self.teferi_akosa_emblem_game.contains(&winner) {
            Self::credit(
                out,
                winner,
                "native:story:teferi-akosa-zhalfir-returns-win",
                1,
            );
        }
        if self
            .legacy_weapon_exiles_game
            .get(&winner)
            .copied()
            .unwrap_or(0)
            >= 2
        {
            Self::credit(out, winner, "native:story:urza-legacy-weapon-win", 1);
        }
        if self.sorin_mirthless_ult_wedding_game.contains(&winner) {
            Self::credit(out, winner, "native:story:sorin-crimson-vow-finale-win", 1);
        }
        if self.karn_legacy_reforged_mana_8_game.contains(&winner)
            && self.karn_legacy_reforged_hit_8_game.contains(&winner)
        {
            Self::credit(out, winner, "native:story:karn-legacy-reforged-win", 1);
        }
        if self.yawgmoth_death_cloud_finale_game.contains(&winner) {
            Self::credit(
                out,
                winner,
                "native:story:yawgmoth-death-cloud-finale-win",
                1,
            );
        }
        if self.seats_with_eldrazi_monument.contains(&winner) {
            Self::credit(out, winner, "native:story:eldrazi-monument-slumber-win", 1);
        }
        if self
            .rise_of_the_eldrazi_resolved_turn
            .get(&winner)
            .is_some_and(|&t| self.current_turn == t + 1)
        {
            Self::credit(out, winner, "native:story:eldrazi-rise-extra-turn-win", 1);
        }
        if self
            .realmbreaker_praetors_put_game
            .get(&winner)
            .copied()
            .unwrap_or(0)
            >= 3
        {
            Self::credit(
                out,
                winner,
                "native:story:phyrexia-realmbreaker-finale-win",
                1,
            );
        }
        if self.dack_spark_harvest_pw_game.contains(&winner) {
            Self::credit(out, winner, "native:story:dack-war-spark-harvest", 1);
        }
        if self
            .dack_emblem_steals_game
            .get(&winner)
            .copied()
            .unwrap_or(0)
            >= 2
        {
            Self::credit(out, winner, "native:story:dack-emblem-grand-heist-win", 1);
        }

        // -------------------------------------------------------------------
        // Tier 1: Strict Exact Win-Cause facts (concessions NEVER count)
        // -------------------------------------------------------------------
        if !is_non_concession {
            return;
        }

        let zero_combat = self
            .combat_damage_dealt_this_game
            .get(&winner)
            .copied()
            .unwrap_or(0)
            == 0;
        let starting_life = self.starting_life.get(&winner).copied().unwrap_or(20);
        let min_life = self
            .min_life_seen
            .get(&winner)
            .copied()
            .unwrap_or(ctx.winner_life);

        match cause {
            WinCause::ZeroLife => {
                Self::credit(out, winner, "native:win-zero-life", 1);
                if ctx.winner_hand_count == 0 {
                    Self::credit(out, winner, "native:win-zero-life-hellbent", 1);
                }
                if ctx.turn_number <= 3 {
                    Self::credit(out, winner, "native:win-zero-life-turn-3", 1);
                }
                if ctx.winner_controls_blood_moon
                    || self
                        .last_damage_source_name
                        .get(&winner)
                        .is_some_and(|n| n.eq_ignore_ascii_case("Price of Progress"))
                {
                    Self::credit(out, winner, "native:win-blood-moon-or-price-of-progress", 1);
                }
                if ctx.winner_life <= 5 {
                    Self::credit(out, winner, "native:win-zero-life-at-5-or-less", 1);
                }
                if ctx.winner_life >= 100 {
                    Self::credit(out, winner, "native:win-zero-life-at-100-plus", 1);
                }
                if self.life_paid_this_turn.get(&winner).copied().unwrap_or(0) >= 15 {
                    Self::credit(out, winner, "native:win-zero-life-paid-15-same-turn", 1);
                }
                if starting_life > 0 && ctx.winner_life >= starting_life.saturating_mul(2) {
                    Self::credit(out, winner, "native:win-zero-life-double-starting-life", 1);
                }
                if min_life >= starting_life && ctx.winner_life >= starting_life {
                    Self::credit(out, winner, "native:win-zero-life-untouched", 1);
                }
                if ctx.winner_land_count >= 10 {
                    Self::credit(out, winner, "native:win-zero-life-10-lands", 1);
                }
                if ctx.winner_graveyard_count >= 30 {
                    Self::credit(out, winner, "native:win-zero-life-graveyard-30", 1);
                }
                if self
                    .token_combat_damage_this_turn
                    .get(&winner)
                    .copied()
                    .unwrap_or(0)
                    >= 40
                {
                    Self::credit(out, winner, "native:win-zero-life-token-combat-40", 1);
                }
                if zero_combat {
                    Self::credit(out, winner, "native:win-zero-life-zero-combat", 1);
                }
                if self
                    .sacrificed_creatures_this_turn
                    .get(&winner)
                    .copied()
                    .unwrap_or(0)
                    >= 10
                {
                    Self::credit(out, winner, "native:win-zero-life-sac-10-same-turn", 1);
                }
                if ctx.winner_max_same_tribe_count >= 10 {
                    Self::credit(out, winner, "native:win-zero-life-10-same-tribe", 1);
                }
                if ctx.turn_number <= 2
                    && (self
                        .last_damage_source_was_equipped
                        .get(&winner)
                        .copied()
                        .unwrap_or(false)
                        || self.recent_damage_had_equipped_this_turn.contains(&winner))
                {
                    Self::credit(out, winner, "native:win-zero-life-equipped-turn-2", 1);
                }
                let own_dmg = self
                    .own_card_damage_dealt_this_game
                    .get(&winner)
                    .copied()
                    .unwrap_or(0);
                let stolen_dmg = self
                    .stolen_card_damage_dealt_this_game
                    .get(&winner)
                    .copied()
                    .unwrap_or(0);
                if own_dmg == 0 && stolen_dmg > 0 {
                    Self::credit(out, winner, "native:win-zero-life-only-stolen-damage", 1);
                }
                let colors_cast = self
                    .colors_cast_this_game
                    .get(&winner)
                    .map_or(0, BTreeSet::len);
                if colors_cast == 0 && total_cast >= 8 {
                    Self::credit(out, winner, "native:win-zero-life-colorless-only", 1);
                }

                // Wave 3 (Iconic Tribes) Tier 1 Strict ZeroLife Wins.
                let last_dmg_name = self
                    .last_damage_source_name
                    .get(&winner)
                    .map(String::as_str);
                let last_loss_name = self
                    .last_noncombat_loss_source_name
                    .get(&winner)
                    .map(String::as_str);
                let recent_dmg_has = |target: &str| {
                    last_dmg_name.is_some_and(|n| n.eq_ignore_ascii_case(target))
                        || self
                            .recent_damage_source_names_this_turn
                            .get(&winner)
                            .is_some_and(|set| set.iter().any(|n| n.eq_ignore_ascii_case(target)))
                };
                if recent_dmg_has("Goblin Charbelcher") {
                    Self::credit(out, winner, "native:win-zero-life-goblin-charbelcher", 1);
                }
                if self
                    .goblin_damage_this_turn
                    .get(&winner)
                    .copied()
                    .unwrap_or(0)
                    >= 40
                {
                    Self::credit(out, winner, "native:win-zero-life-goblin-40-single-turn", 1);
                }
                if ctx.any_opponent_controls_island
                    && self
                        .merfolk_combat_damage_this_turn
                        .get(&winner)
                        .copied()
                        .unwrap_or(0)
                        >= 30
                {
                    Self::credit(out, winner, "native:win-zero-life-merfolk-30-island", 1);
                }
                if recent_dmg_has("Ormendahl, Profane Prince") {
                    Self::credit(out, winner, "native:win-zero-life-ormendahl", 1);
                }
                let cleric_casts = self
                    .cleric_creatures_cast_this_game
                    .get(&winner)
                    .copied()
                    .unwrap_or(0);
                let non_cleric_casts = self
                    .non_cleric_creatures_cast_this_game
                    .get(&winner)
                    .copied()
                    .unwrap_or(0);
                if cleric_casts >= 1
                    && non_cleric_casts == 0
                    && self
                        .noncombat_opp_life_loss_this_turn
                        .get(&winner)
                        .copied()
                        .unwrap_or(0)
                        > 0
                {
                    Self::credit(out, winner, "native:win-zero-life-cleric-only-drain", 1);
                }
                if recent_dmg_has("Shaman of the Pack")
                    || recent_dmg_has("Lathril, Blade of the Elves")
                    || last_loss_name.is_some_and(|n| {
                        n.eq_ignore_ascii_case("Shaman of the Pack")
                            || n.eq_ignore_ascii_case("Lathril, Blade of the Elves")
                    })
                {
                    Self::credit(out, winner, "native:win-zero-life-shaman-or-lathril", 1);
                }
                if self
                    .last_damage_source_is_sorin
                    .get(&winner)
                    .copied()
                    .unwrap_or(false)
                    || self.recent_damage_had_sorin_pw_this_turn.contains(&winner)
                {
                    Self::credit(out, winner, "native:win-zero-life-sorin", 1);
                }

                // Wave 4 (Character Story Milestones) Tier 1 Strict ZeroLife Wins.
                if last_loss_name.is_some_and(|n| n.eq_ignore_ascii_case("Professor Onyx")) {
                    Self::credit(out, winner, "native:story:liliana-professor-onyx-lethal", 1);
                }
                if self
                    .last_damage_was_archangel_elspeth_luxior
                    .contains(&winner)
                {
                    Self::credit(
                        out,
                        winner,
                        "native:story:elspeth-archangel-luxior-lethal",
                        1,
                    );
                }
                if self.last_damage_from_awakened_emblem.contains(&winner) {
                    Self::credit(
                        out,
                        winner,
                        "native:story:chandra-awakened-inferno-emblem-lethal",
                        1,
                    );
                }
                if self.nissa_ascended_animist_ult_this_turn.contains(&winner) {
                    Self::credit(
                        out,
                        winner,
                        "native:story:nissa-ascended-animist-ult-lethal",
                        1,
                    );
                }
                if let Some(last_obj) = self.last_damage_source_object.get(&winner)
                    && self
                        .nahiri_unforgiving_tokens
                        .get(&winner)
                        .is_some_and(|set| set.contains(last_obj))
                {
                    Self::credit(
                        out,
                        winner,
                        "native:story:nahiri-unforgiving-token-lethal",
                        1,
                    );
                }
                if self
                    .bolas_torment_10_with_god_pharaoh_this_turn
                    .contains(&winner)
                    && last_loss_name.is_some_and(|n| n.eq_ignore_ascii_case("Torment of Hailfire"))
                {
                    Self::credit(out, winner, "native:story:bolas-god-pharaoh-torment-10", 1);
                }
                if self.sorin_markov_set_10_game.contains(&winner)
                    && (last_loss_name.is_some_and(|n| n.eq_ignore_ascii_case("Sorin's Vengeance"))
                        || recent_dmg_has("Sorin's Vengeance"))
                {
                    Self::credit(out, winner, "native:story:sorin-markov-ten-vengeance", 1);
                }
            }
            WinCause::Poison => {
                Self::credit(out, winner, "native:win-poison", 1);
                if zero_combat {
                    Self::credit(out, winner, "native:win-poison-zero-combat", 1);
                }
                if ctx.turn_number <= 2 {
                    Self::credit(out, winner, "native:win-poison-turn-2", 1);
                }
            }
            WinCause::DeckOut => {
                Self::credit(out, winner, "native:win-deck-out", 1);
                if zero_combat {
                    Self::credit(out, winner, "native:win-deck-out-zero-combat", 1);
                }
                if ctx.turn_number <= 3 {
                    Self::credit(out, winner, "native:win-deck-out-turn-3", 1);
                }
            }
            WinCause::CommanderDamage => {
                Self::credit(out, winner, "native:win-commander-damage", 1);
                if ctx.turn_number <= 4 {
                    Self::credit(out, winner, "native:win-commander-damage-turn-4", 1);
                }
            }
            WinCause::AltWinEffect { source_card_name } => {
                Self::credit(out, winner, "native:win-by-effect", 1);
                if self.bolas_dragon_god_ult_won.contains(&winner) {
                    Self::credit(out, winner, "native:story:bolas-dragon-god-ult-win", 1);
                }
                if let Some(name) = source_card_name {
                    let slug = if name.eq_ignore_ascii_case("Promising Stairs") {
                        "central-elevator-promising-stairs".to_owned()
                    } else {
                        card_name_to_slug(name)
                    };
                    if !slug.is_empty() {
                        Self::credit(out, winner, format!("native:win-by-card:{slug}"), 1);
                    }
                    if name.eq_ignore_ascii_case("Maze's End")
                        && ctx.winner_controls_jace_living_guildpact
                    {
                        Self::credit(
                            out,
                            winner,
                            "native:story:jace-mazes-end-living-guildpact",
                            1,
                        );
                    }
                }
            }
            WinCause::Concession => {}
        }
    }

    fn refresh_object_and_stack_caches(
        &mut self,
        state: &GameState,
        evaluated: Option<&EvaluatedCharacteristics>,
        journal: &RulesJournal,
    ) {
        let card_ids_by_object: BTreeMap<ObjectId, CardId> = state
            .execution()
            .window()
            .cards()
            .iter()
            .filter_map(|o| o.card_id().map(|cid| (o.id(), cid)))
            .collect();

        if let Some(eval) = evaluated {
            for (&obj_id, chars) in &eval.objects {
                let prev_card_id = self.known_objects.get(&obj_id).and_then(|s| s.card_id);
                self.known_objects.insert(
                    obj_id,
                    KnownObjectSnapshot {
                        names: chars
                            .current_names
                            .iter()
                            .map(|n| n.as_str().to_owned())
                            .collect(),
                        types: chars.current_types.clone(),
                        creature_subtypes: chars.current_creature_subtypes.clone(),
                        controller: chars.controller,
                        card_id: card_ids_by_object.get(&obj_id).copied().or(prev_card_id),
                    },
                );
            }
        }

        for record in &journal.records {
            let RulesRecord::Event(event) = record else {
                continue;
            };
            for occurrence in &event.occurrences {
                match &occurrence.value {
                    RulesOccurrence::ZoneChange(zone) => {
                        self.known_objects
                            .entry(zone.before.object.id())
                            .or_insert_with(|| KnownObjectSnapshot {
                                names: zone
                                    .before
                                    .current_names
                                    .iter()
                                    .map(|n| n.as_str().to_owned())
                                    .collect(),
                                types: zone.before.types.clone(),
                                creature_subtypes: zone.before.creature_subtypes.clone(),
                                controller: zone.before.object.controller(),
                                card_id: zone.before.object.card_id(),
                            });
                        self.known_objects.insert(
                            zone.after.object.id(),
                            KnownObjectSnapshot {
                                names: zone
                                    .after
                                    .current_names
                                    .iter()
                                    .map(|n| n.as_str().to_owned())
                                    .collect(),
                                types: zone.after.types.clone(),
                                creature_subtypes: zone.after.creature_subtypes.clone(),
                                controller: zone.after.object.controller(),
                                card_id: zone.after.object.card_id(),
                            },
                        );
                    }
                    RulesOccurrence::CastCompleted(cast) => {
                        let spell = cast.spell();
                        let card_name = spell
                            .current_names
                            .iter()
                            .next()
                            .map(|n| n.as_str().to_owned());
                        self.stack_entry_sources.insert(
                            cast.entry(),
                            StackEntrySource {
                                card_name,
                                controller: cast.controller(),
                                emblem_id: None,
                            },
                        );
                    }
                    RulesOccurrence::CopyCreated {
                        entry, controller, ..
                    } => {
                        self.stack_entry_sources
                            .entry(*entry)
                            .or_insert(StackEntrySource {
                                card_name: None,
                                controller: *controller,
                                emblem_id: None,
                            });
                    }
                    RulesOccurrence::ActivatedAbility { entry, source, .. } => {
                        let snap = self.resolve_object_snapshot(source.id(), evaluated);
                        let card_name = snap.as_ref().and_then(|s| s.names.first().cloned());
                        let controller = state
                            .execution()
                            .window()
                            .entries()
                            .iter()
                            .find(|e| e.id() == *entry)
                            .map(|e| e.controller())
                            .or_else(|| snap.as_ref().and_then(|s| s.controller))
                            .or_else(|| source.controller())
                            .unwrap_or_else(|| state.execution().window().active_player());
                        self.stack_entry_sources.insert(
                            *entry,
                            StackEntrySource {
                                card_name,
                                controller,
                                emblem_id: None,
                            },
                        );
                    }
                    RulesOccurrence::TriggeredAbilityPlaced {
                        entry,
                        ability_source,
                        ability_controller,
                        ..
                    } => {
                        let card_name = self
                            .resolve_object_snapshot(*ability_source, evaluated)
                            .and_then(|s| s.names.into_iter().next());
                        self.stack_entry_sources.insert(
                            *entry,
                            StackEntrySource {
                                card_name,
                                controller: *ability_controller,
                                emblem_id: None,
                            },
                        );
                    }
                    _ => {}
                }
            }
        }

        for entry in state.execution().window().entries() {
            let (card_name, emblem_id) = match entry.kind() {
                StackKind::CardSpell(id) => (
                    self.resolve_object_snapshot(*id, evaluated)
                        .and_then(|s| s.names.into_iter().next()),
                    None,
                ),
                StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => {
                    (
                        self.resolve_object_snapshot(source.id(), evaluated)
                            .and_then(|s| s.names.into_iter().next()),
                        None,
                    )
                }
                StackKind::Emblem { emblem } => (None, Some(*emblem)),
                _ => (None, None),
            };
            self.stack_entry_sources
                .entry(entry.id())
                .or_insert(StackEntrySource {
                    card_name,
                    controller: entry.controller(),
                    emblem_id,
                });
        }
    }

    fn resolve_object_snapshot(
        &self,
        object_id: ObjectId,
        evaluated: Option<&EvaluatedCharacteristics>,
    ) -> Option<KnownObjectSnapshot> {
        if let Some(chars) = evaluated.and_then(|ev| ev.objects.get(&object_id)) {
            let card_id = self.known_objects.get(&object_id).and_then(|s| s.card_id);
            return Some(KnownObjectSnapshot {
                names: chars
                    .current_names
                    .iter()
                    .map(|n| n.as_str().to_owned())
                    .collect(),
                types: chars.current_types.clone(),
                creature_subtypes: chars.current_creature_subtypes.clone(),
                controller: chars.controller,
                card_id,
            });
        }
        self.known_objects.get(&object_id).cloned()
    }

    fn resolve_event_source(
        &self,
        cause: &EventCause,
        state: &GameState,
        evaluated: Option<&EvaluatedCharacteristics>,
    ) -> Option<StackEntrySource> {
        if let Some(entry_id) = cause_stack_entry_id(cause)
            && let Some(cached) = self.stack_entry_sources.get(&entry_id)
        {
            return Some(cached.clone());
        }
        // Bug #6: Resolve mana-ability sources (e.g. Phyrexian Tower sacrifice cost) that bypass the stack.
        if let EventCause::ManaAbilityCost { source, .. }
        | EventCause::ManaAbilityActivated { source, .. }
        | EventCause::ManaProduced { source, .. } = cause
            && let Some(snap) = self.resolve_object_snapshot(*source, evaluated)
            && let Some(controller) = snap.controller
        {
            return Some(StackEntrySource {
                card_name: snap.names.into_iter().next(),
                controller,
                emblem_id: None,
            });
        }
        let resolving = state.execution().window().resolving()?;
        let (card_name, emblem_id) = match resolving.kind() {
            StackKind::CardSpell(id) => (
                self.resolve_object_snapshot(*id, evaluated)
                    .and_then(|s| s.names.into_iter().next()),
                None,
            ),
            StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source } => (
                self.resolve_object_snapshot(source.id(), evaluated)
                    .and_then(|s| s.names.into_iter().next()),
                None,
            ),
            StackKind::Emblem { emblem } => (None, Some(*emblem)),
            _ => (None, None),
        };
        Some(StackEntrySource {
            card_name,
            controller: resolving.controller(),
            emblem_id,
        })
    }

    fn resolve_event_actor(&self, cause: &EventCause, state: &GameState) -> Option<SeatId> {
        if let Some(entry_id) = cause_stack_entry_id(cause)
            && let Some(cached) = self.stack_entry_sources.get(&entry_id)
        {
            return Some(cached.controller);
        }
        match cause {
            EventCause::TurnFaceUp { actor, .. }
            | EventCause::Foretell { actor, .. }
            | EventCause::Suspend { actor, .. }
            | EventCause::DiscardSpecialAction { actor, .. }
            | EventCause::Plot { actor, .. }
            | EventCause::LandPlay { actor }
            | EventCause::AttackTaps { actor, .. }
            | EventCause::AttackersDeclared { actor, .. }
            | EventCause::BlockersDeclared { actor, .. }
            | EventCause::CombatDamageAssigned { actor, .. } => Some(*actor),
            EventCause::ManaAbilityCost { source, .. }
            | EventCause::ManaAbilityActivated { source, .. }
            | EventCause::ManaProduced { source, .. } => self
                .known_objects
                .get(source)
                .and_then(|s| s.controller)
                .or_else(|| Some(state.execution().window().active_player())),
            EventCause::Draw { player, .. }
            | EventCause::OpeningShuffle { player, .. }
            | EventCause::AttackCostPaid { player, .. } => Some(*player),
            _ => Some(state.execution().window().active_player()),
        }
    }
}

fn emit_staple_cast_facts(
    out: &mut BTreeMap<(SeatId, String), u64>,
    seat: SeatId,
    card_name: &str,
) {
    if matches!(card_name, "Dark Ritual" | "Thoughtseize") {
        MilestoneGameTracker::credit(out, seat, "native:cast-dark-ritual-or-thoughtseize", 1);
    }
    if matches!(card_name, "Counterspell" | "Brainstorm" | "Force of Will") {
        MilestoneGameTracker::credit(out, seat, "native:cast-blue-staple", 1);
    }
    if matches!(
        card_name,
        "Swords to Plowshares" | "Path to Exile" | "Wrath of God"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-white-staple", 1);
    }
    if matches!(
        card_name,
        "Llanowar Elves" | "Birds of Paradise" | "Craterhoof Behemoth"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-green-staple", 1);
    }
    if matches!(card_name, "Sol Ring" | "Mox Opal" | "Sensei's Divining Top") {
        MilestoneGameTracker::credit(out, seat, "native:cast-artifact-staple", 1);
    }
    if matches!(
        card_name,
        "Jace, the Mind Sculptor" | "Liliana of the Veil" | "Teferi, Hero of Dominaria"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-walker-staple", 1);
    }
    if matches!(
        card_name,
        "Grapeshot" | "Tendrils of Agony" | "Brain Freeze"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-storm-staple", 1);
    }
    if matches!(
        card_name,
        "Glistener Elf" | "Blighted Agent" | "Prologue to Phyresis"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-poison-staple", 1);
    }
    if matches!(
        card_name,
        "Glimpse the Unthinkable" | "Archive Trap" | "Maddening Cacophony"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-mill-staple", 1);
    }
    if matches!(
        card_name,
        "Sol Ring" | "Arcane Signet" | "Lightning Greaves"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-commander-staple", 1);
    }
    if matches!(
        card_name,
        "Exploration" | "Crop Rotation" | "Primeval Titan"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-lands-staple", 1);
    }
    if matches!(card_name, "Entomb" | "Faithless Looting" | "Reanimate") {
        MilestoneGameTracker::credit(out, seat, "native:cast-graveyard-staple", 1);
    }
    if matches!(
        card_name,
        "Enchantress's Presence" | "Sythis, Harvest's Hand" | "Argothian Enchantress"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-enchantress-staple", 1);
    }
    if matches!(
        card_name,
        "Krark's Thumb" | "Yusri, Fortune's Flame" | "Ancient Copper Dragon"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-high-roller-staple", 1);
    }
    if matches!(
        card_name,
        "Doubling Season" | "Parallel Lives" | "Anointed Procession"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-token-staple", 1);
    }
    if matches!(
        card_name,
        "Blood Artist" | "Ashnod's Altar" | "Mayhem Devil"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-aristocrats-staple", 1);
    }
    if matches!(card_name, "Coat of Arms" | "Aether Vial" | "Roaming Throne") {
        MilestoneGameTracker::credit(out, seat, "native:cast-kindred-staple", 1);
    }
    if card_name == "Thought-Knot Seer" {
        MilestoneGameTracker::credit(out, seat, "native:eldrazi-staple", 1);
    }
    if matches!(
        card_name,
        "Hardened Scales" | "The Ozolith" | "Walking Ballista"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-counters-staple", 1);
    }
    if matches!(card_name, "Ephemerate" | "Flickerwisp" | "Panharmonicon") {
        MilestoneGameTracker::credit(out, seat, "native:cast-blink-staple", 1);
    }
    if matches!(
        card_name,
        "Soul Warden" | "Heliod, Sun-Crowned" | "Aetherflux Reservoir"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-lifegain-staple", 1);
    }
    if matches!(
        card_name,
        "Chromatic Lantern"
            | "Jodah, the Unifier"
            | "Jodah, Archmage Eternal"
            | "Niv-Mizzet Reborn"
    ) {
        MilestoneGameTracker::credit(out, seat, "native:cast-five-color-staple", 1);
    }
}

fn has_subtype(
    vocab: &CreatureTypeVocabulary,
    subtypes: &BTreeSet<CreatureTypeId>,
    expected: &str,
) -> bool {
    subtypes.iter().any(|&sub| {
        vocab
            .label(sub)
            .is_some_and(|label| label.eq_ignore_ascii_case(expected))
    })
}

fn count_controlled_subtype(
    eval: &EvaluatedCharacteristics,
    vocab: &CreatureTypeVocabulary,
    seat: SeatId,
    expected: &str,
) -> u64 {
    eval.objects
        .values()
        .filter(|c| {
            c.zone == ObjectZone::Battlefield
                && c.controller == Some(seat)
                && has_subtype(vocab, &c.current_creature_subtypes, expected)
        })
        .count() as u64
}

fn is_eldrazi_appearance(
    vocab: &CreatureTypeVocabulary,
    spell: &spellwake_engine::occurrence::SupportedAppearance,
) -> bool {
    has_subtype(vocab, &spell.creature_subtypes, "Eldrazi")
        || spell.current_names.iter().any(|n| {
            n.as_str().contains("Eldrazi")
                || n.as_str().contains("Emrakul")
                || n.as_str().contains("Ulamog")
                || n.as_str().contains("Kozilek")
        })
}

fn count_controlled_type(
    eval: &EvaluatedCharacteristics,
    seat: SeatId,
    card_type: CardType,
) -> u64 {
    eval.objects
        .values()
        .filter(|c| {
            c.zone == ObjectZone::Battlefield
                && c.controller == Some(seat)
                && c.current_types.contains(&card_type)
        })
        .count() as u64
}

fn count_attached_equipment(eval: &EvaluatedCharacteristics, host: ObjectId) -> u64 {
    eval.objects
        .values()
        .filter(|c| {
            c.zone == ObjectZone::Battlefield
                && c.current_artifact_subtypes
                    .contains(&ArtifactSubtype::Equipment)
                && matches!(
                    c.attached_to,
                    Some(spellwake_engine::targets::TargetRef::Object(target)) if target == host
                )
        })
        .count() as u64
}

fn permanent_counter_total(
    chars: &spellwake_engine::characteristics::ObjectCharacteristics,
) -> u64 {
    rules_int_to_u64(&chars.plus_one_counters).unwrap_or(0)
        + rules_int_to_u64(&chars.charge_counters).unwrap_or(0)
        + rules_int_to_u64(&chars.blessing_counters).unwrap_or(0)
}

fn build_winner_context(
    state: &GameState,
    evaluated: Option<&EvaluatedCharacteristics>,
    winner: SeatId,
    turn_number: u64,
    total_casts: &BTreeMap<SeatId, u64>,
    tracked_counters: &BTreeMap<ObjectId, u64>,
) -> WinnerTerminalContext {
    let winner_life = state
        .execution()
        .life_total(winner)
        .and_then(rules_int_to_i64)
        .unwrap_or(0);
    let mut winner_hand_count = 0u64;
    let mut winner_graveyard_count = 0u64;
    let mut winner_land_count = 0u64;
    let mut winner_planeswalker_count = 0u64;
    let mut winner_controls_blood_moon = false;
    let mut any_opponent_controls_island = false;
    let mut winner_land_elf_count = 0u64;
    let mut winner_stolen_vampire_count = 0u64;
    let mut winner_controls_form_of_the_dragon = false;
    let mut winner_elder_dragon_count = 0u64;
    let winner_is_monarch = state.execution().monarch() == Some(winner);
    let mut winner_knight_count = 0u64;
    let mut winner_controls_circle_of_loyalty = false;
    let mut winner_legendary_knight_count = 0u64;
    let mut winner_controls_oath_of_liliana = false;
    let mut winner_controls_oath_of_jace = false;
    let mut winner_controls_oath_of_chandra = false;
    let mut winner_controls_oath_of_nissa = false;
    let mut winner_controls_jace_living_guildpact = false;
    let mut winner_max_permanent_counters = 0u64;
    let mut winner_tribes: BTreeMap<CreatureTypeId, u64> = BTreeMap::new();
    let vocab = state.execution().creature_vocabulary();
    let owners_by_object: BTreeMap<ObjectId, SeatId> = state
        .execution()
        .window()
        .cards()
        .iter()
        .map(|o| (o.id(), o.owner()))
        .collect();

    let opponents: Vec<SeatId> = state
        .execution()
        .window()
        .original_participants()
        .iter()
        .copied()
        .filter(|&s| s != winner)
        .collect();
    let mut opp_lands: BTreeMap<SeatId, u64> = opponents.iter().map(|&s| (s, 0)).collect();
    let mut opp_perms: BTreeMap<SeatId, u64> = opponents.iter().map(|&s| (s, 0)).collect();
    let mut opp_hands: BTreeMap<SeatId, u64> = opponents.iter().map(|&s| (s, 0)).collect();

    if let Some(eval) = evaluated {
        for chars in eval.objects.values() {
            if chars.zone == ObjectZone::Hand(winner) {
                winner_hand_count += 1;
            } else if let ObjectZone::Hand(other) = chars.zone
                && let Some(entry) = opp_hands.get_mut(&other)
            {
                *entry += 1;
            }
            if chars.zone == ObjectZone::Graveyard(winner) {
                winner_graveyard_count += 1;
            }
            if chars.zone == ObjectZone::Battlefield {
                if chars.controller == Some(winner) {
                    if chars.current_types.contains(&CardType::Land) {
                        winner_land_count += 1;
                        if has_subtype(vocab, &chars.current_creature_subtypes, "Elf") {
                            winner_land_elf_count += 1;
                        }
                    }
                    if chars.current_types.contains(&CardType::Planeswalker) {
                        winner_planeswalker_count += 1;
                    }
                    if chars.current_types.contains(&CardType::Creature) {
                        for &sub in &chars.current_creature_subtypes {
                            *winner_tribes.entry(sub).or_insert(0) += 1;
                        }
                        if has_subtype(vocab, &chars.current_creature_subtypes, "Vampire")
                            && owners_by_object
                                .get(&chars.object)
                                .is_some_and(|&owner| owner != winner)
                        {
                            winner_stolen_vampire_count += 1;
                        }
                        if has_subtype(vocab, &chars.current_creature_subtypes, "Elder")
                            && has_subtype(vocab, &chars.current_creature_subtypes, "Dragon")
                        {
                            winner_elder_dragon_count += 1;
                        }
                        if has_subtype(vocab, &chars.current_creature_subtypes, "Knight") {
                            winner_knight_count += 1;
                            if chars.current_supertypes.contains(&Supertype::Legendary) {
                                winner_legendary_knight_count += 1;
                            }
                        }
                    }
                    for name in chars.current_names.iter() {
                        let s = name.as_str();
                        if s.eq_ignore_ascii_case("Blood Moon") {
                            winner_controls_blood_moon = true;
                        } else if s.eq_ignore_ascii_case("Form of the Dragon") {
                            winner_controls_form_of_the_dragon = true;
                        } else if s.eq_ignore_ascii_case("The Circle of Loyalty") {
                            winner_controls_circle_of_loyalty = true;
                        } else if s.eq_ignore_ascii_case("Oath of Liliana") {
                            winner_controls_oath_of_liliana = true;
                        } else if s.eq_ignore_ascii_case("Oath of Jace") {
                            winner_controls_oath_of_jace = true;
                        } else if s.eq_ignore_ascii_case("Oath of Chandra") {
                            winner_controls_oath_of_chandra = true;
                        } else if s.eq_ignore_ascii_case("Oath of Nissa") {
                            winner_controls_oath_of_nissa = true;
                        } else if s.eq_ignore_ascii_case("Jace, the Living Guildpact") {
                            winner_controls_jace_living_guildpact = true;
                        }
                    }
                    let c = permanent_counter_total(chars)
                        .max(tracked_counters.get(&chars.object).copied().unwrap_or(0));
                    if c > winner_max_permanent_counters {
                        winner_max_permanent_counters = c;
                    }
                } else if let Some(ctrl) = chars.controller {
                    if let Some(entry) = opp_perms.get_mut(&ctrl) {
                        *entry += 1;
                    }
                    if chars.current_types.contains(&CardType::Land) {
                        if let Some(entry) = opp_lands.get_mut(&ctrl) {
                            *entry += 1;
                        }
                        if chars.current_land_subtypes.contains(&LandType::Island) {
                            any_opponent_controls_island = true;
                        }
                    }
                }
            }
        }
    }

    WinnerTerminalContext {
        winner_life,
        winner_hand_count,
        winner_graveyard_count,
        winner_land_count,
        winner_planeswalker_count,
        winner_max_same_tribe_count: winner_tribes.values().copied().max().unwrap_or(0),
        winner_max_permanent_counters,
        winner_controls_blood_moon,
        any_opponent_controls_island,
        winner_land_elf_count,
        winner_stolen_vampire_count,
        winner_controls_form_of_the_dragon,
        winner_elder_dragon_count,
        winner_is_monarch,
        winner_knight_count,
        winner_controls_circle_of_loyalty,
        winner_legendary_knight_count,
        winner_controls_oath_of_liliana,
        winner_controls_oath_of_jace,
        winner_controls_oath_of_chandra,
        winner_controls_oath_of_nissa,
        winner_controls_jace_living_guildpact,
        min_opponent_land_count: opp_lands.values().copied().min().unwrap_or(u64::MAX),
        min_opponent_permanent_count: opp_perms.values().copied().min().unwrap_or(u64::MAX),
        min_opponent_hand_count: opp_hands.values().copied().min().unwrap_or(u64::MAX),
        min_opponent_total_casts: opponents
            .iter()
            .map(|s| total_casts.get(s).copied().unwrap_or(0))
            .min()
            .unwrap_or(u64::MAX),
        turn_number,
    }
}

fn cause_stack_entry_id(cause: &EventCause) -> Option<StackEntryId> {
    match cause {
        EventCause::TriggerTargetsBound { entry }
        | EventCause::EscapePayment { entry }
        | EventCause::CastLifePayment { entry }
        | EventCause::CastObjectPayment { entry, .. }
        | EventCause::CastAnnouncement { entry }
        | EventCause::CastCompleted { entry }
        | EventCause::ActivatedAbilityCost { entry, .. }
        | EventCause::ActivatedAbilityCompleted { entry, .. }
        | EventCause::ManaDebited { entry }
        | EventCause::Instruction { entry, .. }
        | EventCause::Draw {
            origin: DrawOrigin::Instruction { entry, .. },
            ..
        }
        | EventCause::CounterSpell { entry, .. }
        | EventCause::ResolutionCompleted { entry, .. } => Some(*entry),
        _ => None,
    }
}

fn is_life_payment_cause(cause: &EventCause, actor: Option<SeatId>, player: SeatId) -> bool {
    match cause {
        EventCause::CastLifePayment { .. }
        | EventCause::ActivatedAbilityCost { .. }
        | EventCause::ManaAbilityCost { .. } => true,
        EventCause::Instruction { .. } => actor == Some(player),
        _ => false,
    }
}

fn rules_int_to_i64(value: &RulesInteger) -> Option<i64> {
    String::from(value.clone()).parse::<i64>().ok()
}

fn rules_int_to_u64(value: &RulesInteger) -> Option<u64> {
    value.to_usize().map(|n| n as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seat(index: u32) -> SeatId {
        SeatId(index)
    }

    #[test]
    fn card_name_to_slug_matches_all_33_alt_win_cons_and_staples() {
        let cases = [
            ("Lightning Bolt", "lightning-bolt"),
            ("Thassa's Oracle", "thassas-oracle"),
            ("Laboratory Maniac", "laboratory-maniac"),
            ("Jace, Wielder of Mysteries", "jace-wielder-of-mysteries"),
            ("Approach of the Second Sun", "approach-of-the-second-sun"),
            ("Felidar Sovereign", "felidar-sovereign"),
            ("Test of Endurance", "test-of-endurance"),
            ("Simic Ascendancy", "simic-ascendancy"),
            ("Revel in Riches", "revel-in-riches"),
            ("Mechanized Production", "mechanized-production"),
            ("Maze's End", "mazes-end"),
            ("Hellkite Tyrant", "hellkite-tyrant"),
            ("Halo Fountain", "halo-fountain"),
            ("Biovisionary", "biovisionary"),
            ("Triskaidekaphile", "triskaidekaphile"),
            ("Twenty-Toed Toad", "twenty-toed-toad"),
            ("Epic Struggle", "epic-struggle"),
            ("Mortal Combat", "mortal-combat"),
            ("Liliana's Contract", "lilianas-contract"),
            ("Mayael's Aria", "mayaels-aria"),
            ("Helix Pinnacle", "helix-pinnacle"),
            ("Darksteel Reactor", "darksteel-reactor"),
            ("Fblthp, Impossibly Lost", "fblthp-impossibly-lost"),
            ("Call the Spirit Dragons", "call-the-spirit-dragons"),
            ("Coalition Victory", "coalition-victory"),
            (
                "Central Elevator // Promising Stairs",
                "central-elevator-promising-stairs",
            ),
            ("Chance Encounter", "chance-encounter"),
            ("Azor's Elocutors", "azors-elocutors"),
            ("Happily Ever After", "happily-ever-after"),
            ("Battle of Wits", "battle-of-wits"),
            ("Celestial Convergence", "celestial-convergence"),
            ("Near-Death Experience", "near-death-experience"),
            ("Barren Glory", "barren-glory"),
            ("Hedron Alignment", "hedron-alignment"),
        ];
        for (name, expected) in cases {
            assert_eq!(card_name_to_slug(name), expected, "mismatch for {name}");
        }
    }

    #[test]
    fn two_tier_win_policy_blocks_tier1_on_concession_but_credits_proven_tier2() {
        let winner = seat(0);
        let mut tracker = MilestoneGameTracker::new(BTreeMap::from([(winner, 20)]));
        tracker.life_paid_this_turn.insert(winner, 18);
        tracker.spells_cast_this_turn.insert(winner, 16);
        tracker.lands_entered_this_turn.insert(winner, 8);
        tracker.coin_flips_won_this_game.insert(winner, 9);

        let ctx = WinnerTerminalContext {
            winner_life: 320,
            winner_hand_count: 0,
            winner_land_count: 10,
            winner_planeswalker_count: 5,
            winner_max_permanent_counters: 1024,
            winner_controls_blood_moon: true,
            min_opponent_land_count: 0,
            min_opponent_permanent_count: 0,
            min_opponent_hand_count: 0,
            min_opponent_total_casts: 2,
            turn_number: 8,
            ..WinnerTerminalContext::default()
        };
        let mut out = BTreeMap::new();
        tracker.emit_win_cause_facts(&mut out, winner, &WinCause::Concession, &ctx);

        // Tier 1 strict win-causes must NEVER fire on concession.
        assert!(!out.contains_key(&(winner, "native:win-zero-life".to_owned())));
        assert!(!out.contains_key(&(winner, "native:win-zero-life-hellbent".to_owned())));
        assert!(!out.contains_key(&(winner, "native:win-zero-life-paid-15-same-turn".to_owned())));
        assert!(!out.contains_key(&(winner, "native:win-poison".to_owned())));
        assert!(!out.contains_key(&(winner, "native:win-deck-out".to_owned())));

        // Tier 2 proven feats DO credit on concession.
        for expected in [
            "native:win-nonconcede",
            "native:win-nonconcede-5-planeswalkers",
            "native:win-nonconcede-storm-15-same-turn",
            "native:win-nonconcede-lands-8-same-turn",
            "native:win-nonconcede-high-roller",
            "native:win-permanent-1000-counters",
            "native:win-at-300-plus-life",
            "native:win-turn-8-opponent-zero-lands",
            "native:win-turn-6-opponent-max-3-casts",
            "native:win-turn-6-opponent-nothing",
        ] {
            assert_eq!(
                out.get(&(winner, expected.to_owned())),
                Some(&1),
                "expected Tier 2 fact {expected} to credit on concession"
            );
        }
    }
}
