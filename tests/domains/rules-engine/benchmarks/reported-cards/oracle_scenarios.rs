// Mechanic-level regressions derived from the pinned Oracle snapshot.
fn entry_with_lands(name: &str, lands: &[&str], tapped: bool) {
    let mut cards = vec![(name, OurHand)];
    cards.extend(lands.iter().map(|land| (*land, OurField)));
    let g = play_land(&real_game(&cards, &[]), 1);
    assert_eq!(object(&g, 1).zone(), ObjectZone::Battlefield);
    assert_eq!(
        object(&g, 1).tapped(),
        Some(tapped),
        "{name} entering with {lands:?}"
    );
}

fn shock_land(name: &str) {
    let entering = play_land(&real_game(&[(name, OurHand)], &[]), 1);
    for pay in [false, true] {
        let g = reply(
            &entering,
            DecisionReply::EntryChoice(spellwake_engine::land::EntryChoice::PayLife(pay)),
        );
        assert_eq!(object(&g, 1).zone(), ObjectZone::Battlefield);
        assert_eq!(object(&g, 1).tapped(), Some(!pay));
        assert_eq!(life(&g, ALICE), (if pay { 18 } else { 20 }).into());
    }
}

fn fast_land(name: &str) {
    entry_with_lands(name, &["Forest", "Forest"], false);
    entry_with_lands(name, &["Forest", "Forest", "Forest"], true);
}

fn slow_land(name: &str) {
    entry_with_lands(name, &["Forest"], true);
    entry_with_lands(name, &["Forest", "Darksteel Citadel"], false);
}

fn basic_count_land(name: &str) {
    entry_with_lands(name, &["Forest", "Darksteel Citadel"], true);
    entry_with_lands(name, &["Forest", "Wastes"], false);
}

fn check_land(name: &str, first: &str, second: &str) {
    entry_with_lands(name, &["Wastes"], true);
    entry_with_lands(name, &[first], false);
    entry_with_lands(name, &[second], false);
}

fn swamp_mana(name: &str, placement: Placement, expected: i64) {
    let g = real_game(&[(name, placement), ("Swamp", OurField)], &[]);
    let g = tap(&g, 2, ManaAbilityRef::BasicLand(BasicLandType::Swamp));
    let g = if matches!(
        g.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::ManaColor(_))
    ) {
        reply(&g, DecisionReply::ManaColor(Black))
    } else {
        g
    };
    assert_eq!(
        g.execution().mana(ALICE, Black),
        expected.into(),
        "{name} modifying Swamp mana"
    );
    assert_eq!(g.execution().mana(BOB, Black), 0.into());
}

fn sol_ring_mana(name: &str, expected: i64) {
    let g = real_game(&[(name, OurField), ("Sol Ring", OurField)], &[]);
    let g = tap(&g, 2, mana_ability(&g, 2));
    assert_eq!(g.execution().mana(ALICE, Colourless), expected.into());
}

fn creature_mana(name: &str, expected: i64) {
    let g = real_game(
        &[
            (name, OurField),
            ("Llanowar Elves", OurField),
            ("Grizzly Bears", OurField),
            ("Llanowar Elves", TheirField),
        ],
        &[],
    );
    let g = next_own_main(g);
    let g = tap(&g, 1, mana_ability(&g, 1));
    assert_eq!(g.execution().mana(ALICE, Green), expected.into());
}

fn landfall_life(name: &str, own: i64, opponent: i64, draw: usize) {
    let g = real_game(&[(name, OurField), ("Forest", OurHand)], &[]);
    let mut g = resolve_top(&play_land(&g, 2));
    if matches!(
        g.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::OptionalEffect(_))
    ) {
        g = reply(
            &g,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
        );
    }
    assert_eq!(life(&g, ALICE), own.into());
    assert_eq!(life(&g, BOB), opponent.into());
    assert_eq!(hand_count(&g, ALICE), draw);
}

fn landfall_token(name: &str, kind: &str, size: i64) {
    let g = real_game(&[(name, OurField), ("Forest", OurHand)], &[]);
    let g = resolve_top(&play_land(&g, 2));
    check_tokens(&g, ALICE, 1, kind);
    let pt = g
        .execution()
        .current_characteristics(tokens(&g, ALICE)[0].id())
        .unwrap()
        .unwrap()
        .power_toughness
        .unwrap()
        .derived;
    assert_eq!((pt.power, pt.toughness), (size.into(), size.into()));
}

fn creature_enters_life(name: &str, own: i64, opponent: i64) {
    let g = real_game(&[(name, OurField), ("Memnite", OurHand)], &[]);
    let mut g = resolve_top(&resolve_top(&cast(&g, 2, &[], None)));
    if matches!(
        g.pending_decision().map(|d| d.frame()),
        Some(RuleFrame::OptionalEffect(_))
    ) {
        g = reply(
            &g,
            DecisionReply::OptionalEffect(OptionalEffectChoice::Take),
        );
    }
    assert_eq!(life(&g, ALICE), own.into());
    assert_eq!(life(&g, BOB), opponent.into());
}

fn death_drain(name: &str, own: i64) {
    let g = real_game(
        &[
            (name, OurField),
            ("Grizzly Bears", OurField),
            ("Lightning Bolt", OurHand),
        ],
        &[(ALICE, Red, 1)],
    );
    let g = bolt(&g, 3, 2);
    assert_eq!(object(&g, 2).zone(), ObjectZone::Graveyard(ALICE));
    let g = resolve_top(&g);
    assert_eq!(life(&g, ALICE), own.into());
    assert_eq!(life(&g, BOB), 19.into());
}

fn token_multiplier(name: &str, multiplier: usize) {
    let g = real_game(
        &[(name, OurField), ("Emmara, Soul of the Accord", OurField)],
        &[],
    );
    let g = order_tokens(resolve_top(&attack(g, &[2])));
    check_tokens(&g, ALICE, multiplier, "Soldier");
}

fn ballista_replacement(name: &str, placement: Placement, expected: i64) {
    let g = real_game(
        &[(name, placement), ("Walking Ballista", OurHand)],
        &[(ALICE, Colourless, 4)],
    );
    let g = cast_ballista_for_two(&g);
    assert_eq!(board_view(&g, 2).plus_one_counters, expected.into());
}

case!(blackcleave_cliffs, { fast_land("Blackcleave Cliffs") });
case!(blood_crypt, { shock_land("Blood Crypt") });
case!(blooming_marsh, { fast_land("Blooming Marsh") });
case!(botanical_sanctum, { fast_land("Botanical Sanctum") });
case!(breeding_pool, { shock_land("Breeding Pool") });
case!(canopy_vista, { basic_count_land("Canopy Vista") });
case!(cinder_glade, { basic_count_land("Cinder Glade") });
case!(clifftop_retreat, {
    check_land("Clifftop Retreat", "Mountain", "Plains")
});
case!(concealed_courtyard, { fast_land("Concealed Courtyard") });
case!(copperline_gorge, { fast_land("Copperline Gorge") });
case!(cori_mountain_monastery, {
    check_land("Cori Mountain Monastery", "Plains", "Island")
});
case!(dalkovan_encampment, {
    check_land("Dalkovan Encampment", "Swamp", "Mountain")
});
case!(darkslick_shores, { fast_land("Darkslick Shores") });
case!(deathcap_glade, { slow_land("Deathcap Glade") });
case!(deserted_beach, { slow_land("Deserted Beach") });
case!(dragonskull_summit, {
    check_land("Dragonskull Summit", "Swamp", "Mountain")
});
case!(dreamroot_cascade, { slow_land("Dreamroot Cascade") });
case!(drowned_catacomb, {
    check_land("Drowned Catacomb", "Island", "Swamp")
});
case!(eclipsed_steppe, { basic_count_land("Eclipsed Steppe") });
case!(federation_outpost, { slow_land("Federation Outpost") });
case!(glacial_fortress, {
    check_land("Glacial Fortress", "Plains", "Island")
});
case!(godless_shrine, { shock_land("Godless Shrine") });
case!(great_arashin_city, {
    check_land("Great Arashin City", "Forest", "Plains")
});
case!(hallowed_fountain, { shock_land("Hallowed Fountain") });
case!(haunted_ridge, { slow_land("Haunted Ridge") });
case!(hinterland_harbor, {
    check_land("Hinterland Harbor", "Forest", "Island")
});
case!(inspiring_vantage, { fast_land("Inspiring Vantage") });
case!(isolated_chapel, {
    check_land("Isolated Chapel", "Plains", "Swamp")
});
case!(kishla_village, {
    check_land("Kishla Village", "Island", "Swamp")
});
case!(mistrise_village, {
    check_land("Mistrise Village", "Mountain", "Forest")
});
case!(ni_var_science_academy, {
    slow_land("Ni'Var Science Academy")
});
case!(overgrown_farmland, { slow_land("Overgrown Farmland") });
case!(overgrown_tomb, { shock_land("Overgrown Tomb") });
case!(prairie_stream, { basic_count_land("Prairie Stream") });
case!(q_continuum, { slow_land("Q Continuum") });
case!(quark_s_bar, { slow_land("Quark's Bar") });
case!(radiant_summit, { basic_count_land("Radiant Summit") });
case!(razorverge_thicket, { fast_land("Razorverge Thicket") });
case!(rockfall_vale, { slow_land("Rockfall Vale") });
case!(rootbound_crag, {
    check_land("Rootbound Crag", "Mountain", "Forest")
});
case!(sacred_foundry, { shock_land("Sacred Foundry") });
case!(scorched_geyser, { basic_count_land("Scorched Geyser") });
case!(seachrome_coast, { fast_land("Seachrome Coast") });
case!(shattered_sanctum, { slow_land("Shattered Sanctum") });
case!(shipwreck_marsh, { slow_land("Shipwreck Marsh") });
case!(smoldering_marsh, { basic_count_land("Smoldering Marsh") });
case!(sodden_verdure, { basic_count_land("Sodden Verdure") });
case!(spirebluff_canal, { fast_land("Spirebluff Canal") });
case!(steam_vents, { shock_land("Steam Vents") });
case!(stomping_ground, { shock_land("Stomping Ground") });
case!(stormcarved_coast, { slow_land("Stormcarved Coast") });
case!(sulfur_falls, {
    check_land("Sulfur Falls", "Island", "Mountain")
});
case!(sundown_pass, { slow_land("Sundown Pass") });
case!(sunken_hollow, { basic_count_land("Sunken Hollow") });
case!(sunpetal_grove, {
    check_land("Sunpetal Grove", "Forest", "Plains")
});
case!(temple_garden, { shock_land("Temple Garden") });
case!(the_unicomplex, { slow_land("The Unicomplex") });
case!(vernal_fen, { basic_count_land("Vernal Fen") });
case!(watery_grave, { shock_land("Watery Grave") });
case!(woodland_cemetery, {
    check_land("Woodland Cemetery", "Swamp", "Forest")
});
case!(mana_flare_swamp_controller, {
    swamp_mana("Mana Flare", OurField, 2)
});
case!(mana_flare_swamp_opponent, {
    swamp_mana("Mana Flare", TheirField, 2)
});
case!(mana_flare_sol_ring, { sol_ring_mana("Mana Flare", 2) });
case!(heartbeat_of_spring_swamp_controller, {
    swamp_mana("Heartbeat of Spring", OurField, 2)
});
case!(heartbeat_of_spring_swamp_opponent, {
    swamp_mana("Heartbeat of Spring", TheirField, 2)
});
case!(heartbeat_of_spring_sol_ring, {
    sol_ring_mana("Heartbeat of Spring", 2)
});
case!(dictate_of_karametra_swamp_controller, {
    swamp_mana("Dictate of Karametra", OurField, 2)
});
case!(dictate_of_karametra_swamp_opponent, {
    swamp_mana("Dictate of Karametra", TheirField, 2)
});
case!(dictate_of_karametra_sol_ring, {
    sol_ring_mana("Dictate of Karametra", 2)
});
case!(nirkana_revenant_swamp_controller, {
    swamp_mana("Nirkana Revenant", OurField, 2)
});
case!(nirkana_revenant_swamp_opponent, {
    swamp_mana("Nirkana Revenant", TheirField, 1)
});
case!(nirkana_revenant_sol_ring, {
    sol_ring_mana("Nirkana Revenant", 2)
});
case!(mirari_s_wake_swamp_controller, {
    swamp_mana("Mirari's Wake", OurField, 2)
});
case!(mirari_s_wake_swamp_opponent, {
    swamp_mana("Mirari's Wake", TheirField, 1)
});
case!(mirari_s_wake_sol_ring, {
    sol_ring_mana("Mirari's Wake", 2)
});
case!(zendikar_resurgent_swamp_controller, {
    swamp_mana("Zendikar Resurgent", OurField, 2)
});
case!(zendikar_resurgent_swamp_opponent, {
    swamp_mana("Zendikar Resurgent", TheirField, 1)
});
case!(zendikar_resurgent_sol_ring, {
    sol_ring_mana("Zendikar Resurgent", 2)
});
case!(vorinclex_voice_of_hunger_swamp_controller, {
    swamp_mana("Vorinclex, Voice of Hunger", OurField, 2)
});
case!(vorinclex_voice_of_hunger_swamp_opponent, {
    swamp_mana("Vorinclex, Voice of Hunger", TheirField, 1)
});
case!(vorinclex_voice_of_hunger_sol_ring, {
    sol_ring_mana("Vorinclex, Voice of Hunger", 2)
});
case!(mana_reflection_swamp_controller, {
    swamp_mana("Mana Reflection", OurField, 2)
});
case!(mana_reflection_swamp_opponent, {
    swamp_mana("Mana Reflection", TheirField, 1)
});
case!(mana_reflection_sol_ring, {
    sol_ring_mana("Mana Reflection", 4)
});
case!(nyxbloom_ancient_swamp_controller, {
    swamp_mana("Nyxbloom Ancient", OurField, 3)
});
case!(nyxbloom_ancient_swamp_opponent, {
    swamp_mana("Nyxbloom Ancient", TheirField, 1)
});
case!(nyxbloom_ancient_sol_ring, {
    sol_ring_mana("Nyxbloom Ancient", 6)
});
case!(priest_of_titania, { creature_mana("Priest of Titania", 3) });
case!(elvish_archdruid, { creature_mana("Elvish Archdruid", 2) });
case!(marwyn_the_nurturer, {
    creature_mana("Marwyn, the Nurturer", 1)
});
case!(karametra_s_acolyte, {
    creature_mana("Karametra's Acolyte", 3)
});
case!(leafkin_druid, { creature_mana("Leafkin Druid", 1) });
case!(circle_of_dreams_druid, {
    creature_mana("Circle of Dreams Druid", 3)
});
case!(fyndhorn_elder, { creature_mana("Fyndhorn Elder", 2) });
case!(kazandu_nectarpot, {
    landfall_life("Kazandu Nectarpot", 21, 20, 0)
});
case!(grazing_gladehart, {
    landfall_life("Grazing Gladehart", 22, 20, 0)
});
case!(tatyova_benthic_druid, {
    landfall_life("Tatyova, Benthic Druid", 21, 20, 1)
});
case!(spitfire_lagac, {
    landfall_life("Spitfire Lagac", 20, 19, 0)
});
case!(tunneling_geopede, {
    landfall_life("Tunneling Geopede", 20, 19, 0)
});
case!(scute_swarm, { landfall_token("Scute Swarm", "Insect", 1) });
case!(rampaging_baloths, {
    landfall_token("Rampaging Baloths", "Beast", 4)
});
case!(sporemound, { landfall_token("Sporemound", "Saproling", 1) });
case!(soul_warden, { creature_enters_life("Soul Warden", 21, 20) });
case!(essence_warden, {
    creature_enters_life("Essence Warden", 21, 20)
});
case!(soul_s_attendant, {
    creature_enters_life("Soul's Attendant", 21, 20)
});
case!(suture_priest, {
    creature_enters_life("Suture Priest", 21, 20)
});
case!(daxos_blessed_by_the_sun, {
    creature_enters_life("Daxos, Blessed by the Sun", 21, 20)
});
case!(ajani_s_welcome, {
    creature_enters_life("Ajani's Welcome", 21, 20)
});
case!(impassioned_orator, {
    creature_enters_life("Impassioned Orator", 21, 20)
});
case!(prosperous_innkeeper, {
    creature_enters_life("Prosperous Innkeeper", 21, 20)
});
case!(corpse_knight, {
    creature_enters_life("Corpse Knight", 20, 19)
});
case!(impact_tremors, {
    creature_enters_life("Impact Tremors", 20, 19)
});
case!(witty_roastmaster, {
    creature_enters_life("Witty Roastmaster", 20, 19)
});
case!(purphoros_god_of_the_forge, {
    creature_enters_life("Purphoros, God of the Forge", 20, 18)
});
case!(zulaport_cutthroat, {
    death_drain("Zulaport Cutthroat", 21)
});
case!(cruel_celebrant, { death_drain("Cruel Celebrant", 21) });
case!(bastion_of_remembrance, {
    death_drain("Bastion of Remembrance", 21)
});
case!(vindictive_vampire, {
    death_drain("Vindictive Vampire", 21)
});
case!(poison_tip_archer, { death_drain("Poison-Tip Archer", 20) });
case!(doubling_season_soldiers, {
    token_multiplier("Doubling Season", 2)
});
case!(parallel_lives_soldiers, {
    token_multiplier("Parallel Lives", 2)
});
case!(anointed_procession_soldiers, {
    token_multiplier("Anointed Procession", 2)
});
case!(primal_vigor_soldiers, {
    token_multiplier("Primal Vigor", 2)
});
case!(mondrak_glory_dominus_soldiers, {
    token_multiplier("Mondrak, Glory Dominus", 2)
});
case!(hardened_scales_ballista_controller, {
    ballista_replacement("Hardened Scales", OurField, 3)
});
case!(hardened_scales_ballista_opponent, {
    ballista_replacement("Hardened Scales", TheirField, 2)
});
case!(branching_evolution_ballista_controller, {
    ballista_replacement("Branching Evolution", OurField, 4)
});
case!(branching_evolution_ballista_opponent, {
    ballista_replacement("Branching Evolution", TheirField, 2)
});
case!(corpsejack_menace_ballista_controller, {
    ballista_replacement("Corpsejack Menace", OurField, 4)
});
case!(corpsejack_menace_ballista_opponent, {
    ballista_replacement("Corpsejack Menace", TheirField, 2)
});
case!(conclave_mentor_ballista_controller, {
    ballista_replacement("Conclave Mentor", OurField, 3)
});
case!(conclave_mentor_ballista_opponent, {
    ballista_replacement("Conclave Mentor", TheirField, 2)
});
case!(winding_constrictor_ballista_controller, {
    ballista_replacement("Winding Constrictor", OurField, 3)
});
case!(winding_constrictor_ballista_opponent, {
    ballista_replacement("Winding Constrictor", TheirField, 2)
});
case!(ozolith_the_shattered_spire_ballista_controller, {
    ballista_replacement("Ozolith, the Shattered Spire", OurField, 3)
});
case!(ozolith_the_shattered_spire_ballista_opponent, {
    ballista_replacement("Ozolith, the Shattered Spire", TheirField, 2)
});
case!(doubling_season_ballista_controller, {
    ballista_replacement("Doubling Season", OurField, 4)
});
case!(doubling_season_ballista_opponent, {
    ballista_replacement("Doubling Season", TheirField, 2)
});
case!(primal_vigor_ballista_controller, {
    ballista_replacement("Primal Vigor", OurField, 4)
});
case!(primal_vigor_ballista_opponent, {
    ballista_replacement("Primal Vigor", TheirField, 4)
});
case!(vorinclex_monstrous_raider_ballista_controller, {
    ballista_replacement("Vorinclex, Monstrous Raider", OurField, 4)
});
case!(vorinclex_monstrous_raider_ballista_opponent, {
    ballista_replacement("Vorinclex, Monstrous Raider", TheirField, 1)
});

// Cast both permanents from hand to exercise the same replacement through normal zone changes.
fn cast_then_ballista(name: &str, cost: &[(ManaType, i64)], expected: i64) {
    let mut pool = vec![(ALICE, Colourless, 4)];
    for &(color, amount) in cost {
        if color == Colourless {
            pool[0].2 += amount;
        } else {
            pool.push((ALICE, color, amount));
        }
    }
    let g = real_game(&[(name, OurHand), ("Walking Ballista", OurHand)], &pool);
    let g = resolve_top(&cast(&g, 1, cost, None));
    assert_eq!(object(&g, 1).zone(), ObjectZone::Battlefield);
    let g = cast_ballista_for_two(&g);
    assert_eq!(board_view(&g, 2).plus_one_counters, expected.into());
}

fn cast_ballista_for_two(g: &GameState) -> GameState {
    let g = advance(
        g,
        ALICE,
        GameCommand::CastWithResources {
            spell: object(g, 2).id(),
            target: None,
            payment: CastingPayment {
                chosen_x: Some(2.into()),
                mana: pay_mana(&[(Colourless, 4)]),
                ..Default::default()
            },
        },
    )
    .into_state();
    let g = resolve_top(&g);
    assert_eq!(object(&g, 2).zone(), ObjectZone::Battlefield);
    g
}
case!(hardened_scales_ballista_from_hand, {
    cast_then_ballista("Hardened Scales", &[(Green, 1)], 3)
});
case!(branching_evolution_ballista_from_hand, {
    cast_then_ballista("Branching Evolution", &[(Green, 1), (Colourless, 2)], 4)
});
case!(corpsejack_menace_ballista_from_hand, {
    cast_then_ballista(
        "Corpsejack Menace",
        &[(Black, 1), (Green, 1), (Colourless, 2)],
        4,
    )
});
case!(conclave_mentor_ballista_from_hand, {
    cast_then_ballista("Conclave Mentor", &[(Green, 1), (White, 1)], 3)
});
case!(winding_constrictor_ballista_from_hand, {
    cast_then_ballista("Winding Constrictor", &[(Black, 1), (Green, 1)], 3)
});
case!(ozolith_the_shattered_spire_ballista_from_hand, {
    cast_then_ballista(
        "Ozolith, the Shattered Spire",
        &[(Green, 1), (Colourless, 1)],
        3,
    )
});
case!(primal_vigor_ballista_from_hand, {
    cast_then_ballista("Primal Vigor", &[(Green, 1), (Colourless, 4)], 4)
});
case!(doubling_season_ballista_from_hand, {
    cast_then_ballista("Doubling Season", &[(Green, 1), (Colourless, 4)], 4)
});
case!(vorinclex_monstrous_raider_ballista_from_hand, {
    cast_then_ballista(
        "Vorinclex, Monstrous Raider",
        &[(Green, 2), (Colourless, 4)],
        4,
    )
});
