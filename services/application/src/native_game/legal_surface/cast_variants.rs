//! Keep the exact engine-accepted face, objects and mana plan together.
use super::*;
use spellwake_engine::program::ConditionalCastCost as Conditional;

#[allow(clippy::too_many_arguments)]
pub(super) fn probe_spell_object(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    zone: PlayerZoneKind,
    native_prog: Option<&Program>,
    evaluated: Option<&EvaluatedCharacteristics>,
    mana_sources: &[ManaSourceInfo],
    candidate_targets: &[PlayerTarget],
    own_hand_handles: &[PlayerHandle],
    own_graveyard_handles: &[PlayerHandle],
    own_battlefield_objects: &[&PlayerObject],
) -> Option<CastableSpell> {
    let primary = probe_primary_cast(
        scope,
        snapshot,
        object,
        zone,
        native_prog,
        mana_sources,
        candidate_targets,
        own_hand_handles,
        own_graveyard_handles,
        own_battlefield_objects,
    );
    let Some(prog) = native_prog else {
        return primary;
    };
    let base = object_mana_cost(object, native_prog)
        .with_extra_generic(commander_tax_generic(object, zone));
    let mut variants = Variants {
        scope,
        snapshot,
        object,
        zone,
        mana_sources,
        targets: candidate_targets,
        first: primary,
        options: Vec::new(),
    };
    if let Some(first) = &variants.first {
        if first.modes.is_some() || !first.x_resources.is_empty() || first.kicker_options.is_some()
        {
            return variants.first;
        }
        if first.x_choices.is_some() {
            if let Some(evaluated) = evaluated {
                variants.compound(
                    prog,
                    &base,
                    own_hand_handles,
                    own_graveyard_handles,
                    own_battlefield_objects,
                    evaluated,
                );
            }
            let mut spell = variants.first?;
            if !variants.options.is_empty() {
                spell.cost_options = Some(variants.options);
            }
            return Some(spell);
        }
        if let Some(opts) = &first.cost_options {
            variants.options.clone_from(opts);
        } else {
            variants.options.push(spell_to_cost_option(
                "normal".into(),
                "Cast normally".into(),
                first,
                first.resources.clone(),
            ));
        }
    }
    if let Some(evaluated) = evaluated {
        variants.compound(
            prog,
            &base,
            own_hand_handles,
            own_graveyard_handles,
            own_battlefield_objects,
            evaluated,
        );
    }
    // A promise can change which targets are legal. Probe the complete cast
    // independently for each opponent, including when no ordinary cast exists.
    if prog.gift.is_some()
        && !base.has_x
        && let Ok(opponents) = scope.source.execution().opponents_of(scope.binding.actor)
    {
        for (index, seat) in scope.binding.seats.iter().enumerate() {
            if !opponents.contains(&seat.native_seat) {
                continue;
            }
            let Some(spell) = action_mana_plans(scope, &base, snapshot, mana_sources)
                .into_iter()
                .find_map(|plan| {
                    probe_cast_with_resources_observing(
                        scope,
                        object,
                        zone,
                        &object_cost_text(object),
                        &plan,
                        None,
                        false,
                        None,
                        false,
                        &[],
                        candidate_targets,
                        Some(seat.seat_id),
                        None,
                        &[],
                        &mut false,
                    )
                })
            else {
                continue;
            };
            variants.options.push(spell_to_cost_option(
                format!("gift-{index}"),
                "Promise gift".into(),
                &spell,
                vec![],
            ));
            variants.first.get_or_insert(spell);
        }
    }
    // The mana solver's preferred payment is only one possible choice. Keep
    // the exact side assignment with each complete, independently legal cast.
    if !base.hybrid.is_empty()
        && !base.has_x
        && zone == PlayerZoneKind::Hand
        && variants.options.len() == 1
        && variants.options[0].id == "normal"
        && variants.options[0].resources.is_empty()
        && variants.options[0].slots.is_none()
        && !variants.options[0].hybrid_choices.is_empty()
    {
        let mut prices = BTreeSet::new();
        let mut payments = Vec::new();
        for (branch, (concrete, sides)) in hybrid_costs(&base).into_iter().enumerate() {
            let text = hybrid_payment_text(&base, &concrete, &sides);
            if prices.contains(&text) || text.len() > 240 {
                continue;
            }
            for mut plan in action_mana_plans(scope, &concrete, snapshot, mana_sources) {
                plan.hybrid_choices.clone_from(&sides);
                if let Some(spell) = probe_cast_with_resources_simple(
                    scope,
                    object,
                    zone,
                    &text,
                    &plan,
                    None,
                    false,
                    None,
                    false,
                    &[],
                    candidate_targets,
                ) {
                    prices.insert(text);
                    payments.push(spell_to_cost_option(
                        format!("payment-{branch}"),
                        "Pay".into(),
                        &spell,
                        Vec::new(),
                    ));
                    break;
                }
            }
        }
        if !payments.is_empty() {
            variants.options = payments;
        }
    }
    if let Some(adv) = &prog.adventure {
        variants.add(
            "Adventure",
            &program_mana_cost(adv),
            None,
            true,
            false,
            vec![],
        );
    }
    if let Some(split) = &prog.split {
        let left = program_mana_cost(&split.left);
        let right = program_mana_cost(&split.right);
        let names = object.split_faces.as_ref();
        variants.face(
            names.map_or("Left half", |faces| faces[0].name.as_str()),
            &left,
            PlayerCastFace::SplitLeft,
        );
        variants.face(
            names.map_or("Right half", |faces| faces[1].name.as_str()),
            &right,
            PlayerCastFace::SplitRight,
        );
        if split.fuse {
            variants.face(
                "Fuse both halves",
                &left.with_extra_cost(&right),
                PlayerCastFace::SplitBoth,
            );
        }
        for (idx, extra) in split.extra_faces.iter().enumerate() {
            if let Ok(index) = u8::try_from(idx) {
                variants.face(
                    &format!("Face {}", idx + 3),
                    &program_mana_cost(extra),
                    PlayerCastFace::SplitExtra { index },
                );
            }
        }
    }
    if let Some(back) = &prog.modal_back
        && !back.card_types.contains(&CardType::Land)
    {
        variants.face(
            "Cast back face",
            &program_mana_cost(back),
            PlayerCastFace::ModalBack,
        );
    }
    if let Some(disturb) = &prog.disturb
        && zone == PlayerZoneKind::Graveyard
    {
        variants.face(
            "Disturb",
            &ParsedManaCost::from_native(&disturb.cost, &[], 0),
            PlayerCastFace::Disturb,
        );
    }
    if let Some(proto) = &prog.prototype {
        variants.face(
            "Prototype",
            &program_mana_cost(proto),
            PlayerCastFace::Prototype,
        );
    }
    if let Some(condition) = &prog.conditional_cost {
        let mut prices = vec![ParsedManaCost::default()];
        match condition {
            Conditional::MutateHybrid(costs) | Conditional::MayhemHybrid(costs) => {
                prices.extend(costs.iter().map(|c| ParsedManaCost::from_native(c, &[], 0)))
            }
            Conditional::Mutate(mana)
            | Conditional::Mayhem(mana)
            | Conditional::ControlsCommander(mana)
            | Conditional::Prowl(mana)
            | Conditional::Spectacle(mana)
            | Conditional::Evoke(mana)
            | Conditional::Condition { mana, .. }
            | Conditional::Surge { mana, .. }
            | Conditional::Freerunning { mana, .. }
            | Conditional::Bestow { mana, .. }
            | Conditional::Overload { mana, .. }
            | Conditional::Cleave { mana, .. }
            | Conditional::EndStep { mana, .. }
            | Conditional::EndStepExtra { mana, .. } => {
                prices.push(ParsedManaCost::from_native(mana, &[], 0))
            }
            _ => {}
        }
        for price in prices {
            variants.add("Alternative cost", &price, None, false, true, vec![]);
        }
    }
    variants.resources(
        prog,
        &base,
        own_battlefield_objects,
        own_hand_handles,
        own_graveyard_handles,
    );
    let mut first = variants.first?;
    variants
        .options
        .truncate(crate::player_wire::MAX_PLAYER_ITEMS);
    if variants.options.len() > 1
        || variants
            .options
            .first()
            .is_some_and(|o| o.id != "normal" || !o.hybrid_choices.is_empty())
    {
        first.cost_options = Some(variants.options);
    }
    Some(first)
}

use crate::player_wire::{PlayerAdditionalCost, PlayerCastIntent};
use spellwake_engine::activated::{ExtraActivationCost as Extra, SourceActivationCost};
use spellwake_engine::program::AdditionalCastCost as Additional;

impl Variants<'_, '_> {
    /// Keep object choices, X, and all price components on the same engine witness.
    fn quote(
        &mut self,
        label: String,
        cost: &ParsedManaCost,
        x: Option<u32>,
        intent: Option<PlayerCastIntent>,
        additional: &[PlayerAdditionalCost],
        resources: Vec<PlayerCastResource>,
    ) -> bool {
        if self.options.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
            return false;
        }
        let sources: Vec<_> = self
            .mana_sources
            .iter()
            .filter(|s| !resources.iter().any(|r| r.source() == &s.source))
            .cloned()
            .collect();
        let plans = if intent.as_ref().is_some_and(|i| i.open_mana_window) {
            vec![ManaPlan::free()]
        } else {
            action_mana_plans(self.scope, cost, self.snapshot, &sources)
        };
        let Some(spell) = plans.into_iter().find_map(|plan| {
            variable_spell(
                self.scope,
                self.snapshot,
                self.object,
                self.zone,
                native_program(self.scope, &self.object.handle),
                &cost.format_mana_text(),
                &plan,
                &resources,
                self.targets,
                GroupPrice {
                    mode_slots: &[],
                    intent: intent.as_ref(),
                    additional,
                    x,
                },
            )
            .or_else(|| {
                probe_cast_with_resources_observing(
                    self.scope,
                    self.object,
                    self.zone,
                    &cost.format_mana_text(),
                    &plan,
                    None,
                    false,
                    x,
                    false,
                    &resources,
                    self.targets,
                    None,
                    intent.as_ref(),
                    additional,
                    &mut false,
                )
            })
            .or_else(|| {
                probe_announced_groups(
                    self.scope,
                    self.snapshot,
                    self.object,
                    self.zone,
                    native_program(self.scope, &self.object.handle),
                    &cost.format_mana_text(),
                    &plan,
                    &resources,
                    self.targets,
                    &mut false,
                    GroupPrice {
                        mode_slots: &[],
                        intent: intent.as_ref(),
                        additional,
                        x,
                    },
                )
            })
        }) else {
            return false;
        };
        let mut option = spell_to_cost_option(
            format!("price-{}", self.options.len()),
            label,
            &spell,
            resources,
        );
        option.x = x;
        self.first.get_or_insert(spell);
        self.options.push(option);
        true
    }

    fn compound(
        &mut self,
        prog: &Program,
        base: &ParsedManaCost,
        hand: &[PlayerHandle],
        grave: &[PlayerHandle],
        battlefield: &[&PlayerObject],
        evaluated: &EvaluatedCharacteristics,
    ) {
        use spellwake_engine::characteristics::{SpellCostModifier, StaticContinuousAbility};
        let game = self.scope.source.execution();
        let Ok(id) = self.scope.object(&self.object.handle) else {
            return;
        };
        if !base.has_x
            && base.generic > 0
            && game.spell_has_assist(prog, id, self.scope.binding.actor, evaluated)
        {
            let mut minimum = base.clone();
            minimum.generic = 0;
            if solve_mana_plan(&minimum, self.snapshot, self.mana_sources).is_some() {
                for (idx, seat) in self.scope.binding.seats.iter().enumerate() {
                    if seat.native_seat == self.scope.binding.actor {
                        continue;
                    }
                    let intent = PlayerCastIntent {
                        assistant_seat_id: Some(seat.seat_id),
                        open_mana_window: true,
                        ..Default::default()
                    };
                    let label = if self.scope.binding.seats.len() == 2 {
                        "Ask for help".into()
                    } else {
                        format!("Ask player {} for help", idx + 1)
                    };
                    self.quote(label, base, None, Some(intent), &[], vec![]);
                }
            }
        }
        let xs = if base.has_x {
            self.first
                .as_ref()
                .and_then(|s| s.x_choices.as_ref())
                .into_iter()
                .flatten()
                .map(|p| Some(p.x))
                .collect::<Vec<_>>()
        } else {
            vec![None]
        };

        // Reductions can make previously unaffordable counter payments legal.
        // Compose the choices first, then verify each complete announcement.
        let mut reductions = vec![];
        let mut counters = vec![];
        for object in battlefield {
            let Some(perm) = native_characteristics(self.scope, Some(evaluated), &object.handle)
            else {
                continue;
            };
            for rule in perm.active_battlefield_rules() {
                let StaticContinuousAbility::CostModifier { modifier, .. } = rule else {
                    continue;
                };
                match modifier {
                    SpellCostModifier::OptionalPayLifeColorDiscount { life, color, .. } => {
                        if !reductions.iter().any(|(h, _, _)| h == &object.handle) {
                            reductions.push((
                                object.handle.clone(),
                                *life,
                                wire_mana_color(*color),
                            ));
                        }
                    }
                    SpellCostModifier::OptionalVariableManaForCounters { .. }
                        if !counters.contains(&object.handle) =>
                    {
                        counters.push(object.handle.clone());
                    }
                    _ => {}
                }
            }
        }
        if !counters.is_empty() || !reductions.is_empty() {
            let multiple = counters.len() + reductions.len() > 1;
            let mut attempts = 0;
            let limit = if multiple {
                256
            } else {
                crate::player_wire::MAX_PLAYER_ITEMS
            };
            'values: for &x in &xs {
                let mut branches = vec![(
                    base.with_x(x.unwrap_or(0)),
                    PlayerCastIntent::default(),
                    String::new(),
                )];
                for (idx, (source, life, color)) in reductions.iter().enumerate() {
                    for (mut price, mut intent, label) in branches.clone() {
                        if attempts >= limit {
                            break 'values;
                        }
                        attempts += 1;
                        if let Some(pip) = price.colored.get_mut(color) {
                            *pip = pip.saturating_sub(1);
                        }
                        if intent.life_source.is_none() {
                            intent.life_source = Some(source.clone());
                        } else {
                            intent.extra_life_sources.push(source.clone());
                        }
                        let mut title = if label.is_empty() {
                            format!("Pay {life} life")
                        } else {
                            format!("{label} + {life} life")
                        };
                        if reductions.len() > 1 {
                            title.push_str(&format!(
                                " ({} {})",
                                object_display_name(self.snapshot, source),
                                idx + 1
                            ));
                        }
                        self.quote(title.clone(), &price, x, Some(intent.clone()), &[], vec![]);
                        // Two reductions can work even when neither can pay alone.
                        branches.push((price, intent, title));
                    }
                }
                for (idx, source) in counters.iter().enumerate() {
                    let prev = branches.clone();
                    let bounds = prev
                        .iter()
                        .map(|(price, _, _)| {
                            let variable = ParsedManaCost {
                                has_x: true,
                                x_count: 1,
                                ..price.clone()
                            };
                            max_affordable_x(&variable, self.snapshot, self.mana_sources)
                        })
                        .collect::<Vec<_>>();
                    let mut enabled = vec![true; prev.len()];
                    for amount in 1..=bounds.iter().copied().max().unwrap_or(0) {
                        for (i, (price, base_intent, label)) in prev.iter().enumerate() {
                            if !enabled[i] || bounds[i] < amount {
                                continue;
                            }
                            if attempts >= limit {
                                break 'values;
                            }
                            attempts += 1;
                            let mut intent = base_intent.clone();
                            if intent.counter_source.is_none() {
                                intent.counter_source = Some(source.clone());
                                intent.counter_mana = Some(amount);
                            } else {
                                intent.extra_counter_payments.push((source.clone(), amount));
                            }
                            let mut title = if label.is_empty() {
                                String::new()
                            } else {
                                format!("{label} · ")
                            };
                            title.push_str(&format!(
                                "Add {amount} counter{}",
                                if amount == 1 { "" } else { "s" }
                            ));
                            if counters.len() > 1 {
                                title.push_str(&format!(
                                    " ({} {})",
                                    object_display_name(self.snapshot, source),
                                    idx + 1
                                ));
                            }
                            let cost = price.clone().with_extra_generic(amount);
                            if self.quote(
                                title.clone(),
                                &cost,
                                x,
                                Some(intent.clone()),
                                &[],
                                vec![],
                            ) {
                                if idx + 1 < counters.len() {
                                    branches.push((cost, intent, title));
                                }
                            } else {
                                enabled[i] = false;
                            }
                        }
                        if !enabled.iter().any(|x| *x) {
                            break;
                        }
                    }
                }
            }
        }
        for (idx, choice) in prog.additional_cast_costs.iter().enumerate() {
            if let Additional::Multikicker(mana) = choice
                && kicker_changes_targets(prog)
                && let Ok(index) = u16::try_from(idx)
            {
                let step = ParsedManaCost::from_native(mana, &[], 0);
                for &x in &xs {
                    let mut cost = base.with_x(x.unwrap_or(0));
                    for times in 1..=self.targets.len().min(24) {
                        cost = cost.with_extra_cost(&step);
                        let Ok(count) = RulesCount::try_from(times.to_string()) else {
                            break;
                        };
                        if !self.quote(
                            format!("Kicked ×{times}"),
                            &cost,
                            x,
                            None,
                            &[PlayerAdditionalCost {
                                index,
                                times: count,
                            }],
                            vec![],
                        ) {
                            break;
                        }
                    }
                }
                continue;
            }
            let (label, price, extra) = match choice {
                Additional::Kicker(mana) if base.has_x || kicker_changes_targets(prog) => {
                    ("Kicker", mana, &[][..])
                }
                Additional::Buyback(mana) => ("Buyback", mana, &[][..]),
                Additional::KickerExtra { mana, extra } => ("Kicker", mana, extra.as_slice()),
                Additional::BuybackExtra { mana, extra } => ("Buyback", mana, extra.as_slice()),
                _ => continue,
            };
            let Ok(index) = u16::try_from(idx) else {
                continue;
            };
            let Ok(times) = RulesCount::try_from("1".to_owned()) else {
                continue;
            };
            let additional = [PlayerAdditionalCost { index, times }];
            let combined = base.with_extra_cost(&ParsedManaCost::from_native(price, &[], 0));
            for &x in &xs {
                let cost = combined.with_x(x.unwrap_or(0));
                let reveal = extra.iter().find_map(|c| match c {
                    Extra::RevealHand {
                        count: Some(count),
                        allow_controlled,
                        whole_hand: false,
                        ..
                    } => Some((usize::from(count.get()), *allow_controlled)),
                    _ => None,
                });
                if extra.iter().any(|c| {
                    matches!(
                        c,
                        Extra::SourceAction(SourceActivationCost::ChooseCreatureType)
                    )
                }) {
                    let Some((count, controlled)) = reveal else {
                        continue;
                    };
                    let mut by_type = BTreeMap::<_, Vec<PlayerHandle>>::new();
                    for h in hand
                        .iter()
                        .chain(battlefield.iter().filter(|_| controlled).map(|o| &o.handle))
                        .filter(|h| *h != &self.object.handle)
                    {
                        let Some(view) = native_characteristics(self.scope, Some(evaluated), h)
                        else {
                            continue;
                        };
                        if !view.has_type(CardType::Creature) {
                            continue;
                        }
                        for &ty in &view.current_creature_subtypes {
                            by_type.entry(ty).or_default().push(h.clone());
                        }
                    }
                    for (ty, mut pool) in by_type {
                        if pool.len() < count {
                            continue;
                        }
                        let Some(name) = game.creature_vocabulary().label(ty) else {
                            continue;
                        };
                        let intent = PlayerCastIntent {
                            creature_type: Some(name.to_owned()),
                            ..Default::default()
                        };
                        let resources = pool
                            .iter()
                            .take(count)
                            .cloned()
                            .map(|source| PlayerCastResource::ExtraCost { source })
                            .collect();
                        if self.quote(
                            format!("Behold {count} · {name}"),
                            &cost,
                            x,
                            Some(intent),
                            &additional,
                            resources,
                        ) && let Some(last) = self.options.last_mut()
                        {
                            pool.retain(|h| !last.pay_sources.contains(h));
                            last.candidates = pool;
                        }
                    }
                    continue;
                }
                if !extra.iter().any(Extra::uses_selected_objects) {
                    let title = extra
                        .iter()
                        .find_map(|c| match c {
                            Extra::PayLife(spellwake_engine::activated::ExtraLifeCost::Fixed(
                                n,
                            )) => Some(format!("{label} · Pay {n} life")),
                            _ => None,
                        })
                        .unwrap_or_else(|| label.into());
                    self.quote(title, &cost, x, None, &additional, vec![]);
                } else {
                    let mut branches = vec![];
                    collect_extra_cast_branches(
                        extra,
                        &self.object.handle,
                        hand,
                        grave,
                        battlefield,
                        &mut branches,
                        &mut vec![],
                    );
                    for (verb, pool) in branches {
                        let start = self.options.len();
                        for source in pool {
                            if !self.quote(
                                format!("{label} · {verb}"),
                                &cost,
                                x,
                                None,
                                &additional,
                                vec![PlayerCastResource::ExtraCost {
                                    source: source.clone(),
                                }],
                            ) {
                                continue;
                            }
                            // Share a picker only when the entire remaining quote
                            // is identical, including taps and legal targets.
                            let Some(mut row) = self.options.pop() else {
                                continue;
                            };
                            let same = self.options[start..].iter_mut().find(|other| {
                                let mut normalized = row.clone();
                                normalized.id.clone_from(&other.id);
                                normalized.resources.clone_from(&other.resources);
                                normalized.candidates.clone_from(&other.candidates);
                                **other == normalized
                            });
                            if let Some(group) = same {
                                if !group.candidates.contains(&source) {
                                    group.candidates.push(source);
                                }
                            } else {
                                row.candidates.push(source);
                                self.options.push(row);
                            }
                        }
                        if self.options.len() > start + 1 {
                            for option in &mut self.options[start..] {
                                let name =
                                    object_display_name(self.snapshot, &option.candidates[0]);
                                option.label = format!("{label} · {verb} {name}")
                                    .chars()
                                    .take(256)
                                    .collect();
                            }
                        }
                    }
                }
            }
        }
    }
}

pub(super) fn probe_prepared(
    scope: &NativeScope<'_>,
    snapshot: &PlayerSnapshot,
    object: &PlayerObject,
    spell: &Program,
    mana_sources: &[ManaSourceInfo],
    targets: &[PlayerTarget],
) -> Option<CastableSpell> {
    let mut variants = Variants {
        scope,
        snapshot,
        object,
        zone: PlayerZoneKind::Battlefield,
        mana_sources,
        targets,
        first: None,
        options: Vec::new(),
    };
    variants.face(
        "Cast prepared spell",
        &program_mana_cost(spell),
        PlayerCastFace::Prepare,
    );
    let mut first = variants.first?;
    first.cost_options = Some(variants.options);
    Some(first)
}

struct Variants<'a, 's> {
    scope: &'a NativeScope<'s>,
    snapshot: &'a PlayerSnapshot,
    object: &'a PlayerObject,
    zone: PlayerZoneKind,
    mana_sources: &'a [ManaSourceInfo],
    targets: &'a [PlayerTarget],
    first: Option<CastableSpell>,
    options: Vec<crate::player_wire::PlayerCastCostOption>,
}

impl Variants<'_, '_> {
    fn face(&mut self, label: &str, price: &ParsedManaCost, face: PlayerCastFace) {
        self.add(label, price, Some(face), false, false, vec![]);
    }

    fn add(
        &mut self,
        label: &str,
        price: &ParsedManaCost,
        face: Option<PlayerCastFace>,
        adventure: bool,
        alternative: bool,
        resources: Vec<PlayerCastResource>,
    ) -> bool {
        if self.options.len() >= crate::player_wire::MAX_PLAYER_ITEMS {
            return false;
        }
        let tax = commander_tax_generic(self.object, self.zone);
        let price =
            &price
                .clone()
                .with_extra_generic(if adventure || face.is_some() || alternative {
                    tax
                } else {
                    0
                });
        let sources;
        let mana_sources = if resources.is_empty() {
            self.mana_sources
        } else {
            sources = self
                .mana_sources
                .iter()
                .filter(|mana| !resources.iter().any(|r| r.source() == &mana.source))
                .cloned()
                .collect::<Vec<_>>();
            &sources
        };
        let spell = action_mana_plans(self.scope, price, self.snapshot, mana_sources)
            .into_iter()
            .find_map(|plan| {
                let text = price.format_mana_text();
                let spell = probe_cast_with_resources_simple(
                    self.scope,
                    self.object,
                    self.zone,
                    &text,
                    &plan,
                    face,
                    adventure,
                    None,
                    alternative,
                    &resources,
                    self.targets,
                );
                spell.or_else(|| {
                    if face != Some(PlayerCastFace::SplitBoth) {
                        return None;
                    }
                    let split = native_program(self.scope, &self.object.handle)?
                        .split
                        .as_deref()?;
                    let mut slots = Vec::new();
                    for half in [&split.left, &split.right] {
                        let spellwake_engine::program::ProgramKind::Spell(def) = &half.kind else {
                            return None;
                        };
                        let clauses = def
                            .body
                            .instructions
                            .iter()
                            .filter(|i| {
                                matches!(
                                    i,
                                    spellwake_engine::program::Instruction::FixedTargetClause(_)
                                )
                            })
                            .count();
                        let required = clauses.max(usize::from(!matches!(
                            def.body.target,
                            spellwake_engine::program::BodyTarget::None
                        )));
                        slots.extend((0..required).map(|_| self.targets.to_vec()));
                    }
                    if !(2..=8).contains(&slots.len()) {
                        return None;
                    }
                    probe_target_groups(
                        self.scope,
                        self.snapshot,
                        self.object,
                        self.zone,
                        &text,
                        &plan,
                        &resources,
                        self.targets,
                        &mut false,
                        false,
                        slots,
                        face,
                        adventure,
                        alternative,
                        &[],
                        GroupPrice::default(),
                    )
                })
            });
        let Some(spell) = spell else {
            return false;
        };
        let id = format!("variant-{}", self.options.len());
        let option = spell_to_cost_option(id, label.chars().take(240).collect(), &spell, resources);
        if self.options.iter().any(|other| {
            other.intent == option.intent
                && other.additional == option.additional
                && other.gift_recipient_seat_id == option.gift_recipient_seat_id
                && other.face == option.face
                && other.adventure == option.adventure
                && other.use_alternative == option.use_alternative
                && other.hybrid_choices == option.hybrid_choices
                && other.resources == option.resources
                && other.payment == option.payment
        }) {
            return true;
        }
        self.first.get_or_insert(spell);
        self.options.push(option);
        true
    }

    fn resources(
        &mut self,
        prog: &Program,
        base: &ParsedManaCost,
        battlefield: &[&PlayerObject],
        hand: &[PlayerHandle],
        graveyard: &[PlayerHandle],
    ) {
        use PlayerCastResource as Resource;
        use spellwake_engine::characteristics::KeywordAbility;
        use spellwake_engine::program::CastReduction;
        let keywords = &prog.printed_keywords;
        let convoke = keywords.contains(&KeywordAbility::Convoke);
        let improvise = keywords.contains(&KeywordAbility::Improvise);
        let bargain = keywords.contains(&KeywordAbility::Bargain);
        if convoke || improvise {
            self.tap_payments(base, battlefield, convoke, improvise);
        }
        if self.zone == PlayerZoneKind::Graveyard
            && let Some(fb) = &prog.flashback
        {
            let cost = ParsedManaCost::from_native(fb, &[], 0);
            for (tap, required) in [
                (true, prog.flashback_tap_white_creatures),
                (false, prog.flashback_sacrifice_creatures),
            ] {
                if required == 0 {
                    continue;
                }
                let eligible = battlefield
                    .iter()
                    .filter(|o| {
                        o.public_properties.as_ref().is_some_and(|props| {
                            props.card_types.contains(&PlayerCardType::Creature)
                                && (!tap || (!o.tapped && props.colors.contains(&ManaColor::White)))
                        })
                    })
                    .map(|o| o.handle.clone())
                    .collect::<Vec<_>>();
                let verb = if tap { "tap" } else { "sacrifice" };
                self.pool(
                    &format!("Flashback — {verb} {required}"),
                    &cost,
                    &eligible,
                    usize::from(required),
                    |source| {
                        if tap {
                            Resource::TapForFlashback { source }
                        } else {
                            Resource::FlashbackSacrifice { source }
                        }
                    },
                );
            }
        }
        if prog.graveyard_creature_exile_cost > 0 {
            let eligible = graveyard
                .iter()
                .filter(|h| {
                    *h != &self.object.handle
                        && native_program(self.scope, h)
                            .is_some_and(|p| p.card_types.contains(&CardType::Creature))
                })
                .cloned()
                .collect::<Vec<_>>();
            self.pool(
                "Exile creatures",
                base,
                &eligible,
                usize::from(prog.graveyard_creature_exile_cost),
                |source| Resource::ExileGraveyardCreatureForSpell { source },
            );
        }
        for perm in battlefield {
            let source = &perm.handle;
            let name = object_display_name(self.snapshot, source);
            if bargain {
                self.add(
                    &format!("Bargain — sacrifice {name}"),
                    base,
                    None,
                    false,
                    false,
                    vec![Resource::Bargain {
                        source: source.clone(),
                    }],
                );
            }
            if prog.casualty.is_some() {
                self.add(
                    &format!("Casualty — sacrifice {name}"),
                    base,
                    None,
                    false,
                    false,
                    vec![Resource::Casualty {
                        source: source.clone(),
                    }],
                );
            }
            if prog.tap_creatures_cast_cost {
                self.add(
                    &format!("Tap {name}"),
                    base,
                    None,
                    false,
                    false,
                    vec![Resource::TapCreatureForSpell {
                        source: source.clone(),
                    }],
                );
            }
            match &prog.conditional_cost {
                Some(Conditional::WebSlinging(mana)) => {
                    self.add(
                        &format!("Web-slinging — return {name}"),
                        &ParsedManaCost::from_native(mana, &[], 0),
                        None,
                        false,
                        true,
                        vec![Resource::WebSlinging {
                            source: source.clone(),
                        }],
                    );
                }
                Some(Conditional::Sneak {
                    mana,
                    hybrid_symbols,
                }) => {
                    self.add(
                        &format!("Sneak — return {name}"),
                        &ParsedManaCost::from_native(mana, hybrid_symbols, 0),
                        None,
                        false,
                        true,
                        vec![Resource::Sneak {
                            source: source.clone(),
                        }],
                    );
                }
                Some(Conditional::TapPermanents { mana, count: 1, .. }) => {
                    self.add(
                        &format!("Tap {name}"),
                        &ParsedManaCost::from_native(mana, &[], 0),
                        None,
                        false,
                        true,
                        vec![Resource::TapForAlternative {
                            source: source.clone(),
                        }],
                    );
                }
                Some(Conditional::Emerge { mana, .. } | Conditional::Offering { mana, .. }) => {
                    let emerge = matches!(prog.conditional_cost, Some(Conditional::Emerge { .. }));
                    let (label, resource) = if emerge {
                        (
                            "Emerge",
                            Resource::Emerge {
                                source: source.clone(),
                            },
                        )
                    } else {
                        (
                            "Offering",
                            Resource::Offering {
                                source: source.clone(),
                            },
                        )
                    };
                    let mut price = ParsedManaCost::from_native(mana, &[], 0);
                    if !emerge && let Some(sacrificed) = native_program(self.scope, source) {
                        let discount = program_mana_cost(sacrificed);
                        for (color, count) in discount.colored {
                            if let Some(pip) = price.colored.get_mut(&color) {
                                *pip = pip.saturating_sub(count);
                            }
                        }
                        price.colored.retain(|_, amount| *amount != 0);
                    }
                    for remaining in 0..=price.generic.min(64) {
                        price.generic = remaining;
                        if self.add(
                            &format!("{label} — sacrifice {name}"),
                            &price,
                            None,
                            false,
                            true,
                            vec![resource.clone()],
                        ) {
                            break;
                        }
                    }
                }
                _ => {}
            }
            for red in &prog.cast_reductions {
                if let CastReduction::RemoveCounters { per_counter, .. } = red
                    && !perm.counters.is_empty()
                    && *per_counter != 0
                {
                    for count in 1..=base.generic.div_ceil(u32::from(*per_counter)).min(64) {
                        let mut cost = base.clone();
                        cost.generic = cost.generic.saturating_sub(count * u32::from(*per_counter));
                        self.add(
                            &format!("Remove {count} counters from {name}"),
                            &cost,
                            None,
                            false,
                            false,
                            vec![Resource::RemoveCounterForReduction {
                                source: source.clone(),
                                count,
                            }],
                        );
                    }
                }
            }
        }
        for source in hand.iter().filter(|h| *h != &self.object.handle) {
            let name = object_display_name(self.snapshot, source);
            if let Some(Conditional::ExileHandCards { mana, count: 1, .. }) = &prog.conditional_cost
            {
                self.add(
                    &format!("Exile {name}"),
                    &ParsedManaCost::from_native(mana, &[], 0),
                    None,
                    false,
                    true,
                    vec![Resource::ExileHandForAlternative {
                        source: source.clone(),
                    }],
                );
            }
            if prog.reveal_colorless_creature_cast_cost {
                self.add(
                    &format!("Reveal {name}"),
                    base,
                    None,
                    false,
                    false,
                    vec![Resource::RevealColorlessCreature {
                        source: source.clone(),
                    }],
                );
            }
            if let Some(splice) = native_program(self.scope, source).and_then(|p| p.splice.as_ref())
            {
                let price =
                    base.with_extra_cost(&ParsedManaCost::from_native(&splice.cost, &[], 0));
                self.add(
                    &format!("Splice {name}"),
                    &price,
                    None,
                    false,
                    false,
                    vec![Resource::Splice {
                        source: source.clone(),
                        target: None,
                    }],
                );
            }
        }
        for source in graveyard.iter().filter(|h| *h != &self.object.handle) {
            let name = object_display_name(self.snapshot, source);
            for red in &prog.cast_reductions {
                if let CastReduction::ExileGraveyardCreatures { per_card } = red {
                    let mut cost = base.clone();
                    cost.generic = cost.generic.saturating_sub(u32::from(*per_card));
                    self.add(
                        &format!("Exile {name}"),
                        &cost,
                        None,
                        false,
                        false,
                        vec![Resource::ExileCreatureForReduction {
                            source: source.clone(),
                        }],
                    );
                }
            }
        }
    }

    fn pool(
        &mut self,
        label: &str,
        price: &ParsedManaCost,
        eligible: &[PlayerHandle],
        count: usize,
        make: impl Fn(PlayerHandle) -> PlayerCastResource,
    ) {
        if count == 0 || count > eligible.len() {
            return;
        }
        // Reserve non-mana objects first to leave as many available mana sources as possible.
        let mut sorted = eligible.to_vec();
        sorted.sort_by_key(|h| self.mana_sources.iter().any(|m| &m.source == h));
        let resources = sorted.into_iter().take(count).map(make).collect();
        let before = self.options.len();
        if self.add(label, price, None, false, false, resources)
            && self.options.len() > before
            && let Some(option) = self.options.last_mut()
        {
            option.candidates = eligible
                .iter()
                .filter(|h| !option.pay_sources.contains(h))
                .cloned()
                .collect();
        }
    }

    fn tap_payments(
        &mut self,
        base: &ParsedManaCost,
        battlefield: &[&PlayerObject],
        convoke: bool,
        improvise: bool,
    ) {
        // Keep alternative ways to pay the same symbol. A creature that can
        // also make mana must never be spent twice in a single plan.
        if convoke != improvise {
            let kind = if convoke {
                PlayerCardType::Creature
            } else {
                PlayerCardType::Artifact
            };
            let available = battlefield
                .iter()
                .filter(|o| {
                    !o.tapped
                        && o.public_properties
                            .as_ref()
                            .is_some_and(|p| p.card_types.contains(&kind))
                })
                .map(|o| o.handle.clone())
                .collect::<Vec<_>>();
            for n in (1..=available.len().min(base.generic as usize)).rev() {
                let mut cost = base.clone();
                cost.generic -= n as u32;
                let mechanic = if convoke { "Convoke" } else { "Improvise" };
                self.pool(
                    &format!("{mechanic} — tap {n}"),
                    &cost,
                    &available,
                    n,
                    |source| {
                        if convoke {
                            PlayerCastResource::Convoke {
                                source,
                                color: None,
                            }
                        } else {
                            PlayerCastResource::Improvise { source }
                        }
                    },
                );
            }
            if !convoke || base.colored.is_empty() {
                return;
            }
        }
        let mut frontier = vec![(base.clone(), Vec::<PlayerCastResource>::new())];
        for permanent in battlefield.iter().filter(|o| !o.tapped) {
            let Some(props) = &permanent.public_properties else {
                continue;
            };
            let creature = convoke && props.card_types.contains(&PlayerCardType::Creature);
            let artifact = improvise && props.card_types.contains(&PlayerCardType::Artifact);
            if !creature && !artifact {
                continue;
            }
            let source = &permanent.handle;
            let mut next = Vec::new();
            for (price, used) in &frontier {
                let mut reductions = Vec::new();
                if price.generic > 0 {
                    let mut cost = price.clone();
                    cost.generic -= 1;
                    let r = if artifact {
                        PlayerCastResource::Improvise {
                            source: source.clone(),
                        }
                    } else {
                        PlayerCastResource::Convoke {
                            source: source.clone(),
                            color: None,
                        }
                    };
                    reductions.push((cost, r));
                }
                if creature {
                    for color in &props.colors {
                        if !price.colored.contains_key(color) || *color == ManaColor::Colourless {
                            continue;
                        }
                        let mut cost = price.clone();
                        if let Some(amount) = cost.colored.get_mut(color) {
                            *amount -= 1;
                            if *amount == 0 {
                                cost.colored.remove(color);
                            }
                        }
                        reductions.push((
                            cost,
                            PlayerCastResource::Convoke {
                                source: source.clone(),
                                color: Some(*color),
                            },
                        ));
                    }
                }
                for (cost, res) in reductions {
                    let mut chosen = used.clone();
                    chosen.push(res);
                    if frontier
                        .iter()
                        .chain(next.iter())
                        .filter(|(p, _)| p == &cost)
                        .count()
                        >= 4
                    {
                        continue;
                    }
                    let label = chosen
                        .iter()
                        .map(|r| object_display_name(self.snapshot, r.source()))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let mechanic = if convoke { "Convoke" } else { "Improvise" };
                    if convoke == improvise
                        || chosen.iter().any(|r| {
                            matches!(r, PlayerCastResource::Convoke { color: Some(_), .. })
                        })
                    {
                        self.add(
                            &format!("{mechanic} — tap {label}"),
                            &cost,
                            None,
                            false,
                            false,
                            chosen.clone(),
                        );
                    }
                    if next.iter().filter(|(p, _)| p == &cost).count() < 4 {
                        next.push((cost, chosen));
                    }
                }
            }
            for (cost, chosen) in next {
                if frontier.iter().filter(|(p, _)| p == &cost).count() < 4 {
                    frontier.push((cost, chosen));
                }
            }
        }
    }
}
