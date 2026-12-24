use super::*;

impl BenchmarkSession {
    fn selected_additional_cast_costs(
        prog: &Program,
        action: &Value,
        desc_low: &str,
        strict_mode: bool,
    ) -> BTreeMap<usize, RulesInteger> {
        let mut selected = BTreeMap::new();
        let ab_hint = action
            .get("ability")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let desc_eff = if strict_mode { "" } else { desc_low };
        if !desc_eff.contains("unkicked")
            && (ab_hint.contains("kicker")
                || ab_hint.contains("offspring")
                || ab_hint.contains("squad")
                || desc_eff.contains("kicked")
                || desc_eff.contains("kicker"))
            && !prog.additional_cast_costs.is_empty()
        {
            selected.insert(0, 1.into());
        }
        if (ab_hint.contains("entwine") || desc_eff.contains("entwine"))
            && let Some(idx) = prog.additional_cast_costs.iter().position(|c| {
                matches!(
                    c,
                    AdditionalCastCost::Entwine(_) | AdditionalCastCost::EntwineExtra { .. }
                )
            })
        {
            selected.insert(idx, 1.into());
        }
        if let Some(rep_times) = action.get("replicate").and_then(Value::as_i64)
            && rep_times > 0
            && let Some(idx) = prog.additional_cast_costs.iter().position(|c| {
                matches!(
                    c,
                    AdditionalCastCost::Replicate(_) | AdditionalCastCost::ReplicateExtra { .. }
                )
            })
        {
            selected.insert(idx, RulesInteger::from(rep_times));
        }
        if (ab_hint.contains("buyback") || desc_eff.contains("buyback"))
            && let Some(idx) = prog.additional_cast_costs.iter().position(|c| {
                matches!(
                    c,
                    AdditionalCastCost::Buyback(_) | AdditionalCastCost::BuybackExtra { .. }
                )
            })
        {
            selected.insert(idx, 1.into());
        }
        selected
    }

    fn add_scaled_mana_cost(cost: &mut ManaCost, price: &ManaCost, times: &RulesInteger) {
        if !times.is_positive() {
            return;
        }
        cost.generic = cost.generic.plus(&price.generic.times(times));
        for (&mt, amt) in &price.required {
            let entry = cost.required.entry(mt).or_insert_with(|| 0.into());
            *entry = entry.plus(&amt.times(times));
        }
    }

    fn add_structured_additional_cast_costs(
        prog: &Program,
        action: &Value,
        desc_low: &str,
        strict_mode: bool,
        cost: &mut ManaCost,
    ) {
        let selected = Self::selected_additional_cast_costs(prog, action, desc_low, strict_mode);
        for (idx, times) in selected {
            if let Some(ac) = prog.additional_cast_costs.get(idx) {
                Self::add_scaled_mana_cost(cost, additional_cost_mana(ac), &times);
            }
        }
        if let ProgramKind::Spell(s) = &prog.kind
            && let Some(modes) = &s.modes
            && let Some(mode_arr) = action.get("modes").and_then(Value::as_array)
        {
            for mv in mode_arr {
                if let Some(m_idx) = mv.as_u64()
                    && let Some(mc) = modes.mode_costs.get(m_idx as usize)
                {
                    *cost = add_mana_costs(cost, mc);
                }
            }
            if let Some(esc) = &modes.escalate_mana
                && mode_arr.len() > 1
            {
                let extra_modes = RulesInteger::from_usize(mode_arr.len() - 1);
                Self::add_scaled_mana_cost(cost, esc, &extra_modes);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn build_cast_command(
        &mut self,
        actor: SeatId,
        prog: &Program,
        spell_obj: ObjectId,
        targets: &[TargetRef],
        chosen_x: Option<i64>,
        payment_opt: Option<ManaPayment>,
        hybrid_choices: Vec<HybridSide>,
        action: &Value,
        variant: Option<&CastVariantOverride>,
    ) -> GameCommand {
        let desc_low = if self.strict_mode {
            String::new()
        } else {
            action
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase()
        };
        let ab_hint = action
            .get("ability")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let combined_hint = format!("{ab_hint} {desc_low}");

        let mut cp = CastingPayment {
            chosen_x: chosen_x.map(RulesInteger::from),
            mana: payment_opt.clone(),
            hybrid_choices,
            ..Default::default()
        };
        if let Some(ch_obj) = action.get("choices").and_then(Value::as_object) {
            if ch_obj.get("alt_cost").and_then(Value::as_bool) == Some(true) {
                cp.use_alternative = true;
                self.mark_choice_consumed("alt_cost");
            }
            if let Some(ex_alias) = ch_obj.get("exile").and_then(Value::as_str) {
                let is_exile_hand_alt = matches!(
                    &prog.conditional_cost,
                    Some(ConditionalCastCost::ExileHandCards { .. })
                );
                let has_cast_exile = is_exile_hand_alt
                    || matches!(
                        &prog.conditional_cost,
                        Some(ConditionalCastCost::Alternative { .. })
                    )
                    || !prog.extra_cast_costs.is_empty();
                if has_cast_exile && let Ok(obj) = self.object_of(ex_alias) {
                    if is_exile_hand_alt {
                        cp.objects
                            .push(CastResource::ExileHandForAlternative(obj.id()));
                    } else {
                        cp.objects.push(CastResource::ExtraCost(obj.id()));
                    }
                    self.mark_choice_consumed("exile");
                }
            }
        }

        if (desc_low.contains("pay 2 life") || desc_low.contains("defiler"))
            && let Ok(eval) = self.game.execution().evaluated_characteristics()
        {
            for perm in eval.objects.values() {
                if perm.zone == ObjectZone::Battlefield
                    && perm.controller == Some(actor)
                    && perm
                        .printed_text
                        .continuous
                        .as_deref()
                        .into_iter()
                        .chain(&perm.printed_text.additional_battlefield_abilities)
                        .any(|ab| {
                            (perm.abilities.continuous == Some(ab.id())
                                || perm
                                    .abilities
                                    .additional_battlefield_abilities
                                    .contains(&ab.id()))
                                && matches!(
                                    ab,
                                    spellwake_engine::characteristics::StaticContinuousAbility::CostModifier {
                                        modifier: spellwake_engine::characteristics::SpellCostModifier::OptionalPayLifeColorDiscount { .. },
                                        ..
                                    }
                                )
                        })
                {
                    cp.static_optional_life.insert(perm.object);
                }
            }
        }
        let alt_cost_face_down = action
            .get("alternative_cost")
            .and_then(Value::as_str)
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let wants_face_down_cast = !prog.face_up_abilities.is_empty()
            && (alt_cost_face_down == "morph"
                || alt_cost_face_down == "disguise"
                || ab_hint.contains("morph")
                || ab_hint.contains("disguise")
                || ab_hint.contains("face-down")
                || desc_low.contains("face down")
                || desc_low.contains("face-down"));
        if wants_face_down_cast {
            let kind = if alt_cost_face_down == "disguise"
                || ab_hint.contains("disguise")
                || desc_low.contains("disguise")
            {
                FaceDownKind::Disguise
            } else {
                FaceDownKind::Morph
            };
            return GameCommand::CastFaceDown {
                restricted_mana: Vec::new(),
                spell: spell_obj,
                kind,
                payment: payment_opt,
            };
        }

        let has_adventure_half_name = prog.adventure.as_deref().is_some_and(|adv| {
            adv.names.iter().any(|n| {
                let nl = n.as_str().to_ascii_lowercase();
                !nl.is_empty() && (desc_low.contains(&nl) || ab_hint.contains(&nl))
            })
        });
        if prog.adventure.is_some()
            && (ab_hint.contains("adventure")
                || desc_low.contains("adventure")
                || ab_hint.contains("omen")
                || desc_low.contains("omen")
                || (has_adventure_half_name && !desc_low.contains("creature half")))
        {
            cp.adventure = true;
        }
        if ab_hint.contains("fuse") || desc_low.contains("fused") {
            cp.fused = true;
        }
        if ab_hint.contains("disturb") || desc_low.contains("disturb") {
            cp.disturb = true;
        }
        if prog.prototype.is_some()
            && (ab_hint.contains("prototype") || desc_low.contains("prototype"))
        {
            cp.prototype = true;
        }
        if prog.prepare_spell.is_some()
            && (ab_hint.contains("prepare") || desc_low.contains("prepared"))
        {
            cp.prepare = true;
        }
        cp.additional =
            Self::selected_additional_cast_costs(prog, action, &desc_low, self.strict_mode);
        if ab_hint.contains("right") || desc_low.contains("right half") {
            cp.split_half = Some(SplitHalf::Right);
        } else if ab_hint.contains("left") || desc_low.contains("left half") {
            cp.split_half = Some(SplitHalf::Left);
        } else if let Some(split) = prog.split.as_deref()
            && !cp.fused
        {
            let matches_left = split.left.names.iter().any(|n| {
                let nl = n.as_str().to_ascii_lowercase();
                !nl.is_empty() && (ab_hint.contains(&nl) || desc_low.contains(&nl))
            });
            let matches_right = split.right.names.iter().any(|n| {
                let nl = n.as_str().to_ascii_lowercase();
                !nl.is_empty() && (ab_hint.contains(&nl) || desc_low.contains(&nl))
            });
            if matches_right && !matches_left {
                cp.split_half = Some(SplitHalf::Right);
            } else if matches_left && !matches_right {
                cp.split_half = Some(SplitHalf::Left);
            }
        }
        if let Some(back) = prog.modal_back.as_deref() {
            let matches_back = back.names.iter().any(|n| {
                let nl = n.as_str().to_ascii_lowercase();
                !nl.is_empty() && (ab_hint.contains(&nl) || desc_low.contains(&nl))
            }) || desc_low.contains("back face");
            let matches_front = prog.names.iter().any(|n| {
                let nl = n.as_str().to_ascii_lowercase();
                !nl.is_empty() && (ab_hint.contains(&nl) || desc_low.contains(&nl))
            });
            if matches_back && (!matches_front || desc_low.contains("back face")) {
                cp.modal_back = true;
            }
        }

        // Printed conditional alternative costs (mutate, overload, impending, evoke, escape, etc.).
        let cc_matches_hint = match &prog.conditional_cost {
            Some(ConditionalCastCost::Mutate(_) | ConditionalCastCost::MutateHybrid(_)) => {
                combined_hint.contains("mutate")
            }
            Some(ConditionalCastCost::Overload { .. }) => combined_hint.contains("overload"),
            Some(ConditionalCastCost::Impending { .. }) => combined_hint.contains("impending"),
            Some(ConditionalCastCost::Evoke(_) | ConditionalCastCost::EvokeExtra { .. }) => {
                combined_hint.contains("evoke")
            }
            Some(ConditionalCastCost::Bestow { .. }) => combined_hint.contains("bestow"),
            Some(ConditionalCastCost::Cleave { .. } | ConditionalCastCost::CleaveHybrid { .. }) => {
                combined_hint.contains("cleave")
            }
            Some(
                ConditionalCastCost::EndStep { .. } | ConditionalCastCost::EndStepExtra { .. },
            ) => {
                combined_hint.contains("dash")
                    || combined_hint.contains("blitz")
                    || combined_hint.contains("warp")
            }
            Some(ConditionalCastCost::Emerge { .. }) => combined_hint.contains("emerge"),
            Some(ConditionalCastCost::Escape { .. }) => combined_hint.contains("escape"),
            Some(ConditionalCastCost::Mayhem(_) | ConditionalCastCost::MayhemHybrid(_)) => {
                combined_hint.contains("mayhem")
            }
            Some(ConditionalCastCost::Awaken { .. }) => combined_hint.contains("awaken"),
            Some(ConditionalCastCost::Harmonize(_)) => {
                combined_hint.contains("harmonize") || action.get("harmonize_tap").is_some()
            }
            Some(ConditionalCastCost::WebSlinging(_)) => {
                combined_hint.contains("web-slinging")
                    || combined_hint.contains("web slinging")
                    || action.get("web_slinging_return").is_some()
            }
            Some(ConditionalCastCost::Sneak { .. }) => {
                combined_hint.contains("sneak") || action.get("sneak_return").is_some()
            }
            Some(ConditionalCastCost::ControlsCommander(_)) => {
                combined_hint.contains("commander")
                    || combined_hint.contains("free")
                    || combined_hint.contains("{0}")
            }
            Some(ConditionalCastCost::ExileHandCards { .. }) => {
                combined_hint.contains("exil") || combined_hint.contains("alternative")
            }
            Some(_) => ab_hint.contains("alternative") || desc_low.contains("alternative cost"),
            None => false,
        };
        let spell_in_gy_for_alt = self
            .game
            .execution()
            .window()
            .cards()
            .get(spell_obj)
            .is_some_and(|o| matches!(o.zone(), ObjectZone::Graveyard(_)));
        let spell_in_exile_for_alt = self
            .game
            .execution()
            .window()
            .cards()
            .get(spell_obj)
            .is_some_and(|o| o.zone() == ObjectZone::Exile);
        let alt_cost_field = action
            .get("alternative_cost")
            .and_then(Value::as_str)
            .map(str::to_ascii_lowercase)
            .unwrap_or_default();
        let is_external_or_zone_alt = matches!(
            alt_cost_field.as_str(),
            "airbend"
                | "beam-me-up"
                | "flashback"
                | "freecast"
                | "omniscience"
                | "fist-of-suns"
                | "waterbend"
        );
        let has_escape_alt = matches!(
            prog.conditional_cost,
            Some(ConditionalCastCost::Escape { .. })
        ) || self
            .game
            .execution()
            .evaluated_characteristics()
            .ok()
            .and_then(|ev| ev.get(spell_obj).cloned())
            .is_some_and(|v| {
                v.keywords
                    .iter()
                    .any(|kw| matches!(kw, KeywordAbility::EscapeEqualToManaCost { .. }))
            });
        let mentions_evoke = combined_hint.contains(" evoke")
            || combined_hint.starts_with("evoke")
            || ab_hint.contains("evoke");
        if alt_cost_field == "waterbend" {
            cp.use_alternative = true;
            if let Ok(eval_wb) = self.game.execution().evaluated_characteristics() {
                let spell_mv = ri_i64(&prog.mana_value()).max(0) as usize;
                let avail_mana: usize = self
                    .mana_pool_snapshot(actor)
                    .values()
                    .map(|&n| n.max(0) as usize)
                    .sum();
                let need_helpers = spell_mv.saturating_sub(avail_mana);
                if need_helpers > 0 {
                    let mut picked = 0usize;
                    for obj in self.game.execution().window().cards().iter() {
                        if picked >= need_helpers {
                            break;
                        }
                        if obj.zone() == ObjectZone::Battlefield
                            && obj.controller() == Some(actor)
                            && obj.tapped() == Some(false)
                            && eval_wb.get(obj.id()).is_some_and(|v| {
                                !v.cant_become_tapped_except_attacking
                                    && (v.has_type(CardType::Artifact) || v.is_creature())
                            })
                        {
                            cp.objects.push(CastResource::ExtraCost(obj.id()));
                            picked += 1;
                        }
                    }
                }
            }
        }
        if !is_external_or_zone_alt
            && (cc_matches_hint
                || (!alt_cost_field.is_empty() && prog.conditional_cost.is_some())
                || (ab_hint.contains("alternative") && prog.conditional_cost.is_some())
                || (desc_low.contains("alternative cost")
                    && !(spell_in_exile_for_alt && prog.conditional_cost.is_none()))
                || (spell_in_gy_for_alt
                    && has_escape_alt
                    && (alt_cost_field == "escape" || desc_low.contains("escape")))
                || (spell_in_gy_for_alt && combined_hint.contains("mayhem"))
                || mentions_evoke)
        {
            cp.use_alternative = true;
        }
        if prog.gift.is_some()
            && (ab_hint.contains("gift")
                || desc_low.contains("promising ")
                || desc_low.contains("gift"))
        {
            let gift_opp = self
                .players
                .iter()
                .find(|(name, seat)| {
                    **seat != actor
                        && (desc_low.contains(&format!("player {}", name.to_ascii_lowercase()))
                            || desc_low.contains(&format!("to {}", name.to_ascii_lowercase())))
                })
                .map(|(_, &seat)| seat)
                .or_else(|| self.players.values().copied().find(|&s| s != actor));
            cp.gift_recipient = gift_opp;
        }

        // Check battlefield alternative_cost_source (e.g. granted Evoke, Omniscience, Rooftop Storm)
        // when the card itself does not own a matching printed conditional alternative cost.
        if let Some(alt_src_alias) = action
            .get("alternative_cost_source")
            .and_then(Value::as_str)
            && let Ok(obj) = self.object_of(alt_src_alias)
        {
            cp.alternative_cost_source = Some(obj.id());
            cp.use_alternative = false;
        } else if !cc_matches_hint
            && !desc_low.contains("escape")
            && (desc_low.contains("alternative cost")
                || desc_low.contains("granted evoke")
                || desc_low.contains("without paying its mana cost")
                || desc_low.contains("via "))
        {
            let cards = self.game.execution().window().cards();
            let mut found_alt_src = None;
            for o in cards.iter() {
                if o.zone() == ObjectZone::Battlefield
                    && o.controller() == Some(actor)
                    && self.object_matches_hint(o.id(), &desc_low)
                    && let Some(cid) = o.card_id()
                    && let Some(p) = self.programs.get(&cid)
                    && p.continuous
                        .as_deref()
                        .into_iter()
                        .chain(&p.additional_battlefield_abilities)
                        .any(|s| {
                            matches!(
                                s,
                                StaticContinuousAbility::CostModifier { modifier, .. }
                                    if !matches!(
                                        modifier,
                                        spellwake_engine::characteristics::SpellCostModifier::Discount { .. }
                                            | spellwake_engine::characteristics::SpellCostModifier::Increase { .. }
                                            | spellwake_engine::characteristics::SpellCostModifier::IncreaseExceptType { .. }
                                            | spellwake_engine::characteristics::SpellCostModifier::MinimumSpellCost(_)
                                    )
                            )
                        })
                {
                    found_alt_src = Some(o.id());
                    break;
                }
            }
            if let Some(src_oid) = found_alt_src {
                cp.alternative_cost_source = Some(src_oid);
                cp.use_alternative = false;
            }
        }

        // Apply variant probe overrides when present.
        if let Some(ov) = variant {
            if let Some(sh) = ov.split_half {
                cp.split_half = Some(sh);
            }
            if ov.prototype {
                cp.prototype = true;
                cp.use_alternative = false;
                cp.alternative_cost_source = None;
            }
            if ov.adventure {
                cp.adventure = true;
            }
            if ov.use_alternative {
                cp.use_alternative = true;
                cp.alternative_cost_source = None;
            }
            if ov.use_granted_flashback {
                cp.use_granted_flashback = true;
                cp.use_alternative = false;
                cp.alternative_cost_source = None;
            }
            if let Some(alt_src) = ov.alternative_cost_source {
                cp.alternative_cost_source = Some(alt_src);
                cp.use_alternative = false;
            }
        }

        // Resolve the effective program face for target/mode/cost-resource inspection.
        let eff_prog: &Program = if cp.modal_back
            && let Some(back) = prog.modal_back.as_deref()
        {
            back
        } else if let Some(sh) = cp.split_half
            && let Some(split) = prog.split.as_deref()
            && let Some(half_p) = split.try_half(sh)
        {
            half_p
        } else if cp.adventure
            && let Some(adv) = prog.adventure.as_deref()
        {
            adv
        } else if cp.prototype
            && let Some(proto) = prog.prototype.as_deref()
        {
            proto
        } else {
            prog
        };

        if let Some(sac_v) = action
            .get("sacrifice")
            .or_else(|| action.get("bargain_sacrifice"))
        {
            let mut sac_aliases = Vec::new();
            if let Some(s) = sac_v.as_str() {
                sac_aliases.push(s);
            } else if let Some(arr) = sac_v.as_array() {
                for v in arr {
                    if let Some(s) = v.as_str() {
                        sac_aliases.push(s);
                    }
                }
            }
            let has_casualty = combined_hint.contains("casualty") || eff_prog.casualty.is_some();
            let has_bargain = combined_hint.contains("bargain")
                || eff_prog.printed_keywords.contains(&KeywordAbility::Bargain);
            let is_emerge = combined_hint.contains("emerge")
                || matches!(
                    eff_prog.conditional_cost,
                    Some(ConditionalCastCost::Emerge { .. })
                );
            let has_extra_sac = !eff_prog.extra_cast_costs.is_empty()
                || (spell_in_gy_for_alt && !eff_prog.flashback_extra_costs.is_empty())
                || (cp.use_alternative
                    && matches!(
                        &eff_prog.conditional_cost,
                        Some(ConditionalCastCost::Alternative { extra, .. }) if !extra.is_empty()
                    ))
                || eff_prog.additional_cast_costs.iter().any(|ac| {
                    matches!(
                        ac,
                        AdditionalCastCost::KickerExtra { .. }
                            | AdditionalCastCost::MultikickerExtra { .. }
                            | AdditionalCastCost::BuybackExtra { .. }
                            | AdditionalCastCost::EntwineExtra { .. }
                    )
                });
            for s in sac_aliases {
                if let Ok(obj) = self.object_of(s) {
                    let res = if spell_in_gy_for_alt && eff_prog.flashback_sacrifice_creatures > 0 {
                        CastResource::FlashbackSacrifice(obj.id())
                    } else if eff_prog.sacrifice_creature_cast_cost {
                        CastResource::SacrificeForSpell(obj.id())
                    } else if has_casualty {
                        CastResource::Casualty(obj.id())
                    } else if has_bargain {
                        CastResource::Bargain(obj.id())
                    } else if is_emerge {
                        CastResource::Emerge(obj.id())
                    } else if has_extra_sac {
                        CastResource::ExtraCost(obj.id())
                    } else {
                        CastResource::SacrificeForSpell(obj.id())
                    };
                    cp.objects.push(res);
                }
            }
        }

        if let Some(ws_alias) = action.get("web_slinging_return").and_then(Value::as_str)
            && let Ok(obj) = self.object_of(ws_alias)
        {
            cp.use_alternative = true;
            cp.objects.push(CastResource::WebSlinging(obj.id()));
        }
        if let Some(sn_alias) = action.get("sneak_return").and_then(Value::as_str)
            && let Ok(obj) = self.object_of(sn_alias)
        {
            cp.use_alternative = true;
            cp.objects.push(CastResource::Sneak(obj.id()));
        }
        if let Some(harm_alias) = action.get("harmonize_tap").and_then(Value::as_str)
            && let Ok(obj) = self.object_of(harm_alias)
        {
            cp.use_alternative = true;
            cp.objects.push(CastResource::TapCreatureForSpell(obj.id()));
        }
        if let Some(tw_v) = action.get("teamwork_tap") {
            if let Some(s) = tw_v.as_str()
                && let Ok(obj) = self.object_of(s)
            {
                cp.objects.push(CastResource::TapCreatureForSpell(obj.id()));
            } else if let Some(arr) = tw_v.as_array() {
                for v in arr {
                    if let Some(s) = v.as_str()
                        && let Ok(obj) = self.object_of(s)
                    {
                        cp.objects.push(CastResource::TapCreatureForSpell(obj.id()));
                    }
                }
            }
        }
        if let Some(beh_alias) = action.get("behold_object").and_then(Value::as_str)
            && let Ok(obj) = self.object_of(beh_alias)
        {
            cp.objects.push(CastResource::ExtraCost(obj.id()));
        }
        if let Some(bounce_alias) = action.get("bounce").and_then(Value::as_str)
            && let Ok(obj) = self.object_of(bounce_alias)
        {
            cp.objects.push(CastResource::ExtraCost(obj.id()));
        }

        // Improvise artifact tapping resources (CR 702.126a).
        if let Some(arr) = action.get("improvise").and_then(Value::as_array) {
            for al in arr.iter().filter_map(Value::as_str) {
                if let Ok(obj) = self.object_of(al) {
                    cp.objects.push(CastResource::Improvise(obj.id()));
                }
            }
        }

        // Delve graveyard exile resources (CR 702.66a).
        if eff_prog.printed_keywords.contains(&KeywordAbility::Delve)
            && !cp.use_alternative
            && cp.alternative_cost_source.is_none()
        {
            let explicit_delve: Vec<ObjectId> = action
                .get("delve")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .filter_map(|al| self.object_of(al).ok().map(GameObject::id))
                        .collect()
                })
                .unwrap_or_default();
            if !explicit_delve.is_empty() {
                for oid in explicit_delve {
                    cp.objects.push(CastResource::Delve(oid));
                }
            } else if desc_low.contains("delv") {
                let generic_max = match &eff_prog.kind {
                    ProgramKind::Spell(s) => s.cost.generic.to_usize().unwrap_or(0),
                    _ => 0,
                };
                if generic_max > 0 {
                    let mut gy_cards: Vec<ObjectId> = self
                        .game
                        .execution()
                        .window()
                        .cards()
                        .iter()
                        .filter(|o| o.zone() == ObjectZone::Graveyard(actor) && o.id() != spell_obj)
                        .map(GameObject::id)
                        .collect();
                    gy_cards.sort();
                    for oid in gy_cards.into_iter().take(generic_max) {
                        cp.objects.push(CastResource::Delve(oid));
                    }
                }
            }
        }

        // ExileGraveyardCardForSpell / Flashback extra exile-X costs.
        let spell_in_gy_now = self
            .game
            .execution()
            .window()
            .cards()
            .get(spell_obj)
            .is_some_and(|o| matches!(o.zone(), ObjectZone::Graveyard(_)));
        if spell_in_gy_now
            && !eff_prog.flashback_extra_costs.is_empty()
            && let Some(x) = chosen_x
            && x > 0
        {
            let need = x as usize;
            let eval = self.game.execution().evaluated_characteristics().ok();
            let mut gy_cands: Vec<ObjectId> = self
                .game
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|o| o.zone() == ObjectZone::Graveyard(actor) && o.id() != spell_obj)
                .filter(|o| {
                    eff_prog.flashback_extra_costs.iter().any(|ec| match ec {
                        ExtraActivationCost::ExileObjects { filter, .. } => self
                            .game
                            .execution()
                            .object_matches_filter_preview(*filter, o.id(), actor, Some(spell_obj)),
                        _ => eval.as_ref().is_some(),
                    })
                })
                .map(GameObject::id)
                .collect();
            gy_cands.sort_by_key(|&id| !self.object_matches_hint(id, &desc_low));
            for oid in gy_cands.into_iter().take(need) {
                cp.objects.push(CastResource::ExtraCost(oid));
            }
        }

        // Retrace / Jump-start discard resource when casting from graveyard.
        if spell_in_gy_now
            && (action.get("discard").is_some()
                || combined_hint.contains("jump-start")
                || combined_hint.contains("jump start")
                || combined_hint.contains("retrace"))
        {
            let picked = if let Some(d_alias) = action.get("discard").and_then(Value::as_str)
                && let Ok(o) = self.object_of(d_alias)
            {
                Some(o.id())
            } else {
                let mut hand_cands: Vec<ObjectId> = self
                    .game
                    .execution()
                    .window()
                    .cards()
                    .iter()
                    .filter(|o| o.zone() == ObjectZone::Hand(actor) && o.id() != spell_obj)
                    .map(GameObject::id)
                    .collect();
                hand_cands.sort_by_key(|&id| !self.object_matches_hint(id, &desc_low));
                hand_cands.into_iter().next()
            };
            if let Some(oid) = picked {
                if eff_prog.printed_keywords.contains(&KeywordAbility::Retrace) {
                    cp.objects.push(CastResource::Retrace(oid));
                } else {
                    cp.objects.push(CastResource::JumpStart(oid));
                }
            }
        }

        // ExileHandForAlternative / ConditionalCastCost::Alternative ExileObjects (e.g. Force of Will).
        let already_supplied_exile = cp.objects.iter().any(|r| {
            matches!(
                r,
                CastResource::ExileHandForAlternative(_) | CastResource::ExtraCost(_)
            )
        });
        if cp.use_alternative && !already_supplied_exile {
            if let Some(ConditionalCastCost::ExileHandCards { count, color, .. }) =
                &eff_prog.conditional_cost
            {
                let need = usize::from(*count);
                let eval = self.game.execution().evaluated_characteristics().ok();
                let mut hand_cands: Vec<ObjectId> = self
                    .game
                    .execution()
                    .window()
                    .cards()
                    .iter()
                    .filter(|o| {
                        o.zone() == ObjectZone::Hand(actor)
                            && o.id() != spell_obj
                            && eval
                                .as_ref()
                                .and_then(|ev| ev.get(o.id()))
                                .is_none_or(|v| v.current_colors.contains(color))
                    })
                    .map(GameObject::id)
                    .collect();
                hand_cands.sort_by_key(|&id| !self.object_matches_hint(id, &desc_low));
                for oid in hand_cands.into_iter().take(need) {
                    cp.objects.push(CastResource::ExileHandForAlternative(oid));
                }
            } else if let Some(ConditionalCastCost::Alternative { extra, .. }) =
                &eff_prog.conditional_cost
            {
                for ec in extra {
                    if let ExtraActivationCost::ExileObjects {
                        zone: spellwake_engine::activated::CostExileZone::Hand,
                        count,
                        ..
                    } = ec
                    {
                        let need = count.map_or(1usize, |n| usize::from(n.get()));
                        let mut chosen_pitch: Vec<ObjectId> = Vec::new();
                        if let Some(ch) = action.get("choice").and_then(Value::as_str)
                            && let Ok(o) = self.object_of(ch)
                            && o.zone() == ObjectZone::Hand(actor)
                            && o.id() != spell_obj
                        {
                            chosen_pitch.push(o.id());
                        }
                        let mut hand_cands: Vec<ObjectId> = self
                            .game
                            .execution()
                            .window()
                            .cards()
                            .iter()
                            .filter(|o| o.zone() == ObjectZone::Hand(actor) && o.id() != spell_obj)
                            .map(GameObject::id)
                            .collect();
                        hand_cands.sort_by_key(|&id| !self.object_matches_hint(id, &desc_low));
                        for oid in hand_cands {
                            if chosen_pitch.len() >= need {
                                break;
                            }
                            if !chosen_pitch.contains(&oid) {
                                chosen_pitch.push(oid);
                            }
                        }
                        for oid in chosen_pitch.into_iter().take(need) {
                            cp.objects.push(CastResource::ExtraCost(oid));
                        }
                    }
                }
            }
        }

        // ExileGraveyardCardForSpell (graveyard_exile_x_cost).
        if eff_prog.graveyard_exile_x_cost
            && let Some(x) = chosen_x
            && x > 0
        {
            let need = x as usize;
            let mut gy_cands: Vec<ObjectId> = self
                .game
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|o| o.zone() == ObjectZone::Graveyard(actor) && o.id() != spell_obj)
                .map(GameObject::id)
                .collect();
            gy_cands.sort_by_key(|&id| !self.object_matches_hint(id, &desc_low));
            for oid in gy_cands.into_iter().take(need) {
                cp.objects
                    .push(CastResource::ExileGraveyardCardForSpell(oid));
            }
        }

        // Escape cost objects (printed ConditionalCastCost::Escape or granted EscapeEqualToManaCost).
        let spell_in_gy = self
            .game
            .execution()
            .window()
            .cards()
            .get(spell_obj)
            .is_some_and(|o| matches!(o.zone(), ObjectZone::Graveyard(_)));
        if spell_in_gy && cp.use_alternative {
            let printed_escape_need = match &eff_prog.conditional_cost {
                Some(ConditionalCastCost::Escape { exile, .. }) => Some(usize::from(*exile)),
                _ => None,
            };
            let wants_printed_non_escape_alt = eff_prog.conditional_cost.is_some()
                && printed_escape_need.is_none()
                && (combined_hint.contains("commander")
                    || combined_hint.contains("without paying")
                    || combined_hint.contains("free alternative"));
            let granted_escape_need = if wants_printed_non_escape_alt {
                None
            } else {
                self.game
                    .execution()
                    .evaluated_characteristics()
                    .ok()
                    .and_then(|ev| ev.get(spell_obj).cloned())
                    .and_then(|v| {
                        v.keywords.iter().find_map(|kw| match kw {
                            KeywordAbility::EscapeEqualToManaCost { exile } => {
                                Some(usize::from(*exile))
                            }
                            _ => None,
                        })
                    })
            };
            if let Some(need) = printed_escape_need.or(granted_escape_need) {
                let mut gy_cands: Vec<ObjectId> = self
                    .game
                    .execution()
                    .window()
                    .cards()
                    .iter()
                    .filter(|o| o.zone() == ObjectZone::Graveyard(actor) && o.id() != spell_obj)
                    .map(GameObject::id)
                    .collect();
                gy_cands.sort_by_key(|&id| !self.object_matches_hint(id, &desc_low));
                for oid in gy_cands.into_iter().take(need) {
                    cp.objects.push(CastResource::Escape(oid));
                }
            }
        }

        // Convoke creatures (when spell has Convoke or battlefield grants Convoke and hint mentions convoke).
        let eval_for_convoke = self.game.execution().evaluated_characteristics().ok();
        let has_granted_convoke = eval_for_convoke.as_ref().is_some_and(|ev| {
            ev.objects.values().any(|o| {
                o.zone == ObjectZone::Battlefield
                    && o.controller == Some(actor)
                    && o.printed_text
                        .continuous
                        .as_deref()
                        .into_iter()
                        .chain(&o.printed_text.additional_battlefield_abilities)
                        .any(|ab| {
                            (o.abilities.continuous == Some(ab.id())
                                || o.abilities
                                    .additional_battlefield_abilities
                                    .contains(&ab.id()))
                                && matches!(
                                    ab,
                                    StaticContinuousAbility::CastPermission {
                                        permission:
                                            spellwake_engine::characteristics::CastPermissionRule::GrantSpellKeyword {
                                                keyword: KeywordAbility::Convoke,
                                                ..
                                            },
                                        ..
                                    }
                                )
                        })
            })
        });
        let has_convoke = eff_prog.printed_keywords.contains(&KeywordAbility::Convoke)
            || has_granted_convoke
            || eval_for_convoke
                .as_ref()
                .and_then(|ev| ev.get(spell_obj))
                .is_some_and(|v| v.has_keyword(KeywordAbility::Convoke));
        if has_convoke && combined_hint.contains("convoke") {
            let eval = eval_for_convoke.as_ref();
            let convoke_cands: Vec<ObjectId> = self
                .game
                .execution()
                .window()
                .cards()
                .iter()
                .filter(|o| {
                    o.zone() == ObjectZone::Battlefield
                        && o.controller() == Some(actor)
                        && o.tapped() != Some(true)
                        && eval
                            .and_then(|ev| ev.get(o.id()))
                            .is_some_and(|v| v.has_type(CardType::Creature))
                })
                .map(GameObject::id)
                .collect();
            let spell_is_untargeted = match &eff_prog.kind {
                ProgramKind::Permanent(_) => true,
                ProgramKind::Spell(s) => *s.body.target == BodyTarget::None,
            };
            let explicit_target_creatures: Vec<ObjectId> = if spell_is_untargeted {
                action
                    .get("targets")
                    .and_then(Value::as_array)
                    .map(|arr| {
                        arr.iter()
                            .filter_map(Value::as_str)
                            .filter_map(|al| self.object_of(al).ok().map(GameObject::id))
                            .filter(|id| convoke_cands.contains(id))
                            .collect()
                    })
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let explicitly_named: Vec<ObjectId> = convoke_cands
                .iter()
                .copied()
                .filter(|&id| self.object_matches_hint(id, &desc_low))
                .collect();
            let chosen_convoke = if !explicit_target_creatures.is_empty() {
                explicit_target_creatures
            } else if !explicitly_named.is_empty() {
                explicitly_named
            } else {
                convoke_cands
            };
            let base_mc = eff_prog
                .printed_mana_cost()
                .cloned()
                .unwrap_or_else(ManaCost::free);
            let mut rem_req: BTreeMap<Color, i64> = BTreeMap::new();
            for (&mt, amt) in &base_mc.required {
                if let Some(c) = match mt {
                    ManaType::White => Some(Color::White),
                    ManaType::Blue => Some(Color::Blue),
                    ManaType::Black => Some(Color::Black),
                    ManaType::Red => Some(Color::Red),
                    ManaType::Green => Some(Color::Green),
                    ManaType::Colourless => None,
                } {
                    rem_req.insert(c, ri_i64(amt));
                }
            }
            let mut rem_generic = ri_i64(&base_mc.generic) + chosen_x.unwrap_or(0);
            for creature in chosen_convoke {
                let matched_color = eval.and_then(|ev| ev.get(creature)).and_then(|v| {
                    v.current_colors
                        .iter()
                        .copied()
                        .find(|c| rem_req.get(c).copied().unwrap_or(0) > 0)
                });
                if let Some(c) = matched_color {
                    *rem_req.entry(c).or_insert(0) -= 1;
                    cp.objects.push(CastResource::Convoke {
                        creature,
                        color: Some(c),
                    });
                } else if rem_generic > 0 {
                    rem_generic -= 1;
                    cp.objects.push(CastResource::Convoke {
                        creature,
                        color: None,
                    });
                }
            }
        }

        // Splice choices from hand when description/ability/field indicates splicing.
        if combined_hint.contains("splice")
            || combined_hint.contains("splicing")
            || action.get("splice").is_some()
        {
            let cards = self.game.execution().window().cards();
            let mut splice_ids = Vec::new();
            if let Some(sp_v) = action.get("splice") {
                if let Some(s) = sp_v.as_str()
                    && let Ok(o) = self.object_of(s)
                {
                    splice_ids.push(o.id());
                } else if let Some(arr) = sp_v.as_array() {
                    for v in arr {
                        if let Some(s) = v.as_str()
                            && let Ok(o) = self.object_of(s)
                        {
                            splice_ids.push(o.id());
                        }
                    }
                }
            } else {
                for o in cards.iter() {
                    if o.zone() == ObjectZone::Hand(actor)
                        && o.id() != spell_obj
                        && let Some(cid) = o.card_id()
                        && self.programs.get(&cid).is_some_and(|p| p.splice.is_some())
                        && self.object_matches_hint(o.id(), &desc_low)
                    {
                        splice_ids.push(o.id());
                    }
                }
            }
            let mut splice_consumed_tail = 0usize;
            for scard in splice_ids {
                let splice_needs_target = cards
                    .get(scard)
                    .and_then(GameObject::card_id)
                    .and_then(|cid| self.programs.get(&cid))
                    .is_some_and(|p| {
                        matches!(&p.kind, ProgramKind::Spell(s) if *s.body.target != BodyTarget::None)
                    });
                let splice_target = if splice_needs_target {
                    let target_idx = 1 + splice_consumed_tail;
                    if let Some(&t) = targets.get(target_idx) {
                        splice_consumed_tail += 1;
                        Some(t)
                    } else {
                        targets.first().copied()
                    }
                } else {
                    None
                };
                cp.splice.push(SpliceChoice {
                    card: scard,
                    target: splice_target,
                    extra_targets: Vec::new(),
                });
            }
        }

        let splice_target_count = cp.splice.iter().filter(|s| s.target.is_some()).count();
        let base_targets: &[TargetRef] =
            if splice_target_count > 0 && targets.len() > splice_target_count {
                &targets[..targets.len() - splice_target_count]
            } else {
                targets
            };

        let spell_bt = match &eff_prog.kind {
            ProgramKind::Spell(s) => Some(s.body.target.as_ref()),
            ProgramKind::Permanent(_) => None,
        };
        let has_perm_bounds = matches!(
            &eff_prog.kind,
            ProgramKind::Spell(s) if s.body.permanent_target_bounds().is_some()
        );
        // Divided-damage / divided-counters target_division support.
        if let ProgramKind::Spell(s) = &eff_prog.kind
            && !targets.is_empty()
        {
            let div_total = s.body.target_division_total().or_else(|| {
                let expr = s.body.target_division_expr()?;
                if expr.is_chosen_x() {
                    chosen_x.map(|x| RulesInteger::from(x.max(0)))
                } else if let spellwake_engine::program::ValueExpr::Literal(n) = expr {
                    Some(n.clone())
                } else {
                    None
                }
            });
            if let Some(total) = div_total
                && total.is_positive()
            {
                let n = targets.len();
                if let Some(arr) = action.get("target_division").and_then(Value::as_array) {
                    cp.target_division = arr
                        .iter()
                        .filter_map(|value| {
                            RulesInteger::try_from(
                                value
                                    .as_str()
                                    .map(str::to_owned)
                                    .unwrap_or_else(|| value.to_string()),
                            )
                            .ok()
                        })
                        .collect();
                } else if total >= RulesInteger::from_usize(n) {
                    // Parse explicit per-target shares from description (e.g. "1 +1/+1 counter onto
                    // Storm Crow 1 and 3 +1/+1 counters onto Storm Crow 2") before even division.
                    let mut parsed_shares = Vec::new();
                    for (ti, &tr) in targets.iter().enumerate() {
                        let mut labels: Vec<String> = Vec::new();
                        if let TargetRef::Object(oid) = tr {
                            if let Some(a) = self.alias_of_object(oid) {
                                labels.push(a.to_ascii_lowercase());
                            }
                            if let Some(cid) = self
                                .game
                                .execution()
                                .window()
                                .cards()
                                .get(oid)
                                .and_then(GameObject::card_id)
                                && let Some(cn) = self.card_names.get(&cid)
                            {
                                let cnl = cn.to_ascii_lowercase();
                                labels.push(format!("{cnl} {}", ti + 1));
                                labels.push(cnl);
                            }
                        } else if let TargetRef::Player(s) = tr
                            && let Some(n) = self.seat_names.get(&s)
                        {
                            labels.push(format!("player {}", n.to_ascii_lowercase()));
                        }
                        let mut found = None;
                        for lbl in labels {
                            if let Some(pos) = desc_low.find(&lbl) {
                                let before = &desc_low[..pos];
                                let words: Vec<&str> = before.split_whitespace().collect();
                                if words.last().is_some_and(|w| *w == "to" || *w == "onto") {
                                    for w in words.iter().rev().skip(1).take(5) {
                                        if let Ok(v) = RulesInteger::try_from((*w).to_owned()) {
                                            found = Some(v);
                                            break;
                                        }
                                    }
                                }
                            }
                            if found.is_some() {
                                break;
                            }
                        }
                        if let Some(v) = found {
                            parsed_shares.push(v);
                        } else {
                            break;
                        }
                    }
                    if total.is_divided_between(n, &parsed_shares) {
                        cp.target_division = parsed_shares;
                    } else {
                        cp.target_division = total.even_shares(n);
                    }
                }
            }
        }

        let is_modal = matches!(
            &eff_prog.kind,
            ProgramKind::Spell(s) if s.modes.is_some()
        );
        if let ProgramKind::Spell(s) = &eff_prog.kind
            && let Some(modes) = &s.modes
        {
            let total_modes = 1 + modes.additional.len();
            let mut explicit_modes: Vec<usize> = Vec::new();
            if let Some(arr) = action.get("modes").and_then(Value::as_array) {
                for v in arr {
                    if let Some(u) = v.as_u64().and_then(|n| usize::try_from(n).ok())
                        && u < total_modes
                    {
                        explicit_modes.push(u);
                    }
                }
            } else if let Some(u) = action
                .get("mode")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                && u < total_modes
            {
                explicit_modes.push(u);
            }
            if explicit_modes.is_empty() {
                explicit_modes = parse_mode_indices_from_text(&combined_hint, total_modes);
            }
            let cond_max = modes.conditional_maximum.as_ref().map_or(0, |(_, m)| *m);
            let max_modes =
                usize::from(modes.maximum.max(modes.minimum).max(cond_max).max(1)).min(total_modes);
            let mut desired_count = usize::from(modes.minimum.max(1));
            if (combined_hint.contains("both") && combined_hint.contains("modes"))
                || combined_hint.contains("choose both")
                || (targets.len() >= 2 && max_modes >= 2)
            {
                desired_count = 2.min(max_modes);
            } else if combined_hint.contains("all modes") || combined_hint.contains("entwine") {
                desired_count = total_modes;
            }
            if explicit_modes.len() > desired_count {
                desired_count = explicit_modes.len().min(max_modes);
            }
            desired_count = desired_count.min(total_modes);

            let mode_body = |idx: usize| -> &ExecutableBody {
                if idx == 0 {
                    &s.body
                } else {
                    &modes.additional[idx - 1]
                }
            };

            let mut selected_indices: Vec<usize> = Vec::new();
            for idx in explicit_modes {
                if selected_indices.len() >= desired_count {
                    break;
                }
                if modes.allow_repeat || !selected_indices.contains(&idx) {
                    selected_indices.push(idx);
                }
            }

            // Fill remaining modes by preferring modes whose target domain matches provided
            // targets and whose effect matches hint keywords.
            if selected_indices.len() < desired_count {
                let mut scored: Vec<(i32, usize)> = (0..total_modes)
                    .filter(|idx| modes.allow_repeat || !selected_indices.contains(idx))
                    .map(|idx| {
                        let body = mode_body(idx);
                        let mut score = 0i32;
                        if Self::mode_body_matches_hint(body, &combined_hint) {
                            score += 4;
                        }
                        if *body.target != BodyTarget::None && !base_targets.is_empty() {
                            if base_targets
                                .iter()
                                .any(|&tr| self.target_matches_body_target(actor, tr, &body.target))
                            {
                                score += 3;
                            } else {
                                score += 1;
                            }
                        } else if *body.target != BodyTarget::None && base_targets.is_empty() {
                            let has_legal_bf = self
                                .game
                                .execution()
                                .window()
                                .cards()
                                .iter()
                                .filter(|o| o.zone() == ObjectZone::Battlefield)
                                .any(|o| {
                                    self.target_matches_body_target(
                                        actor,
                                        TargetRef::Object(o.id()),
                                        &body.target,
                                    )
                                });
                            if has_legal_bf {
                                score += 3;
                            } else {
                                score -= 2;
                            }
                        } else if *body.target == BodyTarget::None && base_targets.is_empty() {
                            score += 2;
                        }
                        (score, idx)
                    })
                    .collect();
                scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                for (_, idx) in scored {
                    if selected_indices.len() >= desired_count {
                        break;
                    }
                    selected_indices.push(idx);
                }
            }

            if !modes.allow_repeat {
                selected_indices.sort_unstable();
            }

            let mut used_targets = vec![false; base_targets.len()];
            let mut chosen_modes: Vec<CastMode> = Vec::new();
            for idx in selected_indices {
                let body = mode_body(idx);
                let multi_max: Option<usize> = body
                    .permanent_target_bounds()
                    .map(|(_, max_t)| max_t)
                    .or_else(|| {
                        if let BodyTarget::MultiTarget(_) = &*body.target {
                            Some(base_targets.len().max(1))
                        } else if body.target_division_total().is_some()
                            || body.target_division_expr().is_some()
                        {
                            Some(base_targets.len().max(1))
                        } else {
                            None
                        }
                    });
                if let Some(max_t) = multi_max {
                    let mut mode_targets = Vec::new();
                    for (ti, &tr) in base_targets.iter().enumerate() {
                        if mode_targets.len() >= max_t {
                            break;
                        }
                        if !used_targets[ti]
                            && self.target_matches_body_target(actor, tr, &body.target)
                        {
                            used_targets[ti] = true;
                            mode_targets.push(tr);
                        }
                    }
                    if mode_targets.is_empty() {
                        for (ti, &tr) in base_targets.iter().enumerate() {
                            if mode_targets.len() >= max_t {
                                break;
                            }
                            if !used_targets[ti] {
                                used_targets[ti] = true;
                                mode_targets.push(tr);
                            }
                        }
                    }
                    chosen_modes.push(CastMode {
                        mode: idx as u8,
                        target: None,
                        targets: mode_targets,
                    });
                } else {
                    let t = if *body.target != BodyTarget::None {
                        // First try to pick an unused target matching this mode's target domain.
                        let domain_pos = base_targets.iter().enumerate().position(|(ti, &tr)| {
                            !used_targets[ti]
                                && self.target_matches_body_target(actor, tr, &body.target)
                        });
                        let chosen_pos =
                            domain_pos.or_else(|| used_targets.iter().position(|&used| !used));
                        if let Some(pos) = chosen_pos {
                            used_targets[pos] = true;
                            Some(base_targets[pos])
                        } else if base_targets.is_empty() {
                            // Auto-pick a legal battlefield target matching the step description
                            // (e.g. "targeting one of the nonlegendary Prismari tokens").
                            let eval_opt = self.game.execution().evaluated_characteristics().ok();
                            let wants_token = combined_hint.contains("token");
                            let wants_nonlegendary = combined_hint.contains("nonlegendary");
                            let mut legal_objs: Vec<(i32, ObjectId)> = self
                                .game
                                .execution()
                                .window()
                                .cards()
                                .iter()
                                .filter(|o| o.zone() == ObjectZone::Battlefield)
                                .filter(|o| {
                                    self.target_matches_body_target(
                                        actor,
                                        TargetRef::Object(o.id()),
                                        &body.target,
                                    )
                                })
                                .map(|o| {
                                    let mut sc = 0i32;
                                    if wants_token && o.is_token() {
                                        sc += 4;
                                    }
                                    if let Some(view) =
                                        eval_opt.as_ref().and_then(|e| e.get(o.id()))
                                    {
                                        if wants_nonlegendary
                                            && !view.current_supertypes.contains(
                                                &spellwake_engine::program::Supertype::Legendary,
                                            )
                                        {
                                            sc += 4;
                                        }
                                        if view.current_names.iter().any(|n| {
                                            let nl = n.as_str().to_ascii_lowercase();
                                            nl.split(|c: char| !c.is_ascii_alphanumeric())
                                                .any(|w| w.len() >= 4 && combined_hint.contains(w))
                                        }) {
                                            sc += 2;
                                        }
                                    }
                                    (sc, o.id())
                                })
                                .collect();
                            legal_objs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                            legal_objs.first().map(|&(_, oid)| TargetRef::Object(oid))
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    chosen_modes.push(CastMode {
                        mode: idx as u8,
                        target: t,
                        targets: Vec::new(),
                    });
                }
            }
            cp.modes = chosen_modes;
            if cp.target_division.is_empty() && !base_targets.is_empty() {
                for cm in &cp.modes {
                    let body = if cm.mode == 0 {
                        &s.body
                    } else if let Some(b) = modes.additional.get(usize::from(cm.mode) - 1) {
                        b
                    } else {
                        continue;
                    };
                    let div_total = body.target_division_total().or_else(|| {
                        let expr = body.target_division_expr()?;
                        if expr.is_chosen_x() {
                            chosen_x.map(|x| RulesInteger::from(x.max(0)))
                        } else {
                            None
                        }
                    });
                    if let Some(total) = div_total
                        && total.is_positive()
                    {
                        let n = base_targets.len();
                        if let Some(arr) = action.get("target_division").and_then(Value::as_array) {
                            cp.target_division = arr
                                .iter()
                                .filter_map(|value| {
                                    RulesInteger::try_from(
                                        value
                                            .as_str()
                                            .map(str::to_owned)
                                            .unwrap_or_else(|| value.to_string()),
                                    )
                                    .ok()
                                })
                                .collect();
                        } else if total >= RulesInteger::from_usize(n) {
                            cp.target_division = total.even_shares(n);
                        }
                        break;
                    }
                }
            }
        }
        let is_aura_perm = matches!(
            &eff_prog.kind,
            ProgramKind::Permanent(p) if matches!(p.attachment, Some(AttachmentKind::Aura(_)))
        );
        let is_mutate_cast = cp.use_alternative
            && matches!(
                eff_prog.conditional_cost,
                Some(ConditionalCastCost::Mutate(_) | ConditionalCastCost::MutateHybrid(_))
            );
        let is_bestow_cast = cp.use_alternative
            && matches!(
                eff_prog.conditional_cost,
                Some(ConditionalCastCost::Bestow { .. })
            );
        let is_overload_cast = cp.use_alternative
            && matches!(
                eff_prog.conditional_cost,
                Some(ConditionalCastCost::Overload { .. })
            );
        let is_awaken_cast = cp.use_alternative
            && matches!(
                eff_prog.conditional_cost,
                Some(ConditionalCastCost::Awaken { .. })
            );
        let is_multi_target = matches!(spell_bt, Some(BodyTarget::MultiTarget(_)));
        let has_fixed_target_clauses = matches!(
            &eff_prog.kind,
            ProgramKind::Spell(s)
                if s.body
                    .instructions
                    .iter()
                    .any(|ins| matches!(ins, Instruction::FixedTargetClause(_)))
        );
        let is_untargeted_prog = is_overload_cast
            || (matches!(spell_bt, Some(BodyTarget::None))
                && !has_fixed_target_clauses
                && !is_awaken_cast)
            || (matches!(&eff_prog.kind, ProgramKind::Permanent(_))
                && !is_aura_perm
                && !is_mutate_cast
                && !is_bestow_cast);

        // Populate `cp.restricted_mana` from eligible restricted mana lots in `actor`'s pool
        // (e.g. Sorcerer Class Level 2 `{R}` restricted to instant/sorcery spells).
        // Note: `cp.mana.spend` in `prepare_restricted_mana_payment` represents TOTAL mana spend
        // (unrestricted + restricted), so we record eligible restricted lots alongside total `cp.mana`.
        if let Some(ref mp) = cp.mana {
            let restricted_entries: Vec<(ManaType, spellwake_engine::mana::ManaRestriction, i64)> =
                self.game
                    .execution()
                    .restricted_mana()
                    .iter()
                    .filter(|((seat, _, _), amt)| *seat == actor && amt.is_positive())
                    .map(|((_, mt, r), amt)| (*mt, r.clone(), ri_i64(amt)))
                    .collect();
            if !restricted_entries.is_empty() {
                let is_inst_or_sorc =
                    eff_prog.has_type(CardType::Instant) || eff_prog.has_type(CardType::Sorcery);
                let is_creature = eff_prog.has_type(CardType::Creature);
                let is_artifact = eff_prog.has_type(CardType::Artifact);
                let is_enchantment = eff_prog.has_type(CardType::Enchantment);
                let is_commander = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .ok()
                    .and_then(|ev| ev.get(spell_obj).and_then(|v| v.commander_owner))
                    == Some(actor);
                let mut rem_restricted = restricted_entries;
                for spend_unit in &mp.spend {
                    let mut rem = ri_i64(&spend_unit.amount);
                    for (mt, r, avail) in &mut rem_restricted {
                        if rem <= 0 || *avail <= 0 || *mt != spend_unit.mana_type {
                            continue;
                        }
                        let eligible = match r {
                            spellwake_engine::mana::ManaRestriction::CommanderSpell => is_commander,
                            spellwake_engine::mana::ManaRestriction::InstantOrSorcerySpell => {
                                is_inst_or_sorc
                            }
                            spellwake_engine::mana::ManaRestriction::CreatureSpell
                            | spellwake_engine::mana::ManaRestriction::CreatureSpellOrAbility => {
                                is_creature
                            }
                            spellwake_engine::mana::ManaRestriction::CreatureSpellOfType(ct)
                            | spellwake_engine::mana::ManaRestriction::CreatureSpellOfTypeUncounterable(
                                ct,
                            )
                            | spellwake_engine::mana::ManaRestriction::CreatureSpellOrAbilityOfType(
                                ct,
                            ) => is_creature && ct.is_none_or(|t| eff_prog.creature_subtypes.contains(&t)),
                            spellwake_engine::mana::ManaRestriction::LegendarySpell => eff_prog
                                .supertypes
                                .contains(&spellwake_engine::program::Supertype::Legendary),
                            spellwake_engine::mana::ManaRestriction::ArtifactSpellOrAnyAbility
                            | spellwake_engine::mana::ManaRestriction::ArtifactSpellOrAbility
                            | spellwake_engine::mana::ManaRestriction::ArtifactSpell
                            | spellwake_engine::mana::ManaRestriction::NotNonartifactSpell => {
                                is_artifact
                            }
                            spellwake_engine::mana::ManaRestriction::EnchantmentSpell => {
                                is_enchantment
                            }
                            spellwake_engine::mana::ManaRestriction::NoncreatureSpell => {
                                !is_creature
                            }
                            spellwake_engine::mana::ManaRestriction::CastSpell => true,
                            spellwake_engine::mana::ManaRestriction::Predicate(pred) => {
                                pred.allow_any_spell
                                    || pred.spell_clauses.iter().any(|c| {
                                        c.card_type.is_none_or(|ct| eff_prog.has_type(ct))
                                            && c.exclude_card_type
                                                .is_none_or(|ct| !eff_prog.has_type(ct))
                                            && c.supertype
                                                .is_none_or(|st| eff_prog.supertypes.contains(&st))
                                            && c.creature_type.is_none_or(|ct| {
                                                eff_prog.creature_subtypes.contains(&ct)
                                            })
                                            && c.spell_subtype.is_none_or(|st| {
                                                eff_prog.spell_subtypes.contains(&st)
                                            })
                                            && c.artifact_subtype.is_none_or(|st| {
                                                eff_prog.artifact_subtypes.contains(&st)
                                            })
                                            && c.enchantment_subtype.is_none_or(|st| {
                                                eff_prog.enchantment_subtypes.contains(&st)
                                            })
                                    })
                            }
                            _ => false,
                        };
                        if eligible {
                            let take = rem.min(*avail);
                            cp.restricted_mana
                                .push(spellwake_engine::mana::RestrictedManaSpend {
                                    mana_type: *mt,
                                    restriction: r.clone(),
                                    amount: RulesInteger::from(take),
                                });
                            *avail -= take;
                            rem -= take;
                        }
                    }
                }
            }
        }
        let needs_resources = chosen_x.is_some()
            || targets.len() > 1
            || is_multi_target
            || has_perm_bounds
            || is_modal
            || !cp.hybrid_choices.is_empty()
            || cp.adventure
            || cp.fused
            || cp.disturb
            || cp.modal_back
            || cp.prototype
            || cp.prepare
            || cp.use_alternative
            || cp.alternative_cost_source.is_some()
            || cp.split_half.is_some()
            || !cp.additional.is_empty()
            || !cp.objects.is_empty()
            || !cp.splice.is_empty()
            || !cp.restricted_mana.is_empty()
            || !cp.target_division.is_empty()
            || cp.graveyard_permission.is_some()
            || cp.use_granted_flashback
            || cp.gift_recipient.is_some();

        if is_modal {
            GameCommand::CastWithResources {
                spell: spell_obj,
                target: None,
                payment: cp,
            }
        } else if is_untargeted_prog {
            if needs_resources {
                GameCommand::CastWithResources {
                    spell: spell_obj,
                    target: None,
                    payment: cp,
                }
            } else {
                GameCommand::CastUntargeted {
                    spell: spell_obj,
                    payment: payment_opt,
                }
            }
        } else if needs_resources {
            let first_target = if cp.fused {
                cp.fixed_targets = base_targets.to_vec();
                None
            } else if has_perm_bounds {
                cp.permanent_targets = base_targets.to_vec();
                None
            } else if is_multi_target {
                if let Some(BodyTarget::MultiTarget(spec)) = spell_bt
                    && spec.slots.len() > base_targets.len()
                {
                    let mut slots_vec: Vec<Vec<TargetRef>> = vec![Vec::new(); spec.slots.len()];
                    let eval_mt = self.game.execution().evaluated_characteristics().ok();
                    for &t in base_targets {
                        let mut placed = false;
                        for (si, slot) in spec.slots.iter().enumerate() {
                            if !slots_vec[si].is_empty() {
                                continue;
                            }
                            let matches_slot = match (&slot.kind, t) {
                                (
                                    spellwake_engine::program::SingleTargetKind::Object {
                                        zone,
                                        filter,
                                    },
                                    TargetRef::Object(oid),
                                ) => {
                                    let zone_ok = self
                                        .game
                                        .execution()
                                        .window()
                                        .cards()
                                        .get(oid)
                                        .is_some_and(|o| match zone {
                                            TargetZone::Battlefield => {
                                                o.zone() == ObjectZone::Battlefield
                                            }
                                            TargetZone::AnyGraveyard { opponents_only, .. } => {
                                                if *opponents_only {
                                                    matches!(
                                                        o.zone(),
                                                        ObjectZone::Graveyard(s) if s != actor
                                                    )
                                                } else {
                                                    matches!(o.zone(), ObjectZone::Graveyard(_))
                                                }
                                            }
                                            TargetZone::OwnGraveyard => {
                                                o.zone() == ObjectZone::Graveyard(actor)
                                            }
                                            TargetZone::Exile { .. } => {
                                                o.zone() == ObjectZone::Exile
                                            }
                                            TargetZone::Stack => o.zone() == ObjectZone::Stack,
                                            _ => true,
                                        });
                                    zone_ok
                                        && eval_mt.as_ref().is_none_or(|_| {
                                            self.game.execution().object_matches_filter_preview(
                                                *filter,
                                                oid,
                                                actor,
                                                Some(spell_obj),
                                            )
                                        })
                                }
                                (
                                    spellwake_engine::program::SingleTargetKind::Player { .. },
                                    TargetRef::Player(_),
                                ) => true,
                                (spellwake_engine::program::SingleTargetKind::AnyTarget(_), _) => {
                                    true
                                }
                                _ => false,
                            };
                            if matches_slot {
                                slots_vec[si].push(t);
                                placed = true;
                                break;
                            }
                        }
                        if !placed
                            && let Some(empty_slot) = slots_vec.iter_mut().find(|v| v.is_empty())
                        {
                            empty_slot.push(t);
                        }
                    }
                    cp.slot_targets = slots_vec;
                } else {
                    cp.slot_targets = base_targets.iter().copied().map(|t| vec![t]).collect();
                }
                None
            } else if has_fixed_target_clauses || is_awaken_cast {
                cp.fixed_targets = base_targets.to_vec();
                None
            } else if base_targets.len() == 1 {
                Some(base_targets[0])
            } else if base_targets.len() > 1 {
                cp.fixed_targets = base_targets.to_vec();
                cp.permanent_targets = base_targets.to_vec();
                cp.slot_targets = base_targets.iter().copied().map(|t| vec![t]).collect();
                None
            } else {
                None
            };
            GameCommand::CastWithResources {
                spell: spell_obj,
                target: first_target,
                payment: cp,
            }
        } else if base_targets.is_empty() {
            GameCommand::CastUntargeted {
                spell: spell_obj,
                payment: payment_opt,
            }
        } else {
            match payment_opt {
                Some(payment) => GameCommand::CastPaid {
                    spell: spell_obj,
                    target: base_targets[0],
                    payment,
                },
                None => GameCommand::Cast {
                    spell: spell_obj,
                    target: base_targets[0],
                },
            }
        }
    }

    pub(super) fn auto_tap_mana_sources_if_needed(&mut self, actor: SeatId, cost: &ManaCost) {
        if self.build_mana_payment(actor, cost).is_ok() {
            return;
        }
        // Tap untapped mana-producing permanents controlled by `actor` (e.g. Plains in Eerie Interlude).
        let mut failed_sources: BTreeSet<ObjectId> = BTreeSet::new();
        for _ in 0..16 {
            if self.build_mana_payment(actor, cost).is_ok() {
                break;
            }
            let Ok(eval) = self.game.execution().evaluated_characteristics() else {
                break;
            };
            let mut candidate: Option<(ObjectId, spellwake_engine::mana::ManaAbilityRef)> = None;
            for obj in self.game.execution().window().cards().iter() {
                if obj.zone() != ObjectZone::Battlefield
                    || obj.controller() != Some(actor)
                    || obj.tapped() == Some(true)
                    || failed_sources.contains(&obj.id())
                {
                    continue;
                }
                if let Some(view) = eval.get(obj.id())
                    && let Some(mref) = view.mana_abilities().into_iter().find(|&mref| {
                        // Never auto-activate DiscardHand mana abilities (e.g. Lion's Eye Diamond)
                        // because discarding hand would discard the spell we are about to cast.
                        view.mana_output(mref).is_none_or(|out| {
                            let mut cur = out.as_ref();
                            while let ManaOutput::Modified { modifier, output } = cur {
                                if matches!(
                                    modifier,
                                    spellwake_engine::mana::ManaOutputModifier::DiscardHand
                                ) {
                                    return false;
                                }
                                cur = output.as_ref();
                            }
                            true
                        })
                    })
                {
                    candidate = Some((obj.id(), mref));
                    break;
                }
            }
            let Some((src_id, mref)) = candidate else {
                break;
            };
            if self
                .try_advance(
                    actor,
                    GameCommand::ActivateMana {
                        source: src_id,
                        ability: mref,
                    },
                )
                .is_err()
            {
                failed_sources.insert(src_id);
                continue;
            }
            while matches!(
                self.game.pending_decision().map(|d| d.frame()),
                Some(RuleFrame::ManaColor(_))
            ) {
                if self.handle_pending_decision(None).is_err() {
                    break;
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn probe_single_cast_cost_set(
        &mut self,
        actor: SeatId,
        prog: &Program,
        spell_obj: ObjectId,
        targets: &[TargetRef],
        chosen_x: Option<i64>,
        base_cost: &ManaCost,
        action: &Value,
        from_graveyard: bool,
        gy_perms: &[Option<ObjectId>],
        variant: Option<&CastVariantOverride>,
    ) -> Result<(), String> {
        let eff_prog: &Program = if let Some(ov) = variant {
            if let Some(sh) = ov.split_half
                && let Some(split) = prog.split.as_deref()
                && let Some(half_p) = split.try_half(sh)
            {
                half_p
            } else if ov.adventure
                && let Some(adv) = prog.adventure.as_deref()
            {
                adv
            } else if ov.prototype
                && let Some(proto) = prog.prototype.as_deref()
            {
                proto
            } else {
                prog
            }
        } else {
            prog
        };
        let mut hybrid_variants: Vec<(ManaCost, Vec<HybridSide>)> =
            vec![(base_cost.clone(), Vec::new())];
        if !eff_prog.hybrid_symbols.is_empty() && eff_prog.hybrid_symbols.len() <= 5 {
            // Generate all combinations of hybrid/Phyrexian side choices (e.g. {W/B}{W/B} -> W+W, W+B, B+W, B+B).
            let mut combos: Vec<(ManaCost, Vec<HybridSide>)> =
                vec![(base_cost.clone(), Vec::new())];
            for sym in &eff_prog.hybrid_symbols {
                let mut next_combos = Vec::new();
                for (cur_cost, cur_sides) in &combos {
                    let mut s1 = cur_sides.clone();
                    s1.push(HybridSide::First);
                    next_combos.push((cur_cost.clone(), s1));
                    let dec_first = |c: &mut ManaCost| {
                        if let Some(amt) = c.required.get_mut(&sym.first) {
                            let cur = ri_i64(amt);
                            if cur <= 1 {
                                c.required.remove(&sym.first);
                            } else {
                                *amt = (cur - 1).into();
                            }
                        }
                    };
                    match sym.alternative {
                        HybridAlternative::TwoLife => {
                            let mut c2 = cur_cost.clone();
                            dec_first(&mut c2);
                            let mut s2 = cur_sides.clone();
                            s2.push(HybridSide::Second);
                            next_combos.push((c2, s2));
                        }
                        HybridAlternative::ManaOrTwoLife(alt_mt) => {
                            let mut c2 = cur_cost.clone();
                            dec_first(&mut c2);
                            let e = c2.required.entry(alt_mt).or_insert_with(|| 0.into());
                            *e = e.plus(&RulesInteger::from(1));
                            let mut s2 = cur_sides.clone();
                            s2.push(HybridSide::Second);
                            next_combos.push((c2, s2));

                            let mut c3 = cur_cost.clone();
                            dec_first(&mut c3);
                            let mut s3 = cur_sides.clone();
                            s3.push(HybridSide::Third);
                            next_combos.push((c3, s3));
                        }
                        HybridAlternative::Mana(alt_mt) => {
                            let mut c2 = cur_cost.clone();
                            dec_first(&mut c2);
                            let e = c2.required.entry(alt_mt).or_insert_with(|| 0.into());
                            *e = e.plus(&RulesInteger::from(1));
                            let mut s2 = cur_sides.clone();
                            s2.push(HybridSide::Second);
                            next_combos.push((c2, s2));
                        }
                        HybridAlternative::TwoGeneric => {
                            let mut c2 = cur_cost.clone();
                            dec_first(&mut c2);
                            c2.generic = c2.generic.plus(&RulesInteger::from(2));
                            let mut s2 = cur_sides.clone();
                            s2.push(HybridSide::Second);
                            next_combos.push((c2, s2));
                        }
                    }
                }
                combos = next_combos;
            }
            for item in combos {
                if !hybrid_variants
                    .iter()
                    .any(|(ec, es)| ec == &item.0 && es == &item.1)
                {
                    hybrid_variants.push(item);
                }
            }
        }

        let mana_seat = self
            .game
            .pending_decision()
            .and_then(|p| match p.frame() {
                RuleFrame::LibraryTop(f) => Some(f.searched_library_owner()),
                _ => None,
            })
            .unwrap_or(actor);
        let pool = self.mana_pool_snapshot(mana_seat);
        let pool_total: i64 = pool.values().sum();
        let mut candidates: Vec<(ManaCost, Vec<HybridSide>)> = Vec::new();
        for (vc, sides) in hybrid_variants {
            candidates.push((vc.clone(), sides.clone()));
            let req_sum: i64 = vc.required.values().map(ri_i64).sum();
            let max_generic = (pool_total - req_sum).max(0);
            for g in 0..=max_generic {
                let c = ManaCost {
                    generic: g.into(),
                    required: vc.required.clone(),
                };
                if !candidates.iter().any(|(ec, es)| ec == &c && es == &sides) {
                    candidates.push((c, sides.clone()));
                }
            }
            // When exile-cast permission allows spending mana as though it were mana of any type
            // or sets an exile alternative cost (e.g. Airbend {2}, Black Cat, Thief of Sanity),
            // also probe pure-generic costs up to pool_total.
            let total_mv = ri_i64(&vc.generic) + req_sum;
            for g in [total_mv, 2, 1, 3, 4, 5, 6, 7, 8, 9, 10] {
                if g > 0 && g <= pool_total {
                    let flex_cost = ManaCost {
                        generic: g.into(),
                        required: BTreeMap::new(),
                    };
                    if !candidates
                        .iter()
                        .any(|(ec, es)| ec == &flex_cost && es == &sides)
                    {
                        candidates.push((flex_cost, sides.clone()));
                    }
                }
            }
        }
        let zero = ManaCost {
            generic: 0.into(),
            required: BTreeMap::new(),
        };
        if !candidates
            .iter()
            .any(|(ec, es)| ec == &zero && es.is_empty())
        {
            candidates.push((zero, Vec::new()));
        }

        let mut last_err = String::new();
        for &gy_perm in gy_perms {
            for (cost, sides) in &candidates {
                let Ok(pay) = self.build_mana_payment(mana_seat, cost) else {
                    continue;
                };
                let pay_opt = if pay.spend.is_empty() {
                    None
                } else {
                    Some(pay)
                };
                let mut cmd = self.build_cast_command(
                    actor,
                    prog,
                    spell_obj,
                    targets,
                    chosen_x,
                    pay_opt.clone(),
                    sides.clone(),
                    action,
                    variant,
                );
                if let Some(perm_id) = gy_perm {
                    let mut cp = match cmd {
                        GameCommand::CastWithResources { payment, .. } => payment,
                        _ => CastingPayment {
                            mana: pay_opt.clone(),
                            chosen_x: chosen_x.map(RulesInteger::from),
                            hybrid_choices: sides.clone(),
                            ..Default::default()
                        },
                    };
                    cp.graveyard_permission = Some(perm_id);
                    cmd = GameCommand::CastWithResources {
                        spell: spell_obj,
                        target: targets
                            .first()
                            .copied()
                            .filter(|_| !matches!(&eff_prog.kind, ProgramKind::Permanent(_))),
                        payment: cp,
                    };
                }
                match self.try_advance(actor, cmd) {
                    Ok(()) => {
                        if chosen_x.is_some()
                            || matches!(&eff_prog.kind, ProgramKind::Spell(s) if s.modes.is_some())
                        {
                            self.last_choice_accepted = Some(actor);
                        }
                        return Ok(());
                    }
                    Err(e) => {
                        if e.contains("UnexpectedTarget") && !targets.is_empty() {
                            let retry_cmd = self.build_cast_command(
                                actor,
                                prog,
                                spell_obj,
                                &[],
                                chosen_x,
                                pay_opt,
                                sides.clone(),
                                action,
                                variant,
                            );
                            if self.try_advance(actor, retry_cmd).is_ok() {
                                if chosen_x.is_some()
                                    || matches!(&eff_prog.kind, ProgramKind::Spell(s) if s.modes.is_some())
                                {
                                    self.last_choice_accepted = Some(actor);
                                }
                                return Ok(());
                            }
                        }
                        let is_retryable = e.contains("InvalidManaPayment")
                            || e.contains("InsufficientMana")
                            || e.contains("ManaPaymentRequired")
                            || (from_graveyard && e.contains("NotOwnHand"));
                        last_err = e;
                        if !is_retryable {
                            return Err(last_err);
                        }
                    }
                }
            }
        }
        if last_err.is_empty() {
            let cmd = self.build_cast_command(
                actor,
                prog,
                spell_obj,
                targets,
                chosen_x,
                None,
                Vec::new(),
                action,
                variant,
            );
            self.try_advance(actor, cmd)
        } else {
            Err(last_err)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn try_cast_with_mana_probe(
        &mut self,
        actor: SeatId,
        prog: &Program,
        spell_obj: ObjectId,
        targets: &[TargetRef],
        chosen_x: Option<i64>,
        base_cost: &ManaCost,
        action: &Value,
    ) -> Result<(), String> {
        // Derive the best initial cost taking explicit hint flags (adventure/omen, split/room,
        // prototype, alternative, flashback, modes, additional, splice) into account.
        let preview_cmd = self.build_cast_command(
            actor,
            prog,
            spell_obj,
            targets,
            chosen_x,
            None,
            Vec::new(),
            action,
            None,
        );
        let from_graveyard = self
            .game
            .execution()
            .window()
            .cards()
            .get(spell_obj)
            .is_some_and(|o| matches!(o.zone(), ObjectZone::Graveyard(_)));

        let mut primary_cost = if matches!(preview_cmd, GameCommand::CastFaceDown { .. }) {
            ManaCost {
                generic: 3.into(),
                required: BTreeMap::new(),
            }
        } else if from_graveyard && let Some(fb) = &prog.flashback {
            fb.clone()
        } else {
            base_cost.clone()
        };
        if let GameCommand::CastWithResources { payment: cp, .. } = &preview_cmd {
            let mut is_flashback_extra_x = false;
            if cp.modal_back
                && let Some(back) = prog.modal_back.as_deref()
            {
                primary_cost = program_casting_cost(back);
            } else if cp.fused
                && let Some(split) = prog.split.as_deref()
            {
                primary_cost = add_mana_costs(
                    &program_casting_cost(&split.left),
                    &program_casting_cost(&split.right),
                );
            } else if let Some(sh) = cp.split_half
                && let Some(split) = prog.split.as_deref()
                && let Some(half_p) = split.try_half(sh)
            {
                primary_cost = program_casting_cost(half_p);
            } else if cp.adventure
                && let Some(adv) = prog.adventure.as_deref()
            {
                primary_cost = program_casting_cost(adv);
            } else if cp.prototype
                && let Some(proto) = prog.prototype.as_deref()
            {
                primary_cost = program_casting_cost(proto);
            } else if cp.use_alternative
                && let Some(cc) = &prog.conditional_cost
                && let Some(alt_mana) = conditional_cost_mana(cc)
            {
                primary_cost = alt_mana.clone();
            } else if from_graveyard
                && !cp.use_alternative
                && let Some(fb) = &prog.flashback
            {
                primary_cost = fb.clone();
                if prog
                    .flashback_extra_costs
                    .iter()
                    .any(ExtraActivationCost::uses_chosen_x)
                {
                    is_flashback_extra_x = true;
                }
            } else if from_graveyard
                && !cp.use_alternative
                && let Some(
                    spellwake_engine::program::GraveyardSelfCast::WithAlternativeCost {
                        mana, ..
                    }
                    | spellwake_engine::program::GraveyardSelfCast::ConditionalAlternative {
                        mana,
                        ..
                    },
                ) = &prog.graveyard_self_cast
            {
                primary_cost = mana.clone();
            }
            if let Some(x) = chosen_x
                && primary_cost != *base_cost
                && !is_flashback_extra_x
                && prog.x_mana_symbols > 0
            {
                let x_syms = i64::from(prog.x_mana_symbols);
                primary_cost.generic = primary_cost.generic.plus(&RulesInteger::from(x * x_syms));
            }
            if let ProgramKind::Spell(s) = &prog.kind
                && let Some(modes) = &s.modes
            {
                for cm in &cp.modes {
                    if let Some(mc) = modes.mode_costs.get(usize::from(cm.mode)) {
                        primary_cost = add_mana_costs(&primary_cost, mc);
                    }
                }
                if let Some(esc) = &modes.escalate_mana
                    && cp.modes.len() > 1
                {
                    for _ in 1..cp.modes.len() {
                        primary_cost = add_mana_costs(&primary_cost, esc);
                    }
                }
            }
            for (&idx, count) in &cp.additional {
                if let Some(ac) = prog.additional_cast_costs.get(idx) {
                    Self::add_scaled_mana_cost(&mut primary_cost, additional_cost_mana(ac), count);
                }
            }
            for sc in &cp.splice {
                if let Some(cid) = self
                    .game
                    .execution()
                    .window()
                    .cards()
                    .get(sc.card)
                    .and_then(GameObject::card_id)
                    && let Some(sp_prog) = self.programs.get(&cid)
                    && let Some(sp_ab) = &sp_prog.splice
                {
                    primary_cost = add_mana_costs(&primary_cost, &sp_ab.cost);
                }
            }
        }

        let mana_seat = self
            .game
            .pending_decision()
            .and_then(|p| match p.frame() {
                RuleFrame::LibraryTop(f) => Some(f.searched_library_owner()),
                _ => None,
            })
            .unwrap_or(actor);
        let gy_perms: Vec<Option<ObjectId>> = if from_graveyard {
            let mut list = vec![None];
            for o in self.game.execution().window().cards().iter() {
                if o.zone() == ObjectZone::Battlefield && o.controller() == Some(actor) {
                    list.push(Some(o.id()));
                }
            }
            list
        } else {
            vec![None]
        };

        // First try casting with whatever mana is already floating in `mana_seat`'s pool so
        // spells whose cost was reduced below `primary_cost` (e.g. Urianger Play Arcanum {2}
        // reduction on Muldrotha) do not spuriously auto-tap extra lands.
        self.last_cast_pool_before = Some(self.mana_pool_snapshot(mana_seat));
        if self
            .probe_single_cast_cost_set(
                actor,
                prog,
                spell_obj,
                targets,
                chosen_x,
                &primary_cost,
                action,
                from_graveyard,
                &gy_perms,
                None,
            )
            .is_ok()
        {
            return Ok(());
        }

        let skip_auto_tap = self.current_step_expects_rejection && {
            let dl = action
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            dl.contains("reduction")
                || dl.contains("stacking")
                || dl.contains("cost")
                || dl.contains("mana")
                || dl.contains("insufficient")
        };
        if !skip_auto_tap {
            self.auto_tap_mana_sources_if_needed(mana_seat, &primary_cost);
        }
        self.last_cast_pool_before = Some(self.mana_pool_snapshot(mana_seat));

        let first_err = match self.probe_single_cast_cost_set(
            actor,
            prog,
            spell_obj,
            targets,
            chosen_x,
            &primary_cost,
            action,
            from_graveyard,
            &gy_perms,
            None,
        ) {
            Ok(()) => return Ok(()),
            Err(e) => e,
        };

        // Primary probe failed: probe alternative/face/mode costs from `Program`
        // (split-half, room-half, prototype, impending/conditional, adventure/omen, flashback,
        // battlefield alternative_cost_source).
        let mut fallback_variants: Vec<CastVariantOverride> = Vec::new();
        if let Some(split) = prog.split.as_deref() {
            fallback_variants.push(CastVariantOverride {
                split_half: Some(SplitHalf::Left),
                cost: Some(program_casting_cost(&split.left)),
                ..Default::default()
            });
            fallback_variants.push(CastVariantOverride {
                split_half: Some(SplitHalf::Right),
                cost: Some(program_casting_cost(&split.right)),
                ..Default::default()
            });
        }
        if let Some(proto) = prog.prototype.as_deref() {
            fallback_variants.push(CastVariantOverride {
                prototype: true,
                cost: Some(program_casting_cost(proto)),
                ..Default::default()
            });
        }
        if let Some(adv) = prog.adventure.as_deref() {
            fallback_variants.push(CastVariantOverride {
                adventure: true,
                cost: Some(program_casting_cost(adv)),
                ..Default::default()
            });
        }
        if let Ok(eval) = self.game.execution().evaluated_characteristics() {
            for perm in eval.objects.values() {
                if perm.zone != ObjectZone::Battlefield {
                    continue;
                }
                for ab in perm
                    .printed_text
                    .continuous
                    .as_deref()
                    .into_iter()
                    .chain(&perm.printed_text.additional_battlefield_abilities)
                {
                    if let spellwake_engine::characteristics::StaticContinuousAbility::CastPermission {
                        permission:
                            spellwake_engine::characteristics::CastPermissionRule::GrantSpellAbility {
                                grant,
                                ..
                            },
                        ..
                    } = ab
                        && let spellwake_engine::characteristics::GrantedSpellKeyword::Evoke(
                            evoke_cost,
                        ) = grant.as_ref()
                    {
                        fallback_variants.push(CastVariantOverride {
                            use_alternative: true,
                            cost: Some(evoke_cost.clone()),
                            ..Default::default()
                        });
                    }
                }
            }
        }
        if let Some(cc) = &prog.conditional_cost
            && let Some(alt_mana) = conditional_cost_mana(cc)
        {
            fallback_variants.push(CastVariantOverride {
                use_alternative: true,
                cost: Some(alt_mana.clone()),
                ..Default::default()
            });
        }
        if from_graveyard {
            if let Some(fb) = &prog.flashback {
                fallback_variants.push(CastVariantOverride {
                    cost: Some(fb.clone()),
                    ..Default::default()
                });
            }
            // Include explicit battlefield-granted flashback costs (e.g. Iroh, Grand Lotus `{1}` for Lessons).
            if let Ok(ev) = self.game.execution().evaluated_characteristics() {
                for perm in ev
                    .objects
                    .values()
                    .filter(|p| p.zone == ObjectZone::Battlefield && p.controller == Some(actor))
                {
                    for ab in perm
                        .printed_text
                        .continuous
                        .as_deref()
                        .into_iter()
                        .chain(&perm.printed_text.additional_battlefield_abilities)
                    {
                        if let StaticContinuousAbility::CastPermission {
                            permission:
                                spellwake_engine::characteristics::CastPermissionRule::GrantSpellAbility {
                                    grant,
                                    ..
                                },
                            ..
                        } = ab
                            && let spellwake_engine::characteristics::GrantedSpellKeyword::Flashback(
                                Some(explicit_cost),
                            ) = grant.as_ref()
                        {
                            fallback_variants.push(CastVariantOverride {
                                use_granted_flashback: true,
                                cost: Some(explicit_cost.clone()),
                                ..Default::default()
                            });
                        }
                    }
                }
            }
            fallback_variants.push(CastVariantOverride {
                use_granted_flashback: true,
                cost: Some(base_cost.clone()),
                ..Default::default()
            });
        }
        // Battlefield permanents controlled by actor that carry a CostModifier static ability.
        let alt_sources: Vec<ObjectId> = self
            .game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| {
                o.zone() == ObjectZone::Battlefield
                    && o.controller() == Some(actor)
                    && o.card_id()
                        .and_then(|cid| self.programs.get(&cid))
                        .is_some_and(|p| {
                            p.continuous
                                .as_deref()
                                .into_iter()
                                .chain(&p.additional_battlefield_abilities)
                                .any(|s| matches!(s, StaticContinuousAbility::CostModifier { .. }))
                        })
            })
            .map(GameObject::id)
            .collect();
        for src_oid in alt_sources {
            fallback_variants.push(CastVariantOverride {
                alternative_cost_source: Some(src_oid),
                cost: Some(ManaCost::free()),
                ..Default::default()
            });
        }

        for ov in &fallback_variants {
            let vc = ov.cost.as_ref().unwrap_or(base_cost);
            if self
                .probe_single_cast_cost_set(
                    actor,
                    prog,
                    spell_obj,
                    targets,
                    chosen_x,
                    vc,
                    action,
                    from_graveyard,
                    &gy_perms,
                    Some(ov),
                )
                .is_ok()
            {
                return Ok(());
            }
        }
        Err(first_err)
    }

    pub(super) fn pick_power_contributors(
        &self,
        actor: SeatId,
        src_id: ObjectId,
        is_station: bool,
        required_power: Option<i64>,
        hint: &StepHint,
        desc_low: &str,
    ) -> Result<Vec<ObjectId>, String> {
        let eval = self
            .game
            .execution()
            .evaluated_characteristics()
            .map_err(|err| format!("eval failed: {err:?}"))?;
        let mut creatures: Vec<ObjectId> = self
            .game
            .execution()
            .window()
            .cards()
            .iter()
            .filter(|o| {
                o.zone() == ObjectZone::Battlefield
                    && o.controller() == Some(actor)
                    && o.id() != src_id
                    && o.tapped() != Some(true)
                    && eval
                        .get(o.id())
                        .is_some_and(|v| v.has_type(CardType::Creature))
            })
            .map(GameObject::id)
            .collect();
        let tap_clause = desc_low
            .find("tapping ")
            .map(|p| &desc_low[p + "tapping ".len()..])
            .unwrap_or(desc_low);
        creatures.sort_by_key(|&id| {
            let explicit = self.pick_object_from_hint(&[id], Some(hint)).is_some();
            let tap_pos = self
                .alias_of_object(id)
                .as_deref()
                .and_then(|a| tap_clause.find(&a.to_ascii_lowercase()))
                .or_else(|| {
                    self.name_of_object(id)
                        .and_then(|n| tap_clause.find(&n.to_ascii_lowercase()))
                });
            (
                !explicit,
                tap_pos.is_none(),
                tap_pos.unwrap_or(usize::MAX),
                !self.object_matches_hint(id, desc_low),
            )
        });
        if is_station {
            creatures.truncate(1);
            return Ok(creatures);
        }
        // Prefer explicitly hinted contributors; otherwise stop once required power is satisfied.
        let hinted: Vec<ObjectId> = creatures
            .iter()
            .copied()
            .filter(|&id| {
                self.pick_object_from_hint(&[id], Some(hint)).is_some()
                    || self.object_matches_hint(id, desc_low)
            })
            .collect();
        if !hinted.is_empty() {
            return Ok(hinted);
        }
        if let Some(need) = required_power
            && need > 0
        {
            let mut chosen = Vec::new();
            let mut sum = 0i64;
            for id in creatures {
                let p = eval
                    .get(id)
                    .and_then(|v| v.power_toughness.as_ref())
                    .map(|pt| ri_i64(&pt.derived.power))
                    .unwrap_or(0)
                    .max(0);
                chosen.push(id);
                sum += p;
                if sum >= need {
                    break;
                }
            }
            return Ok(chosen);
        }
        Ok(creatures)
    }

    /// CR 601.2a-f: Announce `alias` onto the stack with `open_mana_window: true`, locking in its
    /// total cost and pausing in `RuleFrame::CastRecovery` so CR 601.2g mana abilities can run.
    pub(super) fn open_phased_cast_for_alias(
        &mut self,
        actor: SeatId,
        alias: &str,
        action: &Value,
        extra_objects: Vec<CastResource>,
    ) -> Result<(), String> {
        let card_id = *self
            .aliases
            .get(alias)
            .ok_or_else(|| format!("unknown phased-cast alias '{alias}'"))?;
        let prog = self
            .programs
            .get(&card_id)
            .ok_or_else(|| format!("missing program for '{alias}'"))?
            .clone();
        let desc_low = if self.strict_mode {
            String::new()
        } else {
            action
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase()
        };
        if prog.cast_while_searching_library && !self.is_pending_library_search() {
            for _ in 0..64 {
                if self.is_pending_library_search()
                    || self.game.outcome().is_some()
                    || !self.game.pending_eliminations().is_empty()
                {
                    break;
                }
                if self.game.pending_decision().is_some() {
                    self.handle_pending_decision(None)?;
                    continue;
                }
                if self.game.execution().window().entries().is_empty() {
                    break;
                }
                self.pass_priority()?;
            }
        } else if !self.is_pending_library_search() {
            self.pass_until_actor_has_priority(actor)?;
        }
        let spell_obj = self.object_of(alias)?.id();
        let chosen_x = if self.strict_mode {
            action.get("x_value").and_then(Value::as_i64)
        } else {
            action
                .get("x_value")
                .and_then(Value::as_i64)
                .or_else(|| parse_x_from_text(&desc_low))
        };
        let mut targets = Vec::new();
        if let Some(t) = action.get("target").and_then(Value::as_str) {
            targets.push(self.resolve_target_for_spell(t, &prog, &desc_low)?);
        } else if !self.strict_mode
            && matches!(
                &prog.kind,
                ProgramKind::Spell(s) if *s.body.target != BodyTarget::None
            )
        {
            for cand_alias in self.aliases.keys() {
                if cand_alias != alias
                    && desc_low.contains(&cand_alias.to_ascii_lowercase())
                    && let Ok(tref) = self.resolve_target_for_spell(cand_alias, &prog, &desc_low)
                {
                    targets.push(tref);
                    break;
                }
            }
        }
        let mut cmd = self.build_cast_command(
            actor,
            &prog,
            spell_obj,
            &targets,
            chosen_x,
            None,
            Vec::new(),
            action,
            None,
        );
        if let GameCommand::CastWithResources {
            ref mut payment, ..
        } = cmd
        {
            payment.open_mana_window = true;
            for obj in extra_objects {
                if !payment.objects.contains(&obj) {
                    payment.objects.push(obj);
                }
            }
        } else {
            let mut payment = CastingPayment {
                open_mana_window: true,
                chosen_x: chosen_x.map(RulesInteger::from),
                objects: extra_objects,
                ..Default::default()
            };
            if targets.len() > 1 {
                payment.permanent_targets = targets.iter().skip(1).copied().collect();
            }
            cmd = GameCommand::CastWithResources {
                spell: spell_obj,
                target: targets.first().copied(),
                payment,
            };
        }
        self.try_advance(actor, cmd)?;
        if let Some(pending) = self.game.pending_decision()
            && let RuleFrame::CastRecovery(frame) = pending.frame()
        {
            self.last_cast_cost
                .insert(card_id, frame.mana_cost().clone());
        }
        Ok(())
    }

    /// CR 601.2h / 733.1: Complete an open `RuleFrame::CastRecovery` cast payment, or abandon it
    /// (performing CR 733.1 full or partial rollback) when `abandon_on_err` is true and payment fails.
    pub(super) fn finish_cast_recovery(
        &mut self,
        _actor: SeatId,
        abandon_on_err: bool,
    ) -> Result<(), String> {
        let Some(pending) = self.game.pending_decision().cloned() else {
            return Err("no CastRecovery pending".to_owned());
        };
        let RuleFrame::CastRecovery(frame) = pending.frame() else {
            return Err("pending decision is not CastRecovery".to_owned());
        };
        let locked_cost = frame.mana_cost().clone();
        let spell_card = self
            .game
            .execution()
            .window()
            .cards()
            .get(frame.spell())
            .and_then(GameObject::card_id);
        let pay_res = self
            .build_mana_payment(frame.caster(), &locked_cost)
            .and_then(|p| {
                let pay_opt = if p.spend.is_empty() { None } else { Some(p) };
                self.try_advance(
                    frame.chooser(),
                    GameCommand::Reply {
                        decision: pending.id(),
                        choice: DecisionReply::CastRecovery(CastRecoveryChoice::Retry(pay_opt)),
                    },
                )
            });
        match pay_res {
            Ok(()) => {
                if let Some(cid) = spell_card {
                    self.last_cast_cost.insert(cid, locked_cost);
                }
                Ok(())
            }
            Err(e) => {
                if abandon_on_err {
                    if let Some(still_pending) = self.game.pending_decision().cloned()
                        && matches!(still_pending.frame(), RuleFrame::CastRecovery(_))
                    {
                        let _ = self.try_advance(
                            still_pending.chooser(),
                            GameCommand::Reply {
                                decision: still_pending.id(),
                                choice: DecisionReply::CastRecovery(CastRecoveryChoice::Abandon),
                            },
                        );
                    }
                    self.last_action_rejected = Some(e);
                    Ok(())
                } else {
                    Err(e)
                }
            }
        }
    }

    fn place_attack_triggers(&mut self, hint: &StepHint) -> Result<(), String> {
        while matches!(
            self.game.pending_decision().map(|p| p.frame()),
            Some(RuleFrame::Triggers(_) | RuleFrame::TriggerTarget(_))
        ) {
            if !self.handle_pending_decision(Some(hint))? {
                return Err("could not place pending attack triggers".to_owned());
            }
        }
        Ok(())
    }

    pub(super) fn execute_action(&mut self, action: &Value) -> Result<(), String> {
        self.triggers_fired_this_step.clear();
        self.chosen_trigger_targets_this_step.clear();
        self.abundance_choices_made = 0;
        let kind = action
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(|| "action missing kind".to_owned())?;
        let actor_str = action
            .get("actor")
            .and_then(Value::as_str)
            .unwrap_or("game");
        let hint = StepHint::from_action_with_mode(action, self.strict_mode);
        let desc = hint.description.as_str();
        if kind == "cast-spell" {
            let desc_low = desc.to_ascii_lowercase();
            if desc_low.contains("mutate") {
                let cleaned = desc_low
                    .replace("under cr", "")
                    .replace("under your control", "")
                    .replace("under player", "")
                    .replace("under its", "");
                if cleaned.contains("underneath")
                    || cleaned.contains("under ")
                    || cleaned.contains("bottom")
                {
                    self.last_mutate_on_top = Some(false);
                } else if cleaned.contains("on top") || cleaned.contains("over ") {
                    self.last_mutate_on_top = Some(true);
                }
            }
        }
        self.last_action_rejected = None;
        let desc_low_top = desc.to_ascii_lowercase();
        self.preserve_colorless_mana = desc_low_top.contains("leaving {g} and {c}");
        if !matches!(kind, "resolve-all" | "resolve-top" | "check-sba") {
            self.last_choice_accepted = None;
        }

        match kind {
            "play-land" => {
                let actor = self.seat_of(actor_str)?;
                let src = action
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "play-land missing source".to_owned())?;
                // CR 702.62a: If a suspended land/MDFC back-face play trigger is currently on the
                // stack (or awaiting its Suspend OptionalEffect), resolve it with this step's hint.
                let from_exile = action.get("from_zone").and_then(Value::as_str) == Some("EXILE");
                if from_exile
                    && let Ok(obj) = self.object_of(src)
                    && obj.zone() == ObjectZone::Exile
                    && (self.game.pending_decision().is_some()
                        || !self.game.execution().window().entries().is_empty())
                {
                    let before_turn_all = self.game.turn().map(|t| t.position().number);
                    self.resolve_stack(false, Some(&hint))?;
                    if let (Some(bt), Some(at)) = (
                        before_turn_all,
                        self.game.turn().map(|t| t.position().number),
                    ) && at > bt
                    {
                        self.cleanup_just_rotated_to_turn = Some(at);
                    }
                    return Ok(());
                }
                if from_exile
                    && let Ok(obj) = self.object_of(src)
                    && obj.zone() == ObjectZone::Battlefield
                {
                    return Ok(());
                }
                let actor_is_active = self.game.execution().window().active_player() == actor
                    || (self
                        .game
                        .execution()
                        .table_variant()
                        .uses_shared_team_turns()
                        && !self.game.execution().seat_teams().is_empty()
                        && spellwake_engine::variants::are_teammates(
                            self.game.execution().seat_teams(),
                            self.game.execution().window().active_player(),
                            actor,
                        ));
                if !actor_is_active && !self.current_step_expects_rejection {
                    let start_turn = self.game.turn().map(|t| t.position().number).unwrap_or(0);
                    for _ in 0..256 {
                        if self.game.outcome().is_some()
                            || !self.game.pending_eliminations().is_empty()
                        {
                            break;
                        }
                        if self.game.pending_decision().is_some() {
                            self.handle_pending_decision(None)?;
                            continue;
                        }
                        if let Some(t) = self.game.turn()
                            && t.position().number >= start_turn
                            && t.position().step == Step::PrecombatMain
                            && self.game.execution().window().active_player() == actor
                            && self.game.execution().window().entries().is_empty()
                        {
                            break;
                        }
                        self.pass_priority()?;
                    }
                }
                self.pass_until_actor_has_priority(actor)?;
                let land = self.object_of(src)?.id();
                let res = self.try_advance(actor, GameCommand::PlayLand { land });
                match res {
                    Ok(()) => {
                        for _ in 0..16 {
                            if self.game.pending_decision().is_none() {
                                break;
                            }
                            self.handle_pending_decision(Some(&hint))?;
                        }
                    }
                    Err(e) => {
                        if self.current_step_expects_rejection
                            || desc.to_ascii_lowercase().contains("attempt")
                        {
                            self.last_action_rejected = Some(e);
                        } else {
                            return Err(e);
                        }
                    }
                }
            }
            "cast-spell" | "cast-from-library" | "attempt-illegal-cast" => {
                let actor = self.seat_of(actor_str)?;
                let ab_str = action.get("ability").and_then(Value::as_str).unwrap_or("");
                if (kind == "cast-spell" && ab_str == "propose-and-lock-cost-601-2a-f")
                    || ((kind == "cast-spell" || kind == "cast-from-library")
                        && action
                            .get("source")
                            .and_then(Value::as_str)
                            .is_some_and(|s| self.next_step_during_cast.as_deref() == Some(s)))
                {
                    let src = action
                        .get("source")
                        .and_then(Value::as_str)
                        .ok_or_else(|| "propose-and-lock cast missing source".to_owned())?;
                    self.open_phased_cast_for_alias(actor, src, action, Vec::new())?;
                    self.last_step_hint = Some(hint.clone());
                    return Ok(());
                }
                if let Some(pending) = self.game.pending_decision()
                    && matches!(pending.frame(), RuleFrame::CastRecovery(_))
                {
                    let pool_before = self.mana_pool_snapshot(actor);
                    self.finish_cast_recovery(actor, kind == "attempt-illegal-cast")?;
                    if kind != "attempt-illegal-cast" {
                        self.last_choice_accepted = Some(actor);
                        self.debit_initial_mana_budget(actor, &pool_before);
                        self.last_step_hint = Some(hint.clone());
                        while matches!(
                            self.game.pending_decision().map(|d| d.frame()),
                            Some(RuleFrame::Triggers(_) | RuleFrame::TriggerTarget(_))
                        ) {
                            if !self.handle_pending_decision(Some(&hint))? {
                                break;
                            }
                        }
                    }
                    return Ok(());
                }
                if kind == "cast-spell"
                    && desc.to_ascii_lowercase().contains("next turn")
                    && self.game.execution().window().active_player() != actor
                {
                    let start_turn = self.game.turn().map(|t| t.position().number).unwrap_or(0);
                    for _ in 0..192 {
                        if self.game.outcome().is_some()
                            || !self.game.pending_eliminations().is_empty()
                        {
                            break;
                        }
                        if self.game.pending_decision().is_some() {
                            self.handle_pending_decision(None)?;
                            continue;
                        }
                        if let Some(t) = self.game.turn()
                            && t.position().number > start_turn
                            && t.position().step == Step::PrecombatMain
                            && self.game.execution().window().active_player() == actor
                            && self.game.execution().window().entries().is_empty()
                        {
                            break;
                        }
                        self.pass_priority()?;
                    }
                }
                let src = action
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("{kind} missing source"))?;
                let (card_id_opt, prog) = if let Some(&cid) = self.aliases.get(src) {
                    let p = self
                        .programs
                        .get(&cid)
                        .ok_or_else(|| format!("missing program for '{src}'"))?
                        .clone();
                    (Some(cid), p)
                } else if let Some(dyn_oid) = self
                    .dynamic_aliases
                    .get(src)
                    .copied()
                    .filter(|oid| self.game.execution().window().cards().get(*oid).is_some())
                    .or_else(|| {
                        self.dynamic_stack_aliases.get(src).and_then(|eid| {
                            self.game
                                .execution()
                                .window()
                                .spell_copies()
                                .get(eid)
                                .and_then(|c| c.permanent_object)
                        })
                    })
                    .or_else(|| self.dynamic_aliases.get(src).copied())
                {
                    if self
                        .game
                        .execution()
                        .window()
                        .cards()
                        .get(dyn_oid)
                        .is_none()
                    {
                        if kind == "attempt-illegal-cast" {
                            self.last_action_rejected =
                                Some(format!("object '{src}' ceased to exist"));
                            return Ok(());
                        }
                        return Err(format!("dynamic spell '{src}' ceased to exist"));
                    }
                    let p = self
                        .game
                        .execution()
                        .copiable_program(dyn_oid)
                        .ok_or_else(|| format!("missing dynamic program for '{src}'"))?
                        .clone();
                    (None, p)
                } else {
                    return Err(format!("unknown spell alias '{src}'"));
                };
                let card_id = card_id_opt.unwrap_or(CardId(u64::MAX));
                // If an `attempt-illegal-cast` or follow-up `cast-spell` targets an exile cast
                // offered by a resolving Cascade trigger (e.g. attempting to cast the MV-4 back
                // face of an MDFC hit by MV<4 Cascade, then casting the MV-3 front face), advance
                // the stack until `OptionalEffect(Cascade)` is pending and reply directly.
                if matches!(kind, "attempt-illegal-cast" | "cast-spell")
                    && action.get("from_zone").and_then(Value::as_str) == Some("EXILE")
                    && (desc.to_ascii_lowercase().contains("cascade")
                        || desc.to_ascii_lowercase().contains("suspend")
                        || self.game.pending_decision().is_some_and(|p| {
                            matches!(
                                p.frame(),
                                RuleFrame::OptionalEffect(f)
                                    if f.exile_cast().is_some_and(|o| {
                                        matches!(
                                            o.ability,
                                            spellwake_engine::effects::ExileCastAbility::Cascade
                                                | spellwake_engine::effects::ExileCastAbility::Suspend
                                        )
                                    })
                            )
                        }))
                {
                    if self.game.pending_decision().is_none()
                        && !self.game.execution().window().entries().is_empty()
                    {
                        for _ in 0..64 {
                            if self.game.outcome().is_some()
                                || !self.game.pending_eliminations().is_empty()
                            {
                                break;
                            }
                            if let Some(p) = self.game.pending_decision() {
                                if matches!(
                                    p.frame(),
                                    RuleFrame::OptionalEffect(f)
                                        if f.exile_cast().is_some_and(|o| {
                                            matches!(
                                                o.ability,
                                                spellwake_engine::effects::ExileCastAbility::Cascade
                                                    | spellwake_engine::effects::ExileCastAbility::Suspend
                                            )
                                        })
                                ) {
                                    break;
                                }
                                self.handle_pending_decision(Some(&hint))?;
                                continue;
                            }
                            if self.game.execution().window().entries().is_empty() {
                                break;
                            }
                            self.pass_priority()?;
                        }
                    }
                    if let Some(pending) = self.game.pending_decision().cloned()
                        && let RuleFrame::OptionalEffect(frame) = pending.frame()
                        && let Some(offer) = frame.exile_cast()
                        && matches!(
                            offer.ability,
                            spellwake_engine::effects::ExileCastAbility::Cascade
                                | spellwake_engine::effects::ExileCastAbility::Suspend
                        )
                    {
                        let dlow = desc.to_ascii_lowercase();
                        let ch_low = action
                            .get("choice")
                            .and_then(Value::as_str)
                            .map(str::to_ascii_lowercase)
                            .unwrap_or_default();
                        let mut cp = CastingPayment::default();
                        if dlow.contains("back face")
                            || prog.modal_back.as_deref().is_some_and(|b| {
                                b.names.iter().any(|n| {
                                    let nl = n.as_str().to_ascii_lowercase();
                                    let head = nl.split(',').next().unwrap_or(&nl).trim();
                                    !head.is_empty() && (dlow.contains(head) || ch_low.contains(head))
                                })
                            })
                        {
                            cp.modal_back = true;
                        }
                        if prog.adventure.as_deref().is_some_and(|adv| {
                            adv.names.iter().any(|n| {
                                let nl = n.as_str().to_ascii_lowercase();
                                !nl.is_empty() && (dlow.contains(&nl) || ch_low.contains(&nl))
                            })
                        }) {
                            cp.adventure = true;
                        }
                        if let Some(split) = prog.split.as_deref() {
                            if dlow.contains("fused")
                                || dlow.contains("fuse ")
                                || ch_low.contains("fused")
                            {
                                cp.fused = true;
                            } else if split.left.names.iter().any(|n| {
                                let nl = n.as_str().to_ascii_lowercase();
                                ch_low == nl || (!nl.is_empty() && ch_low.contains(&nl))
                            }) {
                                cp.split_half = Some(SplitHalf::Left);
                            } else if split.right.names.iter().any(|n| {
                                let nl = n.as_str().to_ascii_lowercase();
                                ch_low == nl || (!nl.is_empty() && ch_low.contains(&nl))
                            }) {
                                cp.split_half = Some(SplitHalf::Right);
                            }
                        }
                        if (dlow.contains("overload")
                            && !dlow.contains("un-overload")
                            && !dlow.contains("without overload"))
                            || (dlow.contains("impending")
                                && !dlow.contains("cannot use impending")
                                && !dlow.contains("without impending")
                                && !dlow.contains("normal free cast"))
                        {
                            cp.use_alternative = true;
                        }
                        if let Some(arr) = action.get("targets").and_then(Value::as_array) {
                            let resolved_ts: Vec<TargetRef> = arr
                                .iter()
                                .filter_map(Value::as_str)
                                .filter_map(|s| self.resolve_target(s).ok())
                                .collect();
                            if resolved_ts.len() >= 2 {
                                cp.fixed_targets = resolved_ts[1..].to_vec();
                            }
                        }
                        let target = offer
                            .targets
                            .as_deref()
                            .and_then(|ts| {
                                self.pick_target_from_hint(ts, Some(&hint))
                                    .or_else(|| ts.first().copied())
                            })
                            .or_else(|| {
                                action
                                    .get("target")
                                    .and_then(Value::as_str)
                                    .and_then(|s| self.resolve_target(s).ok())
                            })
                            .or_else(|| {
                                action
                                    .get("targets")
                                    .and_then(Value::as_array)
                                    .and_then(|arr| arr.first())
                                    .and_then(Value::as_str)
                                    .and_then(|s| self.resolve_target(s).ok())
                            });
                        let reply = match offer.ability {
                            spellwake_engine::effects::ExileCastAbility::Suspend => {
                                DecisionReply::SuspendCast {
                                    target,
                                    payment: cp,
                                }
                            }
                            _ => DecisionReply::CascadeCast {
                                target,
                                payment: cp,
                            },
                        };
                        let res = self.try_advance(
                            pending.chooser(),
                            GameCommand::Reply {
                                decision: pending.id(),
                                choice: reply,
                            },
                        );
                        match (kind, res) {
                            ("attempt-illegal-cast", Err(err)) => {
                                self.last_action_rejected = Some(err);
                                return Ok(());
                            }
                            ("attempt-illegal-cast", Ok(())) => {
                                return Err(format!(
                                    "attempt-illegal-cast on '{src}' unexpectedly succeeded"
                                ));
                            }
                            (_, Ok(())) => {
                                self.last_choice_accepted = Some(actor);
                                self.last_step_hint = Some(hint.clone());
                                return Ok(());
                            }
                            (_, Err(err)) => return Err(err),
                        }
                    }
                }
                if kind == "cast-from-library"
                    && !prog.cast_while_searching_library
                    && !self.is_pending_library_search()
                    && !self.game.execution().window().entries().is_empty()
                {
                    // Resolution-time library cast (e.g. Powerbalance / Etali): resolve the top
                    // trigger/spell with this step's hint so its resolution cast chooses `src`.
                    let before_turn_top = self.game.turn().map(|t| t.position().number);
                    self.resolve_stack(true, Some(&hint))?;
                    if let (Some(bt), Some(at)) = (
                        before_turn_top,
                        self.game.turn().map(|t| t.position().number),
                    ) && at > bt
                    {
                        self.cleanup_just_rotated_to_turn = Some(at);
                    }
                    return Ok(());
                }
                let is_mid_search_cast = self.is_pending_library_search()
                    || ((kind == "cast-from-library" || kind == "attempt-illegal-cast")
                        && prog.cast_while_searching_library
                        && !self.game.execution().window().entries().is_empty());
                if is_mid_search_cast {
                    // Advance stack resolution until `RuleFrame::LibraryTop(Search)` is pending,
                    // then leave it pending so the cast dispatches directly into the engine's
                    // mid-search cast path.
                    for _ in 0..64 {
                        if self.is_pending_library_search()
                            || self.game.outcome().is_some()
                            || !self.game.pending_eliminations().is_empty()
                        {
                            break;
                        }
                        if self.game.pending_decision().is_some() {
                            self.handle_pending_decision(Some(&hint))?;
                            continue;
                        }
                        if self.game.execution().window().entries().is_empty() {
                            break;
                        }
                        self.pass_priority()?;
                    }
                } else if kind != "attempt-illegal-cast" {
                    self.pass_until_actor_has_priority(actor)?;
                } else {
                    let _ = self.pass_until_actor_has_priority(actor);
                }
                if kind != "attempt-illegal-cast" {
                    self.restore_initial_mana_if_emptied(actor);
                }
                let spell_obj = self.object_of(src)?.id();
                let base_cost = program_casting_cost(&prog);
                let prog_accepts_cast_x = prog.x_mana_symbols > 0
                    || prog
                        .extra_cast_costs
                        .iter()
                        .any(ExtraActivationCost::uses_chosen_x)
                    || prog
                        .flashback_extra_costs
                        .iter()
                        .any(ExtraActivationCost::uses_chosen_x)
                    || prog
                        .split
                        .as_deref()
                        .is_some_and(|s| s.left.x_mana_symbols > 0 || s.right.x_mana_symbols > 0)
                    || prog
                        .adventure
                        .as_deref()
                        .is_some_and(|a| a.x_mana_symbols > 0)
                    || prog
                        .transform_back
                        .as_deref()
                        .is_some_and(|b| b.x_mana_symbols > 0)
                    || prog
                        .modal_back
                        .as_deref()
                        .is_some_and(|b| b.x_mana_symbols > 0);
                let chosen_x = action.get("x_value").and_then(Value::as_i64).or_else(|| {
                    if prog_accepts_cast_x {
                        parse_x_from_text(desc)
                    } else {
                        None
                    }
                });
                let mut total_cost = base_cost.clone();
                if let Some(x) = chosen_x
                    && prog.x_mana_symbols > 0
                {
                    let x_syms = i64::from(prog.x_mana_symbols);
                    total_cost.generic = total_cost.generic.plus(&RulesInteger::from(x * x_syms));
                }

                let desc_low = desc.to_ascii_lowercase();
                let mut targets = Vec::new();
                let mut target_err: Option<String> = None;
                let ab_low = ab_str.to_ascii_lowercase();
                let is_non_stack_static_ability = !ab_low.is_empty()
                    && (ab_low.starts_with("toxic")
                        || ab_low.starts_with("infect")
                        || ab_low.starts_with("trample")
                        || ab_low.starts_with("deathtouch")
                        || ab_low.starts_with("lifelink")
                        || ab_low.starts_with("flying"));
                if is_non_stack_static_ability && program_targets_stack_entry(&prog, &desc_low) {
                    target_err = Some(format!(
                        "static ability '{ab_str}' does not use the stack and cannot be targeted"
                    ));
                }
                if target_err.is_none()
                    && let Some(t) = action.get("target").and_then(Value::as_str)
                {
                    match self.resolve_target_for_spell(t, &prog, &desc_low) {
                        Ok(tr) => targets.push(tr),
                        Err(e) => target_err = Some(e),
                    }
                }
                if target_err.is_none()
                    && let Some(ts) = action.get("targets").and_then(Value::as_array)
                {
                    for tv in ts {
                        if let Some(s) = tv.as_str() {
                            match self.resolve_target_for_spell(s, &prog, &desc_low) {
                                Ok(tr) => targets.push(tr),
                                Err(e) => {
                                    target_err = Some(e);
                                    break;
                                }
                            }
                        }
                    }
                }
                if let Some(err) = target_err {
                    if kind == "attempt-illegal-cast" && !self.strict_mode {
                        self.last_action_rejected = Some(err);
                        return Ok(());
                    }
                    return Err(err);
                }
                if let Some(rep_val) = action.get("replicate") {
                    let valid = rep_val.as_i64().is_some_and(|n| n >= 1);
                    if self.strict_mode && !valid {
                        return Err(format!(
                            "strict mode: action.replicate must be an integer >= 1, got {rep_val}"
                        ));
                    }
                }
                let mut resolved_improvise_count: usize = 0;
                if let Some(imp_val) = action.get("improvise") {
                    let Some(imp_arr) = imp_val.as_array() else {
                        return Err(format!(
                            "action.improvise must be an array of object aliases, got {imp_val}"
                        ));
                    };
                    if self.strict_mode && imp_arr.is_empty() {
                        return Err("strict mode: action.improvise cannot be empty".to_owned());
                    }
                    for entry in imp_arr {
                        let Some(al) = entry.as_str() else {
                            return Err(format!(
                                "action.improvise entry must be a string alias, got {entry}"
                            ));
                        };
                        let _ = self.object_of(al).map_err(|_| {
                            format!("action.improvise references unknown object alias '{al}'")
                        })?;
                        resolved_improvise_count += 1;
                    }
                }
                if self.strict_mode {
                    for key in [
                        "discard",
                        "exile",
                        "harmonize_tap",
                        "web_slinging_return",
                        "sneak_return",
                        "behold_object",
                        "bounce",
                    ] {
                        if let Some(v) = action.get(key) {
                            let Some(al) = v.as_str() else {
                                return Err(format!(
                                    "strict mode: action.{key} must be a string object alias, got {v}"
                                ));
                            };
                            let _ = self.object_of(al).map_err(|_| {
                                format!("strict mode: action.{key} references unknown object alias '{al}'")
                            })?;
                        }
                    }
                    for key in ["sacrifice", "teamwork_tap"] {
                        if let Some(v) = action.get(key) {
                            if let Some(al) = v.as_str() {
                                let _ = self.object_of(al).map_err(|_| {
                                    format!("strict mode: action.{key} references unknown object alias '{al}'")
                                })?;
                            } else if let Some(arr) = v.as_array() {
                                if arr.is_empty() {
                                    return Err(format!(
                                        "strict mode: action.{key} cannot be empty"
                                    ));
                                }
                                for item in arr {
                                    let Some(al) = item.as_str() else {
                                        return Err(format!(
                                            "strict mode: action.{key} entry must be a string alias, got {item}"
                                        ));
                                    };
                                    let _ = self.object_of(al).map_err(|_| {
                                        format!("strict mode: action.{key} references unknown object alias '{al}'")
                                    })?;
                                }
                            } else {
                                return Err(format!(
                                    "strict mode: action.{key} must be a string or array of aliases, got {v}"
                                ));
                            }
                        }
                    }
                    if let Some(v) = action.get("delve") {
                        let Some(arr) = v.as_array() else {
                            return Err(format!(
                                "strict mode: action.delve must be an array of aliases, got {v}"
                            ));
                        };
                        for item in arr {
                            let Some(al) = item.as_str() else {
                                return Err(format!(
                                    "strict mode: action.delve entry must be a string alias, got {item}"
                                ));
                            };
                            let _ = self.object_of(al).map_err(|_| {
                                format!("strict mode: action.delve references unknown object alias '{al}'")
                            })?;
                        }
                    }
                }

                let pool_before = self.mana_pool_snapshot(actor);
                self.last_cast_pool_before = None;
                self.last_cast_substitutions.clear();
                self.last_cast_used_alt_cost = false;
                // CR 601.2g + 601.2h phased cast when attempting to sacrifice a mana source that
                // must first be tapped in 601.2g (e.g. Hickory Woodlot + Crop Rotation).
                if kind == "attempt-illegal-cast"
                    && let Some(sac_alias) = &hint.sacrifice
                    && self.build_mana_payment(actor, &total_cost).is_err()
                    && let Ok(sac_obj) = self.object_of(sac_alias)
                    && let Ok(eval_pre) = self.game.execution().evaluated_characteristics()
                    && let Some(sac_view) = eval_pre.get(sac_obj.id())
                    && let Some(mref) = sac_view.mana_abilities().into_iter().next()
                {
                    let sac_id = sac_obj.id();
                    if self
                        .open_phased_cast_for_alias(actor, src, action, Vec::new())
                        .is_ok()
                    {
                        let _ = self.try_advance(
                            actor,
                            GameCommand::ActivateMana {
                                source: sac_id,
                                ability: mref,
                            },
                        );
                        self.finish_cast_recovery(actor, true)?;
                        if self.last_action_rejected.is_some() {
                            return Ok(());
                        }
                    }
                }
                // CR 601.2g + 601.2h phased cast when spell has Convoke or Waterbend and a
                // controlled creature has a RemoveSelfCounters mana ability (e.g. Workhorse +
                // Chord of Calling or Workhorse + Benevolent River Spirit): remove all counters
                // in 601.2g (no SBAs) then tap the 0/0 creature in 601.2h before SBAs kill it.
                let waterbend_extra_mana = prog.extra_cast_costs.iter().find_map(|c| match c {
                    ExtraActivationCost::Waterbend { mana, .. } => Some(mana.clone()),
                    _ => None,
                });
                let total_with_wb = if let Some(ref wb) = waterbend_extra_mana {
                    let mut c = total_cost.clone();
                    c.generic = c.generic.plus(&wb.generic);
                    for (&mt, amt) in &wb.required {
                        let e = c.required.entry(mt).or_insert_with(|| 0.into());
                        *e = e.plus(amt);
                    }
                    c
                } else {
                    total_cost.clone()
                };
                if kind == "cast-spell"
                    && (prog.printed_keywords.contains(&KeywordAbility::Convoke)
                        || waterbend_extra_mana.is_some())
                    && self.build_mana_payment(actor, &total_with_wb).is_err()
                    && let Ok(eval_pre) = self.game.execution().evaluated_characteristics()
                {
                    let mut remove_counter_sources: Vec<(
                        ObjectId,
                        spellwake_engine::mana::ManaAbilityRef,
                    )> = Vec::new();
                    for obj in self.game.execution().window().cards().iter() {
                        if obj.zone() == ObjectZone::Battlefield
                            && obj.controller() == Some(actor)
                            && let Some(view) = eval_pre.get(obj.id())
                        {
                            for mref in view.mana_abilities() {
                                if let Some(out) = view.mana_output(mref) {
                                    let mut cur = out.as_ref();
                                    let mut has_rem = false;
                                    while let ManaOutput::Modified { modifier, output } = cur {
                                        if matches!(
                                            modifier,
                                            spellwake_engine::mana::ManaOutputModifier::RemoveSelfCounters { .. }
                                        ) {
                                            has_rem = true;
                                            break;
                                        }
                                        cur = output.as_ref();
                                    }
                                    if has_rem {
                                        remove_counter_sources.push((obj.id(), mref));
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    if !remove_counter_sources.is_empty() {
                        let phased_res: Vec<CastResource> = if waterbend_extra_mana.is_some() {
                            remove_counter_sources
                                .iter()
                                .map(|(oid, _)| CastResource::ExtraCost(*oid))
                                .collect()
                        } else {
                            remove_counter_sources
                                .iter()
                                .map(|(oid, _)| CastResource::Convoke {
                                    creature: *oid,
                                    color: None,
                                })
                                .collect()
                        };
                        if self
                            .open_phased_cast_for_alias(actor, src, action, phased_res)
                            .is_ok()
                        {
                            if let Some(pending) = self.game.pending_decision()
                                && let RuleFrame::CastRecovery(frame) = pending.frame()
                            {
                                let mut needed = frame.mana_cost().clone();
                                if let Some(ref wb) = waterbend_extra_mana {
                                    let wb_rem = wb
                                        .generic
                                        .minus(&RulesInteger::from_usize(
                                            remove_counter_sources.len(),
                                        ))
                                        .max(0.into());
                                    needed.generic = needed.generic.plus(&wb_rem);
                                    for (&mt, amt) in &wb.required {
                                        let e =
                                            needed.required.entry(mt).or_insert_with(|| 0.into());
                                        *e = e.plus(amt);
                                    }
                                }
                                self.auto_tap_mana_sources_if_needed(actor, &needed);
                                for (oid, mref) in &remove_counter_sources {
                                    for _ in 0..8 {
                                        if self.build_mana_payment(actor, &needed).is_ok() {
                                            break;
                                        }
                                        if self
                                            .try_advance(
                                                actor,
                                                GameCommand::ActivateMana {
                                                    source: *oid,
                                                    ability: *mref,
                                                },
                                            )
                                            .is_err()
                                        {
                                            break;
                                        }
                                    }
                                }
                            }
                            self.finish_cast_recovery(actor, false)?;
                            let printed_mv = ri_i64(&total_cost.generic)
                                + total_cost.required.values().map(ri_i64).sum::<i64>();
                            self.last_cast_mv.insert(card_id, printed_mv);
                            self.last_choice_accepted = Some(actor);
                            self.last_step_hint = Some(hint.clone());
                            return Ok(());
                        }
                    }
                }
                let res = if kind == "attempt-illegal-cast" {
                    let mut attempt_cost = total_cost.clone();
                    let alt_field = action
                        .get("alternative_cost")
                        .and_then(Value::as_str)
                        .map(str::to_ascii_lowercase)
                        .unwrap_or_default();
                    let wants_harmonize =
                        alt_field == "harmonize" || action.get("harmonize_tap").is_some();
                    if wants_harmonize
                        && let Some(ConditionalCastCost::Harmonize(hcost)) = &prog.conditional_cost
                    {
                        attempt_cost = hcost.clone();
                        if let Some(harm_alias) =
                            action.get("harmonize_tap").and_then(Value::as_str)
                            && let Ok(harm_obj) = self.object_of(harm_alias)
                            && let Ok(ev) = self.game.execution().evaluated_characteristics()
                            && let Some(pow) = ev
                                .get(harm_obj.id())
                                .and_then(|v| v.power_toughness.as_ref())
                                .map(|pt| pt.derived.power.clone())
                            && pow.is_positive()
                        {
                            attempt_cost.generic = attempt_cost.generic.minus(&pow).max(0.into());
                        }
                    } else if !alt_field.is_empty()
                        && let Some(cc) = &prog.conditional_cost
                        && let Some(alt_mana) = conditional_cost_mana(cc)
                    {
                        attempt_cost = alt_mana.clone();
                        if alt_field == "emerge"
                            && let Some(sac_alias) = action.get("sacrifice").and_then(Value::as_str)
                            && let Ok(sac_obj) = self.object_of(sac_alias)
                            && let Some(sac_prog) =
                                sac_obj.card_id().and_then(|cid| self.programs.get(&cid))
                        {
                            let red = sac_prog.mana_value().max(0.into());
                            attempt_cost.generic = attempt_cost.generic.minus(&red).max(0.into());
                        }
                    }
                    Self::add_structured_additional_cast_costs(
                        &prog,
                        action,
                        &desc_low,
                        self.strict_mode,
                        &mut attempt_cost,
                    );
                    if resolved_improvise_count > 0 {
                        let red = RulesInteger::from_usize(resolved_improvise_count);
                        attempt_cost.generic = attempt_cost.generic.minus(&red).max(0.into());
                    }
                    let pay_opt = self
                        .build_mana_payment(actor, &attempt_cost)
                        .ok()
                        .filter(|p| !p.spend.is_empty());
                    let cmd = self.build_cast_command(
                        actor,
                        &prog,
                        spell_obj,
                        &targets,
                        chosen_x,
                        pay_opt,
                        Vec::new(),
                        action,
                        None,
                    );
                    self.try_advance(actor, cmd)
                } else {
                    self.try_cast_with_mana_probe(
                        actor,
                        &prog,
                        spell_obj,
                        &targets,
                        chosen_x,
                        &total_cost,
                        action,
                    )
                };

                if kind == "attempt-illegal-cast" {
                    match res {
                        Err(e) => self.last_action_rejected = Some(e),
                        Ok(()) => {
                            return Err(format!(
                                "attempt-illegal-cast for '{src}' unexpectedly succeeded"
                            ));
                        }
                    }
                } else {
                    res?;
                    let pool_before = self.last_cast_pool_before.take().unwrap_or(pool_before);
                    self.last_choice_accepted = Some(actor);
                    self.debit_initial_mana_budget(actor, &pool_before);
                    let pool_after = self.mana_pool_snapshot(actor);
                    let mut spent_req: BTreeMap<ManaType, RulesInteger> = BTreeMap::new();
                    let mut total_spent_amt = 0i64;
                    for (mt, before) in &pool_before {
                        let after = pool_after.get(mt).copied().unwrap_or(0);
                        let diff = before - after;
                        if diff > 0 {
                            total_spent_amt += diff;
                            spent_req.insert(*mt, diff.into());
                        }
                    }
                    // CR 601.2h: Payment substitutions (Convoke / Delve / Improvise) pay part of
                    // the spell's locked CR 601.2f total cost without drawing from the mana pool.
                    for sub_mt in std::mem::take(&mut self.last_cast_substitutions) {
                        total_spent_amt += 1;
                        if let Some(mt) = sub_mt {
                            let cur = spent_req.entry(mt).or_insert_with(|| 0.into());
                            *cur = cur.plus(&1.into());
                        }
                    }
                    // Compare actual spent mana against printed + paid additional required colors
                    // to reconstruct canonical (generic, required) for spell-total-cost assertions.
                    let cast_face_cost = self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .last()
                        .and_then(|e| match e.kind() {
                            StackKind::CardSpell(oid) => Some(*oid),
                            _ => None,
                        })
                        .and_then(|oid| {
                            let eval = self.game.execution().evaluated_characteristics().ok()?;
                            let view = eval.get(oid)?;
                            if let Some(adv) = prog.adventure.as_deref()
                                && view.current_names == adv.names
                            {
                                return adv.printed_mana_cost();
                            }
                            if let Some(split) = prog.split.as_deref() {
                                if view.current_names == split.left.names {
                                    return split.left.printed_mana_cost();
                                }
                                if view.current_names == split.right.names {
                                    return split.right.printed_mana_cost();
                                }
                            }
                            None
                        });
                    let desc_low_cast = desc.to_ascii_lowercase();
                    let mut combined_req = if desc_low_cast.contains("without paying") {
                        BTreeMap::new()
                    } else if self.last_cast_used_alt_cost
                        && let Some(cc) = &prog.conditional_cost
                        && let Some(alt_mana) = conditional_cost_mana(cc)
                    {
                        alt_mana.required.clone()
                    } else {
                        cast_face_cost
                            .map(|c| c.required.clone())
                            .unwrap_or_else(|| base_cost.required.clone())
                    };
                    let mut extra_add_cost = ManaCost::free();
                    Self::add_structured_additional_cast_costs(
                        &prog,
                        action,
                        &desc_low_cast,
                        self.strict_mode,
                        &mut extra_add_cost,
                    );
                    for (&mt, amt) in &extra_add_cost.required {
                        let entry = combined_req.entry(mt).or_insert_with(|| 0.into());
                        *entry = entry.plus(amt);
                    }
                    let mut actual_req = BTreeMap::new();
                    let mut req_used = 0i64;
                    for (&mt, req_amt) in &combined_req {
                        let want = ri_i64(req_amt);
                        let paid = spent_req.get(&mt).map(ri_i64).unwrap_or(0);
                        let used = want.min(paid);
                        if used > 0 {
                            actual_req.insert(mt, used.into());
                            req_used += used;
                        }
                    }
                    let actual_generic = (total_spent_amt - req_used).max(0);
                    let actual_cost = ManaCost {
                        generic: actual_generic.into(),
                        required: actual_req,
                    };
                    let printed_mv = ri_i64(&total_cost.generic)
                        + total_cost.required.values().map(ri_i64).sum::<i64>();
                    if card_id_opt.is_none()
                        && let Some(top_entry) = self.game.execution().window().entries().last()
                        && let StackKind::CardSpell(new_stack_oid) = top_entry.kind()
                    {
                        self.dynamic_aliases.insert(src.to_owned(), *new_stack_oid);
                        self.dynamic_stack_aliases
                            .insert(src.to_owned(), top_entry.id());
                    }
                    self.last_cast_cost.insert(card_id, actual_cost);
                    self.last_cast_mv.insert(card_id, printed_mv);
                    self.last_step_hint = Some(hint.clone());
                    self.creature_type_prompt_idx = 0;
                    self.basic_land_type_prompt_idx = 0;
                    if !self.next_step_orders_triggers {
                        while matches!(
                            self.game.pending_decision().map(|d| d.frame()),
                            Some(
                                RuleFrame::Triggers(_)
                                    | RuleFrame::TriggerTarget(_)
                                    | RuleFrame::ZoneReplacement(_)
                                    | RuleFrame::ReplacementChooser(_)
                            )
                        ) {
                            if !self.handle_pending_decision(Some(&hint))? {
                                break;
                            }
                        }
                    }
                    if is_mid_search_cast
                        && hint.search_choice.is_some()
                        && self.is_pending_library_search()
                    {
                        self.handle_pending_decision(Some(&hint))?;
                    }
                    if desc_low_cast.contains("levels it up") {
                        let before_turn_all = self.game.turn().map(|t| t.position().number);
                        self.resolve_stack(false, Some(&hint))?;
                        if let (Some(bt), Some(at)) = (
                            before_turn_all,
                            self.game.turn().map(|t| t.position().number),
                        ) && at > bt
                        {
                            self.cleanup_just_rotated_to_turn = Some(at);
                        }
                        let level_ups = if desc_low_cast.contains("level 3") {
                            2usize
                        } else if desc_low_cast.contains("level 2") {
                            1usize
                        } else {
                            0usize
                        };
                        for _ in 0..level_ups {
                            self.pass_until_actor_has_priority(actor)?;
                            let perm_id = self.object_of(src)?.id();
                            let eval = self
                                .game
                                .execution()
                                .evaluated_characteristics()
                                .map_err(|e| format!("eval failed: {e:?}"))?;
                            let view = eval.get(perm_id).ok_or_else(|| {
                                format!("'{src}' not on battlefield for level-up")
                            })?;
                            let candidates: Vec<(
                                spellwake_engine::activated::ActivatedAbilityId,
                                spellwake_engine::mana::ManaCost,
                            )> = view
                                .printed_text
                                .activated
                                .iter()
                                .filter(|ab| view.abilities.activated.contains(&ab.id))
                                .map(|ab| (ab.id, ab.mana_cost.clone()))
                                .collect();
                            let mut activated = false;
                            for (aid, cost) in candidates {
                                let payment = self
                                    .build_mana_payment(actor, &cost)
                                    .ok()
                                    .filter(|p| !p.spend.is_empty());
                                let cmd = GameCommand::ActivateUntargetedAbility {
                                    source: perm_id,
                                    ability: aid,
                                    payment,
                                };
                                if self.try_advance(actor, cmd).is_ok() {
                                    let before_turn_all =
                                        self.game.turn().map(|t| t.position().number);
                                    self.resolve_stack(false, Some(&hint))?;
                                    if let (Some(bt), Some(at)) = (
                                        before_turn_all,
                                        self.game.turn().map(|t| t.position().number),
                                    ) && at > bt
                                    {
                                        self.cleanup_just_rotated_to_turn = Some(at);
                                    }
                                    activated = true;
                                    break;
                                }
                            }
                            if !activated {
                                return Err(format!(
                                    "could not activate Class level-up on '{src}'"
                                ));
                            }
                        }
                    }
                }
            }
            "activate-mana-ability" => {
                let actor = self.seat_of(actor_str)?;
                let src = action
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "activate-mana-ability missing source".to_owned())?;
                if let Some(during_alias) = action.get("during_cast").and_then(Value::as_str) {
                    if !matches!(
                        self.game.pending_decision().map(|d| d.frame()),
                        Some(RuleFrame::CastRecovery(_))
                    ) {
                        let cast_action = serde_json::json!({
                            "kind": "cast-spell",
                            "actor": actor_str,
                            "source": during_alias,
                            "description": desc,
                        });
                        self.open_phased_cast_for_alias(
                            actor,
                            during_alias,
                            &cast_action,
                            Vec::new(),
                        )?;
                    }
                } else if matches!(
                    self.game.pending_decision().map(|d| d.frame()),
                    Some(
                        RuleFrame::Combat(CombatDecision::Attackers(_))
                            | RuleFrame::LibraryTop(_)
                            | RuleFrame::CastRecovery(_)
                            | RuleFrame::ResolutionPayment(_)
                    )
                ) {
                    // CR 508.1i / 601.2g / 723.5: Mana abilities can be activated directly during
                    // declare attackers, library search (Opposition Agent), or cast recovery.
                } else {
                    self.pass_until_actor_has_priority(actor)?;
                }
                let src_id = self.object_of(src)?.id();
                let eval = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .map_err(|e| format!("eval failed: {e:?}"))?;
                let view = eval
                    .get(src_id)
                    .ok_or_else(|| format!("'{src}' not evaluated"))?;
                let mana_abilities = view.mana_abilities();
                let ab_hint_low_m = hint._ability.as_deref().unwrap_or("").to_ascii_lowercase();
                let desc_low_m = desc.to_ascii_lowercase();
                let wants_exert_or_activated_mana = ab_hint_low_m.contains("exert")
                    || ab_hint_low_m.contains("haste")
                    || ab_hint_low_m.contains("forage")
                    || desc_low_m.contains("exert");
                let preferred_activated_mana = if wants_exert_or_activated_mana {
                    view.printed_text
                        .activated
                        .iter()
                        .find(|ab| {
                            view.abilities.activated.contains(&ab.id)
                                && ab.is_mana_ability(false)
                                && (view
                                    .printed_text
                                    .activation_tables
                                    .extra_costs
                                    .get(&ab.id)
                                    .is_some_and(|ec| {
                                        ec.iter().any(|c| {
                                            if ab_hint_low_m.contains("forage") {
                                                matches!(c, ExtraActivationCost::Forage)
                                            } else {
                                                matches!(
                                                    c,
                                                    ExtraActivationCost::SourceAction(
                                                        spellwake_engine::activated::SourceActivationCost::Exert
                                                    )
                                                )
                                            }
                                        })
                                    })
                                    || (!ab_hint_low_m.contains("forage")
                                        && ab.mana_cost != ManaCost::free()))
                        })
                        .cloned()
                } else {
                    None
                };
                if let Some(act_mana) = preferred_activated_mana {
                    let pay_opt = if act_mana.mana_cost == ManaCost::free() {
                        None
                    } else {
                        Some(self.build_mana_payment(actor, &act_mana.mana_cost)?)
                    };
                    let mut cost_objs: Vec<ObjectId> = Vec::new();
                    for key in ["cards", "exile", "sacrifice"] {
                        if let Some(v) = action.get(key) {
                            if let Some(s) = v.as_str()
                                && let Ok(o) = self.object_of(s)
                            {
                                cost_objs.push(o.id());
                            } else if let Some(arr) = v.as_array() {
                                for item in arr {
                                    if let Some(s) = item.as_str()
                                        && let Ok(o) = self.object_of(s)
                                    {
                                        cost_objs.push(o.id());
                                    }
                                }
                            }
                        }
                    }
                    let cmd = if !cost_objs.is_empty() {
                        GameCommand::ActivateWithCostObjects {
                            source: src_id,
                            ability: act_mana.id,
                            granting_effect: None,
                            target: None,
                            objects: cost_objs,
                            payment: pay_opt,
                        }
                    } else {
                        GameCommand::ActivateUntargetedAbility {
                            source: src_id,
                            ability: act_mana.id,
                            payment: pay_opt,
                        }
                    };
                    self.try_advance(actor, cmd)?;
                    while self.game.pending_decision().is_some() {
                        self.handle_pending_decision(Some(&hint))?;
                    }
                    return Ok(());
                }
                let wants_tap_other_perm = hint.target.is_some()
                    || hint._ability.as_deref().is_some_and(|a| {
                        let al = a.to_ascii_lowercase();
                        al.contains("legend") || al.contains("tap-") || al.contains("tap_")
                    });
                let ability_opt = if wants_tap_other_perm {
                    mana_abilities
                        .iter()
                        .copied()
                        .find(|&ab| {
                            view.mana_output(ab).is_some_and(|out| {
                                let mut cur = out.as_ref();
                                while let ManaOutput::Modified { modifier, output } = cur {
                                    if matches!(
                                        modifier,
                                        spellwake_engine::mana::ManaOutputModifier::TapControlledPermanents { .. }
                                    ) {
                                        return true;
                                    }
                                    cur = output.as_ref();
                                }
                                false
                            })
                        })
                        .or_else(|| mana_abilities.into_iter().next())
                } else if let Some(want_color_str) =
                    action.get("chosen_color").and_then(Value::as_str)
                {
                    let want_mt = match want_color_str.to_ascii_uppercase().as_str() {
                        "W" | "WHITE" => Some(ManaType::White),
                        "U" | "BLUE" => Some(ManaType::Blue),
                        "B" | "BLACK" => Some(ManaType::Black),
                        "R" | "RED" => Some(ManaType::Red),
                        "G" | "GREEN" => Some(ManaType::Green),
                        "C" | "COLORLESS" | "COLOURLESS" => Some(ManaType::Colourless),
                        _ => None,
                    };
                    fn unwrap_out(out: &ManaOutput) -> &ManaOutput {
                        let mut cur = out;
                        while let ManaOutput::Modified { output, .. } = cur {
                            cur = output.as_ref();
                        }
                        cur
                    }
                    let has_activated_mana = view.printed_text.activated.iter().any(|ab| {
                        view.abilities.activated.contains(&ab.id) && ab.is_mana_ability(false)
                    });
                    want_mt
                        .and_then(|mt| {
                            mana_abilities
                                .iter()
                                .copied()
                                .find(|&ab| {
                                    view.mana_output(ab).is_some_and(|out| {
                                        match unwrap_out(out.as_ref()) {
                                            ManaOutput::Fixed(map) => {
                                                map.get(&mt).is_some_and(RulesInteger::is_positive)
                                            }
                                            ManaOutput::Counted {
                                                mana_type: Some(cmt),
                                                ..
                                            } => *cmt == mt,
                                            _ => false,
                                        }
                                    })
                                })
                                .or_else(|| {
                                    mana_abilities.iter().copied().find(|&ab| {
                                        view.mana_output(ab).is_some_and(|out| {
                                            match unwrap_out(out.as_ref()) {
                                                ManaOutput::ChooseColor { colors, .. }
                                                | ManaOutput::ChooseColorHalf { colors, .. } => {
                                                    colors.contains(&mt)
                                                }
                                                ManaOutput::Counted {
                                                    mana_type: None, ..
                                                }
                                                | ManaOutput::Dynamic(_)
                                                | ManaOutput::SpecialColor(_) => {
                                                    mt != ManaType::Colourless
                                                }
                                                _ => false,
                                            }
                                        })
                                    })
                                })
                        })
                        .or_else(|| {
                            if want_mt.is_some() && has_activated_mana {
                                None
                            } else {
                                mana_abilities.into_iter().next()
                            }
                        })
                } else {
                    mana_abilities.into_iter().next()
                };
                let Some(ability) = ability_opt else {
                    // CR 605.1a / 605.3b: Activated abilities that could add mana, have no
                    // targets, and aren't loyalty abilities (e.g. Chromatic Sphere, or
                    // granted abilities like Quicksilver Elemental copying Vivi Ornitier)
                    // are mana abilities and resolve immediately.
                    if let Some(act_mana) = view
                        .printed_text
                        .activated
                        .iter()
                        .find(|ab| {
                            view.abilities.activated.contains(&ab.id) && ab.is_mana_ability(false)
                        })
                        .cloned()
                    {
                        let pay_opt = if act_mana.mana_cost == ManaCost::free() {
                            None
                        } else {
                            Some(self.build_mana_payment(actor, &act_mana.mana_cost)?)
                        };
                        let cmd = GameCommand::ActivateUntargetedAbility {
                            source: src_id,
                            ability: act_mana.id,
                            payment: pay_opt,
                        };
                        self.try_advance(actor, cmd)?;
                    } else {
                        let want_instance = hint._ability.as_deref().and_then(|a| {
                            a.rsplit_once("instance-")
                                .and_then(|(_, n)| n.parse::<usize>().ok())
                        });
                        let granted_mana: Vec<_> = view
                            .granted_activated
                            .iter()
                            .filter(|(_, gab)| gab.is_mana_ability(false))
                            .collect();
                        let (&effect_key, granted_ab) = want_instance
                            .and_then(|n| n.checked_sub(1).and_then(|i| granted_mana.get(i)))
                            .or_else(|| granted_mana.first())
                            .copied()
                            .ok_or_else(|| format!("'{src}' has no mana ability"))?;
                        let pay_opt = if granted_ab.mana_cost == ManaCost::free() {
                            None
                        } else {
                            Some(self.build_mana_payment(actor, &granted_ab.mana_cost)?)
                        };
                        let cmd = GameCommand::ActivateGranted {
                            source: src_id,
                            effect: effect_key,
                            target: None,
                            payment: pay_opt,
                        };
                        self.try_advance(actor, cmd)?;
                    }
                    self.last_choice_accepted = Some(actor);
                    while matches!(
                        self.game.pending_decision().map(|d| d.frame()),
                        Some(
                            RuleFrame::ManaColor(_)
                                | RuleFrame::ResolutionManaColor(_)
                                | RuleFrame::PromptChoice(_)
                        )
                    ) {
                        self.handle_pending_decision(Some(&hint))?;
                    }
                    self.last_step_hint = Some(hint.clone());
                    return Ok(());
                };
                let mut sac_objs = Vec::new();
                if let Some(tgt_alias) = &hint.target
                    && let Ok(obj) = self.object_of(tgt_alias)
                    && view.mana_output(ability).is_some_and(|out| {
                        let mut cur = out.as_ref();
                        while let ManaOutput::Modified { modifier, output } = cur {
                            if matches!(
                                modifier,
                                spellwake_engine::mana::ManaOutputModifier::TapControlledPermanents { .. }
                            ) {
                                return true;
                            }
                            cur = output.as_ref();
                        }
                        false
                    })
                {
                    sac_objs.push(obj.id());
                }
                if let Some(sac_alias) = &hint.sacrifice
                    && let Ok(obj) = self.object_of(sac_alias)
                {
                    let is_self_source_sac = view.mana_output(ability).is_some_and(|out| {
                        let mut cur = out.as_ref();
                        while let ManaOutput::Modified { modifier, output } = cur {
                            if matches!(
                                modifier,
                                spellwake_engine::mana::ManaOutputModifier::Sacrifice(
                                    spellwake_engine::mana::ManaSacrificeCost::Source { .. }
                                )
                            ) {
                                return true;
                            }
                            cur = output.as_ref();
                        }
                        false
                    });
                    if obj.id() != src_id || !is_self_source_sac {
                        sac_objs.push(obj.id());
                    }
                }
                if sac_objs.is_empty()
                    && let Some(output) = view.mana_output(ability)
                {
                    let mut cur = output.as_ref();
                    while let ManaOutput::Modified {
                        modifier,
                        output: inner,
                    } = cur
                    {
                        match modifier {
                            spellwake_engine::mana::ManaOutputModifier::TapControlledPermanents {
                                filter,
                                count,
                                ..
                            } => {
                                let cards = self.game.execution().window().cards();
                                let mut candidates: Vec<ObjectId> = eval
                                    .objects
                                    .values()
                                    .filter(|o| {
                                        o.zone == ObjectZone::Battlefield
                                            && o.controller == Some(actor)
                                            && cards.get(o.object).and_then(GameObject::tapped)
                                                == Some(false)
                                            && self.game.execution().object_matches_filter_preview(
                                                **filter,
                                                o.object,
                                                actor,
                                                Some(src_id),
                                            )
                                    })
                                    .map(|o| o.object)
                                    .collect();
                                candidates.sort();
                                sac_objs.extend(candidates.into_iter().take(usize::from(*count)));
                                break;
                            }
                            spellwake_engine::mana::ManaOutputModifier::TapControlledArtifact => {
                                let cards = self.game.execution().window().cards();
                                if let Some(oid) = eval
                                    .objects
                                    .values()
                                    .filter(|o| {
                                        o.zone == ObjectZone::Battlefield
                                            && o.controller == Some(actor)
                                            && o.has_type(CardType::Artifact)
                                            && cards.get(o.object).and_then(GameObject::tapped)
                                                == Some(false)
                                    })
                                    .map(|o| o.object)
                                    .min()
                                {
                                    sac_objs.push(oid);
                                }
                                break;
                            }
                            _ => cur = inner.as_ref(),
                        }
                    }
                }
                let mut pay_mana_cost: Option<ManaCost> = None;
                if let Some(output) = view.mana_output(ability) {
                    let mut cur = output.as_ref();
                    while let ManaOutput::Modified {
                        modifier,
                        output: inner,
                    } = cur
                    {
                        if let spellwake_engine::mana::ManaOutputModifier::PayMana(mc) = modifier {
                            pay_mana_cost = Some(mc.clone());
                        }
                        cur = inner.as_ref();
                    }
                }
                let cmd = if !sac_objs.is_empty() {
                    GameCommand::ActivateManaWithCostObjects {
                        source: src_id,
                        ability,
                        objects: sac_objs,
                    }
                } else if let Some(mc) = pay_mana_cost {
                    let payment = self.build_mana_payment(actor, &mc)?;
                    GameCommand::ActivateManaWithPayment {
                        source: src_id,
                        ability,
                        payment,
                    }
                } else {
                    GameCommand::ActivateMana {
                        source: src_id,
                        ability,
                    }
                };
                self.try_advance(actor, cmd)?;
                self.last_choice_accepted = Some(actor);
                while self.game.pending_decision().is_some()
                    && matches!(
                        self.game.pending_decision().map(|d| d.frame()),
                        Some(
                            RuleFrame::ManaColor(_)
                                | RuleFrame::ZoneReplacement(_)
                                | RuleFrame::ReplacementChooser(_)
                                | RuleFrame::PromptChoice(_)
                                | RuleFrame::OptionalEffect(_)
                        )
                    )
                {
                    self.handle_pending_decision(Some(&hint))?;
                }
                // If the step description explicitly lists multiple controlled permanents tapped
                // for mana in a single step (e.g. "taps Tellah, Mirrorwing Dragon, and Grizzly Bears"),
                // activate the additional named untapped mana sources as well.
                let desc_low_mana = desc.to_ascii_lowercase();
                if desc_low_mana.contains(" taps ") && desc_low_mana.contains(" and ") {
                    let extra_ids: Vec<ObjectId> = {
                        let eval2 = self
                            .game
                            .execution()
                            .evaluated_characteristics()
                            .map_err(|e| format!("eval failed: {e:?}"))?;
                        let cards2 = self.game.execution().window().cards();
                        let mut out = Vec::new();
                        for (oid, v) in &eval2.objects {
                            if *oid == src_id
                                || v.zone != ObjectZone::Battlefield
                                || v.controller != Some(actor)
                                || cards2.get(*oid).and_then(GameObject::tapped) != Some(false)
                            {
                                continue;
                            }
                            let has_mana = !v.abilities.mana.is_empty()
                                || !v.intrinsic_mana.is_empty()
                                || !v.granted_any_color_mana.is_empty()
                                || !v.granted_fixed_mana.is_empty()
                                || !v.inherited_mana.is_empty();
                            if !has_mana {
                                continue;
                            }
                            let alias_opt = self.alias_of_object(*oid);
                            if alias_opt
                                .as_deref()
                                .is_some_and(|a| self.excluded_multi_tap_aliases.contains(a))
                            {
                                continue;
                            }
                            let matched_name =
                                v.current_names.iter().any(|n| {
                                    desc_low_mana.contains(&n.as_str().to_ascii_lowercase())
                                }) || alias_opt.is_some_and(|a| {
                                    desc_low_mana.contains(&a.to_ascii_lowercase())
                                });
                            if matched_name {
                                out.push(*oid);
                            }
                        }
                        out.sort();
                        out
                    };
                    for extra_oid in extra_ids {
                        let extra_ab = {
                            let eval2 = self
                                .game
                                .execution()
                                .evaluated_characteristics()
                                .map_err(|e| format!("eval failed: {e:?}"))?;
                            let Some(v) = eval2.get(extra_oid) else {
                                continue;
                            };
                            let Some(ab) = v.mana_abilities().into_iter().next() else {
                                continue;
                            };
                            ab
                        };
                        if self
                            .try_advance(
                                actor,
                                GameCommand::ActivateMana {
                                    source: extra_oid,
                                    ability: extra_ab,
                                },
                            )
                            .is_ok()
                        {
                            while self.game.pending_decision().is_some()
                                && matches!(
                                    self.game.pending_decision().map(|d| d.frame()),
                                    Some(RuleFrame::ManaColor(_))
                                )
                            {
                                self.handle_pending_decision(Some(&hint))?;
                            }
                        }
                    }
                }
                // CR 601.2g-h: If this `activate-mana-ability` ran `during_cast` and the next
                // step does not continue activating mana abilities for the same cast, finish
                // paying the open `CastRecovery` frame now.
                if let Some(during_alias) = action.get("during_cast").and_then(Value::as_str)
                    && self.next_step_during_cast.as_deref() != Some(during_alias)
                    && !self.next_step_finishes_or_continues_cast
                    && matches!(
                        self.game.pending_decision().map(|d| d.frame()),
                        Some(RuleFrame::CastRecovery(_))
                    )
                {
                    let pool_before = if let Some(pending) = self.game.pending_decision()
                        && let RuleFrame::CastRecovery(frame) = pending.frame()
                    {
                        (frame.caster(), self.mana_pool_snapshot(frame.caster()))
                    } else {
                        (actor, self.mana_pool_snapshot(actor))
                    };
                    self.finish_cast_recovery(actor, false)?;
                    self.debit_initial_mana_budget(pool_before.0, &pool_before.1);
                }
            }
            "activate-ability" | "attempt-illegal-activation" => {
                let actor = self.seat_of(actor_str)?;
                let src = action
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("{kind} missing source"))?;
                if kind == "attempt-illegal-activation" && self.game.outcome().is_some() {
                    self.last_action_rejected = Some("GameEnded".to_owned());
                    return Ok(());
                }
                let game_snapshot_before_illegal = if kind == "attempt-illegal-activation" {
                    Some(self.game.clone())
                } else {
                    None
                };
                let ab_pre = action
                    .get("ability")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if kind == "attempt-illegal-activation"
                    && (ab_pre.contains("morph-turn-face-up")
                        || ab_pre.contains("turn-face-up")
                        || ab_pre.contains("disguise-turn-face-up"))
                {
                    let _ = self.pass_until_actor_has_priority(actor);
                    let src_id = self.object_of(src)?.id();
                    let pay = self
                        .game
                        .execution()
                        .face_up_preview(src_id)
                        .ok()
                        .flatten()
                        .and_then(|p| {
                            p.printed_text
                                .face_up_abilities
                                .first()
                                .map(|a| a.cost().clone())
                        })
                        .and_then(|c| self.build_mana_payment(actor, &c).ok());
                    let res = self.try_advance(
                        actor,
                        GameCommand::TurnFaceUp {
                            permanent: src_id,
                            ability: 0,
                            payment: pay,
                            selected_objects: vec![],
                        },
                    );
                    if let Err(err) = res {
                        self.last_action_rejected = Some(err);
                        if let Some(snap) = game_snapshot_before_illegal {
                            self.game = snap;
                        }
                        return Ok(());
                    }
                    return Err(format!(
                        "attempt-illegal-activation on '{src}' unexpectedly succeeded"
                    ));
                }
                if kind == "attempt-illegal-activation"
                    && (ab_pre.contains("companion-put-into-hand")
                        || ab_pre.contains("companion_put_into_hand"))
                {
                    let _ = self.pass_until_actor_has_priority(actor);
                    let src_id = self.object_of(src)?.id();
                    let cost = ManaCost::generic(3.into());
                    let pay = self.build_mana_payment(actor, &cost).ok();
                    let res = self.try_advance(
                        actor,
                        GameCommand::CompanionPutIntoHand {
                            card: src_id,
                            payment: pay,
                        },
                    );
                    if let Err(err) = res {
                        self.last_action_rejected = Some(err);
                        if let Some(snap) = game_snapshot_before_illegal {
                            self.game = snap;
                        }
                        return Ok(());
                    }
                    return Err(format!(
                        "attempt-illegal-activation on '{src}' unexpectedly succeeded"
                    ));
                }
                let mut opened_during_cast_here = false;
                let desc_low_pre = desc.to_ascii_lowercase();
                if kind == "attempt-illegal-activation" && desc_low_pre.contains("mid-resolution") {
                    // Advance until the top spell/ability begins resolving and opens a mid-resolution
                    // decision window (CR 117.2e: no player has priority during resolution).
                    for _ in 0..32 {
                        if self.game.pending_decision().is_some()
                            || self.game.execution().window().entries().is_empty()
                        {
                            break;
                        }
                        if self.pass_priority().is_err() {
                            break;
                        }
                    }
                } else if kind == "attempt-illegal-activation"
                    && let Some(during_alias) = action.get("during_cast").and_then(Value::as_str)
                    && !matches!(
                        self.game.pending_decision().map(|d| d.frame()),
                        Some(RuleFrame::CastRecovery(_))
                    )
                {
                    let cast_action = serde_json::json!({
                        "kind": "cast-spell",
                        "actor": actor_str,
                        "source": during_alias,
                        "description": desc,
                    });
                    if self
                        .open_phased_cast_for_alias(actor, during_alias, &cast_action, Vec::new())
                        .is_ok()
                    {
                        opened_during_cast_here = true;
                    }
                } else if kind != "attempt-illegal-activation" {
                    self.pass_until_actor_has_priority(actor)?;
                    self.restore_initial_mana_if_emptied(actor);
                } else if !matches!(
                    self.game.pending_decision().map(|d| d.frame()),
                    Some(RuleFrame::CastRecovery(_))
                ) {
                    let _ = self.pass_until_actor_has_priority(actor);
                }
                let (src_id, src_zone) = {
                    let obj = self.object_of(src)?;
                    (obj.id(), obj.zone())
                };
                let prog_opt = self
                    .aliases
                    .get(src)
                    .and_then(|card_id| self.programs.get(card_id))
                    .cloned();
                let ab_hint = action.get("ability").and_then(Value::as_str).unwrap_or("");
                let ab_hint_low = ab_hint.to_ascii_lowercase();
                let desc_low = desc.to_ascii_lowercase();
                let chosen_x = action
                    .get("x")
                    .or_else(|| action.get("x_value"))
                    .and_then(Value::as_i64)
                    .or_else(|| parse_x_from_text(desc));
                let mut target_opt = match action.get("target").and_then(Value::as_str) {
                    Some(t) => Some(self.resolve_target(t)?),
                    None => None,
                };
                let in_hand = matches!(src_zone, ObjectZone::Hand(_));

                // Inspect live evaluated abilities (text-swapped/copied printed abilities + granted abilities).
                let eval_view = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .ok()
                    .and_then(|ev| ev.get(src_id).cloned());
                let empty_tables = spellwake_engine::program::ActivationTables::default();
                let live_printed_activated: Vec<spellwake_engine::activated::ActivatedAbility> =
                    if in_hand {
                        prog_opt
                            .as_ref()
                            .map(|p| p.activated.clone())
                            .unwrap_or_default()
                    } else if let Some(ref view) = eval_view {
                        view.printed_text
                            .activated
                            .iter()
                            .filter(|ab| view.abilities.activated.contains(&ab.id))
                            .cloned()
                            .collect()
                    } else {
                        prog_opt
                            .as_ref()
                            .map(|p| p.activated.clone())
                            .unwrap_or_default()
                    };
                let fallback_tables = prog_opt
                    .as_ref()
                    .map(|p| &p.activation_tables)
                    .unwrap_or(&empty_tables);
                let live_loyalty_costs = eval_view
                    .as_ref()
                    .map(|v| &v.printed_text.activation_tables.loyalty_costs)
                    .unwrap_or(&fallback_tables.loyalty_costs);
                let live_extra_costs_map = eval_view
                    .as_ref()
                    .map(|v| &v.printed_text.activation_tables.extra_costs)
                    .unwrap_or(&fallback_tables.extra_costs);
                let live_restrictions = eval_view
                    .as_ref()
                    .map(|v| &v.printed_text.activation_tables.restrictions)
                    .unwrap_or(&fallback_tables.restrictions);
                let live_x_syms_map = eval_view
                    .as_ref()
                    .map(|v| &v.printed_text.activation_tables.x_mana_symbols)
                    .unwrap_or(&fallback_tables.x_mana_symbols);
                let live_modes_map = eval_view
                    .as_ref()
                    .map(|v| &v.printed_text.activation_tables.modes)
                    .unwrap_or(&fallback_tables.modes);

                // Check granted activated abilities (e.g. Wandering Fumarole, Urza's Saga Construct,
                // Manascape Refractor Station, Koh / Agatha's Soul Cauldron, Teferi's Talent loyalty,
                // Hazel's Brewmaster Food) when printed abilities don't match target shape, tap state,
                // loyalty cost, station hint, instance ordinal, or affordability.
                let want_loyalty_field: Option<i32> = action.get("loyalty").and_then(|v| {
                    v.as_i64()
                        .and_then(|n| i32::try_from(n).ok())
                        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<i32>().ok()))
                });
                let want_granted_instance: Option<usize> = ab_hint_low
                    .rsplit_once("instance-")
                    .and_then(|(_, n)| n.parse::<usize>().ok());
                let src_is_tapped = self
                    .game
                    .execution()
                    .window()
                    .cards()
                    .get(src_id)
                    .and_then(GameObject::tapped)
                    == Some(true);
                let printed_matches_target_shape = live_printed_activated.iter().any(|ab| {
                    let wants_target = *ab.body.target != BodyTarget::None;
                    let tap_ok = !src_is_tapped
                        || !matches!(ab.source_cost, SourceCost::Tap | SourceCost::TapSacrifice);
                    let loyalty_ok = want_loyalty_field.is_none_or(|wl| {
                        live_loyalty_costs.get(&ab.id).is_some_and(|&lc| lc == wl)
                    });
                    wants_target == target_opt.is_some()
                        && tap_ok
                        && loyalty_ok
                        && (kind == "attempt-illegal-activation"
                            || self.build_mana_payment(actor, &ab.mana_cost).is_ok())
                });
                let prefer_granted = !in_hand
                    && eval_view
                        .as_ref()
                        .is_some_and(|v| !v.granted_activated.is_empty())
                    && (live_printed_activated.is_empty()
                        || want_granted_instance.is_some()
                        || ab_hint_low.contains("switch")
                        || ab_hint_low.contains("construct")
                        || desc_low.contains("{0}")
                        || !printed_matches_target_shape);
                if prefer_granted
                    && let Some(ref view) = eval_view
                    && let Some((&effect_key, granted_ab)) = want_granted_instance
                        .and_then(|n| {
                            n.checked_sub(1)
                                .and_then(|i| view.granted_activated.iter().nth(i))
                        })
                        .or_else(|| {
                            want_loyalty_field.and_then(|wl| {
                                view.granted_activated.iter().find(|(ek, _)| {
                                    view.inherited_activation_terms
                                        .get(*ek)
                                        .and_then(|t| t.loyalty)
                                        .is_some_and(|lc| lc == wl)
                                })
                            })
                        })
                        .or_else(|| {
                            view.granted_activated.iter().find(|(_, gab)| {
                                let wants_target = *gab.body.target != BodyTarget::None;
                                let tap_ok = !src_is_tapped
                                    || !matches!(
                                        gab.source_cost,
                                        SourceCost::Tap | SourceCost::TapSacrifice
                                    );
                                let station_ok = !(ab_hint_low.contains("station")
                                    || desc_low.contains("station"))
                                    || matches!(
                                        gab.source_cost,
                                        SourceCost::Power {
                                            kind: PowerAbility::Station,
                                            ..
                                        }
                                    );
                                wants_target == target_opt.is_some()
                                    && tap_ok
                                    && station_ok
                                    && self.build_mana_payment(actor, &gab.mana_cost).is_ok()
                            })
                        })
                        .or_else(|| {
                            view.granted_activated.iter().find(|(_, gab)| {
                                (*gab.body.target != BodyTarget::None) == target_opt.is_some()
                            })
                        })
                        .or_else(|| {
                            if kind == "attempt-illegal-activation" {
                                None
                            } else {
                                view.granted_activated.iter().next()
                            }
                        })
                {
                    if kind != "attempt-illegal-activation" {
                        self.auto_tap_mana_sources_if_needed(actor, &granted_ab.mana_cost);
                    }
                    let pool_before = self.mana_pool_snapshot(actor);
                    let pay_opt = match self.build_mana_payment(actor, &granted_ab.mana_cost) {
                        Ok(p) => {
                            if p.spend.is_empty() {
                                None
                            } else {
                                Some(p)
                            }
                        }
                        Err(e) => {
                            if kind == "attempt-illegal-activation" {
                                if opened_during_cast_here
                                    && let Some(pending) = self.game.pending_decision().cloned()
                                    && matches!(pending.frame(), RuleFrame::CastRecovery(_))
                                {
                                    let _ = self.try_advance(
                                        pending.chooser(),
                                        GameCommand::Reply {
                                            decision: pending.id(),
                                            choice: DecisionReply::CastRecovery(
                                                CastRecoveryChoice::Abandon,
                                            ),
                                        },
                                    );
                                }
                                self.last_action_rejected = Some(e);
                                return Ok(());
                            }
                            // Support reduced or color-washed granted abilities (e.g. Quicksilver
                            // Elemental's gained Power-up reduced to {R} and paid with {U}):
                            // spend exact required total or available pool amount.
                            let req_total: i64 =
                                granted_ab.mana_cost.required.values().map(ri_i64).sum();
                            let pool_total: i64 = pool_before.values().sum();
                            let probe_amt = req_total.max(1).min(pool_total);
                            let as_generic = ManaCost {
                                generic: probe_amt.into(),
                                required: BTreeMap::new(),
                            };
                            if probe_amt > 0
                                && let Ok(p) = self.build_mana_payment(actor, &as_generic)
                            {
                                Some(p)
                            } else {
                                return Err(e);
                            }
                        }
                    };
                    let granted_target = if *granted_ab.body.target == BodyTarget::None {
                        None
                    } else {
                        target_opt
                    };
                    let cmd = match granted_ab.source_cost {
                        SourceCost::Power {
                            kind: pkind,
                            minimum,
                        } => {
                            let creatures = self.pick_power_contributors(
                                actor,
                                src_id,
                                pkind == PowerAbility::Station,
                                Some(minimum as i64),
                                &hint,
                                &desc_low,
                            )?;
                            GameCommand::ActivateWithRestrictedMana {
                                source: src_id,
                                ability: granted_ab.id,
                                granting_effect: Some(effect_key),
                                origin: ActivationOrigin::Contributors(creatures),
                                chosen_x: chosen_x.map(RulesInteger::from),
                                payment: pay_opt,
                                restricted_mana: Vec::new(),
                            }
                        }
                        _ => {
                            let sac_objs: Vec<ObjectId> = hint
                                .sacrifice
                                .as_deref()
                                .and_then(|al| self.object_of(al).ok().map(GameObject::id))
                                .into_iter()
                                .collect();
                            if !sac_objs.is_empty() {
                                GameCommand::ActivateWithCostObjects {
                                    source: src_id,
                                    ability: granted_ab.id,
                                    granting_effect: Some(effect_key),
                                    target: granted_target,
                                    objects: sac_objs,
                                    payment: pay_opt,
                                }
                            } else {
                                GameCommand::ActivateGranted {
                                    source: src_id,
                                    effect: effect_key,
                                    target: granted_target,
                                    payment: pay_opt,
                                }
                            }
                        }
                    };
                    let res = self.try_advance(actor, cmd);
                    if kind == "attempt-illegal-activation" {
                        match res {
                            Err(e) => self.last_action_rejected = Some(e),
                            Ok(()) => {
                                return Err(format!(
                                    "attempt-illegal-activation on '{src}' unexpectedly succeeded"
                                ));
                            }
                        }
                    } else {
                        res?;
                        self.debit_initial_mana_budget(actor, &pool_before);
                        self.last_step_hint = Some(hint.clone());
                    }
                    return Ok(());
                }

                // For `attempt-illegal-activation` when the permanent has no activated abilities
                // (e.g. Lion's Eye Diamond / Exotic Orchard mana abilities, or Bears with no abilities):
                if kind == "attempt-illegal-activation" && live_printed_activated.is_empty() {
                    if prog_opt.as_ref().is_none_or(|p| p.activated.is_empty())
                        && target_opt.is_none()
                        && let Some(ref view) = eval_view
                        && let Some(mana_ab) = view.mana_abilities().into_iter().next()
                    {
                        let game_snapshot = game_snapshot_before_illegal
                            .clone()
                            .unwrap_or_else(|| self.game.clone());
                        let pool_before_mana = self.mana_pool_snapshot(actor);
                        let res = self.try_advance(
                            actor,
                            GameCommand::ActivateMana {
                                source: src_id,
                                ability: mana_ab,
                            },
                        );
                        match res {
                            Err(e) => {
                                self.game = game_snapshot;
                                if opened_during_cast_here
                                    && let Some(pending) = self.game.pending_decision().cloned()
                                    && matches!(pending.frame(), RuleFrame::CastRecovery(_))
                                {
                                    let _ = self.try_advance(
                                        pending.chooser(),
                                        GameCommand::Reply {
                                            decision: pending.id(),
                                            choice: DecisionReply::CastRecovery(
                                                CastRecoveryChoice::Abandon,
                                            ),
                                        },
                                    );
                                }
                                self.last_action_rejected = Some(e);
                                return Ok(());
                            }
                            Ok(()) => {
                                // Check if mana activation opened a color-choice prompt that excludes the attempted color.
                                if let Some(pending) = self.game.pending_decision().cloned()
                                    && let RuleFrame::ManaColor(frame) = pending.frame()
                                {
                                    let want_color = [
                                        ("white", "{w}", ManaType::White),
                                        ("blue", "{u}", ManaType::Blue),
                                        ("black", "{b}", ManaType::Black),
                                        ("red", "{r}", ManaType::Red),
                                        ("green", "{g}", ManaType::Green),
                                    ]
                                    .into_iter()
                                    .find(|(w, sym, _)| {
                                        desc_low.contains(w)
                                            || desc_low.contains(sym)
                                            || ab_hint_low.contains(w)
                                    })
                                    .map(|(_, _, mt)| mt);
                                    if let Some(mt) = want_color
                                        && !frame.colors().contains(&mt)
                                    {
                                        let probe = self.try_advance(
                                            pending.chooser(),
                                            GameCommand::Reply {
                                                decision: pending.id(),
                                                choice: DecisionReply::ManaColor(mt),
                                            },
                                        );
                                        if let Err(e) = probe {
                                            self.game = game_snapshot;
                                            self.last_action_rejected = Some(e);
                                            return Ok(());
                                        }
                                    }
                                } else if self.game.pending_decision().is_none()
                                    && self.mana_pool_snapshot(actor) == pool_before_mana
                                {
                                    self.game = game_snapshot;
                                    self.last_action_rejected =
                                        Some("mana ability produced no mana".to_owned());
                                    return Ok(());
                                }
                                return Err(format!(
                                    "attempt-illegal-activation on '{src}' unexpectedly succeeded"
                                ));
                            }
                        }
                    }
                    self.last_action_rejected = Some(format!("no activated abilities on '{src}'"));
                    return Ok(());
                }

                let chosen_ab = if let Some(loy_str) = ab_hint.strip_prefix("loyalty:") {
                    let want: i32 = loy_str
                        .replace('\u{2212}', "-")
                        .parse()
                        .map_err(|_| format!("invalid loyalty hint '{ab_hint}'"))?;
                    live_printed_activated
                        .iter()
                        .find(|ab| live_loyalty_costs.get(&ab.id) == Some(&want))
                        .ok_or_else(|| format!("no loyalty {want} ability on '{src}'"))?
                } else if let Some(want) = parse_loyalty_slug(&ab_hint_low) {
                    live_printed_activated
                        .iter()
                        .find(|ab| live_loyalty_costs.get(&ab.id) == Some(&want))
                        .ok_or_else(|| format!("no loyalty {want} ability on '{src}'"))?
                } else if (ab_hint_low.contains("win")
                    || desc_low.contains("win the game")
                    || desc_low.contains("instant-win")
                    || desc_low.contains("third ability"))
                    && let Some(win_ab) = live_printed_activated.iter().find(|ab| {
                        ab.body.instructions.iter().any(|ins| {
                            matches!(
                                ins,
                                Instruction::MutatePlayer(spec)
                                    if matches!(
                                        spec.op,
                                        spellwake_engine::toolbox::PlayerMutation::GameOutcome(
                                            spellwake_engine::toolbox::PlayerGameOutcome::Win
                                        )
                                    )
                            )
                        })
                    })
                {
                    win_ab
                } else if in_hand
                    || ab_hint_low.contains("cycl")
                    || desc_low.contains("cycling")
                    || desc_low.contains("cycles ")
                {
                    live_printed_activated
                        .iter()
                        .find(|ab| {
                            matches!(
                                ab.source_cost,
                                SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling)
                            )
                        })
                        .or_else(|| {
                            live_printed_activated
                                .iter()
                                .find(|ab| matches!(ab.source_cost, SourceCost::HandDiscardSelf(_)))
                        })
                        .or_else(|| live_printed_activated.first())
                        .ok_or_else(|| format!("no hand/cycling ability on '{src}'"))?
                } else if ab_hint_low.contains("station") || desc_low.contains("station") {
                    live_printed_activated
                        .iter()
                        .find(|ab| {
                            matches!(
                                ab.source_cost,
                                SourceCost::Power {
                                    kind: PowerAbility::Station,
                                    ..
                                }
                            )
                        })
                        .or_else(|| live_printed_activated.first())
                        .ok_or_else(|| format!("no station ability on '{src}'"))?
                } else if live_printed_activated.len() == 1 {
                    &live_printed_activated[0]
                } else if ab_hint_low.contains("play") && live_printed_activated.len() >= 2 {
                    live_printed_activated
                        .iter()
                        .find(|ab| {
                            ab.body
                                .instructions
                                .iter()
                                .any(|ins| matches!(ins, Instruction::ApplyContinuous(_)))
                        })
                        .or_else(|| live_printed_activated.get(1))
                        .ok_or_else(|| format!("no play ability on '{src}'"))?
                } else if ab_hint_low.contains("switch") || desc_low.contains("{0}") {
                    live_printed_activated
                        .iter()
                        .find(|ab| {
                            ab.mana_cost.generic == RulesInteger::from(0)
                                && ab.mana_cost.required.is_empty()
                        })
                        .or_else(|| live_printed_activated.first())
                        .ok_or_else(|| format!("no activated abilities on '{src}'"))?
                } else {
                    // Score printed activated abilities by target legality, semantic alignment
                    // with ability hint / description, and affordability (e.g. Leonardo da Vinci's
                    // discard-exile-token-copy vs pump; Lithoform Engine's copy-permanent-spell vs
                    // copy-ability; Halo Fountain's untap-one vs untap-two vs win; Class levels).
                    live_printed_activated
                        .iter()
                        .enumerate()
                        .max_by_key(|(idx, ab)| {
                            let mut score: i32 = 0;
                            let wants_target = *ab.body.target != BodyTarget::None;
                            if wants_target == target_opt.is_some() {
                                score += 20;
                            }
                            if let Some(tr) = target_opt {
                                if self.target_matches_body_target(actor, tr, &ab.body.target) {
                                    score += 60;
                                } else {
                                    score -= 60;
                                }
                            }
                            if kind != "attempt-illegal-activation"
                                && self.build_mana_payment(actor, &ab.mana_cost).is_ok()
                            {
                                score += 100;
                            }
                            fn is_sorcery_restriction(
                                r: &spellwake_engine::activated::ActivationRestriction,
                            ) -> bool {
                                match r {
                                    spellwake_engine::activated::ActivationRestriction::Sorcery => {
                                        true
                                    }
                                    spellwake_engine::activated::ActivationRestriction::All(
                                        items,
                                    ) => items.iter().any(is_sorcery_restriction),
                                    _ => false,
                                }
                            }
                            let is_equip = ab.body.instructions.iter().any(|op| {
                                matches!(
                                    op,
                                    Instruction::MutateObject(spec)
                                        if matches!(
                                            spec.op,
                                            spellwake_engine::toolbox::ObjectMutation::Attach(
                                                spellwake_engine::toolbox::AttachOp::ToObject {
                                                    ability: Some(
                                                        spellwake_engine::attachment::AttachAbility::Equip
                                                    ),
                                                    ..
                                                }
                                            )
                                        )
                                )
                            });
                            let sorcery_only = is_equip
                                || live_restrictions
                                    .get(&ab.id)
                                    .is_some_and(is_sorcery_restriction);
                            let stack_nonempty =
                                !self.game.execution().window().entries().is_empty();
                            if stack_nonempty
                                && !sorcery_only
                                && kind != "attempt-illegal-activation"
                            {
                                score += 40;
                            }
                            let combined = format!("{ab_hint_low} {desc_low}");
                            if combined.contains("attach") && !sorcery_only {
                                score += 20;
                            }
                            let has_draw = ab
                                .body
                                .instructions
                                .iter()
                                .any(|i| matches!(i, Instruction::DrawCards(_)));
                            let has_copy_tok = ab
                                .body
                                .instructions
                                .iter()
                                .any(|i| matches!(i, Instruction::CreateTokens { .. }));
                            let has_stack_copy = ab
                                .body
                                .instructions
                                .iter()
                                .any(|i| matches!(i, Instruction::StackOp(_)));
                            let has_win = ab.body.instructions.iter().any(|i| {
                                matches!(
                                    i,
                                    Instruction::MutatePlayer(spec)
                                        if matches!(
                                            spec.op,
                                            spellwake_engine::toolbox::PlayerMutation::GameOutcome(
                                                spellwake_engine::toolbox::PlayerGameOutcome::Win
                                            )
                                        )
                                )
                            });
                            if has_win && !combined.contains("win") {
                                score -= 80;
                            }
                            if has_draw && combined.contains("draw") {
                                score += 30;
                            }
                            if has_copy_tok
                                && (combined.contains("thopter")
                                    || combined.contains("citizen")
                                    || combined.contains("token")
                                    || combined.contains("copy"))
                            {
                                score += 30;
                            }
                            if has_stack_copy && combined.contains("copy") {
                                score += 25;
                            }
                            if let Some(ecs) = live_extra_costs_map.get(&ab.id) {
                                for ec in ecs {
                                    if let ExtraActivationCost::UntapPermanent { count, .. } = ec {
                                        let c = count.get();
                                        if (c == 1 && ab_hint_low.contains("untap-one"))
                                            || (c == 2 && ab_hint_low.contains("untap-two"))
                                            || (c == 15 && ab_hint_low.contains("untap-fifteen"))
                                        {
                                            score += 120;
                                        }
                                    }
                                }
                            }
                            if ab_hint_low.contains("level-2")
                                || ab_hint_low.contains("level 2")
                                || desc_low.contains("level 2 ability")
                            {
                                if *idx == 0 {
                                    score += 120;
                                }
                            } else if (ab_hint_low.contains("level-3")
                                || ab_hint_low.contains("level 3")
                                || desc_low.contains("level 3 ability"))
                                && *idx == 1
                            {
                                score += 120;
                            }
                            let ordinal_match = ((desc_low.contains("first ability")
                                || ab_hint_low.contains("first ability"))
                                && *idx == 0)
                                || ((desc_low.contains("second ability")
                                    || ab_hint_low.contains("second ability"))
                                    && *idx == 1)
                                || ((desc_low.contains("third ability")
                                    || ab_hint_low.contains("third ability"))
                                    && *idx == 2);
                            if ordinal_match {
                                score += 120;
                            }
                            if ab.source_cost == SourceCost::Tap
                                && (combined.contains("{t}") || combined.contains("taps "))
                            {
                                score += 15;
                            }
                            // Match explicit generic cost mentions like "{4}" vs "{2}" vs "{3}".
                            let gen_n = ri_i64(&ab.mana_cost.generic);
                            if gen_n > 0 && combined.contains(&format!("{{{gen_n}}}")) {
                                score += 25;
                            }
                            (score, std::cmp::Reverse(*idx))
                        })
                        .map(|(_, ab)| ab)
                        .ok_or_else(|| format!("no activated abilities on '{src}'"))?
                };
                let mut eff_cost = if live_restrictions
                    .get(&chosen_ab.id)
                    .is_some_and(|r| r.has_power_up())
                {
                    self.game
                        .execution()
                        .power_up_mana_cost(src_id, &chosen_ab.mana_cost)
                } else {
                    self.game
                        .execution()
                        .effective_activated_ability_mana_cost(
                            src_id,
                            chosen_ab.id,
                            actor,
                            target_opt,
                        )
                        .unwrap_or_else(|| chosen_ab.mana_cost.clone())
                };
                if let Some(x) = chosen_x {
                    let x_syms = match chosen_ab.source_cost {
                        SourceCost::GenericX { symbols, .. } => i64::from(symbols.max(1)),
                        _ => i64::from(live_x_syms_map.get(&chosen_ab.id).copied().unwrap_or(0)),
                    };
                    if x_syms > 0 {
                        eff_cost.generic = eff_cost.generic.plus(&RulesInteger::from(x * x_syms));
                    }
                }
                if kind != "attempt-illegal-activation" {
                    // CR 601.2g/602.2b: If activating an ability with an UntapPermanent cost while
                    // no matching tapped permanent exists and a controlled land has a
                    // TapControlledPermanents mana ability (e.g. Holdout Settlement + Halo Fountain),
                    // activate that mana ability tapping the creature first.
                    let needs_tapped_creature_for_untap =
                        live_extra_costs_map.get(&chosen_ab.id).is_some_and(|ecs| {
                            ecs.iter()
                                .any(|ec| matches!(ec, ExtraActivationCost::UntapPermanent { .. }))
                        });
                    if needs_tapped_creature_for_untap
                        && self.build_mana_payment(actor, &eff_cost).is_err()
                        && let Ok(eval_pre) = self.game.execution().evaluated_characteristics()
                    {
                        let cards = self.game.execution().window().cards();
                        let has_tapped_creature = eval_pre.objects.values().any(|o| {
                            o.zone == ObjectZone::Battlefield
                                && o.controller == Some(actor)
                                && o.is_creature()
                                && cards.get(o.object).and_then(GameObject::tapped) == Some(true)
                        });
                        if !has_tapped_creature {
                            let tap_land = eval_pre.objects.values().find_map(|o| {
                                if o.zone != ObjectZone::Battlefield
                                    || o.controller != Some(actor)
                                    || cards.get(o.object).and_then(GameObject::tapped)
                                        == Some(true)
                                {
                                    return None;
                                }
                                o.mana_abilities().into_iter().find_map(|mref| {
                                    let out = o.mana_output(mref)?;
                                    let mut cur = out.as_ref();
                                    while let ManaOutput::Modified { modifier, output } = cur {
                                        if let spellwake_engine::mana::ManaOutputModifier::TapControlledPermanents {
                                            filter,
                                            ..
                                        } = modifier
                                            && self.game.execution().object_matches_filter_preview(
                                                **filter,
                                                src_id,
                                                actor,
                                                Some(o.object),
                                            )
                                        {
                                            return Some((o.object, mref));
                                        }
                                        cur = output.as_ref();
                                    }
                                    None
                                })
                            });
                            if let Some((land_id, mref)) = tap_land {
                                let _ = self.try_advance(
                                    actor,
                                    GameCommand::ActivateManaWithCostObjects {
                                        source: land_id,
                                        ability: mref,
                                        objects: vec![src_id],
                                    },
                                );
                                while matches!(
                                    self.game.pending_decision().map(|d| d.frame()),
                                    Some(RuleFrame::ManaColor(_))
                                ) {
                                    let _ = self.handle_pending_decision(Some(&hint));
                                }
                            }
                        }
                    }
                    if action.get("mana_abilities").is_none() {
                        self.auto_tap_mana_sources_if_needed(actor, &eff_cost);
                    }
                }
                let pool_before = self.mana_pool_snapshot(actor);
                let mut restricted_spend: Vec<spellwake_engine::mana::RestrictedManaSpend> =
                    Vec::new();
                let mut pay_opt = if action.get("mana_abilities").is_some() {
                    None
                } else {
                    match self.build_mana_payment(actor, &eff_cost) {
                        Ok(p) => {
                            if p.spend.is_empty() {
                                None
                            } else {
                                Some(p)
                            }
                        }
                        Err(e) => {
                            if kind == "attempt-illegal-activation" {
                                self.last_action_rejected = Some(e);
                                return Ok(());
                            }
                            return Err(e);
                        }
                    }
                };
                // Prefer spending eligible restricted mana first (e.g. Shang-Chi creature-ability
                // mana on Loki) so unrestricted mana remains available for spells / special actions.
                if let Some(ref p) = pay_opt {
                    let restricted_entries: Vec<(
                        ManaType,
                        spellwake_engine::mana::ManaRestriction,
                        i64,
                    )> = self
                        .game
                        .execution()
                        .restricted_mana()
                        .iter()
                        .filter(|((seat, _, _), amt)| *seat == actor && amt.is_positive())
                        .map(|((_, mt, r), amt)| (*mt, r.clone(), ri_i64(amt)))
                        .collect();
                    if !restricted_entries.is_empty() {
                        let is_creature_src = self
                            .game
                            .execution()
                            .evaluated_characteristics()
                            .ok()
                            .and_then(|ev| ev.get(src_id).map(|v| v.is_creature()))
                            .unwrap_or(false);
                        let is_artifact_src = self
                            .game
                            .execution()
                            .evaluated_characteristics()
                            .ok()
                            .and_then(|ev| ev.get(src_id).map(|v| v.has_type(CardType::Artifact)))
                            .unwrap_or(false);
                        for spend_unit in &p.spend {
                            let mut rem = ri_i64(&spend_unit.amount);
                            for (mt, r, avail) in &restricted_entries {
                                if rem <= 0 || *mt != spend_unit.mana_type {
                                    continue;
                                }
                                let eligible = matches!(
                                    r,
                                    spellwake_engine::mana::ManaRestriction::ActivatedAbility
                                        | spellwake_engine::mana::ManaRestriction::ArtifactSpellOrAnyAbility
                                        | spellwake_engine::mana::ManaRestriction::NotNonartifactSpell
                                ) || (is_creature_src
                                    && matches!(
                                        r,
                                        spellwake_engine::mana::ManaRestriction::CreatureSpellOrAbility
                                            | spellwake_engine::mana::ManaRestriction::CreatureAbility
                                    ))
                                    || (is_artifact_src
                                        && matches!(
                                            r,
                                            spellwake_engine::mana::ManaRestriction::ArtifactAbility
                                                | spellwake_engine::mana::ManaRestriction::ArtifactSpellOrAbility
                                        ));
                                if eligible {
                                    let take = rem.min(*avail);
                                    if take > 0 {
                                        restricted_spend.push(
                                            spellwake_engine::mana::RestrictedManaSpend {
                                                mana_type: *mt,
                                                restriction: r.clone(),
                                                amount: RulesInteger::from(take),
                                            },
                                        );
                                        rem -= take;
                                    }
                                }
                            }
                        }
                    }
                }
                let _ = &mut pay_opt;
                // Collect non-mana cost objects (sacrifice, discard, bounce, exile-from-hand/gy,
                // tap, untap) from explicit fields, hint, description, and ability cost definitions.
                let mut cost_objs: Vec<ObjectId> = Vec::new();
                fn push_cost_obj(cost_objs: &mut Vec<ObjectId>, oid: ObjectId) {
                    if !cost_objs.contains(&oid) {
                        cost_objs.push(oid);
                    }
                }
                if let Some(sac_alias) = &hint.sacrifice
                    && (sac_alias != src
                        || matches!(chosen_ab.source_cost, SourceCost::SacrificeSelected { .. }))
                    && let Ok(obj) = self.object_of(sac_alias)
                {
                    push_cost_obj(&mut cost_objs, obj.id());
                }
                if let Some(arr) = action.get("sacrifice").and_then(Value::as_array) {
                    for item in arr {
                        if let Some(s) = item.as_str()
                            && (s != src
                                || matches!(
                                    chosen_ab.source_cost,
                                    SourceCost::SacrificeSelected { .. }
                                ))
                            && let Ok(o) = self.object_of(s)
                        {
                            push_cost_obj(&mut cost_objs, o.id());
                        }
                    }
                }
                for key in [
                    "discard",
                    "bounce",
                    "return",
                    "exile",
                    "untap",
                    "tap",
                    "cost_objects",
                ] {
                    if let Some(v) = action.get(key) {
                        if let Some(s) = v.as_str()
                            && let Ok(o) = self.object_of(s)
                        {
                            push_cost_obj(&mut cost_objs, o.id());
                        } else if let Some(arr) = v.as_array() {
                            for item in arr {
                                if let Some(s) = item.as_str()
                                    && let Ok(o) = self.object_of(s)
                                {
                                    push_cost_obj(&mut cost_objs, o.id());
                                }
                            }
                        }
                    }
                }
                let extra_costs = live_extra_costs_map
                    .get(&chosen_ab.id)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                let needs_selected_cost = matches!(
                    chosen_ab.source_cost,
                    SourceCost::Discard { .. }
                        | SourceCost::GraveyardDiscard { .. }
                        | SourceCost::SacrificeSelected { .. }
                        | SourceCost::PayLife {
                            sacrifice: Some(_),
                            ..
                        }
                        | SourceCost::ExileGraveyard { .. }
                        | SourceCost::GraveyardExileOther { .. }
                        | SourceCost::TapPermanents { .. }
                ) || extra_costs.iter().any(|ec| {
                    matches!(
                        ec,
                        ExtraActivationCost::DiscardCards { .. }
                            | ExtraActivationCost::BouncePermanent { .. }
                            | ExtraActivationCost::ExileObjects { .. }
                            | ExtraActivationCost::UntapPermanent { .. }
                            | ExtraActivationCost::RemoveCountersAmong { .. }
                            | ExtraActivationCost::RemovePermanentCounters { .. }
                            | ExtraActivationCost::TapPermanent { .. }
                            | ExtraActivationCost::SacrificePermanent { .. }
                            | ExtraActivationCost::Waterbend { .. }
                    )
                });
                // If the ability is untargeted and expects Waterbend/selected cost objects,
                // collect explicit object aliases from `action.targets` or `action.target`.
                if needs_selected_cost
                    && cost_objs.is_empty()
                    && *chosen_ab.body.target == BodyTarget::None
                {
                    if let Some(arr) = action.get("targets").and_then(Value::as_array) {
                        for item in arr {
                            if let Some(s) = item.as_str()
                                && let Ok(o) = self.object_of(s)
                            {
                                push_cost_obj(&mut cost_objs, o.id());
                            }
                        }
                    }
                    if cost_objs.is_empty()
                        && let Some(TargetRef::Object(oid)) = target_opt
                    {
                        push_cost_obj(&mut cost_objs, oid);
                        target_opt = None;
                    }
                }
                if needs_selected_cost && cost_objs.is_empty() {
                    let cards = self.game.execution().window().cards();
                    let pick_from = |cands: Vec<ObjectId>, need: usize| -> Vec<ObjectId> {
                        let target_oid = match target_opt {
                            Some(TargetRef::Object(id)) => Some(id),
                            _ => None,
                        };
                        let mut sorted = cands;
                        sorted.sort_by_key(|&id| {
                            let alias_exact = self.alias_of_object(id).is_some_and(|a| {
                                let al = a.to_ascii_lowercase();
                                desc_low.contains(&al)
                                    || desc_low.contains(&al.replace('_', " #"))
                                    || desc_low.contains(&al.replace('_', " "))
                            });
                            let is_target = target_oid == Some(id);
                            let name_match = self.object_matches_hint(id, &desc_low);
                            (!alias_exact, !is_target, !name_match)
                        });
                        sorted.into_iter().take(need).collect()
                    };
                    // Check SourceCost
                    match chosen_ab.source_cost {
                        SourceCost::Discard { .. } | SourceCost::GraveyardDiscard { .. } => {
                            let cands: Vec<ObjectId> = cards
                                .iter()
                                .filter(|o| o.zone() == ObjectZone::Hand(actor) && o.id() != src_id)
                                .map(GameObject::id)
                                .collect();
                            for id in pick_from(cands, 1) {
                                push_cost_obj(&mut cost_objs, id);
                            }
                        }
                        SourceCost::SacrificeSelected { count, .. } => {
                            let cands: Vec<ObjectId> = cards
                                .iter()
                                .filter(|o| {
                                    o.zone() == ObjectZone::Battlefield
                                        && o.controller() == Some(actor)
                                        && o.id() != src_id
                                })
                                .map(GameObject::id)
                                .collect();
                            for id in pick_from(cands, usize::from(count.max(1))) {
                                push_cost_obj(&mut cost_objs, id);
                            }
                        }
                        SourceCost::ExileGraveyard { .. }
                        | SourceCost::GraveyardExileOther { .. } => {
                            let cands: Vec<ObjectId> = cards
                                .iter()
                                .filter(|o| {
                                    o.zone() == ObjectZone::Graveyard(actor) && o.id() != src_id
                                })
                                .map(GameObject::id)
                                .collect();
                            for id in pick_from(cands, 1) {
                                push_cost_obj(&mut cost_objs, id);
                            }
                        }
                        SourceCost::TapPermanents {
                            filter,
                            count,
                            exclude_source,
                            ..
                        } => {
                            let need = match count {
                                spellwake_engine::activated::TapCostCount::Fixed(n) => {
                                    usize::from(n.get())
                                }
                                spellwake_engine::activated::TapCostCount::ChosenX => {
                                    chosen_x.unwrap_or(1).max(0) as usize
                                }
                            };
                            let eval = self.game.execution().evaluated_characteristics().ok();
                            let cands: Vec<ObjectId> = cards
                                .iter()
                                .filter(|o| {
                                    o.zone() == ObjectZone::Battlefield
                                        && o.controller() == Some(actor)
                                        && o.tapped() != Some(true)
                                        && (!exclude_source || o.id() != src_id)
                                        && match filter {
                                            spellwake_engine::activated::TapCostFilter::Creature => {
                                                eval.as_ref().is_none_or(|ev| {
                                                    ev.get(o.id()).is_some_and(|v| {
                                                        v.has_type(CardType::Creature)
                                                    })
                                                })
                                            }
                                            spellwake_engine::activated::TapCostFilter::Artifact => {
                                                eval.as_ref().is_none_or(|ev| {
                                                    ev.get(o.id()).is_some_and(|v| {
                                                        v.has_type(CardType::Artifact)
                                                    })
                                                })
                                            }
                                            spellwake_engine::activated::TapCostFilter::Legendary => {
                                                eval.as_ref().is_none_or(|ev| {
                                                    ev.get(o.id()).is_some_and(|v| {
                                                        v.current_supertypes.contains(
                                                            &spellwake_engine::program::Supertype::Legendary,
                                                        )
                                                    })
                                                })
                                            }
                                            spellwake_engine::activated::TapCostFilter::Subtype(ct) => {
                                                eval.as_ref().is_none_or(|ev| {
                                                    ev.get(o.id()).is_some_and(|v| {
                                                        v.current_creature_subtypes.contains(&ct)
                                                    })
                                                })
                                            }
                                            spellwake_engine::activated::TapCostFilter::Matching(flt) => {
                                                self.game.execution().object_matches_filter_preview(
                                                    flt,
                                                    o.id(),
                                                    actor,
                                                    Some(src_id),
                                                )
                                            }
                                        }
                                })
                                .map(GameObject::id)
                                .collect();
                            for id in pick_from(cands, need) {
                                push_cost_obj(&mut cost_objs, id);
                            }
                        }
                        _ => {}
                    }
                    // Check ExtraActivationCost (discard, bounce, exile-from-hand/gy/bf, untap, tap, sac)
                    for ec in extra_costs {
                        match ec {
                            ExtraActivationCost::DiscardCards {
                                count, whole_hand, ..
                            } if !*whole_hand => {
                                let need = count.map_or(1, |c| usize::from(c.get()));
                                let cands: Vec<ObjectId> = cards
                                    .iter()
                                    .filter(|o| {
                                        o.zone() == ObjectZone::Hand(actor) && o.id() != src_id
                                    })
                                    .map(GameObject::id)
                                    .collect();
                                for id in pick_from(cands, need) {
                                    push_cost_obj(&mut cost_objs, id);
                                }
                            }
                            ExtraActivationCost::BouncePermanent {
                                filter,
                                count,
                                exclude_source,
                                ..
                            } => {
                                let need = count.map_or(1, |c| usize::from(c.get()));
                                let cands: Vec<ObjectId> = cards
                                    .iter()
                                    .filter(|o| {
                                        o.zone() == ObjectZone::Battlefield
                                            && o.controller() == Some(actor)
                                            && (!*exclude_source || o.id() != src_id)
                                            && self.game.execution().object_matches_filter_preview(
                                                *filter,
                                                o.id(),
                                                actor,
                                                Some(src_id),
                                            )
                                    })
                                    .map(GameObject::id)
                                    .collect();
                                for id in pick_from(cands, need) {
                                    push_cost_obj(&mut cost_objs, id);
                                }
                            }
                            ExtraActivationCost::ExileObjects {
                                zone,
                                count,
                                exclude_source,
                                ..
                            } => {
                                let need = count.map_or(1, |c| usize::from(c.get()));
                                let cands: Vec<ObjectId> = cards
                                    .iter()
                                    .filter(|o| {
                                        (!*exclude_source || o.id() != src_id)
                                            && match zone {
                                                CostExileZone::Hand => {
                                                    o.zone() == ObjectZone::Hand(actor)
                                                }
                                                CostExileZone::Graveyard
                                                | CostExileZone::GraveyardTopMatching => {
                                                    o.zone() == ObjectZone::Graveyard(actor)
                                                }
                                                CostExileZone::Battlefield => {
                                                    o.zone() == ObjectZone::Battlefield
                                                        && o.controller() == Some(actor)
                                                }
                                                CostExileZone::BattlefieldOrGraveyard => {
                                                    (o.zone() == ObjectZone::Battlefield
                                                        && o.controller() == Some(actor))
                                                        || o.zone() == ObjectZone::Graveyard(actor)
                                                }
                                                CostExileZone::OutsideTheGame => {
                                                    o.zone() == ObjectZone::OutsideTheGame(actor)
                                                }
                                            }
                                    })
                                    .map(GameObject::id)
                                    .collect();
                                for id in pick_from(cands, need) {
                                    push_cost_obj(&mut cost_objs, id);
                                }
                            }
                            ExtraActivationCost::UntapPermanent {
                                filter,
                                count,
                                exclude_source,
                                ..
                            } => {
                                let need = usize::from(count.get());
                                let eval = self.game.execution().evaluated_characteristics().ok();
                                let want_creature = filter.guarantees_creature();
                                let cands: Vec<ObjectId> = cards
                                    .iter()
                                    .filter(|o| {
                                        o.zone() == ObjectZone::Battlefield
                                            && o.controller() == Some(actor)
                                            && o.tapped() == Some(true)
                                            && (!*exclude_source || o.id() != src_id)
                                            && (!want_creature
                                                || eval.as_ref().is_none_or(|ev| {
                                                    ev.get(o.id()).is_some_and(|v| {
                                                        v.has_type(CardType::Creature)
                                                    })
                                                }))
                                    })
                                    .map(GameObject::id)
                                    .collect();
                                for id in pick_from(cands, need) {
                                    push_cost_obj(&mut cost_objs, id);
                                }
                            }
                            ExtraActivationCost::TapPermanent {
                                count,
                                exclude_source,
                                ..
                            } => {
                                let need = count.map_or(1, |c| usize::from(c.get()));
                                let cands: Vec<ObjectId> = cards
                                    .iter()
                                    .filter(|o| {
                                        o.zone() == ObjectZone::Battlefield
                                            && o.controller() == Some(actor)
                                            && o.tapped() != Some(true)
                                            && (!*exclude_source || o.id() != src_id)
                                    })
                                    .map(GameObject::id)
                                    .collect();
                                for id in pick_from(cands, need) {
                                    push_cost_obj(&mut cost_objs, id);
                                }
                            }
                            ExtraActivationCost::SacrificePermanent { count, .. } => {
                                let need = count.map_or(1, |c| usize::from(c.get()));
                                let cands: Vec<ObjectId> = cards
                                    .iter()
                                    .filter(|o| {
                                        o.zone() == ObjectZone::Battlefield
                                            && o.controller() == Some(actor)
                                            && o.id() != src_id
                                    })
                                    .map(GameObject::id)
                                    .collect();
                                for id in pick_from(cands, need) {
                                    push_cost_obj(&mut cost_objs, id);
                                }
                            }
                            ExtraActivationCost::RemoveCountersAmong { kind, count, .. }
                            | ExtraActivationCost::RemovePermanentCounters {
                                kind, count, ..
                            } => {
                                let need = count.map_or(1, |c| usize::from(c.get()));
                                let exec = self.game.execution();
                                let eval = exec.evaluated_characteristics().ok();
                                let cands: Vec<ObjectId> = cards
                                    .iter()
                                    .filter(|o| {
                                        o.zone() == ObjectZone::Battlefield
                                            && o.controller() == Some(actor)
                                            && match kind {
                                                Some(k) => {
                                                    exec.counters_of_kind(o.id(), *k).is_positive()
                                                }
                                                None => eval.as_ref().is_some_and(|ev| {
                                                    ev.get(o.id()).is_some_and(|v| {
                                                        !v.present_counter_kinds.is_empty()
                                                    })
                                                }),
                                            }
                                    })
                                    .map(GameObject::id)
                                    .collect();
                                for id in pick_from(cands, need) {
                                    push_cost_obj(&mut cost_objs, id);
                                }
                            }
                            ExtraActivationCost::Forage => {
                                let mut explicit = Vec::new();
                                for key in ["sacrifice", "cards", "exile"] {
                                    if let Some(v) = action.get(key) {
                                        if let Some(s) = v.as_str()
                                            && let Ok(o) = self.object_of(s)
                                        {
                                            explicit.push(o.id());
                                        } else if let Some(arr) = v.as_array() {
                                            for item in arr {
                                                if let Some(s) = item.as_str()
                                                    && let Ok(o) = self.object_of(s)
                                                {
                                                    explicit.push(o.id());
                                                }
                                            }
                                        }
                                    }
                                }
                                if !explicit.is_empty() {
                                    for id in explicit {
                                        push_cost_obj(&mut cost_objs, id);
                                    }
                                } else {
                                    let eval =
                                        self.game.execution().evaluated_characteristics().ok();
                                    let food_cands: Vec<ObjectId> = cards
                                        .iter()
                                        .filter(|o| {
                                            o.zone() == ObjectZone::Battlefield
                                                && o.controller() == Some(actor)
                                                && eval.as_ref().is_some_and(|ev| {
                                                    ev.get(o.id()).is_some_and(|v| {
                                                        v.current_artifact_subtypes.contains(
                                                            &spellwake_engine::program::ArtifactSubtype::Food,
                                                        )
                                                    })
                                                })
                                        })
                                        .map(GameObject::id)
                                        .collect();
                                    if let Some(&food_id) = food_cands.first() {
                                        push_cost_obj(&mut cost_objs, food_id);
                                    } else {
                                        let gy_cands: Vec<ObjectId> = cards
                                            .iter()
                                            .filter(|o| o.zone() == ObjectZone::Graveyard(actor))
                                            .map(GameObject::id)
                                            .collect();
                                        for id in pick_from(gy_cands, 3) {
                                            push_cost_obj(&mut cost_objs, id);
                                        }
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }

                // If the ability is untargeted (and not modal), do not pass `target` as an activation target
                // (keep `hint` in `last_step_hint` for resolution choices such as Panoptic Mirror).
                let modal_spec_opt = live_modes_map.get(&chosen_ab.id);
                if modal_spec_opt.is_none()
                    && *chosen_ab.body.target == BodyTarget::None
                    && chosen_ab.body.permanent_target_bounds().is_none()
                {
                    target_opt = None;
                }

                let modal_choices_opt: Option<Vec<spellwake_engine::mana::CastMode>> =
                    modal_spec_opt.map(|spec| {
                        let bodies: Vec<&spellwake_engine::program::ExecutableBody> =
                            std::iter::once(&chosen_ab.body)
                                .chain(spec.additional.iter())
                                .collect();
                        let combined_hint = format!("{ab_hint_low} {desc_low}");
                        let explicit = parse_mode_indices_from_text(&combined_hint, bodies.len());
                        let picked_idx = if let Some(&idx) = explicit.first() {
                            idx
                        } else {
                            bodies
                                .iter()
                                .enumerate()
                                .max_by_key(|(idx, b)| {
                                    let mut score: i32 = 0;
                                    if let Some(tr) = target_opt {
                                        if self.target_matches_body_target(actor, tr, &b.target) {
                                            score += 60;
                                        } else {
                                            score -= 60;
                                        }
                                    } else if *b.target == BodyTarget::None {
                                        score += 20;
                                    }
                                    let dbg = format!("{b:?}").to_ascii_lowercase();
                                    if combined_hint.contains("charge") && dbg.contains("charge") {
                                        score += 80;
                                    }
                                    if combined_hint.contains("+1/+1") && dbg.contains("plusone") {
                                        score += 80;
                                    }
                                    (score, std::cmp::Reverse(*idx))
                                })
                                .map(|(idx, _)| idx)
                                .unwrap_or(0)
                        };
                        let mode_body = bodies.get(picked_idx).copied().unwrap_or(&chosen_ab.body);
                        let mode_target = if *mode_body.target != BodyTarget::None {
                            target_opt
                        } else {
                            None
                        };
                        vec![spellwake_engine::mana::CastMode {
                            mode: picked_idx as u8,
                            target: mode_target,
                            targets: Vec::new(),
                        }]
                    });

                let is_station = matches!(
                    chosen_ab.source_cost,
                    SourceCost::Power {
                        kind: PowerAbility::Station,
                        ..
                    }
                );
                let cmd = match chosen_ab.source_cost {
                    SourceCost::HandDiscardSelf(HandDiscardKeyword::Cycling) => {
                        let has_x = live_x_syms_map.get(&chosen_ab.id).copied().unwrap_or(0) > 0;
                        if let Some(x) = chosen_x
                            && has_x
                        {
                            GameCommand::CycleWithX {
                                source: src_id,
                                ability: chosen_ab.id,
                                chosen_x: x.into(),
                                payment: pay_opt,
                            }
                        } else {
                            GameCommand::Cycle {
                                source: src_id,
                                ability: chosen_ab.id,
                                payment: pay_opt,
                            }
                        }
                    }
                    SourceCost::HandDiscardSelf(HandDiscardKeyword::Transmute) => {
                        GameCommand::Transmute {
                            source: src_id,
                            ability: chosen_ab.id,
                            payment: pay_opt,
                        }
                    }
                    SourceCost::Power {
                        kind: pkind,
                        minimum,
                    } => {
                        let creatures = self.pick_power_contributors(
                            actor,
                            src_id,
                            pkind == PowerAbility::Station,
                            Some(minimum as i64),
                            &hint,
                            &desc_low,
                        )?;
                        GameCommand::ActivateWithCreatures {
                            source: src_id,
                            ability: chosen_ab.id,
                            creatures,
                        }
                    }
                    sc if sc.is_ninjutsu() => {
                        let unblocked: Vec<ObjectId> = self
                            .game
                            .execution()
                            .combat()
                            .map(|c| {
                                c.attackers()
                                    .filter(|a| {
                                        matches!(
                                            a.block_status(),
                                            spellwake_engine::combat::BlockStatus::Unblocked
                                        ) && self
                                            .game
                                            .execution()
                                            .window()
                                            .cards()
                                            .get(a.combatant().object())
                                            .is_some_and(|o| o.controller() == Some(actor))
                                    })
                                    .map(|a| a.combatant().object())
                                    .collect()
                            })
                            .unwrap_or_default();
                        let attacker = cost_objs
                            .first()
                            .copied()
                            .or(match target_opt {
                                Some(TargetRef::Object(id)) => Some(id),
                                _ => None,
                            })
                            .or_else(|| self.pick_object_from_hint(&unblocked, Some(&hint)))
                            .or_else(|| unblocked.first().copied())
                            .or_else(|| {
                                hint.target
                                    .as_deref()
                                    .and_then(|t| self.object_of(t).ok().map(|o| o.id()))
                            })
                            .ok_or_else(|| "ninjutsu requires an unblocked attacker".to_owned())?;
                        GameCommand::ActivateWithRestrictedMana {
                            source: src_id,
                            ability: chosen_ab.id,
                            granting_effect: None,
                            origin: ActivationOrigin::Ninjutsu(attacker),
                            chosen_x: chosen_x.map(RulesInteger::from),
                            payment: pay_opt,
                            restricted_mana: restricted_spend,
                        }
                    }
                    _ if modal_choices_opt.is_some() => {
                        let modes = modal_choices_opt.unwrap_or_default();
                        if !cost_objs.is_empty() || chosen_x.is_some() {
                            let origin = if !cost_objs.is_empty() {
                                ActivationOrigin::ModalWithCostObjects {
                                    modes,
                                    objects: cost_objs,
                                }
                            } else {
                                ActivationOrigin::Modal(modes)
                            };
                            GameCommand::ActivateWithRestrictedMana {
                                source: src_id,
                                ability: chosen_ab.id,
                                granting_effect: None,
                                origin,
                                chosen_x: chosen_x.map(RulesInteger::from),
                                payment: pay_opt,
                                restricted_mana: Vec::new(),
                            }
                        } else {
                            GameCommand::ActivateModalAbility {
                                source: src_id,
                                ability: chosen_ab.id,
                                modes,
                                payment: pay_opt,
                            }
                        }
                    }
                    _ if chosen_x.is_some() => {
                        let origin = if !cost_objs.is_empty() {
                            ActivationOrigin::SelectedCost {
                                target: target_opt,
                                objects: cost_objs,
                            }
                        } else if let Some(target) = target_opt {
                            ActivationOrigin::Targeted(target)
                        } else {
                            ActivationOrigin::Untargeted
                        };
                        GameCommand::ActivateWithRestrictedMana {
                            source: src_id,
                            ability: chosen_ab.id,
                            granting_effect: None,
                            origin,
                            chosen_x: chosen_x.map(RulesInteger::from),
                            payment: pay_opt,
                            restricted_mana: Vec::new(),
                        }
                    }
                    _ if !cost_objs.is_empty()
                        && chosen_ab.source_cost.uses_contributors_origin() =>
                    {
                        if pay_opt.is_some() || chosen_x.is_some() || !restricted_spend.is_empty() {
                            GameCommand::ActivateWithRestrictedMana {
                                source: src_id,
                                ability: chosen_ab.id,
                                granting_effect: None,
                                origin: ActivationOrigin::Contributors(cost_objs),
                                chosen_x: chosen_x.map(RulesInteger::from),
                                payment: pay_opt,
                                restricted_mana: restricted_spend,
                            }
                        } else {
                            GameCommand::ActivateWithCreatures {
                                source: src_id,
                                ability: chosen_ab.id,
                                creatures: cost_objs,
                            }
                        }
                    }
                    _ if !cost_objs.is_empty() => GameCommand::ActivateWithCostObjects {
                        source: src_id,
                        ability: chosen_ab.id,
                        granting_effect: None,
                        target: target_opt,
                        objects: cost_objs,
                        payment: pay_opt,
                    },
                    _ if matches!(*chosen_ab.body.target, BodyTarget::MultiTarget(_)) => {
                        let mut flat_targets: Vec<TargetRef> = Vec::new();
                        if let Some(arr) = action.get("targets").and_then(Value::as_array) {
                            for item in arr {
                                if let Some(s) = item.as_str()
                                    && let Ok(tr) = self.resolve_target(s)
                                {
                                    flat_targets.push(tr);
                                }
                            }
                        }
                        if flat_targets.is_empty()
                            && let Some(tr) = target_opt
                        {
                            flat_targets.push(tr);
                        }
                        let slot_count = match &*chosen_ab.body.target {
                            BodyTarget::MultiTarget(spec) => spec.slots.len(),
                            _ => 1,
                        };
                        let slot_targets = if slot_count <= 1 {
                            vec![flat_targets]
                        } else {
                            flat_targets.into_iter().map(|t| vec![t]).collect()
                        };
                        GameCommand::ActivateSlotTargets {
                            source: src_id,
                            ability: chosen_ab.id,
                            slot_targets,
                            payment: pay_opt,
                        }
                    }
                    _ if chosen_ab.body.permanent_target_bounds().is_some() => {
                        let targets = target_opt.into_iter().collect();
                        GameCommand::ActivatePermanentTargets {
                            source: src_id,
                            ability: chosen_ab.id,
                            targets,
                            payment: pay_opt,
                        }
                    }
                    _ if !restricted_spend.is_empty() => {
                        let origin = if !cost_objs.is_empty() {
                            ActivationOrigin::SelectedCost {
                                target: target_opt,
                                objects: cost_objs,
                            }
                        } else if let Some(target) = target_opt {
                            ActivationOrigin::Targeted(target)
                        } else {
                            ActivationOrigin::Untargeted
                        };
                        GameCommand::ActivateWithRestrictedMana {
                            source: src_id,
                            ability: chosen_ab.id,
                            granting_effect: None,
                            origin,
                            chosen_x: chosen_x.map(RulesInteger::from),
                            payment: pay_opt,
                            restricted_mana: restricted_spend,
                        }
                    }
                    _ => match target_opt {
                        Some(target) => GameCommand::ActivateAbility {
                            source: src_id,
                            ability: chosen_ab.id,
                            target,
                            payment: pay_opt,
                        },
                        None => GameCommand::ActivateUntargetedAbility {
                            source: src_id,
                            ability: chosen_ab.id,
                            payment: pay_opt,
                        },
                    },
                };
                let cmd =
                    if let Some(ma_arr) = action.get("mana_abilities").and_then(Value::as_array) {
                        let mut inline_mana = Vec::new();
                        let mut expected_added: BTreeMap<ManaType, i64> = BTreeMap::new();
                        for mv in ma_arr {
                            if let Some(m_alias) = mv.as_str() {
                                let m_obj = self.object_of(m_alias)?;
                                let m_id = m_obj.id();
                                let eval = self
                                    .game
                                    .execution()
                                    .evaluated_characteristics()
                                    .map_err(|e| format!("{e:?}"))?;
                                let view = eval
                                    .get(m_id)
                                    .ok_or_else(|| format!("unknown mana source '{m_alias}'"))?;
                                if let Some(ma) = view.printed_text.mana.first() {
                                    let mut out = &ma.output;
                                    while let ManaOutput::Modified { output, .. } = out {
                                        out = output;
                                    }
                                    if let ManaOutput::Fixed(map) = out {
                                        for (&mt, amt) in map {
                                            *expected_added.entry(mt).or_default() += ri_i64(amt);
                                        }
                                    }
                                    inline_mana.push(spellwake_engine::mana::CastManaActivation {
                                        source: m_id,
                                        ability: ManaAbilityRef::Printed(ma.id),
                                        payment: None,
                                        bundle: None,
                                        color: None,
                                        cost_objects: Vec::new(),
                                        recipient: None,
                                        restricted_mana: Vec::new(),
                                    });
                                }
                            }
                        }
                        let inner_origin = match cmd {
                            GameCommand::ActivateWithRestrictedMana { origin, .. } => origin,
                            GameCommand::ActivateWithCostObjects {
                                target, objects, ..
                            } => ActivationOrigin::SelectedCost { target, objects },
                            GameCommand::ActivateAbility { target, .. } => {
                                ActivationOrigin::Targeted(target)
                            }
                            GameCommand::ActivateUntargetedAbility { .. } => {
                                ActivationOrigin::Untargeted
                            }
                            _ => ActivationOrigin::Untargeted,
                        };
                        // Build payment accounting for the mana produced by inline CR 601.2g mana abilities.
                        let mut pool = self.mana_pool_snapshot(actor);
                        for (mt, amt) in expected_added {
                            *pool.entry(mt).or_default() += amt;
                        }
                        let mut spend_map: BTreeMap<ManaType, i64> = BTreeMap::new();
                        for (&mt, req) in &chosen_ab.mana_cost.required {
                            let r = ri_i64(req);
                            if r > 0 {
                                *spend_map.entry(mt).or_default() += r;
                                *pool.entry(mt).or_default() -= r;
                            }
                        }
                        let mut gen_rem = ri_i64(&chosen_ab.mana_cost.generic);
                        for mt in [
                            ManaType::Colourless,
                            ManaType::White,
                            ManaType::Blue,
                            ManaType::Black,
                            ManaType::Red,
                            ManaType::Green,
                        ] {
                            if gen_rem <= 0 {
                                break;
                            }
                            let avail = pool.get(&mt).copied().unwrap_or(0);
                            let take = avail.min(gen_rem);
                            if take > 0 {
                                *spend_map.entry(mt).or_default() += take;
                                gen_rem -= take;
                            }
                        }
                        let spend: Vec<ManaSpend> = spend_map
                            .into_iter()
                            .filter(|(_, a)| *a > 0)
                            .map(|(mana_type, a)| ManaSpend {
                                mana_type,
                                amount: a.into(),
                            })
                            .collect();
                        let full_pay = if spend.is_empty() {
                            None
                        } else {
                            Some(ManaPayment {
                                spend,
                                from_lots: BTreeMap::new(),
                            })
                        };
                        GameCommand::ActivateWithRestrictedMana {
                            source: src_id,
                            ability: chosen_ab.id,
                            granting_effect: None,
                            origin: ActivationOrigin::WithManaAbilities {
                                inner: Box::new(inner_origin),
                                mana_abilities: inline_mana,
                            },
                            chosen_x: chosen_x.map(RulesInteger::from),
                            payment: full_pay,
                            restricted_mana: Vec::new(),
                        }
                    } else {
                        cmd
                    };
                let mut res = self.try_advance(actor, cmd.clone());
                if let Err(ref e) = res
                    && kind != "attempt-illegal-activation"
                    && (e.contains("ManaPaymentRequired") || e.contains("InvalidManaPayment"))
                {
                    let pool_total: i64 = self.mana_pool_snapshot(actor).values().sum();
                    for tax in 1..=pool_total.min(8) {
                        let taxed_cost = ManaCost {
                            generic: eff_cost.generic.plus(&RulesInteger::from(tax)),
                            required: eff_cost.required.clone(),
                        };
                        let Ok(tax_pay) = self.build_mana_payment(actor, &taxed_cost) else {
                            continue;
                        };
                        let taxed_cmd = match cmd.clone() {
                            GameCommand::ActivateAbility {
                                source,
                                ability,
                                target,
                                ..
                            } => GameCommand::ActivateAbility {
                                source,
                                ability,
                                target,
                                payment: Some(tax_pay),
                            },
                            GameCommand::ActivateUntargetedAbility {
                                source, ability, ..
                            } => GameCommand::ActivateUntargetedAbility {
                                source,
                                ability,
                                payment: Some(tax_pay),
                            },
                            GameCommand::ActivateSlotTargets {
                                source,
                                ability,
                                slot_targets,
                                ..
                            } => GameCommand::ActivateSlotTargets {
                                source,
                                ability,
                                slot_targets,
                                payment: Some(tax_pay),
                            },
                            GameCommand::ActivateWithCostObjects {
                                source,
                                ability,
                                granting_effect,
                                target,
                                objects,
                                ..
                            } => GameCommand::ActivateWithCostObjects {
                                source,
                                ability,
                                granting_effect,
                                target,
                                objects,
                                payment: Some(tax_pay),
                            },
                            other => other,
                        };
                        let attempt = self.try_advance(actor, taxed_cmd);
                        if attempt.is_ok() {
                            res = attempt;
                            break;
                        }
                    }
                }
                if let Err(ref e) = res
                    && e.contains("InvalidPowerContributors")
                {
                    let req_p = match chosen_ab.source_cost {
                        SourceCost::Power { minimum, .. } => Some(minimum as i64),
                        _ => None,
                    };
                    let creatures = self.pick_power_contributors(
                        actor, src_id, is_station, req_p, &hint, &desc_low,
                    )?;
                    if !creatures.is_empty() {
                        res = self.try_advance(
                            actor,
                            GameCommand::ActivateWithCreatures {
                                source: src_id,
                                ability: chosen_ab.id,
                                creatures,
                            },
                        );
                    }
                }
                if kind == "attempt-illegal-activation" {
                    match res {
                        Err(e) => {
                            if opened_during_cast_here
                                && let Some(pending) = self.game.pending_decision().cloned()
                                && matches!(pending.frame(), RuleFrame::CastRecovery(_))
                            {
                                let _ = self.try_advance(
                                    pending.chooser(),
                                    GameCommand::Reply {
                                        decision: pending.id(),
                                        choice: DecisionReply::CastRecovery(
                                            CastRecoveryChoice::Abandon,
                                        ),
                                    },
                                );
                            }
                            self.last_action_rejected = Some(e);
                        }
                        Ok(()) => {
                            return Err(format!(
                                "attempt-illegal-activation on '{src}' unexpectedly succeeded"
                            ));
                        }
                    }
                } else {
                    res?;
                    for _ in 0..16 {
                        let drain_activation_cost = matches!(
                            self.game.pending_decision().map(|d| d.frame()),
                            Some(
                                RuleFrame::Checks(CheckDecision::GraveyardOrder(_))
                                    | RuleFrame::ResolutionGraveyardOrder(_)
                                    | RuleFrame::LinkedReturnOrder(_)
                                    | RuleFrame::ZoneReplacement(_)
                                    | RuleFrame::Triggers(_)
                                    | RuleFrame::TriggerTarget(_)
                            )
                        );
                        if !drain_activation_cost {
                            break;
                        }
                        self.handle_pending_decision(Some(&hint))?;
                    }
                    self.debit_initial_mana_budget(actor, &pool_before);
                    self.last_step_hint = Some(hint.clone());
                    if desc_low.contains("exiling ") && !self.preserve_step_entry_stack {
                        let before_turn_all = self.game.turn().map(|t| t.position().number);
                        self.resolve_stack(false, Some(&hint))?;
                        if let (Some(bt), Some(at)) = (
                            before_turn_all,
                            self.game.turn().map(|t| t.position().number),
                        ) && at > bt
                        {
                            self.cleanup_just_rotated_to_turn = Some(at);
                        }
                    }
                }
            }
            "special-action" => {
                let actor = self.seat_of(actor_str)?;
                let src = action
                    .get("source")
                    .and_then(Value::as_str)
                    .ok_or_else(|| "special-action missing source".to_owned())?;
                let ab = action
                    .get("ability")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let desc_low = desc.to_ascii_lowercase();
                let ab_or_desc = format!("{ab} {desc_low}");
                let _ = self.pass_until_actor_has_priority(actor);
                let src_id = self.object_of(src)?.id();

                let cmd = if ab_or_desc.contains("pregame-reveal-companion")
                    || ab_or_desc.contains("reveal-companion")
                {
                    GameCommand::RevealCompanion { card: src_id }
                } else if ab_or_desc.contains("companion-put-into-hand")
                    || ab_or_desc.contains("companion_put_into_hand")
                    || ab_or_desc.contains("companion-to-hand")
                    || ab_or_desc.contains("companion_to_hand")
                {
                    let cost = ManaCost::generic(3.into());
                    self.auto_tap_mana_sources_if_needed(actor, &cost);
                    let pay = self.build_mana_payment(actor, &cost).ok();
                    GameCommand::CompanionPutIntoHand {
                        card: src_id,
                        payment: pay,
                    }
                } else if ab_or_desc.contains("discard") {
                    GameCommand::DiscardSpecialAction { source: src_id }
                } else if ab_or_desc.contains("foretell") {
                    let cost = ManaCost {
                        generic: 2.into(),
                        required: BTreeMap::new(),
                    };
                    let pay = self.build_mana_payment(actor, &cost).ok();
                    GameCommand::Foretell {
                        source: src_id,
                        payment: pay,
                    }
                } else if ab_or_desc.contains("plot") {
                    let card_id = self.aliases.get(src).copied();
                    let plot_cost = card_id
                        .and_then(|cid| self.programs.get(&cid))
                        .and_then(|p| p.plot.clone());
                    let pay = plot_cost
                        .as_ref()
                        .and_then(|c| self.build_mana_payment(actor, c).ok())
                        .or_else(|| {
                            let pool = self.mana_pool_snapshot(actor);
                            if pool.is_empty() {
                                None
                            } else {
                                Some(ManaPayment {
                                    spend: pool
                                        .into_iter()
                                        .map(|(mana_type, a)| ManaSpend {
                                            mana_type,
                                            amount: a.into(),
                                        })
                                        .collect(),
                                    from_lots: BTreeMap::new(),
                                })
                            }
                        });
                    GameCommand::Plot {
                        source: src_id,
                        payment: pay,
                    }
                } else if ab_or_desc.contains("suspend") {
                    let card_id = self.aliases.get(src).copied();
                    let susp_cost = card_id
                        .and_then(|cid| self.programs.get(&cid))
                        .and_then(|p| p.exile_action.as_ref())
                        .and_then(|ea| ea.suspend_mana_cost().cloned());
                    let pay = susp_cost
                        .as_ref()
                        .and_then(|c| self.build_mana_payment(actor, c).ok())
                        .or_else(|| {
                            let pool = self.mana_pool_snapshot(actor);
                            if pool.is_empty() {
                                None
                            } else {
                                Some(ManaPayment {
                                    spend: pool
                                        .into_iter()
                                        .map(|(mana_type, a)| ManaSpend {
                                            mana_type,
                                            amount: a.into(),
                                        })
                                        .collect(),
                                    from_lots: BTreeMap::new(),
                                })
                            }
                        });
                    GameCommand::Suspend {
                        source: src_id,
                        payment: pay,
                    }
                } else if ab_or_desc.contains("unlock-room") || ab_or_desc.contains("unlock ") {
                    let prog_owned = self
                        .game
                        .execution()
                        .copiable_program(src_id)
                        .cloned()
                        .or_else(|| {
                            self.aliases
                                .get(src)
                                .and_then(|card_id| self.programs.get(card_id).cloned())
                        })
                        .ok_or_else(|| format!("missing program for room '{src}'"))?;
                    let prog = &prog_owned;
                    let card_name = if !prog.names.is_empty() {
                        prog.names
                            .iter()
                            .map(|n| n.as_str().to_ascii_lowercase())
                            .collect::<Vec<_>>()
                            .join(" // ")
                    } else {
                        self.aliases
                            .get(src)
                            .and_then(|cid| self.card_names.get(cid))
                            .map(|s| s.to_ascii_lowercase())
                            .unwrap_or_default()
                    };
                    let want_left = if ab.to_ascii_lowercase().contains("left") {
                        true
                    } else if ab.to_ascii_lowercase().contains("right") {
                        false
                    } else if let Some((left_name, right_name)) = card_name.split_once("//") {
                        let l = left_name.trim();
                        let r = right_name.trim();
                        let ab_norm = ab.replace('-', " ");
                        let matches_l = (!l.is_empty()
                            && (ab_norm.contains(l) || desc_low.contains(l)))
                            || ab.contains("left");
                        let matches_r = (!r.is_empty()
                            && (ab_norm.contains(r) || desc_low.contains(r)))
                            || ab.contains("right");
                        matches_l && !matches_r
                    } else {
                        ab.contains("left")
                    };
                    let want_door = if want_left {
                        SplitHalf::Left
                    } else {
                        SplitHalf::Right
                    };
                    let unlock_ab = prog
                        .activated
                        .iter()
                        .find(|a| {
                            a.body.instructions.iter().any(|ins| {
                                matches!(
                                    ins,
                                    spellwake_engine::program::Instruction::MutateObject(spec)
                                        if matches!(
                                            spec.op,
                                            spellwake_engine::toolbox::ObjectMutation::StateMarker(
                                                spellwake_engine::toolbox::ObjectStateMarkerOp::UnlockDoor {
                                                    door: Some(h),
                                                    allow_lock: false,
                                                }
                                            ) if h == want_door
                                        )
                                )
                            })
                        })
                        .ok_or_else(|| format!("no unlock-door ability on '{src}'"))?;
                    let pay = self
                        .build_mana_payment(actor, &unlock_ab.mana_cost)
                        .ok()
                        .filter(|p| !p.spend.is_empty());
                    GameCommand::ActivateUntargetedAbility {
                        source: src_id,
                        ability: unlock_ab.id,
                        payment: pay,
                    }
                } else if ab_or_desc.contains("morph")
                    || ab_or_desc.contains("face-up")
                    || ab_or_desc.contains("face up")
                    || ab_or_desc.contains("turn-face")
                    || ab_or_desc.contains("unmanifest")
                {
                    // Probe the exact morph/unmanifest turn-face-up cost from the player's actual mana pool.
                    let card_id = self.aliases.get(src).copied();
                    let morph_cost = self
                        .game
                        .execution()
                        .face_up_preview(src_id)
                        .ok()
                        .flatten()
                        .and_then(|preview| {
                            preview
                                .printed_text
                                .face_up_abilities
                                .first()
                                .map(|fu| fu.cost().clone())
                        })
                        .or_else(|| {
                            card_id
                                .and_then(|cid| self.programs.get(&cid))
                                .and_then(|p| {
                                    p.face_up_abilities
                                        .first()
                                        .map(|fu| fu.cost().clone())
                                        .or_else(|| Some(program_casting_cost(p)))
                                })
                        });
                    let pay = morph_cost
                        .as_ref()
                        .and_then(|c| self.build_mana_payment(actor, c).ok())
                        .or_else(|| {
                            let pool = self.mana_pool_snapshot(actor);
                            if pool.is_empty() {
                                None
                            } else {
                                Some(ManaPayment {
                                    spend: pool
                                        .into_iter()
                                        .map(|(mana_type, a)| ManaSpend {
                                            mana_type,
                                            amount: a.into(),
                                        })
                                        .collect(),
                                    from_lots: BTreeMap::new(),
                                })
                            }
                        });
                    GameCommand::TurnFaceUp {
                        permanent: src_id,
                        ability: 0,
                        payment: pay,
                        selected_objects: vec![],
                    }
                } else if let Some((ign_id, ign_cost)) = self
                    .game
                    .execution()
                    .evaluated_characteristics()
                    .ok()
                    .and_then(|ev| ev.get(src_id).cloned())
                    .and_then(|view| {
                        view.printed_text
                            .continuous
                            .as_deref()
                            .into_iter()
                            .chain(&view.printed_text.additional_battlefield_abilities)
                            .find_map(|rule| match rule {
                                StaticContinuousAbility::IgnorableStatic { id, cost, .. } => {
                                    Some((*id, cost.as_ref().clone()))
                                }
                                _ => None,
                            })
                    })
                {
                    let pay = match &ign_cost {
                        ExtraActivationCost::PayMana(mc) => {
                            self.restore_initial_mana_if_emptied(actor);
                            self.auto_tap_mana_sources_if_needed(actor, mc);
                            self.build_mana_payment(actor, mc)
                                .ok()
                                .filter(|p| !p.spend.is_empty())
                        }
                        _ => None,
                    };
                    GameCommand::PayToIgnoreStatic {
                        source: src_id,
                        ability: ign_id,
                        payment: pay,
                    }
                } else {
                    return Err(format!("unsupported special-action ability '{ab}'"));
                };

                match self.try_advance(actor, cmd) {
                    Ok(()) => {
                        self.last_choice_accepted = Some(actor);
                    }
                    Err(e) => {
                        if self.current_step_expects_rejection || desc_low.contains("attempt") {
                            self.last_action_rejected = Some(e);
                        } else {
                            return Err(e);
                        }
                    }
                }
                while self.game.pending_decision().is_some() {
                    self.handle_pending_decision(Some(&hint))?;
                }
            }
            "resolve-top" => {
                let target_pre_zone = if self.current_step_expects_rejection {
                    hint.target
                        .as_deref()
                        .and_then(|t| self.object_of(t).ok().map(|o| (t.to_owned(), o.zone())))
                } else {
                    None
                };
                let before_len = self.game.execution().window().entries().len();
                let (before_top_id, before_top_is_ability) = self
                    .game
                    .execution()
                    .window()
                    .entries()
                    .last()
                    .map(|e| {
                        (
                            Some(e.id()),
                            !matches!(
                                e.kind(),
                                StackKind::CardSpell(_) | StackKind::SpellCopy { .. }
                            ),
                        )
                    })
                    .unwrap_or((None, false));
                let resolve_desc_low = hint.description.to_ascii_lowercase();
                if (resolve_desc_low.contains("casts ") || resolve_desc_low.contains("for {"))
                    && let Some(top_ctrl) = self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .last()
                        .map(|e| e.controller())
                {
                    self.restore_initial_mana_if_emptied(top_ctrl);
                }
                let before_turn_top = self.game.turn().map(|t| t.position().number);
                self.resolve_stack(true, Some(&hint))?;
                if let (Some(bt), Some(at)) = (
                    before_turn_top,
                    self.game.turn().map(|t| t.position().number),
                ) && at > bt
                {
                    self.cleanup_just_rotated_to_turn = Some(at);
                }
                // If resolving a triggered/activated ability cast a spell copy during resolution
                // (e.g. Panoptic Mirror casting Wear, Commit, or Throes of Chaos + Cascade from
                // exile) and this step describes the cast spell resolving, finish resolving those
                // newly-stacked entries without touching any pre-existing stack entries below them.
                let desc_low = hint.description.to_ascii_lowercase();
                let desc_resolves_cast = (desc_low.contains("from exile")
                    || desc_low.contains("in exile"))
                    && (desc_low.contains("resolves")
                        || desc_low.contains("destroying")
                        || desc_low.contains("putting")
                        || desc_low.contains("dealing")
                        || desc_low.contains("triggers"));
                if before_len > 0
                    && before_top_is_ability
                    && desc_resolves_cast
                    && self.game.execution().window().entries().len() >= before_len
                    && self
                        .game
                        .execution()
                        .window()
                        .entries()
                        .get((before_len - 1)..)
                        .is_some_and(|slice| {
                            slice.iter().any(|e| {
                                Some(e.id()) != before_top_id
                                    && matches!(e.kind(), StackKind::SpellCopy { .. })
                            })
                        })
                {
                    let target_len = before_len - 1;
                    for _ in 0..8 {
                        if self.game.execution().window().entries().len() <= target_len {
                            break;
                        }
                        let before_turn_top = self.game.turn().map(|t| t.position().number);
                        self.resolve_stack(true, Some(&hint))?;
                        if let (Some(bt), Some(at)) = (
                            before_turn_top,
                            self.game.turn().map(|t| t.position().number),
                        ) && at > bt
                        {
                            self.cleanup_just_rotated_to_turn = Some(at);
                        }
                    }
                }
                if self.current_step_expects_rejection
                    && self.last_action_rejected.is_none()
                    && let Some((t_alias, pre_zone)) = target_pre_zone
                    && self.object_of(&t_alias).ok().map(GameObject::zone) == Some(pre_zone)
                {
                    self.last_action_rejected =
                        Some(format!("'{t_alias}' excluded from legal choice domain"));
                }
            }
            "resolve-all" => {
                let desc_low_res = desc.to_ascii_lowercase();
                if desc_low_res.contains("shuffled into")
                    && desc_low_res.contains("revealed as the top card")
                {
                    let target_seat = self
                        .players
                        .iter()
                        .find_map(|(pid, &seat)| {
                            desc_low_res
                                .contains(&format!("player {}'s library", pid.to_ascii_lowercase()))
                                .then_some(seat)
                        })
                        .unwrap_or_else(|| self.game.execution().window().active_player());
                    let lib = self.game.execution().window().cards().library(target_seat);
                    let existing_idx = self.aliases.iter().find_map(|(al, _)| {
                        desc_low_res
                            .contains(&format!("{} is shuffled into", al.to_ascii_lowercase()))
                            .then(|| {
                                self.object_of(al)
                                    .ok()
                                    .and_then(|o| lib.iter().position(|&id| id == o.id()))
                            })
                            .flatten()
                    });
                    let (n, mut start_idx) = if let Some(idx) = existing_idx {
                        (lib.len(), idx)
                    } else {
                        (lib.len() + 1, lib.len())
                    };
                    if n >= 2 {
                        let mut words = Vec::with_capacity(256);
                        for index in (1..n).rev() {
                            if index == start_idx {
                                words.push(0u64);
                                start_idx = 0;
                            } else {
                                words.push(index as u64);
                            }
                        }
                        words.resize(256, 0x1234_5678_9abc_def0);
                        self.game = self.game.clone().with_entropy(EntropyTape::new(words));
                    }
                }
                let before_turn_all = self.game.turn().map(|t| t.position().number);
                self.resolve_stack(false, Some(&hint))?;
                if let (Some(bt), Some(at)) = (
                    before_turn_all,
                    self.game.turn().map(|t| t.position().number),
                ) && at > bt
                {
                    self.cleanup_just_rotated_to_turn = Some(at);
                }
            }
            "pass-priority" => {
                if let Some(pending) = self.game.pending_decision()
                    && matches!(pending.frame(), RuleFrame::CastRecovery(_))
                {
                    let actor = self.seat_of(actor_str)?;
                    self.finish_cast_recovery(actor, false)?;
                }
                let desc_low = desc.to_ascii_lowercase();
                let loop_until_draw = !self.strict_mode
                    && (desc_low.contains("neither player intervenes")
                        || desc_low.contains("repeats without bound")
                        || desc_low.contains("ends the game in a draw")
                        || desc_low.contains("mandatory loop"));
                if loop_until_draw {
                    for _ in 0..32 {
                        if self.game.outcome().is_some()
                            || !self.game.pending_eliminations().is_empty()
                        {
                            break;
                        }
                        if self.game.pending_decision().is_some() {
                            self.handle_pending_decision(Some(&hint))?;
                        } else {
                            self.pass_priority()?;
                        }
                    }
                } else if self.game.pending_decision().is_some() {
                    self.handle_pending_decision(Some(&hint))?;
                } else if self.strict_mode {
                    if !self.game.pending_eliminations().is_empty() {
                        return Err(format!(
                            "pass-priority in strict_mode blocked by pending_eliminations: {:?}",
                            self.game.pending_eliminations()
                        ));
                    }
                    let pass_actor = if actor_str == "game" {
                        match self.game.execution().window().phase() {
                            WindowPhase::Priority(PriorityPhase::Ready { holder }) => holder,
                            other => {
                                return Err(format!(
                                    "pass-priority in strict_mode expected priority, got {other:?}"
                                ));
                            }
                        }
                    } else {
                        self.seat_of(actor_str)?
                    };
                    self.try_advance(pass_actor, GameCommand::Pass)?;
                } else {
                    self.pass_priority()?;
                }
            }
            "check-sba" => {
                while self.game.pending_decision().is_some() {
                    self.handle_pending_decision(Some(&hint))?;
                }
            }
            "choose-replacement-order" => {
                let actor = self.seat_of(actor_str)?;
                if self.current_step_expects_rejection
                    && self.game.pending_decision().is_none()
                    && !self.game.execution().window().entries().is_empty()
                    && hint.order.len() >= 2
                {
                    // Honest CR 616.1a/b/c probe on a cloned GameState: resolve the top of stack
                    // until the first replacement decision and verify whether the engine allows
                    // `actor` to pick `hint.order[0]` ahead of `hint.order[1]`.
                    let mut probe = self.clone();
                    let mut allowed_illegal = false;
                    let first_label = hint.order[0].to_ascii_lowercase();
                    for _ in 0..32 {
                        if probe.game.outcome().is_some()
                            || !probe.game.pending_eliminations().is_empty()
                        {
                            break;
                        }
                        if let Some(pending) = probe.game.pending_decision().cloned() {
                            match pending.frame() {
                                RuleFrame::ZoneReplacement(zframe) => {
                                    if pending.chooser() == actor {
                                        if let ZoneReplacementRequest::Select { applications } =
                                            zframe.request()
                                        {
                                            let has_first = applications.iter().any(|app| {
                                                probe
                                                    .alias_of_object(app.effect.source)
                                                    .is_some_and(|a| {
                                                        a.to_ascii_lowercase() == first_label
                                                    })
                                                    || probe.object_matches_hint(
                                                        app.effect.source,
                                                        &first_label,
                                                    )
                                            });
                                            if has_first {
                                                allowed_illegal = true;
                                            }
                                        } else if let ZoneReplacementRequest::EntryCopy { .. } =
                                            zframe.request()
                                        {
                                            // If Clone's EntryCopy was offered to the original
                                            // caster before Gather Specimens changed control,
                                            // that would violate CR 616.1b before 616.1c.
                                            allowed_illegal = true;
                                        }
                                    }
                                    break;
                                }
                                RuleFrame::Damage(DamageDecision::Order(order_frame)) => {
                                    let apps = order_frame.applications();
                                    if pending.chooser() == actor
                                        && apps.len() > 1
                                        && probe
                                            .choose_replacement_application(apps, &first_label)
                                            .is_some()
                                    {
                                        allowed_illegal = true;
                                    }
                                    break;
                                }
                                _ => {
                                    if probe.handle_pending_decision(None).is_err() {
                                        break;
                                    }
                                }
                            }
                        } else if probe.game.execution().window().entries().is_empty()
                            || probe.pass_priority().is_err()
                        {
                            break;
                        }
                    }
                    if !allowed_illegal {
                        self.last_action_rejected = Some(format!(
                            "CR 616.1 disallowed choosing '{}' first",
                            hint.order[0]
                        ));
                    }
                } else {
                    self.queued_replacement_order =
                        Some((actor, hint.order.clone(), hint.description.clone()));
                    if self.game.pending_decision().is_some() {
                        self.handle_pending_decision(Some(&hint))?;
                    }
                }
            }
            "declare-attackers" | "attempt-illegal-attack" => {
                let actor = self.seat_of(actor_str)?;
                let start_turn = self.game.turn().map(|t| t.position().number).unwrap_or(0);
                let expects_att_rejection = self.current_step_expects_rejection
                    || (!self.strict_mode && desc.to_ascii_lowercase().contains("attempt"));
                for _ in 0..48 {
                    if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty()
                    {
                        break;
                    }
                    if let Some(p) = self.game.pending_decision()
                        && matches!(p.frame(), RuleFrame::Combat(CombatDecision::Attackers(_)))
                        && p.chooser() == actor
                    {
                        break;
                    }
                    if expects_att_rejection
                        && self.game.turn().is_some_and(|t| {
                            t.position().number > start_turn
                                || (t.position().number == start_turn
                                    && matches!(
                                        t.position().step,
                                        Step::DeclareBlockers
                                            | Step::CombatDamage
                                            | Step::EndCombat
                                            | Step::PostcombatMain
                                            | Step::End
                                    ))
                        })
                    {
                        break;
                    }
                    if self.game.pending_decision().is_some() {
                        self.handle_pending_decision(None)?;
                    } else {
                        self.pass_priority()?;
                    }
                }
                let Some(pending) = self
                    .game
                    .pending_decision()
                    .filter(|p| {
                        matches!(p.frame(), RuleFrame::Combat(CombatDecision::Attackers(_)))
                    })
                    .cloned()
                else {
                    if kind == "attempt-illegal-attack" {
                        return Err(
                            "attempt-illegal-attack: expected DeclareAttackers prompt".to_owned()
                        );
                    }
                    if expects_att_rejection {
                        self.last_action_rejected = Some(
                            "DeclareAttackers auto-skipped with no eligible attackers".to_owned(),
                        );
                        return Ok(());
                    }
                    return Err("expected DeclareAttackers prompt".to_owned());
                };
                let mut attacker_aliases = Vec::new();
                let mut inferred_defender_str: Option<String> = None;
                if let Some(s) = action.get("source").and_then(Value::as_str) {
                    attacker_aliases.push(s.to_owned());
                }
                if let Some(atts) = action.get("attackers").and_then(Value::as_array) {
                    let has_attacker_lhs = |aliases: &[String], lhs: &str| {
                        aliases.iter().any(|a| {
                            a.split_once("->")
                                .map_or(a.as_str(), |(existing_lhs, _)| existing_lhs.trim())
                                == lhs
                        })
                    };
                    for av in atts {
                        if let Some(s) = av.as_str() {
                            let lhs = s.split_once("->").map_or(s, |(l, _)| l.trim());
                            if has_attacker_lhs(&attacker_aliases, lhs) {
                                if self.strict_mode {
                                    return Err(format!(
                                        "strict mode: duplicate attacker '{lhs}' in declaration"
                                    ));
                                }
                            } else {
                                attacker_aliases.push(s.to_owned());
                            }
                        } else if let Some(obj) = av.as_object() {
                            let mut obj_target: Option<String> = None;
                            if let Some(tv) = obj.get("target").or_else(|| obj.get("defender")) {
                                if let Some(t) = tv.as_str() {
                                    if self.strict_mode
                                        && !self.players.contains_key(t)
                                        && self.object_of(t).is_err()
                                    {
                                        return Err(format!(
                                            "strict mode: attackers target '{t}' is not a declared player or object"
                                        ));
                                    }
                                    obj_target = Some(t.to_owned());
                                    if inferred_defender_str.is_none() {
                                        inferred_defender_str = Some(t.to_owned());
                                    }
                                } else if self.strict_mode {
                                    return Err(format!(
                                        "strict mode: attackers target must be a string, got {tv}"
                                    ));
                                }
                            }
                            if let Some(av_field) =
                                obj.get("attacker").or_else(|| obj.get("object"))
                            {
                                if let Some(s) = av_field.as_str() {
                                    if self.strict_mode && obj_target.is_some() && s.contains("->")
                                    {
                                        return Err(format!(
                                            "strict mode: attacker alias '{s}' cannot combine '->' with explicit 'target'"
                                        ));
                                    }
                                    let lhs = s.split_once("->").map_or(s, |(l, _)| l.trim());
                                    let entry = match obj_target {
                                        Some(ref t) => format!("{s}->{t}"),
                                        None => s.to_owned(),
                                    };
                                    if has_attacker_lhs(&attacker_aliases, lhs) {
                                        if self.strict_mode {
                                            return Err(format!(
                                                "strict mode: duplicate attacker '{lhs}' in declaration"
                                            ));
                                        }
                                    } else {
                                        attacker_aliases.push(entry);
                                    }
                                } else if self.strict_mode {
                                    return Err(format!(
                                        "strict mode: attacker alias must be a string, got {av_field}"
                                    ));
                                }
                            } else if self.strict_mode {
                                return Err(format!(
                                    "strict mode: attacker object entry missing 'attacker'/'object': {av}"
                                ));
                            }
                        } else if self.strict_mode {
                            return Err(format!(
                                "strict mode: attacker entry must be a string or object, got {av}"
                            ));
                        }
                    }
                }
                if let Some(ts) = action.get("targets").and_then(Value::as_array) {
                    for tv in ts {
                        if let Some(s) = tv.as_str() {
                            if self.players.contains_key(s) {
                                if inferred_defender_str.is_none() {
                                    inferred_defender_str = Some(s.to_owned());
                                }
                            } else {
                                if !attacker_aliases.iter().any(|a| a == s) {
                                    attacker_aliases.push(s.to_owned());
                                }
                            }
                        }
                    }
                }
                let desc_low_att = desc.to_ascii_lowercase();
                let explicit_attackers_field = action.get("attackers").is_some();
                if attacker_aliases.is_empty()
                    && !explicit_attackers_field
                    && !desc_low_att.contains("no attackers")
                    && !desc_low_att.contains("declares 0")
                    && let RuleFrame::Combat(CombatDecision::Attackers(att_frame)) = pending.frame()
                {
                    let eligible: Vec<ObjectId> = att_frame.eligible_attackers().to_vec();
                    let hinted_att: Vec<String> = eligible
                        .iter()
                        .filter_map(|&oid| {
                            if self.object_matches_hint(oid, &desc_low_att) {
                                self.alias_of_object(oid).as_deref().map(str::to_owned)
                            } else {
                                None
                            }
                        })
                        .collect();
                    if !hinted_att.is_empty() {
                        attacker_aliases = hinted_att;
                    } else {
                        attacker_aliases = eligible
                            .iter()
                            .filter_map(|&oid| {
                                self.alias_of_object(oid).as_deref().map(str::to_owned)
                            })
                            .collect();
                    }
                }
                let top_target_str = match action.get("target") {
                    Some(v) => match v.as_str() {
                        Some(s) => Some(s),
                        None if self.strict_mode => {
                            return Err(format!(
                                "strict mode: attack target must be a string, got {v}"
                            ));
                        }
                        None => None,
                    },
                    None => None,
                };
                let defender_str = top_target_str.or(inferred_defender_str.as_deref());
                let mut defending_pw = None;
                let defender = if let Some(ds) = defender_str {
                    if let Some(&seat) = self.players.get(ds) {
                        seat
                    } else if let Ok(pw_obj) = self.object_of(ds) {
                        defending_pw = Some(pw_obj.id());
                        self.game
                            .execution()
                            .battle_protector(pw_obj.id())
                            .or_else(|| pw_obj.controller())
                            .unwrap_or_else(|| {
                                self.players
                                    .values()
                                    .copied()
                                    .find(|&s| s != actor)
                                    .unwrap_or(actor)
                            })
                    } else if self.strict_mode {
                        return Err(format!(
                            "strict mode: attack target '{ds}' is not a declared player or object"
                        ));
                    } else {
                        self.players
                            .values()
                            .copied()
                            .find(|&s| s != actor)
                            .ok_or_else(|| "no defending player".to_owned())?
                    }
                } else {
                    self.players
                        .values()
                        .copied()
                        .find(|&s| s != actor)
                        .ok_or_else(|| "no defending player".to_owned())?
                };
                let mut decls = Vec::new();
                self.last_attackers.clear();
                for a in attacker_aliases {
                    let (att_alias, explicit_def) = match a.split_once("->") {
                        Some((lhs, rhs)) => (lhs.trim(), Some(rhs.trim())),
                        None => (a.as_str(), None),
                    };
                    let att_obj = self.object_of(att_alias)?;
                    let att_id = att_obj.id();
                    if let Some(cid) = att_obj.card_id() {
                        self.last_attackers.push(cid);
                    }
                    let (this_def, this_pw) = if let Some(ds) = explicit_def {
                        if let Some(&seat) = self.players.get(ds) {
                            (seat, None)
                        } else if let Ok(pw_obj) = self.object_of(ds) {
                            (
                                self.game
                                    .execution()
                                    .battle_protector(pw_obj.id())
                                    .or_else(|| pw_obj.controller())
                                    .unwrap_or(defender),
                                Some(pw_obj.id()),
                            )
                        } else if self.strict_mode {
                            return Err(format!(
                                "strict mode: attacker '{att_alias}' target '{ds}' is not a declared player or object"
                            ));
                        } else {
                            (defender, defending_pw)
                        }
                    } else if !self.strict_mode {
                        let att_low = att_alias.to_ascii_lowercase();
                        let per_att_seat = self.players.iter().find_map(|(pname, &seat)| {
                            let pl = pname.to_ascii_lowercase();
                            (desc_low_att.contains(&format!("{att_low} attacking player {pl}"))
                                || desc_low_att.contains(&format!("{att_low} attacks player {pl}"))
                                || desc_low_att.contains(&format!("{att_low} at player {pl}")))
                            .then_some(seat)
                        });
                        if let Some(seat) = per_att_seat {
                            (seat, None)
                        } else {
                            (defender, defending_pw)
                        }
                    } else {
                        (defender, defending_pw)
                    };
                    decls.push(AttackDeclaration {
                        attacker: att_id,
                        defender: this_def,
                        defending_planeswalker: this_pw,
                    });
                }
                if kind == "attempt-illegal-attack" && decls.is_empty() {
                    return Err(
                        "attempt-illegal-attack requires at least one attack declaration"
                            .to_owned(),
                    );
                }
                self.last_choice_accepted = Some(pending.chooser());
                self.blocked_attackers.clear();
                let desc_low = desc.to_ascii_lowercase();
                let reply_choice = if (desc_low.contains("in a band")
                    || desc_low.contains("attacking band"))
                    && let RuleFrame::Combat(CombatDecision::Attackers(att_frame)) = pending.frame()
                    && decls.len() >= 2
                {
                    let band_ids: Vec<ObjectId> = decls.iter().map(|d| d.attacker).collect();
                    if band_ids
                        .iter()
                        .any(|id| att_frame.banding_attackers().contains(id))
                    {
                        DecisionReply::DeclareBandedAttackers {
                            attackers: decls,
                            bands: vec![band_ids],
                        }
                    } else {
                        DecisionReply::DeclareAttackers(decls)
                    }
                } else {
                    DecisionReply::DeclareAttackers(decls)
                };
                let res = self.try_advance(
                    pending.chooser(),
                    GameCommand::Reply {
                        decision: pending.id(),
                        choice: reply_choice,
                    },
                );
                if let Err(e) = res {
                    if expects_att_rejection {
                        self.last_action_rejected = Some(e);
                    } else {
                        return Err(e);
                    }
                } else if let Some(cost_pending) = self.game.pending_decision().cloned()
                    && let RuleFrame::Combat(CombatDecision::Attackers(att_frame)) =
                        cost_pending.frame()
                    && let Some(attack_cost) = att_frame.payment()
                {
                    let req_cost = ManaCost {
                        generic: attack_cost.generic.clone(),
                        required: BTreeMap::new(),
                    };
                    if let Ok(mana) = self.build_mana_payment(actor, &req_cost) {
                        self.try_advance(
                            cost_pending.chooser(),
                            GameCommand::Reply {
                                decision: cost_pending.id(),
                                choice: DecisionReply::PayAttackCost {
                                    selected_objects: vec![],
                                    life_symbols: 0.into(),
                                    mana,
                                },
                            },
                        )?;
                        if kind == "attempt-illegal-attack" {
                            return Err("attempt-illegal-attack unexpectedly succeeded".to_owned());
                        }
                    } else if expects_att_rejection {
                        // Probe unpaid attack tax against the engine; if player cannot pay, the engine
                        // rejects the unpaid declaration and we back up to DeclareAttackers.
                        let probe = self.try_advance(
                            cost_pending.chooser(),
                            GameCommand::Reply {
                                decision: cost_pending.id(),
                                choice: DecisionReply::PayAttackCost {
                                    selected_objects: vec![],
                                    life_symbols: 0.into(),
                                    mana: ManaPayment {
                                        spend: Vec::new(),
                                        from_lots: BTreeMap::new(),
                                    },
                                },
                            },
                        );
                        if let Err(e) = probe {
                            self.last_action_rejected = Some(e);
                            self.try_advance(
                                cost_pending.chooser(),
                                GameCommand::Reply {
                                    decision: cost_pending.id(),
                                    choice: DecisionReply::RedeclareAttackers,
                                },
                            )?;
                        } else if kind == "attempt-illegal-attack" {
                            return Err("attempt-illegal-attack unexpectedly succeeded".to_owned());
                        }
                    }
                } else if kind == "attempt-illegal-attack" {
                    return Err("attempt-illegal-attack unexpectedly succeeded".to_owned());
                }
                self.place_attack_triggers(&hint)?;
            }
            "pay-attack-cost" => {
                // CR 508.1i-j: resume the same declaration after activating mana
                // abilities. Re-declaring here would discard its locked price.
                let actor = self.seat_of(actor_str)?;
                let (decision, cost) = self
                    .game
                    .pending_decision()
                    .and_then(|pending| {
                        if let RuleFrame::Combat(CombatDecision::Attackers(frame)) = pending.frame()
                            && pending.chooser() == actor
                            && let Some(cost) = frame.payment()
                        {
                            return Some((pending.id(), cost));
                        }
                        None
                    })
                    .ok_or_else(|| "expected the actor's attack payment window".to_owned())?;
                let mana = self.build_mana_payment(
                    actor,
                    &ManaCost {
                        generic: cost.generic.clone(),
                        required: BTreeMap::new(),
                    },
                )?;
                self.try_advance(
                    actor,
                    GameCommand::Reply {
                        decision,
                        choice: DecisionReply::PayAttackCost {
                            selected_objects: vec![],
                            life_symbols: 0.into(),
                            mana,
                        },
                    },
                )?;
                self.place_attack_triggers(&hint)?;
            }
            "declare-blockers" | "attempt-illegal-block" => {
                let actor = self.seat_of(actor_str)?;
                let wants_no_blockers = action.get("source").and_then(Value::as_str).is_none()
                    && action.get("target").and_then(Value::as_str).is_none()
                    && action
                        .get("targets")
                        .and_then(Value::as_array)
                        .is_none_or(|a| a.is_empty())
                    && action
                        .get("blockers")
                        .or_else(|| action.get("blocks"))
                        .and_then(Value::as_array)
                        .is_none_or(|a| a.is_empty());
                for _ in 0..48 {
                    if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty()
                    {
                        break;
                    }
                    if let Some(p) = self.game.pending_decision() {
                        if matches!(p.frame(), RuleFrame::Combat(CombatDecision::Blockers(_))) {
                            break;
                        }
                        if wants_no_blockers
                            && matches!(
                                p.frame(),
                                RuleFrame::Combat(CombatDecision::DamageAssignments(_))
                            )
                        {
                            break;
                        }
                        self.handle_pending_decision(None)?;
                    } else {
                        if wants_no_blockers
                            && self.game.turn().is_some_and(|t| {
                                matches!(
                                    t.position().step,
                                    Step::DeclareBlockers
                                        | Step::CombatDamage
                                        | Step::EndCombat
                                        | Step::PostcombatMain
                                )
                            })
                        {
                            break;
                        }
                        self.pass_priority()?;
                    }
                }
                let Some(pending) = self
                    .game
                    .pending_decision()
                    .filter(|p| matches!(p.frame(), RuleFrame::Combat(CombatDecision::Blockers(_))))
                    .cloned()
                else {
                    if kind == "attempt-illegal-block" {
                        return Err(
                            "attempt-illegal-block: expected DeclareBlockers prompt".to_owned()
                        );
                    }
                    if wants_no_blockers {
                        return Ok(());
                    }
                    if self.current_step_expects_rejection {
                        self.last_action_rejected = Some("no legal blockers available".to_owned());
                        return Ok(());
                    }
                    return Err("expected DeclareBlockers prompt".to_owned());
                };
                let mut decls = Vec::new();
                let mut proposed_blocks: Vec<(CardId, CardId)> = Vec::new();
                if let Some(blks) = action
                    .get("blockers")
                    .or_else(|| action.get("blocks"))
                    .and_then(Value::as_array)
                {
                    for bv in blks {
                        if let (Some(blk), Some(att)) = (
                            bv.get("blocker").and_then(Value::as_str),
                            bv.get("attacker").and_then(Value::as_str),
                        ) {
                            let (blk_id, blk_card) = {
                                let o = self.object_of(blk)?;
                                (o.id(), o.card_id())
                            };
                            let (att_id, att_card) = {
                                let o = self.object_of(att)?;
                                (o.id(), o.card_id())
                            };
                            if let (Some(att_c), Some(blk_c)) = (att_card, blk_card) {
                                proposed_blocks.push((att_c, blk_c));
                            }
                            decls.push(BlockDeclaration {
                                blocker: blk_id,
                                attacker: att_id,
                            });
                        }
                    }
                } else if let (Some(blk), Some(att)) = (
                    action.get("source").and_then(Value::as_str),
                    action.get("target").and_then(Value::as_str),
                ) {
                    let (blk_id, blk_card) = {
                        let o = self.object_of(blk)?;
                        (o.id(), o.card_id())
                    };
                    let (att_id, att_card) = {
                        let o = self.object_of(att)?;
                        (o.id(), o.card_id())
                    };
                    if let (Some(att_c), Some(blk_c)) = (att_card, blk_card) {
                        proposed_blocks.push((att_c, blk_c));
                    }
                    decls.push(BlockDeclaration {
                        blocker: blk_id,
                        attacker: att_id,
                    });
                } else if let Some(blk) = action.get("target").and_then(Value::as_str)
                    && let Some(&att_cid) = self.last_attackers.first()
                    && let Some(att_id) = self
                        .game
                        .execution()
                        .window()
                        .cards()
                        .current_identity(att_cid)
                {
                    let (blk_id, blk_card) = {
                        let o = self.object_of(blk)?;
                        (o.id(), o.card_id())
                    };
                    if let Some(blk_c) = blk_card {
                        proposed_blocks.push((att_cid, blk_c));
                    }
                    decls.push(BlockDeclaration {
                        blocker: blk_id,
                        attacker: att_id,
                    });
                } else if let Some(ts) = action.get("targets").and_then(Value::as_array) {
                    let desc_low_blk = desc.to_ascii_lowercase();
                    let blk_clause = desc_low_blk
                        .split("leaving ")
                        .next()
                        .unwrap_or(&desc_low_blk);
                    let chosen_att = self
                        .last_attackers
                        .iter()
                        .copied()
                        .filter_map(|cid| {
                            let aid = self
                                .game
                                .execution()
                                .window()
                                .cards()
                                .current_identity(cid)?;
                            let attacking_actor = self
                                .game
                                .execution()
                                .combat()
                                .and_then(|c| c.attacker(aid))
                                .is_some_and(|a| a.defender() == actor);
                            Some((cid, aid, attacking_actor))
                        })
                        .max_by_key(|(cid, _, attacking_actor)| {
                            let name_pos = self.card_names.get(cid).and_then(|n| {
                                let nl = n.to_ascii_lowercase();
                                let short = nl.split(',').next().unwrap_or(&nl);
                                blk_clause.find(&nl).or_else(|| blk_clause.find(short))
                            });
                            let alias_pos = self
                                .aliases
                                .iter()
                                .filter(|(_, c)| *c == cid)
                                .filter_map(|(al, _)| blk_clause.find(&al.to_ascii_lowercase()))
                                .min();
                            let earliest = match (name_pos, alias_pos) {
                                (Some(a), Some(b)) => Some(a.min(b)),
                                (Some(a), None) | (None, Some(a)) => Some(a),
                                (None, None) => None,
                            };
                            (
                                *attacking_actor,
                                earliest.is_some(),
                                earliest.map_or(0usize, |p| usize::MAX - p),
                            )
                        });
                    if let Some((att_cid, att_id, _)) = chosen_att {
                        for tv in ts {
                            if let Some(blk) = tv.as_str()
                                && let Ok(o) = self.object_of(blk)
                            {
                                let (blk_id, blk_card) = (o.id(), o.card_id());
                                if let Some(blk_c) = blk_card {
                                    proposed_blocks.push((att_cid, blk_c));
                                }
                                decls.push(BlockDeclaration {
                                    blocker: blk_id,
                                    attacker: att_id,
                                });
                            }
                        }
                    }
                }
                if kind == "attempt-illegal-block" && decls.is_empty() {
                    return Err(
                        "attempt-illegal-block requires at least one block declaration".to_owned(),
                    );
                }
                let chooser = if pending.chooser() == actor {
                    actor
                } else {
                    pending.chooser()
                };
                let res = self.try_advance(
                    chooser,
                    GameCommand::Reply {
                        decision: pending.id(),
                        choice: DecisionReply::DeclareBlockers(decls),
                    },
                );
                match res {
                    Ok(()) => {
                        if kind == "attempt-illegal-block" {
                            return Err("attempt-illegal-block unexpectedly succeeded".to_owned());
                        }
                        for (att_c, blk_c) in proposed_blocks {
                            self.blocked_attackers.entry(att_c).or_default().push(blk_c);
                        }
                        self.last_choice_accepted = Some(chooser);
                    }
                    Err(e) if self.current_step_expects_rejection => {
                        self.last_action_rejected = Some(e);
                    }
                    Err(e) => return Err(e),
                }
            }
            "assign-combat-damage" => {
                self.damage_assigned.clear();
                self.last_damage_dealt_to_card.clear();
                let desc_low_dmg = desc.to_ascii_lowercase();
                let mentions_first_strike = desc_low_dmg.contains("first-strike")
                    || desc_low_dmg.contains("first strike")
                    || desc_low_dmg.contains("double-strike")
                    || desc_low_dmg.contains("double strike");
                let wants_first_strike_only = (mentions_first_strike
                    && !desc_low_dmg.contains("regular"))
                    || self.next_step_is_assign_damage;
                let wants_both_damage_steps = !wants_first_strike_only;
                let start_pos = self.game.turn().map(|t| t.position());
                let started_in_damage_priority = self.game.turn().is_some_and(|t| {
                    t.position().step == Step::CombatDamage && t.stage() == TurnStage::Priority
                });
                let mut entered_new_damage_step = !started_in_damage_priority
                    && self
                        .game
                        .turn()
                        .is_some_and(|t| t.position().step == Step::CombatDamage);
                let mut handled_damage_decision = false;
                let mut damage_step_positions: Vec<_> = Vec::new();
                if entered_new_damage_step && let Some(sp) = start_pos {
                    damage_step_positions.push(sp);
                }
                for _ in 0..64 {
                    if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty()
                    {
                        break;
                    }
                    if let Some(p) = self.game.pending_decision() {
                        if self.next_step_orders_replacements
                            && matches!(
                                p.frame(),
                                RuleFrame::Damage(DamageDecision::Order(_))
                                    | RuleFrame::ZoneReplacement(_)
                                    | RuleFrame::ReplacementChooser(_)
                            )
                        {
                            break;
                        }
                        if matches!(
                            p.frame(),
                            RuleFrame::Combat(CombatDecision::DamageAssignments(_))
                                | RuleFrame::Damage(_)
                        ) {
                            handled_damage_decision = true;
                        }
                        if !self.handle_pending_decision(Some(&hint))? {
                            break;
                        }
                        continue;
                    }
                    if let Some(t) = self.game.turn() {
                        let pos = t.position();
                        if matches!(pos.step, Step::EndCombat | Step::PostcombatMain) {
                            break;
                        }
                        if pos.step == Step::CombatDamage && start_pos != Some(pos) {
                            entered_new_damage_step = true;
                            if !damage_step_positions.contains(&pos) {
                                damage_step_positions.push(pos);
                            }
                        }
                        let additional_pending = self
                            .game
                            .turn()
                            .is_some_and(|t| t.additional_damage_required());
                        let both_done = !wants_both_damage_steps
                            || (!additional_pending && !damage_step_positions.is_empty());
                        if pos.step == Step::CombatDamage
                            && t.stage() == TurnStage::Priority
                            && both_done
                            && (entered_new_damage_step || handled_damage_decision)
                            && (!started_in_damage_priority || start_pos != Some(pos))
                        {
                            break;
                        }
                        if t.stage() != TurnStage::Priority {
                            break;
                        }
                    }
                    self.pass_priority()?;
                    if let Some(t) = self.game.turn()
                        && t.position().step == Step::CombatDamage
                        && (!started_in_damage_priority || start_pos != Some(t.position()))
                    {
                        entered_new_damage_step = true;
                        let pos = t.position();
                        if !damage_step_positions.contains(&pos) {
                            damage_step_positions.push(pos);
                        }
                    }
                }
                self.last_step_hint = Some(hint.clone());
            }
            "advance-phase" => {
                let target_step = parse_step(
                    action
                        .get("phase")
                        .and_then(Value::as_str)
                        .ok_or_else(|| "advance-phase missing phase".to_owned())?,
                )?;
                let start_pos = self.game.turn().map(|t| t.position());
                let started_in_target = target_step == Step::Cleanup
                    && start_pos.is_some_and(|sp| sp.step == Step::Cleanup);
                let desc_low_adv = desc.to_ascii_lowercase();
                let wants_auto_combat = desc_low_adv.contains("no blockers")
                    || desc_low_adv.contains("no attackers")
                    || desc_low_adv.contains("declares 0")
                    || desc_low_adv.contains("attacks with ");
                for _ in 0..96 {
                    if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty()
                    {
                        break;
                    }
                    if target_step == Step::CombatDamage
                        && self.next_step_is_assign_damage
                        && matches!(
                            self.game.pending_decision().map(|p| p.frame()),
                            Some(RuleFrame::Combat(CombatDecision::DamageAssignments(_)))
                        )
                    {
                        break;
                    }
                    if !wants_auto_combat
                        && ((target_step == Step::DeclareAttackers
                            && matches!(
                                self.game.pending_decision().map(|p| p.frame()),
                                Some(RuleFrame::Combat(CombatDecision::Attackers(_)))
                            ))
                            || (target_step == Step::DeclareBlockers
                                && matches!(
                                    self.game.pending_decision().map(|p| p.frame()),
                                    Some(RuleFrame::Combat(CombatDecision::Blockers(_)))
                                )))
                    {
                        break;
                    }
                    if self.game.pending_decision().is_some() {
                        self.handle_pending_decision(Some(&hint))?;
                        continue;
                    }
                    if let Some(t) = self.game.turn()
                        && target_step == Step::Cleanup
                        && !started_in_target
                        && start_pos.is_some_and(|sp| t.position().number > sp.number)
                    {
                        // CR 514.3: Normal cleanup gives no priority and immediately rotates to
                        // the next turn; record rotation so a following `advance-to-next-turn`
                        // targeting that turn lands cleanly on it instead of skipping a full turn.
                        self.cleanup_just_rotated_to_turn = Some(t.position().number);
                        break;
                    }
                    if let Some(t) = self.game.turn()
                        && (t.position().step == target_step
                            || (target_step == Step::Untap && t.position().step == Step::Upkeep))
                        && (!started_in_target || start_pos != Some(t.position()))
                        && !(target_step == Step::CombatDamage
                            && !self.next_step_is_assign_damage
                            && t.additional_damage_required()
                            && ((!desc_low_adv.contains("first-strike")
                                && !desc_low_adv.contains("first strike"))
                                || desc_low_adv.contains("regular")))
                        && (self.preserve_step_entry_stack
                            || target_step == Step::Untap
                            || desc_low_adv.contains("attacks with ")
                            || self.game.execution().window().entries().is_empty())
                    {
                        break;
                    }
                    self.pass_priority()?;
                }
                // Handle inline prose cast in advance-phase (e.g., "Player A legally casts Kudo from exile ... and resolves it").
                if desc_low_adv.contains("casts ") && desc_low_adv.contains("from exile") {
                    let cast_actor = self
                        .players
                        .iter()
                        .find_map(|(pid, &seat)| {
                            desc_low_adv
                                .contains(&format!("player {}", pid.to_ascii_lowercase()))
                                .then_some((pid.clone(), seat))
                        })
                        .unwrap_or_else(|| {
                            (
                                "A".to_owned(),
                                self.game.execution().window().active_player(),
                            )
                        });
                    let exile_alias = self
                        .aliases
                        .keys()
                        .find(|al| {
                            let al_low = al.to_ascii_lowercase();
                            (desc_low_adv.contains(&al_low)
                                || self
                                    .aliases
                                    .get(*al)
                                    .and_then(|c| self.card_names.get(c))
                                    .is_some_and(|n| {
                                        let first = n.to_ascii_lowercase();
                                        let first = first.split([',', ' ']).next().unwrap_or("");
                                        first.len() >= 4 && desc_low_adv.contains(first)
                                    }))
                                && self
                                    .object_of(al)
                                    .is_ok_and(|o| o.zone() == ObjectZone::Exile)
                        })
                        .cloned();
                    if let Some(src_alias) = exile_alias {
                        let sub = serde_json::json!({
                            "kind": "cast-spell",
                            "actor": cast_actor.0,
                            "source": src_alias,
                            "from_zone": "EXILE",
                            "description": desc,
                        });
                        self.execute_action(&sub)?;
                        if desc_low_adv.contains("resolves") {
                            let before_turn_all = self.game.turn().map(|t| t.position().number);
                            self.resolve_stack(false, Some(&hint))?;
                            if let (Some(bt), Some(at)) = (
                                before_turn_all,
                                self.game.turn().map(|t| t.position().number),
                            ) && at > bt
                            {
                                self.cleanup_just_rotated_to_turn = Some(at);
                            }
                        }
                    }
                }
            }
            "advance-to-next-turn" => {
                self.last_step_hint = None;
                let start_turn = self.game.turn().map(|t| t.position().number).unwrap_or(0);
                let desc_low = desc.to_ascii_lowercase();
                let target_step = action
                    .get("phase")
                    .and_then(Value::as_str)
                    .map(parse_step)
                    .transpose()?
                    .unwrap_or_else(|| {
                        if desc_low.contains("declare attackers") {
                            Step::DeclareAttackers
                        } else if desc_low.contains("end step")
                            && !desc_low.contains("skipping")
                            && !desc_low.contains("before end step")
                            && !desc_low.contains("then advances to")
                        {
                            Step::End
                        } else if (desc_low.contains("upkeep")
                            && !desc_low.contains("draws")
                            && !desc_low.contains("passes")
                            && !desc_low.contains("main phase"))
                            || self.next_step_advances_before_main
                        {
                            Step::Upkeep
                        } else {
                            Step::PrecombatMain
                        }
                    });
                let repeat_upkeeps: usize = [
                    ("two of ", 2),
                    ("three of ", 3),
                    ("four of ", 4),
                    ("five of ", 5),
                    ("six of ", 6),
                    ("2 of ", 2),
                    ("3 of ", 3),
                    ("4 of ", 4),
                    ("5 of ", 5),
                ]
                .iter()
                .find_map(|&(pat, n)| {
                    (desc_low.contains(pat) && desc_low.contains("upkeep")).then_some(n)
                })
                .unwrap_or(1);
                let target_player = self
                    .players
                    .iter()
                    .filter_map(|(pid, &seat)| {
                        let pl = pid.to_ascii_lowercase();
                        let explicit_dest = [
                            format!("to player {pl}'s"),
                            format!("into player {pl}'s"),
                            format!("to {pl}'s next"),
                            format!("into {pl}'s"),
                            format!("of player {pl}'s upkeep"),
                        ];
                        explicit_dest
                            .iter()
                            .filter_map(|pat| desc_low.find(pat))
                            .min()
                            .map(|pos| (pos, seat))
                    })
                    .min_by_key(|(pos, _)| *pos)
                    .or_else(|| {
                        self.players
                            .iter()
                            .filter_map(|(pid, &seat)| {
                                let pl = pid.to_ascii_lowercase();
                                let generic = [
                                    format!("player {pl}'s turn"),
                                    format!("player {pl}'s next"),
                                    format!("player {pl}'s "),
                                ];
                                generic
                                    .iter()
                                    .filter_map(|pat| {
                                        let pos = desc_low.find(pat)?;
                                        if pos >= 5 && &desc_low[pos - 5..pos] == "past " {
                                            None
                                        } else {
                                            Some(pos)
                                        }
                                    })
                                    .min()
                                    .map(|pos| (pos, seat))
                            })
                            .min_by_key(|(pos, _)| *pos)
                    })
                    .map(|(_, seat)| seat);
                let mut seen_target_upkeep_turns: BTreeSet<u64> = BTreeSet::new();
                let max_iters = if repeat_upkeeps > 1 { 1024 } else { 256 };
                for _ in 0..max_iters {
                    if self.game.outcome().is_some() || !self.game.pending_eliminations().is_empty()
                    {
                        break;
                    }
                    let combat_prompt_at_target = repeat_upkeeps == 1
                        && matches!(
                            self.game.pending_decision().map(|p| p.frame()),
                            Some(RuleFrame::Combat(
                                CombatDecision::Attackers(_) | CombatDecision::Blockers(_)
                            ))
                        )
                        && self.game.turn().is_some_and(|t| {
                            t.position().number > start_turn
                                && target_player.is_none_or(|tp| {
                                    self.game.execution().window().active_player() == tp
                                })
                                && (t.position().step == target_step
                                    || target_step == Step::DeclareAttackers
                                    || target_step == Step::DeclareBlockers)
                        });
                    if combat_prompt_at_target {
                        break;
                    }
                    if self.game.pending_decision().is_some() {
                        self.handle_pending_decision(Some(&hint))?;
                        continue;
                    }
                    let rotated_same_turn = self.cleanup_just_rotated_to_turn == Some(start_turn)
                        && target_player
                            .is_some_and(|tp| self.game.execution().window().active_player() == tp);
                    if let Some(t) = self.game.turn()
                        && (t.position().number > start_turn
                            || (rotated_same_turn && t.position().number == start_turn))
                        && target_player
                            .is_none_or(|tp| self.game.execution().window().active_player() == tp)
                        && (t.position().step == target_step
                            || (repeat_upkeeps == 1
                                && target_player.is_none()
                                && t.position().number > start_turn + 1))
                    {
                        self.cleanup_just_rotated_to_turn = None;
                        if repeat_upkeeps > 1 {
                            seen_target_upkeep_turns.insert(t.position().number);
                            if seen_target_upkeep_turns.len() < repeat_upkeeps {
                                self.pass_priority()?;
                                continue;
                            }
                        }
                        let suspend_puts_only = desc_low.contains("triggers on the stack")
                            || desc_low.contains("trigger on the stack")
                            || desc_low.contains("put their upkeep");
                        if (target_step == Step::Upkeep
                            && (desc_low.contains("plays ")
                                || desc_low.contains("resolves")
                                || desc_low.contains("enters")
                                || desc_low.contains("removes time counter")
                                || desc_low.contains("removes the final time counter")
                                || desc_low.contains("removing the last time counter")
                                || (desc_low.contains("suspend") && !suspend_puts_only))
                            || (target_step == Step::End
                                && (desc_low.contains("resolve")
                                    || desc_low.contains("sacrificed"))))
                            && !self.game.execution().window().entries().is_empty()
                        {
                            let only_top = desc_low.contains("puts suspend's cast trigger")
                                || desc_low.contains("cast trigger on the stack")
                                || (self.next_step_casts_from_exile
                                    && (desc_low.contains("time counter")
                                        || desc_low.contains("suspend")));
                            self.resolve_stack(only_top, Some(&hint))?;
                        }
                        break;
                    }
                    self.pass_priority()?;
                }
                // Handle inline prose actions in advance-to-next-turn (e.g. "Player B plays b_land_hand",
                // or "Player A activates Gix ...").
                if desc_low.contains(" plays ") {
                    let active = self.game.execution().window().active_player();
                    let land_alias = self
                        .aliases
                        .keys()
                        .find(|al| {
                            desc_low.contains(&format!(" plays {}", al.to_ascii_lowercase()))
                                && self.object_of(al).is_ok_and(|o| {
                                    o.zone() == ObjectZone::Hand(active)
                                        && self
                                            .aliases
                                            .get(*al)
                                            .and_then(|c| self.programs.get(c))
                                            .is_some_and(|p| p.card_types.contains(&CardType::Land))
                                })
                        })
                        .cloned();
                    if let Some(land_al) = land_alias {
                        let _ = self.pass_until_actor_has_priority(active);
                        let land_id = self.object_of(&land_al)?.id();
                        self.try_advance(active, GameCommand::PlayLand { land: land_id })?;
                        let before_turn_all = self.game.turn().map(|t| t.position().number);
                        self.resolve_stack(false, Some(&hint))?;
                        if let (Some(bt), Some(at)) = (
                            before_turn_all,
                            self.game.turn().map(|t| t.position().number),
                        ) && at > bt
                        {
                            self.cleanup_just_rotated_to_turn = Some(at);
                        }
                    }
                }
                if desc_low.contains("activates ") {
                    let act_actor = self
                        .players
                        .iter()
                        .find_map(|(pid, &seat)| {
                            desc_low
                                .contains(&format!("player {} activates", pid.to_ascii_lowercase()))
                                .then_some((pid.clone(), seat))
                        })
                        .unwrap_or_else(|| {
                            let s = self.game.execution().window().active_player();
                            let pid = self
                                .players
                                .iter()
                                .find_map(|(k, &v)| (v == s).then(|| k.clone()))
                                .unwrap_or_else(|| "A".to_owned());
                            (pid, s)
                        });
                    let src_alias = self
                        .aliases
                        .keys()
                        .find(|al| {
                            let al_low = al.to_ascii_lowercase();
                            desc_low.contains(&format!("activates {al_low}"))
                                && self
                                    .object_of(al)
                                    .is_ok_and(|o| o.zone() == ObjectZone::Battlefield)
                        })
                        .cloned();
                    if let Some(src_al) = src_alias {
                        if matches!(
                            self.game.pending_decision().map(|p| p.frame()),
                            Some(RuleFrame::Combat(CombatDecision::Attackers(_)))
                        ) {
                            self.handle_pending_decision(Some(&hint))?;
                        }
                        let opp_pid = self
                            .players
                            .iter()
                            .find_map(|(k, &v)| (v != act_actor.1).then(|| k.clone()));
                        let mut sub = serde_json::json!({
                            "kind": "activate-ability",
                            "actor": act_actor.0,
                            "source": src_al,
                            "description": desc,
                        });
                        if let Some(opp) = opp_pid {
                            sub["target"] = Value::String(opp);
                        }
                        self.execute_action(&sub)?;
                        let before_turn_all = self.game.turn().map(|t| t.position().number);
                        self.resolve_stack(false, Some(&hint))?;
                        if let (Some(bt), Some(at)) = (
                            before_turn_all,
                            self.game.turn().map(|t| t.position().number),
                        ) && at > bt
                        {
                            self.cleanup_just_rotated_to_turn = Some(at);
                        }
                    }
                }
            }
            "player-leaves-game" => {
                let actor = self.seat_of(actor_str)?;
                self.try_advance(actor, GameCommand::Concede)?;
                while matches!(
                    self.game.pending_decision().map(|d| d.frame()),
                    Some(RuleFrame::Triggers(_) | RuleFrame::TriggerTarget(_))
                ) {
                    if !self.handle_pending_decision(Some(&hint))? {
                        break;
                    }
                }
                let desc_low_leave = desc.to_ascii_lowercase();
                if desc_low_leave.contains("turn advances to player ")
                    || desc_low_leave.contains("advances to player ")
                {
                    let target_seat = self.players.iter().find_map(|(name, &seat)| {
                        let pat = format!("advances to player {}", name.to_ascii_lowercase());
                        desc_low_leave.contains(&pat).then_some(seat)
                    });
                    if let Some(target_seat) = target_seat {
                        let needs_intervening = desc_low_leave.contains("intervening turn")
                            || desc_low_leave.contains("untapped");
                        let mut saw_other_active = !needs_intervening;
                        let mut guard = 0usize;
                        while guard < 600 && self.game.outcome().is_none() {
                            let cur_active = self.game.execution().window().active_player();
                            if cur_active != target_seat && cur_active != actor {
                                saw_other_active = true;
                            }
                            if saw_other_active
                                && cur_active == target_seat
                                && self.game.turn().map(|t| t.position().step)
                                    == Some(Step::PrecombatMain)
                            {
                                break;
                            }
                            guard += 1;
                            if self.game.pending_decision().is_some() {
                                if !self.handle_pending_decision(Some(&hint))? {
                                    break;
                                }
                                continue;
                            }
                            self.pass_priority()?;
                        }
                    }
                }
            }
            other => {
                return Err(format!("unsupported action kind '{other}'"));
            }
        }
        Ok(())
    }
}
