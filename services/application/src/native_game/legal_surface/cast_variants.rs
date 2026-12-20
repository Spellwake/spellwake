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
        if first.modes.is_some() || first.x_choices.is_some() || first.kicker_options.is_some() {
            return variants.first;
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
        let pool = current_mana_pool(snapshot);
        let mut prices = BTreeSet::new();
        let mut payments = Vec::new();
        for (branch, (concrete, sides)) in hybrid_costs(&base).into_iter().enumerate() {
            let text = hybrid_payment_text(&base, &concrete, &sides);
            if prices.contains(&text) || text.len() > 240 {
                continue;
            }
            let Some(plan) = solve_concrete_cost(&concrete, &pool, mana_sources, sides) else {
                continue;
            };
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
        let Some(plan) = solve_mana_plan(price, self.snapshot, mana_sources) else {
            return false;
        };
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
        let spell = spell.or_else(|| {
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
            )
        });
        let Some(spell) = spell else {
            return false;
        };
        let id = format!("variant-{}", self.options.len());
        let option = spell_to_cost_option(id, label.chars().take(240).collect(), &spell, resources);
        if self.options.iter().any(|other| {
            other.face == option.face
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
