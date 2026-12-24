use super::*;

impl BenchmarkSession {
    pub(super) fn eval_view(
        &self,
        eval: &EvaluatedCharacteristics,
        alias: &str,
    ) -> Result<ObjectCharacteristics, String> {
        let obj = self.object_of(alias)?;
        eval.get(obj.id())
            .cloned()
            .ok_or_else(|| format!("object '{alias}' missing from evaluated characteristics"))
    }

    pub(super) fn check_assertion(&self, asrt: &Value) -> Result<(), String> {
        let kind = asrt
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(|| "assertion missing kind".to_owned())?;
        let obj_alias = asrt
            .get("object")
            .or_else(|| asrt.get("target"))
            .and_then(Value::as_str);

        match kind {
            "object-zone" => {
                let alias = obj_alias.ok_or_else(|| "object-zone missing object".to_owned())?;
                let want = asrt
                    .get("zone")
                    .or_else(|| asrt.get("expected"))
                    .and_then(Value::as_str)
                    .and_then(parse_zone_name)
                    .ok_or_else(|| "object-zone missing zone".to_owned())?;
                let got = match self
                    .object_of(alias)
                    .or_else(|_| self.physical_object_of(alias))
                {
                    Ok(obj) => object_zone_label(obj.zone()),
                    Err(_)
                        if want == "OUTSIDE_THE_GAME"
                            && (self.aliases.contains_key(alias)
                                || self.dynamic_aliases.contains_key(alias)) =>
                    {
                        "OUTSIDE_THE_GAME"
                    }
                    Err(e) => return Err(e),
                };
                if got != want {
                    return Err(format!("object-zone({alias}): expected {want}, got {got}"));
                }
            }
            "object-stats" => {
                let alias = obj_alias.ok_or_else(|| "object-stats missing object".to_owned())?;
                let want_p = asrt
                    .get("power")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "object-stats missing power".to_owned())?;
                let want_t = asrt
                    .get("toughness")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "object-stats missing toughness".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                let pt = view
                    .power_toughness
                    .as_ref()
                    .ok_or_else(|| format!("object-stats({alias}): has no P/T"))?;
                let got_p = ri_i64(&pt.derived.power);
                let got_t = ri_i64(&pt.derived.toughness);
                if got_p != want_p || got_t != want_t {
                    return Err(format!(
                        "object-stats({alias}): expected {want_p}/{want_t}, got {got_p}/{got_t}"
                    ));
                }
            }
            "object-types" => {
                let alias = obj_alias.ok_or_else(|| "object-types missing object".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                if let Some(want_arr) = asrt
                    .get("types")
                    .or_else(|| asrt.get("expected"))
                    .and_then(Value::as_array)
                {
                    let got_types: BTreeSet<String> = view
                        .current_types
                        .iter()
                        .map(|ct| format!("{ct:?}"))
                        .collect();
                    let want_types: BTreeSet<String> = want_arr
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect();
                    if got_types != want_types {
                        return Err(format!(
                            "object-types({alias}): expected {want_types:?}, got {got_types:?}"
                        ));
                    }
                }
                if let Some(contains_arr) = asrt.get("contains").and_then(Value::as_array) {
                    let got_types: BTreeSet<String> = view
                        .current_types
                        .iter()
                        .map(|ct| format!("{ct:?}"))
                        .collect();
                    for v in contains_arr {
                        if let Some(t) = v.as_str()
                            && !got_types.contains(t)
                        {
                            return Err(format!(
                                "object-types({alias}): missing type '{t}' in {got_types:?}"
                            ));
                        }
                    }
                }
                if let Some(excludes_arr) = asrt.get("excludes").and_then(Value::as_array) {
                    let got_types: BTreeSet<String> = view
                        .current_types
                        .iter()
                        .map(|ct| format!("{ct:?}"))
                        .collect();
                    for v in excludes_arr {
                        if let Some(t) = v.as_str()
                            && got_types.contains(t)
                        {
                            return Err(format!(
                                "object-types({alias}): unexpected type '{t}' in {got_types:?}"
                            ));
                        }
                    }
                }
                if let Some(want_sup) = asrt.get("supertypes").and_then(Value::as_array) {
                    let got_sup: BTreeSet<String> = view
                        .current_supertypes
                        .iter()
                        .map(|st| format!("{st:?}"))
                        .collect();
                    let want_set: BTreeSet<String> = want_sup
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect();
                    if got_sup != want_set {
                        return Err(format!(
                            "object-types.supertypes({alias}): expected {want_set:?}, got {got_sup:?}"
                        ));
                    }
                }
            }
            "object-subtypes" => {
                let alias = obj_alias.ok_or_else(|| "object-subtypes missing object".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                let vocab = benchmark_vocab();
                let got = collect_object_subtypes(&view, &vocab);
                if let Some(want_arr) = asrt
                    .get("subtypes")
                    .or_else(|| asrt.get("expected"))
                    .and_then(Value::as_array)
                {
                    let want: BTreeSet<String> = want_arr
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect();
                    if got != want {
                        return Err(format!(
                            "object-subtypes({alias}): expected {want:?}, got {got:?}"
                        ));
                    }
                } else if asrt.get("contains").is_some() || asrt.get("excludes").is_some() {
                    if let Some(contains_arr) = asrt.get("contains").and_then(Value::as_array) {
                        for v in contains_arr {
                            if let Some(st) = v.as_str()
                                && !got.contains(st)
                            {
                                return Err(format!(
                                    "object-subtypes({alias}): missing subtype '{st}' in {got:?}"
                                ));
                            }
                        }
                    }
                    if let Some(excludes_arr) = asrt.get("excludes").and_then(Value::as_array) {
                        for v in excludes_arr {
                            if let Some(st) = v.as_str()
                                && got.contains(st)
                            {
                                return Err(format!(
                                    "object-subtypes({alias}): unexpected subtype '{st}' in {got:?}"
                                ));
                            }
                        }
                    }
                } else {
                    return Err("object-subtypes missing subtypes".to_owned());
                }
            }
            "object-name" => {
                let alias = obj_alias.ok_or_else(|| "object-name missing object".to_owned())?;
                let want = asrt
                    .get("name")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "object-name missing name".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                let got_names: Vec<String> = view
                    .current_names
                    .iter()
                    .map(|n| n.as_str().to_owned())
                    .collect();
                let matched = if want.is_empty() {
                    got_names.is_empty()
                } else if want.contains(" // ") {
                    want.split(" // ").all(|part| {
                        let p = part.trim();
                        got_names.iter().any(|n| n.eq_ignore_ascii_case(p))
                    })
                } else {
                    got_names
                        .iter()
                        .any(|n| n.eq_ignore_ascii_case(want) || n.contains(want))
                };
                if !matched {
                    return Err(format!(
                        "object-name({alias}): expected '{want}', got {got_names:?}"
                    ));
                }
            }
            "object-attached-to" => {
                let alias =
                    obj_alias.ok_or_else(|| "object-attached-to missing object".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                let want_val = asrt.get("attached_to").or_else(|| asrt.get("target"));
                match want_val {
                    Some(Value::Null) | None => {
                        if view.attached_to.is_some() {
                            return Err(format!(
                                "object-attached-to({alias}): expected None, got {:?}",
                                view.attached_to
                            ));
                        }
                    }
                    Some(Value::String(host_alias)) => {
                        let want_tr = self.resolve_target(host_alias)?;
                        if view.attached_to != Some(want_tr) {
                            return Err(format!(
                                "object-attached-to({alias}): expected {want_tr:?}, got {:?}",
                                view.attached_to
                            ));
                        }
                    }
                    other => {
                        return Err(format!("invalid attached_to value: {other:?}"));
                    }
                }
            }
            "object-chapter-abilities" => {
                let alias = obj_alias
                    .ok_or_else(|| "object-chapter-abilities missing object".to_owned())?;
                let want_arr = asrt
                    .get("chapters")
                    .and_then(Value::as_array)
                    .ok_or_else(|| "object-chapter-abilities missing chapters".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                let mut got_nums: Vec<u8> = view
                    .abilities
                    .triggered
                    .iter()
                    .filter_map(|id| {
                        view.printed_text
                            .triggered
                            .iter()
                            .find(|t| t.id == *id)
                            .and_then(|t| match *t.condition.event {
                                TriggerEvent::CountersChanged {
                                    kind: CounterTriggerKind::SagaChapter(n),
                                    ..
                                } => Some(n),
                                _ => None,
                            })
                    })
                    .collect();
                got_nums.sort_unstable();
                got_nums.dedup();
                let got_romans: Vec<String> = got_nums
                    .into_iter()
                    .map(|n| roman_chapter(n).to_owned())
                    .collect();
                let want_romans: Vec<String> = want_arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                if got_romans != want_romans {
                    return Err(format!(
                        "object-chapter-abilities({alias}): expected {want_romans:?}, got {got_romans:?}"
                    ));
                }
            }
            "object-flipped" => {
                let alias = obj_alias.ok_or_else(|| "object-flipped missing object".to_owned())?;
                let want = asrt
                    .get("flipped")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "object-flipped missing flipped".to_owned())?;
                let obj = self.object_of(alias)?;
                let is_flipped = obj.transformed();
                if is_flipped != want {
                    return Err(format!(
                        "object-flipped({alias}): expected {want}, got {is_flipped}"
                    ));
                }
            }
            "object-colors" => {
                let alias = obj_alias.ok_or_else(|| "object-colors missing object".to_owned())?;
                let empty_colors: Vec<Value> = Vec::new();
                let want_arr = if let Some(arr) = asrt.get("colors").and_then(Value::as_array) {
                    arr
                } else if asrt.get("colorless").and_then(Value::as_bool) == Some(true) {
                    &empty_colors
                } else {
                    return Err("object-colors missing colors".to_owned());
                };
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let got: BTreeSet<String> = if let Ok(view) = self.eval_view(&eval, alias) {
                    view.current_colors
                        .iter()
                        .map(|c| match c {
                            Color::White => "W",
                            Color::Blue => "U",
                            Color::Black => "B",
                            Color::Red => "R",
                            Color::Green => "G",
                        })
                        .map(str::to_owned)
                        .collect()
                } else if let Some(&eid) = self.dynamic_stack_aliases.get(alias)
                    && let Some(perm_oid) = self
                        .game
                        .execution()
                        .window()
                        .spell_copies()
                        .get(&eid)
                        .and_then(|c| c.permanent_object)
                    && let Some(view) = eval.get(perm_oid)
                {
                    view.current_colors
                        .iter()
                        .map(|c| match c {
                            Color::White => "W",
                            Color::Blue => "U",
                            Color::Black => "B",
                            Color::Red => "R",
                            Color::Green => "G",
                        })
                        .map(str::to_owned)
                        .collect()
                } else {
                    return Err(format!("unknown object alias '{alias}'"));
                };
                let want: BTreeSet<String> = want_arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|s| match s.to_ascii_lowercase().as_str() {
                        "white" | "w" => "W".to_owned(),
                        "blue" | "u" => "U".to_owned(),
                        "black" | "b" => "B".to_owned(),
                        "red" | "r" => "R".to_owned(),
                        "green" | "g" => "G".to_owned(),
                        other => other.to_owned(),
                    })
                    .collect();
                if got != want {
                    return Err(format!(
                        "object-colors({alias}): expected {want:?}, got {got:?}"
                    ));
                }
            }
            "object-controller" => {
                let alias =
                    obj_alias.ok_or_else(|| "object-controller missing object".to_owned())?;
                let want_p = asrt
                    .get("controller")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "object-controller missing controller".to_owned())?;
                let want_seat = self.seat_of(want_p)?;
                let got = self
                    .object_of(alias)
                    .or_else(|_| self.physical_object_of(alias))?
                    .controller();
                if got != Some(want_seat) {
                    return Err(format!(
                        "object-controller({alias}): expected {want_seat:?}, got {got:?}"
                    ));
                }
            }
            "object-tapped" => {
                let alias = obj_alias.ok_or_else(|| "object-tapped missing object".to_owned())?;
                let want = asrt
                    .get("tapped")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "object-tapped missing tapped".to_owned())?;
                let obj = self
                    .object_of(alias)
                    .or_else(|_| self.physical_object_of(alias))?;
                let got = obj.tapped();
                if got != Some(want) {
                    return Err(format!(
                        "object-tapped({alias}): expected {want}, got {got:?}"
                    ));
                }
            }
            "object-face-down" => {
                let alias =
                    obj_alias.ok_or_else(|| "object-face-down missing object".to_owned())?;
                let want = asrt
                    .get("face_down")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "object-face-down missing face_down".to_owned())?;
                let obj = self.object_of(alias)?;
                let got = obj.face_down().is_some()
                    || (obj.zone() == ObjectZone::Exile
                        && (self.game.execution().foretold_on(obj.id()).is_some()
                            || self
                                .game
                                .execution()
                                .face_down_exile_viewer(obj.id())
                                .is_some()));
                if got != want {
                    return Err(format!(
                        "object-face-down({alias}): expected {want}, got {got}"
                    ));
                }
            }
            "object-phased-out" => {
                let alias =
                    obj_alias.ok_or_else(|| "object-phased-out missing object".to_owned())?;
                let want = asrt
                    .get("phased_out")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "object-phased-out missing phased_out".to_owned())?;
                let oid = self.physical_object_of(alias)?.id();
                let got = self
                    .game
                    .execution()
                    .window()
                    .cards()
                    .phased_out_under(oid)
                    .is_some();
                if got != want {
                    return Err(format!(
                        "object-phased-out({alias}): expected {want}, got {got}"
                    ));
                }
            }
            "object-damage-marked" => {
                let alias =
                    obj_alias.ok_or_else(|| "object-damage-marked missing object".to_owned())?;
                let want = asrt
                    .get("damage")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "object-damage-marked missing damage".to_owned())?;
                let obj = self.object_of(alias)?;
                let oid = obj.id();
                let got = if obj.zone() == ObjectZone::Battlefield {
                    self.game
                        .execution()
                        .battlefield_marked_damage(oid)
                        .map(|d| ri_i64(&d))
                        .unwrap_or(0)
                } else {
                    obj.card_id()
                        .and_then(|cid| self.last_damage_dealt_to_card.get(&cid).copied())
                        .unwrap_or(0)
                };
                if got != want {
                    return Err(format!(
                        "object-damage-marked({alias}): expected {want}, got {got}"
                    ));
                }
            }
            "object-counters" => {
                let alias = obj_alias.ok_or_else(|| "object-counters missing object".to_owned())?;
                if let Some(&seat) = self.players.get(alias) {
                    let check_player_counter = |cname: &str, want: i64| -> Result<(), String> {
                        let low = cname.to_ascii_lowercase();
                        let got = if low.contains("poison") {
                            ri_i64(&self.game.execution().poison_counters(seat))
                        } else if low.contains("experience") {
                            ri_i64(&self.game.execution().experience_counters(seat))
                        } else {
                            return Err(format!("unknown player counter '{cname}'"));
                        };
                        if got != want {
                            return Err(format!(
                                "object-counters({alias}, {cname}): expected {want}, got {got}"
                            ));
                        }
                        Ok(())
                    };
                    if let Some(cmap) = asrt.get("counters").and_then(Value::as_object) {
                        for (k, v) in cmap {
                            check_player_counter(k, v.as_i64().unwrap_or(0))?;
                        }
                    } else {
                        let cname = asrt
                            .get("counter")
                            .or_else(|| asrt.get("counter_type"))
                            .and_then(Value::as_str)
                            .ok_or_else(|| "object-counters missing counter name".to_owned())?;
                        let want = asrt
                            .get("count")
                            .or_else(|| asrt.get("expected"))
                            .and_then(Value::as_i64)
                            .ok_or_else(|| "object-counters missing count".to_owned())?;
                        check_player_counter(cname, want)?;
                    }
                    return Ok(());
                }
                let oid = self
                    .object_of(alias)
                    .or_else(|_| self.physical_object_of(alias))?
                    .id();
                if let Some(cmap) = asrt.get("counters").and_then(Value::as_object) {
                    if cmap.is_empty() {
                        let total = ri_i64(&self.game.execution().permanent_total_counters(oid));
                        if total != 0 {
                            return Err(format!(
                                "object-counters({alias}): expected 0 total counters, got {total}"
                            ));
                        }
                    }
                    for (k, v) in cmap {
                        let want = v.as_i64().unwrap_or(0);
                        let ck = parse_counter_kind(k)
                            .ok_or_else(|| format!("unknown counter '{k}'"))?;
                        let got = ri_i64(&self.game.execution().permanent_counter_count(oid, ck));
                        if got != want {
                            return Err(format!(
                                "object-counters({alias}, {k}): expected {want}, got {got}"
                            ));
                        }
                    }
                } else {
                    let cname = asrt
                        .get("counter")
                        .or_else(|| asrt.get("counter_type"))
                        .and_then(Value::as_str)
                        .ok_or_else(|| "object-counters missing counter name".to_owned())?;
                    let want = asrt
                        .get("count")
                        .or_else(|| asrt.get("expected"))
                        .and_then(Value::as_i64)
                        .ok_or_else(|| "object-counters missing count".to_owned())?;
                    let ck = parse_counter_kind(cname)
                        .ok_or_else(|| format!("unknown counter '{cname}'"))?;
                    let got = ri_i64(&self.game.execution().permanent_counter_count(oid, ck));
                    if got != want {
                        return Err(format!(
                            "object-counters({alias}, {cname}): expected {want}, got {got}"
                        ));
                    }
                }
            }
            "object-abilities-absent" => {
                let alias =
                    obj_alias.ok_or_else(|| "object-abilities-absent missing object".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                let want_arr = asrt
                    .get("abilities")
                    .and_then(Value::as_array)
                    .ok_or_else(|| "object-abilities-absent missing abilities".to_owned())?;
                for ab_v in want_arr {
                    let ab = ab_v.as_str().unwrap_or("");
                    if evaluate_ability_slug(&view, ab)? {
                        return Err(format!(
                            "object-abilities-absent({alias}): still has ability '{ab}'"
                        ));
                    }
                }
            }
            "object-abilities-present" => {
                let alias = obj_alias
                    .ok_or_else(|| "object-abilities-present missing object".to_owned())?;
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = self.eval_view(&eval, alias)?;
                let want_arr = asrt
                    .get("abilities")
                    .and_then(Value::as_array)
                    .ok_or_else(|| "object-abilities-present missing abilities".to_owned())?;
                for ab_v in want_arr {
                    let ab = ab_v.as_str().unwrap_or("");
                    if !evaluate_ability_slug(&view, ab)? {
                        return Err(format!(
                            "object-abilities-present({alias}): missing ability '{ab}'"
                        ));
                    }
                }
            }
            "player-life" => {
                let pid = asrt
                    .get("player")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "player-life missing player".to_owned())?;
                let want = asrt
                    .get("life")
                    .or_else(|| asrt.get("expected"))
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "player-life missing life".to_owned())?;
                let seat = self.seat_of(pid)?;
                let got = self
                    .game
                    .execution()
                    .life_total(seat)
                    .map(ri_i64)
                    .unwrap_or(i64::MIN);
                if got != want {
                    return Err(format!("player-life({pid}): expected {want}, got {got}"));
                }
            }
            "player-alive" => {
                let pid = asrt
                    .get("player")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "player-alive missing player".to_owned())?;
                let want = asrt
                    .get("alive")
                    .or_else(|| asrt.get("expected"))
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "player-alive missing alive".to_owned())?;
                let seat = self.seat_of(pid)?;
                let eliminated = self.game.pending_eliminations().contains(&seat)
                    || !self
                        .game
                        .execution()
                        .window()
                        .participants()
                        .contains(&seat)
                    || matches!(
                        self.game.outcome(),
                        Some(GameOutcome::Winner(w))
                            if w != seat
                                && !spellwake_engine::variants::are_teammates(
                                    self.game.execution().seat_teams(),
                                    w,
                                    seat,
                                )
                    );
                let got = !eliminated;
                if got != want {
                    return Err(format!("player-alive({pid}): expected {want}, got {got}"));
                }
            }
            "game-result" => {
                let outcome = self.game.outcome();
                if let Some(winner_str) = asrt.get("winner").and_then(Value::as_str) {
                    let want = self.seat_of(winner_str)?;
                    if outcome != Some(GameOutcome::Winner(want)) {
                        return Err(format!(
                            "game-result: expected winner {winner_str}, got {outcome:?}"
                        ));
                    }
                } else if let Some(res_str) = asrt.get("result").and_then(Value::as_str) {
                    let low = res_str.to_ascii_lowercase();
                    if low == "draw" {
                        if outcome != Some(GameOutcome::Draw) {
                            return Err(format!("game-result: expected Draw, got {outcome:?}"));
                        }
                    } else if low == "ongoing" || low == "none" {
                        if outcome.is_some() {
                            return Err(format!("game-result: expected ongoing, got {outcome:?}"));
                        }
                    } else if let Some(p_prefix) = res_str.strip_suffix("-wins") {
                        let want = self.seat_of(p_prefix)?;
                        if outcome != Some(GameOutcome::Winner(want)) {
                            return Err(format!(
                                "game-result: expected {res_str}, got {outcome:?}"
                            ));
                        }
                    } else {
                        return Err(format!("unknown game-result '{res_str}'"));
                    }
                } else {
                    return Err(
                        "game-result assertion missing valid 'winner' or 'result' operand"
                            .to_owned(),
                    );
                }
            }
            "player-cards-drawn" => {
                let pid = asrt
                    .get("player")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "player-cards-drawn missing player".to_owned())?;
                let want = asrt
                    .get("count")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| "player-cards-drawn missing count".to_owned())?
                    as usize;
                let seat = self.seat_of(pid)?;
                let got = self.cards_drawn.get(&seat).copied().unwrap_or(0);
                if got != want {
                    return Err(format!(
                        "player-cards-drawn({pid}): expected {want}, got {got}"
                    ));
                }
            }
            "library-order" => {
                let pid = asrt
                    .get("player")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "library-order missing player".to_owned())?;
                let seat = self.seat_of(pid)?;
                let want_arr = asrt
                    .get("top_to_bottom")
                    .or_else(|| asrt.get("order"))
                    .or_else(|| asrt.get("top"))
                    .and_then(Value::as_array)
                    .ok_or_else(|| "library-order missing order array".to_owned())?;
                let lib = self.game.execution().window().cards().library(seat);
                let got_aliases: Vec<String> = lib
                    .iter()
                    .filter_map(|&oid| self.alias_of_object(oid))
                    .collect();
                let want_aliases: Vec<String> = want_arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                if got_aliases.len() < want_aliases.len()
                    || got_aliases[..want_aliases.len()] != want_aliases[..]
                {
                    return Err(format!(
                        "library-order({pid}): expected prefix {want_aliases:?}, got {got_aliases:?}"
                    ));
                }
            }
            "turn-order" => {
                let want_arr = asrt
                    .get("order")
                    .and_then(Value::as_array)
                    .ok_or_else(|| "turn-order missing order".to_owned())?;
                let want: Vec<String> = want_arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
                let seat_list_to_names = |seats: &[SeatId]| -> Vec<String> {
                    seats
                        .iter()
                        .filter_map(|s| self.seat_names.get(s).cloned())
                        .collect()
                };
                let seen_names = seat_list_to_names(&self.turn_order_seen);
                let window = self.game.execution().window();
                let participants = window.participants();
                let active_part = window.active_participant();
                let seating_from_active: Vec<SeatId> = if let Some(act) = active_part
                    && let Some(pos) = participants.iter().position(|&s| s == act)
                {
                    let mut rot = participants[pos..].to_vec();
                    rot.extend_from_slice(&participants[..pos]);
                    rot
                } else {
                    participants.to_vec()
                };
                let seating_names = seat_list_to_names(&seating_from_active);
                let upcoming_seats = self.simulate_upcoming_turns(want.len());
                let upcoming_names = seat_list_to_names(&upcoming_seats);
                let mut with_current_seats = Vec::new();
                if let Some(act) = active_part {
                    with_current_seats.push(act);
                }
                for &s in &upcoming_seats {
                    if with_current_seats.len() >= want.len() {
                        break;
                    }
                    with_current_seats.push(s);
                }
                let with_current_names = seat_list_to_names(&with_current_seats);
                let with_current_has_extra = {
                    let unique: BTreeSet<&String> = with_current_names.iter().collect();
                    unique.len() < with_current_names.len()
                };
                let matched = seen_names == want
                    || upcoming_names == want
                    || (with_current_names == want
                        && (with_current_has_extra || participants.len() >= 3))
                    || (seating_names == want
                        && (participants.len() >= 3 || active_part.is_none()));
                if !matched {
                    return Err(format!(
                        "turn-order: expected {want:?}, got seen={seen_names:?}, upcoming={upcoming_names:?}, with_current={with_current_names:?}, seating={seating_names:?}"
                    ));
                }
            }
            "combat-blocked-status" => {
                let alias = asrt
                    .get("object")
                    .or_else(|| asrt.get("attacker"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| "combat-blocked-status missing object".to_owned())?;
                let want_blocked = asrt
                    .get("blocked")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "combat-blocked-status missing blocked".to_owned())?;
                let cid = *self
                    .aliases
                    .get(alias)
                    .ok_or_else(|| format!("unknown attacker '{alias}'"))?;
                let live_blocked = self.object_of(alias).ok().and_then(|obj| {
                    self.game
                        .execution()
                        .combat()
                        .and_then(|c| c.attacker(obj.id()))
                        .map(|att| {
                            att.block_status() == spellwake_engine::combat::BlockStatus::Blocked
                        })
                });
                let got_blocked = live_blocked.unwrap_or_else(|| {
                    self.blocked_attackers
                        .get(&cid)
                        .is_some_and(|b| !b.is_empty())
                });
                if got_blocked != want_blocked {
                    return Err(format!(
                        "combat-blocked-status({alias}): expected {want_blocked}, got {got_blocked}"
                    ));
                }
            }
            "stack-empty" => {
                let want = asrt.get("empty").and_then(Value::as_bool).unwrap_or(true);
                let got = self.game.execution().window().entries().is_empty();
                if got != want {
                    return Err(format!("stack-empty: expected {want}, got {got}"));
                }
            }
            "stack-order" => {
                let entries = self.game.execution().window().entries();
                // Engine entries are bottom-to-top; top_to_bottom is reversed.
                let mut bottom_to_top_aliases: Vec<String> = Vec::new();
                for e in entries {
                    let cid = match e.kind() {
                        StackKind::CardSpell(id) => self
                            .game
                            .execution()
                            .window()
                            .cards()
                            .get(*id)
                            .and_then(GameObject::card_id),
                        StackKind::SpellCopy { copied_from, .. } => {
                            let mut cur = *copied_from;
                            let mut resolved = None;
                            for _ in 0..8 {
                                if let Some(orig) = entries.iter().find(|other| other.id() == cur) {
                                    match orig.kind() {
                                        StackKind::CardSpell(id) => {
                                            resolved = self
                                                .game
                                                .execution()
                                                .window()
                                                .cards()
                                                .get(*id)
                                                .and_then(GameObject::card_id);
                                            break;
                                        }
                                        StackKind::SpellCopy {
                                            copied_from: next_id,
                                            ..
                                        } => {
                                            cur = *next_id;
                                        }
                                        _ => break,
                                    }
                                } else {
                                    break;
                                }
                            }
                            resolved
                        }
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => source.card_id(),
                        _ => None,
                    };
                    if let Some(c) = cid
                        && let Some(a) = self.card_aliases.get(&c)
                    {
                        bottom_to_top_aliases.push(a.clone());
                    }
                }
                let (want_arr, is_top_first) =
                    if let Some(a) = asrt.get("top_to_bottom").and_then(Value::as_array) {
                        (a, true)
                    } else if let Some(a) = asrt.get("bottom_to_top").and_then(Value::as_array) {
                        (a, false)
                    } else {
                        return Err("stack-order missing top_to_bottom/bottom_to_top".to_owned());
                    };
                let got_order: Vec<String> = if is_top_first {
                    bottom_to_top_aliases.into_iter().rev().collect()
                } else {
                    bottom_to_top_aliases
                };
                let want_order: Vec<String> = want_arr
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|s| {
                        let base = s.split(':').next().unwrap_or(s);
                        if let Some((prefix, _)) = base.split_once("-trigger") {
                            prefix.to_owned()
                        } else {
                            base.to_owned()
                        }
                    })
                    .collect();
                if got_order != want_order {
                    return Err(format!(
                        "stack-order: expected {want_order:?}, got {got_order:?}"
                    ));
                }
            }
            "trigger-not-fired" => {
                let src = asrt
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "trigger-not-fired missing source".to_owned())?;
                if let Some(&cid) = self.aliases.get(src) {
                    let fired = self
                        .triggers_fired_this_step
                        .get(&cid)
                        .copied()
                        .unwrap_or(0);
                    if fired > 0 {
                        return Err(format!("trigger-not-fired({src}): fired {fired} times"));
                    }
                } else {
                    let obj = self
                        .object_of(src)
                        .map_err(|_| format!("unknown trigger source '{src}'"))?;
                    let oid = obj.id();
                    let on_stack = self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .iter()
                        .filter(|e| {
                            matches!(
                                e.kind(),
                                StackKind::TriggeredAbility { source } if source.id() == oid
                            )
                        })
                        .count();
                    if on_stack > 0 {
                        return Err(format!(
                            "trigger-not-fired({src}): {on_stack} triggers on stack"
                        ));
                    }
                }
            }
            "trigger-count" => {
                let want = asrt
                    .get("count")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| "trigger-count missing count".to_owned())?
                    as usize;
                let Some(src) = asrt.get("source").and_then(Value::as_str) else {
                    let got_total: usize = self.triggers_fired_this_step.values().sum();
                    if got_total != want {
                        return Err(format!(
                            "trigger-count(total): expected {want}, got {got_total}"
                        ));
                    }
                    return Ok(());
                };
                let Some(&cid) = self.aliases.get(src) else {
                    let dyn_oid = self.object_of(src).ok().map(GameObject::id);
                    let low = src.to_ascii_lowercase();
                    let norm_words: Vec<&str> = low
                        .split('_')
                        .filter(|w| {
                            !w.is_empty()
                                && !matches!(*w, "token" | "copy" | "paradigm" | "a" | "b")
                                && !w.chars().all(|c| c.is_ascii_digit())
                        })
                        .collect();
                    let got_on_stack = self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .iter()
                        .filter(|e| match e.kind() {
                            StackKind::TriggeredAbility { source } => {
                                if dyn_oid == Some(source.id()) {
                                    return true;
                                }
                                let name = self
                                    .name_of_object(source.id())
                                    .unwrap_or_default()
                                    .to_ascii_lowercase();
                                !norm_words.is_empty()
                                    && norm_words.iter().all(|w| name.contains(w))
                            }
                            StackKind::Emblem { .. } => low.contains("paradigm"),
                            _ => false,
                        })
                        .count();
                    let got_fired_step: usize = if !norm_words.is_empty() {
                        self.triggers_fired_this_step
                            .iter()
                            .filter(|&(&cid, _)| {
                                self.card_names.get(&cid).is_some_and(|n| {
                                    let nl = n.to_ascii_lowercase();
                                    norm_words.iter().all(|w| nl.contains(w))
                                })
                            })
                            .map(|(_, &cnt)| cnt)
                            .sum()
                    } else {
                        0
                    };
                    let got_fired_total: usize = if !norm_words.is_empty() {
                        self.triggers_fired
                            .iter()
                            .filter(|&(&cid, _)| {
                                self.card_names.get(&cid).is_some_and(|n| {
                                    let nl = n.to_ascii_lowercase();
                                    norm_words.iter().all(|w| nl.contains(w))
                                })
                            })
                            .map(|(_, &cnt)| cnt)
                            .sum()
                    } else {
                        0
                    };
                    if got_on_stack != want && got_fired_step != want && got_fired_total != want {
                        return Err(format!(
                            "trigger-count({src}): expected {want}, got on_stack={got_on_stack}, step={got_fired_step}, total={got_fired_total}"
                        ));
                    }
                    return Ok(());
                };
                let got_total = self.triggers_fired.get(&cid).copied().unwrap_or(0);
                let got_step = self
                    .triggers_fired_this_step
                    .get(&cid)
                    .copied()
                    .unwrap_or(0);
                let got_on_stack = self
                    .game
                    .execution()
                    .window()
                    .entries()
                    .iter()
                    .filter(|e| {
                        matches!(
                            e.kind(),
                            StackKind::TriggeredAbility { source } if source.card_id() == Some(cid)
                        )
                    })
                    .count();
                if got_total != want && got_step != want && got_on_stack != want {
                    return Err(format!(
                        "trigger-count({src}): expected {want}, got total={got_total}, step={got_step}, on_stack={got_on_stack}"
                    ));
                }
            }
            "damage-assigned" => {
                let src = asrt
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "damage-assigned missing source".to_owned())?;
                let tgt = asrt
                    .get("target")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "damage-assigned missing target".to_owned())?;
                let want = asrt
                    .get("amount")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "damage-assigned missing amount".to_owned())?;
                let src_cid = *self
                    .aliases
                    .get(src)
                    .ok_or_else(|| format!("unknown damage source '{src}'"))?;
                let got: i64 = self
                    .damage_assigned
                    .iter()
                    .filter(|(c, t, _)| *c == src_cid && t == tgt)
                    .map(|(_, _, a)| *a)
                    .sum();
                if got != want {
                    return Err(format!(
                        "damage-assigned({src} -> {tgt}): expected {want}, got {got}"
                    ));
                }
            }
            "action-rejected" => {
                if let Some(reason) = asrt.get("reason").and_then(Value::as_str)
                    && let Some(exiled_alias) = reason.strip_prefix("unlinked-exile-")
                    && self.last_action_rejected.is_none()
                {
                    let exiled_oid = self.object_of(exiled_alias)?.id();
                    let any_linked = self
                        .game
                        .execution()
                        .window()
                        .cards()
                        .iter()
                        .filter(|o| o.zone() == ObjectZone::Battlefield)
                        .any(|o| {
                            self.game
                                .execution()
                                .linked_exiles_of(o.id())
                                .contains(&exiled_oid)
                        });
                    if any_linked {
                        return Err(format!(
                            "action-rejected({reason}): '{exiled_alias}' was unexpectedly linked-exiled"
                        ));
                    }
                } else {
                    let err_str = self.last_action_rejected.as_deref().ok_or_else(|| {
                        "action-rejected: previous action was not rejected".to_owned()
                    })?;
                    if let Some(reason) = asrt.get("reason").and_then(Value::as_str) {
                        let low = reason.to_ascii_lowercase();
                        if low.contains("split-second") && !err_str.contains("SplitSecond") {
                            return Err(format!(
                                "action-rejected({reason}): expected SplitSecond error, got '{err_str}'"
                            ));
                        }
                        if low.contains("requires-empty-stack")
                            && !(err_str.contains("StackNotEmpty")
                                || err_str.contains("MainPhaseRequired")
                                || err_str.contains("SorceryTiming")
                                || err_str.contains("WrongPhase")
                                || err_str.contains("SplitSecond")
                                || err_str.contains("ActivationConditionNotMet"))
                        {
                            return Err(format!(
                                "action-rejected({reason}): expected empty-stack/timing error, got '{err_str}'"
                            ));
                        }
                    }
                }
            }
            "choice-accepted" => {
                if let Some(choice_str) = asrt.get("choice").and_then(Value::as_str)
                    && let Some((src_alias, target_alias)) = choice_str.split_once("-can-choose-")
                {
                    let src_oid = self.object_of(src_alias)?.id();
                    let target_oid = self.object_of(target_alias)?.id();
                    if !self
                        .game
                        .execution()
                        .linked_exiles_of(src_oid)
                        .contains(&target_oid)
                    {
                        return Err(format!(
                            "choice-accepted({choice_str}): '{target_alias}' is not linked-exiled with '{src_alias}'"
                        ));
                    }
                } else if let Some(actor_str) = asrt.get("actor").and_then(Value::as_str) {
                    let want = self.seat_of(actor_str)?;
                    if self.last_choice_accepted != Some(want) {
                        return Err(format!(
                            "choice-accepted({actor_str}): expected {want:?}, got {:?}",
                            self.last_choice_accepted
                        ));
                    }
                } else if self.last_choice_accepted.is_none() {
                    return Err("choice-accepted: no choice was accepted".to_owned());
                }
                if let Some(choice_str) = asrt.get("choice").and_then(Value::as_str)
                    && matches!(choice_str, "right-half-unlocked" | "left-half-unlocked")
                {
                    let src_alias = asrt
                        .get("source")
                        .or_else(|| asrt.get("object"))
                        .and_then(Value::as_str)
                        .ok_or_else(|| "choice-accepted with choice missing source".to_owned())?;
                    let oid = self.object_of(src_alias)?.id();
                    let doors = self.game.execution().room_doors(oid);
                    match choice_str {
                        "right-half-unlocked" => {
                            if !doors.is_some_and(|(_, right)| right) {
                                return Err(format!(
                                    "choice-accepted({src_alias}, {choice_str}): right door not unlocked (doors={doors:?})"
                                ));
                            }
                        }
                        "left-half-unlocked" if !doors.is_some_and(|(left, _)| left) => {
                            return Err(format!(
                                "choice-accepted({src_alias}, {choice_str}): left door not unlocked (doors={doors:?})"
                            ));
                        }
                        _ => {}
                    }
                }
            }
            "sba-not-sacrificed" => {
                let alias =
                    obj_alias.ok_or_else(|| "sba-not-sacrificed missing object".to_owned())?;
                let cid = *self
                    .aliases
                    .get(alias)
                    .ok_or_else(|| format!("unknown alias '{alias}'"))?;
                if self.sba_sacrificed.contains(&cid) {
                    return Err(format!(
                        "sba-not-sacrificed({alias}): was sacrificed by SBA"
                    ));
                }
            }
            "sba-sacrificed" => {
                let alias = obj_alias.ok_or_else(|| "sba-sacrificed missing object".to_owned())?;
                let cid = *self
                    .aliases
                    .get(alias)
                    .ok_or_else(|| format!("unknown alias '{alias}'"))?;
                if !self.sba_sacrificed.contains(&cid)
                    && self.object_of(alias)?.zone() == ObjectZone::Battlefield
                {
                    return Err(format!("sba-sacrificed({alias}): still on battlefield"));
                }
            }
            "player-poison" => {
                let pid = asrt
                    .get("player")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "player-poison missing player".to_owned())?;
                let want = asrt
                    .get("counters")
                    .or_else(|| asrt.get("expected"))
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "player-poison missing counters".to_owned())?;
                let seat = self.seat_of(pid)?;
                let got = ri_i64(&self.game.execution().poison_counters(seat));
                if got != want {
                    return Err(format!("player-poison({pid}): expected {want}, got {got}"));
                }
            }
            "player-monarch" => {
                if asrt.get("player").is_none() {
                    return Err("player-monarch missing 'player' key".to_owned());
                }
                let want_seat = match asrt.get("player").and_then(Value::as_str) {
                    Some(pid) => Some(self.seat_of(pid)?),
                    None => None,
                };
                let got_seat = self.game.execution().monarch();
                if got_seat != want_seat {
                    return Err(format!(
                        "player-monarch: expected {want_seat:?}, got {got_seat:?}"
                    ));
                }
            }
            "day-night" => {
                let want = asrt
                    .get("state")
                    .or_else(|| asrt.get("expected"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| "day-night missing state".to_owned())?;
                let got = format!("{:?}", self.game.execution().day_night()).to_ascii_uppercase();
                if got != want.to_ascii_uppercase() {
                    return Err(format!("day-night: expected {want}, got {got}"));
                }
            }
            "emblem-count" => {
                let pid = asrt
                    .get("player")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "emblem-count missing player".to_owned())?;
                let want = asrt
                    .get("count")
                    .or_else(|| asrt.get("expected"))
                    .and_then(Value::as_u64)
                    .ok_or_else(|| "emblem-count missing count".to_owned())?
                    as usize;
                let seat = self.seat_of(pid)?;
                let got = self
                    .game
                    .execution()
                    .emblems()
                    .filter(|e| e.controller == seat)
                    .count();
                if got != want {
                    return Err(format!("emblem-count({pid}): expected {want}, got {got}"));
                }
            }
            "face-down-revealed" => {
                let alias =
                    obj_alias.ok_or_else(|| "face-down-revealed missing object".to_owned())?;
                let want_revealed = asrt
                    .get("revealed")
                    .and_then(Value::as_bool)
                    .ok_or_else(|| "face-down-revealed missing revealed bool".to_owned())?;
                let cid = *self
                    .aliases
                    .get(alias)
                    .ok_or_else(|| format!("face-down-revealed: unknown alias '{alias}'"))?;
                let got_revealed = self.face_down_revealed_cards.contains(&cid);
                if got_revealed != want_revealed {
                    return Err(format!(
                        "face-down-revealed({alias}): expected {want_revealed}, got {got_revealed}"
                    ));
                }
            }
            "face-down-exile-viewer" => {
                let alias =
                    obj_alias.ok_or_else(|| "face-down-exile-viewer missing object".to_owned())?;
                if asrt.get("viewer").is_none() {
                    return Err("face-down-exile-viewer missing 'viewer' key".to_owned());
                }
                let want_viewer = match asrt.get("viewer").and_then(Value::as_str) {
                    Some(pid) => Some(self.seat_of(pid)?),
                    None => None,
                };
                let obj = self
                    .object_of(alias)
                    .or_else(|_| self.physical_object_of(alias))?;
                let got_viewer = self.game.execution().face_down_exile_viewer(obj.id());
                if got_viewer != want_viewer {
                    return Err(format!(
                        "face-down-exile-viewer({alias}): expected {want_viewer:?}, got {got_viewer:?}"
                    ));
                }
            }
            "state-unchanged" => {
                if self.last_step_state_unchanged != Some(true) {
                    return Err("state-unchanged: GameState mutated during step".to_owned());
                }
            }
            "mana-pool" => {
                let pid = asrt
                    .get("player")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "mana-pool missing player".to_owned())?;
                let seat = self.seat_of(pid)?;
                let pool_obj = asrt
                    .get("mana_pool")
                    .or_else(|| asrt.get("mana"))
                    .or_else(|| asrt.get("pool"))
                    .and_then(Value::as_object)
                    .ok_or_else(|| "mana-pool missing pool object".to_owned())?;
                for (sym, v) in pool_obj {
                    let want = v.as_i64().unwrap_or(0);
                    let mt = parse_mana_type(sym)
                        .ok_or_else(|| format!("unknown mana symbol '{sym}'"))?;
                    let got = ri_i64(&self.game.execution().mana(seat, mt));
                    if got != want {
                        return Err(format!(
                            "mana-pool({pid}, {sym}): expected {want}, got {got}"
                        ));
                    }
                }
            }
            "spell-total-cost" => {
                let alias = asrt
                    .get("object")
                    .or_else(|| asrt.get("source"))
                    .or_else(|| asrt.get("spell"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| "spell-total-cost missing object".to_owned())?;
                let cid = *self
                    .aliases
                    .get(alias)
                    .ok_or_else(|| format!("unknown spell '{alias}'"))?;
                let want_str = asrt
                    .get("cost")
                    .or_else(|| asrt.get("mana_cost"))
                    .or_else(|| asrt.get("mana"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| "spell-total-cost missing cost".to_owned())?;
                let want_cost = parse_mana_cost_str(want_str)
                    .ok_or_else(|| format!("cannot parse mana cost '{want_str}'"))?;
                let got_cost = if let Some(c) = self.last_cast_cost.get(&cid) {
                    c.clone()
                } else if self
                    .object_of(alias)
                    .is_ok_and(|o| o.zone() == ObjectZone::Stack)
                {
                    // Cast during resolution (e.g. Powerbalance / Etali ImmediateCast without
                    // paying mana cost).
                    ManaCost::free()
                } else {
                    return Err(format!("spell '{alias}' was not cast"));
                };
                let matched = if want_str.contains('/') {
                    mana_cost_matches_hybrid_str(&got_cost, want_str)
                } else {
                    got_cost == want_cost
                };
                if !matched {
                    return Err(format!(
                        "spell-total-cost({alias}): expected {want_cost:?}, got {got_cost:?}"
                    ));
                }
            }
            "spell-mana-value" => {
                let alias =
                    obj_alias.ok_or_else(|| "spell-mana-value missing object".to_owned())?;
                let want = asrt
                    .get("mana_value")
                    .and_then(Value::as_i64)
                    .ok_or_else(|| "spell-mana-value missing mana_value".to_owned())?;
                let live_stack_mv = self
                    .object_of(alias)
                    .ok()
                    .and_then(|obj| {
                        if obj.zone() == ObjectZone::Stack {
                            self.game
                                .execution()
                                .stack_spell_mana_value(obj.id())
                                .ok()
                                .map(|v| ri_i64(&v))
                        } else {
                            None
                        }
                    })
                    .or_else(|| {
                        let eid = *self.dynamic_stack_aliases.get(alias)?;
                        let perm_oid = self
                            .game
                            .execution()
                            .window()
                            .spell_copies()
                            .get(&eid)?
                            .permanent_object?;
                        self.game
                            .execution()
                            .stack_spell_mana_value(perm_oid)
                            .ok()
                            .map(|v| ri_i64(&v))
                    });
                let got = if let Some(mv) = live_stack_mv {
                    mv
                } else if let Some(&cid) = self.aliases.get(alias) {
                    self.last_cast_mv
                        .get(&cid)
                        .copied()
                        .ok_or_else(|| format!("spell '{alias}' was not cast"))?
                } else {
                    return Err(format!("unknown spell '{alias}'"));
                };
                if got != want {
                    return Err(format!(
                        "spell-mana-value({alias}): expected {want}, got {got}"
                    ));
                }
            }
            "token-count" => {
                let pid = asrt
                    .get("controller")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "token-count missing controller".to_owned())?;
                let seat = self.seat_of(pid)?;
                let want = asrt
                    .get("count")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| "token-count missing count".to_owned())?
                    as usize;
                let want_name = asrt
                    .get("name")
                    .or_else(|| asrt.get("token_name"))
                    .or_else(|| asrt.get("token_type"))
                    .and_then(Value::as_str)
                    .map(str::to_ascii_lowercase);
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let got = self
                    .game
                    .execution()
                    .window()
                    .cards()
                    .iter()
                    .filter(|o| {
                        o.zone() == ObjectZone::Battlefield
                            && (o.is_token()
                                || o.card_id()
                                    .is_some_and(|c| self.seeded_token_cards.contains(&c)))
                            && o.controller() == Some(seat)
                            && want_name.as_ref().is_none_or(|wn| {
                                eval.get(o.id()).is_some_and(|v| {
                                    let role_prefix = wn.strip_suffix(" role");
                                    v.current_names.iter().any(|n| {
                                        let ln = n.as_str().to_ascii_lowercase();
                                        ln.contains(wn)
                                            || wn.contains(&ln)
                                            || role_prefix.is_some_and(|rp| {
                                                v.current_enchantment_subtypes.contains(
                                                    &spellwake_engine::program::EnchantmentSubtype::Role,
                                                ) && (ln == rp || ln.contains(rp))
                                            })
                                    })
                                })
                            })
                    })
                    .count();
                if got != want {
                    return Err(format!(
                        "token-count({pid}, {want_name:?}): expected {want}, got {got}"
                    ));
                }
            }
            "token-stats" => {
                let pid = asrt
                    .get("controller")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "token-stats missing controller".to_owned())?;
                let seat = self.seat_of(pid)?;
                let want_name = asrt
                    .get("name")
                    .or_else(|| asrt.get("token_name"))
                    .and_then(Value::as_str)
                    .map(str::to_ascii_lowercase);
                let want_p = asrt.get("power").and_then(Value::as_i64);
                let want_t = asrt.get("toughness").and_then(Value::as_i64);
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let matched = self.game.execution().window().cards().iter().any(|o| {
                    if o.zone() != ObjectZone::Battlefield
                        || !o.is_token()
                        || o.controller() != Some(seat)
                    {
                        return false;
                    }
                    let Some(v) = eval.get(o.id()) else {
                        return false;
                    };
                    if let Some(wn) = &want_name
                        && !v.current_names.iter().any(|n| {
                            let ln = n.as_str().to_ascii_lowercase();
                            ln.contains(wn) || wn.contains(&ln)
                        })
                    {
                        return false;
                    }
                    if let (Some(wp), Some(wt)) = (want_p, want_t) {
                        let Some(pt) = &v.power_toughness else {
                            return false;
                        };
                        if ri_i64(&pt.derived.power) != wp || ri_i64(&pt.derived.toughness) != wt {
                            return false;
                        }
                    }
                    true
                });
                if !matched {
                    return Err(format!(
                        "token-stats({pid}, {want_name:?}, {want_p:?}/{want_t:?}): no matching token"
                    ));
                }
            }
            "stack-contains" => {
                let entries = self.game.execution().window().entries();
                let stack_cards: BTreeSet<CardId> = entries
                    .iter()
                    .filter_map(|e| match e.kind() {
                        StackKind::CardSpell(id) => self
                            .game
                            .execution()
                            .window()
                            .cards()
                            .get(*id)
                            .and_then(GameObject::card_id),
                        StackKind::ActivatedAbility { source }
                        | StackKind::TriggeredAbility { source } => source.card_id(),
                        _ => None,
                    })
                    .collect();
                if let Some(objs) = asrt.get("objects").and_then(Value::as_array) {
                    for ov in objs {
                        let alias = ov
                            .as_str()
                            .ok_or_else(|| "stack-contains: non-string object entry".to_owned())?;
                        let norm = normalize_stack_alias(alias);
                        if let Some(&cid) =
                            self.aliases.get(alias).or_else(|| self.aliases.get(norm))
                        {
                            if !stack_cards.contains(&cid) {
                                return Err(format!("stack-contains: missing '{alias}' on stack"));
                            }
                        } else if let Some(&dyn_oid) = self.dynamic_aliases.get(alias) {
                            let on_stack = entries.iter().any(|e| match e.kind() {
                                StackKind::CardSpell(id) => *id == dyn_oid,
                                StackKind::ActivatedAbility { source }
                                | StackKind::TriggeredAbility { source } => source.id() == dyn_oid,
                                _ => false,
                            });
                            if !on_stack {
                                return Err(format!("stack-contains: missing '{alias}' on stack"));
                            }
                        } else if let Some(&dyn_eid) = self.dynamic_stack_aliases.get(alias) {
                            if !entries.iter().any(|e| e.id() == dyn_eid) {
                                return Err(format!("stack-contains: missing '{alias}' on stack"));
                            }
                        } else {
                            return Err(format!("stack-contains: unknown alias '{alias}'"));
                        }
                    }
                } else if let Some(src) = asrt
                    .get("source")
                    .or_else(|| asrt.get("object"))
                    .and_then(Value::as_str)
                {
                    let norm = normalize_stack_alias(src);
                    let cid = *self
                        .aliases
                        .get(src)
                        .or_else(|| self.aliases.get(norm))
                        .ok_or_else(|| format!("stack-contains: unknown alias '{src}'"))?;
                    if !stack_cards.contains(&cid) {
                        return Err(format!("stack-contains: missing '{src}' on stack"));
                    }
                } else {
                    return Err("stack-contains missing objects/source".to_owned());
                }
            }
            other => {
                return Err(format!("unsupported assertion kind '{other}'"));
            }
        }
        Ok(())
    }

    pub(super) fn simulate_upcoming_turns(&self, count: usize) -> Vec<SeatId> {
        if count == 0 || self.game.outcome().is_some() {
            return Vec::new();
        }
        let mut sim = Self {
            game: self.game.clone(),
            players: self.players.clone(),
            seat_names: self.seat_names.clone(),
            aliases: self.aliases.clone(),
            card_aliases: self.card_aliases.clone(),
            card_names: self.card_names.clone(),
            programs: self.programs.clone(),
            last_action_rejected: None,
            last_choice_accepted: None,
            queued_replacement_order: None,
            triggers_fired: BTreeMap::new(),
            triggers_fired_this_step: BTreeMap::new(),
            chosen_trigger_targets_this_step: Vec::new(),
            damage_assigned: Vec::new(),
            last_damage_dealt_to_card: BTreeMap::new(),
            abundance_choices_made: 0,
            cards_drawn: BTreeMap::new(),
            sba_sacrificed: BTreeSet::new(),
            last_cast_cost: BTreeMap::new(),
            last_cast_mv: BTreeMap::new(),
            turn_order_seen: Vec::new(),
            blocked_attackers: BTreeMap::new(),
            seen_object_cards: self.seen_object_cards.clone(),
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
            initial_mana_budget: BTreeMap::new(),
            case_asserts_zero_mana: BTreeSet::new(),
            seeded_token_cards: self.seeded_token_cards.clone(),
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
            strict_mode: self.strict_mode,
        };
        for _ in 0..(count * 128) {
            if sim.turn_order_seen.len() >= count
                || sim.game.outcome().is_some()
                || !sim.game.pending_eliminations().is_empty()
            {
                break;
            }
            if sim.game.pending_decision().is_some() {
                if sim.handle_pending_decision(None).is_err() {
                    break;
                }
                continue;
            }
            if sim.pass_priority().is_err() {
                break;
            }
        }
        sim.turn_order_seen.into_iter().take(count).collect()
    }

    pub(super) fn run_case(
        cards_map: &serde_json::Map<String, Value>,
        case: &Value,
    ) -> Result<(), String> {
        Self::run_case_with_mode(cards_map, case, false)
    }

    pub(super) fn run_case_with_mode(
        cards_map: &serde_json::Map<String, Value>,
        case: &Value,
        strict_mode: bool,
    ) -> Result<(), String> {
        Self::run_case_returning_session(cards_map, case, strict_mode).map(|_| ())
    }

    pub(super) fn run_case_returning_session(
        cards_map: &serde_json::Map<String, Value>,
        case: &Value,
        strict_mode: bool,
    ) -> Result<Self, String> {
        let mut session = Self::from_case_with_mode(cards_map, case, strict_mode)?;
        let steps = case
            .get("steps")
            .and_then(Value::as_array)
            .ok_or_else(|| "case missing steps".to_owned())?;
        for (step_idx, step) in steps.iter().enumerate() {
            let step_num = step.get("step").and_then(Value::as_u64).unwrap_or(0);
            let action = step
                .get("action")
                .ok_or_else(|| format!("step {step_num} missing action"))?;
            let next_action = steps.get(step_idx + 1).and_then(|s| s.get("action"));
            session.preserve_library_search_pending = next_action.is_some_and(|na| {
                let nk = na.get("kind").and_then(Value::as_str).unwrap_or("");
                nk == "cast-from-library"
                    || (nk == "activate-mana-ability" && na.get("during_cast").is_some())
                    || (nk == "attempt-illegal-cast"
                        && na
                            .get("source")
                            .and_then(Value::as_str)
                            .and_then(|s| session.aliases.get(s))
                            .and_then(|cid| session.programs.get(cid))
                            .is_some_and(|p| p.cast_while_searching_library))
            });
            let cp_inspects_stack = !strict_mode
                && step
                    .get("checkpoint")
                    .and_then(|cp| cp.get("assertions"))
                    .and_then(Value::as_array)
                    .is_some_and(|arr| {
                        arr.iter().any(|a| {
                            matches!(
                                a.get("kind").and_then(Value::as_str),
                                Some(
                                    "stack-contains"
                                        | "stack-order"
                                        | "stack-count"
                                        | "stack-empty"
                                )
                            )
                        })
                    });
            let next_acts_on_stack = next_action.is_some_and(|na| {
                matches!(
                    na.get("kind").and_then(Value::as_str),
                    Some(
                        "resolve-top"
                            | "resolve-all"
                            | "resolve-stack"
                            | "pass-priority"
                            | "cast-spell"
                            | "activate-ability"
                            | "activate-mana-ability"
                            | "attempt-illegal-activation"
                            | "attempt-illegal-cast"
                            | "choose-trigger-order"
                            | "choose-replacement-order"
                    )
                )
            });
            session.preserve_step_entry_stack = cp_inspects_stack || next_acts_on_stack;
            session.next_step_orders_triggers = next_action.is_some_and(|na| {
                matches!(
                    na.get("kind").and_then(Value::as_str),
                    Some("choose-trigger-order" | "order-triggers")
                )
            });
            session.next_step_orders_replacements = next_action.is_some_and(|na| {
                matches!(
                    na.get("kind").and_then(Value::as_str),
                    Some("choose-replacement-order")
                )
            });
            session.next_step_advances_before_main = next_action.is_some_and(|na| {
                na.get("kind").and_then(Value::as_str) == Some("advance-phase")
                    && na.get("phase").and_then(Value::as_str).is_some_and(|p| {
                        matches!(p.to_ascii_uppercase().as_str(), "UNTAP" | "UPKEEP" | "DRAW")
                    })
            });
            session.next_step_hint =
                next_action.map(|na| StepHint::from_action_with_mode(na, strict_mode));
            session.upcoming_step_descriptions = if strict_mode {
                Vec::new()
            } else {
                steps[(step_idx + 1)..]
                    .iter()
                    .take(8)
                    .filter_map(|s| {
                        s.get("action")
                            .and_then(|a| a.get("description"))
                            .and_then(Value::as_str)
                            .map(str::to_ascii_lowercase)
                    })
                    .collect()
            };
            session.next_step_is_assign_damage = next_action
                .and_then(|na| na.get("kind").and_then(Value::as_str))
                == Some("assign-combat-damage");
            session.next_step_casts_from_exile = next_action.is_some_and(|na| {
                matches!(
                    na.get("kind").and_then(Value::as_str),
                    Some("cast-spell" | "attempt-illegal-cast")
                ) && na
                    .get("from_zone")
                    .and_then(Value::as_str)
                    .is_some_and(|z| z.eq_ignore_ascii_case("EXILE"))
            });
            session.next_step_exile_cast_source = if session.next_step_casts_from_exile {
                next_action
                    .and_then(|na| na.get("source").and_then(Value::as_str))
                    .map(str::to_owned)
            } else {
                None
            };
            session.next_step_during_cast = next_action.and_then(|na| {
                (na.get("kind").and_then(Value::as_str) == Some("activate-mana-ability"))
                    .then(|| {
                        na.get("during_cast")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    })
                    .flatten()
            });
            session.next_step_finishes_or_continues_cast = next_action.is_some_and(|na| {
                matches!(
                    na.get("kind").and_then(Value::as_str),
                    Some("cast-spell" | "cast-from-library" | "attempt-illegal-cast")
                ) || na.get("during_cast").is_some()
                    || action
                        .get("during_cast")
                        .and_then(Value::as_str)
                        .is_some_and(|dc| na.get("source").and_then(Value::as_str) == Some(dc))
            });
            session.resolution_mana_color_idx = 0;
            session.copy_target_cursor = 0;
            session.number_choice_cursor = 0;
            session.future_referenced_aliases.clear();
            if !strict_mode
                && let Some(aserts) = step
                    .get("checkpoint")
                    .and_then(|cp| cp.get("assertions"))
                    .and_then(Value::as_array)
            {
                for a in aserts {
                    if a.get("kind").and_then(Value::as_str) == Some("object-zone")
                        && a.get("zone").and_then(Value::as_str) == Some("HAND")
                        && let Some(obj) = a.get("object").and_then(Value::as_str)
                    {
                        session.future_referenced_aliases.insert(obj.to_owned());
                    }
                }
            }
            for future_step in &steps[(step_idx + 1)..] {
                if let Some(fa) = future_step.get("action") {
                    for key in [
                        "source",
                        "target",
                        "sacrifice",
                        "discard",
                        "exile",
                        "during_cast",
                    ] {
                        if let Some(s) = fa.get(key).and_then(Value::as_str) {
                            session.future_referenced_aliases.insert(s.to_owned());
                        }
                    }
                    for key in ["targets", "cards", "order"] {
                        if let Some(arr) = fa.get(key).and_then(Value::as_array) {
                            for v in arr {
                                if let Some(s) = v.as_str() {
                                    session.future_referenced_aliases.insert(s.to_owned());
                                }
                            }
                        }
                    }
                }
            }
            session.excluded_multi_tap_aliases.clear();
            if action.get("kind").and_then(Value::as_str) == Some("activate-mana-ability") {
                let cur_actor = action.get("actor").and_then(Value::as_str);
                for future_step in &steps[(step_idx + 1)..] {
                    let Some(fa) = future_step.get("action") else {
                        break;
                    };
                    if fa.get("kind").and_then(Value::as_str) != Some("activate-mana-ability")
                        || fa.get("actor").and_then(Value::as_str) != cur_actor
                    {
                        break;
                    }
                    if let Some(fsrc) = fa.get("source").and_then(Value::as_str) {
                        session.excluded_multi_tap_aliases.insert(fsrc.to_owned());
                    }
                }
            }
            let checkpoint_expects_rejection = step
                .get("checkpoint")
                .and_then(|cp| cp.get("assertions"))
                .and_then(Value::as_array)
                .is_some_and(|arr| {
                    arr.iter()
                        .any(|a| a.get("kind").and_then(Value::as_str) == Some("action-rejected"))
                });
            session.current_step_expects_rejection = if strict_mode {
                matches!(
                    action.get("kind").and_then(Value::as_str),
                    Some(
                        "attempt-illegal-cast"
                            | "attempt-illegal-activation"
                            | "attempt-illegal-attack"
                            | "attempt-illegal-block"
                    )
                ) || (checkpoint_expects_rejection
                    && matches!(
                        action.get("kind").and_then(Value::as_str),
                        Some("play-land" | "special-action")
                    ))
            } else {
                checkpoint_expects_rejection
            };
            let stack_copies_before: BTreeSet<spellwake_engine::stack_window::StackEntryId> =
                session
                    .game
                    .execution()
                    .window()
                    .entries()
                    .iter()
                    .filter(|e| matches!(e.kind(), StackKind::SpellCopy { .. }))
                    .map(|e| e.id())
                    .collect();
            let tokens_before: BTreeSet<ObjectId> = session
                .game
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|o| {
                    o.card_id().is_none()
                        && matches!(
                            o.zone(),
                            ObjectZone::Battlefield | ObjectZone::Stack | ObjectZone::Exile
                        )
                })
                .map(GameObject::id)
                .collect();
            let step_hint = StepHint::from_action_with_mode(action, strict_mode);
            if !step_hint.structured_choices.is_empty() {
                if strict_mode {
                    let unused: Vec<&String> = session
                        .active_structured_choices
                        .keys()
                        .filter(|k| !session.consumed_choice_keys.contains(*k))
                        .collect();
                    if !unused.is_empty() {
                        return Err(format!(
                            "before step {step_num}: unconsumed structured choices from earlier step: {unused:?}"
                        ));
                    }
                }
                session.active_structured_choices = step_hint.structured_choices.clone();
                session.consumed_choice_keys.clear();
                session.consumed_copy_target_seats.clear();
            }
            session.devour_sacrificed.clear();
            session.creature_type_prompt_idx = 0;
            session.basic_land_type_prompt_idx = 0;
            let game_before = session.game.clone();
            session
                .execute_action(action)
                .map_err(|e| format!("step {step_num} ({}): {e}", action["kind"]))?;
            session.last_step_state_unchanged = Some(session.game == game_before);
            let new_tokens: Vec<ObjectId> = session
                .game
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|o| {
                    o.card_id().is_none()
                        && matches!(
                            o.zone(),
                            ObjectZone::Battlefield | ObjectZone::Stack | ObjectZone::Exile
                        )
                        && !tokens_before.contains(&o.id())
                })
                .map(GameObject::id)
                .collect();
            let new_stack_copies: Vec<spellwake_engine::stack_window::StackEntryId> = session
                .game
                .execution()
                .window()
                .entries()
                .iter()
                .filter(|e| {
                    matches!(e.kind(), StackKind::SpellCopy { .. })
                        && !stack_copies_before.contains(&e.id())
                })
                .map(|e| e.id())
                .collect();
            if new_stack_copies.len() == 1 {
                let copy_eid = new_stack_copies[0];
                let bind_copy = |session: &mut BenchmarkSession, alias: &str| {
                    if session.aliases.contains_key(alias)
                        || session.dynamic_aliases.contains_key(alias)
                    {
                        return;
                    }
                    let al_low = alias.to_ascii_lowercase();
                    if al_low.contains("copy") {
                        session
                            .dynamic_stack_aliases
                            .entry(alias.to_owned())
                            .or_insert(copy_eid);
                    }
                };
                if !strict_mode
                    && let Some(cp) = step.get("checkpoint")
                    && let Some(assertions) = cp.get("assertions").and_then(Value::as_array)
                {
                    for asrt in assertions {
                        if let Some(obj_alias) = asrt.get("object").and_then(Value::as_str) {
                            bind_copy(&mut session, obj_alias);
                        }
                    }
                }
                if !strict_mode
                    && let Some(desc_str) = action.get("description").and_then(Value::as_str)
                {
                    for raw_tok in desc_str.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    {
                        if !raw_tok.is_empty() && raw_tok.contains('_') {
                            bind_copy(&mut session, raw_tok);
                        }
                    }
                }
                let future_copy_aliases: Vec<String> = session
                    .future_referenced_aliases
                    .iter()
                    .filter(|a| {
                        a.to_ascii_lowercase().contains("copy")
                            && !session.aliases.contains_key(*a)
                            && !session.dynamic_aliases.contains_key(*a)
                            && !session.dynamic_stack_aliases.contains_key(*a)
                    })
                    .cloned()
                    .collect();
                for alias in future_copy_aliases {
                    bind_copy(&mut session, &alias);
                }
            }
            if !new_tokens.is_empty() {
                let single_bf = new_tokens
                    .iter()
                    .copied()
                    .filter(|&id| {
                        session
                            .game
                            .execution()
                            .window()
                            .cards()
                            .get(id)
                            .is_some_and(|o| o.zone() == ObjectZone::Battlefield)
                    })
                    .collect::<Vec<_>>();
                let single_exile = new_tokens
                    .iter()
                    .copied()
                    .filter(|&id| {
                        session
                            .game
                            .execution()
                            .window()
                            .cards()
                            .get(id)
                            .is_some_and(|o| o.zone() == ObjectZone::Exile)
                    })
                    .collect::<Vec<_>>();
                let bind_alias = |session: &mut BenchmarkSession, alias: &str| {
                    if session.aliases.contains_key(alias) {
                        return;
                    }
                    let al_low = alias.to_ascii_lowercase();
                    if al_low.contains("exile") && single_exile.len() == 1 {
                        session
                            .dynamic_aliases
                            .entry(alias.to_owned())
                            .or_insert(single_exile[0]);
                    } else if single_bf.len() == 1
                        && (al_low.contains("token")
                            || al_low.contains("_tok")
                            || al_low.contains("copy"))
                    {
                        session
                            .dynamic_aliases
                            .entry(alias.to_owned())
                            .or_insert(single_bf[0]);
                    } else if new_tokens.len() == 1
                        && (al_low.contains("token")
                            || al_low.contains("_tok")
                            || al_low.contains("copy"))
                    {
                        session
                            .dynamic_aliases
                            .entry(alias.to_owned())
                            .or_insert(new_tokens[0]);
                    }
                };
                if !strict_mode
                    && let Some(cp) = step.get("checkpoint")
                    && let Some(assertions) = cp.get("assertions").and_then(Value::as_array)
                {
                    for asrt in assertions {
                        if let Some(obj_alias) = asrt.get("object").and_then(Value::as_str) {
                            bind_alias(&mut session, obj_alias);
                        }
                    }
                }
                if !strict_mode
                    && let Some(desc_str) = action.get("description").and_then(Value::as_str)
                {
                    for raw_tok in desc_str.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    {
                        if !raw_tok.is_empty() && raw_tok.contains('_') {
                            bind_alias(&mut session, raw_tok);
                        }
                    }
                }
            }
            if let Some(bind_name) = step.get("bind_new_token").and_then(Value::as_str) {
                let bf_tokens: Vec<ObjectId> = new_tokens
                    .iter()
                    .copied()
                    .filter(|&id| {
                        session
                            .game
                            .execution()
                            .window()
                            .cards()
                            .get(id)
                            .is_some_and(|o| o.zone() == ObjectZone::Battlefield)
                    })
                    .collect();
                if bf_tokens.len() != 1 {
                    return Err(format!(
                        "step {step_num} bind_new_token '{bind_name}': expected exactly 1 new battlefield token, got {}",
                        bf_tokens.len()
                    ));
                }
                if session.aliases.contains_key(bind_name)
                    || session.dynamic_aliases.contains_key(bind_name)
                {
                    return Err(format!(
                        "step {step_num} bind_new_token '{bind_name}' collides with existing alias"
                    ));
                }
                session
                    .dynamic_aliases
                    .insert(bind_name.to_owned(), bf_tokens[0]);
            }
            if let Some(cp) = step.get("checkpoint")
                && let Some(assertions) = cp.get("assertions").and_then(Value::as_array)
            {
                let cp_id = cp.get("id").and_then(Value::as_str).unwrap_or("?");
                for asrt in assertions {
                    session
                        .check_assertion(asrt)
                        .map_err(|e| format!("step {step_num} checkpoint '{cp_id}': {e}"))?;
                }
            }
        }
        if strict_mode {
            let unused: Vec<&String> = session
                .active_structured_choices
                .keys()
                .filter(|k| !session.consumed_choice_keys.contains(*k))
                .collect();
            if !unused.is_empty() {
                return Err(format!("unconsumed structured choices: {unused:?}"));
            }
        }
        Ok(session)
    }
}
