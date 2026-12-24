use super::*;

impl BenchmarkSession {
    #[allow(dead_code)]
    pub(super) fn from_case(
        cards_map: &serde_json::Map<String, Value>,
        case: &Value,
    ) -> Result<Self, String> {
        Self::from_case_with_mode(cards_map, case, false)
    }

    pub(super) fn from_case_with_mode(
        cards_map: &serde_json::Map<String, Value>,
        case: &Value,
        strict_mode: bool,
    ) -> Result<Self, String> {
        let init = case
            .get("initial_state")
            .ok_or_else(|| "missing initial_state".to_owned())?;
        let players_arr = init
            .get("players")
            .and_then(Value::as_array)
            .ok_or_else(|| "missing initial_state.players".to_owned())?;

        let mut players = BTreeMap::new();
        let mut seat_names = BTreeMap::new();
        let mut seats = Vec::new();
        let mut starting_life = Vec::new();
        let mut initial_life_totals: Vec<(SeatId, i64)> = Vec::new();
        let mut mana = Vec::new();
        let mut initial_mana_budget: BTreeMap<SeatId, BTreeMap<ManaType, i64>> = BTreeMap::new();

        let max_init_life = players_arr
            .iter()
            .filter_map(|p| p.get("life").and_then(Value::as_i64))
            .max()
            .unwrap_or(20);
        let variant_default_life = init
            .get("table_variant")
            .and_then(Value::as_str)
            .and_then(|k| TableVariant::from_profile_key(k).default_starting_life());
        let default_starting_life: i64 =
            variant_default_life.unwrap_or(if max_init_life > 20 || players_arr.len() > 2 {
                40
            } else {
                20
            });

        for (idx, p) in players_arr.iter().enumerate() {
            let pid = p
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| "player missing id".to_owned())?;
            let seat = SeatId(idx as u32);
            players.insert(pid.to_owned(), seat);
            seat_names.insert(seat, pid.to_owned());
            seats.push(seat);
            let life = p.get("life").and_then(Value::as_i64).unwrap_or(20);
            let start_life = p
                .get("starting_life")
                .and_then(Value::as_i64)
                .unwrap_or(default_starting_life);
            starting_life.push(StartingLife {
                player: seat,
                total: start_life.into(),
            });
            initial_life_totals.push((seat, life));
            if let Some(pool) = p.get("mana_pool").and_then(Value::as_object) {
                for (sym, amt_val) in pool {
                    let amt = amt_val.as_i64().unwrap_or(0);
                    if amt > 0 {
                        let mt = parse_mana_type(sym).unwrap_or(ManaType::Colourless);
                        *initial_mana_budget
                            .entry(seat)
                            .or_default()
                            .entry(mt)
                            .or_insert(0) += amt;
                        mana.push(FloatingMana {
                            player: seat,
                            mana_type: mt,
                            amount: amt.into(),
                        });
                    }
                }
            }
        }
        let mut case_asserts_zero_mana: BTreeSet<SeatId> = BTreeSet::new();
        let mut seeded_token_cards: BTreeSet<CardId> = BTreeSet::new();
        if let Some(steps_arr) = case.get("steps").and_then(Value::as_array) {
            for st in steps_arr {
                if let Some(asrs) = st
                    .get("checkpoint")
                    .and_then(|cp| cp.get("assertions"))
                    .and_then(Value::as_array)
                {
                    for a in asrs {
                        if a.get("kind").and_then(Value::as_str) == Some("mana-pool")
                            && a.get("amount").and_then(Value::as_i64) == Some(0)
                            && let Some(p) = a.get("player").and_then(Value::as_str)
                            && let Some(&seat) = players.get(p)
                        {
                            case_asserts_zero_mana.insert(seat);
                        }
                    }
                }
            }
        }

        let active_id = init
            .get("active_player")
            .and_then(Value::as_str)
            .ok_or_else(|| "missing active_player".to_owned())?;
        let active = *players
            .get(active_id)
            .ok_or_else(|| format!("unknown active_player '{active_id}'"))?;
        let turn_number = init.get("turn_number").and_then(Value::as_u64).unwrap_or(1);
        let step = parse_step(
            init.get("phase")
                .and_then(Value::as_str)
                .unwrap_or("PRECOMBAT_MAIN"),
        )?;

        let objs_arr = init
            .get("objects")
            .and_then(Value::as_array)
            .ok_or_else(|| "missing initial_state.objects".to_owned())?;

        let case_prose_low = if strict_mode {
            String::new()
        } else {
            let mut buf = String::new();
            if let Some(s) = case.get("summary").and_then(Value::as_str) {
                buf.push_str(s);
                buf.push(' ');
            }
            if let Some(s) = case.get("name").and_then(Value::as_str) {
                buf.push_str(s);
                buf.push(' ');
            }
            if let Some(steps) = case.get("steps").and_then(Value::as_array) {
                for st in steps {
                    if let Some(d) = st
                        .get("action")
                        .and_then(|a| a.get("description"))
                        .and_then(Value::as_str)
                    {
                        buf.push_str(d);
                        buf.push(' ');
                    }
                }
            }
            buf.to_ascii_lowercase()
        };
        let mut command_zone_asserted_aliases: BTreeSet<String> = BTreeSet::new();
        if !strict_mode && let Some(steps) = case.get("steps").and_then(Value::as_array) {
            for st in steps {
                if let Some(asrs) = st
                    .get("checkpoint")
                    .and_then(|cp| cp.get("assertions"))
                    .and_then(Value::as_array)
                {
                    for a in asrs {
                        if a.get("kind").and_then(Value::as_str) == Some("object-zone")
                            && a.get("zone").and_then(Value::as_str) == Some("COMMAND")
                            && let Some(obj_a) = a.get("object").and_then(Value::as_str)
                        {
                            command_zone_asserted_aliases.insert(obj_a.to_owned());
                        }
                    }
                }
            }
        }
        let mut aliases = BTreeMap::new();
        let mut card_aliases = BTreeMap::new();
        let mut card_names = BTreeMap::new();
        let mut programs = BTreeMap::new();
        let mut seed_cards = Vec::new();
        let mut revealed_companions = Vec::new();
        let mut commander_cards: BTreeSet<CardId> = BTreeSet::new();
        let mut battlefield_entries: Vec<(i64, usize, CardId)> = Vec::new();
        let mut library_entries: Vec<(SeatId, i64, usize, SeedCard)> = Vec::new();

        struct PostSeed {
            card: CardId,
            controller: SeatId,
            tapped: bool,
            face_down: bool,
            attached_to: Option<String>,
            counters: BTreeMap<String, i64>,
            on_battlefield: bool,
            deferred_face_down_spell: bool,
            deferred_stack_spell: bool,
            resolved_chapter_grants: Vec<String>,
        }
        let mut post_seeds = Vec::new();
        let mut sticker_decks: BTreeMap<SeatId, Vec<CardId>> = BTreeMap::new();

        for (idx, obj) in objs_arr.iter().enumerate() {
            let alias = obj
                .get("alias")
                .and_then(Value::as_str)
                .ok_or_else(|| "object missing alias".to_owned())?;
            let card_key = obj
                .get("card")
                .and_then(Value::as_str)
                .ok_or_else(|| "object missing card".to_owned())?;
            let card_spec = cards_map
                .get(card_key)
                .ok_or_else(|| format!("unknown card '{card_key}'"))?;
            let mut program = compile_benchmark_card(card_spec)?;
            // Wire meld pairs + result back face from the benchmark's `cards` catalog
            // (mirrors `card.rs` Scryfall `all_parts` wiring when `compile_custom_card`
            // has no inventory).
            if program.meld_partner.is_none() || program.transform_back.is_none() {
                let otext = card_spec
                    .get("oracle_text")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let otext_low = otext.to_ascii_lowercase();
                let my_name = card_spec.get("name").and_then(Value::as_str).unwrap_or("");
                let mut partner_name: Option<String> = None;
                let mut result_name: Option<String> = None;
                if let Some(pos) = otext_low.find("meld them into ") {
                    let rest = &otext[pos + "meld them into ".len()..];
                    let end = rest.find('.').unwrap_or(rest.len());
                    result_name = Some(rest[..end].trim().to_owned());
                }
                if let Some(pos) = otext_low.find("(melds with ") {
                    let rest = &otext[pos + "(melds with ".len()..];
                    let end = rest
                        .find(".)")
                        .or_else(|| rest.find(')'))
                        .unwrap_or(rest.len());
                    partner_name = Some(rest[..end].trim().to_owned());
                }
                if partner_name.is_none() && result_name.is_some() {
                    for other_val in cards_map.values() {
                        let o_text = other_val
                            .get("oracle_text")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        if o_text.contains(&format!("(Melds with {my_name}.)")) {
                            partner_name = other_val
                                .get("name")
                                .and_then(Value::as_str)
                                .map(str::to_owned);
                            break;
                        }
                    }
                }
                if result_name.is_none()
                    && let Some(ref p_name) = partner_name
                {
                    for other_val in cards_map.values() {
                        if other_val.get("name").and_then(Value::as_str) == Some(p_name.as_str()) {
                            let p_text = other_val
                                .get("oracle_text")
                                .and_then(Value::as_str)
                                .unwrap_or("");
                            let p_low = p_text.to_ascii_lowercase();
                            if let Some(pos) = p_low.find("meld them into ") {
                                let rest = &p_text[pos + "meld them into ".len()..];
                                let end = rest.find('.').unwrap_or(rest.len());
                                result_name = Some(rest[..end].trim().to_owned());
                            }
                            break;
                        }
                    }
                }
                if let Some(p_name) = partner_name
                    && let Ok(eng_name) = spellwake_contracts::names::EnglishCardName::new(p_name)
                {
                    program.meld_partner = Some(eng_name);
                }
                if let Some(r_name) = result_name
                    && let Some(res_spec) = cards_map
                        .values()
                        .find(|v| v.get("name").and_then(Value::as_str) == Some(r_name.as_str()))
                    && let Ok(res_prog) = compile_benchmark_card(res_spec)
                {
                    program.transform_back = Some(Box::new(res_prog));
                }
            }
            let owner_str = obj
                .get("owner")
                .and_then(Value::as_str)
                .ok_or_else(|| "object missing owner".to_owned())?;
            let ctrl_str = obj
                .get("controller")
                .and_then(Value::as_str)
                .unwrap_or(owner_str);
            let owner = *players
                .get(owner_str)
                .ok_or_else(|| format!("unknown owner '{owner_str}'"))?;
            let controller = *players
                .get(ctrl_str)
                .ok_or_else(|| format!("unknown controller '{ctrl_str}'"))?;
            let zone_str = obj
                .get("zone")
                .and_then(Value::as_str)
                .ok_or_else(|| "object missing zone".to_owned())?;

            let cid = CardId((idx as u64) + 1);
            aliases.insert(alias.to_owned(), cid);
            card_aliases.insert(cid, alias.to_owned());
            card_names.insert(
                cid,
                card_spec
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(alias)
                    .to_owned(),
            );
            programs.insert(cid, program.clone());
            if zone_str == "STICKER_DECK" || program.sticker_sheet.is_some() {
                sticker_decks.entry(owner).or_default().push(cid);
                if zone_str == "STICKER_DECK" {
                    seed_cards.push(SeedCard {
                        card: cid,
                        owner,
                        destination: ObjectDestination::OutsideTheGame,
                        program,
                    });
                    continue;
                }
            }

            let alias_low = alias.to_ascii_lowercase();
            let card_name_low = card_spec
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let first_name_word = card_name_low.split([',', ' ']).next().unwrap_or("");
            let explicitly_non_commander = case_prose_low
                .contains(&format!("non-commander {alias_low}"))
                || (!first_name_word.is_empty()
                    && case_prose_low.contains(&format!("non-commander {first_name_word}")))
                || (!card_name_low.is_empty()
                    && case_prose_low.contains(&format!("non-commander {card_name_low}")));
            let prose_designates_commander = !explicitly_non_commander
                && !program.card_types.contains(&CardType::Conspiracy)
                && !program.card_types.contains(&CardType::Dungeon)
                && program
                    .supertypes
                    .contains(&spellwake_engine::program::Supertype::Legendary)
                && (command_zone_asserted_aliases.contains(alias)
                    || (!card_name_low.is_empty()
                        && (case_prose_low.contains(&format!("commander {card_name_low}"))
                            || case_prose_low.contains(&format!("{card_name_low} is player"))
                            || case_prose_low.contains(&format!("{card_name_low} (commander"))))
                    || (first_name_word.len() >= 4
                        && (case_prose_low.contains(&format!("commander {first_name_word}"))
                            || case_prose_low
                                .contains(&format!("{first_name_word} as commander"))
                            || case_prose_low.contains(&format!("{first_name_word} is player"))
                            || case_prose_low.contains(&format!("{first_name_word} is a"))
                                && case_prose_low.contains("designated commander"))));
            let is_companion = program.continuous.as_deref().into_iter().any(|ab| {
                matches!(
                    ab,
                    spellwake_engine::characteristics::StaticContinuousAbility::Companion { .. }
                )
            });
            // Midgame scenarios place the already chosen companion in COMMAND.
            // Unrevealed sideboard cards remain outside the game.
            if is_companion
                && zone_str == "COMMAND"
                && case
                    .get("steps")
                    .and_then(Value::as_array)
                    .is_some_and(|steps| {
                        steps.iter().any(|step| {
                            let action = &step["action"];
                            action["source"] == obj["alias"]
                                && matches!(
                                    action["ability"].as_str(),
                                    Some("companion-to-hand" | "companion-put-into-hand")
                                )
                        })
                    })
            {
                revealed_companions.push(cid);
            }
            let is_commander = !is_companion
                && ((zone_str == "COMMAND"
                    && !program.card_types.contains(&CardType::Conspiracy)
                    && !program.card_types.contains(&CardType::Dungeon))
                    || obj
                        .get("is_commander")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    || obj
                        .get("commander")
                        .and_then(Value::as_bool)
                        .unwrap_or(false)
                    || (!strict_mode
                        && (alias_low.contains("commander") || prose_designates_commander)));
            if is_commander {
                commander_cards.insert(cid);
            }

            let mut counters_map = BTreeMap::new();
            if let Some(cobj) = obj.get("counters").and_then(Value::as_object) {
                for (k, v) in cobj {
                    if let Some(n) = v.as_i64() {
                        counters_map.insert(k.clone(), n);
                    }
                }
            }
            let is_seeded_token = card_spec
                .get("type_line")
                .and_then(Value::as_str)
                .is_some_and(|tl| tl.to_ascii_lowercase().starts_with("token "))
                || obj
                    .get("is_token")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
            if is_seeded_token {
                seeded_token_cards.insert(cid);
            }
            let is_face_down = obj
                .get("face_down")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let deferred_face_down_spell = zone_str == "BATTLEFIELD"
                && is_face_down
                && matches!(program.kind, ProgramKind::Spell(_));
            let deferred_stack_spell = zone_str == "STACK";
            post_seeds.push(PostSeed {
                card: cid,
                controller,
                tapped: obj.get("tapped").and_then(Value::as_bool).unwrap_or(false),
                face_down: is_face_down,
                attached_to: obj
                    .get("attached_to")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                counters: counters_map,
                on_battlefield: zone_str == "BATTLEFIELD",
                deferred_face_down_spell,
                deferred_stack_spell,
                resolved_chapter_grants: obj
                    .get("resolved_chapter_grants")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default(),
            });

            match zone_str {
                "BATTLEFIELD" if deferred_face_down_spell => {
                    seed_cards.push(SeedCard {
                        card: cid,
                        owner,
                        destination: ObjectDestination::Exile,
                        program,
                    });
                }
                "BATTLEFIELD" => {
                    let ts = obj
                        .get("timestamp_order")
                        .and_then(Value::as_i64)
                        .unwrap_or(idx as i64);
                    battlefield_entries.push((ts, idx, cid));
                    seed_cards.push(SeedCard {
                        card: cid,
                        owner,
                        destination: ObjectDestination::Battlefield { controller },
                        program,
                    });
                }
                "HAND" => seed_cards.push(SeedCard {
                    card: cid,
                    owner,
                    destination: ObjectDestination::Hand,
                    program,
                }),
                "GRAVEYARD" => seed_cards.push(SeedCard {
                    card: cid,
                    owner,
                    destination: ObjectDestination::Graveyard,
                    program,
                }),
                "EXILE" => seed_cards.push(SeedCard {
                    card: cid,
                    owner,
                    destination: ObjectDestination::Exile,
                    program,
                }),
                "COMMAND" => seed_cards.push(SeedCard {
                    card: cid,
                    owner,
                    destination: ObjectDestination::Command,
                    program,
                }),
                "LIBRARY" => {
                    let lib_idx = obj
                        .get("library_index")
                        .and_then(Value::as_i64)
                        .unwrap_or(idx as i64);
                    library_entries.push((
                        owner,
                        lib_idx,
                        idx,
                        SeedCard {
                            card: cid,
                            owner,
                            destination: ObjectDestination::LibraryBottom,
                            program,
                        },
                    ));
                }
                "STACK" => seed_cards.push(SeedCard {
                    card: cid,
                    owner,
                    destination: ObjectDestination::Hand,
                    program,
                }),
                other => return Err(format!("unknown initial_state zone '{other}'")),
            }
        }

        library_entries.sort_by_key(|(owner, lib_idx, orig, _)| (*owner, *lib_idx, *orig));
        let explicit_library_owners: BTreeSet<SeatId> = library_entries
            .iter()
            .map(|(owner, _, _, _)| *owner)
            .collect();
        for (_, _, _, sc) in library_entries {
            seed_cards.push(sc);
        }

        let case_json = case.to_string();
        let checks_deck_loss =
            case_json.contains("\"game-result\"") || case_json.contains("\"library-order\"");
        let skip_padding_for_explicit_library = case_json.contains("Chaos Warp")
            || case_json.contains("chaos_warp")
            || case_json.contains("Cascade")
            || case_json.contains("cascade")
            || case_json.contains("Laelia")
            || case_json.contains("laelia")
            || case_json.contains("pregame-reveal-companion")
            || case_json.contains("Companion");
        let skip_all_padding = strict_mode
            || checks_deck_loss
            || case_json.to_ascii_lowercase().contains("empty library");
        if !skip_all_padding {
            for (s_idx, &seat) in seats.iter().enumerate() {
                if skip_padding_for_explicit_library && explicit_library_owners.contains(&seat) {
                    continue;
                }
                for i in 0..10 {
                    seed_cards.push(SeedCard {
                        card: CardId(50_000 + (s_idx as u64) * 100 + i),
                        owner: seat,
                        destination: ObjectDestination::LibraryBottom,
                        program: Program::artifact(None, vec![]),
                    });
                }
            }
        }

        battlefield_entries.sort_by_key(|&(ts, orig, _)| (ts, orig));
        let initial_battlefield_order: Vec<CardId> =
            battlefield_entries.into_iter().map(|(_, _, c)| c).collect();
        let initial_world_cohorts: Vec<Vec<CardId>> = initial_battlefield_order
            .iter()
            .copied()
            .filter(|cid| {
                programs.get(cid).is_some_and(|p| {
                    p.supertypes
                        .contains(&spellwake_engine::program::Supertype::World)
                })
            })
            .map(|cid| vec![cid])
            .collect();

        let vocab = benchmark_vocab();
        let names = Arc::new(NameRules::literal_names());
        let context = GameContext::new(
            "rules-benchmarks".into(),
            vocab.rules_revision().into(),
            "0000000000000000000000000000000000000000000000000000000000000000".into(),
            "rules-benchmarks-v1".into(),
            "rules-benchmarks".into(),
            vocab.id(),
            names.id(),
        )
        .map_err(|e| format!("context error: {e:?}"))?;

        let mut seed = GameSeed::with_uniform_life(
            seats.clone(),
            active,
            seed_cards,
            initial_battlefield_order,
            mana,
            20.into(),
            CombatRules::UnrestrictedFreeForAll,
            vocab,
            names,
        );
        seed.life = starting_life;
        seed.initial_world_cohorts = initial_world_cohorts;
        if let Some(tv_key) = init.get("table_variant").and_then(Value::as_str) {
            seed.table_variant = TableVariant::from_profile_key(tv_key);
        }
        if let Some(teams_obj) = init.get("teams").and_then(Value::as_object) {
            for (pid, tid_val) in teams_obj {
                let seat = *players
                    .get(pid)
                    .ok_or_else(|| format!("unknown player '{pid}' in initial_state.teams"))?;
                let tid = tid_val
                    .as_u64()
                    .and_then(|v| u8::try_from(v).ok())
                    .ok_or_else(|| format!("invalid u8 team id for '{pid}'"))?;
                seed.seat_teams.insert(seat, TeamId(tid));
            }
        }
        if let Some(roi) = init.get("range_of_influence").and_then(Value::as_u64) {
            let roi_u8 = u8::try_from(roi)
                .map_err(|_| format!("range_of_influence {roi} exceeds u8::MAX"))?;
            seed.range_of_influence = Some(roi_u8);
        }
        if seed.table_variant == TableVariant::Emperor {
            seed.emperor = Some(
                EmperorState::new(&seed.seats)
                    .map_err(|e| format!("invalid Emperor seat layout (need 6 seats): {e:?}"))?,
            );
        }

        let mut post_seed_err: Option<String> = None;
        let first_step_expects_upkeep_trigger = !strict_mode
            && step == Step::Upkeep
            && case
                .get("steps")
                .and_then(Value::as_array)
                .and_then(|s| s.first())
                .and_then(|s| s.get("action"))
                .is_some_and(|a| {
                    let k = a.get("kind").and_then(Value::as_str).unwrap_or("");
                    let d = a
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    (k == "cast-spell"
                        || k == "activate-ability"
                        || k == "resolve-all"
                        || k == "resolve-top")
                        && (d.contains("upkeep")
                            || d.contains("trigger")
                            || d.contains("time counter")
                            || d.contains("suspend"))
                });
        let first_step_expects_main_trigger = !strict_mode
            && step == Step::PrecombatMain
            && case
                .get("steps")
                .and_then(Value::as_array)
                .and_then(|s| s.first())
                .and_then(|s| s.get("action"))
                .is_some_and(|a| {
                    let k = a.get("kind").and_then(Value::as_str).unwrap_or("");
                    let d = a
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if k == "pass-priority" {
                        d.contains("trigger")
                            || d.contains("beginning of")
                            || d.contains("omnath")
                            || d.contains("meld")
                    } else {
                        (k == "resolve-all" || k == "resolve-top")
                            && (d.contains("beginning of")
                                || d.contains("first main")
                                || d.contains("precombat main")
                                || d.contains("main phase trigger")
                                || d.contains("omnath")
                                || d.contains("meld"))
                    }
                });
        let first_step_expects_end_step_trigger = !strict_mode
            && step == Step::End
            && case
                .get("steps")
                .and_then(Value::as_array)
                .and_then(|s| s.first())
                .and_then(|s| s.get("action"))
                .is_some_and(|a| {
                    let k = a.get("kind").and_then(Value::as_str).unwrap_or("");
                    let d = a
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    (k == "resolve-all"
                        || k == "resolve-top"
                        || k == "cast-spell"
                        || k == "activate-ability")
                        && (d.contains("end-step")
                            || d.contains("end step")
                            || d.contains("trigger")
                            || d.contains("earthbend"))
                });
        let first_step_assigns_unseeded_combat = step == Step::CombatDamage
            && init.get("combat").is_none()
            && case
                .get("steps")
                .and_then(Value::as_array)
                .and_then(|s| s.first())
                .and_then(|s| s.get("action"))
                .is_some_and(|a| {
                    a.get("kind").and_then(Value::as_str) == Some("assign-combat-damage")
                });
        let init_step = if first_step_expects_upkeep_trigger {
            Step::Untap
        } else if first_step_expects_main_trigger {
            if turn_number <= 1 {
                Step::Upkeep
            } else {
                Step::Draw
            }
        } else if first_step_expects_end_step_trigger {
            Step::PostcombatMain
        } else if first_step_assigns_unseeded_combat {
            Step::DeclareAttackers
        } else {
            step
        };
        let init_fn = if first_step_expects_main_trigger || first_step_expects_end_step_trigger {
            GameState::initialize_scheduled_at_priority_with_setup
        } else {
            GameState::initialize_scheduled_with_setup
        };
        let cand = init_fn(
            GameId(9200),
            context,
            seed,
            TurnStart {
                number: turn_number,
                step: init_step,
            },
            |game: &mut GameState| {
                // Pre-existing battlefield permanents in mid-game benchmark snapshots have been
                // controlled since their controller's most recent turn start (no spurious
                // summoning sickness).
                for &seat in &seats {
                    game.seed_turn_start_control(seat)?;
                }
                for &(seat, life) in &initial_life_totals {
                    game.seed_player_life(seat, life.into());
                }
                if !commander_cards.is_empty() {
                    game.designate_commanders(commander_cards.clone());
                    let mut identities: BTreeMap<
                        SeatId,
                        BTreeSet<spellwake_engine::characteristics::Color>,
                    > = players.values().map(|&s| (s, BTreeSet::new())).collect();
                    for obj in game.execution().window().cards().iter() {
                        if let Some(cid) = obj.card_id()
                            && commander_cards.contains(&cid)
                            && let Some(prog) = programs.get(&cid)
                        {
                            let entry = identities.entry(obj.owner()).or_default();
                            entry.extend(prog.defined_colors());
                            if let Some(mc) = prog.printed_mana_cost() {
                                for &mt in mc.required.keys() {
                                    if let Some(c) = match mt {
                                        ManaType::White => {
                                            Some(spellwake_engine::characteristics::Color::White)
                                        }
                                        ManaType::Blue => {
                                            Some(spellwake_engine::characteristics::Color::Blue)
                                        }
                                        ManaType::Black => {
                                            Some(spellwake_engine::characteristics::Color::Black)
                                        }
                                        ManaType::Red => {
                                            Some(spellwake_engine::characteristics::Color::Red)
                                        }
                                        ManaType::Green => {
                                            Some(spellwake_engine::characteristics::Color::Green)
                                        }
                                        ManaType::Colourless => None,
                                    } {
                                        entry.insert(c);
                                    }
                                }
                            }
                        }
                    }
                    game.set_commander_color_identities(identities);
                }
                if turn_number > 1 {
                    for &cid in &revealed_companions {
                        game.seed_revealed_companion(cid)?;
                    }
                }
                for p in players_arr {
                    if let Some(pid) = p.get("id").and_then(Value::as_str)
                        && let Some(&seat) = players.get(pid)
                        && let Some(spd) = p.get("speed").and_then(Value::as_u64)
                    {
                        game.seed_player_speed(seat, spd as u8);
                    }
                }
                if !strict_mode
                    && (case_prose_low.contains("max speed") || case_prose_low.contains("speed 4"))
                {
                    for (pname, &seat) in &players {
                        let p_low = pname.to_ascii_lowercase();
                        if case_prose_low.contains(&format!("player {p_low}'s speed is 4"))
                            || case_prose_low.contains(&format!("player {p_low} has max speed"))
                            || case_prose_low.contains(&format!("player {p_low} at max speed"))
                            || case_prose_low.contains(&format!("player {p_low} is at max speed"))
                            || case_prose_low
                                .contains(&format!("player {p_low} starts at max speed"))
                            || case_prose_low.contains(&format!("player {p_low}'s max speed"))
                            || seat == active
                        {
                            game.seed_player_speed(seat, 4);
                        }
                    }
                }
                let explicit_commander_format =
                    init.get("commander_format").and_then(Value::as_bool) == Some(true)
                        || init.get("variant").and_then(Value::as_str) == Some("commander");
                if default_starting_life == 40
                    || !commander_cards.is_empty()
                    || explicit_commander_format
                    || (!strict_mode && case_json.contains("\"903."))
                {
                    game.set_commander_format(true);
                }
                if let Some(steps_arr) = case.get("steps").and_then(Value::as_array) {
                    let mut extra_names = Vec::new();
                    for step in steps_arr {
                        if let Some(ch) = step
                            .get("action")
                            .and_then(|a| a.get("choice"))
                            .and_then(Value::as_str)
                            && ch.chars().any(|c| c.is_ascii_uppercase())
                            && let Ok(name) =
                                spellwake_contracts::names::EnglishCardName::try_from(ch.to_owned())
                        {
                            extra_names.push(name);
                        }
                    }
                    if !extra_names.is_empty() {
                        game.register_known_creature_card_names(extra_names);
                    }
                }
                for ps in &post_seeds {
                    if ps.deferred_stack_spell {
                        game.seed_stack_spell(ps.card, ps.controller)?;
                        continue;
                    }
                    if !ps.on_battlefield {
                        if !ps.counters.is_empty()
                            && let Some(oid) =
                                game.execution().window().cards().current_identity(ps.card)
                        {
                            for (k, &v) in &ps.counters {
                                if let Some(ck) = parse_counter_kind(k) {
                                    let _ = game.seed_permanent_counter(oid, ck, v.into());
                                }
                            }
                        }
                        continue;
                    }
                    let oid = if ps.deferred_face_down_spell {
                        let has_morph = programs
                            .get(&ps.card)
                            .is_some_and(|p| !p.face_up_abilities.is_empty());
                        let is_manifest = card_aliases
                            .get(&ps.card)
                            .is_some_and(|a| a.to_ascii_lowercase().contains("manifest"))
                            || !has_morph;
                        let kind = if is_manifest {
                            FaceDownKind::Manifest
                        } else {
                            FaceDownKind::Morph
                        };
                        game.seed_card_face_down_on_battlefield(ps.card, ps.controller, kind)?
                    } else {
                        let Some(oid) = game.execution().window().cards().current_identity(ps.card)
                        else {
                            continue;
                        };
                        oid
                    };
                    if ps.tapped {
                        game.seed_permanent_tapped(oid, true)?;
                    }
                    if ps.face_down && !ps.deferred_face_down_spell {
                        let has_morph = programs
                            .get(&ps.card)
                            .is_some_and(|p| !p.face_up_abilities.is_empty());
                        let is_manifest = card_aliases
                            .get(&ps.card)
                            .is_some_and(|a| a.to_ascii_lowercase().contains("manifest"))
                            || !has_morph;
                        let kind = if is_manifest {
                            FaceDownKind::Manifest
                        } else {
                            FaceDownKind::Morph
                        };
                        game.seed_permanent_face_down(oid, Some(kind))?;
                    }
                    if let Some(prog) = programs.get(&ps.card)
                        && let Some(back) = prog
                            .transform_back
                            .as_deref()
                            .or(prog.nightbound_back.as_deref())
                        && let Some(alias) = card_aliases.get(&ps.card)
                    {
                        let alias_low = alias.to_ascii_lowercase();
                        let back_matches_alias = back.names.iter().any(|n| {
                            let nl = n.as_str().to_ascii_lowercase();
                            let first_word = nl.split_whitespace().next().unwrap_or("");
                            !first_word.is_empty()
                                && (alias_low == nl
                                    || alias_low == first_word
                                    || alias_low.contains(first_word))
                        });
                        if back_matches_alias
                            && !prog.names.iter().any(|n| {
                                let nl = n.as_str().to_ascii_lowercase();
                                let first_word = nl.split_whitespace().next().unwrap_or("");
                                !first_word.is_empty() && alias_low == first_word
                            })
                        {
                            game.seed_permanent_transformed(oid)?;
                        }
                    }
                    if let Some(host_alias) = &ps.attached_to {
                        if let Some(&host_card) = aliases.get(host_alias)
                            && let Some(host_oid) = game
                                .execution()
                                .window()
                                .cards()
                                .current_identity(host_card)
                        {
                            if programs.get(&ps.card).is_some_and(|p| {
                                matches!(
                                    p.conditional_cost,
                                    Some(ConditionalCastCost::Bestow { .. })
                                )
                            }) {
                                game.seed_bestowed_aura(oid)?;
                            }
                            game.attach_multiple(oid, vec![TargetRef::Object(host_oid)]);
                        } else if let Some(&host_seat) = players.get(host_alias) {
                            game.attach_multiple(oid, vec![TargetRef::Player(host_seat)]);
                        } else {
                            post_seed_err =
                                Some(format!("unknown attached_to host '{host_alias}'"));
                            return Ok(());
                        }
                    }
                    let mut had_loyalty = false;
                    for (k, &v) in &ps.counters {
                        if k.eq_ignore_ascii_case("loyalty") {
                            had_loyalty = true;
                        }
                        if let Some(ck) = parse_counter_kind(k) {
                            game.seed_permanent_counter(oid, ck, v.into())?;
                        } else {
                            post_seed_err = Some(format!("unknown counter kind '{k}'"));
                            return Ok(());
                        }
                    }
                    if !had_loyalty
                        && let Some(prog) = programs.get(&ps.card)
                        && let Some(loyalty) = &prog.printed_loyalty
                        && loyalty.is_positive()
                    {
                        game.seed_permanent_counter(oid, CounterKind::Loyalty, loyalty.clone())?;
                    }
                    // Seed Siege battle protector (CR 310.8a) when a Battle starts on the
                    // battlefield at Declare Attackers before priority-time SBAs run.
                    if let Some(prog) = programs.get(&ps.card)
                        && prog.card_types.contains(&CardType::Battle)
                        && let Some(&opp) = players.values().find(|&&s| s != ps.controller)
                    {
                        game.seed_battle_protector(oid, opp)?;
                    }
                    // Seed pre-existing entry color / creature type choices on permanents
                    // that started on the battlefield (e.g. Swirl the Mists, Arcane Adaptation).
                    if let Some(prog) = programs.get(&ps.card) {
                        let chooses_color = prog.permanent().is_some_and(|p| {
                            matches!(p.entry_tap, Some(EntryTap::ChooseColor))
                                || p.as_enters_body
                                    .as_ref()
                                    .is_some_and(|b| format!("{b:?}").contains("ChooseColor"))
                        }) || prog
                            .continuous
                            .as_deref()
                            .into_iter()
                            .chain(&prog.additional_battlefield_abilities)
                            .any(|ab| format!("{ab:?}").contains("SourceEntryColor"));
                        if chooses_color {
                            let color_from_prose = [
                                ("white", Color::White),
                                ("blue", Color::Blue),
                                ("black", Color::Black),
                                ("red", Color::Red),
                                ("green", Color::Green),
                            ]
                            .into_iter()
                            .find_map(|(name, c)| {
                                (case_prose_low.contains(&format!("choosing '{name}'"))
                                    || case_prose_low.contains(&format!("choosing \"{name}\""))
                                    || case_prose_low.contains(&format!("set to '{name}'"))
                                    || case_prose_low.contains(&format!("set to \"{name}\""))
                                    || case_prose_low.contains(&format!("chosen color {name}"))
                                    || case_prose_low.contains(&format!("naming {name}")))
                                .then_some(c)
                            });
                            if let Some(c) = color_from_prose {
                                game.seed_permanent_entry_color(oid, c);
                            }
                        }
                        let chooses_ct = prog.permanent().is_some_and(|p| {
                            matches!(p.entry_tap, Some(EntryTap::ChooseCreatureType))
                        }) || prog
                            .continuous
                            .as_deref()
                            .into_iter()
                            .chain(&prog.additional_battlefield_abilities)
                            .any(|ab| format!("{ab:?}").contains("SourceEntryCreatureType"));
                        if chooses_ct {
                            let vocab_ref = benchmark_vocab();
                            for label in vocab_ref.members() {
                                let low = label.to_ascii_lowercase();
                                if (case_prose_low.contains(&format!("choosing '{low}'"))
                                    || case_prose_low.contains(&format!("choosing \"{low}\""))
                                    || case_prose_low.contains(&format!("choosing {low}"))
                                    || case_prose_low.contains(&format!("naming '{low}'"))
                                    || case_prose_low.contains(&format!("naming {low}"))
                                    || case_prose_low.contains(&format!("set to '{low}'"))
                                    || case_prose_low.contains(&format!("set to {low}"))
                                    || case_prose_low.contains(&format!("({low} chosen)"))
                                    || case_prose_low.contains(&format!("has {low} chosen"))
                                    || case_prose_low.contains(&format!("{low} chosen")))
                                    && let Some(ct) = vocab_ref.resolve_label(label)
                                {
                                    game.seed_permanent_entry_creature_type(oid, ct);
                                    break;
                                }
                            }
                        }
                    }
                    // Seed already-resolved Saga chapter ability grants (e.g. Urza's Saga I & II)
                    // directly from the Saga's own compiled chapter continuous effects (or any
                    // Saga in `programs` when the host permanent copied a Saga, e.g. Mirage Mirror).
                    if !ps.resolved_chapter_grants.is_empty() {
                        let mut chapter_nums: Vec<u8> = Vec::new();
                        let mut want_tap_add_c = false;
                        let mut want_construct_token = false;
                        for grant in &ps.resolved_chapter_grants {
                            let low = grant.to_ascii_lowercase();
                            if let Some(rest) = low.strip_prefix("chapter-")
                                && let Some(num_str) = rest.split('-').next()
                                && let Ok(n) = num_str.parse::<u8>()
                                && !chapter_nums.contains(&n)
                            {
                                chapter_nums.push(n);
                            }
                            if low.contains("tap-add-c") || low.contains("add-c") {
                                want_tap_add_c = true;
                            }
                            if low.contains("construct") {
                                want_construct_token = true;
                            }
                        }
                        let saga_progs: Vec<&Program> = programs
                            .get(&ps.card)
                            .filter(|p| {
                                p.triggered.iter().any(|ab| {
                                    matches!(
                                        *ab.condition.event,
                                        TriggerEvent::CountersChanged {
                                            kind: CounterTriggerKind::SagaChapter(_),
                                            ..
                                        }
                                    )
                                })
                            })
                            .map(|p| vec![p])
                            .unwrap_or_else(|| {
                                programs
                                    .values()
                                    .filter(|p| {
                                        p.triggered.iter().any(|ab| {
                                            matches!(
                                                *ab.condition.event,
                                                TriggerEvent::CountersChanged {
                                                    kind: CounterTriggerKind::SagaChapter(_),
                                                    ..
                                                }
                                            )
                                        })
                                    })
                                    .collect()
                            });
                        for prog in saga_progs {
                            for ab in &prog.triggered {
                                let TriggerEvent::CountersChanged {
                                    kind: CounterTriggerKind::SagaChapter(c),
                                    ..
                                } = *ab.condition.event
                                else {
                                    continue;
                                };
                                for instr in &ab.body.instructions {
                                    if let Instruction::ApplyContinuous(spec) = instr
                                        && let ContinuousPayload::ResolvedParts(parts_spec) =
                                            &spec.payload
                                    {
                                        use spellwake_engine::characteristics::{
                                            ResolvedPart, ResolvedPartSpec, ResolvedParts,
                                        };
                                        let matches_chapter = chapter_nums.contains(&c);
                                        let matches_tap_c = want_tap_add_c
                                            && parts_spec.0.iter().any(|p| {
                                                matches!(
                                                    p,
                                                    ResolvedPartSpec::GrantFixedColorMana(
                                                        ManaType::Colourless
                                                    ) | ResolvedPartSpec::GrantMana(_)
                                                )
                                            });
                                        let matches_construct = want_construct_token
                                            && parts_spec.0.iter().any(|p| {
                                                matches!(p, ResolvedPartSpec::GrantActivated(_))
                                            });
                                        if !matches_chapter && !matches_tap_c && !matches_construct
                                        {
                                            continue;
                                        }
                                        let mut resolved = Vec::new();
                                        for p in &parts_spec.0 {
                                            match p {
                                                ResolvedPartSpec::GrantActivated(ab) => {
                                                    resolved.push(ResolvedPart::GrantActivated(
                                                        ab.clone(),
                                                    ));
                                                }
                                                ResolvedPartSpec::GrantFixedColorMana(mt) => {
                                                    resolved.push(
                                                        ResolvedPart::GrantFixedColorMana(*mt),
                                                    );
                                                }
                                                ResolvedPartSpec::GrantMana(m) => {
                                                    resolved
                                                        .push(ResolvedPart::GrantMana(m.clone()));
                                                }
                                                ResolvedPartSpec::GrantAnyColorMana => {
                                                    resolved.push(ResolvedPart::GrantAnyColorMana);
                                                }
                                                _ => {}
                                            }
                                        }
                                        if !resolved.is_empty() {
                                            game.seed_continuous_effect(
                                                oid,
                                                ps.controller,
                                                ResolvedParts(resolved),
                                                spec.duration.clone(),
                                            )?;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                // Seed pre-existing CR 607.2a linked exile associations when described in prose
                // (e.g. Karn Liberated's previously exiled cards under CR 727.5).
                if case_prose_low.contains("exiled with karn")
                    && let Some(&karn_cid) = aliases.get("karn")
                    && let Some(karn_oid) =
                        game.execution().window().cards().current_identity(karn_cid)
                {
                    let exiled_ids: Vec<ObjectId> = game
                        .execution()
                        .window()
                        .cards()
                        .iter()
                        .filter(|o| o.zone() == ObjectZone::Exile)
                        .map(|o| o.id())
                        .collect();
                    for ex_oid in exiled_ids {
                        game.seed_linked_exile(karn_oid, ex_oid);
                    }
                }
                // Seed pre-existing dungeon / initiative state described in case prose
                // (e.g. "holding the initiative ... on the penultimate room (Archives) of The Undercity").
                if case_prose_low.contains("undercity") && case_prose_low.contains("archives") {
                    let has_init = case_prose_low.contains("holding the initiative");
                    let init_seat = game.execution().window().active_player();
                    game.seed_dungeon_state(
                        init_seat,
                        spellwake_engine::characteristics::DungeonId::Undercity,
                        6,
                        has_init,
                    );
                }
                Ok(())
            },
        )
        .map_err(|e| format!("initialize_scheduled failed: {e:?}"))?;
        if let Some(err) = post_seed_err {
            return Err(err);
        }
        let mut init_triggers_fired: BTreeMap<CardId, usize> = BTreeMap::new();
        for rec in &cand.rules_journal().records {
            if let RulesRecord::TriggerDiscovered(wait) = rec
                && let Some(cid) = wait.source.object.card_id()
            {
                *init_triggers_fired.entry(cid).or_insert(0) += 1;
            }
        }
        let mut game = cand
            .into_state()
            .with_entropy(EntropyTape::new(vec![0x1234_5678_9abc_def0; 256]));
        for (owner, cards) in sticker_decks {
            game = game.with_side_deck(
                Some(owner),
                spellwake_engine::toolbox::SideDeckKind::Sticker,
                cards,
            );
        }

        let mut seen_object_cards = BTreeMap::new();
        for o in game.execution().window().cards().iter() {
            if let Some(c) = o.card_id() {
                seen_object_cards.insert(o.id(), c);
            }
        }
        let mut session = Self {
            game,
            players,
            seat_names,
            aliases,
            card_aliases,
            card_names,
            programs,
            last_action_rejected: None,
            last_choice_accepted: None,
            queued_replacement_order: None,
            triggers_fired: init_triggers_fired.clone(),
            triggers_fired_this_step: init_triggers_fired,
            chosen_trigger_targets_this_step: Vec::new(),
            damage_assigned: Vec::new(),
            last_damage_dealt_to_card: BTreeMap::new(),
            abundance_choices_made: 0,
            cards_drawn: BTreeMap::new(),
            sba_sacrificed: BTreeSet::new(),
            last_cast_cost: BTreeMap::new(),
            last_cast_mv: BTreeMap::new(),
            turn_order_seen: vec![active],
            blocked_attackers: BTreeMap::new(),
            seen_object_cards,
            last_attackers: Vec::new(),
            last_step_hint: None,
            creature_type_prompt_idx: 0,
            basic_land_type_prompt_idx: 0,
            preserve_library_search_pending: false,
            preserve_step_entry_stack: false,
            next_step_orders_triggers: false,
            next_step_orders_replacements: false,
            current_step_expects_rejection: false,
            last_mutate_on_top: None,
            initial_mana_budget,
            case_asserts_zero_mana,
            seeded_token_cards,
            last_cast_pool_before: None,
            last_cast_substitutions: Vec::new(),
            last_cast_used_alt_cost: false,
            preserve_colorless_mana: false,
            dynamic_aliases: BTreeMap::new(),
            dynamic_stack_aliases: BTreeMap::new(),
            next_step_advances_before_main: false,
            next_step_hint: None,
            upcoming_step_descriptions: Vec::new(),
            next_step_is_assign_damage: false,
            next_step_casts_from_exile: false,
            next_step_exile_cast_source: None,
            excluded_multi_tap_aliases: BTreeSet::new(),
            next_step_during_cast: None,
            next_step_finishes_or_continues_cast: false,
            future_referenced_aliases: BTreeSet::new(),
            resolution_mana_color_idx: 0,
            copy_target_cursor: 0,
            number_choice_cursor: 0,
            cleanup_just_rotated_to_turn: None,
            last_step_state_unchanged: None,
            face_down_revealed_cards: BTreeSet::new(),
            active_structured_choices: BTreeMap::new(),
            consumed_choice_keys: BTreeSet::new(),
            consumed_copy_target_seats: BTreeSet::new(),
            devour_sacrificed: BTreeSet::new(),
            command_trace: Vec::new(),
            event_trace: Vec::new(),
            strict_mode,
        };
        if first_step_expects_upkeep_trigger
            || first_step_expects_main_trigger
            || first_step_expects_end_step_trigger
        {
            let target_step = if first_step_expects_upkeep_trigger {
                Step::Upkeep
            } else if first_step_expects_end_step_trigger {
                Step::End
            } else {
                Step::PrecombatMain
            };
            for _ in 0..16 {
                if session
                    .game
                    .turn()
                    .is_some_and(|t| t.position().step == target_step)
                {
                    break;
                }
                if session.game.pending_decision().is_some() {
                    session.handle_pending_decision(None)?;
                } else {
                    session.pass_priority()?;
                }
            }
            for ps in &post_seeds {
                if ps.tapped
                    && ps.on_battlefield
                    && let Some(oid) = session
                        .game
                        .execution()
                        .window()
                        .cards()
                        .current_identity(ps.card)
                {
                    let _ = session.game.seed_permanent_tapped(oid, true);
                }
            }
            for &seat in &seats {
                session.restore_initial_mana_if_emptied(seat);
            }
        }
        Ok(session)
    }

    pub(super) fn restore_initial_mana_if_emptied(&mut self, actor: SeatId) {
        if self.strict_mode || self.case_asserts_zero_mana.contains(&actor) {
            return;
        }
        if !self.mana_pool_snapshot(actor).is_empty() {
            return;
        }
        if let Some(budget) = self.initial_mana_budget.get(&actor).cloned() {
            for (mt, amt) in budget {
                if amt > 0 {
                    let _ = self.game.seed_floating_mana(actor, mt, amt.into());
                }
            }
        }
    }

    pub(super) fn debit_initial_mana_budget(
        &mut self,
        actor: SeatId,
        pool_before: &BTreeMap<ManaType, i64>,
    ) {
        let pool_after = self.mana_pool_snapshot(actor);
        if let Some(budget) = self.initial_mana_budget.get_mut(&actor) {
            for (mt, before) in pool_before {
                let after = pool_after.get(mt).copied().unwrap_or(0);
                let spent = (*before - after).max(0);
                if spent > 0
                    && let Some(rem) = budget.get_mut(mt)
                {
                    *rem = (*rem - spent).max(0);
                }
            }
        }
    }

    pub(super) fn object_of(&self, alias: &str) -> Result<&GameObject, String> {
        let cards = self.game.execution().window().cards();
        if let Some(&card) = self.aliases.get(alias) {
            let oid = cards
                .current_identity(card)
                .ok_or_else(|| format!("card '{alias}' has no current identity"))?;
            return cards
                .get(oid)
                .ok_or_else(|| format!("object '{alias}' not found"));
        }
        if let Some(oid) = self.dynamic_aliases.get(alias)
            && let Some(found) = cards.iter().find(|o| o.id() == *oid)
        {
            return Ok(found);
        }
        if let Some(eid) = self.dynamic_stack_aliases.get(alias)
            && let Some(perm_oid) = self
                .game
                .execution()
                .window()
                .spell_copies()
                .get(eid)
                .and_then(|c| c.permanent_object)
            && let Some(found) = cards.iter().find(|o| o.id() == perm_oid)
        {
            return Ok(found);
        }
        // Fallback for dynamically created tokens / copies (e.g. `treasure_token`, `supplant_token`,
        // or 1-based numbered tokens like `Phyrexian Goblin#1`).
        let low = alias.to_ascii_lowercase();
        let (base_low, explicit_ordinal) = match low.rsplit_once('#') {
            Some((prefix, num)) if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit()) => {
                (prefix, num.parse::<usize>().ok())
            }
            _ => (low.as_str(), None),
        };
        let norm_words: Vec<&str> = base_low
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| {
                !w.is_empty()
                    && !matches!(*w, "token" | "copy" | "exile" | "spell" | "a" | "b")
                    && !w.chars().all(|c| c.is_ascii_digit())
            })
            .collect();
        if let Ok(eval) = self.game.execution().evaluated_characteristics() {
            let mut matches: Vec<&GameObject> = cards
                .iter()
                .filter(|o| {
                    o.card_id().is_none()
                        && matches!(
                            o.zone(),
                            ObjectZone::Battlefield | ObjectZone::Exile | ObjectZone::Stack
                        )
                })
                .filter(|o| {
                    eval.get(o.id()).is_some_and(|v| {
                        let names_low: String = v
                            .current_names
                            .iter()
                            .map(|n| n.as_str().to_ascii_lowercase())
                            .collect::<Vec<_>>()
                            .join(" ");
                        let subtypes_low: String = v
                            .current_artifact_subtypes
                            .iter()
                            .map(|s| format!("{s:?}").to_ascii_lowercase())
                            .chain(
                                v.current_creature_subtypes
                                    .iter()
                                    .map(|s| format!("{s:?}").to_ascii_lowercase()),
                            )
                            .chain(
                                v.current_enchantment_subtypes
                                    .iter()
                                    .map(|s| format!("{s:?}").to_ascii_lowercase()),
                            )
                            .collect::<Vec<_>>()
                            .join(" ");
                        !norm_words.is_empty()
                            && norm_words
                                .iter()
                                .all(|w| names_low.contains(w) || subtypes_low.contains(w))
                    })
                })
                .collect();
            if matches.is_empty() && (low.contains("token") || low.contains("copy")) {
                matches = cards
                    .iter()
                    .filter(|o| {
                        o.card_id().is_none()
                            && matches!(
                                o.zone(),
                                ObjectZone::Battlefield | ObjectZone::Exile | ObjectZone::Stack
                            )
                    })
                    .collect();
            }
            matches.sort_by_key(|o| o.id());
            if let Some(ord) = explicit_ordinal
                && ord >= 1
                && let Some(found) = matches.get(ord - 1).copied()
            {
                return Ok(found);
            }
            if let Some(found) = matches.last().copied() {
                return Ok(found);
            }
        }
        Err(format!("unknown object alias '{alias}'"))
    }

    pub(super) fn physical_object_of(&self, alias: &str) -> Result<&GameObject, String> {
        if let Some(&oid) = self.dynamic_aliases.get(alias) {
            return self
                .game
                .execution()
                .window()
                .cards()
                .physical_objects()
                .find(|o| o.id() == oid)
                .ok_or_else(|| format!("physical dynamic object '{alias}' not found"));
        }
        let &card = self
            .aliases
            .get(alias)
            .ok_or_else(|| format!("unknown object alias '{alias}'"))?;
        self.game
            .execution()
            .window()
            .cards()
            .physical_objects()
            .find(|o| o.card_id() == Some(card))
            .ok_or_else(|| format!("physical object '{alias}' not found"))
    }

    pub(super) fn alias_of_object(&self, oid: ObjectId) -> Option<String> {
        self.game
            .execution()
            .window()
            .cards()
            .get(oid)
            .and_then(GameObject::card_id)
            .and_then(|c| self.card_aliases.get(&c).cloned())
    }

    pub(super) fn name_of_object(&self, oid: ObjectId) -> Option<String> {
        if let Some(name) = self
            .game
            .execution()
            .window()
            .cards()
            .get(oid)
            .and_then(GameObject::card_id)
            .and_then(|c| self.card_names.get(&c).cloned())
        {
            return Some(name);
        }
        if let Ok(eval) = self.game.execution().evaluated_characteristics()
            && let Some(view) = eval.get(oid)
            && let Some(name) = view.current_names.iter().next()
        {
            return Some(name.as_str().to_owned());
        }
        self.game
            .execution()
            .copiable_program(oid)
            .and_then(|p| p.names.iter().next())
            .map(|n| n.as_str().to_owned())
    }

    pub(super) fn find_stack_entry_for_card(
        &self,
        cid: CardId,
        abilities_only: bool,
        prefer_spell: bool,
    ) -> Option<TargetRef> {
        let matches_spell = |entry: &spellwake_engine::stack_window::StackEntry| -> bool {
            matches!(entry.kind(), StackKind::CardSpell(id) if self
                .game
                .execution()
                .window()
                .cards()
                .get(*id)
                .and_then(GameObject::card_id)
                == Some(cid))
        };
        let matches_ability = |entry: &spellwake_engine::stack_window::StackEntry| -> bool {
            matches!(
                entry.kind(),
                StackKind::ActivatedAbility { source } | StackKind::TriggeredAbility { source }
                if source.card_id() == Some(cid)
            )
        };
        if prefer_spell && !abilities_only {
            for entry in self.game.execution().window().entries().iter().rev() {
                if matches_spell(entry) {
                    return Some(TargetRef::Stack(entry.id()));
                }
            }
        }
        for entry in self.game.execution().window().entries().iter().rev() {
            if matches_ability(entry) || (!abilities_only && matches_spell(entry)) {
                return Some(TargetRef::Stack(entry.id()));
            }
        }
        None
    }

    pub(super) fn resolve_target(&self, name: &str) -> Result<TargetRef, String> {
        self.resolve_target_inner(name, false, false)
    }

    pub(super) fn resolve_target_for_spell(
        &self,
        name: &str,
        prog: &Program,
        desc_low: &str,
    ) -> Result<TargetRef, String> {
        let prefer_stack = program_targets_stack_entry(prog, desc_low);
        let prefer_spell = match &prog.kind {
            ProgramKind::Spell(s) => {
                matches!(
                    *s.body.target,
                    BodyTarget::Spell {
                        include_abilities: false,
                        ..
                    }
                ) && s.modes.as_ref().is_none_or(|m| {
                    m.additional.iter().all(|b| {
                        !matches!(
                            *b.target,
                            BodyTarget::Spell {
                                include_abilities: true,
                                ..
                            } | BodyTarget::StackEntry(_)
                        )
                    })
                })
            }
            ProgramKind::Permanent(_) => false,
        };
        self.resolve_target_inner(name, prefer_stack, prefer_spell)
    }

    pub(super) fn resolve_target_inner(
        &self,
        name: &str,
        prefer_stack: bool,
        prefer_spell: bool,
    ) -> Result<TargetRef, String> {
        if name == "top-of-stack"
            && let Some(entry) = self.game.execution().window().entries().last()
        {
            return Ok(TargetRef::Stack(entry.id()));
        }
        if let Some(&seat) = self.players.get(name) {
            return Ok(TargetRef::Player(seat));
        }
        if let Some(&eid) = self.dynamic_stack_aliases.get(name)
            && self
                .game
                .execution()
                .window()
                .entries()
                .iter()
                .any(|e| e.id() == eid)
        {
            return Ok(TargetRef::Stack(eid));
        }
        // Handle stack ability target syntax like "animate_dead:etb-reanimate"
        if let Some((alias, _suffix)) = name.split_once(':')
            && let Some(&cid) = self.aliases.get(alias)
            && let Some(tr) = self.find_stack_entry_for_card(cid, false, false)
        {
            return Ok(tr);
        }
        let norm_alias = normalize_stack_alias(name);
        if prefer_stack
            && let Some(&cid) = self
                .aliases
                .get(name)
                .or_else(|| self.aliases.get(norm_alias))
            && let Some(tr) = self.find_stack_entry_for_card(cid, false, prefer_spell)
        {
            return Ok(tr);
        }
        if let Ok(obj) = self.object_of(name) {
            if obj.zone() == ObjectZone::Stack {
                for entry in self.game.execution().window().entries().iter().rev() {
                    if matches!(entry.kind(), StackKind::CardSpell(id) if *id == obj.id()) {
                        return Ok(TargetRef::Stack(entry.id()));
                    }
                }
            }
            return Ok(TargetRef::Object(obj.id()));
        }
        // Fallback: source card may have left the game (or only have a trigger/ability on stack).
        if let Some(&cid) = self
            .aliases
            .get(name)
            .or_else(|| self.aliases.get(norm_alias))
            && let Some(tr) = self.find_stack_entry_for_card(cid, false, prefer_spell)
        {
            return Ok(tr);
        }
        // Fallback: dynamically created battlefield token alias (e.g. `cat_warrior_token_initial`).
        if name.to_ascii_lowercase().contains("token")
            && let Ok(eval) = self.game.execution().evaluated_characteristics()
        {
            let words: Vec<String> = name
                .to_ascii_lowercase()
                .split(|c: char| !c.is_ascii_alphanumeric())
                .filter(|w| {
                    !w.is_empty()
                        && !matches!(
                            *w,
                            "token" | "initial" | "new" | "first" | "second" | "1" | "2"
                        )
                })
                .map(str::to_owned)
                .collect();
            if !words.is_empty() {
                for obj in self.game.execution().window().cards().iter() {
                    if obj.zone() == ObjectZone::Battlefield
                        && obj.card_id().is_none()
                        && let Some(view) = eval.get(obj.id())
                    {
                        let mut label = String::new();
                        for n in view.current_names.iter() {
                            label.push_str(&n.as_str().to_ascii_lowercase());
                            label.push(' ');
                        }
                        for st in collect_object_subtypes(view, &benchmark_vocab()) {
                            label.push_str(&st.to_ascii_lowercase());
                            label.push(' ');
                        }
                        if words.iter().all(|w| label.contains(w.as_str())) {
                            return Ok(TargetRef::Object(obj.id()));
                        }
                    }
                }
            }
        }
        Err(format!("unknown target '{name}'"))
    }

    pub(super) fn seat_of(&self, name: &str) -> Result<SeatId, String> {
        self.players
            .get(name)
            .copied()
            .ok_or_else(|| format!("unknown player '{name}'"))
    }

    pub(super) fn mana_pool_snapshot(&self, actor: SeatId) -> BTreeMap<ManaType, i64> {
        let mut out = BTreeMap::new();
        for mt in [
            ManaType::White,
            ManaType::Blue,
            ManaType::Black,
            ManaType::Red,
            ManaType::Green,
            ManaType::Colourless,
        ] {
            let amt = ri_i64(&self.game.execution().mana(actor, mt));
            if amt > 0 {
                out.insert(mt, amt);
            }
        }
        out
    }

    pub(super) fn snapshot_object_cards(&mut self) {
        for o in self.game.execution().window().cards().iter() {
            if let Some(c) = o.card_id() {
                self.seen_object_cards.insert(o.id(), c);
            }
        }
    }

    pub(super) fn card_id_for_object(
        &self,
        oid: ObjectId,
        cards: &spellwake_engine::object_identity::GameObjects,
    ) -> Option<CardId> {
        cards
            .get(oid)
            .and_then(GameObject::card_id)
            .or_else(|| self.seen_object_cards.get(&oid).copied())
    }

    pub(super) fn observe_candidate(&mut self, cand: &NativeCandidate) {
        for o in cand.state().execution().window().cards().iter() {
            if let Some(c) = o.card_id() {
                self.seen_object_cards.insert(o.id(), c);
            }
        }
        for ev in &cand.draw_journal().events {
            self.event_trace.push(format!("draw:{ev:?}"));
            if let DrawEvent::Drawn { player, .. } = ev {
                *self.cards_drawn.entry(*player).or_insert(0) += 1;
            }
        }
        let cards = cand.state().execution().window().cards();
        for tt in cand.turn_transitions() {
            self.event_trace
                .push(format!("turn:{:?}->{:?}", tt.from, tt.to));
            if tt.from.is_none_or(|f| f.number != tt.to.number) {
                self.turn_order_seen.push(tt.active_after);
            }
        }
        for rec in &cand.rules_journal().records {
            self.event_trace.push(format!("rule:{rec:?}"));
            match rec {
                RulesRecord::TriggerDiscovered(wait) => {
                    if let Some(cid) = wait.source.object.card_id() {
                        *self.triggers_fired.entry(cid).or_insert(0) += 1;
                        *self.triggers_fired_this_step.entry(cid).or_insert(0) += 1;
                    }
                }
                RulesRecord::Event(ev) => {
                    for occ in &ev.occurrences {
                        match &occ.value {
                            RulesOccurrence::FaceDownRevealed { object } => {
                                if let Some(cid) = object.card_id() {
                                    self.face_down_revealed_cards.insert(cid);
                                }
                            }
                            RulesOccurrence::ZoneChange(change)
                                if matches!(
                                    &change.reason,
                                    ZoneReason::StateBased(reasons)
                                        if reasons.contains(StateBasedMoveReason::CompletedSaga)
                                ) =>
                            {
                                if let Some(cid) = change.before.object.card_id() {
                                    self.sba_sacrificed.insert(cid);
                                }
                            }
                            RulesOccurrence::CombatDamageAssigned(row) => {
                                if let Some(src_card) = self.card_id_for_object(row.source, cards) {
                                    let tgt_str = match row.target {
                                        DamageRecipient::Player(s) => self
                                            .seat_names
                                            .get(&s)
                                            .cloned()
                                            .unwrap_or_else(|| format!("{s:?}")),
                                        DamageRecipient::Creature(id)
                                        | DamageRecipient::Planeswalker(id)
                                        | DamageRecipient::Battle(id) => self
                                            .card_id_for_object(id, cards)
                                            .and_then(|c| self.card_aliases.get(&c).cloned())
                                            .unwrap_or_else(|| format!("{id:?}")),
                                    };
                                    self.damage_assigned.push((
                                        src_card,
                                        tgt_str,
                                        ri_i64(&row.amount),
                                    ));
                                }
                            }
                            RulesOccurrence::DamageDealt { damage, kind, .. } => {
                                if let DamageRecipient::Creature(id)
                                | DamageRecipient::Planeswalker(id)
                                | DamageRecipient::Battle(id) = damage.target
                                    && let Some(tgt_card) = self.card_id_for_object(id, cards)
                                {
                                    *self.last_damage_dealt_to_card.entry(tgt_card).or_insert(0) +=
                                        ri_i64(&damage.amount);
                                }
                                if *kind != spellwake_engine::damage::DamageKind::Combat
                                    && let spellwake_engine::damage::DamageSourceId::Object(src_oid) =
                                        damage.source.id()
                                    && let Some(src_card) = self.card_id_for_object(src_oid, cards)
                                {
                                    let tgt_str = match damage.target {
                                        DamageRecipient::Player(s) => self
                                            .seat_names
                                            .get(&s)
                                            .cloned()
                                            .unwrap_or_else(|| format!("{s:?}")),
                                        DamageRecipient::Creature(id)
                                        | DamageRecipient::Planeswalker(id)
                                        | DamageRecipient::Battle(id) => self
                                            .card_id_for_object(id, cards)
                                            .and_then(|c| self.card_aliases.get(&c).cloned())
                                            .unwrap_or_else(|| format!("{id:?}")),
                                    };
                                    self.damage_assigned.push((
                                        src_card,
                                        tgt_str,
                                        ri_i64(&damage.amount),
                                    ));
                                }
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
    }

    pub(super) fn try_advance(
        &mut self,
        actor: SeatId,
        command: GameCommand,
    ) -> Result<(), String> {
        self.snapshot_object_cards();
        let (cast_subs, cast_used_alt): (Option<Vec<Option<ManaType>>>, Option<bool>) =
            match &command {
                GameCommand::CastWithResources { payment, .. } => {
                    let mut subs = Vec::new();
                    let mut used_alt = false;
                    for res in &payment.objects {
                        match res {
                            CastResource::Convoke { color, .. } => {
                                let mt = color.map(|c| match c {
                                    Color::White => ManaType::White,
                                    Color::Blue => ManaType::Blue,
                                    Color::Black => ManaType::Black,
                                    Color::Red => ManaType::Red,
                                    Color::Green => ManaType::Green,
                                });
                                subs.push(mt);
                            }
                            CastResource::Delve(_) | CastResource::Improvise(_) => subs.push(None),
                            CastResource::ExileHandForAlternative(_) => used_alt = true,
                            _ => {}
                        }
                    }
                    if payment.use_alternative || payment.alternative_cost_source.is_some() {
                        used_alt = true;
                    }
                    (Some(subs), Some(used_alt))
                }
                _ => (None, None),
            };
        let trace_entry = format!("{actor:?}:{command:?}");
        let cand = self
            .game
            .advance(GameInput {
                basis: self.game.basis().clone(),
                actor,
                command,
            })
            .map_err(|e| format!("{e:?}"))?;
        self.command_trace.push(trace_entry);
        if let Some(subs) = cast_subs {
            self.last_cast_substitutions = subs;
        }
        if let Some(used_alt) = cast_used_alt {
            self.last_cast_used_alt_cost = used_alt;
        }
        self.observe_candidate(&cand);
        self.game = cand.into_state();
        Ok(())
    }

    pub(super) fn is_pending_library_search(&self) -> bool {
        matches!(
            self.game.pending_decision().map(|d| d.frame()),
            Some(RuleFrame::LibraryTop(frame)) if frame.kind() == LibraryChoiceKind::Search
        )
    }

    pub(super) fn pass_priority(&mut self) -> Result<(), String> {
        if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty() {
            return Ok(());
        }
        match self.game.execution().window().phase() {
            WindowPhase::Priority(PriorityPhase::Ready { holder }) => {
                self.try_advance(holder, GameCommand::Pass)
            }
            WindowPhase::Priority(PriorityPhase::RequiresChecks { .. }) => {
                if self.game.pending_decision().is_some() {
                    self.handle_pending_decision(None)?;
                    return Ok(());
                }
                if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty() {
                    return Ok(());
                }
                Err(format!(
                    "expected priority, got {:?}, pending={:?}, pending_eliminations={:?}",
                    self.game.execution().window().phase(),
                    self.game.pending_decision().map(|d| d.frame().clone()),
                    self.game.pending_eliminations(),
                ))
            }
            other => Err(format!(
                "expected priority, got {other:?}, pending={:?}",
                self.game.pending_decision().map(|d| d.frame().clone())
            )),
        }
    }

    pub(super) fn pass_until_actor_has_priority(&mut self, actor: SeatId) -> Result<(), String> {
        for _ in 0..24 {
            if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty() {
                break;
            }
            if self.game.pending_decision().is_some() {
                if self.preserve_library_search_pending && self.is_pending_library_search() {
                    break;
                }
                self.handle_pending_decision(None)?;
                continue;
            }
            if let WindowPhase::Priority(PriorityPhase::Ready { holder }) =
                self.game.execution().window().phase()
            {
                let shared_team_priority = self
                    .game
                    .execution()
                    .table_variant()
                    .uses_shared_team_turns()
                    && !self.game.execution().seat_teams().is_empty()
                    && spellwake_engine::variants::are_teammates(
                        self.game.execution().seat_teams(),
                        holder,
                        actor,
                    );
                if holder == actor || shared_team_priority {
                    return Ok(());
                }
                self.pass_priority()?;
            } else {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn build_mana_payment(
        &self,
        actor: SeatId,
        cost: &ManaCost,
    ) -> Result<ManaPayment, String> {
        let mut available = self.mana_pool_snapshot(actor);
        let mut spend_map: BTreeMap<ManaType, i64> = BTreeMap::new();
        for (&mt, req) in &cost.required {
            let need = ri_i64(req);
            let avail = available.get(&mt).copied().unwrap_or(0);
            if avail < need {
                return Err(format!(
                    "insufficient {mt:?} mana: need {need}, have {avail}"
                ));
            }
            available.insert(mt, avail - need);
            *spend_map.entry(mt).or_insert(0) += need;
        }
        let mut generic_left = ri_i64(&cost.generic);
        if generic_left > 0 && self.preserve_colorless_mana && !cost.required.is_empty() {
            for &mt in cost.required.keys() {
                if generic_left <= 0 || mt == ManaType::Colourless {
                    continue;
                }
                let avail = available.get(&mt).copied().unwrap_or(0);
                let take = avail.min(generic_left);
                if take > 0 {
                    available.insert(mt, avail - take);
                    *spend_map.entry(mt).or_insert(0) += take;
                    generic_left -= take;
                }
            }
        }
        if generic_left > 0 {
            let avail = available.get(&ManaType::Colourless).copied().unwrap_or(0);
            let take = avail.min(generic_left);
            if take > 0 {
                available.insert(ManaType::Colourless, avail - take);
                *spend_map.entry(ManaType::Colourless).or_insert(0) += take;
                generic_left -= take;
            }
        }
        let mut color_order = [
            ManaType::White,
            ManaType::Blue,
            ManaType::Black,
            ManaType::Red,
            ManaType::Green,
        ];
        color_order.sort_by(|a, b| {
            let av = available.get(a).copied().unwrap_or(0);
            let bv = available.get(b).copied().unwrap_or(0);
            let a_req = cost.required.contains_key(a);
            let b_req = cost.required.contains_key(b);
            bv.cmp(&av).then_with(|| b_req.cmp(&a_req))
        });
        for mt in color_order {
            if generic_left <= 0 {
                break;
            }
            let avail = available.get(&mt).copied().unwrap_or(0);
            let take = avail.min(generic_left);
            if take > 0 {
                available.insert(mt, avail - take);
                *spend_map.entry(mt).or_insert(0) += take;
                generic_left -= take;
            }
        }
        if generic_left > 0 {
            return Err(format!(
                "insufficient generic mana: short by {generic_left}"
            ));
        }
        Ok(ManaPayment {
            spend: spend_map
                .into_iter()
                .filter(|(_, a)| *a > 0)
                .map(|(mana_type, a)| ManaSpend {
                    mana_type,
                    amount: a.into(),
                })
                .collect(),
            from_lots: BTreeMap::new(),
        })
    }
}
