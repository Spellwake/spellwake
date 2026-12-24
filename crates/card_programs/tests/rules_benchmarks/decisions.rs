use super::*;

impl BenchmarkSession {
    pub(super) fn object_matches_hint(&self, oid: ObjectId, text_lower: &str) -> bool {
        if let Some(alias) = self.alias_of_object(oid)
            && !alias.is_empty()
            && text_lower.contains(&alias.to_ascii_lowercase())
        {
            return true;
        }
        if let Some(name) = self.name_of_object(oid)
            && !name.is_empty()
        {
            let name_low = name.to_ascii_lowercase();
            if text_lower.contains(&name_low) {
                return true;
            }
            if name_low.contains(" // ")
                && name_low
                    .split(" // ")
                    .any(|part| !part.is_empty() && text_lower.contains(part.trim()))
            {
                return true;
            }
        }
        false
    }

    pub(super) fn pick_object_from_hint(
        &self,
        domain: &[ObjectId],
        hint: Option<&StepHint>,
    ) -> Option<ObjectId> {
        let h = hint?;
        // 1. Explicit search_choice / target / targets / sacrifice alias match
        let mut candidates: Vec<&str> = Vec::new();
        if let Some(sc) = &h.search_choice {
            candidates.push(sc.as_str());
        }
        if let Some(sac) = &h.sacrifice {
            candidates.push(sac.as_str());
        }
        candidates.extend(h.all_target_aliases());
        for alias in candidates {
            if let Ok(obj) = self.object_of(alias)
                && domain.contains(&obj.id())
            {
                return Some(obj.id());
            }
            let low = alias.to_ascii_lowercase();
            if let Some(&found) = domain
                .iter()
                .find(|&&id| self.object_matches_hint(id, &low))
            {
                return Some(found);
            }
        }
        // 2. Description substring match: isolate positive choice clause first, and
        // prefer exact alias matches over printed card name matches (e.g. `gy_forest` vs `Forest`).
        let desc_low = h.description.to_ascii_lowercase();
        if !desc_low.is_empty() {
            let positive_clause = Self::positive_choice_clause(&desc_low);
            for hay in [positive_clause, desc_low.as_str()] {
                if hay.is_empty() {
                    continue;
                }
                if let Some(&found) = domain.iter().find(|&&id| {
                    self.alias_of_object(id)
                        .is_some_and(|a| hay.contains(&a.to_ascii_lowercase()))
                }) {
                    return Some(found);
                }
                if let Some(&found) = domain.iter().find(|&&id| self.object_matches_hint(id, hay)) {
                    return Some(found);
                }
            }
        }
        None
    }

    pub(super) fn positive_choice_clause(desc_low: &str) -> &str {
        let mut slice = desc_low;
        for marker in [
            "chooses ",
            "choose ",
            "targeting ",
            "targets ",
            "target ",
            "deals 1 damage to ",
            "deals damage to ",
            "damage to ",
            "attach to ",
            "attaches to ",
            "returns ",
        ] {
            if let Some(pos) = slice.rfind(marker) {
                slice = &slice[pos + marker.len()..];
                break;
            }
        }
        for stop in [" instead of ", " rather than ", ", not ", " not "] {
            if let Some(pos) = slice.find(stop) {
                slice = &slice[..pos];
            }
        }
        slice.trim()
    }

    pub(super) fn pick_target_from_hint(
        &self,
        domain: &[TargetRef],
        hint: Option<&StepHint>,
    ) -> Option<TargetRef> {
        let h = hint?;
        for alias in h.all_target_aliases() {
            if let Ok(tr) = self.resolve_target(alias)
                && domain.contains(&tr)
            {
                return Some(tr);
            }
        }
        let desc_low = h.description.to_ascii_lowercase();
        if !desc_low.is_empty() {
            let positive_clause = Self::positive_choice_clause(&desc_low);
            for hay in [positive_clause, desc_low.as_str()] {
                if hay.is_empty() {
                    continue;
                }
                // Pass 1: exact alias or explicit "player <name>" match.
                for &tr in domain {
                    match tr {
                        TargetRef::Object(oid)
                            if self
                                .alias_of_object(oid)
                                .is_some_and(|a| hay.contains(&a.to_ascii_lowercase())) =>
                        {
                            return Some(tr);
                        }
                        TargetRef::Player(s) => {
                            if let Some(pname) = self.seat_names.get(&s)
                                && hay.contains(&format!("player {}", pname.to_ascii_lowercase()))
                            {
                                return Some(tr);
                            }
                        }
                        _ => {}
                    }
                }
                // Pass 2: card name match.
                for &tr in domain {
                    if let TargetRef::Object(oid) = tr
                        && self.object_matches_hint(oid, hay)
                    {
                        return Some(tr);
                    }
                }
            }
        }
        None
    }

    pub(super) fn structured_choice(&self, hint: Option<&StepHint>, key: &str) -> Option<Value> {
        hint.and_then(|h| h.structured_choices.get(key))
            .or_else(|| self.active_structured_choices.get(key))
            .cloned()
    }

    pub(super) fn mark_choice_consumed(&mut self, key: &str) {
        self.consumed_choice_keys.insert(key.to_owned());
    }

    pub(super) fn pick_entry_choice(
        &mut self,
        rule: EntryTap,
        chooser: SeatId,
        eligible_reveals: &[ObjectId],
        card_names: &[spellwake_contracts::names::EnglishCardName],
        hint: Option<&StepHint>,
    ) -> EntryChoice {
        let desc_low = if self.strict_mode {
            String::new()
        } else {
            hint.map(|h| h.description.to_ascii_lowercase())
                .unwrap_or_default()
        };
        match rule {
            EntryTap::ReadAhead { final_chapter } => {
                let mut ch = 1u8;
                if desc_low.contains("chooses chapter 1") || desc_low.contains("choose chapter 1") {
                    ch = 1;
                } else if desc_low.contains("chooses chapter 2")
                    || desc_low.contains("choose chapter 2")
                {
                    ch = 2.min(final_chapter);
                } else if desc_low.contains("chooses chapter 3")
                    || desc_low.contains("choose chapter 3")
                    || desc_low.contains("chapter 3")
                    || desc_low.contains("chapter iii")
                {
                    ch = 3.min(final_chapter);
                } else if desc_low.contains("chapter 2") || desc_low.contains("chapter ii") {
                    ch = 2.min(final_chapter);
                }
                EntryChoice::Chapter(ch.max(1))
            }
            EntryTap::AlwaysChooseColor | EntryTap::ChooseColor => {
                let structured_color = hint.and_then(|h| h.chosen_color.as_deref()).and_then(|c| {
                    match c.trim().to_ascii_lowercase().as_str() {
                        "w" | "white" => Some(ManaType::White),
                        "u" | "blue" => Some(ManaType::Blue),
                        "b" | "black" => Some(ManaType::Black),
                        "r" | "red" => Some(ManaType::Red),
                        "g" | "green" => Some(ManaType::Green),
                        _ => None,
                    }
                });
                let color = structured_color.unwrap_or_else(|| {
                    if desc_low.contains("white") {
                        ManaType::White
                    } else if desc_low.contains("blue") {
                        ManaType::Blue
                    } else if desc_low.contains("black") {
                        ManaType::Black
                    } else if desc_low.contains("red") {
                        ManaType::Red
                    } else if desc_low.contains("green") {
                        ManaType::Green
                    } else {
                        ManaType::Blue
                    }
                });
                EntryChoice::Color(color)
            }
            EntryTap::AlwaysChooseColorExcept(excl) | EntryTap::ChooseColorExcept(excl) => {
                let color = [
                    ManaType::White,
                    ManaType::Blue,
                    ManaType::Black,
                    ManaType::Red,
                    ManaType::Green,
                ]
                .into_iter()
                .find(|&c| c != excl)
                .unwrap_or(ManaType::Blue);
                EntryChoice::Color(color)
            }
            EntryTap::ChooseCreatureType => {
                let vocab = benchmark_vocab();
                if let Some(raw) = hint.and_then(|h| h.chosen_type.as_deref())
                    && let Some(cid) = vocab.resolve_label(raw)
                {
                    return EntryChoice::CreatureType(cid);
                }
                let mut chosen = vocab
                    .members()
                    .first()
                    .and_then(|m| vocab.resolve_label(m))
                    .expect("non-empty creature vocabulary");
                for label in vocab.members() {
                    if desc_low.contains(&label.to_ascii_lowercase())
                        && let Some(cid) = vocab.resolve_label(label)
                    {
                        chosen = cid;
                        break;
                    }
                }
                EntryChoice::CreatureType(chosen)
            }
            EntryTap::ChooseCardName
            | EntryTap::ChooseNonlandCardName
            | EntryTap::ChooseCreatureCardName => {
                let choice_low = hint
                    .and_then(|h| h.choice.as_deref())
                    .map(str::to_ascii_lowercase);
                let idx = choice_low
                    .as_deref()
                    .and_then(|cl| {
                        card_names
                            .iter()
                            .position(|n| n.as_str().eq_ignore_ascii_case(cl))
                            .or_else(|| {
                                card_names
                                    .iter()
                                    .position(|n| cl.contains(&n.as_str().to_ascii_lowercase()))
                            })
                    })
                    .or_else(|| {
                        card_names
                            .iter()
                            .position(|n| desc_low.contains(&n.as_str().to_ascii_lowercase()))
                    })
                    .unwrap_or(0);
                EntryChoice::CardName(CardNameIndex(idx))
            }
            EntryTap::ChooseOpponent | EntryTap::ChoosePlayer => {
                let opp = self
                    .players
                    .values()
                    .copied()
                    .find(|&s| s != chooser)
                    .unwrap_or(chooser);
                EntryChoice::Opponent(opp)
            }
            EntryTap::ChooseTwoPlayers => {
                let seats: Vec<SeatId> = self.players.values().copied().collect();
                let a = seats.first().copied().unwrap_or(chooser);
                let b = seats.get(1).copied().unwrap_or(a);
                EntryChoice::Players([a, b])
            }
            other => {
                if !eligible_reveals.is_empty() {
                    EntryChoice::Reveal(eligible_reveals.first().copied())
                } else if let Some(labels) = other.option_labels() {
                    let explicit_opt = hint
                        .and_then(|h| h.chosen_type.as_deref().or(h.choice.as_deref()))
                        .or_else(|| {
                            self.last_step_hint
                                .as_ref()
                                .and_then(|h| h.chosen_type.as_deref().or(h.choice.as_deref()))
                        });
                    let idx = explicit_opt
                        .and_then(|raw| {
                            labels
                                .iter()
                                .position(|l| l.eq_ignore_ascii_case(raw.trim()))
                        })
                        .or_else(|| {
                            labels
                                .iter()
                                .position(|l| desc_low.contains(&l.to_ascii_lowercase()))
                        })
                        .unwrap_or(0);
                    EntryChoice::OptionIndex(idx as u8)
                } else if let Some(pay) = self
                    .structured_choice(hint, "shock_pay_life")
                    .and_then(|v| v.as_bool())
                {
                    self.mark_choice_consumed("shock_pay_life");
                    EntryChoice::PayLife(pay)
                } else {
                    EntryChoice::PayLife(
                        !desc_low.contains("decline") && !desc_low.contains("don't pay"),
                    )
                }
            }
        }
    }

    pub(super) fn choose_replacement_application(
        &self,
        apps: &[spellwake_engine::damage::DamageApplication],
        hint: &str,
    ) -> Option<spellwake_engine::damage::DamageApplication> {
        let hint_lower = hint.to_ascii_lowercase();
        let first_part = hint_lower
            .split("before")
            .next()
            .unwrap_or(&hint_lower)
            .split("then")
            .next()
            .unwrap_or(&hint_lower);
        let cards = self.game.execution().window().cards();
        for app in apps {
            let src_obj = match app.effect {
                DamageEffectId::StaticModify(source, _)
                | DamageEffectId::StaticDouble(source)
                | DamageEffectId::StaticPrevention(source)
                | DamageEffectId::StaticPreventionWithExile(source, _)
                | DamageEffectId::DoubleDamageFromEquippedCreature(source)
                | DamageEffectId::DoubleDamageToEquippedCreature(source) => Some(source),
                _ => None,
            };
            if let Some(obj_id) = src_obj
                && let Some(obj) = cards.get(obj_id)
                && let Some(cid) = obj.card_id()
            {
                let alias = self
                    .card_aliases
                    .get(&cid)
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                let name = self
                    .card_names
                    .get(&cid)
                    .map(|s| s.to_ascii_lowercase())
                    .unwrap_or_default();
                if (!alias.is_empty() && first_part.contains(&alias))
                    || (!name.is_empty() && first_part.contains(&name))
                {
                    return Some(*app);
                }
            }
        }
        apps.first().copied()
    }

    pub(super) fn handle_pending_decision(
        &mut self,
        hint: Option<&StepHint>,
    ) -> Result<bool, String> {
        let Some(pending) = self.game.pending_decision().cloned() else {
            return Ok(false);
        };
        let chooser = pending.chooser();
        let mut dec_id = pending.id();
        let desc_low = if self.strict_mode {
            String::new()
        } else {
            hint.map(|h| h.description.to_ascii_lowercase())
                .unwrap_or_default()
        };

        let choice = match pending.frame() {
            RuleFrame::Checks(check) => match check {
                CheckDecision::GraveyardOrder(domain) => {
                    DecisionReply::OrderGraveyard(domain.domain().to_vec())
                }
                CheckDecision::CleanupDiscard(domain) | CheckDecision::CleanupSelect(domain) => {
                    let take = domain.required().min(domain.domain().len());
                    let mut chosen = Vec::new();
                    if let Some(arr) = self
                        .structured_choice(hint, "discard")
                        .and_then(|v| v.as_array().cloned())
                    {
                        self.mark_choice_consumed("discard");
                        for v in &arr {
                            if chosen.len() >= take {
                                break;
                            }
                            if let Some(alias) = v.as_str() {
                                let obj = self.object_of(alias)?;
                                if !domain.domain().contains(&obj.id()) {
                                    return Err(format!(
                                        "structured discard alias '{alias}' not in CleanupDiscard domain"
                                    ));
                                }
                                if !chosen.contains(&obj.id()) {
                                    chosen.push(obj.id());
                                }
                            }
                        }
                    }
                    if let Some(h) = hint {
                        for alias in h.all_target_aliases() {
                            if chosen.len() >= take {
                                break;
                            }
                            if let Ok(obj) = self.object_of(alias)
                                && domain.domain().contains(&obj.id())
                                && !chosen.contains(&obj.id())
                            {
                                chosen.push(obj.id());
                            }
                        }
                    }
                    if !desc_low.is_empty() {
                        for &oid in domain.domain() {
                            if chosen.len() >= take {
                                break;
                            }
                            if !chosen.contains(&oid)
                                && (self
                                    .alias_of_object(oid)
                                    .is_some_and(|a| desc_low.contains(&a.to_ascii_lowercase()))
                                    || self.object_matches_hint(oid, &desc_low))
                            {
                                chosen.push(oid);
                            }
                        }
                    }
                    // Prefer discarding unaliased filler / dead cards not referenced by any future
                    // step before cards needed in subsequent steps (CR 514.1).
                    for prefer_unreferenced in [true, false] {
                        for &oid in domain.domain() {
                            if chosen.len() >= take {
                                break;
                            }
                            if chosen.contains(&oid) {
                                continue;
                            }
                            if prefer_unreferenced
                                && self
                                    .alias_of_object(oid)
                                    .is_some_and(|a| self.future_referenced_aliases.contains(&a))
                            {
                                continue;
                            }
                            chosen.push(oid);
                        }
                    }
                    DecisionReply::Discard(chosen)
                }
                CheckDecision::ReturnCommanders(domain) => {
                    if let Some(ret) = self
                        .structured_choice(hint, "return_commander")
                        .and_then(|v| v.as_bool())
                    {
                        self.mark_choice_consumed("return_commander");
                        if ret {
                            DecisionReply::ReturnCommanders(domain.domain().to_vec())
                        } else {
                            DecisionReply::ReturnCommanders(vec![])
                        }
                    } else if self.strict_mode {
                        DecisionReply::ReturnCommanders(domain.domain().to_vec())
                    } else {
                        let wants_command_zone = desc_low.contains("command zone")
                            || desc_low.contains("903.9a")
                            || desc_low.contains("returns to command");
                        if !wants_command_zone
                            && (desc_low.contains("decline")
                                || desc_low.contains("leave it in")
                                || desc_low.contains("leaves it in")
                                || desc_low.contains("stays in graveyard")
                                || desc_low.contains("stays in exile")
                                || desc_low.contains("otherworldly")
                                || desc_low.contains("ephemerate")
                                || desc_low.contains("blink")
                                || desc_low.contains("exiles ragnarok"))
                        {
                            DecisionReply::ReturnCommanders(vec![])
                        } else {
                            DecisionReply::ReturnCommanders(domain.domain().to_vec())
                        }
                    }
                }
                CheckDecision::Legend(frame) => {
                    let conflict = frame
                        .conflicts()
                        .first()
                        .ok_or_else(|| "empty LegendChoice conflicts".to_owned())?;
                    // Prefer explicitly named "keep <alias>" / "keeping <alias>"; or exclude
                    // explicitly named "puts <alias> into graveyard" / "<alias> dies"; otherwise keep oldest.
                    let legend_keep_from = |h: &StepHint| -> Option<ObjectId> {
                        if let Some(ch) = h.choice.as_deref() {
                            let cl = ch.to_ascii_lowercase();
                            if cl.contains("token")
                                && let Some(&oid) = conflict.domain().iter().find(|&&oid| {
                                    self.game
                                        .execution()
                                        .window()
                                        .cards()
                                        .get(oid)
                                        .is_some_and(GameObject::is_token)
                                })
                            {
                                return Some(oid);
                            }
                            if let Some(&oid) = conflict.domain().iter().find(|&&oid| {
                                self.alias_of_object(oid).is_some_and(|a| {
                                    a.eq_ignore_ascii_case(ch)
                                        || cl.contains(&a.to_ascii_lowercase())
                                })
                            }) {
                                return Some(oid);
                            }
                        }
                        let hd = h.description.to_ascii_lowercase();
                        let keep_clause = hd
                            .find("keeping ")
                            .map(|i| &hd[i + 8..])
                            .or_else(|| hd.find("keeps ").map(|i| &hd[i + 6..]))
                            .or_else(|| hd.find("keep ").map(|i| &hd[i + 5..]));
                        if let Some(clause) = keep_clause {
                            let mut end = clause
                                .find(&[')', ',', ';', '.'][..])
                                .unwrap_or(clause.len());
                            for sep in [
                                " and ",
                                " while ",
                                " instead of ",
                                " putting ",
                                " sending ",
                                " binning ",
                            ] {
                                if let Some(pos) = clause[..end].find(sep) {
                                    end = pos;
                                }
                            }
                            let sub = clause[..end].trim();
                            // Match explicit numbered aliases like "deadpool #2" -> "deadpool_2".
                            let normalized = sub.replace(" #", "_");
                            if let Some((_, oid)) = conflict
                                .domain()
                                .iter()
                                .filter_map(|&oid| {
                                    let a = self.alias_of_object(oid)?;
                                    let al = a.to_ascii_lowercase();
                                    let pos = sub.find(&al).or_else(|| normalized.find(&al))?;
                                    Some((pos, oid))
                                })
                                .min_by_key(|&(pos, _)| pos)
                            {
                                return Some(oid);
                            }
                            if sub.contains("token")
                                && let Some(&oid) = conflict.domain().iter().find(|&&oid| {
                                    self.game
                                        .execution()
                                        .window()
                                        .cards()
                                        .get(oid)
                                        .is_some_and(GameObject::is_token)
                                })
                            {
                                return Some(oid);
                            }
                            if sub.contains("original") {
                                return conflict.domain().iter().copied().min();
                            }
                            return self.pick_object_from_hint(conflict.domain(), Some(h));
                        }
                        None
                    };
                    let explicit_keep = hint
                        .and_then(legend_keep_from)
                        .or_else(|| self.last_step_hint.as_ref().and_then(legend_keep_from))
                        .or_else(|| {
                            if !desc_low.is_empty() {
                                let victim = conflict.domain().iter().copied().find(|&oid| {
                                    self.alias_of_object(oid).is_some_and(|a| {
                                        let al = a.to_ascii_lowercase();
                                        let dies_not_trigger = {
                                            let pat = format!("{al} dies");
                                            desc_low.match_indices(&pat).any(|(pos, _)| {
                                                let rest = &desc_low[pos + pat.len()..];
                                                !rest.starts_with(" trigger")
                                                    && !rest.starts_with(" ability")
                                            })
                                        };
                                        let enters_and_dies = desc_low
                                            .find(&format!("{al} enters"))
                                            .is_some_and(|pos| {
                                                desc_low[pos..].contains("dies to legend")
                                                    || desc_low[pos..].contains("and dies")
                                            });
                                        desc_low.contains(&format!("puts {al} into"))
                                            || desc_low
                                                .contains(&format!("puts original {al} into"))
                                            || desc_low.contains(&format!("put {al} into"))
                                            || desc_low
                                                .contains(&format!("sends {al} to graveyard"))
                                            || desc_low.contains(&format!(
                                                "sends original {al} to graveyard"
                                            ))
                                            || desc_low.contains(&format!("bins {al}"))
                                            || desc_low.contains(&format!("bins original {al}"))
                                            || dies_not_trigger
                                            || enters_and_dies
                                            || desc_low.contains(&format!("sacrifices {al}"))
                                    })
                                });
                                victim.and_then(|v| {
                                    conflict.domain().iter().copied().find(|&oid| oid != v)
                                })
                            } else {
                                None
                            }
                        });
                    let keep = explicit_keep
                        .or_else(|| conflict.domain().iter().copied().min())
                        .ok_or_else(|| "empty LegendConflict domain".to_owned())?;
                    self.last_choice_accepted = Some(chooser);
                    DecisionReply::KeepLegend {
                        conflict: conflict.id(),
                        keep,
                    }
                }
                CheckDecision::AssignSector(_) => DecisionReply::OptionIndex(0),
                CheckDecision::BattleProtector(frame) => {
                    let opp = frame
                        .domain()
                        .first()
                        .copied()
                        .ok_or_else(|| "empty BattleProtector domain".to_owned())?;
                    DecisionReply::OpponentChoice(opp)
                }
            },
            RuleFrame::Triggers(order) => {
                let mut ordered = order.instances().to_vec();
                let mut prose_order: Vec<String> = if hint.is_some_and(|h| h.order.is_empty())
                    && ordered.len() > 1
                    && let Some(pos) = desc_low.find(" above ")
                {
                    let before = desc_low[..pos].trim();
                    let after = desc_low[pos + 7..].trim();
                    let top_clause = before
                        .rsplit(&[';', ',', '.'][..])
                        .next()
                        .unwrap_or(before)
                        .trim();
                    let bot_clause = after
                        .split(&[';', ',', '.'][..])
                        .next()
                        .unwrap_or(after)
                        .trim();
                    let waiting: Vec<_> = self.game.execution().waiting_triggers().collect();
                    let matches_clause =
                        |tid: spellwake_engine::occurrence::TriggerInstanceId, clause: &str| {
                            waiting.iter().find(|w| w.id == tid).is_some_and(|wi| {
                                wi.source.object.card_id().is_some_and(|cid| {
                                    self.card_aliases
                                        .get(&cid)
                                        .is_some_and(|a| clause.contains(&a.to_ascii_lowercase()))
                                        || self.card_names.get(&cid).is_some_and(|n| {
                                            clause.contains(&n.to_ascii_lowercase())
                                        })
                                })
                            })
                        };
                    let top_hits = ordered
                        .iter()
                        .filter(|&&tid| matches_clause(tid, top_clause))
                        .count();
                    let bot_hits = ordered
                        .iter()
                        .filter(|&&tid| matches_clause(tid, bot_clause))
                        .count();
                    if top_hits > 0 && bot_hits > 0 {
                        vec![top_clause.to_owned(), bot_clause.to_owned()]
                    } else {
                        Vec::new()
                    }
                } else {
                    Vec::new()
                };
                if prose_order.is_empty()
                    && hint.is_none_or(|h| h.order.is_empty())
                    && ordered.len() > 1
                    && !self.upcoming_step_descriptions.is_empty()
                {
                    let waiting: Vec<_> = self.game.execution().waiting_triggers().collect();
                    let mut scored: Vec<((usize, usize), String)> = Vec::new();
                    for &tid in &ordered {
                        if let Some(wi) = waiting.iter().find(|w| w.id == tid)
                            && let Some(cid) = wi.source.object.card_id()
                        {
                            let alias = self
                                .card_aliases
                                .get(&cid)
                                .map(|s| s.to_ascii_lowercase())
                                .unwrap_or_default();
                            let cname = self
                                .card_names
                                .get(&cid)
                                .map(|s| s.to_ascii_lowercase())
                                .unwrap_or_default();
                            let mut first_hit: Option<((usize, usize), String)> = None;
                            for (step_off, step_desc) in
                                self.upcoming_step_descriptions.iter().enumerate()
                            {
                                let pos_a = (!alias.is_empty())
                                    .then(|| step_desc.find(&alias))
                                    .flatten();
                                let pos_n = (!cname.is_empty())
                                    .then(|| step_desc.find(&cname))
                                    .flatten();
                                // Prefer alias match over generic card-name match when multiple
                                // permanents share the same card name (e.g. mirror_1..mirror_4).
                                let best = match (pos_a, pos_n) {
                                    (Some(a), _) => Some(((step_off, a), alias.clone())),
                                    (None, Some(b)) => Some(((step_off, b), cname.clone())),
                                    (None, None) => None,
                                };
                                if best.is_some() {
                                    first_hit = best;
                                    break;
                                }
                            }
                            if let Some(hit) = first_hit {
                                scored.push(hit);
                            }
                        }
                    }
                    scored.sort_by_key(|(pos, _)| *pos);
                    prose_order = scored.into_iter().map(|(_, k)| k).collect();
                }
                let eff_order: &[String] = if let Some(h) = hint
                    && !h.order.is_empty()
                {
                    &h.order
                } else {
                    &prose_order
                };
                if !eff_order.is_empty() && ordered.len() > 1 {
                    // `eff_order` is top-to-bottom stack order; `OrderTriggers` expects
                    // bottom-to-top order (earlier in `eff_order` = later in `OrderTriggers`).
                    let waiting: Vec<_> = self.game.execution().waiting_triggers().collect();
                    let rank_of = |tid: spellwake_engine::occurrence::TriggerInstanceId| -> usize {
                        let Some(wi) = waiting.iter().find(|w| w.id == tid) else {
                            return 0;
                        };
                        let alias = wi
                            .source
                            .object
                            .card_id()
                            .and_then(|cid| self.card_aliases.get(&cid))
                            .map(|s| s.to_ascii_lowercase())
                            .unwrap_or_default();
                        let card_name = wi
                            .source
                            .object
                            .card_id()
                            .and_then(|cid| self.card_names.get(&cid))
                            .map(|s| s.to_ascii_lowercase())
                            .unwrap_or_default();
                        let is_persist = wi
                            .body
                            .instructions
                            .iter()
                            .any(|ins| matches!(ins, Instruction::ZoneOp(_)))
                            && card_name.contains("primus")
                            || format!("{:?}", wi.body).contains("MinusOne")
                            || format!("{:?}", wi.body).contains("Persist");
                        let is_gain_life = wi.body.instructions.iter().any(|ins| {
                            matches!(
                                ins,
                                spellwake_engine::program::Instruction::AdjustLife(spec)
                                    if matches!(
                                        spec.op,
                                        spellwake_engine::toolbox::LifeOp::Gain(_)
                                            | spellwake_engine::toolbox::LifeOp::GainHalfUnits(_)
                                    )
                            )
                        });
                        let is_lose_life = wi.body.instructions.iter().any(|ins| {
                            matches!(
                                ins,
                                spellwake_engine::program::Instruction::AdjustLife(spec)
                                    if matches!(
                                        spec.op,
                                        spellwake_engine::toolbox::LifeOp::Lose(_)
                                            | spellwake_engine::toolbox::LifeOp::LoseHalfUnits(_)
                                    )
                            )
                        });
                        let saga_chapter: Option<u8> = {
                            let eval_ch = self
                                .game
                                .execution()
                                .evaluated_characteristics()
                                .ok()
                                .and_then(|ev| {
                                    ev.get(wi.source.object.id()).and_then(|v| {
                                        v.printed_text
                                            .triggered
                                            .iter()
                                            .find(|t| t.id == wi.definition)
                                            .and_then(|t| match &*t.condition.event {
                                                spellwake_engine::program::TriggerEvent::CountersChanged {
                                                    kind:
                                                        spellwake_engine::program::CounterTriggerKind::SagaChapter(
                                                            n,
                                                        ),
                                                    ..
                                                } => Some(*n),
                                                _ => None,
                                            })
                                    })
                                });
                            eval_ch.or_else(|| {
                                self.game
                                    .execution()
                                    .copiable_program(wi.source.object.id())
                                    .and_then(|p| {
                                        p.triggered
                                            .iter()
                                            .chain(
                                                p.transform_back
                                                    .iter()
                                                    .flat_map(|b| b.triggered.iter()),
                                            )
                                            .find(|t| t.id == wi.definition)
                                            .and_then(|t| match &*t.condition.event {
                                                spellwake_engine::program::TriggerEvent::CountersChanged {
                                                    kind:
                                                        spellwake_engine::program::CounterTriggerKind::SagaChapter(
                                                            n,
                                                        ),
                                                    ..
                                                } => Some(*n),
                                                _ => None,
                                            })
                                    })
                            })
                        };
                        for (idx, label) in eff_order.iter().enumerate() {
                            let low = label.to_ascii_lowercase();
                            if let Some(ch) = saga_chapter {
                                let ch_roman = match ch {
                                    1 => "chapter-i",
                                    2 => "chapter-ii",
                                    3 => "chapter-iii",
                                    4 => "chapter-iv",
                                    5 => "chapter-v",
                                    6 => "chapter-vi",
                                    _ => "",
                                };
                                let ch_num = format!("chapter-{ch}");
                                if low == ch_roman || low == ch_num {
                                    return eff_order.len() - idx;
                                }
                            }
                            if low.contains("persist") && is_persist {
                                return eff_order.len() - idx;
                            }
                            if low.contains("reflexive") && !is_persist {
                                return eff_order.len() - idx;
                            }
                            if !alias.is_empty() && !low.contains(&alias) {
                                continue;
                            }
                            let wants_gain = low.contains("gain");
                            let wants_drain = low.contains("drain") || low.contains("lose");
                            if wants_gain && is_gain_life && !is_lose_life {
                                return eff_order.len() - idx;
                            }
                            if wants_drain && is_lose_life && !is_gain_life {
                                return eff_order.len() - idx;
                            }
                        }
                        // First pass: exact alias matches across all of `eff_order` so numbered
                        // duplicate aliases (e.g. `rift_1`, `rift_2`, `rift_3`) never collide on
                        // the shared first word of their card name (`"rift"`).
                        if !alias.is_empty() {
                            for (idx, label) in eff_order.iter().enumerate() {
                                let low = label.to_ascii_lowercase();
                                if low.contains(&alias) {
                                    return eff_order.len() - idx;
                                }
                            }
                        }
                        for (idx, label) in eff_order.iter().enumerate() {
                            let low = label.to_ascii_lowercase();
                            if !card_name.is_empty()
                                && (low.contains(&card_name)
                                    || card_name
                                        .split(&[' ', ','][..])
                                        .next()
                                        .is_some_and(|w| w.len() >= 4 && low.contains(w)))
                            {
                                return eff_order.len() - idx;
                            }
                        }
                        0
                    };
                    ordered.sort_by_key(|&tid| rank_of(tid));
                }
                // Handle same-source counter-placement triggers where prose specifies stacking the
                // smaller count trigger above the larger (e.g. Terrasymbiosis: 1-card above 3-card).
                if ordered.len() == 2
                    && (desc_low.contains("1-card trigger above")
                        || desc_low.contains("1-counter trigger above"))
                {
                    ordered.reverse();
                }
                self.last_choice_accepted = Some(chooser);
                DecisionReply::OrderTriggers(ordered)
            }
            RuleFrame::TriggerTarget(frame) => {
                self.last_choice_accepted = Some(chooser);
                if let Some(modal) = frame.modal() {
                    let min_need = usize::from(modal.minimum.max(1));
                    let modal_hint_low = format!(
                        "{} {} {}",
                        hint.and_then(|h| h._ability.as_deref()).unwrap_or(""),
                        hint.and_then(|h| h.choice.as_deref()).unwrap_or(""),
                        desc_low
                    )
                    .to_ascii_lowercase();
                    let trig_modal_bodies: Option<Vec<ExecutableBody>> = self
                        .game
                        .execution()
                        .waiting_triggers()
                        .find(|w| w.id == frame.instance())
                        .and_then(|w| w.body.triggered_modes())
                        .map(|m| m.options.clone());
                    let mut picked_indices: Vec<usize> = Vec::new();
                    let next_hint = self.next_step_hint.as_ref();
                    if let Some(ref bodies) = trig_modal_bodies
                        && !modal_hint_low.trim().is_empty()
                    {
                        for (pos, m) in modal.modes.iter().enumerate() {
                            if picked_indices.len() >= min_need {
                                break;
                            }
                            if let Some(body) = bodies.get(usize::from(m.index))
                                && Self::mode_body_matches_hint(body, &modal_hint_low)
                            {
                                picked_indices.push(pos);
                            }
                        }
                    }
                    // If prose/next step explicitly names a target (e.g. Junji targeting
                    // Sister Hospitaller in graveyard), prefer modes whose legal targets
                    // include that target over untargeted modes.
                    if picked_indices.len() < min_need {
                        let wants_target = modal_hint_low.contains("target")
                            || next_hint.is_some_and(|nh| !nh.all_target_aliases().is_empty());
                        if wants_target {
                            for (pos, m) in modal.modes.iter().enumerate() {
                                if picked_indices.len() >= min_need {
                                    break;
                                }
                                if !picked_indices.contains(&pos)
                                    && !m.targets.is_empty()
                                    && (self.pick_target_from_hint(&m.targets, hint).is_some()
                                        || next_hint.is_some_and(|nh| {
                                            self.pick_target_from_hint(&m.targets, Some(nh))
                                                .is_some()
                                        }))
                                {
                                    picked_indices.push(pos);
                                }
                            }
                        }
                    }
                    for pos in 0..modal.modes.len() {
                        if picked_indices.len() >= min_need {
                            break;
                        }
                        if !picked_indices.contains(&pos) {
                            picked_indices.push(pos);
                        }
                    }
                    let chosen_modes: Vec<CastMode> = picked_indices
                        .into_iter()
                        .map(|pos| {
                            let m = &modal.modes[pos];
                            let target = if m.targets.is_empty() {
                                None
                            } else {
                                self.pick_target_from_hint(&m.targets, hint)
                                    .or_else(|| {
                                        next_hint.and_then(|nh| {
                                            self.pick_target_from_hint(&m.targets, Some(nh))
                                        })
                                    })
                                    .or_else(|| m.targets.first().copied())
                            };
                            CastMode {
                                mode: m.index,
                                target,
                                targets: Vec::new(),
                            }
                        })
                        .collect();
                    DecisionReply::TriggerModes(chosen_modes)
                } else if let Some(slots) = frame.target_slots() {
                    let mut slot_targets = Vec::new();
                    let mut used: Vec<TargetRef> = Vec::new();
                    for (idx, slot) in slots.iter().enumerate() {
                        let mut picked = Vec::new();
                        let cap = slot.maximum.max(slot.minimum);
                        let diff_controllers = slot.relations.iter().any(|r| {
                            matches!(
                                r,
                                spellwake_engine::program::TargetSlotRelation::DifferentControllerFromSlot(_)
                            )
                        });
                        let mut picked_controllers: BTreeSet<SeatId> = BTreeSet::new();
                        let ctrl_ok = |tr: TargetRef, picked_ctrls: &BTreeSet<SeatId>| -> bool {
                            if !diff_controllers {
                                return true;
                            }
                            match tr {
                                TargetRef::Object(oid) => self
                                    .game
                                    .execution()
                                    .window()
                                    .cards()
                                    .get(oid)
                                    .and_then(GameObject::controller)
                                    .is_none_or(|c| !picked_ctrls.contains(&c)),
                                TargetRef::Player(s) => !picked_ctrls.contains(&s),
                                TargetRef::Stack(_) => true,
                            }
                        };
                        let record_ctrl =
                            |tr: TargetRef, picked_ctrls: &mut BTreeSet<SeatId>| match tr {
                                TargetRef::Object(oid) => {
                                    if let Some(c) = self
                                        .game
                                        .execution()
                                        .window()
                                        .cards()
                                        .get(oid)
                                        .and_then(GameObject::controller)
                                    {
                                        picked_ctrls.insert(c);
                                    }
                                }
                                TargetRef::Player(s) => {
                                    picked_ctrls.insert(s);
                                }
                                TargetRef::Stack(_) => {}
                            };
                        // Pass 1: check explicit target aliases across `[hint, last_step_hint]`
                        // before falling back to prose scanning.
                        for h in [hint, self.last_step_hint.as_ref()].into_iter().flatten() {
                            let aliases = h.all_target_aliases();
                            if slots.len() > 1 {
                                if let Some(alias) = aliases.get(idx)
                                    && let Ok(tr) = self.resolve_target(alias)
                                    && slot.targets.contains(&tr)
                                    && !picked.contains(&tr)
                                    && ctrl_ok(tr, &picked_controllers)
                                    && picked.len() < cap
                                {
                                    picked.push(tr);
                                    used.push(tr);
                                    record_ctrl(tr, &mut picked_controllers);
                                }
                            } else {
                                for alias in aliases {
                                    if picked.len() >= cap {
                                        break;
                                    }
                                    if let Ok(tr) = self.resolve_target(alias)
                                        && slot.targets.contains(&tr)
                                        && !picked.contains(&tr)
                                        && !used.contains(&tr)
                                        && ctrl_ok(tr, &picked_controllers)
                                    {
                                        picked.push(tr);
                                        used.push(tr);
                                        record_ctrl(tr, &mut picked_controllers);
                                    }
                                }
                            }
                            if !picked.is_empty() {
                                break;
                            }
                        }
                        // Pass 2: prose scanning fallback (stop after alias pass if any matched).
                        if picked.is_empty() {
                            for h in [
                                hint,
                                self.last_step_hint.as_ref(),
                                self.next_step_hint.as_ref(),
                            ]
                            .into_iter()
                            .flatten()
                            {
                                if picked.len() >= cap || h.description.is_empty() {
                                    continue;
                                }
                                let h_desc_low = h.description.to_ascii_lowercase();
                                for pass_alias_only in [true, false] {
                                    for &tr in &slot.targets {
                                        if picked.len() >= cap {
                                            break;
                                        }
                                        if picked.contains(&tr)
                                            || used.contains(&tr)
                                            || !ctrl_ok(tr, &picked_controllers)
                                        {
                                            continue;
                                        }
                                        if let TargetRef::Object(oid) = tr
                                            && let Some(obj) =
                                                self.game.execution().window().cards().get(oid)
                                            && let Some(cid) = obj.card_id()
                                        {
                                            let matched = if pass_alias_only {
                                                self.card_aliases.get(&cid).is_some_and(|a| {
                                                    h_desc_low.contains(&a.to_ascii_lowercase())
                                                })
                                            } else {
                                                self.card_names.get(&cid).is_some_and(|n| {
                                                    let nl = n.to_ascii_lowercase();
                                                    h_desc_low.contains(&nl)
                                                        || (nl.contains(" // ")
                                                            && nl.split(" // ").any(|part| {
                                                                !part.is_empty()
                                                                    && h_desc_low
                                                                        .contains(part.trim())
                                                            }))
                                                })
                                            };
                                            if matched {
                                                picked.push(tr);
                                                used.push(tr);
                                                record_ctrl(tr, &mut picked_controllers);
                                            }
                                        }
                                    }
                                    if !picked.is_empty() {
                                        break;
                                    }
                                }
                                if !picked.is_empty() {
                                    break;
                                }
                            }
                        }
                        if picked.len() < slot.minimum {
                            for &tr in &slot.targets {
                                if picked.len() >= slot.minimum {
                                    break;
                                }
                                if !picked.contains(&tr) && ctrl_ok(tr, &picked_controllers) {
                                    picked.push(tr);
                                    record_ctrl(tr, &mut picked_controllers);
                                }
                            }
                        }
                        slot_targets.push(picked);
                    }
                    DecisionReply::TriggerSlotTargets {
                        slot_targets,
                        target_division: Vec::new(),
                    }
                } else if let Some((min, max)) = frame.permanent_target_bounds() {
                    let mut picked = Vec::new();
                    let sources: Vec<(&StepHint, bool)> = if min == 0 {
                        let mut v = Vec::new();
                        if let Some(h) = hint {
                            v.push((h, true));
                        }
                        if let Some(lh) = self.last_step_hint.as_ref() {
                            v.push((lh, false));
                        }
                        v
                    } else {
                        [hint, self.last_step_hint.as_ref()]
                            .into_iter()
                            .flatten()
                            .map(|h| (h, true))
                            .collect()
                    };
                    let mut trigger_keys_used = Vec::new();
                    for (key, val) in [
                        (
                            "trigger_target",
                            self.structured_choice(hint, "trigger_target"),
                        ),
                        ("target", self.structured_choice(hint, "target")),
                    ] {
                        if let Some(alias) = val.as_ref().and_then(Value::as_str)
                            && picked.len() < max
                            && let Ok(tr) = self.resolve_target(alias)
                            && frame.domain().contains(&tr)
                            && !picked.contains(&tr)
                        {
                            trigger_keys_used.push(key);
                            picked.push(tr);
                        }
                    }
                    for (h, allow_prose) in sources {
                        for alias in h.all_target_aliases() {
                            if let Ok(tr) = self.resolve_target(alias)
                                && frame.domain().contains(&tr)
                                && !picked.contains(&tr)
                                && !self.chosen_trigger_targets_this_step.contains(&tr)
                                && picked.len() < max
                            {
                                picked.push(tr);
                            }
                        }
                        if allow_prose && picked.len() < max && !h.description.is_empty() {
                            let desc_low = h.description.to_ascii_lowercase();
                            for pass_alias_only in [true, false] {
                                for &tr in frame.domain() {
                                    if picked.len() >= max {
                                        break;
                                    }
                                    if picked.contains(&tr)
                                        || self.chosen_trigger_targets_this_step.contains(&tr)
                                    {
                                        continue;
                                    }
                                    if let TargetRef::Object(oid) = tr
                                        && let Some(obj) =
                                            self.game.execution().window().cards().get(oid)
                                        && let Some(cid) = obj.card_id()
                                    {
                                        // For optional "up to N" targets (`min == 0`), skip own
                                        // permanents matched only by incidental prose unless
                                        // explicitly named in `targets`.
                                        if min == 0
                                            && obj.controller() == Some(chooser)
                                            && !desc_low.contains("own ")
                                            && !desc_low.contains("targets ")
                                        {
                                            continue;
                                        }
                                        let matched = if pass_alias_only {
                                            self.card_aliases.get(&cid).is_some_and(|a| {
                                                desc_low.contains(&a.to_ascii_lowercase())
                                            })
                                        } else {
                                            self.card_names.get(&cid).is_some_and(|n| {
                                                let nl = n.to_ascii_lowercase();
                                                desc_low.contains(&nl)
                                                    || (nl.contains(" // ")
                                                        && nl.split(" // ").any(|part| {
                                                            !part.is_empty()
                                                                && desc_low.contains(part.trim())
                                                        }))
                                            })
                                        };
                                        if matched {
                                            picked.push(tr);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    for &tr in frame.domain() {
                        if picked.len() >= min {
                            break;
                        }
                        if !picked.contains(&tr)
                            && !self.chosen_trigger_targets_this_step.contains(&tr)
                        {
                            picked.push(tr);
                        }
                    }
                    for key in trigger_keys_used {
                        self.mark_choice_consumed(key);
                    }
                    for &tr in frame.domain() {
                        if picked.len() >= min {
                            break;
                        }
                        if !picked.contains(&tr) {
                            picked.push(tr);
                        }
                    }
                    self.chosen_trigger_targets_this_step
                        .extend(picked.iter().copied());
                    DecisionReply::TriggerPermanentTargets(picked)
                } else if let Some((min, max)) = frame.ordered_any_target_bounds() {
                    let mut picked = Vec::new();
                    let sources: Vec<&StepHint> = if min == 0 {
                        hint.into_iter().collect()
                    } else {
                        [hint, self.last_step_hint.as_ref()]
                            .into_iter()
                            .flatten()
                            .collect()
                    };
                    for h in sources {
                        for alias in h.all_target_aliases() {
                            if let Ok(tr) = self.resolve_target(alias)
                                && frame.domain().contains(&tr)
                                && !picked.contains(&tr)
                                && !self.chosen_trigger_targets_this_step.contains(&tr)
                                && picked.len() < max
                            {
                                picked.push(tr);
                            }
                        }
                        if picked.len() < max && !h.description.is_empty() {
                            let desc_low = h.description.to_ascii_lowercase();
                            for pass_alias_only in [true, false] {
                                for &tr in frame.domain() {
                                    if picked.len() >= max {
                                        break;
                                    }
                                    if picked.contains(&tr)
                                        || self.chosen_trigger_targets_this_step.contains(&tr)
                                    {
                                        continue;
                                    }
                                    if let TargetRef::Object(oid) = tr
                                        && let Some(obj) =
                                            self.game.execution().window().cards().get(oid)
                                        && let Some(cid) = obj.card_id()
                                    {
                                        // For optional "up to N" targets (`min == 0`), skip own
                                        // permanents matched only by incidental prose unless
                                        // explicitly named in `targets`.
                                        if min == 0
                                            && obj.controller() == Some(chooser)
                                            && !desc_low.contains("own ")
                                            && !desc_low.contains("targets ")
                                        {
                                            continue;
                                        }
                                        let matched = if pass_alias_only {
                                            self.card_aliases.get(&cid).is_some_and(|a| {
                                                desc_low.contains(&a.to_ascii_lowercase())
                                            })
                                        } else {
                                            self.card_names.get(&cid).is_some_and(|n| {
                                                let nl = n.to_ascii_lowercase();
                                                desc_low.contains(&nl)
                                                    || (nl.contains(" // ")
                                                        && nl.split(" // ").any(|part| {
                                                            !part.is_empty()
                                                                && desc_low.contains(part.trim())
                                                        }))
                                            })
                                        };
                                        if matched {
                                            picked.push(tr);
                                        }
                                    }
                                }
                            }
                        }
                    }
                    for &tr in frame.domain() {
                        if picked.len() >= min {
                            break;
                        }
                        if !picked.contains(&tr)
                            && !self.chosen_trigger_targets_this_step.contains(&tr)
                        {
                            picked.push(tr);
                        }
                    }
                    for &tr in frame.domain() {
                        if picked.len() >= min {
                            break;
                        }
                        if !picked.contains(&tr) {
                            picked.push(tr);
                        }
                    }
                    self.chosen_trigger_targets_this_step
                        .extend(picked.iter().copied());
                    DecisionReply::TriggerPermanentTargets(picked)
                } else {
                    if let Some((key, alias)) = self
                        .structured_choice(hint, "trigger_target")
                        .and_then(|v| v.as_str().map(|s| ("trigger_target", s.to_owned())))
                        .or_else(|| {
                            self.structured_choice(hint, "target")
                                .and_then(|v| v.as_str().map(|s| ("target", s.to_owned())))
                        })
                        && let Ok(tr) = self.resolve_target(&alias)
                        && frame.domain().contains(&tr)
                    {
                        self.mark_choice_consumed(key);
                        self.chosen_trigger_targets_this_step.push(tr);
                        return self
                            .try_advance(
                                chooser,
                                GameCommand::Reply {
                                    decision: dec_id,
                                    choice: DecisionReply::TriggerTarget(tr),
                                },
                            )
                            .map(|()| true);
                    }
                    if self.current_step_expects_rejection {
                        let source_oid = self
                            .game
                            .execution()
                            .window()
                            .entries()
                            .iter()
                            .find(|e| e.id() == frame.entry())
                            .and_then(|e| match e.kind() {
                                StackKind::TriggeredAbility { source } => Some(source.id()),
                                _ => None,
                            });
                        if let Some(src_oid) = source_oid {
                            let illegal_probe = TargetRef::Object(src_oid);
                            if !frame.domain().contains(&illegal_probe) {
                                let probe = self.try_advance(
                                    chooser,
                                    GameCommand::Reply {
                                        decision: pending.id(),
                                        choice: DecisionReply::TriggerTarget(illegal_probe),
                                    },
                                );
                                if let Err(err) = probe {
                                    self.last_action_rejected = Some(err);
                                }
                            }
                        }
                    }
                    let next_trigger_hint = self.next_step_hint.as_ref().filter(|nh| {
                        let nd = nh.description.to_ascii_lowercase();
                        nd.contains("death triggers target")
                    });
                    let next_explicit_target = self.next_step_hint.as_ref().and_then(|nh| {
                        let nd = nh.description.to_ascii_lowercase();
                        if !nd.contains("resolve") {
                            return None;
                        }
                        frame.domain().iter().copied().find(|&tr| match tr {
                            TargetRef::Object(oid) => self.alias_of_object(oid).is_some_and(|a| {
                                let al = a.to_ascii_lowercase();
                                nd.contains(&format!(" to {al}"))
                                    || nd.contains(&format!(" targeting {al}"))
                                    || nd.contains(&format!(" targets {al}"))
                            }),
                            _ => false,
                        })
                    });
                    let self_target_hint = if desc_low.contains("targeting itself")
                        || desc_low.contains("target itself")
                        || desc_low.contains("bounces itself")
                        || desc_low.contains("returns itself")
                    {
                        self.game
                            .execution()
                            .window()
                            .entries()
                            .iter()
                            .find(|e| e.id() == frame.entry())
                            .and_then(|e| match e.kind() {
                                StackKind::TriggeredAbility { source } => {
                                    let tr = TargetRef::Object(source.id());
                                    frame.domain().contains(&tr).then_some(tr)
                                }
                                _ => None,
                            })
                            .or_else(|| {
                                self.game
                                    .execution()
                                    .waiting_triggers()
                                    .find(|w| w.id == frame.instance())
                                    .and_then(|w| {
                                        let tr = TargetRef::Object(w.source.object.id());
                                        frame.domain().contains(&tr).then_some(tr)
                                    })
                            })
                    } else {
                        None
                    };
                    let allow_repeat_target = desc_low.contains("both targeting ")
                        || desc_low.contains("all targeting ")
                        || desc_low.contains("each targeting ")
                        || desc_low.contains("aims i-iii at ")
                        || desc_low.contains("aims ") && desc_low.contains(" at the token")
                        || hint.is_some_and(|h| {
                            h.targets.is_empty()
                                && h.target
                                    .as_deref()
                                    .and_then(|t| self.resolve_target(t).ok())
                                    .is_some_and(|tr| frame.domain().contains(&tr))
                        });
                    let token_target_hint = if desc_low.contains("at the token")
                        || desc_low.contains("targeting the token")
                    {
                        frame.domain().iter().copied().find(|&tr| {
                            matches!(tr, TargetRef::Object(oid) if self
                                .game
                                .execution()
                                .window()
                                .cards()
                                .get(oid)
                                .is_some_and(GameObject::is_token))
                        })
                    } else {
                        None
                    };
                    let unpicked_domain: Vec<TargetRef> = if allow_repeat_target {
                        frame.domain().to_vec()
                    } else {
                        frame
                            .domain()
                            .iter()
                            .copied()
                            .filter(|t| !self.chosen_trigger_targets_this_step.contains(t))
                            .collect()
                    };
                    let trigger_src_keys: Vec<String> = self
                        .game
                        .execution()
                        .waiting_triggers()
                        .find(|w| w.id == frame.instance())
                        .map(|w| {
                            let mut keys = Vec::new();
                            let src_oid = w.source.object.id();
                            if let Some(al) = self.alias_of_object(src_oid) {
                                keys.push(al.to_ascii_lowercase());
                            }
                            if let Some(cid) = w.source.object.card_id()
                                && let Some(name) = self.card_names.get(&cid)
                            {
                                keys.push(name.to_ascii_lowercase());
                            }
                            keys
                        })
                        .unwrap_or_default();
                    let next_choice_target = self
                        .next_step_hint
                        .as_ref()
                        .filter(|nh| {
                            !matches!(
                                nh.kind.as_str(),
                                "cast-spell"
                                    | "cast-from-library"
                                    | "activate-ability"
                                    | "activate-mana-ability"
                                    | "attempt-illegal-cast"
                                    | "attempt-illegal-activation"
                            )
                        })
                        .and_then(|nh| {
                            let pool = if !unpicked_domain.is_empty() {
                                unpicked_domain.as_slice()
                            } else {
                                frame.domain()
                            };
                            let nh_desc = nh.description.to_ascii_lowercase();
                            if !trigger_src_keys.is_empty() && !nh_desc.is_empty() {
                                for raw_clause in nh_desc.split(&['.', ';', ','][..]) {
                                    for clause in raw_clause.split(" and ") {
                                        if trigger_src_keys
                                            .iter()
                                            .any(|k| clause.contains(k.as_str()))
                                        {
                                            for c in nh
                                                .choices
                                                .iter()
                                                .chain(&nh.targets)
                                                .chain(&nh.target)
                                            {
                                                if let Ok(tr) = self.resolve_target(c)
                                                    && pool.contains(&tr)
                                                {
                                                    let c_low = c.to_ascii_lowercase();
                                                    let name_match = match tr {
                                                        TargetRef::Object(oid) => self
                                                            .game
                                                            .execution()
                                                            .window()
                                                            .cards()
                                                            .get(oid)
                                                            .and_then(GameObject::card_id)
                                                            .and_then(|cid| {
                                                                self.card_names.get(&cid)
                                                            })
                                                            .is_some_and(|n| {
                                                                clause.contains(
                                                                    &n.to_ascii_lowercase(),
                                                                )
                                                            }),
                                                        TargetRef::Player(s) => self
                                                            .seat_names
                                                            .get(&s)
                                                            .is_some_and(|sn| {
                                                                clause.contains(&format!(
                                                                    "player {}",
                                                                    sn.to_ascii_lowercase()
                                                                ))
                                                            }),
                                                        _ => false,
                                                    };
                                                    if clause.contains(&c_low) || name_match {
                                                        return Some(tr);
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            for c in nh.choices.iter().chain(&nh.targets).chain(&nh.target) {
                                if let Ok(tr) = self.resolve_target(c)
                                    && pool.contains(&tr)
                                {
                                    return Some(tr);
                                }
                            }
                            None
                        });
                    let explicit_alias_target = [hint, self.last_step_hint.as_ref()]
                        .into_iter()
                        .flatten()
                        .find_map(|h| {
                            let pool = if !unpicked_domain.is_empty() {
                                unpicked_domain.as_slice()
                            } else {
                                frame.domain()
                            };
                            for alias in h.all_target_aliases() {
                                if let Ok(tr) = self.resolve_target(alias)
                                    && pool.contains(&tr)
                                {
                                    return Some(tr);
                                }
                            }
                            None
                        });
                    let target = self_target_hint
                        .or(token_target_hint)
                        .or_else(|| {
                            next_trigger_hint
                                .and_then(|nh| self.pick_target_from_hint(frame.domain(), Some(nh)))
                        })
                        .or(next_explicit_target)
                        .or(explicit_alias_target)
                        .or(next_choice_target)
                        .or_else(|| self.pick_target_from_hint(&unpicked_domain, hint))
                        .or_else(|| self.pick_target_from_hint(frame.domain(), hint))
                        .or_else(|| {
                            // Prefer the lowest-life opponent if player targets are available.
                            frame
                                .domain()
                                .iter()
                                .copied()
                                .filter_map(|tr| match tr {
                                    TargetRef::Player(s) if s != chooser => Some((
                                        self.game
                                            .execution()
                                            .life_total(s)
                                            .map(ri_i64)
                                            .unwrap_or(i64::MAX),
                                        tr,
                                    )),
                                    _ => None,
                                })
                                .min_by_key(|(life, _)| *life)
                                .map(|(_, tr)| tr)
                        })
                        .or_else(|| frame.domain().first().copied())
                        .ok_or_else(|| "empty TriggerTargetChoice targets".to_owned())?;
                    self.chosen_trigger_targets_this_step.push(target);
                    DecisionReply::TriggerTarget(target)
                }
            }
            RuleFrame::OptionalEffect(frame) => {
                self.last_choice_accepted = Some(chooser);
                if let Some(offer) = frame.exile_cast() {
                    let exile_choice_key = match offer.ability {
                        spellwake_engine::effects::ExileCastAbility::Madness => {
                            Some("madness_cast")
                        }
                        spellwake_engine::effects::ExileCastAbility::Suspend => {
                            Some("suspend_cast")
                        }
                        spellwake_engine::effects::ExileCastAbility::Rebound => {
                            Some("rebound_cast")
                        }
                        spellwake_engine::effects::ExileCastAbility::Cascade => {
                            Some("cascade_cast")
                        }
                        _ => None,
                    };
                    let structured_exile_cast = exile_choice_key.and_then(|key| {
                        let val = self.structured_choice(hint, key).and_then(|v| v.as_bool());
                        if val.is_some() {
                            self.mark_choice_consumed(key);
                        }
                        val
                    });
                    let decline = if let Some(cast_it) = structured_exile_cast {
                        !cast_it
                    } else if self.strict_mode {
                        false
                    } else {
                        desc_low.contains("decline")
                            || desc_low.contains("not cast")
                            || desc_low.contains("is offered a free cast")
                    };
                    if decline && frame.options().contains(&OptionalEffectChoice::Decline) {
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Decline)
                    } else {
                        let structured_target = self
                            .structured_choice(hint, "target")
                            .and_then(|v| v.as_str().map(str::to_owned));
                        let target = offer.targets.as_deref().and_then(|ts| {
                            if let Some(ref t_alias) = structured_target
                                && let Ok(tr) = self.resolve_target(t_alias)
                                && ts.contains(&tr)
                            {
                                self.mark_choice_consumed("target");
                                return Some(tr);
                            }
                            self.pick_target_from_hint(ts, hint)
                                .or_else(|| ts.first().copied())
                        });
                        let mut cp = CastingPayment::default();
                        if let Some(price) =
                            offer.madness_price.as_ref().or(offer.normal_price.as_ref())
                            && (price.generic.is_positive()
                                || price.required.values().any(|v| v.is_positive()))
                        {
                            self.auto_tap_mana_sources_if_needed(chooser, price);
                            if let Ok(pay) = self.build_mana_payment(chooser, price)
                                && !pay.spend.is_empty()
                            {
                                cp.mana = Some(pay);
                            }
                        }
                        if let Some(fixed) = &offer.fixed_targets {
                            let mut picked = Vec::with_capacity(fixed.len());
                            for domain in fixed {
                                if let Some(t) = self
                                    .pick_target_from_hint(domain, hint)
                                    .or_else(|| domain.first().copied())
                                {
                                    picked.push(t);
                                }
                            }
                            if !picked.is_empty() {
                                cp.fixed_targets = picked;
                            }
                        }
                        if let Some(slots) = &offer.target_slots {
                            let mut slot_picks = Vec::with_capacity(slots.len());
                            for slot in slots {
                                let need = slot.minimum.max(1).min(slot.targets.len());
                                let mut chosen = Vec::with_capacity(need);
                                if let Some(t) = self.pick_target_from_hint(&slot.targets, hint) {
                                    chosen.push(t);
                                }
                                for &cand in &slot.targets {
                                    if chosen.len() >= need {
                                        break;
                                    }
                                    if !chosen.contains(&cand) {
                                        chosen.push(cand);
                                    }
                                }
                                slot_picks.push(chosen);
                            }
                            if !slot_picks.is_empty() {
                                cp.slot_targets = slot_picks;
                            }
                        }
                        if offer.ability == spellwake_engine::effects::ExileCastAbility::Suspend
                            && (desc_low.contains("back face")
                                || desc_low.contains("as a land")
                                || desc_low.contains("boggart bog"))
                        {
                            cp.modal_back = true;
                        }
                        if offer.ability == spellwake_engine::effects::ExileCastAbility::Cascade
                            && !desc_low.contains("unkicked")
                            && (desc_low.contains("kicker") || desc_low.contains("kicked"))
                            && let Some(cid) = self
                                .game
                                .execution()
                                .window()
                                .cards()
                                .get(offer.spell)
                                .and_then(GameObject::card_id)
                            && let Some(spell_prog) = self.programs.get(&cid)
                            && let Some((k_idx, k_cost)) = spell_prog
                                .additional_cast_costs
                                .iter()
                                .enumerate()
                                .find_map(|(i, c)| match c {
                                    AdditionalCastCost::Kicker(mc)
                                    | AdditionalCastCost::Multikicker(mc) => Some((i, mc.clone())),
                                    _ => None,
                                })
                        {
                            cp.additional.insert(k_idx, 1.into());
                            self.auto_tap_mana_sources_if_needed(chooser, &k_cost);
                            if let Ok(pay) = self.build_mana_payment(chooser, &k_cost)
                                && !pay.spend.is_empty()
                            {
                                cp.mana = Some(pay);
                            }
                        }
                        if let Some(cid) = self
                            .game
                            .execution()
                            .window()
                            .cards()
                            .get(offer.spell)
                            .and_then(GameObject::card_id)
                            && matches!(
                                offer.ability,
                                spellwake_engine::effects::ExileCastAbility::Suspend
                                    | spellwake_engine::effects::ExileCastAbility::Rebound
                                    | spellwake_engine::effects::ExileCastAbility::Cascade
                            )
                        {
                            self.last_cast_cost.insert(cid, ManaCost::free());
                        }
                        match offer.ability {
                            spellwake_engine::effects::ExileCastAbility::Suspend => {
                                DecisionReply::SuspendCast {
                                    target,
                                    payment: cp,
                                }
                            }
                            spellwake_engine::effects::ExileCastAbility::Rebound => {
                                DecisionReply::ReboundCast {
                                    target,
                                    payment: cp,
                                }
                            }
                            spellwake_engine::effects::ExileCastAbility::Cascade => {
                                DecisionReply::CascadeCast {
                                    target,
                                    payment: cp,
                                }
                            }
                            spellwake_engine::effects::ExileCastAbility::Madness => {
                                DecisionReply::MadnessCast {
                                    target,
                                    payment: cp,
                                    mana_abilities: Vec::new(),
                                }
                            }
                            _ => DecisionReply::ImpulseCast {
                                target,
                                payment: cp,
                                mana_abilities: Vec::new(),
                            },
                        }
                    }
                } else if let Some(sylvan_take) = self
                    .structured_choice(hint, "sylvan_draw")
                    .and_then(|v| v.as_bool())
                {
                    self.mark_choice_consumed("sylvan_draw");
                    if sylvan_take && frame.options().contains(&OptionalEffectChoice::Take) {
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                    } else {
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Decline)
                    }
                } else {
                    let chooser_label = self
                        .seat_names
                        .get(&chooser)
                        .map(|n| format!("player {}", n.to_ascii_lowercase()));
                    let other_declined = chooser_label.as_deref().is_some_and(|cl| {
                        let chooser_accepts = desc_low.contains(&format!("{cl} draws"))
                            || desc_low.contains(&format!("{cl} chooses to"))
                            || desc_low.contains(&format!("{cl} accepts"));
                        let chooser_declines = desc_low.contains(&format!("{cl} declines"))
                            || desc_low.contains(&format!("{cl} chooses not to"));
                        chooser_accepts && !chooser_declines
                    });
                    let is_assault_suit_donation = self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .last()
                        .and_then(|e| match e.kind() {
                            StackKind::TriggeredAbility { source, .. } => {
                                source.card_id().and_then(|cid| self.card_names.get(&cid))
                            }
                            _ => None,
                        })
                        .is_some_and(|n| n.eq_ignore_ascii_case("Assault Suit"))
                        && !desc_low.contains("gain control")
                        && !desc_low.contains("give control")
                        && !desc_low.contains("donat");
                    let explicit_decline =
                        hint.and_then(|h| h.choice.as_deref()).is_some_and(|c| {
                            matches!(
                                c.trim().to_ascii_lowercase().as_str(),
                                "false" | "no" | "decline" | "none"
                            )
                        });
                    let should_decline = explicit_decline
                        || (!other_declined
                            && (desc_low.contains("decline")
                                || desc_low.contains("choose not to")
                                || desc_low.contains("is offered a free cast")
                                || is_assault_suit_donation
                                || ((hint.and_then(|h| h.choice.as_deref()).is_some_and(|c| {
                                    c.eq_ignore_ascii_case("put-onto-battlefield")
                                }) || desc_low.contains("remains in the library"))
                                    && !desc_low.contains("put into graveyard")))
                            && !(desc_low.contains("and instead puts")
                                && hint.is_some_and(|h| h.choice.is_some())
                                && self.last_choice_accepted == Some(chooser)));
                    if should_decline {
                        if frame.options().contains(&OptionalEffectChoice::Decline) {
                            DecisionReply::OptionalEffect(OptionalEffectChoice::Decline)
                        } else {
                            DecisionReply::OptionalEffect(
                                frame
                                    .options()
                                    .iter()
                                    .next()
                                    .cloned()
                                    .unwrap_or(OptionalEffectChoice::Decline),
                            )
                        }
                    } else if frame.options().contains(&OptionalEffectChoice::Take) {
                        DecisionReply::OptionalEffect(OptionalEffectChoice::Take)
                    } else {
                        DecisionReply::OptionalEffect(
                            frame
                                .options()
                                .iter()
                                .next()
                                .cloned()
                                .unwrap_or(OptionalEffectChoice::Decline),
                        )
                    }
                }
            }
            RuleFrame::EntryChoice(frame) => {
                if frame.rule() == EntryTap::ChooseCreatureType
                    && let Some(raw) = hint.and_then(|h| h.chosen_type.as_deref())
                    && benchmark_vocab().resolve_label(raw).is_none()
                {
                    self.last_action_rejected = Some(format!("invalid creature type '{raw}'"));
                    return Ok(false);
                }
                self.last_choice_accepted = Some(chooser);
                let ec = self.pick_entry_choice(
                    frame.rule(),
                    chooser,
                    frame.eligible_reveals(),
                    frame.card_names(),
                    hint,
                );
                DecisionReply::EntryChoice(ec)
            }
            RuleFrame::TokenEntryChoice(frame) => {
                self.last_choice_accepted = Some(chooser);
                let ec = self.pick_entry_choice(
                    frame.rule(),
                    chooser,
                    frame.eligible_reveals(),
                    frame.card_names(),
                    hint,
                );
                DecisionReply::TokenEntryChoice(ec)
            }
            RuleFrame::ZoneReplacement(frame) => {
                self.last_choice_accepted = Some(chooser);
                match frame.request() {
                    ZoneReplacementRequest::EntryCopy {
                        object,
                        donors,
                        battlefield_donors,
                        ..
                    } => {
                        let entrant_id = match object {
                            spellwake_engine::effects::EntryCopySubject::Card(id) => Some(*id),
                            _ => None,
                        };
                        let entrant_zone = entrant_id.and_then(|id| {
                            self.game
                                .execution()
                                .window()
                                .cards()
                                .get(id)
                                .map(GameObject::zone)
                        });
                        let entrant_name_low = entrant_id
                            .and_then(|id| self.game.execution().window().cards().get(id))
                            .and_then(GameObject::card_id)
                            .and_then(|cid| self.programs.get(&cid))
                            .and_then(|p| p.names.iter().next())
                            .map(|n| n.as_str().to_ascii_lowercase())
                            .unwrap_or_default();
                        let entrant_first_word =
                            entrant_name_low.split_whitespace().next().unwrap_or("");
                        // Scope decline detection to the specific entering card and entry phase
                        // (e.g. Echoing Deeps copies while Vesuva declines; Clever Impersonator
                        // copies Princess Yue from Stack, then declines when returning from GY).
                        let entrant_explicitly_copies = !entrant_first_word.is_empty()
                            && (desc_low.contains(&format!("{entrant_name_low} enters as"))
                                || desc_low.contains(&format!("{entrant_first_word} enters as"))
                                || (entrant_zone == Some(ObjectZone::Stack)
                                    && self.last_step_hint.as_ref().is_some_and(|h| {
                                        let hl = h.description.to_ascii_lowercase();
                                        hl.contains("copy of") && !hl.contains("declin")
                                    })));
                        let decline = if entrant_explicitly_copies {
                            false
                        } else if !entrant_first_word.is_empty()
                            && (desc_low.contains("while ") || desc_low.contains("returns "))
                        {
                            desc_low.contains(&format!("{entrant_name_low} cannot copy"))
                                || desc_low.contains(&format!("{entrant_first_word} cannot copy"))
                                || desc_low.contains(&format!("{entrant_name_low} declin"))
                                || desc_low.contains(&format!("{entrant_first_word} declin"))
                                || desc_low
                                    .contains(&format!("{entrant_name_low} enters as itself"))
                                || (entrant_zone != Some(ObjectZone::Stack)
                                    && desc_low.contains("declin"))
                        } else {
                            desc_low.contains("declin")
                                || desc_low.contains("not copy")
                                || desc_low.contains("enters as itself")
                        };
                        let filtered_donors: Vec<ObjectId> = donors
                            .iter()
                            .copied()
                            .filter(|&d| Some(d) != entrant_id)
                            .collect();
                        let pool = if filtered_donors.is_empty() {
                            donors.as_slice()
                        } else {
                            filtered_donors.as_slice()
                        };
                        let copy_phrase_donor = |h: &StepHint| -> Option<ObjectId> {
                            let hd = h.description.to_ascii_lowercase();
                            let after = hd
                                .find("copy of ")
                                .map(|i| &hd[i + 8..])
                                .or_else(|| hd.find("copying ").map(|i| &hd[i + 8..]))
                                .or_else(|| {
                                    hd.contains("copy replacement")
                                        .then(|| hd.find("chooses ").map(|i| &hd[i + 8..]))
                                        .flatten()
                                })?;
                            let end = after.find(&['.', ';', ',', '('][..]).unwrap_or(after.len());
                            let sub = after[..end].trim();
                            let eval_opt = self.game.execution().evaluated_characteristics().ok();
                            pool.iter()
                                .copied()
                                .find(|&oid| {
                                    eval_opt.as_ref().is_some_and(|eval| {
                                        eval.get(oid).is_some_and(|v| {
                                            v.current_names.iter().any(|n| {
                                                let nl = n.as_str().to_ascii_lowercase();
                                                !nl.is_empty() && sub.contains(&nl)
                                            })
                                        })
                                    })
                                })
                                .or_else(|| {
                                    // Resolve token aliases (e.g. `kiki_bear_token`) that have no
                                    // `CardId` in `self.card_aliases`.
                                    for word in
                                        sub.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                                    {
                                        if !word.is_empty()
                                            && let Ok(obj) = self.object_of(word)
                                            && pool.contains(&obj.id())
                                        {
                                            return Some(obj.id());
                                        }
                                    }
                                    None
                                })
                                .or_else(|| {
                                    pool.iter().copied().find(|&oid| {
                                        self.alias_of_object(oid).is_some_and(|a| {
                                            let al = a.to_ascii_lowercase();
                                            sub.split(|c: char| {
                                                !c.is_ascii_alphanumeric() && c != '_'
                                            })
                                            .any(|w| w == al)
                                        })
                                    })
                                })
                                .or_else(|| {
                                    pool.iter().copied().find(|&oid| {
                                        self.alias_of_object(oid)
                                            .is_some_and(|a| sub.contains(&a.to_ascii_lowercase()))
                                    })
                                })
                        };
                        if let Some(donor_val) = self.structured_choice(hint, "copy_donor") {
                            self.mark_choice_consumed("copy_donor");
                            if donor_val.is_null() {
                                DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(
                                    None,
                                ))
                            } else if let Some(alias) = donor_val.as_str() {
                                let obj = self.object_of(alias)?;
                                if pool.contains(&obj.id()) {
                                    DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(
                                        Some(obj.id()),
                                    ))
                                } else if let Some(&(aura, _)) =
                                    battlefield_donors.iter().find(|&&(a, _)| a == obj.id())
                                {
                                    DecisionReply::ZoneReplacement(
                                        ZoneReplacementReply::EntryCopyFromPermanent(aura),
                                    )
                                } else {
                                    return Err(format!(
                                        "structured copy_donor '{alias}' not in EntryCopy domain"
                                    ));
                                }
                            } else {
                                return Err(format!(
                                    "structured copy_donor must be string alias or null, got {donor_val}"
                                ));
                            }
                        } else if decline && !pool.is_empty() {
                            DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(None))
                        } else if let Some(picked) = hint
                            .and_then(copy_phrase_donor)
                            .or_else(|| self.last_step_hint.as_ref().and_then(copy_phrase_donor))
                            .or_else(|| self.pick_object_from_hint(pool, hint))
                        {
                            DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(Some(
                                picked,
                            )))
                        } else if let Some(picked) = self
                            .last_step_hint
                            .as_ref()
                            .and_then(|lh| self.pick_object_from_hint(pool, Some(lh)))
                        {
                            DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(Some(
                                picked,
                            )))
                        } else if let Some(&first) = pool.first() {
                            DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(Some(
                                first,
                            )))
                        } else if let Some(&(aura, _)) = battlefield_donors.first() {
                            DecisionReply::ZoneReplacement(
                                ZoneReplacementReply::EntryCopyFromPermanent(aura),
                            )
                        } else {
                            DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryCopy(None))
                        }
                    }
                    ZoneReplacementRequest::Select { applications } => {
                        let combined_hint = self
                            .queued_replacement_order
                            .as_ref()
                            .map(|(_, order, desc)| {
                                if !order.is_empty() {
                                    order[0].to_ascii_lowercase()
                                } else {
                                    desc.to_ascii_lowercase()
                                }
                            })
                            .unwrap_or_else(|| desc_low.clone());
                        let picked = applications
                            .iter()
                            .find(|app| self.object_matches_hint(app.effect.source, &combined_hint))
                            .copied()
                            .unwrap_or(applications[0]);
                        DecisionReply::ZoneReplacement(ZoneReplacementReply::Select(picked))
                    }
                    ZoneReplacementRequest::ConfirmOptional { application } => {
                        let moving_from_command = self
                            .game
                            .execution()
                            .window()
                            .cards()
                            .get(application.effect.source)
                            .is_some_and(|o| o.zone() == ObjectZone::Command);
                        let explicit_opt = hint.and_then(|h| h.choice.as_deref()).and_then(|c| {
                            match c.trim().to_ascii_lowercase().as_str() {
                                "true" | "yes" | "apply" => Some(ZoneOptionalAnswer::Apply),
                                "false" | "no" | "decline" | "none" => {
                                    Some(ZoneOptionalAnswer::Decline)
                                }
                                _ => None,
                            }
                        });
                        let ans = if let Some(explicit) = explicit_opt {
                            explicit
                        } else if moving_from_command
                            || desc_low.contains("decline")
                            || desc_low.contains("not apply")
                            || desc_low.contains("into hand")
                            || desc_low.contains("to hand")
                            || desc_low.contains("p1's hand")
                        {
                            ZoneOptionalAnswer::Decline
                        } else {
                            ZoneOptionalAnswer::Apply
                        };
                        DecisionReply::ZoneReplacement(ZoneReplacementReply::Optional(ans))
                    }
                    ZoneReplacementRequest::EntryController { opponents, .. } => {
                        let seat = opponents.first().copied().unwrap_or(chooser);
                        DecisionReply::ZoneReplacement(ZoneReplacementReply::EntryController(seat))
                    }
                    ZoneReplacementRequest::Devour { choices, .. } => {
                        let picked = if hint.and_then(|h| h.choice.as_deref()).is_some_and(|c| {
                            matches!(
                                c.trim().to_ascii_lowercase().as_str(),
                                "false" | "no" | "none" | "decline"
                            )
                        }) {
                            None
                        } else if let Some(objs_val) = self.structured_choice(hint, "objects") {
                            let aliases: Vec<String> = if let Some(arr) = objs_val.as_array() {
                                arr.iter()
                                    .map(|v| {
                                        v.as_str().map(str::to_owned).ok_or_else(|| {
                                            format!("structured Devour objects entry must be string, got {v}")
                                        })
                                    })
                                    .collect::<Result<Vec<_>, _>>()?
                            } else if let Some(s) = objs_val.as_str() {
                                vec![s.to_owned()]
                            } else {
                                return Err(format!(
                                    "structured Devour objects must be string or array, got {objs_val}"
                                ));
                            };
                            if aliases.is_empty() && self.strict_mode {
                                return Err("structured Devour objects cannot be empty".to_owned());
                            }
                            let mut found: Option<(String, ObjectId)> = None;
                            for alias in &aliases {
                                if self.devour_sacrificed.contains(alias) {
                                    continue;
                                }
                                let obj = self.object_of(alias).map_err(|_| {
                                    format!("structured Devour selection '{alias}' is unknown")
                                })?;
                                if choices.contains(&obj.id()) {
                                    if found.is_none() {
                                        found = Some((alias.clone(), obj.id()));
                                    }
                                } else {
                                    return Err(format!(
                                        "structured Devour selection '{alias}' is not an eligible creature to sacrifice"
                                    ));
                                }
                            }
                            if let Some((alias, oid)) = found {
                                self.devour_sacrificed.insert(alias);
                                self.mark_choice_consumed("objects");
                                Some(oid)
                            } else {
                                if !aliases.is_empty() {
                                    self.mark_choice_consumed("objects");
                                }
                                None
                            }
                        } else {
                            self.pick_object_from_hint(choices, hint)
                        };
                        DecisionReply::ZoneReplacement(ZoneReplacementReply::Devour(picked))
                    }
                    ZoneReplacementRequest::DevourGraveyardOrder { choices } => {
                        let first = choices
                            .first()
                            .copied()
                            .ok_or_else(|| "empty DevourGraveyardOrder".to_owned())?;
                        DecisionReply::ZoneReplacement(ZoneReplacementReply::DevourGraveyardOrder(
                            first,
                        ))
                    }
                    ZoneReplacementRequest::Amplify { choices, .. } => {
                        let picked = self.pick_object_from_hint(choices, hint);
                        DecisionReply::ZoneReplacement(ZoneReplacementReply::Amplify(picked))
                    }
                }
            }
            RuleFrame::LibraryTop(frame) => {
                self.last_choice_accepted = Some(chooser);
                if frame.chooses_land_kind() {
                    let is_land = desc_low.contains("land") && !desc_low.contains("nonland");
                    DecisionReply::ChooseLandKind(is_land)
                } else {
                    match frame.kind() {
                        LibraryChoiceKind::Scry => {
                            let dom = frame.domain_top_first().to_vec();
                            if let Some(val) = self.structured_choice(hint, "objects") {
                                let mut aliases = Vec::new();
                                match val {
                                    Value::String(s) => aliases.push(s),
                                    Value::Array(arr) => {
                                        for v in arr {
                                            if let Some(s) = v.as_str() {
                                                aliases.push(s.to_owned());
                                            } else if self.strict_mode {
                                                return Err(format!(
                                                    "choices.objects contains non-string entry {v:?}"
                                                ));
                                            }
                                        }
                                    }
                                    other if self.strict_mode => {
                                        return Err(format!(
                                            "choices.objects must be string or array, got {other:?}"
                                        ));
                                    }
                                    _ => {}
                                }
                                let mut to_bottom = Vec::new();
                                for alias in &aliases {
                                    let oid = self.object_of(alias).map(GameObject::id)?;
                                    if !dom.contains(&oid) {
                                        if self.strict_mode {
                                            return Err(format!(
                                                "scry choices.objects alias '{alias}' not in scry domain"
                                            ));
                                        }
                                        continue;
                                    }
                                    if !to_bottom.contains(&oid) {
                                        to_bottom.push(oid);
                                    }
                                }
                                let top_first: Vec<ObjectId> = dom
                                    .iter()
                                    .copied()
                                    .filter(|id| !to_bottom.contains(id))
                                    .collect();
                                self.mark_choice_consumed("objects");
                                DecisionReply::LibraryTop(LibraryTopReply::Scry {
                                    top_first,
                                    bottom_top_first: to_bottom,
                                })
                            } else if desc_low.contains("bottom") {
                                DecisionReply::LibraryTop(LibraryTopReply::Scry {
                                    top_first: vec![],
                                    bottom_top_first: dom,
                                })
                            } else {
                                DecisionReply::LibraryTop(LibraryTopReply::Scry {
                                    top_first: dom,
                                    bottom_top_first: vec![],
                                })
                            }
                        }
                        LibraryChoiceKind::Surveil => {
                            let dom = frame.domain_top_first().to_vec();
                            if let Some(val) = self.structured_choice(hint, "objects") {
                                let mut aliases = Vec::new();
                                match val {
                                    Value::String(s) => aliases.push(s),
                                    Value::Array(arr) => {
                                        for v in arr {
                                            if let Some(s) = v.as_str() {
                                                aliases.push(s.to_owned());
                                            } else if self.strict_mode {
                                                return Err(format!(
                                                    "choices.objects contains non-string entry {v:?}"
                                                ));
                                            }
                                        }
                                    }
                                    other if self.strict_mode => {
                                        return Err(format!(
                                            "choices.objects must be string or array, got {other:?}"
                                        ));
                                    }
                                    _ => {}
                                }
                                let mut to_graveyard = Vec::new();
                                for alias in &aliases {
                                    let oid = self.object_of(alias).map(GameObject::id)?;
                                    if !dom.contains(&oid) {
                                        if self.strict_mode {
                                            return Err(format!(
                                                "surveil choices.objects alias '{alias}' not in surveil domain"
                                            ));
                                        }
                                        continue;
                                    }
                                    if !to_graveyard.contains(&oid) {
                                        to_graveyard.push(oid);
                                    }
                                }
                                let top_first: Vec<ObjectId> = dom
                                    .iter()
                                    .copied()
                                    .filter(|id| !to_graveyard.contains(id))
                                    .collect();
                                self.mark_choice_consumed("objects");
                                DecisionReply::LibraryTop(LibraryTopReply::Surveil {
                                    top_first,
                                    to_graveyard,
                                })
                            } else if desc_low.contains("graveyard") {
                                DecisionReply::LibraryTop(LibraryTopReply::Surveil {
                                    top_first: vec![],
                                    to_graveyard: dom,
                                })
                            } else {
                                DecisionReply::LibraryTop(LibraryTopReply::Surveil {
                                    top_first: dom,
                                    to_graveyard: vec![],
                                })
                            }
                        }
                        LibraryChoiceKind::Search => {
                            let elig = frame.eligible_results();
                            let picked = if desc_low.contains("fail to find")
                                || desc_low.contains("find nothing")
                            {
                                None
                            } else {
                                self.pick_object_from_hint(elig, hint)
                                    .or_else(|| elig.first().copied())
                            };
                            if frame.is_split_search() {
                                let second = if desc_low.contains("fail to find")
                                    || desc_low.contains("find nothing")
                                {
                                    None
                                } else {
                                    let rest: Vec<ObjectId> = elig
                                        .iter()
                                        .copied()
                                        .filter(|&id| Some(id) != picked)
                                        .collect();
                                    let from_choices = hint.and_then(|h| {
                                        h.choices
                                            .iter()
                                            .filter_map(|c| self.object_of(c).ok().map(|o| o.id()))
                                            .find(|id| rest.contains(id))
                                    });
                                    from_choices.or_else(|| rest.first().copied())
                                };
                                DecisionReply::LibraryTop(LibraryTopReply::SearchSplit {
                                    battlefield: picked,
                                    hand: second,
                                })
                            } else if frame.is_hand_graveyard_search() {
                                let second = if desc_low.contains("fail to find")
                                    || desc_low.contains("find nothing")
                                {
                                    None
                                } else {
                                    let rest: Vec<ObjectId> = elig
                                        .iter()
                                        .copied()
                                        .filter(|&id| Some(id) != picked)
                                        .collect();
                                    let from_choices = hint.and_then(|h| {
                                        h.choices
                                            .iter()
                                            .filter_map(|c| self.object_of(c).ok().map(|o| o.id()))
                                            .find(|id| rest.contains(id))
                                    });
                                    from_choices.or_else(|| rest.first().copied())
                                };
                                DecisionReply::LibraryTop(LibraryTopReply::SearchHandGraveyard {
                                    hand: picked,
                                    graveyard: second,
                                })
                            } else if frame.is_battlefield_batch_search()
                                || frame.is_exile_batch_search()
                            {
                                DecisionReply::LibraryTop(LibraryTopReply::SearchBattlefield {
                                    selected_in_timestamp_order: picked.into_iter().collect(),
                                })
                            } else if frame.is_bounded_batch_search() {
                                let limit = frame.search_batch_limit().max(1);
                                let mut batch: Vec<ObjectId> = Vec::new();
                                let mut had_explicit_aliases = false;
                                if !(desc_low.contains("fail to find")
                                    || desc_low.contains("find nothing"))
                                {
                                    if let Some(h) = hint {
                                        for alias in h.all_target_aliases() {
                                            if batch.len() >= limit {
                                                break;
                                            }
                                            if let Ok(obj) = self.object_of(alias)
                                                && elig.contains(&obj.id())
                                                && !batch.contains(&obj.id())
                                            {
                                                batch.push(obj.id());
                                                had_explicit_aliases = true;
                                            }
                                        }
                                    }
                                    if batch.is_empty()
                                        && let Some(p) = picked
                                    {
                                        batch.push(p);
                                    }
                                    if !had_explicit_aliases {
                                        for &oid in elig {
                                            if batch.len() >= limit {
                                                break;
                                            }
                                            if !batch.contains(&oid) {
                                                batch.push(oid);
                                            }
                                        }
                                    }
                                }
                                DecisionReply::LibraryTop(LibraryTopReply::SearchWithEntryColors {
                                    selected: batch,
                                    colors: Vec::new(),
                                })
                            } else {
                                DecisionReply::LibraryTop(LibraryTopReply::Search {
                                    selected: picked,
                                })
                            }
                        }
                    }
                }
            }
            RuleFrame::ResolutionSelect(frame) => {
                self.last_choice_accepted = Some(chooser);
                let dom = frame.domain();
                let explicit_decline = hint.and_then(|h| h.choice.as_deref()).is_some_and(|c| {
                    matches!(
                        c.trim().to_ascii_lowercase().as_str(),
                        "false" | "no" | "decline" | "none"
                    )
                });
                let need = if explicit_decline && frame.minimum() == 0 {
                    0
                } else {
                    frame.required().min(dom.len())
                };
                let mut selected = Vec::new();
                if let Some(st_map) = self
                    .structured_choice(hint, "show_and_tell")
                    .and_then(|v| v.as_object().cloned())
                    && let Some(chooser_name) = self.seat_names.get(&chooser).cloned()
                    && let Some(alias) = st_map.get(&chooser_name).and_then(Value::as_str)
                {
                    let oid = self.object_of(alias)?.id();
                    if dom.contains(&oid) {
                        self.mark_choice_consumed("show_and_tell");
                        selected.push(oid);
                    }
                }
                if selected.len() < need
                    && let Some(kp_alias) = self
                        .structured_choice(hint, "knowledge_pool_cast")
                        .and_then(|v| v.as_str().map(str::to_owned))
                    && let Ok(oid) = self.object_of(&kp_alias).map(GameObject::id)
                    && dom.contains(&oid)
                    && !selected.contains(&oid)
                {
                    self.mark_choice_consumed("knowledge_pool_cast");
                    selected.push(oid);
                }
                if selected.len() < need
                    && let Some(ex_alias) = self
                        .structured_choice(hint, "exile")
                        .and_then(|v| v.as_str().map(str::to_owned))
                    && let Ok(oid) = self.object_of(&ex_alias).map(GameObject::id)
                    && dom.contains(&oid)
                    && !selected.contains(&oid)
                {
                    self.mark_choice_consumed("exile");
                    selected.push(oid);
                }
                if selected.len() < need
                    && let Some(arr) = self
                        .structured_choice(hint, "discard")
                        .and_then(|v| v.as_array().cloned())
                {
                    for v in &arr {
                        if selected.len() >= need {
                            break;
                        }
                        if let Some(alias) = v.as_str()
                            && let Ok(oid) = self.object_of(alias).map(GameObject::id)
                            && dom.contains(&oid)
                            && !selected.contains(&oid)
                        {
                            self.mark_choice_consumed("discard");
                            selected.push(oid);
                        }
                    }
                }
                for h in [hint, self.last_step_hint.as_ref()].into_iter().flatten() {
                    for alias in h.all_target_aliases() {
                        if selected.len() >= need {
                            break;
                        }
                        if let Ok(obj) = self.object_of(alias)
                            && dom.contains(&obj.id())
                            && !selected.contains(&obj.id())
                        {
                            selected.push(obj.id());
                        }
                    }
                }
                if selected.len() < need
                    && let Some(picked) = self.pick_object_from_hint(dom, hint)
                    && !selected.contains(&picked)
                {
                    selected.push(picked);
                }
                let cards = self.game.execution().window().cards();
                for prefer_unreferenced in [true, false] {
                    for &oid in dom {
                        if selected.len() >= need {
                            break;
                        }
                        if selected.contains(&oid) {
                            continue;
                        }
                        let is_hand_card = cards
                            .get(oid)
                            .is_some_and(|o| matches!(o.zone(), ObjectZone::Hand(_)));
                        if prefer_unreferenced
                            && is_hand_card
                            && self
                                .alias_of_object(oid)
                                .is_some_and(|a| self.future_referenced_aliases.contains(&a))
                        {
                            continue;
                        }
                        selected.push(oid);
                    }
                }
                DecisionReply::SelectResolution(selected)
            }
            RuleFrame::ResolutionGraveyardOrder(frame) => {
                DecisionReply::OrderResolutionGraveyard(frame.domain().to_vec())
            }
            RuleFrame::LinkedReturnOrder(frame) => {
                DecisionReply::LinkedReturnOrder(frame.objects().to_vec())
            }
            RuleFrame::LinkedAuraChoice(frame) => {
                if self.current_step_expects_rejection {
                    let probe_target = [hint, self.last_step_hint.as_ref()]
                        .into_iter()
                        .flatten()
                        .flat_map(|h| h.all_target_aliases())
                        .find_map(|alias| {
                            self.resolve_target(alias)
                                .ok()
                                .filter(|tr| !frame.domain().contains(tr))
                        });
                    if let Some(tr) = probe_target {
                        let probe = self.try_advance(
                            chooser,
                            GameCommand::Reply {
                                decision: pending.id(),
                                choice: DecisionReply::LinkedAuraChoice(tr),
                            },
                        );
                        if let Err(err) = probe {
                            self.last_action_rejected = Some(format!("{err:?}"));
                            return Ok(false);
                        }
                    }
                }
                let structured_aura_target = self
                    .structured_choice(hint, "aura_attach")
                    .and_then(|v| v.as_object().cloned())
                    .and_then(|map| {
                        let host_alias = self
                            .alias_of_object(frame.object())
                            .and_then(|a| map.get(&a).and_then(Value::as_str).map(str::to_owned))
                            .or_else(|| {
                                (map.len() == 1)
                                    .then(|| {
                                        map.values()
                                            .next()
                                            .and_then(Value::as_str)
                                            .map(str::to_owned)
                                    })
                                    .flatten()
                            })?;
                        let tr = self.resolve_target(&host_alias).ok()?;
                        frame.domain().contains(&tr).then_some(tr)
                    });
                let target = if let Some(tr) = structured_aura_target {
                    self.mark_choice_consumed("aura_attach");
                    tr
                } else {
                    self.pick_target_from_hint(frame.domain(), hint)
                        .or_else(|| frame.domain().first().copied())
                        .ok_or_else(|| "empty LinkedAuraChoice domain".to_owned())?
                };
                DecisionReply::LinkedAuraChoice(target)
            }
            RuleFrame::TokenAuraChoice(frame) => {
                if self.current_step_expects_rejection {
                    let probe_target = [hint, self.last_step_hint.as_ref()]
                        .into_iter()
                        .flatten()
                        .flat_map(|h| h.all_target_aliases())
                        .find_map(|alias| {
                            self.resolve_target(alias)
                                .ok()
                                .filter(|tr| !frame.domain().contains(tr))
                        });
                    if let Some(tr) = probe_target {
                        let probe = self.try_advance(
                            chooser,
                            GameCommand::Reply {
                                decision: pending.id(),
                                choice: DecisionReply::TokenAuraChoice(tr),
                            },
                        );
                        if let Err(err) = probe {
                            self.last_action_rejected = Some(format!("{err:?}"));
                            return Ok(false);
                        }
                    }
                }
                let target = self
                    .pick_target_from_hint(frame.domain(), hint)
                    .or_else(|| frame.domain().first().copied())
                    .ok_or_else(|| "empty TokenAuraChoice domain".to_owned())?;
                DecisionReply::TokenAuraChoice(target)
            }
            RuleFrame::CounterReplacement(frame) => {
                self.last_choice_accepted = Some(chooser);
                // ApplyCounterDoublersFirst(k): k = number of doublers applied BEFORE additive (+1) effects.
                // Derive ordering generically from queued alias Programs' active counter modifiers.
                let mut doublers_before_adder: Option<usize> = None;
                if let Some((_, order, _)) = self.queued_replacement_order.as_ref()
                    && !order.is_empty()
                    && let Ok(eval) = self.game.execution().evaluated_characteristics()
                {
                    let mut seen_doublers = 0usize;
                    let mut saw_adder = false;
                    for alias in order {
                        let Ok(obj) = self.object_of(alias) else {
                            continue;
                        };
                        let Some(view) = eval.get(obj.id()) else {
                            continue;
                        };
                        let mut is_doubler = false;
                        let mut is_adder = false;
                        for rule in view
                            .printed_text
                            .continuous
                            .as_deref()
                            .into_iter()
                            .chain(view.printed_text.additional_battlefield_abilities.iter())
                        {
                            match rule {
                                spellwake_engine::characteristics::StaticContinuousAbility::Modifier {
                                    rule: spellwake_engine::characteristics::StaticModifierRule::DoublePlacedCounters,
                                    ..
                                } => {
                                    is_doubler = true;
                                }
                                spellwake_engine::characteristics::StaticContinuousAbility::Modifier {
                                    rule: spellwake_engine::characteristics::StaticModifierRule::DoubleActorPlacedCounters,
                                    ..
                                } if view.controller == Some(chooser) => {
                                    is_doubler = true;
                                }
                                spellwake_engine::characteristics::StaticContinuousAbility::Modifier {
                                    rule: spellwake_engine::characteristics::StaticModifierRule::HalveOpponentCounters,
                                    ..
                                } if view.controller != Some(chooser) => {
                                    is_adder = true;
                                }
                                spellwake_engine::characteristics::StaticContinuousAbility::Modifier {
                                    rule:
                                        spellwake_engine::characteristics::StaticModifierRule::ModifyCounters {
                                            add,
                                            multiply,
                                            ..
                                        },
                                    ..
                                } => {
                                    if *multiply > 1 {
                                        is_doubler = true;
                                    }
                                    if *add > 0 {
                                        is_adder = true;
                                    }
                                }
                                spellwake_engine::characteristics::StaticContinuousAbility::EventReplacement {
                                    event: spellwake_engine::characteristics::ReplaceableEvent::PutCounters { .. },
                                    action: spellwake_engine::characteristics::StaticReplacementAction::ModifyAmount {
                                        add,
                                        multiply,
                                    },
                                    ..
                                } => {
                                    if *multiply > 1 {
                                        is_doubler = true;
                                    }
                                    if matches!(
                                        add.as_ref(),
                                        spellwake_engine::program::ValueExpr::Literal(n) if n.is_positive()
                                    ) {
                                        is_adder = true;
                                    }
                                }
                                _ => {}
                            }
                        }
                        if is_adder && !saw_adder {
                            saw_adder = true;
                            doublers_before_adder = Some(seen_doublers.min(frame.doublers()));
                        } else if is_doubler && !saw_adder {
                            seen_doublers = seen_doublers.saturating_add(1);
                        }
                    }
                }
                let combined_hint = self
                    .queued_replacement_order
                    .as_ref()
                    .map(|(_, _, desc)| desc.to_ascii_lowercase())
                    .unwrap_or_else(|| desc_low.clone());
                let doublers_first = doublers_before_adder.unwrap_or_else(|| {
                    if combined_hint.contains("plus one first")
                        || combined_hint.contains("additive first")
                    {
                        0
                    } else if combined_hint.contains("doubler first")
                        || combined_hint.contains("double first")
                    {
                        frame.doublers()
                    } else {
                        0
                    }
                });
                DecisionReply::ApplyCounterDoublersFirst(doublers_first)
            }
            RuleFrame::CopyTargets(frame) => {
                self.last_choice_accepted = Some(chooser);
                if let Some(ct_map) = self
                    .structured_choice(hint, "copy_targets")
                    .and_then(|v| v.as_object().cloned())
                    && let Some(chooser_name) = self.seat_names.get(&chooser).cloned()
                    && let Some(alias) = ct_map.get(&chooser_name).and_then(Value::as_str)
                {
                    let tr = self.resolve_target(alias)?;
                    self.consumed_copy_target_seats.insert(chooser_name);
                    if ct_map
                        .keys()
                        .all(|k| self.consumed_copy_target_seats.contains(k))
                    {
                        self.mark_choice_consumed("copy_targets");
                    }
                    let orig_target = self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .iter()
                        .find(|e| e.id() == frame.original())
                        .and_then(|e| {
                            e.targets()
                                .targets()
                                .get(frame.target_ordinal())
                                .map(|t| t.choice().target)
                        });
                    let ct_choice = if Some(tr) == orig_target {
                        CopyTargetChoice::Retain
                    } else {
                        CopyTargetChoice::Change(tr)
                    };
                    return self
                        .try_advance(
                            chooser,
                            GameCommand::Reply {
                                decision: dec_id,
                                choice: DecisionReply::CopyTargets(ct_choice),
                            },
                        )
                        .map(|()| true);
                }
                let orig_target = self
                    .game
                    .execution()
                    .window()
                    .entries()
                    .iter()
                    .find(|e| e.id() == frame.original())
                    .and_then(|e| {
                        e.targets()
                            .targets()
                            .get(frame.target_ordinal())
                            .map(|t| t.choice().target)
                    });
                let orig_is_stack = matches!(orig_target, Some(TargetRef::Stack(_)));
                let explicit_list: Vec<&str> = if let Some(h) = hint {
                    if !h.choices.is_empty() {
                        h.choices.iter().map(String::as_str).collect()
                    } else if !h.targets.is_empty() {
                        h.targets.iter().map(String::as_str).collect()
                    } else if let Some(t) = h.target.as_deref().or(h.choice.as_deref()) {
                        vec![t]
                    } else {
                        Vec::new()
                    }
                } else {
                    Vec::new()
                };
                let mut picked_reply: Option<DecisionReply> = None;
                if !explicit_list.is_empty() {
                    let start = if explicit_list.len() > 1 {
                        self.copy_target_cursor.min(explicit_list.len() - 1)
                    } else {
                        0
                    };
                    let mut chosen_idx = None;
                    let orig_allows_permanent = self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .iter()
                        .find(|e| e.id() == frame.original())
                        .and_then(|e| match e.kind() {
                            StackKind::CardSpell(oid) => Some(*oid),
                            _ => None,
                        })
                        .and_then(|oid| self.game.execution().copiable_program(oid))
                        .is_some_and(|p| match &p.kind {
                            ProgramKind::Spell(s) => matches!(
                                *s.body.target,
                                BodyTarget::SpellOrPermanent { .. }
                                    | BodyTarget::Object { .. }
                                    | BodyTarget::AnyTarget(_)
                            ),
                            _ => false,
                        });
                    for (idx, &t) in explicit_list.iter().enumerate().skip(start) {
                        if let Ok(tr) = self.resolve_target(t) {
                            if orig_is_stack
                                && !orig_allows_permanent
                                && !matches!(tr, TargetRef::Stack(_))
                            {
                                continue;
                            }
                            chosen_idx = Some((idx, tr));
                            break;
                        }
                    }
                    if let Some((idx, tr)) = chosen_idx {
                        self.copy_target_cursor = idx + 1;
                        if Some(tr) == orig_target {
                            picked_reply =
                                Some(DecisionReply::CopyTargets(CopyTargetChoice::Retain));
                        } else {
                            picked_reply =
                                Some(DecisionReply::CopyTargets(CopyTargetChoice::Change(tr)));
                        }
                    }
                }
                if let Some(reply) = picked_reply {
                    reply
                } else {
                    // Only retarget from prose when the step explicitly requests redirecting /
                    // choosing new targets; otherwise retain the original target(s) (CR 707.10c).
                    fn extract_retarget_tails(text: &str, include_targeting: bool) -> Vec<&str> {
                        let mut tails = Vec::new();
                        if let Some((_, r)) = text.rsplit_once("redirected to ") {
                            tails.push(r);
                        }
                        if let Some((_, r)) = text.rsplit_once("redirect to ") {
                            tails.push(r);
                        }
                        if let Some(ri) = text.find("redirect")
                            && let Some((_, r)) = text[ri..].split_once(" to ")
                        {
                            tails.push(r);
                        }
                        if let Some((_, r)) = text.rsplit_once("new target ") {
                            tails.push(r);
                        }
                        if let Some((_, r)) = text.rsplit_once("new targets ") {
                            tails.push(r);
                        }
                        if let Some((_, r)) = text.rsplit_once("retarget ") {
                            tails.push(r);
                        }
                        if let Some((before, r)) = text.rsplit_once("targeting ")
                            && (include_targeting
                                || before.contains("copy")
                                || before.contains("copies"))
                        {
                            tails.push(r);
                        }
                        if let Some((_, r)) = text.split_once("choosing ") {
                            tails.push(r);
                        }
                        if let Some((_, r)) = text.split_once("turns ") {
                            tails.push(r);
                        }
                        if let Some((_, r)) = text.split_once("turning ") {
                            tails.push(r);
                        }
                        tails
                    }
                    let last_desc_low = self
                        .last_step_hint
                        .as_ref()
                        .map(|h| h.description.to_ascii_lowercase())
                        .unwrap_or_default();
                    let mut all_tails = extract_retarget_tails(&desc_low, true);
                    all_tails.extend(extract_retarget_tails(&last_desc_low, false));
                    let original_entry = frame.original();
                    let original_targets_stack = self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .iter()
                        .find(|e| e.id() == original_entry)
                        .is_some_and(|e| {
                            e.targets()
                                .targets()
                                .iter()
                                .any(|t| format!("{:?}", t.choice()).contains("Stack"))
                        });
                    let mut chosen_target: Option<TargetRef> = None;
                    for tail in all_tails {
                        let mut best: Option<(usize, TargetRef)> = None;
                        for (pid, &seat) in &self.players {
                            let pid_low = pid.to_ascii_lowercase();
                            let pat = format!("player {pid_low}");
                            if let Some(p) = tail.find(&pat)
                                && best.is_none_or(|(bp, _)| p < bp)
                            {
                                best = Some((p, TargetRef::Player(seat)));
                            }
                        }
                        for (alias, &cid) in &self.aliases {
                            let alias_low = alias.to_ascii_lowercase();
                            let name_low = self
                                .card_names
                                .get(&cid)
                                .map(|s| s.to_ascii_lowercase())
                                .unwrap_or_default();
                            let pos_a = tail.find(&alias_low);
                            let pos_n = if !name_low.is_empty() {
                                tail.find(&name_low)
                            } else {
                                None
                            };
                            let pos = match (pos_a, pos_n) {
                                (Some(a), Some(b)) => Some(a.min(b)),
                                (Some(a), None) => Some(a),
                                (None, Some(b)) => Some(b),
                                (None, None) => None,
                            };
                            if let Some(p) = pos
                                && let Ok(tr) = self.resolve_target(alias)
                                && (original_targets_stack || !matches!(tr, TargetRef::Stack(_)))
                                && best.is_none_or(|(bp, _)| p < bp)
                            {
                                best = Some((p, tr));
                            }
                        }
                        if let Some((_, tr)) = best {
                            chosen_target = Some(tr);
                            break;
                        }
                    }
                    if let Some(tr) = chosen_target {
                        DecisionReply::CopyTargets(CopyTargetChoice::Change(tr))
                    } else {
                        DecisionReply::CopyTargets(CopyTargetChoice::Retain)
                    }
                }
            }
            RuleFrame::ReplacementChooser(frame) => {
                let seat = frame.candidates().first().copied().unwrap_or(chooser);
                DecisionReply::ReplacementChooser(seat)
            }
            RuleFrame::OpponentChoice(frame) => {
                let seat = frame.opponents().first().copied().unwrap_or(chooser);
                DecisionReply::OpponentChoice(seat)
            }
            RuleFrame::OptionIndex(frame) => {
                let labels = frame.labels();
                let seat_vote_idx = self.seat_names.get(&chooser).and_then(|sname| {
                    let sl = sname.to_ascii_lowercase();
                    for h in [hint, self.last_step_hint.as_ref()].into_iter().flatten() {
                        let hl = h.description.to_ascii_lowercase();
                        for clause in hl.split(&[',', ';', '.'][..]) {
                            let cl = clause.trim();
                            let mentions_seat = cl.starts_with(&format!("{sl} "))
                                || cl.contains(&format!("player {sl} "))
                                || cl.contains(&format!("votes: {sl} "))
                                || cl.contains(&format!("and {sl} "));
                            if mentions_seat
                                && let Some(pos) = labels.iter().position(|l| {
                                    let ll = l.to_ascii_lowercase();
                                    !ll.is_empty() && cl.contains(&ll)
                                })
                            {
                                return Some(pos);
                            }
                        }
                    }
                    None
                });
                let ring_bearer_idx = if let Some(pos) = desc_low.find("ring-bearer") {
                    let clause = &desc_low[..pos];
                    let start = clause
                        .rfind(&['.', ';', ','][..])
                        .map(|i| i + 1)
                        .unwrap_or(0);
                    let sub = &clause[start..];
                    labels
                        .iter()
                        .position(|l| {
                            let first = l
                                .to_ascii_lowercase()
                                .split(&[' ', ','][..])
                                .next()
                                .unwrap_or("")
                                .to_owned();
                            first.len() >= 4 && sub.contains(&first)
                        })
                        .or_else(|| {
                            // Anaphoric Ring-bearer phrasing (e.g. "choosing that token as
                            // Ring-bearer" / "making it the new Ring-bearer"): prefer the
                            // label of a controlled token creature on the battlefield.
                            if sub.contains("token") || sub.contains("making it") {
                                let token_names: Vec<String> = self
                                    .game
                                    .execution()
                                    .window()
                                    .cards()
                                    .iter()
                                    .filter(|o| {
                                        o.zone() == ObjectZone::Battlefield
                                            && o.controller() == Some(chooser)
                                            && o.is_token()
                                    })
                                    .filter_map(|o| {
                                        self.game
                                            .execution()
                                            .evaluated_characteristics()
                                            .ok()
                                            .and_then(|ev| ev.get(o.id()).cloned())
                                            .and_then(|v| {
                                                v.current_names
                                                    .iter()
                                                    .next()
                                                    .map(|n| n.as_str().to_ascii_lowercase())
                                            })
                                    })
                                    .collect();
                                labels.iter().position(|l| {
                                    let ll = l.to_ascii_lowercase();
                                    token_names.iter().any(|tn| tn == &ll)
                                })
                            } else {
                                None
                            }
                        })
                } else {
                    None
                };
                let idx = ring_bearer_idx
                    .or(seat_vote_idx)
                    .or_else(|| {
                        hint.and_then(|h| h.choice.as_deref()).and_then(|ch| {
                            let cl = ch.to_ascii_lowercase();
                            labels.iter().position(|l| {
                                let ll = l.to_ascii_lowercase();
                                ll == cl || ll.contains(&cl) || cl.contains(&ll)
                            })
                        })
                    })
                    .or_else(|| {
                        labels
                            .iter()
                            .position(|l| desc_low.contains(&l.to_ascii_lowercase()))
                    })
                    .or_else(|| {
                        if labels.len() == 2
                            && (desc_low.contains("puts it on top")
                                || desc_low.contains("put on top")
                                || desc_low.contains("paying 0 life")
                                || desc_low.contains("putting it into hand")
                                || desc_low.contains("puts it into hand"))
                        {
                            Some(1)
                        } else {
                            None
                        }
                    })
                    .unwrap_or(0);
                DecisionReply::OptionIndex(idx as u8)
            }
            RuleFrame::PromptChoice(frame) => {
                self.last_choice_accepted = Some(chooser);
                let reply = match &frame.domain {
                    ResolvedPromptDomain::Objects {
                        candidates,
                        min,
                        max,
                        ..
                    } => {
                        if (self.current_step_expects_rejection || desc_low.contains("attempt"))
                            && let Some(h) = hint
                            && let Some(t) = h.target.as_deref()
                            && let Ok(obj) = self.object_of(t)
                            && !candidates.contains(&obj.id())
                        {
                            // Probe the illegal target against the engine directly so the engine rejects it.
                            let probe = self.try_advance(
                                chooser,
                                GameCommand::Reply {
                                    decision: pending.id(),
                                    choice: DecisionReply::PromptChoice(
                                        PromptChoiceReply::Objects(vec![obj.id()]),
                                    ),
                                },
                            );
                            if let Err(err) = probe {
                                self.last_action_rejected = Some(err);
                                return Ok(false);
                            }
                        }
                        let wants_zero = *min == 0
                            && (hint.is_some_and(|h| {
                                h.explicit_empty_choices
                                    || h.choice
                                        .as_deref()
                                        .is_some_and(|c| c.eq_ignore_ascii_case("decline"))
                            }) || desc_low.contains("decline")
                                || desc_low.contains("discard 0")
                                || desc_low.contains("discards 0")
                                || desc_low.contains("choose 0")
                                || desc_low.contains("chooses 0")
                                || desc_low.contains("tap 0")
                                || desc_low.contains("taps 0")
                                || desc_low.contains("0 creatures")
                                || desc_low.contains("0 cards")
                                || desc_low.contains("is offered a free cast"));
                        let is_discard_prompt = desc_low.contains("discard")
                            && !candidates.is_empty()
                            && candidates.iter().all(|&id| {
                                matches!(
                                    self.game
                                        .execution()
                                        .window()
                                        .cards()
                                        .get(id)
                                        .map(GameObject::zone),
                                    Some(ObjectZone::Hand(_))
                                )
                            });
                        let protected_from_discard = |id: ObjectId| -> bool {
                            is_discard_prompt
                                && self
                                    .alias_of_object(id)
                                    .is_some_and(|a| self.future_referenced_aliases.contains(&a))
                        };
                        let mut sel = Vec::new();
                        let cap = if wants_zero { 0 } else { (*max).max(*min) };
                        let mut prompt_keys_used: Vec<&'static str> = Vec::new();
                        if let Some(st_map) = self
                            .structured_choice(hint, "show_and_tell")
                            .and_then(|v| v.as_object().cloned())
                            && let Some(chooser_name) = self.seat_names.get(&chooser).cloned()
                            && let Some(alias) = st_map.get(&chooser_name).and_then(Value::as_str)
                            && sel.len() < cap
                        {
                            let oid = self.object_of(alias)?.id();
                            if candidates.contains(&oid) {
                                prompt_keys_used.push("show_and_tell");
                                sel.push(oid);
                            }
                        }
                        if sel.len() < cap
                            && let Some(kp_alias) = self
                                .structured_choice(hint, "knowledge_pool_cast")
                                .and_then(|v| v.as_str().map(str::to_owned))
                            && let Ok(oid) = self.object_of(&kp_alias).map(GameObject::id)
                            && candidates.contains(&oid)
                            && !sel.contains(&oid)
                        {
                            prompt_keys_used.push("knowledge_pool_cast");
                            sel.push(oid);
                        }
                        if sel.len() < cap
                            && let Some(ex_alias) = self
                                .structured_choice(hint, "exile")
                                .and_then(|v| v.as_str().map(str::to_owned))
                            && let Ok(oid) = self.object_of(&ex_alias).map(GameObject::id)
                            && candidates.contains(&oid)
                            && !sel.contains(&oid)
                        {
                            prompt_keys_used.push("exile");
                            sel.push(oid);
                        }
                        if sel.len() < cap
                            && let Some(val) = self.structured_choice(hint, "discard")
                        {
                            let mut aliases: Vec<String> = Vec::new();
                            if let Some(s) = val.as_str() {
                                aliases.push(s.to_owned());
                            } else if let Some(arr) = val.as_array() {
                                for v in arr {
                                    if let Some(s) = v.as_str() {
                                        aliases.push(s.to_owned());
                                    }
                                }
                            }
                            for alias in &aliases {
                                if sel.len() >= cap {
                                    break;
                                }
                                if let Ok(oid) = self.object_of(alias).map(GameObject::id)
                                    && candidates.contains(&oid)
                                    && !sel.contains(&oid)
                                {
                                    prompt_keys_used.push("discard");
                                    sel.push(oid);
                                }
                            }
                        }
                        if sel.len() < cap
                            && let Some(val) = self.structured_choice(hint, "objects")
                        {
                            let mut aliases: Vec<String> = Vec::new();
                            if let Some(s) = val.as_str() {
                                aliases.push(s.to_owned());
                            } else if let Some(arr) = val.as_array() {
                                for v in arr {
                                    if let Some(s) = v.as_str() {
                                        aliases.push(s.to_owned());
                                    } else if self.strict_mode {
                                        return Err(format!(
                                            "choices.objects contains non-string entry {v:?}"
                                        ));
                                    }
                                }
                            } else if self.strict_mode {
                                return Err(format!(
                                    "choices.objects must be a string or array of strings, got {val:?}"
                                ));
                            }
                            if self.strict_mode && aliases.len() > cap.saturating_sub(sel.len()) {
                                return Err(format!(
                                    "choices.objects supplied {} alias(es) for prompt with remaining capacity {}",
                                    aliases.len(),
                                    cap.saturating_sub(sel.len())
                                ));
                            }
                            let mut all_valid = !aliases.is_empty();
                            for alias in &aliases {
                                let oid = match self.object_of(alias).map(GameObject::id) {
                                    Ok(id) => id,
                                    Err(e) => {
                                        if self.strict_mode {
                                            return Err(format!("choices.objects: {e}"));
                                        }
                                        all_valid = false;
                                        continue;
                                    }
                                };
                                if !candidates.contains(&oid) {
                                    if self.strict_mode {
                                        return Err(format!(
                                            "choices.objects alias '{alias}' ({oid:?}) is not in prompt candidates"
                                        ));
                                    }
                                    all_valid = false;
                                    continue;
                                }
                                if sel.len() < cap && !sel.contains(&oid) {
                                    sel.push(oid);
                                }
                            }
                            if all_valid && !sel.is_empty() {
                                prompt_keys_used.push("objects");
                            }
                        }
                        // Pass 1: Explicit structured aliases across both `hint` and
                        // `self.last_step_hint` before prose description scanning (for discard
                        // prompts, skip `last_step_hint` targets and future-referenced hand cards).
                        let pass1_hints: Vec<&StepHint> = if is_discard_prompt {
                            hint.into_iter().collect()
                        } else {
                            [hint, self.last_step_hint.as_ref()]
                                .into_iter()
                                .flatten()
                                .collect()
                        };
                        for h in pass1_hints {
                            if let Some(sac) = h.sacrifice.as_deref()
                                && sel.len() < cap
                                && let Ok(obj) = self.object_of(sac)
                                && candidates.contains(&obj.id())
                                && !sel.contains(&obj.id())
                                && !protected_from_discard(obj.id())
                            {
                                sel.push(obj.id());
                            }
                            for alias in h.all_target_aliases() {
                                if sel.len() >= cap {
                                    break;
                                }
                                if let Ok(obj) = self.object_of(alias)
                                    && candidates.contains(&obj.id())
                                    && !sel.contains(&obj.id())
                                    && !protected_from_discard(obj.id())
                                {
                                    sel.push(obj.id());
                                }
                            }
                        }
                        for key in prompt_keys_used {
                            self.consumed_choice_keys.insert(key.to_owned());
                        }
                        // Pass 2: Prose scanning fallback when structured aliases did not fill `cap`.
                        for h in [hint, self.last_step_hint.as_ref()].into_iter().flatten() {
                            if sel.len() >= cap
                                || is_discard_prompt
                                    && !self.future_referenced_aliases.is_empty()
                                    && !h.description.to_ascii_lowercase().contains("discards ")
                                    && !h.description.to_ascii_lowercase().contains("discard ")
                            {
                                break;
                            }
                            let h_desc_low = h.description.to_ascii_lowercase();
                            if !h_desc_low.is_empty() && sel.len() < cap {
                                let entry_src_alias = self
                                    .game
                                    .execution()
                                    .window()
                                    .entries()
                                    .iter()
                                    .find(|e| e.id() == frame.entry)
                                    .and_then(|e| match e.kind() {
                                        StackKind::ActivatedAbility { source }
                                        | StackKind::TriggeredAbility { source } => {
                                            source.card_id()
                                        }
                                        StackKind::CardSpell(id) => self
                                            .game
                                            .execution()
                                            .window()
                                            .cards()
                                            .get(*id)
                                            .and_then(|c| c.card_id()),
                                        _ => None,
                                    })
                                    .and_then(|cid| self.card_aliases.get(&cid))
                                    .map(|s| s.to_ascii_lowercase());
                                if let Some(ref src_alias) = entry_src_alias {
                                    for &c in candidates {
                                        if sel.len() >= cap {
                                            break;
                                        }
                                        if !sel.contains(&c)
                                            && let Some(cand_alias) = self.alias_of_object(c)
                                        {
                                            let ca = cand_alias.to_ascii_lowercase();
                                            let linked_pat =
                                                format!("{ca} (linked to {src_alias})");
                                            if h_desc_low.contains(&linked_pat) {
                                                sel.push(c);
                                            }
                                        }
                                    }
                                }
                            }
                            if !h_desc_low.is_empty() {
                                // When the description specifies an exchange/swap target
                                // ("swaps text boxes with ...", "exchanges text boxes with ...",
                                // "enters with <target>'s text box"), prefer candidates mentioned
                                // in the post-"with " phrase so the entering source's own name
                                // earlier in the sentence doesn't steal the pick.
                                let scoped_desc: Option<&str> = [
                                    "swaps text boxes with ",
                                    "exchanges text boxes with ",
                                    "enters with ",
                                    "discards ",
                                    "discard ",
                                    "and puts ",
                                    "puts ",
                                ]
                                .iter()
                                .find_map(|pat| {
                                    if (*pat == "and puts " || *pat == "puts ")
                                        && !h_desc_low.contains("on top of library")
                                        && !h_desc_low.contains("on top of their library")
                                    {
                                        return None;
                                    }
                                    h_desc_low
                                        .find(pat)
                                        .map(|idx| &h_desc_low[idx + pat.len()..])
                                });
                                let search_slices: Vec<&str> = match scoped_desc {
                                    Some(s) => vec![s, h_desc_low.as_str()],
                                    None => vec![h_desc_low.as_str()],
                                };
                                for slice in search_slices {
                                    let mut positioned: Vec<(usize, ObjectId)> = Vec::new();
                                    for &c in candidates {
                                        if sel.contains(&c) {
                                            continue;
                                        }
                                        let alias_pos = self
                                            .alias_of_object(c)
                                            .and_then(|a| slice.find(&a.to_ascii_lowercase()));
                                        let name_pos = self
                                            .game
                                            .execution()
                                            .window()
                                            .cards()
                                            .get(c)
                                            .and_then(GameObject::card_id)
                                            .and_then(|cid| self.card_names.get(&cid))
                                            .and_then(|n| {
                                                let nl = n.to_ascii_lowercase();
                                                slice.find(&nl).or_else(|| {
                                                    nl.contains(" // ")
                                                        .then(|| {
                                                            nl.split(" // ")
                                                                .filter_map(|p| {
                                                                    let t = p.trim();
                                                                    (!t.is_empty())
                                                                        .then(|| slice.find(t))
                                                                        .flatten()
                                                                })
                                                                .min()
                                                        })
                                                        .flatten()
                                                })
                                            });
                                        let best_pos = match (alias_pos, name_pos) {
                                            (Some(a), Some(b)) => Some(a.min(b)),
                                            (Some(a), None) => Some(a),
                                            (None, Some(b)) => Some(b),
                                            (None, None) => None,
                                        };
                                        if let Some(pos) = best_pos {
                                            positioned.push((pos, c));
                                        }
                                    }
                                    positioned.sort_by_key(|&(pos, _)| pos);
                                    for (_, c) in positioned {
                                        if sel.len() >= cap {
                                            break;
                                        }
                                        if !sel.contains(&c) {
                                            sel.push(c);
                                        }
                                    }
                                    if (h_desc_low.contains("on top of library")
                                        || h_desc_low.contains("on top of their library"))
                                        && sel.len() >= 2
                                    {
                                        // LibraryOrderPos::Top pushes each card onto the top in order,
                                        // so reversing puts the first-named card on top (index 0).
                                        sel.reverse();
                                    }
                                    for &c in candidates {
                                        if sel.len() >= cap {
                                            break;
                                        }
                                        if !sel.contains(&c) && self.object_matches_hint(c, slice) {
                                            sel.push(c);
                                        }
                                    }
                                    if !sel.is_empty() {
                                        break;
                                    }
                                }
                            }
                        }
                        if cap > 0
                            && sel.is_empty()
                            && let Some(p) = self.pick_object_from_hint(candidates, hint)
                        {
                            sel.push(p);
                        }
                        for prefer_unreferenced in [true, false] {
                            for &c in candidates {
                                if sel.len() >= *min {
                                    break;
                                }
                                if prefer_unreferenced
                                    && self.alias_of_object(c).is_some_and(|a| {
                                        self.future_referenced_aliases.contains(&a)
                                    })
                                {
                                    continue;
                                }
                                if !sel.contains(&c) {
                                    sel.push(c);
                                }
                            }
                        }
                        PromptChoiceReply::Objects(sel)
                    }
                    ResolvedPromptDomain::Players {
                        candidates, min, ..
                    } => {
                        let need = usize::from(*min).min(candidates.len());
                        if let Some(picked_val) = self
                            .structured_choice(hint, "team_life_recipient")
                            .or_else(|| self.structured_choice(hint, "choose_player"))
                        {
                            let choice_key = if self
                                .structured_choice(hint, "team_life_recipient")
                                .is_some()
                            {
                                "team_life_recipient"
                            } else {
                                "choose_player"
                            };
                            let mut chosen = Vec::new();
                            if let Some(pid) = picked_val.as_str() {
                                let seat = self.seat_of(pid)?;
                                if !candidates.contains(&seat) {
                                    return Err(format!(
                                        "{choice_key} '{pid}' is not in candidates {candidates:?}"
                                    ));
                                }
                                chosen.push(seat);
                                self.mark_choice_consumed(choice_key);
                            } else if let Some(arr) = picked_val.as_array() {
                                for v in arr {
                                    if let Some(pid) = v.as_str() {
                                        let seat = self.seat_of(pid)?;
                                        if candidates.contains(&seat) && !chosen.contains(&seat) {
                                            chosen.push(seat);
                                            if chosen.len() == need {
                                                break;
                                            }
                                        }
                                    }
                                }
                                if chosen.len() < need {
                                    return Err(format!(
                                        "{choice_key} did not contain {need} eligible candidates"
                                    ));
                                }
                                self.mark_choice_consumed(choice_key);
                            } else if let Some(map) = picked_val.as_object() {
                                let chooser_name =
                                    self.seat_names.get(&chooser).cloned().unwrap_or_default();
                                if let Some(pid) = map.get(&chooser_name).and_then(Value::as_str) {
                                    let seat = self.seat_of(pid)?;
                                    if !candidates.contains(&seat) {
                                        return Err(format!(
                                            "{choice_key}[{chooser_name}] '{pid}' is not in candidates {candidates:?}"
                                        ));
                                    }
                                    chosen.push(seat);
                                    self.consumed_copy_target_seats
                                        .insert(format!("{choice_key}:{chooser_name}"));
                                    if map.keys().all(|k| {
                                        self.consumed_copy_target_seats
                                            .contains(&format!("{choice_key}:{k}"))
                                    }) {
                                        self.mark_choice_consumed(choice_key);
                                    }
                                } else {
                                    return Err(format!(
                                        "{choice_key} missing entry for chooser '{chooser_name}'"
                                    ));
                                }
                            } else {
                                return Err(format!("{choice_key} has invalid value type"));
                            }
                            PromptChoiceReply::Players(chosen)
                        } else {
                            PromptChoiceReply::Players(candidates[..need].to_vec())
                        }
                    }
                    ResolvedPromptDomain::Options {
                        labels, min, max, ..
                    } => {
                        let multi_selected: Option<Vec<u8>> = if *max > 1 {
                            let mut multi_indices: Vec<u8> = Vec::new();
                            let cap = usize::from(*max);
                            for h in [hint, self.last_step_hint.as_ref()].into_iter().flatten() {
                                for ch in &h.choices {
                                    if multi_indices.len() >= cap {
                                        break;
                                    }
                                    let cl = ch.to_ascii_lowercase();
                                    let expanded = match cl.as_str() {
                                        "w" => "white",
                                        "u" => "blue",
                                        "b" => "black",
                                        "r" => "red",
                                        "g" => "green",
                                        other => other,
                                    };
                                    if let Some(pos) = labels.iter().position(|l| {
                                        l.eq_ignore_ascii_case(&cl)
                                            || l.eq_ignore_ascii_case(expanded)
                                    }) {
                                        let pos_u8 = pos as u8;
                                        if !multi_indices.contains(&pos_u8) {
                                            multi_indices.push(pos_u8);
                                        }
                                    }
                                }
                                if !multi_indices.is_empty() {
                                    break;
                                }
                            }
                            if multi_indices.len() >= usize::from(*min) && !multi_indices.is_empty()
                            {
                                Some(multi_indices)
                            } else {
                                None
                            }
                        } else {
                            None
                        };
                        let positive_desc = Self::positive_choice_clause(&desc_low);
                        let queued_idx = if let Some((q_actor, q_order, _)) =
                            &self.queued_replacement_order
                            && *q_actor == chooser
                            && let Some(first_key) = q_order.first()
                        {
                            let key_low = first_key.to_ascii_lowercase();
                            let card_name_low = self
                                .aliases
                                .get(first_key)
                                .and_then(|cid| self.card_names.get(cid))
                                .map(|n| n.to_ascii_lowercase());
                            labels.iter().position(|l| {
                                let ll = l.to_ascii_lowercase();
                                ll == key_low
                                    || ll.contains(&key_low)
                                    || card_name_low.as_deref().is_some_and(|cn| {
                                        ll == cn || ll.contains(cn) || cn.contains(&ll)
                                    })
                            })
                        } else {
                            None
                        };
                        if queued_idx.is_some() {
                            self.last_choice_accepted = Some(chooser);
                            if let Some((_, q_order, _)) = &mut self.queued_replacement_order {
                                if !q_order.is_empty() {
                                    q_order.remove(0);
                                }
                                if q_order.is_empty() {
                                    self.queued_replacement_order = None;
                                }
                            }
                        }
                        let hint_choice_idx = if queued_idx.is_none()
                            && let Some(ch) = hint.and_then(|h| h.choice.as_deref())
                        {
                            let cl = ch.to_ascii_lowercase();
                            labels
                                .iter()
                                .position(|l| l.eq_ignore_ascii_case(&cl))
                                .or_else(|| {
                                    labels.iter().position(|l| {
                                        let ll = l.to_ascii_lowercase();
                                        cl.split(|c: char| !c.is_ascii_alphanumeric())
                                            .any(|w| w == ll)
                                    })
                                })
                        } else {
                            None
                        };
                        let queued_idx = queued_idx.or(hint_choice_idx);
                        let is_binary_yes_no = labels.len() == 2
                            && labels[0].eq_ignore_ascii_case("yes")
                            && labels[1].eq_ignore_ascii_case("no");
                        let seat_vote_idx = if is_binary_yes_no {
                            None
                        } else {
                            self.seat_names.get(&chooser).and_then(|sname| {
                                let sl = sname.to_ascii_lowercase();
                                for h in [hint, self.last_step_hint.as_ref()].into_iter().flatten()
                                {
                                    let hl = h.description.to_ascii_lowercase();
                                    for clause in hl.split(&[',', ';', '.'][..]) {
                                        let cl = clause.trim();
                                        let mentions_seat = cl.starts_with(&format!("{sl} "))
                                            || cl.contains(&format!("player {sl} "))
                                            || cl.contains(&format!("votes: {sl} "))
                                            || cl.contains(&format!("and {sl} "));
                                        if mentions_seat
                                            && let Some(pos) = labels.iter().position(|l| {
                                                let ll = l.to_ascii_lowercase();
                                                !ll.is_empty() && cl.contains(&ll)
                                            })
                                        {
                                            return Some(pos);
                                        }
                                    }
                                }
                                None
                            })
                        };
                        let label_word_matches = |text: &str, lbl: &str| -> bool {
                            let ll = lbl.to_ascii_lowercase();
                            if ll.is_empty() {
                                return false;
                            }
                            if ll.len() <= 3 {
                                text.split(|c: char| !c.is_ascii_alphanumeric())
                                    .any(|w| w == ll)
                            } else {
                                text.contains(&ll)
                            }
                        };
                        let idx = queued_idx
                            .or(seat_vote_idx)
                            .or_else(|| {
                                if is_binary_yes_no {
                                    let wants_no = desc_low.contains("declin")
                                        || desc_low.contains("chooses not")
                                        || desc_low.contains("choose not")
                                        || desc_low.contains("does not exchange")
                                        || desc_low.contains("doesn't exchange")
                                        || desc_low.contains("does not swap")
                                        || desc_low.contains("does not copy")
                                        || desc_low.contains("is offered a free cast");
                                    Some(usize::from(wants_no))
                                } else {
                                    None
                                }
                            })
                            .or_else(|| {
                                if desc_low.contains("chooses to discard")
                                    || desc_low.contains("choose discard")
                                    || desc_low.contains("chooses discard")
                                    || desc_low.contains("villainous discard")
                                    || desc_low.contains("chooses 'that player discards")
                                    || desc_low.contains("chooses \"that player discards")
                                    || desc_low.contains("discards a card' with 0 cards")
                                {
                                    labels
                                        .iter()
                                        .position(|l| l.to_ascii_lowercase().contains("discard"))
                                } else {
                                    None
                                }
                            })
                            .or_else(|| {
                                let tap_quoted = positive_desc.contains("'tap'")
                                    || positive_desc.contains("\"tap\"");
                                let untap_quoted = positive_desc.contains("'untap'")
                                    || positive_desc.contains("\"untap\"");
                                let wants_untap_word = positive_desc.contains(" untap ")
                                    || positive_desc.contains("untaps")
                                    || positive_desc.contains("untapping")
                                    || positive_desc.starts_with("untap ");
                                if tap_quoted && !untap_quoted {
                                    labels.iter().position(|l| {
                                        let ll = l.to_ascii_lowercase();
                                        ll.contains("tap") && !ll.contains("untap")
                                    })
                                } else if untap_quoted && !tap_quoted {
                                    labels
                                        .iter()
                                        .position(|l| l.to_ascii_lowercase().contains("untap"))
                                } else if (positive_desc.contains(" taps ")
                                    || positive_desc.contains(" tap ")
                                    || positive_desc.contains("tapping"))
                                    && !wants_untap_word
                                {
                                    labels.iter().position(|l| {
                                        let ll = l.to_ascii_lowercase();
                                        ll.contains("tap") && !ll.contains("untap")
                                    })
                                } else if wants_untap_word {
                                    labels
                                        .iter()
                                        .position(|l| l.to_ascii_lowercase().contains("untap"))
                                } else {
                                    None
                                }
                            })
                            .or_else(|| {
                                labels
                                    .iter()
                                    .position(|l| label_word_matches(positive_desc, l))
                            })
                            .or_else(|| {
                                labels.iter().position(|l| label_word_matches(&desc_low, l))
                            })
                            .or_else(|| {
                                if labels.len() == 2
                                    && (desc_low.contains("puts it on top")
                                        || desc_low.contains("put on top")
                                        || desc_low.contains("paying 0 life")
                                        || ((desc_low.contains("mountain")
                                            || desc_low.contains("island")
                                            || desc_low.contains("swamp")
                                            || desc_low.contains("forest")
                                            || desc_low.contains("plains"))
                                            && (desc_low.contains("mind bend")
                                                || desc_low.contains("basic land")
                                                || desc_low.contains("'mountain'")
                                                || desc_low.contains("'island'"))))
                                {
                                    Some(1)
                                } else {
                                    None
                                }
                            })
                            .unwrap_or(0) as u8;
                        if let Some(idxs) = multi_selected {
                            PromptChoiceReply::Options(idxs)
                        } else {
                            let count = usize::from(*min).max(1);
                            PromptChoiceReply::Options(vec![idx; count])
                        }
                    }
                    ResolvedPromptDomain::Number { min, max } => {
                        let hinted_num: Option<i64> = hint.and_then(|h| {
                            if !h.choices.is_empty() {
                                let idx = self
                                    .number_choice_cursor
                                    .min(h.choices.len().saturating_sub(1));
                                self.number_choice_cursor += 1;
                                h.choices
                                    .get(idx)
                                    .and_then(|s| s.trim().parse::<i64>().ok())
                            } else {
                                h.choice
                                    .as_deref()
                                    .and_then(|s| s.trim().parse::<i64>().ok())
                            }
                        });
                        if let Some(val) = hinted_num {
                            let clamped = RulesInteger::from(val).max(min.clone()).min(max.clone());
                            PromptChoiceReply::Number(clamped)
                        } else {
                            let desc_opt = hint
                                .map(|h| h.description.to_ascii_lowercase())
                                .or_else(|| {
                                    self.last_step_hint
                                        .as_ref()
                                        .map(|h| h.description.to_ascii_lowercase())
                                });
                            // Parse explicit numeric counts in prose such as "puts 3 additional
                            // lore counters on it" before falling back to bare "lore" / pick_max.
                            let prose_num: Option<i64> = desc_opt.as_deref().and_then(|d| {
                                let tokens: Vec<&str> = d.split_whitespace().collect();
                                for win in tokens.windows(2) {
                                    if matches!(win[1], "additional" | "more" | "extra")
                                        && let Ok(n) = win[0]
                                            .trim_matches(|c: char| !c.is_ascii_digit())
                                            .parse::<i64>()
                                    {
                                        return Some(n);
                                    }
                                }
                                for win in tokens.windows(2) {
                                    if matches!(win[1], "lore")
                                        && let Ok(n) = win[0]
                                            .trim_matches(|c: char| !c.is_ascii_digit())
                                            .parse::<i64>()
                                    {
                                        return Some(n);
                                    }
                                }
                                None
                            });
                            if let Some(n) = prose_num {
                                let clamped =
                                    RulesInteger::from(n).max(min.clone()).min(max.clone());
                                PromptChoiceReply::Number(clamped)
                            } else {
                                let pick_max = desc_opt.is_some_and(|d| {
                                    !d.contains("decline")
                                        && !d.contains("draw 0")
                                        && (d.contains("delayed")
                                            || d.contains("up to")
                                            || d.contains("draw"))
                                });
                                if pick_max && max > min {
                                    PromptChoiceReply::Number(max.clone())
                                } else {
                                    PromptChoiceReply::Number(min.clone())
                                }
                            }
                        }
                    }
                    ResolvedPromptDomain::Color { allowed } => {
                        let color_words: &[(ManaType, &str)] = &[
                            (ManaType::White, "white"),
                            (ManaType::Blue, "blue"),
                            (ManaType::Black, "black"),
                            (ManaType::Red, "red"),
                            (ManaType::Green, "green"),
                        ];
                        let sources: Vec<String> = [
                            hint.map(|h| h.description.to_ascii_lowercase()),
                            self.last_step_hint
                                .as_ref()
                                .map(|h| h.description.to_ascii_lowercase()),
                        ]
                        .into_iter()
                        .flatten()
                        .collect();
                        let mut pair_override: Option<[ManaType; 2]> = None;
                        'pair_search: for src in &sources {
                            for &(mt1, w1) in color_words {
                                if !allowed.contains(&mt1) {
                                    continue;
                                }
                                for &(mt2, w2) in color_words {
                                    if !allowed.contains(&mt2) || mt1 == mt2 {
                                        continue;
                                    }
                                    let pats = [
                                        format!("'{w1}' to '{w2}'"),
                                        format!("\"{w1}\" to \"{w2}\""),
                                        format!("{w1} to {w2}"),
                                        format!("'{w1}' with '{w2}'"),
                                        format!("\"{w1}\" with \"{w2}\""),
                                        format!("{w1} with {w2}"),
                                    ];
                                    if pats.iter().any(|p| src.contains(p)) {
                                        pair_override = Some([mt1, mt2]);
                                        break 'pair_search;
                                    }
                                }
                            }
                        }
                        let picked = if let Some(pair) = pair_override {
                            let idx = self.resolution_mana_color_idx.min(1);
                            self.resolution_mana_color_idx += 1;
                            pair[idx]
                        } else {
                            let search = sources.into_iter().next().unwrap_or_default();
                            let mut found: Vec<(usize, ManaType)> = Vec::new();
                            for &(mt, word) in color_words {
                                if !allowed.contains(&mt) {
                                    continue;
                                }
                                let mut offset = 0usize;
                                while let Some(rel) = search[offset..].find(word) {
                                    let abs = offset + rel;
                                    let before_ok = abs == 0
                                        || !search.as_bytes()[abs - 1].is_ascii_alphabetic();
                                    let after_idx = abs + word.len();
                                    let after_ok = after_idx >= search.len()
                                        || !search.as_bytes()[after_idx].is_ascii_alphabetic();
                                    if before_ok && after_ok {
                                        found.push((abs, mt));
                                    }
                                    offset = after_idx;
                                }
                            }
                            found.sort_by_key(|(pos, _)| *pos);
                            if !found.is_empty() {
                                let idx = self
                                    .resolution_mana_color_idx
                                    .min(found.len().saturating_sub(1));
                                self.resolution_mana_color_idx += 1;
                                found[idx].1
                            } else {
                                allowed.first().copied().unwrap_or(ManaType::Blue)
                            }
                        };
                        PromptChoiceReply::Color(picked)
                    }
                    ResolvedPromptDomain::CardType { allowed } => {
                        let primary_raw = hint
                            .map(|h| h.description.to_ascii_lowercase())
                            .unwrap_or_default();
                        let positive_primary = Self::positive_choice_clause(&primary_raw);
                        let search = [
                            primary_raw.as_str(),
                            self.last_step_hint
                                .as_ref()
                                .map(|h| h.description.as_str())
                                .unwrap_or(""),
                        ]
                        .join(" ")
                        .to_ascii_lowercase();
                        let exact_types: &[(CardType, &str)] = &[
                            (CardType::Land, "land"),
                            (CardType::Creature, "creature"),
                            (CardType::Artifact, "artifact"),
                            (CardType::Enchantment, "enchantment"),
                            (CardType::Planeswalker, "planeswalker"),
                            (CardType::Instant, "instant"),
                            (CardType::Sorcery, "sorcery"),
                            (CardType::Battle, "battle"),
                            (CardType::Kindred, "kindred"),
                        ];
                        let quoted_pick = exact_types
                            .iter()
                            .filter(|(ct, _)| allowed.is_empty() || allowed.contains(ct))
                            .filter_map(|&(ct, kw)| {
                                positive_primary
                                    .find(&format!("'{kw}'"))
                                    .or_else(|| positive_primary.find(&format!("\"{kw}\"")))
                                    .map(|pos| (pos, ct))
                            })
                            .min_by_key(|(pos, _)| *pos)
                            .map(|(_, ct)| ct);
                        let candidates: &[(CardType, &[&str])] = &[
                            (
                                CardType::Land,
                                &["land", "island", "mountain", "forest", "plains", "swamp"],
                            ),
                            (CardType::Creature, &["creature"]),
                            (CardType::Artifact, &["artifact"]),
                            (CardType::Enchantment, &["enchantment"]),
                            (CardType::Planeswalker, &["planeswalker"]),
                            (CardType::Instant, &["instant"]),
                            (CardType::Sorcery, &["sorcery"]),
                            (CardType::Battle, &["battle"]),
                            (CardType::Kindred, &["kindred", "tribal"]),
                        ];
                        let picked = quoted_pick
                            .or_else(|| {
                                candidates
                                    .iter()
                                    .filter(|(ct, _)| allowed.is_empty() || allowed.contains(ct))
                                    .filter_map(|&(ct, kws)| {
                                        kws.iter()
                                            .filter_map(|kw| positive_primary.find(kw))
                                            .min()
                                            .map(|pos| (pos, ct))
                                    })
                                    .min_by_key(|(pos, _)| *pos)
                                    .map(|(_, ct)| ct)
                            })
                            .or_else(|| {
                                candidates
                                    .iter()
                                    .filter(|(ct, _)| allowed.is_empty() || allowed.contains(ct))
                                    .find_map(|(ct, kws)| {
                                        kws.iter().any(|kw| search.contains(kw)).then_some(*ct)
                                    })
                            })
                            .unwrap_or_else(|| {
                                allowed.first().copied().unwrap_or(CardType::Creature)
                            });
                        PromptChoiceReply::CardType(picked)
                    }
                    ResolvedPromptDomain::CreatureType { allowed } => {
                        let vocab = benchmark_vocab();
                        if let Some(raw) = hint.and_then(|h| h.chosen_type.as_deref()) {
                            match vocab.resolve_label(raw.trim()) {
                                Some(cid) if allowed.is_empty() || allowed.contains(&cid) => {
                                    return Ok(self
                                        .try_advance(
                                            chooser,
                                            GameCommand::Reply {
                                                decision: pending.id(),
                                                choice: DecisionReply::PromptChoice(
                                                    PromptChoiceReply::CreatureType(cid),
                                                ),
                                            },
                                        )
                                        .is_ok());
                                }
                                _ => {
                                    self.last_action_rejected =
                                        Some(format!("invalid creature type '{raw}'"));
                                    return Ok(false);
                                }
                            }
                        }
                        // Current step `hint` always takes precedence over `self.last_step_hint`.
                        let hint_choice = hint.and_then(|h| h.choice.as_deref());
                        let fallback_hint = if hint_choice.is_none() {
                            self.last_step_hint.as_ref()
                        } else {
                            None
                        };
                        let pair_raw =
                            hint_choice
                                .and_then(|raw| raw.split_once("->"))
                                .or_else(|| {
                                    fallback_hint
                                        .and_then(|h| h.choice.as_deref())
                                        .and_then(|raw| raw.split_once("->"))
                                });
                        if let Some((from_s, to_s)) = pair_raw {
                            if self.strict_mode && self.creature_type_prompt_idx > 1 {
                                return Err(format!(
                                    "strict mode: unexpected extra CreatureType prompt (index {}) for pair '{}->{}'",
                                    self.creature_type_prompt_idx, from_s, to_s
                                ));
                            }
                            let part = if self.creature_type_prompt_idx == 0 {
                                from_s.trim()
                            } else {
                                to_s.trim()
                            };
                            match vocab.resolve_label(part) {
                                Some(tid) if allowed.is_empty() || allowed.contains(&tid) => {
                                    self.creature_type_prompt_idx += 1;
                                    PromptChoiceReply::CreatureType(tid)
                                }
                                _ if self.strict_mode => {
                                    return Err(format!(
                                        "strict mode: invalid or disallowed creature type '{part}' in pair '{from_s}->{to_s}'"
                                    ));
                                }
                                _ => {
                                    let cid = allowed
                                        .first()
                                        .copied()
                                        .or_else(|| {
                                            vocab
                                                .members()
                                                .first()
                                                .and_then(|m| vocab.resolve_label(m))
                                        })
                                        .expect("non-empty creature vocabulary");
                                    PromptChoiceReply::CreatureType(cid)
                                }
                            }
                        } else if self.strict_mode {
                            let single_raw = hint_choice
                                .or_else(|| fallback_hint.and_then(|h| h.chosen_type.as_deref()))
                                .or_else(|| fallback_hint.and_then(|h| h.choice.as_deref()));
                            let Some(raw) = single_raw else {
                                return Err(
                                    "strict mode: CreatureType prompt requires explicit chosen_type or choice"
                                        .to_owned(),
                                );
                            };
                            match vocab.resolve_label(raw.trim()) {
                                Some(tid) if allowed.is_empty() || allowed.contains(&tid) => {
                                    PromptChoiceReply::CreatureType(tid)
                                }
                                _ => {
                                    return Err(format!(
                                        "strict mode: invalid or disallowed creature type '{raw}'"
                                    ));
                                }
                            }
                        } else {
                            let mut combined_text = String::new();
                            if let Some(h) = self.last_step_hint.as_ref() {
                                combined_text.push_str(&h.description);
                                combined_text.push(' ');
                            }
                            if let Some(h) = hint {
                                combined_text.push_str(&h.description);
                            }
                            // Extract single-quoted creature types in written order (e.g. "changing 'Rogue' to 'Elf'").
                            let mut quoted_types = Vec::new();
                            let mut rest = combined_text.as_str();
                            while let Some(start) = rest.find('\'') {
                                let after = &rest[start + 1..];
                                let Some(end) = after.find('\'') else {
                                    break;
                                };
                                let token = &after[..end];
                                if let Some(tid) = vocab.resolve_label(token)
                                    && (allowed.is_empty() || allowed.contains(&tid))
                                {
                                    quoted_types.push(tid);
                                }
                                rest = &after[end + 1..];
                            }
                            let picked = if let Some(&tid) =
                                quoted_types.get(self.creature_type_prompt_idx)
                            {
                                self.creature_type_prompt_idx += 1;
                                Some(tid)
                            } else {
                                let low = combined_text.to_ascii_lowercase();
                                let mut found = None;
                                for label in vocab.members() {
                                    if low.contains(&label.to_ascii_lowercase())
                                        && let Some(tid) = vocab.resolve_label(label)
                                        && (allowed.is_empty() || allowed.contains(&tid))
                                    {
                                        found = Some(tid);
                                        break;
                                    }
                                }
                                found
                            };
                            let cid = picked
                                .or_else(|| allowed.first().copied())
                                .or_else(|| {
                                    vocab.members().first().and_then(|m| vocab.resolve_label(m))
                                })
                                .expect("non-empty creature vocabulary");
                            PromptChoiceReply::CreatureType(cid)
                        }
                    }
                    ResolvedPromptDomain::BasicLandType { allowed } => {
                        let parse_lt = |raw: &str| match raw.trim().to_ascii_lowercase().as_str() {
                            "plains" => Some(LandType::Plains),
                            "island" => Some(LandType::Island),
                            "swamp" => Some(LandType::Swamp),
                            "mountain" => Some(LandType::Mountain),
                            "forest" => Some(LandType::Forest),
                            _ => None,
                        };
                        // Current step `hint` always takes precedence over `self.last_step_hint`.
                        let active_hint = if hint
                            .is_some_and(|h| h.chosen_type.is_some() || h.choice.is_some())
                        {
                            hint
                        } else {
                            self.last_step_hint.as_ref()
                        };
                        let pair_raw = active_hint
                            .and_then(|h| h.choice.as_deref())
                            .and_then(|raw| raw.split_once("->"));
                        let explicit_raw = active_hint.and_then(|h| h.chosen_type.as_deref());
                        if let Some((from_s, to_s)) = pair_raw {
                            if self.strict_mode && self.basic_land_type_prompt_idx > 1 {
                                return Err(format!(
                                    "strict mode: unexpected extra BasicLandType prompt (index {}) for pair '{}->{}'",
                                    self.basic_land_type_prompt_idx, from_s, to_s
                                ));
                            }
                            let part = if self.basic_land_type_prompt_idx == 0 {
                                from_s
                            } else {
                                to_s
                            };
                            match parse_lt(part) {
                                Some(lt) if allowed.contains(&lt) => {
                                    self.basic_land_type_prompt_idx += 1;
                                    PromptChoiceReply::BasicLandType(lt)
                                }
                                _ if self.strict_mode => {
                                    return Err(format!(
                                        "strict mode: invalid or disallowed basic land type '{part}' in pair '{from_s}->{to_s}'"
                                    ));
                                }
                                _ => PromptChoiceReply::BasicLandType(
                                    allowed.first().copied().unwrap_or(LandType::Island),
                                ),
                            }
                        } else if let Some(raw) = explicit_raw {
                            match parse_lt(raw) {
                                Some(lt) if allowed.contains(&lt) => {
                                    PromptChoiceReply::BasicLandType(lt)
                                }
                                _ if self.strict_mode => {
                                    return Err(format!(
                                        "strict mode: invalid or disallowed basic land type '{raw}'"
                                    ));
                                }
                                _ => PromptChoiceReply::BasicLandType(
                                    allowed.first().copied().unwrap_or(LandType::Island),
                                ),
                            }
                        } else if self.strict_mode {
                            let single_choice = active_hint.and_then(|h| h.choice.as_deref());
                            let Some(raw) = single_choice else {
                                return Err(
                                    "strict mode: BasicLandType prompt requires explicit chosen_type or choice"
                                        .to_owned(),
                                );
                            };
                            match parse_lt(raw) {
                                Some(lt) if allowed.contains(&lt) => {
                                    PromptChoiceReply::BasicLandType(lt)
                                }
                                _ => {
                                    return Err(format!(
                                        "strict mode: invalid or disallowed basic land type '{raw}'"
                                    ));
                                }
                            }
                        } else {
                            let combined = format!(
                                "{} {}",
                                desc_low,
                                self.last_step_hint
                                    .as_ref()
                                    .map(|h| h.description.to_ascii_lowercase())
                                    .unwrap_or_default()
                            );
                            let mut matches: Vec<(usize, LandType)> = Vec::new();
                            for (word, lt) in [
                                ("plains", LandType::Plains),
                                ("island", LandType::Island),
                                ("swamp", LandType::Swamp),
                                ("mountain", LandType::Mountain),
                                ("forest", LandType::Forest),
                            ] {
                                if allowed.contains(&lt) {
                                    for (pos, _) in combined.match_indices(word) {
                                        matches.push((pos, lt));
                                    }
                                }
                            }
                            matches.sort_by_key(|&(pos, _)| pos);
                            let mut ordered_types: Vec<LandType> = Vec::new();
                            for (_, lt) in matches {
                                if ordered_types.last() != Some(&lt) {
                                    ordered_types.push(lt);
                                }
                            }
                            let picked = ordered_types
                                .get(self.basic_land_type_prompt_idx)
                                .copied()
                                .or_else(|| ordered_types.first().copied())
                                .or_else(|| allowed.first().copied())
                                .unwrap_or(LandType::Island);
                            self.basic_land_type_prompt_idx += 1;
                            PromptChoiceReply::BasicLandType(picked)
                        }
                    }
                    ResolvedPromptDomain::PlaneswalkerType { allowed } => {
                        PromptChoiceReply::PlaneswalkerType(
                            allowed
                                .first()
                                .copied()
                                .unwrap_or(PlaneswalkerSubtype::Jace),
                        )
                    }
                    ResolvedPromptDomain::CardName { .. } => {
                        PromptChoiceReply::CardName("Lightning Bolt".to_owned())
                    }
                    ResolvedPromptDomain::Artist | ResolvedPromptDomain::ArtistExcluding(_) => {
                        PromptChoiceReply::Artist("Artist".to_owned())
                    }
                    ResolvedPromptDomain::Partition {
                        candidates,
                        pile_count,
                        ..
                    } => {
                        let mut out = vec![Vec::new(); usize::from((*pile_count).max(1))];
                        out[0] = candidates.clone();
                        PromptChoiceReply::Partition(out)
                    }
                    ResolvedPromptDomain::Distribute {
                        candidates, total, ..
                    } => {
                        let mut dist = BTreeMap::new();
                        if let Some(&first) = candidates.first() {
                            dist.insert(first, *total);
                        }
                        PromptChoiceReply::Distribution(dist)
                    }
                    ResolvedPromptDomain::Text { prompt } => {
                        let raw_desc = hint.map(|h| h.description.as_str()).unwrap_or("");
                        let prev_desc = self
                            .last_step_hint
                            .as_ref()
                            .map(|h| h.description.as_str())
                            .unwrap_or("");
                        let chosen_text = if prompt.to_ascii_lowercase().contains("name sticker") {
                            let combined_raw = format!("{raw_desc} {prev_desc}");
                            let mut extracted: Option<String> = None;
                            // Look for single- or double-quoted sticker word like 'Guacamole' or "Elemental".
                            for delim in ['\'', '"'] {
                                let parts: Vec<&str> = combined_raw.split(delim).collect();
                                for chunk in parts.iter().skip(1).step_by(2) {
                                    let trimmed = chunk.trim();
                                    if !trimmed.is_empty()
                                        && trimmed.len() <= 24
                                        && !trimmed.contains(' ')
                                        && trimmed
                                            .chars()
                                            .all(|c| c.is_ascii_alphabetic() || c == '-')
                                    {
                                        extracted = Some(trimmed.to_owned());
                                        break;
                                    }
                                }
                                if extracted.is_some() {
                                    break;
                                }
                            }
                            if let Some(word) = extracted {
                                let low_all = combined_raw.to_ascii_lowercase();
                                if low_all.contains("word index 0")
                                    || low_all.contains("before ")
                                    || low_all.contains("prefix")
                                    || low_all.contains("ancestral recall")
                                {
                                    format!("{word}@0")
                                } else if low_all.contains("between ")
                                    || low_all.contains("word index 1")
                                {
                                    format!("{word}@1")
                                } else {
                                    word
                                }
                            } else {
                                "Sticker".to_owned()
                            }
                        } else {
                            "choice".to_owned()
                        };
                        PromptChoiceReply::Text(chosen_text)
                    }
                    ResolvedPromptDomain::Targets {
                        candidates,
                        min,
                        max,
                    } => {
                        let mut sel = Vec::new();
                        if *min == candidates.len()
                            && *max == candidates.len()
                            && candidates.len() > 1
                            && let Some(h) = hint
                            && !h.order.is_empty()
                        {
                            // CR 707.10d: benchmark `order` is top-to-bottom on the stack,
                            // whereas `CopyForEachOther` pushes copies in bottom-to-top order.
                            for alias in h.order.iter().rev() {
                                if let Ok(t) = self.resolve_target(alias)
                                    && candidates.contains(&t)
                                    && !sel.contains(&t)
                                {
                                    sel.push(t);
                                }
                            }
                        } else if let Some(h) = hint
                            && !h.targets.is_empty()
                            && *max > 1
                        {
                            for alias in &h.targets {
                                if sel.len() >= *max {
                                    break;
                                }
                                if let Ok(t) = self.resolve_target(alias)
                                    && candidates.contains(&t)
                                    && !sel.contains(&t)
                                {
                                    sel.push(t);
                                }
                            }
                        } else if let Some(t_alias) = self
                            .structured_choice(hint, "target")
                            .and_then(|v| v.as_str().map(str::to_owned))
                            && let Ok(t) = self.resolve_target(&t_alias)
                            && candidates.contains(&t)
                        {
                            self.mark_choice_consumed("target");
                            sel.push(t);
                        } else if let Some(t) = self.pick_target_from_hint(candidates, hint) {
                            sel.push(t);
                        }
                        for &c in candidates {
                            if sel.len() >= *min {
                                break;
                            }
                            if !sel.contains(&c) {
                                sel.push(c);
                            }
                        }
                        PromptChoiceReply::Targets(sel)
                    }
                };
                DecisionReply::PromptChoice(reply)
            }
            RuleFrame::ResolutionPayment(frame) => {
                self.last_choice_accepted = Some(chooser);
                let explicit_decline = hint.and_then(|h| h.choice.as_deref()).is_some_and(|c| {
                    matches!(
                        c.trim().to_ascii_lowercase().as_str(),
                        "false" | "no" | "decline" | "none"
                    )
                });
                if explicit_decline
                    || desc_low.contains("decline")
                    || desc_low.contains("do not pay")
                {
                    DecisionReply::ResolutionPayment(ResolutionPaymentReply::Decline)
                } else {
                    self.auto_tap_mana_sources_if_needed(chooser, frame.cost());
                    if let Some(refreshed) = self.game.pending_decision() {
                        dec_id = refreshed.id();
                    }
                    if let Ok(pay) = self.build_mana_payment(chooser, frame.cost()) {
                        DecisionReply::ResolutionPayment(ResolutionPaymentReply::Pay(pay))
                    } else {
                        DecisionReply::ResolutionPayment(ResolutionPaymentReply::Decline)
                    }
                }
            }
            RuleFrame::ManaColor(frame) => {
                let structured_color = self
                    .structured_choice(hint, "chosen_color")
                    .and_then(|v| v.as_str().map(str::to_owned));
                if structured_color.is_some() {
                    self.mark_choice_consumed("chosen_color");
                }
                let explicit_color = structured_color
                    .as_deref()
                    .or_else(|| hint.and_then(|h| h.chosen_color.as_deref()))
                    .and_then(|c| match c.trim().to_ascii_uppercase().as_str() {
                        "W" | "WHITE" => Some(ManaType::White),
                        "U" | "BLUE" => Some(ManaType::Blue),
                        "B" | "BLACK" => Some(ManaType::Black),
                        "R" | "RED" => Some(ManaType::Red),
                        "G" | "GREEN" => Some(ManaType::Green),
                        _ => None,
                    })
                    .filter(|mt| frame.colors().contains(mt));
                let ability_hint = hint
                    .and_then(|h| h._ability.as_deref())
                    .map(str::to_ascii_lowercase)
                    .unwrap_or_default();
                let color_haystack = format!("{ability_hint} {desc_low}");
                let hinted_color = explicit_color.or_else(|| {
                    [
                        ("{w}", ManaType::White),
                        ("{u}", ManaType::Blue),
                        ("{b}", ManaType::Black),
                        ("{r}", ManaType::Red),
                        ("{g}", ManaType::Green),
                        ("add-w", ManaType::White),
                        ("add-u", ManaType::Blue),
                        ("add-b", ManaType::Black),
                        ("add-r", ManaType::Red),
                        ("add-g", ManaType::Green),
                        ("white", ManaType::White),
                        ("blue", ManaType::Blue),
                        ("black", ManaType::Black),
                        ("red", ManaType::Red),
                        ("green", ManaType::Green),
                    ]
                    .into_iter()
                    .find(|(pat, mt)| color_haystack.contains(pat) && frame.colors().contains(mt))
                    .map(|(_, mt)| mt)
                });
                let mt = hinted_color
                    .or_else(|| frame.colors().iter().next().copied())
                    .unwrap_or(ManaType::Blue);
                DecisionReply::ManaColor(mt)
            }
            RuleFrame::ResolutionManaColor(frame) => {
                if let Some((_, _, total)) = frame.split() {
                    DecisionReply::SplitMana(total.clone())
                } else {
                    let structured_color = self
                        .structured_choice(hint, "chosen_color")
                        .and_then(|v| v.as_str().map(str::to_owned));
                    if structured_color.is_some() {
                        self.mark_choice_consumed("chosen_color");
                    }
                    let explicit_color = structured_color
                        .as_deref()
                        .or_else(|| hint.and_then(|h| h.chosen_color.as_deref()))
                        .and_then(|c| match c.trim().to_ascii_uppercase().as_str() {
                            "W" | "WHITE" => Some(ManaType::White),
                            "U" | "BLUE" => Some(ManaType::Blue),
                            "B" | "BLACK" => Some(ManaType::Black),
                            "R" | "RED" => Some(ManaType::Red),
                            "G" | "GREEN" => Some(ManaType::Green),
                            _ => None,
                        })
                        .filter(|mt| frame.colors().contains(mt));
                    // Parse ordered `{W}/{U}/{B}/{R}/{G}` pips (e.g. "adds {B}{R}{R}" or
                    // "adds {W}{U}{G}") and serve the k-th pip across repeated prompts in a step.
                    let pip_src = desc_low
                        .rsplit_once("adds ")
                        .map(|(_, r)| r)
                        .unwrap_or(&desc_low);
                    let mut ordered_pips: Vec<ManaType> = Vec::new();
                    let bytes = pip_src.as_bytes();
                    let mut i = 0;
                    while i + 2 < bytes.len() {
                        if bytes[i] == b'{' && bytes[i + 2] == b'}' {
                            let mt = match bytes[i + 1] {
                                b'w' => Some(ManaType::White),
                                b'u' => Some(ManaType::Blue),
                                b'b' => Some(ManaType::Black),
                                b'r' => Some(ManaType::Red),
                                b'g' => Some(ManaType::Green),
                                _ => None,
                            };
                            if let Some(m) = mt
                                && frame.colors().contains(&m)
                            {
                                ordered_pips.push(m);
                            }
                            i += 3;
                        } else {
                            i += 1;
                        }
                    }
                    let hinted_color = explicit_color.or_else(|| {
                        if !ordered_pips.is_empty() {
                            let pick = ordered_pips
                                .get(self.resolution_mana_color_idx)
                                .or_else(|| ordered_pips.last())
                                .copied();
                            self.resolution_mana_color_idx += 1;
                            pick
                        } else {
                            [
                                ("{w}", ManaType::White),
                                ("{u}", ManaType::Blue),
                                ("{b}", ManaType::Black),
                                ("{r}", ManaType::Red),
                                ("{g}", ManaType::Green),
                                ("white", ManaType::White),
                                ("blue", ManaType::Blue),
                                ("black", ManaType::Black),
                                ("red", ManaType::Red),
                                ("green", ManaType::Green),
                            ]
                            .into_iter()
                            .find(|(pat, mt)| desc_low.contains(pat) && frame.colors().contains(mt))
                            .map(|(_, mt)| mt)
                        }
                    });
                    let mt = hinted_color
                        .or_else(|| frame.colors().iter().next().copied())
                        .unwrap_or(ManaType::Blue);
                    DecisionReply::ManaColor(mt)
                }
            }
            RuleFrame::CreatureType(frame) => {
                let vocab = benchmark_vocab();
                if let Some(raw) = hint.and_then(|h| h.chosen_type.as_deref()) {
                    match vocab.resolve_label(raw) {
                        Some(cid) if !frame.excluding().contains(&cid) => {
                            self.last_choice_accepted = Some(chooser);
                            self.try_advance(
                                chooser,
                                GameCommand::Reply {
                                    decision: pending.id(),
                                    choice: DecisionReply::CreatureType(cid),
                                },
                            )?;
                            return Ok(true);
                        }
                        _ => {
                            self.last_action_rejected =
                                Some(format!("invalid creature type '{raw}'"));
                            return Ok(false);
                        }
                    }
                }
                let combined_desc = format!(
                    "{} {}",
                    self.last_step_hint
                        .as_ref()
                        .map(|h| h.description.as_str())
                        .unwrap_or(""),
                    hint.map(|h| h.description.as_str()).unwrap_or("")
                );
                // Extract single-quoted creature type mentions in order (e.g. "changing 'Rogue' to 'Elf'")
                let mut quoted_types = Vec::new();
                let mut rest = combined_desc.as_str();
                while let Some(s) = rest.find('\'') {
                    let after = &rest[s + 1..];
                    if let Some(e) = after.find('\'') {
                        let tok = &after[..e];
                        if let Some(cid) = vocab.resolve_label(tok)
                            && !frame.excluding().contains(&cid)
                        {
                            quoted_types.push(cid);
                        }
                        rest = &after[e + 1..];
                    } else {
                        break;
                    }
                }
                let pick_idx = frame.previously_named().len();
                let cid = quoted_types
                    .get(pick_idx)
                    .copied()
                    .or_else(|| {
                        let desc_low_full = combined_desc.to_ascii_lowercase();
                        vocab
                            .members()
                            .iter()
                            .filter_map(|m| {
                                let id = vocab.resolve_label(m)?;
                                if !frame.excluding().contains(&id)
                                    && desc_low_full.contains(&m.to_ascii_lowercase())
                                {
                                    Some(id)
                                } else {
                                    None
                                }
                            })
                            .next()
                    })
                    .or_else(|| {
                        vocab
                            .members()
                            .iter()
                            .filter_map(|m| vocab.resolve_label(m))
                            .find(|id| !frame.excluding().contains(id))
                    })
                    .expect("available creature type");
                DecisionReply::CreatureType(cid)
            }
            RuleFrame::Proliferate(frame) => {
                let domain_vec: Vec<TargetRef> = frame.domain().keys().copied().collect();
                let mut picked = Vec::new();
                if let Some(arr) = self
                    .structured_choice(hint, "proliferate")
                    .and_then(|v| v.as_array().cloned())
                {
                    self.mark_choice_consumed("proliferate");
                    for v in &arr {
                        let alias = v
                            .as_str()
                            .ok_or_else(|| "proliferate choice must be string alias".to_owned())?;
                        let tr = self.resolve_target(alias)?;
                        if !domain_vec.contains(&tr) {
                            return Err(format!(
                                "structured proliferate target '{alias}' not in Proliferate domain"
                            ));
                        }
                        if !picked.contains(&tr) {
                            picked.push(tr);
                        }
                    }
                } else if let Some(t) = self.pick_target_from_hint(&domain_vec, hint) {
                    picked.push(t);
                } else {
                    picked = domain_vec;
                }
                DecisionReply::Proliferate(picked)
            }
            RuleFrame::RevealedPiles(frame) => {
                use spellwake_engine::effects::PileChoice;
                match frame.choice() {
                    PileChoice::Divide(domain) => {
                        if let Some(expected_splitter) = self
                            .structured_choice(hint, "pile_splitter")
                            .and_then(|v| v.as_str().map(str::to_owned))
                        {
                            self.mark_choice_consumed("pile_splitter");
                            let want_seat = self.seat_of(&expected_splitter)?;
                            if chooser != want_seat {
                                return Err(format!(
                                    "pile_splitter mismatch: engine selected {chooser:?}, expected {want_seat:?} ({expected_splitter})"
                                ));
                            }
                        }
                        if let Some(split) = self
                            .structured_choice(hint, "pile_split")
                            .and_then(|v| v.as_array().cloned())
                        {
                            if split.len() != 2 {
                                return Err(format!(
                                    "pile_split must have exactly 2 piles, got {}",
                                    split.len()
                                ));
                            }
                            let p1_aliases = split[0]
                                .as_array()
                                .ok_or_else(|| "pile_split[0] must be an array".to_owned())?;
                            let p2_aliases = split[1]
                                .as_array()
                                .ok_or_else(|| "pile_split[1] must be an array".to_owned())?;
                            self.mark_choice_consumed("pile_split");
                            let mut seen = BTreeSet::new();
                            let mut pile1 = Vec::new();
                            for v in p1_aliases {
                                let alias = v.as_str().ok_or_else(|| {
                                    "pile_split[0] alias must be string".to_owned()
                                })?;
                                let oid = domain
                                    .iter()
                                    .copied()
                                    .find(|&id| self.alias_of_object(id).as_deref() == Some(alias))
                                    .ok_or_else(|| {
                                        format!(
                                            "pile_split[0] alias '{alias}' not in RevealedPiles domain"
                                        )
                                    })?;
                                if !seen.insert(oid) {
                                    return Err(format!(
                                        "pile_split duplicate alias '{alias}' across piles"
                                    ));
                                }
                                pile1.push(oid);
                            }
                            for v in p2_aliases {
                                let alias = v.as_str().ok_or_else(|| {
                                    "pile_split[1] alias must be string".to_owned()
                                })?;
                                let oid = domain
                                    .iter()
                                    .copied()
                                    .find(|&id| self.alias_of_object(id).as_deref() == Some(alias))
                                    .ok_or_else(|| {
                                        format!(
                                            "pile_split[1] alias '{alias}' not in RevealedPiles domain"
                                        )
                                    })?;
                                if !seen.insert(oid) {
                                    return Err(format!(
                                        "pile_split duplicate alias '{alias}' across piles"
                                    ));
                                }
                            }
                            if seen.len() != domain.len() {
                                return Err(format!(
                                    "pile_split must partition all {} revealed cards, got {}",
                                    domain.len(),
                                    seen.len()
                                ));
                            }
                            DecisionReply::SelectResolution(pile1)
                        } else {
                            let raw_desc = if self.strict_mode {
                                ""
                            } else {
                                hint.map(|h| h.description.as_str()).unwrap_or("")
                            };
                            let prev_desc = if self.strict_mode {
                                ""
                            } else {
                                self.last_step_hint
                                    .as_ref()
                                    .map(|h| h.description.as_str())
                                    .unwrap_or("")
                            };
                            let combined = format!("{raw_desc} {prev_desc}");
                            let mut pile1: Vec<ObjectId> = Vec::new();
                            let low = combined.to_ascii_lowercase();
                            if let Some(p1_idx) = low.find("pile 1") {
                                let after = &combined[p1_idx + 6..];
                                let end = after
                                    .to_ascii_lowercase()
                                    .find("pile 2")
                                    .unwrap_or(after.len());
                                let slice = &after[..end];
                                for &oid in domain {
                                    if let Some(al) = self.alias_of_object(oid)
                                        && slice.contains(&al)
                                    {
                                        pile1.push(oid);
                                    }
                                }
                            }
                            if pile1.is_empty() && !domain.is_empty() {
                                pile1.push(domain[0]);
                            }
                            DecisionReply::SelectResolution(pile1)
                        }
                    }
                    PileChoice::Take { .. } => {
                        if let Some(choice_num) = self
                            .structured_choice(hint, "pile_choice")
                            .and_then(|v| v.as_u64())
                        {
                            self.mark_choice_consumed("pile_choice");
                            let idx = u8::try_from(choice_num)
                                .map_err(|_| "invalid pile_choice".to_owned())?;
                            if idx != 1 && idx != 2 {
                                return Err(format!("pile_choice must be 1 or 2, got {idx}"));
                            }
                            DecisionReply::ChoosePile(idx)
                        } else {
                            let raw_desc = if self.strict_mode {
                                ""
                            } else {
                                hint.map(|h| h.description.as_str()).unwrap_or("")
                            };
                            let prev_desc = if self.strict_mode {
                                ""
                            } else {
                                self.last_step_hint
                                    .as_ref()
                                    .map(|h| h.description.as_str())
                                    .unwrap_or("")
                            };
                            let low = format!("{raw_desc} {prev_desc}").to_ascii_lowercase();
                            let pick = if low.contains("puts pile 2 into hand")
                                || low.contains("chooses pile 2")
                            {
                                2
                            } else {
                                1
                            };
                            DecisionReply::ChoosePile(pick)
                        }
                    }
                    PileChoice::BottomOrder(domain) | PileChoice::GraveyardOrder(domain) => {
                        DecisionReply::OrderResolutionGraveyard(domain.clone())
                    }
                }
            }
            RuleFrame::DrawReplacement(frame) => {
                self.last_choice_accepted = Some(chooser);
                match &frame.domain {
                    DrawReplacementDomain::Collector(seats) => DecisionReply::DrawReplacement(
                        DrawReplacementChoice::Collector(seats.first().copied().unwrap_or(chooser)),
                    ),
                    DrawReplacementDomain::OrderSources(sources) => {
                        let picked = self
                            .queued_replacement_order
                            .as_ref()
                            .and_then(|(_, order, _)| {
                                order.iter().find_map(|label| {
                                    let low = label.to_ascii_lowercase();
                                    sources.iter().copied().find(|&oid| {
                                        self.alias_of_object(oid)
                                            .is_some_and(|a| a.to_ascii_lowercase() == low)
                                            || self.object_matches_hint(oid, &low)
                                    })
                                })
                            })
                            .or_else(|| self.pick_object_from_hint(sources, hint))
                            .or_else(|| sources.first().copied())
                            .ok_or_else(|| "empty OrderSources domain".to_owned())?;
                        DecisionReply::DrawReplacement(DrawReplacementChoice::Source(picked))
                    }
                    DrawReplacementDomain::LandKind => {
                        if let Some(ab_val) = self.structured_choice(hint, "abundance") {
                            self.mark_choice_consumed("abundance");
                            let picked_str = if let Some(s) = ab_val.as_str() {
                                self.abundance_choices_made += 1;
                                Some(s.to_owned())
                            } else if let Some(arr) = ab_val.as_array() {
                                let idx = self.abundance_choices_made;
                                self.abundance_choices_made += 1;
                                arr.get(idx)
                                    .or_else(|| arr.last())
                                    .and_then(Value::as_str)
                                    .map(str::to_owned)
                            } else {
                                None
                            };
                            let choice = match picked_str
                                .as_deref()
                                .map(str::to_ascii_lowercase)
                                .as_deref()
                            {
                                Some("land") => DrawReplacementChoice::Land,
                                Some("nonland") => DrawReplacementChoice::Nonland,
                                Some("draw") => DrawReplacementChoice::Draw,
                                other => {
                                    return Err(format!(
                                        "invalid structured abundance choice: {other:?}"
                                    ));
                                }
                            };
                            DecisionReply::DrawReplacement(choice)
                        } else {
                            let mut ordered_choices: Vec<DrawReplacementChoice> = Vec::new();
                            let mut scan_idx = 0usize;
                            while scan_idx < desc_low.len() {
                                let rest = &desc_low[scan_idx..];
                                let next_nonland = rest.find("nonland");
                                let next_land = ["choosing land", "chooses land", "choose land"]
                                    .iter()
                                    .filter_map(|pat| rest.find(pat))
                                    .min();
                                match (next_nonland, next_land) {
                                    (Some(nl), Some(l)) if nl < l => {
                                        ordered_choices.push(DrawReplacementChoice::Nonland);
                                        scan_idx += nl + "nonland".len();
                                    }
                                    (_, Some(l)) => {
                                        ordered_choices.push(DrawReplacementChoice::Land);
                                        scan_idx += l + "choose land".len();
                                    }
                                    (Some(nl), None) => {
                                        ordered_choices.push(DrawReplacementChoice::Nonland);
                                        scan_idx += nl + "nonland".len();
                                    }
                                    (None, None) => break,
                                }
                            }
                            let choice = if let Some(picked) =
                                ordered_choices.get(self.abundance_choices_made)
                            {
                                self.abundance_choices_made += 1;
                                picked.clone()
                            } else if let Some(last) = ordered_choices.last() {
                                self.abundance_choices_made += 1;
                                last.clone()
                            } else if desc_low.contains("abundance") {
                                self.abundance_choices_made += 1;
                                DrawReplacementChoice::Land
                            } else {
                                DrawReplacementChoice::Draw
                            };
                            DecisionReply::DrawReplacement(choice)
                        }
                    }
                    DrawReplacementDomain::Miracle { .. } => DecisionReply::DrawReplacement(
                        DrawReplacementChoice::Miracle(!desc_low.contains("decline")),
                    ),
                    DrawReplacementDomain::Bottom(cards) => {
                        DecisionReply::DrawReplacement(DrawReplacementChoice::Bottom(cards.clone()))
                    }
                    DrawReplacementDomain::OpponentLibrary(seats) => {
                        DecisionReply::DrawReplacement(DrawReplacementChoice::OpponentLibrary(
                            seats.first().copied().unwrap_or(chooser),
                        ))
                    }
                    DrawReplacementDomain::RevealOpponentPayLife { .. } => {
                        DecisionReply::DrawReplacement(DrawReplacementChoice::PayLifeToMill(false))
                    }
                    DrawReplacementDomain::Dredge(cards) => {
                        let explicit_decline = hint
                            .and_then(|h| h.choice.as_deref())
                            .map(str::to_ascii_lowercase)
                            .is_some_and(|c| {
                                matches!(c.as_str(), "decline" | "draw" | "no" | "none")
                            });
                        let picked = if !explicit_decline
                            && (desc_low.contains("dredge")
                                || hint.is_some_and(|h| h.choice.is_some()))
                        {
                            self.pick_object_from_hint(cards, hint)
                                .or_else(|| cards.first().copied())
                        } else {
                            None
                        };
                        DecisionReply::DrawReplacement(DrawReplacementChoice::Dredge(picked))
                    }
                }
            }
            RuleFrame::Mutation(_) => {
                let cleaned = desc_low
                    .replace("under cr", "")
                    .replace("under your control", "")
                    .replace("under player", "")
                    .replace("under its", "");
                let on_top = if cleaned.contains("underneath")
                    || cleaned.contains("under ")
                    || cleaned.contains("bottom")
                {
                    false
                } else if cleaned.contains("on top") || cleaned.contains("over ") {
                    true
                } else {
                    self.last_mutate_on_top.unwrap_or(true)
                };
                DecisionReply::MutateOnTop(on_top)
            }
            RuleFrame::CastRecovery(_) => DecisionReply::CastRecovery(CastRecoveryChoice::Abandon),
            RuleFrame::TransformOrder(frame) => {
                DecisionReply::TransformOrder(frame.objects().to_vec())
            }
            RuleFrame::TimestampOrder(frame) => {
                DecisionReply::TimestampOrder(frame.members().iter().map(|m| m.member).collect())
            }
            RuleFrame::UntapKeepTapped(_) => DecisionReply::UntapKeepTapped(vec![]),
            RuleFrame::TokenDefender(frame) => {
                let d = frame
                    .defenders()
                    .next()
                    .ok_or_else(|| "empty TokenDefender".to_owned())?;
                DecisionReply::TokenDefender(d)
            }
            RuleFrame::MyriadDefender(frame) => {
                DecisionReply::MyriadDefender(frame.defenders().next())
            }
            RuleFrame::ReselectAttackDefender(frame) => {
                let att_id = frame.attacker();
                let mut chosen: Option<TargetRef> = None;
                let mut keep_unchanged = false;
                if !desc_low.is_empty() {
                    let att_alias = self
                        .alias_of_object(att_id)
                        .as_deref()
                        .map(str::to_ascii_lowercase);
                    let att_name = self.name_of_object(att_id).map(|n| n.to_ascii_lowercase());
                    let matches_att_in = |seg: &str| {
                        att_alias.as_deref().is_some_and(|a| seg.contains(a))
                            || att_name.as_deref().is_some_and(|n| seg.contains(n))
                            || self.object_matches_hint(att_id, seg)
                    };
                    if let Some(pos) = desc_low.find("leaving ")
                        && matches_att_in(&desc_low[pos..])
                    {
                        keep_unchanged = true;
                    }
                    if !keep_unchanged {
                        let redir_slice = desc_low
                            .find("redirect")
                            .map(|p| &desc_low[p..])
                            .unwrap_or(&desc_low);
                        let end = redir_slice.find("leaving ").unwrap_or(redir_slice.len());
                        let seg = &redir_slice[..end];
                        if matches_att_in(seg) {
                            for tr in frame.defenders() {
                                if let TargetRef::Player(s) = tr
                                    && let Some(pname) = self.seat_names.get(&s)
                                    && seg
                                        .contains(&format!("player {}", pname.to_ascii_lowercase()))
                                {
                                    chosen = Some(tr);
                                    break;
                                }
                            }
                        }
                    }
                }
                if keep_unchanged {
                    DecisionReply::ReselectAttackDefender(None)
                } else {
                    DecisionReply::ReselectAttackDefender(
                        chosen.or_else(|| frame.defenders().next()),
                    )
                }
            }
            RuleFrame::Damage(DamageDecision::Order(frame)) => {
                let apps = frame.applications();
                let picked = if let Some((pref_actor, order_list, desc)) =
                    self.queued_replacement_order.clone()
                {
                    let combined_hint = if !order_list.is_empty() {
                        order_list[0].clone()
                    } else {
                        desc
                    };
                    if pref_actor == chooser {
                        self.last_choice_accepted = Some(chooser);
                    }
                    self.choose_replacement_application(apps, &combined_hint)
                        .unwrap_or(apps[0])
                } else if let Some(h) = hint {
                    self.choose_replacement_application(apps, &h.description)
                        .unwrap_or(apps[0])
                } else {
                    apps[0]
                };
                self.last_choice_accepted = Some(chooser);
                DecisionReply::DamageOrder(picked)
            }
            RuleFrame::Damage(DamageDecision::Allocation(frame)) => {
                let mut allocs = Vec::new();
                let mut rem = ri_i64(frame.required());
                for dom in frame.eligible() {
                    if rem <= 0 {
                        break;
                    }
                    let take = rem.min(ri_i64(dom.amount()));
                    if take > 0 {
                        allocs.push(spellwake_engine::damage::DamageAllocation {
                            attempt: dom.attempt(),
                            amount: RulesInteger::from(take),
                        });
                        rem -= take;
                    }
                }
                DecisionReply::AllocatePrevention(allocs)
            }
            RuleFrame::Combat(CombatDecision::Attackers(att_frame)) => {
                if let Some(attack_cost) = att_frame.payment() {
                    let req_cost = ManaCost {
                        generic: attack_cost.generic.clone(),
                        required: BTreeMap::new(),
                    };
                    if let Ok(mana) = self.build_mana_payment(chooser, &req_cost) {
                        DecisionReply::PayAttackCost {
                            selected_objects: vec![],
                            life_symbols: 0.into(),
                            mana,
                        }
                    } else {
                        DecisionReply::RedeclareAttackers
                    }
                } else {
                    let mut decls = Vec::new();
                    if let Some(h) = hint
                        && !desc_low.contains("no attack")
                        && (desc_low.contains("attacks with")
                            || !h.targets.is_empty()
                            || h.source.is_some())
                    {
                        let defender = h
                            .target
                            .as_deref()
                            .and_then(|t| self.players.get(t).copied())
                            .or_else(|| self.players.values().copied().find(|&s| s != chooser));
                        if let Some(defender) = defender {
                            for &oid in att_frame.eligible_attackers() {
                                let explicit = h.source.as_deref().is_some_and(|s| {
                                    self.object_of(s).is_ok_and(|o| o.id() == oid)
                                }) || h
                                    .all_target_aliases()
                                    .iter()
                                    .any(|a| self.object_of(a).is_ok_and(|o| o.id() == oid));
                                if explicit || self.object_matches_hint(oid, &desc_low) {
                                    decls.push(AttackDeclaration {
                                        attacker: oid,
                                        defender,
                                        defending_planeswalker: None,
                                    });
                                }
                            }
                        }
                    }
                    DecisionReply::DeclareAttackers(decls)
                }
            }
            RuleFrame::Combat(CombatDecision::Blockers(_)) => {
                DecisionReply::DeclareBlockers(vec![])
            }
            RuleFrame::Combat(CombatDecision::DamageAssignments(frame)) => {
                let mut all_assignments = Vec::new();
                for domain in frame.domains() {
                    let power = ri_i64(domain.power());
                    // First check explicit `assignments: [{source, target, amount}, ...]` then `order: ["target:amt", ...]`.
                    let mut explicit_allocs: Vec<(DamageRecipient, i64)> = Vec::new();
                    if let Some(h) = hint
                        && !h.assignments.is_empty()
                    {
                        for (src_alias, tgt_alias, amt) in &h.assignments {
                            let src_matches = self
                                .object_of(src_alias)
                                .is_ok_and(|o| o.id() == domain.source())
                                || self
                                    .alias_of_object(domain.source())
                                    .is_some_and(|a| a.eq_ignore_ascii_case(src_alias));
                            if !src_matches {
                                continue;
                            }
                            let matched =
                                domain.recipients().iter().copied().find(|&rec| match rec {
                                    DamageRecipient::Creature(id)
                                    | DamageRecipient::Planeswalker(id)
                                    | DamageRecipient::Battle(id) => {
                                        self.object_of(tgt_alias).is_ok_and(|o| o.id() == id)
                                            || self
                                                .alias_of_object(id)
                                                .is_some_and(|a| a.eq_ignore_ascii_case(tgt_alias))
                                    }
                                    DamageRecipient::Player(s) => {
                                        self.players.get(tgt_alias).is_some_and(|&ps| ps == s)
                                            || self
                                                .seat_names
                                                .get(&s)
                                                .is_some_and(|n| n.eq_ignore_ascii_case(tgt_alias))
                                    }
                                });
                            if let Some(rec) = matched {
                                explicit_allocs.push((rec, *amt));
                            }
                        }
                    }
                    if explicit_allocs.is_empty()
                        && let Some(h) = hint
                        && !h.order.is_empty()
                    {
                        let mut parsed_order: Vec<(DamageRecipient, i64)> = Vec::new();
                        for entry in &h.order {
                            if let Some((lhs, rhs)) = entry.split_once(':')
                                && let Ok(amt) = rhs.trim().parse::<i64>()
                            {
                                let key = lhs.trim();
                                let matched =
                                    domain.recipients().iter().copied().find(|&rec| match rec {
                                        DamageRecipient::Creature(id)
                                        | DamageRecipient::Planeswalker(id)
                                        | DamageRecipient::Battle(id) => {
                                            self.object_of(key).is_ok_and(|o| o.id() == id)
                                                || self
                                                    .alias_of_object(id)
                                                    .is_some_and(|a| a.eq_ignore_ascii_case(key))
                                        }
                                        DamageRecipient::Player(s) => {
                                            self.players.get(key).is_some_and(|&ps| ps == s)
                                                || self
                                                    .seat_names
                                                    .get(&s)
                                                    .is_some_and(|n| n.eq_ignore_ascii_case(key))
                                        }
                                    });
                                if let Some(rec) = matched {
                                    parsed_order.push((rec, amt));
                                }
                            }
                        }
                        if !parsed_order.is_empty() {
                            explicit_allocs = parsed_order;
                        }
                    }
                    // Next check for explicit per-recipient damage amounts in the step description
                    // (e.g. "assigns 1 damage to devil_1, 5 damage to devil_2, and 0 to devil_3",
                    // "2 to Benalish Infantry and 1 to Wind Drake").
                    if explicit_allocs.is_empty() && !desc_low.is_empty() {
                        for &rec in domain.recipients() {
                            let mut labels: Vec<String> = Vec::new();
                            match rec {
                                DamageRecipient::Creature(id)
                                | DamageRecipient::Planeswalker(id)
                                | DamageRecipient::Battle(id) => {
                                    if let Some(a) = self.alias_of_object(id) {
                                        labels.push(a.to_ascii_lowercase());
                                    }
                                    if let Some(cid) = self
                                        .game
                                        .execution()
                                        .window()
                                        .cards()
                                        .get(id)
                                        .and_then(GameObject::card_id)
                                        && let Some(cn) = self.card_names.get(&cid)
                                    {
                                        labels.push(cn.to_ascii_lowercase());
                                    }
                                }
                                DamageRecipient::Player(s) => {
                                    if let Some(n) = self.seat_names.get(&s) {
                                        labels.push(format!("player {}", n.to_ascii_lowercase()));
                                    }
                                }
                            }
                            let mut found_amt = None;
                            for lbl in labels {
                                if let Some(pos) = desc_low.find(&lbl) {
                                    let before = &desc_low[..pos];
                                    let words: Vec<&str> = before.split_whitespace().collect();
                                    if words.last().is_some_and(|w| *w == "to" || *w == "onto") {
                                        for w in words.iter().rev().skip(1).take(8) {
                                            if *w == "and" || w.ends_with(',') || w.ends_with(';') {
                                                break;
                                            }
                                            let trimmed =
                                                w.trim_matches(|c: char| !c.is_ascii_digit());
                                            if let Ok(n) = trimmed.parse::<i64>() {
                                                found_amt = Some(n);
                                                break;
                                            }
                                        }
                                    }
                                }
                                if found_amt.is_some() {
                                    break;
                                }
                            }
                            if let Some(n) = found_amt {
                                explicit_allocs.push((rec, n));
                            }
                        }
                    }
                    let explicit_sum: i64 = explicit_allocs.iter().map(|(_, n)| *n).sum();
                    if !explicit_allocs.is_empty() && explicit_sum == power {
                        for (rec, amt) in explicit_allocs {
                            if amt > 0 {
                                all_assignments.push(CombatDamageAssignment {
                                    source: domain.source(),
                                    target: rec,
                                    amount: RulesInteger::from(amt),
                                });
                            }
                        }
                        continue;
                    }
                    let mut remaining = power;
                    let blockers: Vec<DamageRecipient> = domain
                        .recipients()
                        .iter()
                        .copied()
                        .filter(|r| matches!(r, DamageRecipient::Creature(_)))
                        .collect();
                    let non_blockers: Vec<DamageRecipient> = domain
                        .recipients()
                        .iter()
                        .copied()
                        .filter(|r| !matches!(r, DamageRecipient::Creature(_)))
                        .collect();
                    for (i, &rec) in blockers.iter().enumerate() {
                        let is_last = i + 1 == blockers.len();
                        let need = if is_last && non_blockers.is_empty() {
                            remaining
                        } else if let DamageRecipient::Creature(bid) = rec {
                            if let Some(lethal) = domain.trample_lethal().get(&bid) {
                                ri_i64(lethal).min(remaining)
                            } else {
                                remaining
                            }
                        } else {
                            remaining
                        };
                        if need > 0 {
                            all_assignments.push(CombatDamageAssignment {
                                source: domain.source(),
                                target: rec,
                                amount: RulesInteger::from(need),
                            });
                            remaining -= need;
                        }
                    }
                    if remaining > 0
                        && let Some(&rec) = non_blockers.first()
                    {
                        all_assignments.push(CombatDamageAssignment {
                            source: domain.source(),
                            target: rec,
                            amount: RulesInteger::from(remaining),
                        });
                    }
                }
                DecisionReply::AssignCombatDamage(all_assignments)
            }
            RuleFrame::DamageSourceChoice(frame) => {
                let obj_ids: Vec<ObjectId> = frame
                    .sources()
                    .iter()
                    .filter_map(|s| match *s {
                        spellwake_engine::damage::DamageSourceId::Object(id) => Some(id),
                        _ => None,
                    })
                    .collect();
                let chosen = if let Some(alias) = self
                    .structured_choice(hint, "damage_source")
                    .and_then(|v| v.as_str().map(str::to_owned))
                {
                    self.mark_choice_consumed("damage_source");
                    let obj = self.object_of(&alias)?;
                    if !obj_ids.contains(&obj.id()) {
                        return Err(format!(
                            "structured damage_source '{alias}' not in DamageSourceChoice domain"
                        ));
                    }
                    spellwake_engine::damage::DamageSourceId::Object(obj.id())
                } else {
                    self.pick_object_from_hint(&obj_ids, hint)
                        .map(spellwake_engine::damage::DamageSourceId::Object)
                        .or_else(|| frame.sources().first().copied())
                        .ok_or_else(|| "empty DamageSourceChoice".to_owned())?
                };
                self.last_choice_accepted = Some(chooser);
                DecisionReply::ChooseDamageSource(chosen)
            }
            other => {
                return Err(format!("unhandled pending decision: {other:?}"));
            }
        };
        let fallback_attack_reply: Option<DecisionReply> =
            if let RuleFrame::Combat(CombatDecision::Attackers(att_frame)) = pending.frame() {
                if matches!(&choice, DecisionReply::DeclareAttackers(decls) if decls.is_empty())
                    && !att_frame.eligible_attackers().is_empty()
                    && let Some(&defender) = self.players.values().find(|&&s| s != chooser)
                {
                    Some(DecisionReply::DeclareAttackers(vec![AttackDeclaration {
                        attacker: att_frame.eligible_attackers()[0],
                        defender,
                        defending_planeswalker: None,
                    }]))
                } else {
                    None
                }
            } else {
                None
            };
        let res = self.try_advance(
            chooser,
            GameCommand::Reply {
                decision: dec_id,
                choice,
            },
        );
        if let Err(err) = res {
            if err.contains("IllegalAttacker")
                && let Some(fb) = fallback_attack_reply
            {
                self.try_advance(
                    chooser,
                    GameCommand::Reply {
                        decision: dec_id,
                        choice: fb,
                    },
                )?;
            } else if matches!(pending.frame(), RuleFrame::CopyTargets(_))
                && !self.current_step_expects_rejection
            {
                self.try_advance(
                    chooser,
                    GameCommand::Reply {
                        decision: dec_id,
                        choice: DecisionReply::CopyTargets(CopyTargetChoice::Retain),
                    },
                )?;
            } else if self.current_step_expects_rejection
                && matches!(
                    pending.frame(),
                    RuleFrame::Combat(CombatDecision::DamageAssignments(_))
                )
            {
                self.last_action_rejected = Some(err);
                return Ok(false);
            } else {
                return Err(err);
            }
        }
        Ok(true)
    }

    pub(super) fn resolve_stack(
        &mut self,
        only_top: bool,
        hint: Option<&StepHint>,
    ) -> Result<(), String> {
        let mut initial_drained = false;
        for _ in 0..64 {
            if !(self.game.pending_decision().is_some()
                && self.game.execution().window().entries().is_empty())
            {
                initial_drained = true;
                break;
            }
            if self.preserve_library_search_pending && self.is_pending_library_search() {
                return Ok(());
            }
            if !self.handle_pending_decision(hint)? {
                return Ok(());
            }
        }
        if !initial_drained {
            return Err(
                "resolve_stack exhausted 64 initial pending-decision iterations".to_owned(),
            );
        }
        let top_entry_id = self
            .game
            .execution()
            .window()
            .entries()
            .last()
            .map(|e| e.id());
        if top_entry_id.is_none() {
            return Ok(());
        }
        let mut completed = false;
        for _ in 0..128 {
            if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty() {
                completed = true;
                break;
            }
            if self.game.pending_decision().is_some() {
                if self.preserve_library_search_pending && self.is_pending_library_search() {
                    completed = true;
                    break;
                }
                if self.next_step_casts_from_exile
                    && let Some(RuleFrame::OptionalEffect(f)) =
                        self.game.pending_decision().map(|d| d.frame())
                    && let Some(offer) = f.exile_cast()
                {
                    let matches_next =
                        self.next_step_exile_cast_source
                            .as_deref()
                            .is_none_or(|next_src| {
                                self.object_of(next_src)
                                    .is_ok_and(|o| o.id() == offer.spell)
                                    || self
                                        .alias_of_object(offer.spell)
                                        .is_some_and(|a| a.eq_ignore_ascii_case(next_src))
                            });
                    if matches_next {
                        completed = true;
                        break;
                    }
                }
                if !self.handle_pending_decision(hint)? {
                    completed = true;
                    break;
                }
                continue;
            }
            let entries = self.game.execution().window().entries();
            if only_top {
                // Stop once the originally-top entry has left the stack and all resulting
                // trigger-stacking decisions have been resolved.
                if !entries.iter().any(|e| Some(e.id()) == top_entry_id) {
                    completed = true;
                    break;
                }
            } else if entries.is_empty() {
                completed = true;
                break;
            }
            self.pass_priority()?;
        }
        if !completed {
            return Err(format!(
                "resolve_stack exhausted 128 iterations (only_top={only_top}) with {} stack entries and pending_decision={}",
                self.game.execution().window().entries().len(),
                self.game.pending_decision().is_some()
            ));
        }
        Ok(())
    }

    pub(super) fn target_matches_body_target(
        &self,
        actor: SeatId,
        tr: TargetRef,
        bt: &BodyTarget,
    ) -> bool {
        let cards = self.game.execution().window().cards();
        match bt {
            BodyTarget::None => false,
            BodyTarget::Player { .. } => matches!(tr, TargetRef::Player(_)),
            BodyTarget::Spell {
                include_abilities, ..
            } => match tr {
                TargetRef::Stack(sid) => {
                    if *include_abilities {
                        true
                    } else {
                        self.game
                            .execution()
                            .window()
                            .entries()
                            .iter()
                            .find(|e| e.id() == sid)
                            .is_some_and(|e| matches!(e.kind(), StackKind::CardSpell(_)))
                    }
                }
                _ => false,
            },
            BodyTarget::StackEntry(_) => matches!(tr, TargetRef::Stack(_)),
            BodyTarget::SpellOrPermanent { .. } => {
                matches!(tr, TargetRef::Stack(_) | TargetRef::Object(_))
            }
            BodyTarget::AnyTarget(_) => match tr {
                TargetRef::Player(_) => true,
                TargetRef::Object(oid) => cards
                    .get(oid)
                    .is_some_and(|o| o.zone() == ObjectZone::Battlefield),
                TargetRef::Stack(_) => false,
            },
            BodyTarget::Object { zone, filter } => match tr {
                TargetRef::Object(oid) => {
                    let zone_ok = cards.get(oid).is_some_and(|o| match zone {
                        TargetZone::Battlefield => o.zone() == ObjectZone::Battlefield,
                        TargetZone::OwnGraveyard | TargetZone::AnyGraveyard { .. } => {
                            matches!(o.zone(), ObjectZone::Graveyard(_))
                        }
                        TargetZone::BattlefieldOrAnyGraveyard => {
                            o.zone() == ObjectZone::Battlefield
                                || matches!(o.zone(), ObjectZone::Graveyard(_))
                        }
                        TargetZone::Exile { .. } => o.zone() == ObjectZone::Exile,
                        TargetZone::OwnGraveyardOrExile => {
                            o.zone() == ObjectZone::Graveyard(actor)
                                || o.zone() == ObjectZone::Exile
                        }
                        TargetZone::Stack => o.zone() == ObjectZone::Stack,
                        TargetZone::Hand { .. } => matches!(o.zone(), ObjectZone::Hand(_)),
                        TargetZone::Ante => o.zone() == ObjectZone::Ante,
                        TargetZone::RecentlyDiscardedOrFromLibrary => true,
                    });
                    zone_ok
                        && self
                            .game
                            .execution()
                            .object_matches_filter_preview(*filter, oid, actor, None)
                }
                TargetRef::Stack(_) => matches!(zone, TargetZone::Stack),
                TargetRef::Player(_) => false,
            },
            BodyTarget::MultiTarget(_) => true,
        }
    }

    pub(super) fn mode_body_matches_hint(body: &ExecutableBody, hint_low: &str) -> bool {
        if hint_low.is_empty() {
            return false;
        }
        let has_draw = body
            .instructions
            .iter()
            .any(|i| matches!(i, Instruction::DrawCards(_)));
        let has_tokens = body
            .instructions
            .iter()
            .any(|i| matches!(i, Instruction::CreateTokens { .. }));
        let has_damage = body
            .instructions
            .iter()
            .any(|i| matches!(i, Instruction::DealDamage(_)));
        let has_life = body
            .instructions
            .iter()
            .any(|i| matches!(i, Instruction::AdjustLife(_)));
        let dbg_low = format!("{:?}", body.instructions).to_ascii_lowercase();
        (hint_low.contains("draw") && has_draw)
            || ((hint_low.contains("treasure") || hint_low.contains("token")) && has_tokens)
            || (hint_low.contains("damage") && has_damage)
            || (hint_low.contains("life") && has_life)
            || (hint_low.contains("copy") && (dbg_low.contains("copy") || has_tokens))
            || ((hint_low.contains("redirect") || hint_low.contains("new target"))
                && (dbg_low.contains("retarget") || dbg_low.contains("newtarget")))
            || (hint_low.contains("counter") && dbg_low.contains("counter"))
            || (hint_low.contains("destroy") && dbg_low.contains("destroy"))
            || (hint_low.contains("exile") && dbg_low.contains("exile"))
            || ((hint_low.contains("+3/+3")
                || hint_low.contains("plus-3-3")
                || hint_low.contains("+2/+2")
                || hint_low.contains("get +")
                || hint_low.contains("gets +"))
                && (dbg_low.contains("modifypt") || dbg_low.contains("power_toughness")))
    }
}
